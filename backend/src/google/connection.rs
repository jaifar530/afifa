// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 (plan 5.6, 5.7; build notes 1.4 "Google connection"): one Google
//! connection per user (AF-009's `google_credentials`) that can carry the
//! Calendar permission, the Meet permission, or both; each feature checks its
//! own permission in the stored scope list.
//!
//! - `GET /api/google/status` (any signed-in user).
//! - `POST /api/google/connect` `{code, purpose: "meet" | "calendar", redirect_uri?}`.
//!   AF-009's `POST /api/google/calendar/connect` is the calendar form of the
//!   same code path and keeps its own answer and error codes.
//! - `DELETE /api/google` (and AF-009's `DELETE /api/google/calendar`):
//!   revoke at Google, delete the credential; every `active` Meet room of hers
//!   becomes `unmanaged`.

use axum::{extract::State, http::HeaderMap, http::StatusCode, Json};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use super::config::{CALENDAR_SCOPE, MEET_SCOPE, TOKEN_KEY_VERSION};
use super::grants::{self, Place};
use super::oauth::{self, OAuthError};
use super::settings::{self, GoogleSettings};
use super::{crypto, http_client, sync};
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::Permission;

type ApiResult<T> = Result<T, (StatusCode, Json<Value>)>;

fn err(status: StatusCode, code: &str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "error": code, "code": code })))
}

fn server_error<E: std::fmt::Display>(e: E) -> (StatusCode, Json<Value>) {
    tracing::error!(error = %e, "google connection handler failed");
    err(StatusCode::INTERNAL_SERVER_ERROR, "server_error")
}

/// What the connection is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Meet,
    Calendar,
}

impl Purpose {
    pub fn parse(s: &str) -> Option<Purpose> {
        match s {
            "meet" => Some(Purpose::Meet),
            "calendar" => Some(Purpose::Calendar),
            _ => None,
        }
    }

    pub fn scope(self) -> &'static str {
        match self {
            Purpose::Meet => MEET_SCOPE,
            Purpose::Calendar => CALENDAR_SCOPE,
        }
    }

    fn permission(self) -> Permission {
        match self {
            Purpose::Meet => Permission::MeetConnect,
            Purpose::Calendar => Permission::CalendarConnect,
        }
    }
}

/// `GET /api/google/status` (contract 1.4).
#[derive(Debug, Serialize)]
pub struct GoogleStatus {
    pub connected: bool,
    pub google_email: Option<String>,
    /// The stored grant covers the Calendar permission.
    pub calendar: bool,
    /// The stored grant covers the Meet permission.
    pub meet: bool,
    /// She may connect Meet now: `MeetConnect`, the Meet API configured, and
    /// `meet_auto_mode` lets her in.
    pub meet_offered: bool,
    pub calendar_offered: bool,
    pub google_verified: bool,
    /// Offered, not verified, and the guard is reached for her (she has no
    /// place yet): she cannot connect now.
    pub meet_paused: bool,
}

/// Who is offered what, from the settings and the test accounts.
pub struct Offers {
    pub settings: GoogleSettings,
    pub meet: bool,
    pub calendar: bool,
}

/// May this user be offered the Meet connection by the switch and the
/// configuration (not by her role)?
pub async fn meet_switch_allows(
    state: &AppState,
    user: Uuid,
    settings: &GoogleSettings,
) -> Result<bool, sqlx::Error> {
    if !state.config.google.meet_api_ready() {
        return Ok(false);
    }
    match settings.meet_auto_mode.as_str() {
        settings::MODE_ON => Ok(true),
        settings::MODE_TESTERS => Ok(settings::testers(&state.db).await?.contains(&user)),
        _ => Ok(false),
    }
}

pub async fn offers(state: &AppState, auth: &AuthenticatedUser) -> Result<Offers, sqlx::Error> {
    let settings = settings::load(&state.db).await?;
    let testers = settings::testers(&state.db).await?;
    let meet = auth.can(Permission::MeetConnect)
        && state.config.google.meet_api_ready()
        && settings::mode_allows(&settings.meet_auto_mode, auth.id, &testers);
    let calendar = auth.can(Permission::CalendarConnect)
        && state.config.google.calendar_ready()
        && settings::mode_allows(&settings.calendar_sync_mode, auth.id, &testers);
    Ok(Offers {
        settings,
        meet,
        calendar,
    })
}

#[derive(sqlx::FromRow)]
struct CredBrief {
    status: String,
    google_email: Option<String>,
    scopes: String,
}

pub async fn status(state: &AppState, auth: &AuthenticatedUser) -> ApiResult<GoogleStatus> {
    let offers = offers(state, auth).await.map_err(server_error)?;
    let cred: Option<CredBrief> = sqlx::query_as(
        "SELECT status, google_email, scopes FROM google_credentials WHERE user_id = $1",
    )
    .bind(auth.id)
    .fetch_optional(&state.db)
    .await
    .map_err(server_error)?;
    let cred = cred.filter(|c| c.status != "revoked");
    let has = |scope: &str| {
        cred.as_ref()
            .map(|c| oauth::scope_contains(Some(&c.scopes), scope))
            .unwrap_or(false)
    };
    let verified = offers.settings.google_verified;
    let meet_paused = offers.meet
        && grants::blocked_for(
            &state.db,
            auth.id,
            offers.settings.google_cap_guard_lifted,
            verified,
        )
        .await
        .map_err(server_error)?;
    Ok(GoogleStatus {
        connected: cred.is_some(),
        google_email: cred.as_ref().and_then(|c| c.google_email.clone()),
        calendar: has(CALENDAR_SCOPE),
        meet: has(MEET_SCOPE),
        meet_offered: offers.meet,
        calendar_offered: offers.calendar,
        google_verified: verified,
        meet_paused,
    })
}

/// `GET /api/google/status`
pub async fn google_status(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> ApiResult<Json<GoogleStatus>> {
    Ok(Json(status(&state, &auth).await?))
}

#[derive(Deserialize)]
pub struct GoogleConnectRequest {
    pub code: String,
    pub purpose: String,
    /// The redirect URI the page used with Google's popup: `postmessage` or
    /// the site's own origin. Absent: `GOOGLE_OAUTH_REDIRECT_URI`.
    #[serde(default)]
    pub redirect_uri: Option<String>,
}

/// The error codes of the two forms of the connect call: AF-009's calendar
/// route keeps its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// `POST /api/google/connect`
    Current,
    /// `POST /api/google/calendar/connect`
    LegacyCalendar,
}

fn same_origin(a: &str, b: &str) -> bool {
    a.trim_end_matches('/')
        .eq_ignore_ascii_case(b.trim_end_matches('/'))
}

/// The redirect URI accepted for the code exchange.
fn redirect_for(state: &AppState, asked: Option<&str>) -> ApiResult<String> {
    let cfg = &state.config;
    match asked.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(cfg.google.redirect_uri.clone()),
        Some("postmessage") => Ok("postmessage".into()),
        Some(uri)
            if same_origin(uri, &cfg.public_base_url) || same_origin(uri, &cfg.app_base_url) =>
        {
            Ok(uri.trim_end_matches('/').to_string())
        }
        Some(_) => Err(err(StatusCode::BAD_REQUEST, "invalid_redirect_uri")),
    }
}

/// The connect call for both forms. On success the credential is stored, the
/// user's place among Google's 100 is taken (once), and for the calendar a
/// back-fill is queued.
pub async fn perform_connect(
    state: &AppState,
    auth: &AuthenticatedUser,
    headers: &HeaderMap,
    code: &str,
    purpose: Purpose,
    redirect_uri: Option<&str>,
    form: Form,
) -> ApiResult<()> {
    if !auth.can(purpose.permission()) {
        return Err(err(StatusCode::FORBIDDEN, "forbidden"));
    }
    let cfg = &state.config.google;
    let ready = match purpose {
        Purpose::Meet => cfg.meet_api_ready(),
        Purpose::Calendar => cfg.calendar_ready(),
    };
    if !ready {
        return Err(match form {
            Form::LegacyCalendar => err(StatusCode::CONFLICT, "google_calendar_disabled"),
            Form::Current => err(StatusCode::FORBIDDEN, "not_offered"),
        });
    }
    let offers = offers(state, auth).await.map_err(server_error)?;
    let offered = match purpose {
        Purpose::Meet => offers.meet,
        Purpose::Calendar => offers.calendar,
    };
    if !offered {
        return Err(err(StatusCode::FORBIDDEN, "not_offered"));
    }
    let xrw = headers
        .get("x-requested-with")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !xrw.eq_ignore_ascii_case("XmlHttpRequest") {
        return Err(err(StatusCode::BAD_REQUEST, "requested_with_required"));
    }
    let code = code.trim();
    if code.is_empty() || code.len() > 2048 {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_code"));
    }
    let redirect = redirect_for(state, redirect_uri)?;
    let verified = offers.settings.google_verified;
    let lifted = offers.settings.google_cap_guard_lifted;
    // The guard first, before Google is asked anything (checked again under
    // the lock below).
    if grants::blocked_for(&state.db, auth.id, lifted, verified)
        .await
        .map_err(server_error)?
    {
        return Err(err(StatusCode::CONFLICT, "google_cap_reached"));
    }

    let tokens = match oauth::exchange_code_with(http_client(), cfg, code, &redirect).await {
        Ok(t) => t,
        Err(OAuthError::InvalidGrant) => return Err(err(StatusCode::BAD_REQUEST, "invalid_code")),
        Err(OAuthError::Rejected(e)) => {
            tracing::warn!(error = %e, "Google refused the code exchange");
            return Err(match form {
                Form::LegacyCalendar => err(StatusCode::BAD_GATEWAY, "google_rejected"),
                Form::Current => err(StatusCode::BAD_GATEWAY, "google_error"),
            });
        }
        Err(OAuthError::Transient(e)) => {
            tracing::warn!(error = %e, "Google token endpoint unavailable");
            return Err(match form {
                Form::LegacyCalendar => err(StatusCode::BAD_GATEWAY, "google_unavailable"),
                Form::Current => err(StatusCode::BAD_GATEWAY, "google_error"),
            });
        }
    };
    if !oauth::scope_contains(tokens.scope.as_deref(), purpose.scope()) {
        // She unticked the permission (or closed the window): nothing is
        // stored and an existing connection stays as it was. The fresh token
        // (if any) is not kept. Fix pass 1 (review 6): it is revoked only
        // when she has no stored credential, because Google's revocation
        // ends the app's whole grant, her stored one included; otherwise it
        // is dropped unused.
        if let Some(refresh) = tokens.refresh_token.clone() {
            let stored: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM google_credentials WHERE user_id = $1)",
            )
            .bind(auth.id)
            .fetch_one(&state.db)
            .await
            .map_err(server_error)?;
            if !stored {
                spawn_revoke_raw(state, refresh);
            }
        }
        return Err(match form {
            Form::LegacyCalendar => err(StatusCode::BAD_REQUEST, "calendar_scope_missing"),
            Form::Current => err(StatusCode::BAD_REQUEST, "scope_missing"),
        });
    }
    let key = cfg.token_key.expect("the readiness checks the key");
    let identity = tokens
        .id_token
        .as_deref()
        .and_then(oauth::id_token_identity);
    let (google_sub, google_email) = match identity {
        Some((sub, email)) => (Some(sub), email),
        None => (None, None),
    };
    let scopes = tokens.scope.clone().unwrap_or_default();
    let with_calendar =
        oauth::scope_contains(Some(&scopes), CALENDAR_SCOPE) && cfg.calendar_ready();

    let mut tx = state.db.begin().await.map_err(server_error)?;
    match grants::take_place(
        &mut tx,
        auth.id,
        purpose.scope(),
        lifted,
        verified,
        Utc::now(),
    )
    .await
    .map_err(server_error)?
    {
        Place::Refused => {
            drop(tx);
            if let Some(refresh) = tokens.refresh_token.clone() {
                spawn_revoke_raw(state, refresh);
            }
            return Err(err(StatusCode::CONFLICT, "google_cap_reached"));
        }
        Place::Kept | Place::Taken(_) => {}
    }
    match tokens.refresh_token.as_deref() {
        Some(refresh) => {
            let blob = crypto::encrypt_str(&key, auth.id, refresh).map_err(server_error)?;
            sqlx::query(
                "INSERT INTO google_credentials \
                   (user_id, google_sub, google_email, refresh_token_enc, key_version, scopes, status) \
                 VALUES ($1, $2, $3, $4, $5, $6, 'active') \
                 ON CONFLICT (user_id) DO UPDATE SET google_sub = EXCLUDED.google_sub, \
                   google_email = EXCLUDED.google_email, refresh_token_enc = EXCLUDED.refresh_token_enc, \
                   key_version = EXCLUDED.key_version, scopes = EXCLUDED.scopes, status = 'active', \
                   connected_at = now(), last_error = NULL, paused_until = NULL",
            )
            .bind(auth.id)
            .bind(&google_sub)
            .bind(&google_email)
            .bind(&blob)
            .bind(TOKEN_KEY_VERSION)
            .bind(&scopes)
            .execute(&mut *tx)
            .await
            .map_err(server_error)?;
        }
        None => {
            // Google sends a refresh token only on first consent. Keep ours if we have one.
            let updated = sqlx::query(
                "UPDATE google_credentials SET scopes = $2, status = 'active', last_error = NULL, \
                 paused_until = NULL, google_sub = COALESCE($3, google_sub), \
                 google_email = COALESCE($4, google_email) WHERE user_id = $1",
            )
            .bind(auth.id)
            .bind(&scopes)
            .bind(&google_sub)
            .bind(&google_email)
            .execute(&mut *tx)
            .await
            .map_err(server_error)?
            .rows_affected();
            if updated == 0 {
                return Err(err(StatusCode::BAD_REQUEST, "refresh_token_missing"));
            }
        }
    }
    if with_calendar {
        sqlx::query(
            "INSERT INTO google_calendar_grants (user_id) VALUES ($1) ON CONFLICT DO NOTHING",
        )
        .bind(auth.id)
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
    }
    // A revocation still waiting would cancel this new grant at Google.
    sqlx::query("DELETE FROM google_token_revocations WHERE user_id = $1")
        .bind(auth.id)
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
    if with_calendar {
        sync::enqueue_backfill(&mut *tx, auth.id)
            .await
            .map_err(server_error)?;
    }
    tx.commit().await.map_err(server_error)?;
    super::meet::forget_token(state, auth.id);
    // Fix pass 1 (review 7): her rooms made unmanaged by a dead or removed
    // permission are taken back when Google knows them under this one.
    if oauth::scope_contains(Some(&scopes), MEET_SCOPE) {
        super::meet_life::after_connect(state, auth.id, Utc::now()).await;
    }
    Ok(())
}

/// `POST /api/google/connect`. Needs `X-Requested-With: XmlHttpRequest`
/// (Google's code-model CSRF guard).
pub async fn connect(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    headers: HeaderMap,
    Json(req): Json<GoogleConnectRequest>,
) -> ApiResult<Json<GoogleStatus>> {
    let purpose = Purpose::parse(req.purpose.trim())
        .ok_or_else(|| err(StatusCode::BAD_REQUEST, "invalid_purpose"))?;
    perform_connect(
        &state,
        &auth,
        &headers,
        &req.code,
        purpose,
        req.redirect_uri.as_deref(),
        Form::Current,
    )
    .await?;
    Ok(Json(status(&state, &auth).await?))
}

/// The disconnect shared by both routes: the token goes to the revocation
/// queue and the credential is deleted (AF-009), and every `active` Meet room
/// of hers becomes `unmanaged` (plan 5.4: they stay closed in her account; no
/// call to Google). As in AF-009, Google is never called inside the request:
/// the calendar worker revokes the queued token, or, with Calendar off and
/// the Meet API configured, the revocation loop of
/// [`super::spawn_background`] (within a minute).
pub async fn perform_disconnect(state: &AppState, user_id: Uuid) -> ApiResult<()> {
    let mut tx = state.db.begin().await.map_err(server_error)?;
    sync::queue_revocation_for_user(&mut tx, user_id)
        .await
        .map_err(server_error)?;
    let unmanaged = super::meet_space::unmanage_owner(&mut tx, user_id)
        .await
        .map_err(server_error)?;
    tx.commit().await.map_err(server_error)?;
    if unmanaged > 0 {
        tracing::info!(user = %user_id, unmanaged, "Google disconnected: her Meet rooms are no longer managed");
    }
    super::meet::forget_token(state, user_id);
    Ok(())
}

/// `DELETE /api/google`: for whoever may connect either permission.
pub async fn disconnect(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> ApiResult<StatusCode> {
    if !auth.can(Permission::MeetConnect) && !auth.can(Permission::CalendarConnect) {
        return Err(err(StatusCode::FORBIDDEN, "forbidden"));
    }
    perform_disconnect(&state, auth.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A token received but not kept (scope missing, guard): revoked at Google,
/// best effort, without storing it.
fn spawn_revoke_raw(state: &AppState, refresh: String) {
    let cfg = state.config.google.clone();
    tokio::spawn(async move {
        if let Err(e) = oauth::revoke_token(http_client(), &cfg, &refresh).await {
            tracing::warn!(error = %e, "could not revoke a Google token that was not kept");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purposes_and_their_scopes() {
        assert_eq!(Purpose::parse("meet"), Some(Purpose::Meet));
        assert_eq!(Purpose::parse("calendar"), Some(Purpose::Calendar));
        assert_eq!(Purpose::parse("drive"), None);
        assert_eq!(Purpose::Meet.scope(), MEET_SCOPE);
        assert_eq!(Purpose::Calendar.scope(), CALENDAR_SCOPE);
    }

    #[test]
    fn origins_compare_without_trailing_slash() {
        assert!(same_origin("https://afifa.om/", "https://afifa.om"));
        assert!(!same_origin("https://evil.example", "https://afifa.om"));
    }
}
