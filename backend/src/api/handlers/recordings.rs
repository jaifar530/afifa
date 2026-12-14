// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-007 / AF-008: session recordings.
//!
//! - `POST /api/sessions/{id}/recording/start|stop` (teacher of the room, admin)
//! - `GET  /api/sessions/{id}/recording`  current state for the session pages
//! - `GET  /api/sessions/{id}/recordings` the session's recordings
//! - `GET  /api/recordings/{id}/link[?download=1]` short-lived signed link
//! - `PATCH /api/recordings/{id}` `{keep}`, `DELETE /api/recordings/{id}`
//! - `GET  /api/admin/recordings/usage` (admin)
//!
//! Access comes from `recording::recording_access` only. No access, or an
//! unknown id, is 404 (never 403), so ids are not confirmed.

use std::time::Duration;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::extractors::AuthenticatedUser;
use crate::api::handlers::auth::StatusError;
use crate::api::AppState;
use crate::recording::{
    self, recording_access, RecordingAccess, RecordingRow, RecordingView, SessionForRecording,
    StartError, StopError, SELECT_ROW,
};

fn err(status: StatusCode, code: &'static str) -> StatusError {
    StatusError::new(status, code)
}

fn not_found() -> StatusError {
    err(StatusCode::NOT_FOUND, "not_found")
}

fn server_error(e: impl std::fmt::Display) -> StatusError {
    tracing::error!(error = %e, "recording request failed");
    err(StatusCode::INTERNAL_SERVER_ERROR, "server_error")
}

/// The session and the caller's access; 404 for an unknown session or no access.
async fn session_access(
    state: &AppState,
    user: &AuthenticatedUser,
    session_id: Uuid,
) -> Result<(SessionForRecording, RecordingAccess), StatusError> {
    match recording_access(&state.db, user, session_id).await {
        Ok(Some((session, access))) if access.can_view() => Ok((session, access)),
        Ok(_) => Err(not_found()),
        Err(e) => Err(server_error(e)),
    }
}

/// A recording and the caller's access; 404 for an unknown id or no access.
async fn recording_with_access(
    state: &AppState,
    user: &AuthenticatedUser,
    recording_id: Uuid,
) -> Result<(RecordingRow, RecordingAccess), StatusError> {
    let row = recording::load_row(&state.db, recording_id)
        .await
        .map_err(server_error)?
        .ok_or_else(not_found)?;
    let (_, access) = session_access(state, user, row.session_id).await?;
    Ok((row, access))
}

fn view(state: &AppState, row: &RecordingRow, access: RecordingAccess) -> RecordingView {
    RecordingView::from_row(row, access, state.config.recording.retention_days)
}

fn start_error(e: StartError) -> StatusError {
    match e {
        StartError::Disabled => err(StatusCode::CONFLICT, "recording_disabled"),
        StartError::NotLive => err(StatusCode::CONFLICT, "session_not_live"),
        StartError::AlreadyRecording => err(StatusCode::CONFLICT, "already_recording"),
        StartError::PreviousStillSaving => err(StatusCode::CONFLICT, "recording_finishing"),
        StartError::TooMany => err(StatusCode::CONFLICT, "too_many_recordings"),
        StartError::StorageFull => err(StatusCode::INSUFFICIENT_STORAGE, "recording_storage_full"),
        StartError::RecorderUnavailable(_) => err(StatusCode::BAD_GATEWAY, "recorder_unavailable"),
        StartError::Db(e) => server_error(e),
    }
}

/// `POST /api/sessions/{id}/recording/start` → `201` with the recording.
pub async fn start(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(session_id): Path<Uuid>,
) -> Result<impl IntoResponse, StatusError> {
    let (session, access) = session_access(&state, &auth, session_id).await?;
    if !access.can_manage() {
        return Err(StatusCode::FORBIDDEN.into());
    }
    let row = recording::start(&state, &session, auth.id).await.map_err(start_error)?;
    Ok((StatusCode::CREATED, Json(view(&state, &row, access))))
}

/// `POST /api/sessions/{id}/recording/stop` → the recording (usually `ending`).
pub async fn stop(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(session_id): Path<Uuid>,
) -> Result<Json<RecordingView>, StatusError> {
    let (_, access) = session_access(&state, &auth, session_id).await?;
    if !access.can_manage() {
        return Err(StatusCode::FORBIDDEN.into());
    }
    match recording::stop(&state, session_id).await {
        Ok(row) => Ok(Json(view(&state, &row, access))),
        Err(StopError::NotRecording) => Err(err(StatusCode::CONFLICT, "not_recording")),
        Err(StopError::RecorderUnavailable(_)) => Err(err(StatusCode::BAD_GATEWAY, "recorder_unavailable")),
        Err(StopError::Db(e)) => Err(server_error(e)),
    }
}

#[derive(Serialize)]
pub struct CurrentRecording {
    /// Recording can be started on this server.
    pub enabled: bool,
    /// The caller may start and stop it.
    pub can_manage: bool,
    /// The unfinished recording, if any.
    pub current: Option<RecordingView>,
}

/// `GET /api/sessions/{id}/recording`
pub async fn current(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(session_id): Path<Uuid>,
) -> Result<Json<CurrentRecording>, StatusError> {
    let (_, access) = session_access(&state, &auth, session_id).await?;
    let row = recording::unfinished_for_session(&state.db, session_id)
        .await
        .map_err(server_error)?;
    Ok(Json(CurrentRecording {
        enabled: recording::available(&state),
        can_manage: access.can_manage(),
        current: row.as_ref().map(|r| view(&state, r, access)),
    }))
}

/// `GET /api/sessions/{id}/recordings`: newest first. Viewers see the ready
/// ones only; managers also see running and failed ones.
pub async fn list(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(session_id): Path<Uuid>,
) -> Result<Json<Vec<RecordingView>>, StatusError> {
    let (_, access) = session_access(&state, &auth, session_id).await?;
    let filter = if access.can_manage() { "" } else { " AND r.status = 'ready'" };
    let rows: Vec<RecordingRow> = sqlx::query_as(&format!(
        "{SELECT_ROW} WHERE r.session_id = $1{filter} ORDER BY r.started_at DESC"
    ))
    .bind(session_id)
    .fetch_all(&state.db)
    .await
    .map_err(server_error)?;
    Ok(Json(rows.iter().map(|r| view(&state, r, access)).collect()))
}

#[derive(Deserialize)]
pub struct LinkQuery {
    #[serde(default)]
    pub download: Option<String>,
}

#[derive(Serialize)]
pub struct LinkResponse {
    pub url: String,
    pub expires_at: DateTime<Utc>,
}

/// `GET /api/recordings/{id}/link[?download=1]`: a signed link to play
/// (viewers) or download (managers) a ready recording.
pub async fn link(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(recording_id): Path<Uuid>,
    Query(q): Query<LinkQuery>,
) -> Result<Json<LinkResponse>, StatusError> {
    let (row, access) = recording_with_access(&state, &auth, recording_id).await?;
    let download = q
        .download
        .as_deref()
        .is_some_and(|v| matches!(v.trim(), "1" | "true" | "yes"));
    if download && !access.can_manage() {
        return Err(err(StatusCode::FORBIDDEN, "download_not_allowed"));
    }
    if row.status != "ready" {
        return Err(err(StatusCode::CONFLICT, "recording_not_ready"));
    }
    let Some(store) = state.recording.store.as_ref() else {
        return Err(err(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable"));
    };
    let ttl_secs = state.config.recording.link_ttl_secs;
    let name = download.then(|| recording::download_name(row.started_at, row.id, &row.mode));
    let url = store.presign_get(&row.object_key, Duration::from_secs(u64::from(ttl_secs)), name.as_deref());
    Ok(Json(LinkResponse {
        url,
        expires_at: Utc::now() + chrono::Duration::seconds(i64::from(ttl_secs)),
    }))
}

#[derive(Deserialize)]
pub struct UpdateRecording {
    pub keep: bool,
}

/// `PATCH /api/recordings/{id}` `{keep}`: exempt from (or return to) the
/// age-based deletion.
pub async fn update(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(recording_id): Path<Uuid>,
    Json(req): Json<UpdateRecording>,
) -> Result<Json<RecordingView>, StatusError> {
    let (row, access) = recording_with_access(&state, &auth, recording_id).await?;
    if !access.can_manage() {
        return Err(StatusCode::FORBIDDEN.into());
    }
    sqlx::query("UPDATE session_recordings SET keep = $2 WHERE id = $1")
        .bind(row.id)
        .bind(req.keep)
        .execute(&state.db)
        .await
        .map_err(server_error)?;
    tracing::info!(recording_id = %row.id, by = %auth.id, keep = req.keep, "recording keep changed");
    let row = recording::load_row(&state.db, row.id)
        .await
        .map_err(server_error)?
        .ok_or_else(not_found)?;
    Ok(Json(view(&state, &row, access)))
}

/// `DELETE /api/recordings/{id}`: the file, then the row. Refused while the
/// recording is still running.
pub async fn remove(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(recording_id): Path<Uuid>,
) -> Result<StatusCode, StatusError> {
    let (row, access) = recording_with_access(&state, &auth, recording_id).await?;
    if !access.can_manage() {
        return Err(StatusCode::FORBIDDEN.into());
    }
    if row.is_unfinished() {
        return Err(err(StatusCode::CONFLICT, "recording_in_progress"));
    }
    match state.recording.store.as_ref() {
        Some(store) => {
            if let Err(e) = store.delete(&row.object_key).await {
                // A failed recording may have no file: the row goes anyway.
                if row.status == "ready" {
                    tracing::warn!(recording_id = %row.id, error = %e, "recording file not deleted");
                    return Err(err(StatusCode::BAD_GATEWAY, "storage_error"));
                }
            }
        }
        None if row.status == "ready" => {
            return Err(err(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable"));
        }
        None => {}
    }
    sqlx::query("DELETE FROM session_recordings WHERE id = $1")
        .bind(row.id)
        .execute(&state.db)
        .await
        .map_err(server_error)?;
    tracing::info!(recording_id = %row.id, by = %auth.id, "recording deleted");
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/admin/recordings/usage` (admins): `{used_bytes, limit_bytes, count, running}`.
pub async fn usage(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<recording::Usage>, StatusError> {
    // AF-027: through `authz` (the card sits on the admin settings page).
    if !auth.can(crate::authz::Permission::AppSettings) {
        return Err(StatusCode::FORBIDDEN.into());
    }
    recording::usage(&state.db, &state.config.recording)
        .await
        .map(Json)
        .map_err(server_error)
}
