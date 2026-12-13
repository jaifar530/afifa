// SPDX-License-Identifier: AGPL-3.0-or-later
//! HTTP handlers for AF-009. The only Google call made inside a request is the
//! one-time code exchange in [`connect_calendar`] (the code expires in minutes
//! and the answer decides what the user sees); every Calendar write goes
//! through the outbox in [`super::sync`].

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use super::config::TOKEN_KEY_VERSION;
use super::oauth::{self, OAuthError};
use super::sync::{self, VENUE_LIVEKIT, VENUE_MEET};
use super::{crypto, http_client};
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::{self, Permission};

type ApiResult<T> = Result<T, (StatusCode, Json<Value>)>;

/// Error body. `error` is the AF-009 contract; `code` matches the rest of the API.
fn err(status: StatusCode, code: &str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "error": code, "code": code })))
}

fn server_error<E: std::fmt::Display>(e: E) -> (StatusCode, Json<Value>) {
    tracing::error!(error = %e, "google handler failed");
    err(StatusCode::INTERNAL_SERVER_ERROR, "server_error")
}

/// AF-019: `403 forbidden` unless the role has the permission
/// (`CalendarConnect`: teachers and admins, not students (D2); `GoogleAdmin`).
fn require(auth: &AuthenticatedUser, p: Permission) -> ApiResult<()> {
    if auth.can(p) {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "forbidden"))
    }
}

// ───────────────────────── connect / status / disconnect ─────────────────────────

#[derive(Deserialize)]
pub struct ConnectRequest {
    pub code: String,
}

#[derive(Serialize, sqlx::FromRow)]
struct CredentialStatusRow {
    status: String,
    google_email: Option<String>,
    scopes: String,
    connected_at: DateTime<Utc>,
    last_refresh_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    paused_until: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
pub struct CalendarStatusResponse {
    /// Calendar sync is configured and switched on.
    pub enabled: bool,
    /// Google Meet can be chosen as a venue.
    pub meet_enabled: bool,
    pub connected: bool,
    /// `active` | `error` (reconnect needed); null when not connected.
    pub status: Option<String>,
    pub google_email: Option<String>,
    pub connected_at: Option<DateTime<Utc>>,
    pub last_sync_at: Option<DateTime<Utc>>,
    /// `invalid_grant`, `quota_exceeded`, `unauthorized`, `token_key_mismatch` ...
    pub last_error: Option<String>,
    /// Set for an hour after Google's calendar usage limit was hit.
    pub paused_until: Option<DateTime<Utc>>,
    pub pending_jobs: i64,
    pub failed_jobs: i64,
}

async fn status_for(state: &AppState, user_id: Uuid) -> ApiResult<CalendarStatusResponse> {
    let cfg = &state.config.google;
    let row: Option<CredentialStatusRow> = sqlx::query_as(
        "SELECT status, google_email, scopes, connected_at, last_refresh_at, last_error, paused_until \
         FROM google_credentials WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(server_error)?;
    let (pending, failed, last_sync): (i64, i64, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT COUNT(*) FILTER (WHERE status IN ('queued', 'running'))::bigint, \
                COUNT(*) FILTER (WHERE status = 'failed' AND created_at > now() - interval '7 days')::bigint, \
                MAX(finished_at) FILTER (WHERE status = 'done') \
         FROM calendar_sync_jobs WHERE organizer_id = $1",
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .map_err(server_error)?;
    let connected = row.as_ref().map(|r| r.status != "revoked").unwrap_or(false);
    Ok(CalendarStatusResponse {
        enabled: cfg.calendar_ready(),
        meet_enabled: cfg.meet_ready(),
        connected,
        status: row.as_ref().map(|r| r.status.clone()),
        google_email: row.as_ref().and_then(|r| r.google_email.clone()),
        connected_at: row.as_ref().map(|r| r.connected_at),
        last_sync_at: last_sync.or(row.as_ref().and_then(|r| r.last_refresh_at)),
        last_error: row.as_ref().and_then(|r| r.last_error.clone()),
        paused_until: row.as_ref().and_then(|r| r.paused_until).filter(|p| *p > Utc::now()),
        pending_jobs: pending,
        failed_jobs: failed,
    })
}

/// `GET /api/google/calendar/status`
pub async fn calendar_status(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> ApiResult<Json<CalendarStatusResponse>> {
    require(&auth, Permission::CalendarConnect)?;
    Ok(Json(status_for(&state, auth.id).await?))
}

/// `POST /api/google/calendar/connect` with `{"code": "<one-time code>"}`.
/// Needs `X-Requested-With: XmlHttpRequest` (Google's code-model CSRF guard).
pub async fn connect_calendar(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    headers: HeaderMap,
    Json(req): Json<ConnectRequest>,
) -> ApiResult<Json<CalendarStatusResponse>> {
    require(&auth, Permission::CalendarConnect)?;
    let cfg = &state.config.google;
    if !cfg.calendar_ready() {
        return Err(err(StatusCode::CONFLICT, "google_calendar_disabled"));
    }
    let xrw = headers
        .get("x-requested-with")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !xrw.eq_ignore_ascii_case("XmlHttpRequest") {
        return Err(err(StatusCode::BAD_REQUEST, "requested_with_required"));
    }
    let code = req.code.trim();
    if code.is_empty() || code.len() > 2048 {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_code"));
    }

    let tokens = match oauth::exchange_code(http_client(), cfg, code).await {
        Ok(t) => t,
        Err(OAuthError::InvalidGrant) => return Err(err(StatusCode::BAD_REQUEST, "invalid_code")),
        Err(OAuthError::Rejected(e)) => {
            tracing::warn!(error = %e, "Google refused the code exchange");
            return Err(err(StatusCode::BAD_GATEWAY, "google_rejected"));
        }
        Err(OAuthError::Transient(e)) => {
            tracing::warn!(error = %e, "Google token endpoint unavailable");
            return Err(err(StatusCode::BAD_GATEWAY, "google_unavailable"));
        }
    };
    if !oauth::scope_contains_calendar(tokens.scope.as_deref()) {
        // The user unticked the calendar permission: store nothing.
        return Err(err(StatusCode::BAD_REQUEST, "calendar_scope_missing"));
    }
    let key = cfg.token_key.expect("calendar_ready checks the key");
    let identity = tokens.id_token.as_deref().and_then(oauth::id_token_identity);
    let (google_sub, google_email) = match identity {
        Some((sub, email)) => (Some(sub), email),
        None => (None, None),
    };
    let scopes = tokens.scope.clone().unwrap_or_default();

    let mut tx = state.db.begin().await.map_err(server_error)?;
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
    sqlx::query("INSERT INTO google_calendar_grants (user_id) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(auth.id)
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
    // A revocation still waiting would cancel this new grant at Google.
    sqlx::query("DELETE FROM google_token_revocations WHERE user_id = $1")
        .bind(auth.id)
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
    sync::enqueue_backfill(&mut *tx, auth.id).await.map_err(server_error)?;
    tx.commit().await.map_err(server_error)?;

    Ok(Json(status_for(&state, auth.id).await?))
}

/// `DELETE /api/google/calendar`: revoke (through the worker) and delete.
/// Existing events stay in Google; nothing is synced any more. The teacher's
/// Google Meet rooms go back to the Afifa audio room
/// ([`sync::revert_meet_venues`]).
pub async fn disconnect_calendar(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> ApiResult<StatusCode> {
    require(&auth, Permission::CalendarConnect)?;
    let mut tx = state.db.begin().await.map_err(server_error)?;
    sync::queue_revocation_for_user(&mut tx, auth.id)
        .await
        .map_err(server_error)?;
    tx.commit().await.map_err(server_error)?;
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────── venue ─────────────────────────

#[derive(Deserialize)]
pub struct VenueRequest {
    pub venue: String,
}

#[derive(Serialize)]
pub struct VenueResponse {
    pub room_id: Uuid,
    pub venue: String,
}

/// `PUT /api/rooms/{id}/venue` with `{"venue": "livekit" | "google_meet"}`.
pub async fn set_room_venue(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
    Json(req): Json<VenueRequest>,
) -> ApiResult<Json<VenueResponse>> {
    let venue = req.venue.trim();
    if venue != VENUE_LIVEKIT && venue != VENUE_MEET {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_venue"));
    }
    let row: Option<(Uuid, String)> = sqlx::query_as("SELECT teacher_id, delivery_mode FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&state.db)
        .await
        .map_err(server_error)?;
    let Some((teacher_id, delivery_mode)) = row else {
        return Err(err(StatusCode::NOT_FOUND, "not_found"));
    };
    // 403 (no teacher switch refuses an edit), 404 outside a supervisor's
    // scope, `permission_disabled` for a supervisor on her teacher's halaqah
    // with `supervisor_manage` off (phase 5).
    if let Err(refused) =
        authz::check_room(&state.db, auth.actor(), Permission::RoomEdit, teacher_id).await
    {
        return Err(match refused {
            authz::Refused::Status(StatusCode::NOT_FOUND) => err(StatusCode::NOT_FOUND, "not_found"),
            authz::Refused::Status(StatusCode::INTERNAL_SERVER_ERROR) => {
                err(StatusCode::INTERNAL_SERVER_ERROR, "server_error")
            }
            authz::Refused::Disabled => (StatusCode::FORBIDDEN, Json(authz::refusal::disabled_body())),
            authz::Refused::Status(_) => err(StatusCode::FORBIDDEN, "forbidden"),
        });
    }
    if venue == VENUE_MEET {
        // AF-024 (B9): a حضوري series has no Meet (nor a Meet link in the
        // calendar invite).
        if delivery_mode == crate::courses::DELIVERY_IN_PERSON {
            return Err(err(StatusCode::CONFLICT, crate::courses::CODE_IN_PERSON));
        }
        if !state.config.google.meet_ready() {
            return Err(err(StatusCode::CONFLICT, "google_meet_disabled"));
        }
        let connected: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM google_credentials WHERE user_id = $1 AND status = 'active')",
        )
        .bind(teacher_id)
        .fetch_one(&state.db)
        .await
        .map_err(server_error)?;
        if !connected {
            return Err(err(StatusCode::CONFLICT, "calendar_not_connected"));
        }
    }
    let mut tx = state.db.begin().await.map_err(server_error)?;
    sqlx::query("UPDATE rooms SET venue = $2 WHERE id = $1")
        .bind(room_id)
        .bind(venue)
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
    sync::enqueue_room_sync(&mut *tx, room_id).await.map_err(server_error)?;
    tx.commit().await.map_err(server_error)?;
    Ok(Json(VenueResponse {
        room_id,
        venue: venue.to_string(),
    }))
}

#[derive(Deserialize)]
pub struct SessionVenueRequest {
    /// `livekit` | `google_meet`; `null` = follow the room's venue.
    pub venue: Option<String>,
}

#[derive(Serialize)]
pub struct SessionVenueResponse {
    pub session_id: Uuid,
    /// The override stored on the session (null = room's venue).
    pub venue_override: Option<String>,
    /// The venue that applies now.
    pub venue: String,
}

/// `PUT /api/sessions/{id}/venue`: per-session override of the room's venue (D11).
pub async fn set_session_venue(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(session_id): Path<Uuid>,
    Json(req): Json<SessionVenueRequest>,
) -> ApiResult<Json<SessionVenueResponse>> {
    let venue = req.venue.as_deref().map(str::trim).filter(|v| !v.is_empty());
    if let Some(v) = venue {
        if v != VENUE_LIVEKIT && v != VENUE_MEET {
            return Err(err(StatusCode::BAD_REQUEST, "invalid_venue"));
        }
    }
    let row: Option<(Uuid, Uuid, String, String, String)> = sqlx::query_as(
        "SELECT s.room_id, r.teacher_id, s.status::text, r.venue, r.delivery_mode FROM sessions s JOIN rooms r ON r.id = s.room_id WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_optional(&state.db)
    .await
    .map_err(server_error)?;
    let Some((room_id, teacher_id, status, room_venue, delivery_mode)) = row else {
        return Err(err(StatusCode::NOT_FOUND, "not_found"));
    };
    // AF-019 phase 2: `permission_disabled` when her switch is off.
    match authz::check_room(&state.db, auth.actor(), Permission::SessionsManage, teacher_id).await {
        Ok(()) => {}
        Err(authz::Refused::Disabled) => {
            return Err((StatusCode::FORBIDDEN, Json(authz::refusal::disabled_body())))
        }
        Err(authz::Refused::Status(StatusCode::NOT_FOUND)) => {
            return Err(err(StatusCode::NOT_FOUND, "not_found"))
        }
        Err(authz::Refused::Status(StatusCode::INTERNAL_SERVER_ERROR)) => {
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))
        }
        Err(authz::Refused::Status(_)) => return Err(err(StatusCode::FORBIDDEN, "forbidden")),
    }
    if status == "completed" {
        return Err(err(StatusCode::BAD_REQUEST, "session_completed"));
    }
    let effective = venue.unwrap_or(room_venue.as_str()).to_string();
    if effective == VENUE_MEET && venue == Some(VENUE_MEET) {
        // AF-024 (B9): no Meet for a حلقة of a حضوري series.
        if delivery_mode == crate::courses::DELIVERY_IN_PERSON {
            return Err(err(StatusCode::CONFLICT, crate::courses::CODE_IN_PERSON));
        }
        if !state.config.google.meet_ready() {
            return Err(err(StatusCode::CONFLICT, "google_meet_disabled"));
        }
        let connected: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM google_credentials WHERE user_id = $1 AND status = 'active')",
        )
        .bind(teacher_id)
        .fetch_one(&state.db)
        .await
        .map_err(server_error)?;
        if !connected {
            return Err(err(StatusCode::CONFLICT, "calendar_not_connected"));
        }
    }
    let mut tx = state.db.begin().await.map_err(server_error)?;
    sqlx::query("UPDATE sessions SET venue = $2 WHERE id = $1")
        .bind(session_id)
        .bind(venue)
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
    sync::enqueue_room_sync(&mut *tx, room_id).await.map_err(server_error)?;
    tx.commit().await.map_err(server_error)?;
    Ok(Json(SessionVenueResponse {
        session_id,
        venue_override: venue.map(str::to_string),
        venue: effective,
    }))
}

// ───────────────────────── join-meet ─────────────────────────

/// Minutes before the start when joining opens. Same as the teacher's
/// "start session" button in the frontend (`canStartScheduledSession`).
pub const JOIN_OPENS_BEFORE_MIN: i64 = 15;
/// Minutes after the scheduled end when joining closes (D10).
pub const JOIN_CLOSES_AFTER_END_MIN: i64 = 30;

/// May a user open the Meet link now? Cancelled and completed sessions never;
/// a session in progress always; otherwise from 15 min before the start until
/// 30 min after the scheduled end.
pub fn join_window_open(now: DateTime<Utc>, scheduled_at: DateTime<Utc>, duration_minutes: i32, status: &str) -> bool {
    match status {
        "cancelled" | "completed" => false,
        "in_progress" => true,
        _ => {
            let opens = scheduled_at - Duration::minutes(JOIN_OPENS_BEFORE_MIN);
            let closes = scheduled_at
                + Duration::minutes(duration_minutes.max(0) as i64 + JOIN_CLOSES_AFTER_END_MIN);
            now >= opens && now <= closes
        }
    }
}

#[derive(sqlx::FromRow)]
struct JoinRow {
    room_id: Uuid,
    teacher_id: Uuid,
    status: String,
    scheduled_at: DateTime<Utc>,
    duration_minutes: i32,
    venue: String,
    meet_url: Option<String>,
}

#[derive(Serialize)]
pub struct JoinMeetResponse {
    pub url: String,
}

/// `POST /api/sessions/{id}/join-meet`: records the click as attendance
/// (`attendance_source = 'meet_click'`) and returns the Meet link.
pub async fn join_meet(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(session_id): Path<Uuid>,
) -> ApiResult<Json<JoinMeetResponse>> {
    let row: Option<JoinRow> = sqlx::query_as(
        "SELECT s.room_id, r.teacher_id, s.status::text AS status, s.scheduled_at, s.duration_minutes, \
                COALESCE(s.venue, r.venue) AS venue, s.meet_url \
         FROM sessions s JOIN rooms r ON r.id = s.room_id WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_optional(&state.db)
    .await
    .map_err(server_error)?;
    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "not_found"));
    };
    // AF-024 (B9): a حضوري حلقة has no Meet.
    if crate::courses::session_in_person(&state.db, session_id)
        .await
        .map_err(server_error)?
    {
        return Err(err(StatusCode::CONFLICT, crate::courses::CODE_IN_PERSON));
    }

    // The halaqah's teacher (whatever her role), who listens (the admin; a
    // supervisor in her teacher's halaqah, phase 5), or an approved enrolment
    // (authz::RoomAccess::live_media_role, same rule).
    let is_teacher = auth.id == row.teacher_id;
    let observes = !is_teacher
        && authz::observes(&state.db, auth.actor(), row.teacher_id)
            .await
            .map_err(|s| err(s, "server_error"))?;
    let is_student = if is_teacher || observes {
        false
    } else {
        let enrolled: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM enrollments WHERE room_id = $1 AND student_id = $2 AND status = 'approved')",
        )
        .bind(row.room_id)
        .bind(auth.id)
        .fetch_one(&state.db)
        .await
        .map_err(server_error)?;
        if !enrolled {
            // 403, or 404 outside a supervisor's scope.
            let refusal = authz::room_relation(&state.db, auth.actor(), row.room_id)
                .await
                .map_err(|s| err(s, "server_error"))?
                .map_or(StatusCode::FORBIDDEN, |a| a.refusal());
            return Err(match refusal {
                StatusCode::NOT_FOUND => err(StatusCode::NOT_FOUND, "not_found"),
                _ => err(StatusCode::FORBIDDEN, "forbidden"),
            });
        }
        true
    };

    // Same rule as the session payloads: a Meet session without a link while
    // Meet is off is an audio-room session.
    let meet_ready = state.config.google.meet_ready();
    if super::effective_venue(Some(row.venue.as_str()), row.meet_url.as_deref(), meet_ready) != VENUE_MEET {
        return Err(err(StatusCode::CONFLICT, "not_meet_session"));
    }
    match row.status.as_str() {
        "cancelled" => return Err(err(StatusCode::CONFLICT, "session_cancelled")),
        "completed" => return Err(err(StatusCode::CONFLICT, "session_ended")),
        _ => {}
    }
    if !join_window_open(Utc::now(), row.scheduled_at, row.duration_minutes, &row.status) {
        let opens_at = row.scheduled_at - Duration::minutes(JOIN_OPENS_BEFORE_MIN);
        return Err((
            StatusCode::CONFLICT,
            Json(json!({ "error": "join_window_closed", "code": "join_window_closed", "opens_at": opens_at })),
        ));
    }
    // Only a Google Meet address is handed out (stored ones are checked when
    // written; this guards rows written before that check).
    let Some(url) = row.meet_url.as_deref().and_then(super::calendar::valid_meet_url) else {
        return Err(err(StatusCode::CONFLICT, "meet_link_pending"));
    };

    if is_student {
        sqlx::query(
            "INSERT INTO session_attendance (session_id, student_id, attended, joined_at, join_clicks, attendance_source) \
             VALUES ($1, $2, true, now(), 1, 'meet_click') \
             ON CONFLICT (session_id, student_id) DO UPDATE SET attended = true, \
               joined_at = COALESCE(session_attendance.joined_at, now()), \
               join_clicks = session_attendance.join_clicks + 1, \
               attendance_source = 'meet_click'",
        )
        .bind(session_id)
        .bind(auth.id)
        .execute(&state.db)
        .await
        .map_err(server_error)?;
    } else if is_teacher && row.status == "scheduled" {
        // The teacher opening Meet starts the session in Afifa, unless another
        // of their sessions is still in progress.
        let started = sqlx::query(
            "UPDATE sessions SET status = 'in_progress'::session_status \
             WHERE id = $1 AND status::text = 'scheduled' \
               AND NOT EXISTS (SELECT 1 FROM sessions s2 JOIN rooms r2 ON r2.id = s2.room_id \
                               WHERE r2.teacher_id = $2 AND s2.status::text = 'in_progress' AND s2.id <> $1)",
        )
        .bind(session_id)
        .bind(row.teacher_id)
        .execute(&state.db)
        .await
        .map_err(server_error)?
        .rows_affected();
        if started > 0 {
            crate::services::product_events::track(
                &state.db,
                "session_started",
                Some(auth.id),
                Some(auth.role.key()),
                json!({ "session_id": session_id, "room_id": row.room_id, "venue": VENUE_MEET }),
            )
            .await;
        }
    }
    Ok(Json(JoinMeetResponse { url }))
}

/// D10: Meet sessions are never seen by the LiveKit idle job, so complete them
/// 30 minutes after their scheduled end if they are still in progress. A Meet
/// session without a link while Meet is off runs in the audio room
/// ([`super::effective_venue`]) and is left to the LiveKit idle job.
pub async fn complete_stale_meet_sessions(state: &AppState) {
    let ids: Vec<Uuid> = match sqlx::query_scalar(
        "UPDATE sessions s SET status = 'completed'::session_status \
         FROM rooms r \
         WHERE r.id = s.room_id AND s.status::text = 'in_progress' \
           AND COALESCE(s.venue, r.venue) = 'google_meet' \
           AND ($2 OR NULLIF(trim(s.meet_url), '') IS NOT NULL) \
           AND s.scheduled_at + make_interval(mins => s.duration_minutes + $1) < now() \
         RETURNING s.id",
    )
    .bind(JOIN_CLOSES_AFTER_END_MIN as i32)
    .bind(state.config.google.meet_ready())
    .fetch_all(&state.db)
    .await
    {
        Ok(ids) => ids,
        Err(e) => {
            tracing::warn!(error = %e, "Meet idle completion failed");
            return;
        }
    };
    for sid in ids {
        tracing::info!(session_id = %sid, "Meet session auto-completed after its end");
        crate::api::ws::signaling::on_session_ended(state, sid).await;
    }
}

// ───────────────────────── admin ─────────────────────────

#[derive(Serialize, sqlx::FromRow)]
pub struct FailedJob {
    pub id: Uuid,
    pub kind: String,
    pub organizer_id: Uuid,
    pub organizer_name: Option<String>,
    pub attempts: i32,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
pub struct AdminGoogleResponse {
    pub sign_in_enabled: bool,
    pub calendar_enabled: bool,
    pub meet_enabled: bool,
    /// Names of settings that are missing while `GOOGLE_CALENDAR_ENABLED` is on (never values).
    pub missing_settings: Vec<&'static str>,
    pub queue_length: i64,
    pub failed_jobs: i64,
    pub recent_failed: Vec<FailedJob>,
    pub connected_teachers: i64,
    pub credentials_in_error: i64,
    pub paused_teachers: i64,
    /// Users who ever granted the calendar scope (Google's unverified-app cap is 100).
    pub lifetime_grants: i64,
    pub last_quota_exceeded_at: Option<DateTime<Utc>>,
}

/// `GET /api/admin/google`
pub async fn admin_google(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> ApiResult<Json<AdminGoogleResponse>> {
    require(&auth, Permission::GoogleAdmin)?;
    let cfg = &state.config.google;
    let mut missing = Vec::new();
    if cfg.calendar_enabled {
        if cfg.client_id.is_none() {
            missing.push("GOOGLE_CLIENT_ID");
        }
        if cfg.client_secret.is_none() {
            missing.push("GOOGLE_CLIENT_SECRET");
        }
        if cfg.token_key.is_none() {
            missing.push("GOOGLE_TOKEN_KEY");
        }
    }
    let (queue_length, failed_jobs): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*) FILTER (WHERE status IN ('queued', 'running'))::bigint, \
                COUNT(*) FILTER (WHERE status = 'failed')::bigint FROM calendar_sync_jobs",
    )
    .fetch_one(&state.db)
    .await
    .map_err(server_error)?;
    let (connected, in_error, paused, last_quota): (i64, i64, i64, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT COUNT(*) FILTER (WHERE status = 'active')::bigint, \
                COUNT(*) FILTER (WHERE status = 'error')::bigint, \
                COUNT(*) FILTER (WHERE paused_until > now())::bigint, \
                MAX(last_quota_exceeded_at) FROM google_credentials",
    )
    .fetch_one(&state.db)
    .await
    .map_err(server_error)?;
    let lifetime: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM google_calendar_grants")
        .fetch_one(&state.db)
        .await
        .map_err(server_error)?;
    let recent_failed: Vec<FailedJob> = sqlx::query_as(
        "SELECT j.id, j.kind, j.organizer_id, u.name AS organizer_name, j.attempts, j.last_error, \
                j.created_at, j.finished_at \
         FROM calendar_sync_jobs j LEFT JOIN users u ON u.id = j.organizer_id \
         WHERE j.status = 'failed' ORDER BY j.created_at DESC LIMIT 20",
    )
    .fetch_all(&state.db)
    .await
    .map_err(server_error)?;
    Ok(Json(AdminGoogleResponse {
        sign_in_enabled: state.config.google_client_id.is_some(),
        calendar_enabled: cfg.calendar_ready(),
        meet_enabled: cfg.meet_ready(),
        missing_settings: missing,
        queue_length,
        failed_jobs,
        recent_failed,
        connected_teachers: connected,
        credentials_in_error: in_error,
        paused_teachers: paused,
        lifetime_grants: lifetime,
        last_quota_exceeded_at: last_quota,
    }))
}

/// `POST /api/admin/google/jobs/{id}/retry`: put a failed job back in the queue.
pub async fn admin_retry_job(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(job_id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    require(&auth, Permission::GoogleAdmin)?;
    let r = sqlx::query(
        "UPDATE calendar_sync_jobs SET status = 'queued', attempts = 0, run_after = now(), \
         last_error = NULL, finished_at = NULL, locked_at = NULL \
         WHERE id = $1 AND status IN ('failed', 'skipped')",
    )
    .bind(job_id)
    .execute(&state.db)
    .await;
    match r {
        Ok(done) if done.rows_affected() == 1 => Ok(Json(json!({ "id": job_id, "status": "queued" }))),
        Ok(_) => {
            let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM calendar_sync_jobs WHERE id = $1)")
                .bind(job_id)
                .fetch_one(&state.db)
                .await
                .map_err(server_error)?;
            if exists {
                Err(err(StatusCode::CONFLICT, "job_not_failed"))
            } else {
                Err(err(StatusCode::NOT_FOUND, "not_found"))
            }
        }
        // The same target is already queued: nothing to do.
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23505") => {
            Ok(Json(json!({ "id": job_id, "status": "already_queued" })))
        }
        Err(e) => Err(server_error(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2027, 1, 4, h, m, 0).unwrap()
    }

    #[test]
    fn join_window_opens_15_minutes_before_and_closes_30_after_end() {
        let start = at(15, 0);
        assert!(!join_window_open(at(14, 44), start, 60, "scheduled"));
        assert!(join_window_open(at(14, 45), start, 60, "scheduled"));
        assert!(join_window_open(at(15, 59), start, 60, "scheduled"));
        assert!(join_window_open(at(16, 30), start, 60, "scheduled"));
        assert!(!join_window_open(at(16, 31), start, 60, "scheduled"));
    }

    #[test]
    fn join_window_follows_status() {
        let start = at(15, 0);
        assert!(join_window_open(at(10, 0), start, 60, "in_progress"));
        assert!(!join_window_open(at(15, 10), start, 60, "cancelled"));
        assert!(!join_window_open(at(15, 10), start, 60, "completed"));
    }
}
