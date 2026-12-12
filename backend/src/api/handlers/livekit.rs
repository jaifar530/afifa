// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::{self, LiveRole};
use crate::media::{LivekitClient, SessionRole};

#[derive(Debug, Deserialize)]
pub struct TokenRequest {
    pub session_id: Uuid,
}

#[derive(Debug, Serialize)]
pub struct TokenResponse {
    pub token: String,
    pub ws_url: String,
    pub room: String,
    pub identity: String,
}

struct SessionAccessRow {
    id: Uuid,
    room_id: Uuid,
}

/// POST /api/livekit/token
pub async fn mint_token(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Json(req): Json<TokenRequest>,
) -> Result<Json<TokenResponse>, StatusCode> {
    let session = sqlx::query_as::<_, (Uuid, Uuid, Uuid)>(
        "SELECT s.id, s.room_id, r.teacher_id \
         FROM sessions s \
         INNER JOIN rooms r ON r.id = s.room_id \
         WHERE s.id = $1 AND s.status::text = 'in_progress'",
    )
    .bind(req.session_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .map(|(id, room_id, _teacher_id)| SessionAccessRow { id, room_id })
    .ok_or(StatusCode::NOT_FOUND)?;

    let session_role = determine_session_role(&state, &user, &session).await?;

    let token = state
        .livekit
        .mint_token(req.session_id, user.id, &user.name, session_role)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let room = LivekitClient::room_name_for_session(req.session_id);

    Ok(Json(TokenResponse {
        token,
        ws_url: state.livekit.ws_url().to_string(),
        room,
        identity: user.id.to_string(),
    }))
}

async fn determine_session_role(
    state: &AppState,
    user: &AuthenticatedUser,
    session: &SessionAccessRow,
) -> Result<SessionRole, StatusCode> {
    // AF-019: the room relation decides (authz::RoomAccess::live_media_role):
    // the admin listens, the halaqah's teacher teaches, an approved
    // enrolment gets the student grant.
    let access = authz::room_relation(&state.db, user.actor(), session.room_id)
        .await?
        .ok_or(StatusCode::FORBIDDEN)?;

    match access.live_media_role(user.actor()) {
        Some(LiveRole::Observer) => Ok(SessionRole::Admin),
        Some(LiveRole::Teacher) => Ok(SessionRole::Teacher),
        Some(LiveRole::Student) => {
            let is_active = state.rooms.is_active_reciter(session.id, user.id).await;
            Ok(if is_active {
                SessionRole::ActiveReciter
            } else {
                SessionRole::Student
            })
        }
        // 403, or 404 outside a supervisor's scope (her teacher's session:
        // listening comes in phase 5, so 403).
        None => Err(access.refusal()),
    }
}
