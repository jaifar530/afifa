// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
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

/// The refusals of [`mint_token`]: a bare status as before, or AF-019 phase
/// 5's `409 {"code": "join_session_first"}`.
pub enum TokenRefusal {
    Status(StatusCode),
    /// An observer asks for a token without being in the session's
    /// participant list (the WebSocket): she would listen unseen.
    JoinSessionFirst,
    /// AF-024 (B9): a حضوري حلقة has no audio room.
    InPerson,
    /// AF-030 (contract 2.4): the حلقة is on Google Meet:
    /// `409 {"error": "venue_is_meet", "code": "venue_is_meet"}`.
    VenueIsMeet,
}

impl From<StatusCode> for TokenRefusal {
    fn from(status: StatusCode) -> Self {
        TokenRefusal::Status(status)
    }
}

impl IntoResponse for TokenRefusal {
    fn into_response(self) -> Response {
        match self {
            TokenRefusal::Status(status) => status.into_response(),
            TokenRefusal::JoinSessionFirst => (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "error": "join_session_first",
                    "code": "join_session_first",
                    "message": "ادخلي الحلقة أولًا",
                })),
            )
                .into_response(),
            TokenRefusal::InPerson => crate::courses::Guard::new(StatusCode::CONFLICT, crate::courses::CODE_IN_PERSON)
                .into_response(),
            TokenRefusal::VenueIsMeet => {
                let code = crate::api::ws::messages::CODE_VENUE_IS_MEET;
                (StatusCode::CONFLICT, Json(serde_json::json!({ "error": code, "code": code }))).into_response()
            }
        }
    }
}

/// POST /api/livekit/token
pub async fn mint_token(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Json(req): Json<TokenRequest>,
) -> Result<Json<TokenResponse>, TokenRefusal> {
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
    if crate::courses::session_in_person(&state.db, session.id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    {
        return Err(TokenRefusal::InPerson);
    }

    let session_role = determine_session_role(&state, &user, &session).await?;
    // AF-030: no audio room while the حلقة is on Google Meet (the same rule
    // as the WebSocket and the join link). After the relation check, so a
    // stranger learns nothing about the حلقة.
    if crate::join_link::session_mode(&state.db, session.id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        == Some(crate::join_link::Mode::GoogleMeet)
    {
        return Err(TokenRefusal::VenueIsMeet);
    }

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
) -> Result<SessionRole, TokenRefusal> {
    // AF-019: the room relation decides (authz::RoomAccess::live_media_role):
    // the admin and a supervisor in scope listen, the halaqah's teacher
    // teaches, an approved enrolment gets the student grant.
    let access = authz::room_relation(&state.db, user.actor(), session.room_id)
        .await?
        .ok_or(StatusCode::FORBIDDEN)?;

    let Some(live) = access.live_media_role(user.actor()) else {
        // 403, or 404 outside a supervisor's scope.
        return Err(access.refusal().into());
    };
    // AF-019 phase 5, no hidden listening: an observer gets a token only
    // while she is in the session's participant list (the WebSocket, where
    // everyone sees her badge). Leaving the WebSocket removes her from the
    // LiveKit room (`ws::signaling`), and her token is short-lived.
    if live == LiveRole::Observer && state.rooms.participant_role(session.id, user.id).await.is_none() {
        return Err(TokenRefusal::JoinSessionFirst);
    }
    let is_active = match live {
        LiveRole::Student => state.rooms.is_active_reciter(session.id, user.id).await,
        LiveRole::Teacher | LiveRole::Observer => false,
    };
    Ok(SessionRole::for_live_role(live, is_active))
}
