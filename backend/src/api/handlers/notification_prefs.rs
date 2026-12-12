// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-013: notification preferences API.
//!
//! Signed-in users use their session. The link at the bottom of every switchable
//! email carries a token that allows only reading and changing that user's
//! preferences, so it works without signing in.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::extractors::AuthenticatedUser;
use crate::api::handlers::auth::ApiMessage;
use crate::api::AppState;
use crate::google::calendar::SendUpdates;
use crate::notifications::preferences::{self, Preferences, PreferencesPatch};

type ApiError = (StatusCode, Json<ApiMessage>);

fn server_error() -> ApiError {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ApiMessage { message: "خطأ في الخادم", code: "server_error" }),
    )
}

/// 400, not 401: the web client treats any 401 as "signed out" and redirects to /login,
/// which is wrong for someone who only followed an email link.
fn invalid_token() -> ApiError {
    (
        StatusCode::BAD_REQUEST,
        Json(ApiMessage { message: "الرابط غير صالح", code: "invalid_token" }),
    )
}

#[derive(Serialize)]
pub struct PreferencesResponse {
    #[serde(flatten)]
    pub preferences: Preferences,
    /// First name, so the page opened from an email can greet the person.
    pub name: String,
}

#[derive(Deserialize)]
pub struct TokenQuery {
    pub token: String,
}

async fn load_response(state: &AppState, user_id: Uuid) -> Result<PreferencesResponse, ApiError> {
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| server_error())?;
    let Some(name) = name else {
        return Err(invalid_token());
    };
    let prefs = preferences::load(&state.db, user_id)
        .await
        .map_err(|_| server_error())?;
    let first = name.split_whitespace().next().unwrap_or("").to_string();
    Ok(PreferencesResponse { preferences: prefs, name: first })
}

async fn update(state: &AppState, user_id: Uuid, patch: &PreferencesPatch) -> Result<PreferencesResponse, ApiError> {
    let mut tx = state.db.begin().await.map_err(|_| server_error())?;
    let before = preferences::load(&mut *tx, user_id).await.map_err(|_| server_error())?;
    let after = before.apply(patch);
    preferences::save(&mut *tx, user_id, &after).await.map_err(|_| server_error())?;
    if before.calendar_invites != after.calendar_invites {
        on_calendar_invites_changed(&mut tx, user_id, after.calendar_invites).await.map_err(|_| server_error())?;
    }
    tx.commit().await.map_err(|_| server_error())?;
    tracing::info!(user_id = %user_id, ?after, "notification preferences updated");
    load_response(state, user_id).await
}

/// When a user switches Google Calendar invites on or off, the guest lists of the
/// events of their rooms are synced again (AF-009 Calendar outbox). The worker
/// compares each event's stored guest list with the wanted one: a user who
/// turned invites off is removed on their own with `sendUpdates=none`, so Google
/// sends them no cancellation, and turning invites on adds them back with
/// `sendUpdates=all`, so they get Google's invitation as at enrolment. This holds
/// whichever job runs first; the job's `send_updates` value is kept only for
/// compatibility and no longer decides who gets an e-mail.
async fn on_calendar_invites_changed(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    now_on: bool,
) -> Result<(), sqlx::Error> {
    let send_updates = if now_on { SendUpdates::All } else { SendUpdates::None };
    crate::google::sync::enqueue_user_rooms_attendees_sync(&mut **tx, user_id, send_updates).await
}

pub async fn get_preferences(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<PreferencesResponse>, ApiError> {
    Ok(Json(load_response(&state, auth.id).await?))
}

pub async fn put_preferences(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(patch): Json<PreferencesPatch>,
) -> Result<Json<PreferencesResponse>, ApiError> {
    Ok(Json(update(&state, auth.id, &patch).await?))
}

pub async fn get_preferences_by_token(
    State(state): State<AppState>,
    Query(q): Query<TokenQuery>,
) -> Result<Json<PreferencesResponse>, ApiError> {
    let user_id = preferences::verify_token(&state.config.jwt_secret, &q.token).ok_or_else(invalid_token)?;
    Ok(Json(load_response(&state, user_id).await?))
}

pub async fn put_preferences_by_token(
    State(state): State<AppState>,
    Query(q): Query<TokenQuery>,
    Json(patch): Json<PreferencesPatch>,
) -> Result<Json<PreferencesResponse>, ApiError> {
    let user_id = preferences::verify_token(&state.config.jwt_secret, &q.token).ok_or_else(invalid_token)?;
    Ok(Json(update(&state, user_id, &patch).await?))
}
