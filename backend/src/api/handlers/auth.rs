// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::demographics::{validate_demographics, DemographicsInput};
use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::display_name::validate_display_name;
use crate::registration::{is_disposable_email, verify_turnstile, TurnstileOutcome};
use crate::api::handlers::share::try_attribute_instance_registration;
use crate::api::types::{MeResponse, UserResponse};
use crate::api::user_response::load_user_response;
use crate::entitlements::EntitlementContext;
use crate::api::AppState;
use crate::authz::Role;
use crate::auth::{
    create_reset_token, create_verification_token, consume_reset_token, consume_verification_token,
    invalidate_reset_tokens, invalidate_verification_tokens, recent_verification_token_exists,
    jwt, password,
};
use crate::notifications::{enqueue, TemplateVars};
use crate::timezone::validate_iana_timezone;

#[derive(Serialize)]
pub struct ApiMessage {
    pub message: &'static str,
    pub code: &'static str,
}

#[derive(Deserialize)]
pub struct RegisterRequest {
    pub name: String,
    pub email: String,
    pub password: String,
    pub role: String,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default)]
    pub share_token: Option<String>,
    #[serde(default)]
    pub gender: Option<String>,
    #[serde(default)]
    pub birth_year: Option<i16>,
    #[serde(default)]
    pub country_code: Option<String>,
    #[serde(default)]
    pub timezone: Option<String>,
    /// Cloudflare Turnstile token (required when `TURNSTILE_SECRET_KEY` is set).
    #[serde(default)]
    pub turnstile_token: Option<String>,
    /// Honeypot: a hidden form field people never fill in.
    #[serde(default)]
    pub website: Option<String>,
}

fn default_locale() -> String {
    "ar".to_string()
}

fn normalize_locale(locale: &str) -> &str {
    match locale {
        "ar" | "en" | "fr" => locale,
        _ => "ar",
    }
}

fn optional_valid_timezone(tz: Option<&str>) -> Option<String> {
    tz.and_then(|s| validate_iana_timezone(s.trim()).map(|v| v.to_string()))
}

#[derive(Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub timezone: Option<String>,
}

#[derive(Serialize)]
pub struct AuthResponse {
    pub token: String,
    pub user: UserResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_new: Option<bool>,
}

#[derive(Serialize)]
pub struct AuthErrorBody {
    pub error: &'static str,
}

/// Error with a JSON body `{"error": code}`. A bare status code converts to the
/// matching generic code, as in production (`bad_request`, `conflict`, …).
#[derive(Debug)]
pub struct StatusError {
    pub status: StatusCode,
    pub error: &'static str,
    /// AF-017: the refused field, sent as `"field"` when set.
    pub field: Option<&'static str>,
}

impl StatusError {
    pub fn new(status: StatusCode, error: &'static str) -> Self {
        Self { status, error, field: None }
    }

    /// `400 {"error": code, "field": field}` for a refused name part.
    pub fn name_part(e: crate::name_parts::NamePartError) -> Self {
        Self { status: StatusCode::BAD_REQUEST, error: e.code, field: Some(e.field) }
    }
}

pub fn status_code_name(status: StatusCode) -> &'static str {
    match status.as_u16() {
        400 => "bad_request",
        401 => "unauthorized",
        403 => "forbidden",
        404 => "not_found",
        409 => "conflict",
        429 => "too_many_requests",
        503 => "service_unavailable",
        _ => "server_error",
    }
}

impl From<StatusCode> for StatusError {
    fn from(status: StatusCode) -> Self {
        Self::new(status, status_code_name(status))
    }
}

impl IntoResponse for StatusError {
    fn into_response(self) -> Response {
        match self.field {
            None => (self.status, Json(AuthErrorBody { error: self.error })).into_response(),
            Some(field) => {
                (self.status, Json(serde_json::json!({ "error": self.error, "field": field }))).into_response()
            }
        }
    }
}

#[derive(Serialize)]
pub struct PublicConfigResponse {
    pub google_client_id: Option<String>,
    #[serde(flatten)]
    pub google_features: crate::google::PublicGoogleFeatures,
    /// `"all"` when every role may sign in with a password, otherwise
    /// `"staff_only"` (by default only admins; see `PASSWORD_LOGIN_ROLES`).
    pub password_login: &'static str,
    /// Whether `POST /api/auth/register` accepts e-mail and password sign-up.
    pub password_registration: bool,
    /// AF-020: whether male accounts may register (admin switch, off by
    /// default). The profile forms show the gender fixed to female when off.
    pub male_registration_open: bool,
    /// AF-007: live sessions can be recorded (switch on and bucket configured).
    pub recording_enabled: bool,
    /// AF-030: حلقات may be held on Google Meet through a pasted link (admin
    /// switch, on by default).
    pub meet_delivery_enabled: bool,
}

pub async fn public_config(State(state): State<AppState>) -> Json<PublicConfigResponse> {
    Json(PublicConfigResponse {
        google_client_id: state.config.google_client_id.clone(),
        google_features: crate::google::PublicGoogleFeatures::from_config(&state.config.google),
        password_login: state.config.password_login_mode(),
        password_registration: state.config.password_registration_enabled,
        // Closed when the setting cannot be read (the API refuses male then too).
        male_registration_open: crate::app_settings::male_registration_open(&state.db)
            .await
            .unwrap_or(false),
        recording_enabled: crate::recording::available(&state),
        meet_delivery_enabled: crate::join_link::meet_delivery_enabled_or_default(&state.db).await,
    })
}

type ApiError = (StatusCode, Json<AuthErrorBody>);

fn api_error(status: StatusCode, error: &'static str) -> ApiError {
    (status, Json(AuthErrorBody { error }))
}

/// AF-020: the profile rules for the demographics of a new account (password
/// register, Google sign-up): Oman only, and no `male` while the switch is off.
/// `400 invalid_country` / `400 male_registration_closed`.
pub(crate) async fn check_signup_demographics<'e, E>(
    executor: E,
    demo: &crate::api::demographics::ValidatedDemographics,
) -> Result<(), ApiError>
where
    E: sqlx::PgExecutor<'e>,
{
    crate::profile_policy::check_country(demo.country_code.as_deref(), false)
        .map_err(|code| api_error(StatusCode::BAD_REQUEST, code))?;
    crate::app_settings::check_gender_write(executor, demo.gender.as_deref(), None, false)
        .await
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?
        .map_err(|code| api_error(StatusCode::BAD_REQUEST, code))
}

/// Body of the `201` answer to a filled honeypot: looks like success, creates nothing.
#[derive(Serialize)]
pub struct HoneypotAck {
    pub ok: bool,
}

/// At most this many `welcome_verify` emails are queued per rolling hour, so a
/// burst of fake sign-ups cannot use up the email provider's quota.
pub const WELCOME_VERIFY_HOURLY_CAP: i64 = 100;

/// Sign-up controls shared by password registration and first-time Google
/// sign-up: the switch and the global circuit breaker. Production answers
/// `503 registration_closed` for both. The breaker counts on the caller's
/// connection or transaction (Google sign-up holds a transaction; asking the
/// pool for a second connection could stall a burst of sign-ups), and it fails
/// closed: when the count cannot be read, sign-up is refused.
pub(crate) async fn check_signup_open<'e, E>(state: &AppState, executor: E) -> Result<(), ApiError>
where
    E: sqlx::PgExecutor<'e>,
{
    if !state.config.registration_enabled {
        return Err(api_error(StatusCode::SERVICE_UNAVAILABLE, "registration_closed"));
    }

    let max = i64::from(state.config.registration_global_max_per_10_min);
    match sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*)::bigint FROM users WHERE created_at > NOW() - INTERVAL '10 minutes'",
    )
    .fetch_one(executor)
    .await
    {
        Ok(count) if count >= max => {
            tracing::warn!(count, max, "registration circuit breaker tripped");
            Err(api_error(StatusCode::SERVICE_UNAVAILABLE, "registration_closed"))
        }
        Ok(_) => Ok(()),
        Err(e) => {
            tracing::error!(error = %e, "registration circuit breaker count failed; sign-up refused");
            Err(api_error(StatusCode::SERVICE_UNAVAILABLE, "registration_closed"))
        }
    }
}

/// The per-address sign-up limit (`429 too_many_registrations`). Every call
/// counts as an attempt.
pub(crate) fn check_signup_rate(state: &AppState, ip: std::net::IpAddr) -> Result<(), ApiError> {
    if !state.registration_limiter.allow(ip) {
        tracing::warn!(
            %ip,
            limit = state.config.registration_max_per_ip_per_hour,
            "registration per-ip limit exceeded"
        );
        return Err(api_error(StatusCode::TOO_MANY_REQUESTS, "too_many_registrations"));
    }
    Ok(())
}

/// Switch, circuit breaker, then the per-address limit, in production's order.
pub(crate) async fn check_signup_gates(
    state: &AppState,
    ip: std::net::IpAddr,
) -> Result<(), ApiError> {
    check_signup_open(state, &state.db).await?;
    check_signup_rate(state, ip)
}

/// Queues the verification email unless the hourly cap is reached.
async fn enqueue_welcome_verify(
    state: &AppState,
    user_id: Uuid,
    name: &str,
    email: &str,
    locale: &str,
) -> Result<bool, sqlx::Error> {
    let sent_last_hour: i64 = match sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM notifications \
         WHERE template_key = 'welcome_verify' AND created_at > NOW() - INTERVAL '1 hour'",
    )
    .fetch_one(&state.db)
    .await
    {
        Ok(n) => n,
        Err(e) => {
            tracing::error!(error = %e, user_id = %user_id, "welcome_verify cap check failed; not enqueueing");
            return Ok(false);
        }
    };
    if sent_last_hour >= WELCOME_VERIFY_HOURLY_CAP {
        tracing::warn!(user_id = %user_id, sent_last_hour, "welcome_verify send cap exceeded; not enqueueing");
        return Ok(false);
    }

    let verify_token = create_verification_token(&state.db, user_id).await?;
    let verify_url = format!(
        "{}/verify-email/{verify_token}",
        state.config.app_base_url.trim_end_matches('/')
    );
    let vars = TemplateVars::new()
        .with("name", name)
        .with("verify_url", verify_url);
    enqueue(
        &state.db,
        &state.config,
        "welcome_verify",
        locale,
        email,
        Some(user_id),
        vars,
    )
    .await?;
    Ok(true)
}

/// `POST /api/auth/register`. Refused first (`403
/// registration_password_disabled`) unless `PASSWORD_REGISTRATION_ENABLED` is
/// on and the requested role may sign in with a password
/// (`PASSWORD_LOGIN_ROLES`): a password account the user could never sign in
/// to again would be a trap. Then, in the same order as production:
/// switch and circuit breaker (503), per-address limit (429), honeypot (201,
/// nothing created), Turnstile (400/503), role/email/password (400
/// `bad_request`), name (400 `invalid_name`), disposable domain (400
/// `email_domain_not_allowed`), duplicate email (409 `conflict`).
pub async fn register(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    Json(req): Json<RegisterRequest>,
) -> Result<Response, ApiError> {
    // E-mail and password sign-up is off unless PASSWORD_REGISTRATION_ENABLED
    // is set; new accounts then come only through Google sign-in. It is also
    // off for a role that cannot sign in with a password afterwards. A string
    // that is no role at all goes on to the field checks (`400 bad_request`),
    // so in parity mode (every role allowed) nothing changes.
    let role_without_password = crate::config::USER_ROLES.contains(&req.role.as_str())
        && !state.config.password_login_allowed(&req.role);
    if !state.config.password_registration_enabled || role_without_password {
        return Err(api_error(StatusCode::FORBIDDEN, "registration_password_disabled"));
    }
    // AF-019 (S7), AF-022: sign-up creates students only; the system admin
    // makes someone a teacher. No setting reopens it.
    if req.role.trim() == "teacher" {
        return Err(api_error(StatusCode::FORBIDDEN, "teacher_signup_closed"));
    }

    check_signup_gates(&state, ip).await?;

    if req.website.as_deref().is_some_and(|w| !w.trim().is_empty()) {
        tracing::warn!(%ip, "registration honeypot filled");
        return Ok((StatusCode::CREATED, Json(HoneypotAck { ok: true })).into_response());
    }

    if let Some(secret) = state.config.turnstile_secret_key.as_deref() {
        match verify_turnstile(
            &state.http,
            &state.turnstile_verify_url,
            secret,
            req.turnstile_token.as_deref(),
            ip,
        )
        .await
        {
            TurnstileOutcome::Passed => {}
            TurnstileOutcome::Failed => {
                return Err(api_error(StatusCode::BAD_REQUEST, "captcha_failed"))
            }
            TurnstileOutcome::Unavailable => {
                return Err(api_error(StatusCode::SERVICE_UNAVAILABLE, "captcha_unavailable"))
            }
        }
    }

    let bad_request = || api_error(StatusCode::BAD_REQUEST, "bad_request");
    let server_error = || api_error(StatusCode::INTERNAL_SERVER_ERROR, "server_error");

    // AF-022: students only (a teacher was refused above).
    let role = match req.role.as_str() {
        "student" => "student",
        _ => return Err(bad_request()),
    };

    let email = req.email.trim().to_lowercase();
    if email.is_empty() {
        return Err(bad_request());
    }

    if req.password.len() < 8 {
        return Err(bad_request());
    }

    let name = validate_display_name(&req.name)
        .map_err(|code| api_error(StatusCode::BAD_REQUEST, code))?;

    if is_disposable_email(&email) {
        return Err(api_error(StatusCode::BAD_REQUEST, "email_domain_not_allowed"));
    }

    let demo = validate_demographics(&DemographicsInput {
        gender: req.gender.clone(),
        birth_year: req.birth_year,
        country_code: req.country_code.clone(),
    })
    .map_err(|_| bad_request())?;
    check_signup_demographics(&state.db, &demo).await?;

    let hash = password::hash_password(&req.password).map_err(|_| server_error())?;
    let user_id = Uuid::new_v4();
    let locale = normalize_locale(&req.locale);
    let timezone = optional_valid_timezone(req.timezone.as_deref());

    sqlx::query(
        "INSERT INTO users (id, name, email, password_hash, role, preferred_language, \
         gender, birth_year, country_code, country, timezone) \
         VALUES ($1, $2, $3, $4, $5::user_role, $6, $7, $8, $9, $9, $10)",
    )
    .bind(user_id)
    .bind(&name)
    .bind(&email)
    .bind(&hash)
    .bind(role)
    .bind(locale)
    .bind(&demo.gender)
    .bind(demo.birth_year)
    .bind(&demo.country_code)
    .bind(&timezone)
    .execute(&state.db)
    .await
    .map_err(|_| api_error(StatusCode::CONFLICT, "conflict"))?;

    try_attribute_instance_registration(&state.db, req.share_token.as_deref()).await;

    if let Err(e) = enqueue_welcome_verify(&state, user_id, &name, &email, locale).await {
        tracing::error!(error = %e, user_id = %user_id, "failed to enqueue welcome email");
    }

    let token = jwt::create_token(user_id, role, &state.config.jwt_secret)
        .map_err(|_| server_error())?;

    let user = load_user_response(&state.db, user_id)
        .await
        .map_err(|_| server_error())?;

    crate::services::product_events::track(
        &state.db,
        "user_registered",
        Some(user_id),
        Some(role),
        serde_json::json!({ "method": "password" }),
    )
    .await;

    Ok(Json(AuthResponse {
        token,
        user,
        is_new: None,
    })
    .into_response())
}

/// id, name, email, password_hash, role, timezone.
type LoginRow = (Uuid, String, String, Option<String>, String, Option<String>);

/// `POST /api/auth/login`: e-mail and password. Only roles in
/// `PASSWORD_LOGIN_ROLES` (default: admin) may sign in this way. An unknown
/// e-mail, a wrong password, an account without a password and an account
/// whose role signs in with Google all get the same `401 unauthorized` and
/// count as a failure, so the answer tells nothing about the account. The
/// password is not checked for the last two. Failures are limited per client
/// and per client and e-mail (`429 too_many_attempts`, see `login_limiter`).
pub async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    Json(req): Json<LoginRequest>,
) -> Result<Json<AuthResponse>, (StatusCode, Json<AuthErrorBody>)> {
    let email = req.email.trim().to_lowercase();
    if email.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(AuthErrorBody {
                error: "bad_request",
            }),
        ));
    }

    if state.login_limiter.blocked(ip, &email) {
        tracing::warn!(%ip, "password sign-in blocked: too many failed attempts");
        return Err(api_error(StatusCode::TOO_MANY_REQUESTS, "too_many_attempts"));
    }

    let failed = || {
        state.login_limiter.record_failure(ip, &email);
        api_error(StatusCode::UNAUTHORIZED, "unauthorized")
    };

    let row: Option<LoginRow> = sqlx::query_as(
        "SELECT id, name, email, password_hash, role::text, timezone \
         FROM users WHERE lower(trim(email)) = $1",
    )
    .bind(&email)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "unauthorized"))?;
    let Some(row) = row else {
        return Err(failed());
    };

    // A role that signs in with Google, or an account without a password:
    // same answer as a wrong password, without checking the password.
    if !state.config.password_login_allowed(&row.4) {
        return Err(failed());
    }
    let Some(ref hash) = row.3 else {
        return Err(failed());
    };

    if !password::verify_password(&req.password, hash).unwrap_or(false) {
        return Err(failed());
    }
    state.login_limiter.record_success(ip, &email);

    let token = jwt::create_token(row.0, &row.4, &state.config.jwt_secret).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(AuthErrorBody {
                error: "server_error",
            }),
        )
    })?;

    let _ = sqlx::query(
        "UPDATE users SET prev_seen_at = last_seen_at, last_seen_at = NOW() WHERE id = $1",
    )
    .bind(row.0)
    .execute(&state.db)
    .await;

    if row.5.is_none() {
        if let Some(tz) = optional_valid_timezone(req.timezone.as_deref()) {
            let _ = sqlx::query(
                "UPDATE users SET timezone = $1 WHERE id = $2 AND timezone IS NULL",
            )
            .bind(&tz)
            .bind(row.0)
            .execute(&state.db)
            .await;
        }
    }

    let user = load_user_response(&state.db, row.0).await.map_err(|_| {
        (
            StatusCode::UNAUTHORIZED,
            Json(AuthErrorBody {
                error: "unauthorized",
            }),
        )
    })?;

    Ok(Json(AuthResponse {
        token,
        user,
        is_new: None,
    }))
}

#[derive(Deserialize)]
pub struct GoogleAuthRequest {
    pub credential: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub gender: Option<String>,
    #[serde(default)]
    pub birth_year: Option<i16>,
    #[serde(default)]
    pub country_code: Option<String>,
    #[serde(default)]
    pub timezone: Option<String>,
}

/// An account found for a verified Google identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownAccount {
    pub id: Uuid,
    pub role: String,
    /// The account is already linked to a Google account (`google_sub` set).
    pub google_linked: bool,
}

/// What a verified Google identity leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoogleSignIn {
    /// Already linked (found by Google subject): sign in.
    SignIn(KnownAccount),
    /// An account with the same e-mail and no Google link yet: link it, then sign in.
    Link(KnownAccount),
    /// No account: create one, subject to the sign-up controls.
    SignUp,
}

/// Decides what a verified Google identity may do, given the account found by
/// its subject and the one found by its e-mail. An account found by its
/// Google subject signs in, whatever its role: AF-031 (plan 3.5, P13), an
/// admin linked to Google by the `promote-admin` command signs in with
/// Google. An admin found only by e-mail is never linked
/// (`admin_password_only`, AF-012): whoever controls a Google account with an
/// admin's e-mail cannot take the admin over, and an admin can use Google only
/// if a server command made a Google-linked account an admin. An account
/// found by e-mail that is already linked to another Google account is not
/// relinked (`account_linked_elsewhere`): its address may have been typed in
/// by someone else, and taking it over would sign this person into that
/// account.
pub fn google_sign_in_decision(
    identity: &crate::auth::GoogleIdentity,
    by_sub: Option<KnownAccount>,
    by_email: Option<KnownAccount>,
) -> Result<GoogleSignIn, &'static str> {
    if identity.sub.trim().is_empty() || identity.email.trim().is_empty() {
        return Err("invalid_google_token");
    }
    match (by_sub, by_email) {
        (Some(acc), _) => Ok(GoogleSignIn::SignIn(acc)),
        // A role this build does not know is refused too (fails closed).
        (None, Some(acc)) if !Role::parse(&acc.role).is_some_and(crate::authz::google_link_by_email) => {
            Err("admin_password_only")
        }
        (None, Some(acc)) if acc.google_linked => Err("account_linked_elsewhere"),
        (None, Some(acc)) => Ok(GoogleSignIn::Link(acc)),
        (None, None) => Ok(GoogleSignIn::SignUp),
    }
}

/// `POST /api/auth/google`. Existing accounts (linked, or found by e-mail and
/// linked now) sign in even while sign-up is closed. An account found by
/// e-mail that carries another Google subject answers `409
/// account_linked_elsewhere` and is left unchanged. A new account goes
/// through the same controls as password sign-up: switch and circuit breaker
/// (`503 registration_closed`), disposable domains (`400
/// email_domain_not_allowed`) and the per-address limit (`429
/// too_many_registrations`). The per-address count is taken only once the role
/// is known, because the sign-in page first asks without a role.
pub async fn google_auth(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    Json(req): Json<GoogleAuthRequest>,
) -> Result<Json<AuthResponse>, (StatusCode, Json<AuthErrorBody>)> {
    let server_error = || api_error(StatusCode::INTERNAL_SERVER_ERROR, "server_error");

    let Some(verifier) = state.google.as_ref() else {
        return Err(api_error(StatusCode::NOT_FOUND, "not_found"));
    };

    let credential = req.credential.trim();
    if credential.is_empty() {
        return Err(api_error(StatusCode::UNAUTHORIZED, "invalid_google_token"));
    }

    let identity = verifier.verify_id_token(credential).await.map_err(|e| {
        tracing::debug!(error = %e, "google token verification failed");
        api_error(StatusCode::UNAUTHORIZED, "invalid_google_token")
    })?;

    let mut tx = state.db.begin().await.map_err(|_| server_error())?;

    // 1) Existing Google-linked user
    let by_sub: Option<(Uuid, String, Option<String>, bool)> = sqlx::query_as(
        "SELECT id, role::text, timezone, true FROM users WHERE google_sub = $1",
    )
    .bind(&identity.sub)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| server_error())?;

    // 2) Same e-mail (linked only when it has no Google subject yet)
    let by_email: Option<(Uuid, String, Option<String>, bool)> = if by_sub.is_none() {
        sqlx::query_as(
            "SELECT id, role::text, timezone, google_sub IS NOT NULL FROM users WHERE lower(trim(email)) = $1",
        )
            .bind(&identity.email)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| server_error())?
    } else {
        None
    };

    let known = |row: &Option<(Uuid, String, Option<String>, bool)>| {
        row.as_ref().map(|(id, role, _, linked)| KnownAccount {
            id: *id,
            role: role.clone(),
            google_linked: *linked,
        })
    };
    let decision = google_sign_in_decision(&identity, known(&by_sub), known(&by_email))
        .map_err(|code| match code {
            "admin_password_only" => {
                tracing::warn!("google sign-in refused for an admin account");
                api_error(StatusCode::FORBIDDEN, code)
            }
            "account_linked_elsewhere" => {
                tracing::warn!("google sign-in refused: the account with this e-mail is linked to another Google account");
                api_error(StatusCode::CONFLICT, code)
            }
            _ => api_error(StatusCode::UNAUTHORIZED, code),
        })?;

    let client_tz = optional_valid_timezone(req.timezone.as_deref());

    let (user_id, role, is_new) = match decision {
        GoogleSignIn::SignIn(acc) => {
            let existing_tz = by_sub.as_ref().and_then(|(_, _, tz, _)| tz.clone());
            if existing_tz.is_none() {
                if let Some(ref tz) = client_tz {
                    let _ = sqlx::query(
                        "UPDATE users SET timezone = $1 WHERE id = $2 AND timezone IS NULL",
                    )
                    .bind(tz)
                    .bind(acc.id)
                    .execute(&mut *tx)
                    .await;
                }
            }
            // A password left over from before the account used Google stops
            // working (plan 4.8): a leaked old password cannot be used later.
            sqlx::query("UPDATE users SET password_hash = NULL WHERE id = $1 AND password_hash IS NOT NULL")
                .bind(acc.id)
                .execute(&mut *tx)
                .await
                .map_err(|_| server_error())?;
            (acc.id, acc.role, false)
        }
        GoogleSignIn::Link(acc) => {
            // `google_sub IS NULL` again here: another request may have linked
            // the account since it was read.
            let linked = sqlx::query(
                "UPDATE users SET google_sub = $1, password_hash = NULL, \
                 email_verified_at = COALESCE(email_verified_at, NOW()), \
                 timezone = CASE WHEN timezone IS NULL THEN $3 ELSE timezone END \
                 WHERE id = $2 AND google_sub IS NULL",
            )
            .bind(&identity.sub)
            .bind(acc.id)
            .bind(&client_tz)
            .execute(&mut *tx)
            .await
            .map_err(|_| server_error())?
            .rows_affected();
            if linked != 1 {
                return Err(api_error(StatusCode::CONFLICT, "account_linked_elsewhere"));
            }
            (acc.id, acc.role, false)
        }
        GoogleSignIn::SignUp => {
            // 3) Create new user — sign-up controls, then role required
            check_signup_open(&state, &mut *tx).await?;

            let role = match req.role.as_deref().map(str::trim) {
                None | Some("") => {
                    return Err(api_error(StatusCode::BAD_REQUEST, "role_required"));
                }
                Some("teacher") => {
                    // AF-019 (S7), AF-022: students only; the admin adds teachers.
                    return Err(api_error(StatusCode::FORBIDDEN, "teacher_signup_closed"));
                }
                Some("student") => "student".to_string(),
                Some(_) => {
                    return Err(api_error(StatusCode::BAD_REQUEST, "invalid_role"));
                }
            };

            if is_disposable_email(&identity.email) {
                return Err(api_error(StatusCode::BAD_REQUEST, "email_domain_not_allowed"));
            }

            check_signup_rate(&state, ip)?;

            let demo = validate_demographics(&DemographicsInput {
                gender: req.gender.clone(),
                birth_year: req.birth_year,
                country_code: req.country_code.clone(),
            })
            .map_err(|_| api_error(StatusCode::BAD_REQUEST, "invalid_demographics"))?;
            check_signup_demographics(&mut *tx, &demo).await?;

            let user_id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO users (id, name, email, password_hash, role, google_sub, email_verified_at, \
                 gender, birth_year, country_code, country, timezone) \
                 VALUES ($1, $2, $3, NULL, $4::user_role, $5, NOW(), $6, $7, $8, $8, $9)",
            )
            .bind(user_id)
            .bind(&identity.name)
            .bind(&identity.email)
            .bind(&role)
            .bind(&identity.sub)
            .bind(&demo.gender)
            .bind(demo.birth_year)
            .bind(&demo.country_code)
            .bind(&client_tz)
            .execute(&mut *tx)
            .await
            .map_err(|e| {
                tracing::warn!(error = %e, "google signup insert failed");
                api_error(StatusCode::CONFLICT, "conflict")
            })?;
            (user_id, role, true)
        }
    };

    let _ = sqlx::query(
        "UPDATE users SET prev_seen_at = last_seen_at, last_seen_at = NOW() WHERE id = $1",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await;

    tx.commit().await.map_err(|_| server_error())?;

    let token =
        jwt::create_token(user_id, &role, &state.config.jwt_secret).map_err(|_| server_error())?;

    let user = load_user_response(&state.db, user_id)
        .await
        .map_err(|_| server_error())?;

    if is_new {
        crate::services::product_events::track(
            &state.db,
            "user_registered",
            Some(user_id),
            Some(role.as_str()),
            serde_json::json!({ "method": "google" }),
        )
        .await;
    }

    Ok(Json(AuthResponse {
        token,
        user,
        is_new: if is_new { Some(true) } else { None },
    }))
}

#[derive(Serialize)]
pub struct WhatsNewResponse {
    pub since: Option<DateTime<Utc>>,
    pub new_recitations: i64,
    pub new_enrollments: i64,
    pub completed_sessions: i64,
    pub pending_requests: i64,
}

pub async fn whats_new(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<WhatsNewResponse>, StatusCode> {
    let prev: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT prev_seen_at FROM users WHERE id = $1")
        .bind(auth.id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some(since) = prev else {
        return Ok(Json(WhatsNewResponse {
            since: None,
            new_recitations: 0,
            new_enrollments: 0,
            completed_sessions: 0,
            pending_requests: 0,
        }));
    };

    // Figures per role (study 6.4: a supervisor gets the teacher arm over her scope).
    let (recitations, enrollments, sessions_completed, pending) = match auth.role {
        Role::Teacher => {
            let r: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM recitations WHERE teacher_id = $1 AND created_at > $2",
            )
            .bind(auth.id)
            .bind(since)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
            let e: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM enrollments e JOIN rooms r ON r.id = e.room_id \
                 WHERE r.teacher_id = $1 AND e.enrolled_at > $2 AND e.status = 'approved'",
            )
            .bind(auth.id)
            .bind(since)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
            let s: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM sessions WHERE room_id IN (SELECT id FROM rooms WHERE teacher_id = $1) \
                 AND status::text = 'completed' AND scheduled_at > $2",
            )
            .bind(auth.id)
            .bind(since)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
            let p: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM enrollments e JOIN rooms r ON r.id = e.room_id \
                 WHERE r.teacher_id = $1 AND e.enrolled_at > $2 AND e.status = 'pending'",
            )
            .bind(auth.id)
            .bind(since)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
            (r, e, s, p)
        }
        // The teacher's figures over her scope (her own halaqat and her
        // teachers').
        Role::Supervisor => {
            let actor = auth.actor();
            let rscope = crate::authz::supervisor_scope_sql("r.teacher_id", "$1");
            let r: i64 = sqlx::query_scalar(&format!(
                "SELECT COUNT(*)::bigint FROM recitations WHERE {} AND created_at > $2",
                crate::authz::record_scope_sql(actor, "recitations.", "$1")
            ))
            .bind(auth.id)
            .bind(since)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
            let e: i64 = sqlx::query_scalar(&format!(
                "SELECT COUNT(*)::bigint FROM enrollments e JOIN rooms r ON r.id = e.room_id \
                 WHERE {rscope} AND e.enrolled_at > $2 AND e.status = 'approved'"
            ))
            .bind(auth.id)
            .bind(since)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
            let s: i64 = sqlx::query_scalar(&format!(
                "SELECT COUNT(*)::bigint FROM sessions WHERE room_id IN (SELECT r.id FROM rooms r WHERE {rscope}) \
                 AND status::text = 'completed' AND scheduled_at > $2"
            ))
            .bind(auth.id)
            .bind(since)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
            let p: i64 = sqlx::query_scalar(&format!(
                "SELECT COUNT(*)::bigint FROM enrollments e JOIN rooms r ON r.id = e.room_id \
                 WHERE {rscope} AND e.enrolled_at > $2 AND e.status = 'pending'"
            ))
            .bind(auth.id)
            .bind(since)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
            (r, e, s, p)
        }
        Role::Student => {
            let r: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM recitations WHERE student_id = $1 AND created_at > $2",
            )
            .bind(auth.id)
            .bind(since)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
            let s: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM session_attendance sa JOIN sessions ses ON ses.id = sa.session_id \
                 WHERE sa.student_id = $1 AND sa.attended = true AND ses.status::text = 'completed' AND ses.scheduled_at > $2",
            )
            .bind(auth.id)
            .bind(since)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
            (r, 0, s, 0)
        }
        Role::Admin | Role::PlatformStaff => (0, 0, 0, 0),
    };

    Ok(Json(WhatsNewResponse {
        since: Some(since),
        new_recitations: recitations,
        new_enrollments: enrollments,
        completed_sessions: sessions_completed,
        pending_requests: pending,
    }))
}

pub async fn me(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<MeResponse>, StatusCode> {
    let user = load_user_response(&state.db, auth.id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let entitlements = state
        .entitlements
        .resolve(&EntitlementContext {
            user_id: auth.id,
            role: auth.role.key().to_string(),
        })
        .await;
    Ok(Json(MeResponse {
        user,
        entitlements,
    }))
}

#[derive(Deserialize)]
pub struct UpdateProfileRequest {
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub timezone: Option<String>,
}

/// `PUT /api/auth/me`: name, e-mail and timezone. The e-mail of an account
/// linked to Google comes from Google, so an account with a Google link cannot
/// change it (`400 email_managed_by_google`): otherwise someone could put
/// another person's address on their own account and receive that person in
/// it at their first Google sign-in. AF-031 (plan 3.3): whatever the role,
/// also an admin linked to Google by `promote-admin`. A changed e-mail is no longer
/// verified, and verification links sent to the old address stop working.
pub async fn update_profile(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<UpdateProfileRequest>,
) -> Result<Json<UserResponse>, StatusError> {
    let name = validate_display_name(&req.name)
        .map_err(|code| StatusError::new(StatusCode::BAD_REQUEST, code))?;
    let name = name.as_str();
    let email = req.email.trim().to_lowercase();
    if email.is_empty() {
        return Err(StatusCode::BAD_REQUEST.into());
    }

    let timezone = match req.timezone.as_deref() {
        None => None,
        Some(s) if s.trim().is_empty() => None,
        Some(s) => Some(validate_iana_timezone(s.trim()).ok_or(StatusCode::BAD_REQUEST)?.to_string()),
    };

    let existing_lower = auth.email.trim().to_lowercase();
    let email_changes = email != existing_lower;
    if email_changes {
        // A Google-linked account's e-mail comes from Google, whatever the
        // role (AF-031: the admin's exemption is gone).
        let google_linked: bool =
            sqlx::query_scalar("SELECT google_sub IS NOT NULL FROM users WHERE id = $1")
                .bind(auth.id)
                .fetch_one(&state.db)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if google_linked {
            return Err(StatusError::new(StatusCode::BAD_REQUEST, "email_managed_by_google"));
        }
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM users WHERE lower(trim(email)) = $1 AND id <> $2)",
        )
        .bind(&email)
        .bind(auth.id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if exists {
            return Err(StatusCode::CONFLICT.into());
        }
    }

    let mut tx = state.db.begin().await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    // AF-017: a user with the four name parts keeps the derived short name.
    sqlx::query(&format!(
        "UPDATE users SET name = {name}, email = $2, \
         email_verified_at = CASE WHEN lower(trim(email)) = $2 THEN email_verified_at ELSE NULL END, \
         timezone = CASE WHEN $4::text IS NOT NULL THEN $4 ELSE timezone END \
         WHERE id = $3",
        name = crate::name_parts::sql_derived_name("$1")
    ))
    .bind(name)
    .bind(&email)
    .bind(auth.id)
    .bind(&timezone)
    .execute(&mut *tx)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if email_changes {
        invalidate_verification_tokens(&mut *tx, auth.id)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        // AF-019 phase 2: her own e-mail change is audited too.
        crate::audit::record(
            &mut tx,
            crate::audit::Who::from(&auth),
            crate::audit::Action::UserEmailChanged,
            crate::audit::Target::user(auth.id, &email),
            serde_json::json!({ "from": auth.email, "to": email }),
            crate::audit::known_ip(ip),
        )
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    tx.commit().await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    load_user_response(&state.db, auth.id)
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into())
}

#[derive(Deserialize)]
pub struct UpdateAuthProfileRequest {
    pub name: String,
    #[serde(default)]
    pub gender: Option<String>,
    #[serde(default)]
    pub birth_year: Option<i16>,
    #[serde(default)]
    pub country_code: Option<String>,
    #[serde(default)]
    pub timezone: Option<String>,
}

/// `PUT /api/auth/profile` — update display name + optional soft demographics.
pub async fn update_auth_profile(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<UpdateAuthProfileRequest>,
) -> Result<Json<UserResponse>, StatusError> {
    let name = validate_display_name(&req.name)
        .map_err(|code| StatusError::new(StatusCode::BAD_REQUEST, code))?;
    let name = name.as_str();

    let demo = validate_demographics(&DemographicsInput {
        gender: req.gender,
        birth_year: req.birth_year,
        country_code: req.country_code,
    })?;

    // AF-020: Oman only and the male switch, for everyone but admins.
    let is_admin = !crate::authz::profile_rules_apply(auth.role);
    crate::profile_policy::check_country(demo.country_code.as_deref(), is_admin)
        .map_err(|code| StatusError::new(StatusCode::BAD_REQUEST, code))?;
    if demo.gender.as_deref() == Some("male") && !is_admin {
        let stored: Option<String> = sqlx::query_scalar("SELECT gender FROM users WHERE id = $1")
            .bind(auth.id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        crate::app_settings::check_gender_write(&state.db, Some("male"), stored.as_deref(), false)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .map_err(|code| StatusError::new(StatusCode::BAD_REQUEST, code))?;
    }

    let timezone = match req.timezone.as_deref() {
        None => None,
        Some(s) if s.trim().is_empty() => None,
        Some(s) => Some(validate_iana_timezone(s.trim()).ok_or(StatusCode::BAD_REQUEST)?.to_string()),
    };

    // AF-017: a user with the four name parts keeps the derived short name.
    sqlx::query(&format!(
        "UPDATE users SET name = {name}, gender = $2, birth_year = $3, country_code = $4, \
         country = CASE WHEN $4::char(2) IS NOT NULL THEN $4 ELSE country END, \
         timezone = CASE WHEN $6::text IS NOT NULL THEN $6 ELSE timezone END \
         WHERE id = $5",
        name = crate::name_parts::sql_derived_name("$1")
    ))
    .bind(name)
    .bind(&demo.gender)
    .bind(demo.birth_year)
    .bind(&demo.country_code)
    .bind(auth.id)
    .bind(&timezone)
    .execute(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    load_user_response(&state.db, auth.id)
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into())
}

#[derive(Deserialize)]
pub struct ChangePasswordRequest {
    #[serde(default)]
    pub current_password: Option<String>,
    pub new_password: String,
}

/// `PUT /api/auth/password`: change one's own password. Only roles in
/// `PASSWORD_LOGIN_ROLES` may: for anyone else a password would not work.
/// AF-031 (plan 3.3): only an account that already has a password, checked
/// against the current one. An account without one (Google only) gets `403
/// password_not_set`: a stolen session of a Google-linked admin cannot add
/// a password and keep the account after the Google session is revoked.
pub async fn change_password(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<ChangePasswordRequest>,
) -> Result<StatusCode, (StatusCode, Json<ApiMessage>)> {
    if !state.config.password_login_allowed(auth.role.key()) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ApiMessage {
                message: "Sign in with Google",
                code: "use_google_login",
            }),
        ));
    }

    if req.new_password.len() < 8 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "كلمة المرور قصيرة",
                code: "weak_password",
            }),
        ));
    }

    let hash: Option<String> = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(auth.id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiMessage {
                    message: "خطأ في الخادم",
                    code: "server_error",
                }),
            )
        })?;

    let Some(ref existing) = hash else {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ApiMessage {
                message: "Sign in with Google",
                code: "password_not_set",
            }),
        ));
    };
    let current = req.current_password.as_deref().unwrap_or("");
    if !password::verify_password(current, existing).unwrap_or(false) {
        // Use 400 (not 401) so the client does not clear the session / redirect to login.
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "كلمة المرور الحالية غير صحيحة",
                code: "wrong_password",
            }),
        ));
    }

    let new_hash = password::hash_password(&req.new_password).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMessage {
                message: "خطأ في الخادم",
                code: "server_error",
            }),
        )
    })?;

    sqlx::query("UPDATE users SET password_hash = $1 WHERE id = $2")
        .bind(&new_hash)
        .bind(auth.id)
        .execute(&state.db)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiMessage {
                    message: "خطأ في الخادم",
                    code: "server_error",
                }),
            )
        })?;

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
pub struct OkResponse {
    pub ok: bool,
}

#[derive(Serialize)]
pub struct ResendVerificationResponse {
    pub ok: bool,
    /// True when a new verification email was queued (false if already verified or rate-limited).
    pub queued: bool,
}

#[derive(Deserialize)]
pub struct VerifyEmailRequest {
    pub token: String,
}

pub async fn verify_email(
    State(state): State<AppState>,
    Json(req): Json<VerifyEmailRequest>,
) -> Result<Json<OkResponse>, StatusCode> {
    let token = req.token.trim();
    if token.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }

    let user_id = consume_verification_token(&state.db, token)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some(user_id) = user_id else {
        return Err(StatusCode::BAD_REQUEST);
    };

    sqlx::query("UPDATE users SET email_verified_at = NOW() WHERE id = $1")
        .bind(user_id)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(OkResponse { ok: true }))
}

pub async fn resend_verification(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<ResendVerificationResponse>, StatusCode> {
    let row: (Option<DateTime<Utc>>, String, String) = sqlx::query_as(
        "SELECT email_verified_at, email, preferred_language FROM users WHERE id = $1",
    )
    .bind(auth.id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if row.0.is_some() {
        return Ok(Json(ResendVerificationResponse { ok: true, queued: false }));
    }

    if recent_verification_token_exists(&state.db, auth.id, 60)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    {
        return Ok(Json(ResendVerificationResponse { ok: true, queued: false }));
    }

    invalidate_verification_tokens(&state.db, auth.id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let queued = match enqueue_welcome_verify(&state, auth.id, &auth.name, &row.1, &row.2).await {
        Ok(queued) => queued,
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.id, "failed to enqueue verification email");
            return Err(StatusCode::INTERNAL_SERVER_ERROR);
        }
    };

    Ok(Json(ResendVerificationResponse { ok: true, queued }))
}

#[derive(Deserialize)]
pub struct ForgotPasswordRequest {
    pub email: String,
    #[serde(default = "default_locale")]
    pub locale: String,
}

#[derive(Serialize)]
pub struct ForgotPasswordResponse {
    pub message: &'static str,
}

pub async fn forgot_password(
    State(state): State<AppState>,
    Json(req): Json<ForgotPasswordRequest>,
) -> Json<ForgotPasswordResponse> {
    let email = req.email.trim().to_lowercase();
    let locale = normalize_locale(&req.locale);

    if !email.is_empty() {
        let user: Option<(Uuid, String, String)> = sqlx::query_as(
            "SELECT id, name, role::text FROM users              WHERE lower(trim(email)) = $1 AND password_hash IS NOT NULL",
        )
        .bind(&email)
        .fetch_optional(&state.db)
        .await
        .unwrap_or(None);

        // Roles that sign in with Google get no reset e-mail; the answer is the
        // same either way, so it does not tell who has an account.
        let user = user.filter(|(_, _, role)| state.config.password_login_allowed(role));

        if let Some((user_id, name, _)) = user {
            if let Ok(reset_token) = create_reset_token(&state.db, user_id).await {
                let reset_url = format!(
                    "{}/reset-password/{reset_token}",
                    state.config.app_base_url.trim_end_matches('/')
                );
                let vars = TemplateVars::new()
                    .with("name", name)
                    .with("reset_url", reset_url);
                let _ = enqueue(
                    &state.db,
                    &state.config,
                    "password_reset",
                    locale,
                    &email,
                    Some(user_id),
                    vars,
                )
                .await;
            }
        }
    }

    Json(ForgotPasswordResponse {
        message: "If an account exists for that email, a reset link has been sent.",
    })
}

#[derive(Deserialize)]
pub struct ResetPasswordRequest {
    pub token: String,
    pub new_password: String,
}

pub async fn reset_password(
    State(state): State<AppState>,
    Json(req): Json<ResetPasswordRequest>,
) -> Result<Json<OkResponse>, (StatusCode, Json<ApiMessage>)> {
    if req.new_password.len() < 8 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "كلمة المرور قصيرة",
                code: "weak_password",
            }),
        ));
    }

    let token = req.token.trim();
    if token.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "Invalid token",
                code: "invalid_token",
            }),
        ));
    }

    let user_id = consume_reset_token(&state.db, token)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiMessage {
                    message: "خطأ في الخادم",
                    code: "server_error",
                }),
            )
        })?;

    let Some(user_id) = user_id else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "Invalid or expired token",
                code: "invalid_token",
            }),
        ));
    };

    // A link sent before password sign-in was limited to staff does not give
    // a Google-only role a password. AF-031 (plan 3.3): nor an account that
    // has no password any more (linked to Google since the link was sent).
    let role: Option<String> = sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1 AND password_hash IS NOT NULL")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiMessage {
                    message: "خطأ في الخادم",
                    code: "server_error",
                }),
            )
        })?;
    if !role.is_some_and(|r| state.config.password_login_allowed(&r)) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ApiMessage {
                message: "Sign in with Google",
                code: "use_google_login",
            }),
        ));
    }

    let new_hash = password::hash_password(&req.new_password).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMessage {
                message: "خطأ في الخادم",
                code: "server_error",
            }),
        )
    })?;

    sqlx::query("UPDATE users SET password_hash = $1 WHERE id = $2")
        .bind(&new_hash)
        .bind(user_id)
        .execute(&state.db)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiMessage {
                    message: "خطأ في الخادم",
                    code: "server_error",
                }),
            )
        })?;

    invalidate_reset_tokens(&state.db, user_id)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiMessage {
                    message: "خطأ في الخادم",
                    code: "server_error",
                }),
            )
        })?;

    Ok(Json(OkResponse { ok: true }))
}

#[cfg(test)]
mod google_sign_in_tests {
    use super::*;
    use crate::auth::GoogleIdentity;

    /// A Google identity as the verifier returns it after checking the token
    /// (signature, audience, issuer, expiry, verified e-mail).
    fn verified(email: &str) -> GoogleIdentity {
        GoogleIdentity { sub: "google-sub-1".into(), email: email.into(), name: "Someone".into() }
    }

    fn acc(role: &str) -> KnownAccount {
        KnownAccount { id: Uuid::nil(), role: role.into(), google_linked: false }
    }

    fn linked(role: &str) -> KnownAccount {
        KnownAccount { google_linked: true, ..acc(role) }
    }

    #[test]
    fn admin_email_is_never_linked() {
        let d = google_sign_in_decision(&verified("admin@example.com"), None, Some(acc("admin")));
        assert_eq!(d, Err("admin_password_only"));
    }

    /// AF-031 (plan 3.5): an admin found by her Google subject (linked by
    /// `promote-admin`) signs in; this replaces AF-012's refusal.
    #[test]
    fn admin_found_by_subject_signs_in() {
        let d = google_sign_in_decision(&verified("admin@example.com"), Some(linked("admin")), None);
        assert_eq!(d, Ok(GoogleSignIn::SignIn(linked("admin"))));
    }

    /// AF-031: found only by e-mail, an admin is refused whether her account
    /// has no Google link or one to another Google subject; platform staff
    /// are linked like any invited account; an unknown role is refused.
    #[test]
    fn sign_in_decisions_for_the_new_roles() {
        assert_eq!(
            google_sign_in_decision(&verified("admin@example.com"), None, Some(linked("admin"))),
            Err("admin_password_only")
        );
        assert_eq!(
            google_sign_in_decision(&verified("s@example.com"), None, Some(acc("platform_staff"))),
            Ok(GoogleSignIn::Link(acc("platform_staff")))
        );
        assert_eq!(
            google_sign_in_decision(&verified("s@example.com"), Some(linked("platform_staff")), None),
            Ok(GoogleSignIn::SignIn(linked("platform_staff")))
        );
        assert_eq!(
            google_sign_in_decision(&verified("s@example.com"), None, Some(linked("platform_staff"))),
            Err("account_linked_elsewhere")
        );
        assert_eq!(
            google_sign_in_decision(&verified("x@example.com"), None, Some(acc("owner"))),
            Err("admin_password_only")
        );
    }

    #[test]
    fn teachers_and_students_sign_in_or_link() {
        for role in ["teacher", "student", "supervisor", "platform_staff"] {
            assert_eq!(
                google_sign_in_decision(&verified("t@example.com"), Some(acc(role)), None),
                Ok(GoogleSignIn::SignIn(acc(role)))
            );
            assert_eq!(
                google_sign_in_decision(&verified("t@example.com"), None, Some(acc(role))),
                Ok(GoogleSignIn::Link(acc(role)))
            );
        }
    }

    #[test]
    fn account_linked_to_another_google_account_is_not_relinked() {
        for role in ["teacher", "student"] {
            assert_eq!(
                google_sign_in_decision(&verified("t@example.com"), None, Some(linked(role))),
                Err("account_linked_elsewhere")
            );
        }
        // Admins keep their own answer.
        assert_eq!(
            google_sign_in_decision(&verified("a@example.com"), None, Some(linked("admin"))),
            Err("admin_password_only")
        );
        // Found by subject: signs in as before.
        assert_eq!(
            google_sign_in_decision(&verified("t@example.com"), Some(linked("student")), None),
            Ok(GoogleSignIn::SignIn(linked("student")))
        );
    }

    #[test]
    fn unknown_identity_signs_up() {
        assert_eq!(
            google_sign_in_decision(&verified("new@example.com"), None, None),
            Ok(GoogleSignIn::SignUp)
        );
    }

    #[test]
    fn identity_without_email_is_refused() {
        assert_eq!(
            google_sign_in_decision(&verified(" "), None, None),
            Err("invalid_google_token")
        );
    }
}
