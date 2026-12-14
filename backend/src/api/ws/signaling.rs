// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::StatusCode,
    response::Response,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use sqlx::PgPool;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::api::ws::messages::{ClientMessage, ServerMessage};
use crate::api::AppState;
use crate::auth::jwt::verify_token;
use crate::authz::{self, Actor, LiveRole, Role};

#[derive(Deserialize)]
pub struct WsTokenQuery {
    pub token: String,
}

struct SessionJoinMeta {
    room_id: Uuid,
    teacher_id: Uuid,
    user_name: String,
    /// Participant role for `ParticipantInfo`: `rooms::TEACHER_ROLE`,
    /// `STUDENT_ROLE` or `OBSERVER_ROLE` (session roles, not account roles).
    participant_role: String,
    /// AF-019 phase 5: the account role (`admin`, `supervisor`, …), shown in
    /// the participant list so everyone sees who listens.
    account_role: String,
    /// Whether to update `session_attendance` on join/leave.
    track_attendance: bool,
    max_students: i32,
    /// Room halaqah type — seeds default `content_mode` on first join.
    halaqah_type: String,
}

/// Who may join a live session, and as what. AF-019 (S8): the account's role
/// is read from the database, not from the 24-hour token, so a role change
/// takes effect at the next join.
async fn load_session_join_meta(
    pool: &PgPool,
    session_id: Uuid,
    user_id: Uuid,
) -> Result<SessionJoinMeta, StatusCode> {
    let row: Option<(Uuid, Uuid, String, i32, String)> = sqlx::query_as(
        "SELECT s.room_id, r.teacher_id, s.status::text, r.max_students, r.halaqah_type::text \
         FROM sessions s \
         INNER JOIN rooms r ON r.id = s.room_id \
         WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "session lookup failed");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    let (room_id, teacher_id, status, max_students, halaqah_type) =
        row.ok_or(StatusCode::NOT_FOUND)?;

    if status != "in_progress" {
        tracing::warn!(%session_id, %status, "session not in progress");
        return Err(StatusCode::FORBIDDEN);
    }
    // AF-024 (B9): a حضوري حلقة has no live room.
    if crate::courses::session_in_person(pool, session_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    {
        return Err(StatusCode::CONFLICT);
    }

    let account_role: String = sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::UNAUTHORIZED)?;
    let role = Role::parse(&account_role).ok_or(StatusCode::UNAUTHORIZED)?;
    let actor = Actor {
        id: user_id,
        role,
        settings: crate::authz::RoleSettings::for_role(pool, role)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
    };

    // AF-019: the room relation decides. The admin listens as an observer
    // (S9) unless the halaqah is her own; the halaqah's teacher teaches; an
    // approved student is a student; anyone else is refused.
    // Phase 4: a supervisor teaches in her own halaqah; outside her scope 404.
    // Phase 5: in her teachers' sessions she listens as an observer.
    let access = authz::room_relation(pool, actor, room_id)
        .await?
        .ok_or(StatusCode::FORBIDDEN)?;
    let Some(joins_as) = access.live_ws_role(actor) else {
        tracing::warn!(%user_id, %room_id, "user not enrolled");
        return Err(access.refusal());
    };

    let name: String = sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;

    let (participant_role, track_attendance) = match joins_as {
        LiveRole::Observer => (crate::rooms::OBSERVER_ROLE, false),
        LiveRole::Teacher => (crate::rooms::TEACHER_ROLE, false),
        LiveRole::Student => (crate::rooms::STUDENT_ROLE, true),
    };
    Ok(SessionJoinMeta {
        room_id,
        teacher_id,
        user_name: name,
        participant_role: participant_role.to_string(),
        account_role: role.key().to_string(),
        track_attendance,
        max_students,
        halaqah_type,
    })
}

async fn record_attendance_join(pool: &PgPool, session_id: Uuid, student_id: Uuid) {
    let r = sqlx::query(
        "UPDATE session_attendance SET attended = true, \
         joined_at = COALESCE(joined_at, NOW()), \
         attendance_source = COALESCE(attendance_source, 'livekit') \
         WHERE session_id = $1 AND student_id = $2",
    )
    .bind(session_id)
    .bind(student_id)
    .execute(pool)
    .await;

    if let Ok(exec) = r {
        if exec.rows_affected() == 0 {
            let _ = sqlx::query(
                "INSERT INTO session_attendance (session_id, student_id, attended, joined_at, attendance_source) \
                 VALUES ($1, $2, true, NOW(), 'livekit') \
                 ON CONFLICT (session_id, student_id) DO UPDATE SET \
                 attended = true, \
                 joined_at = COALESCE(session_attendance.joined_at, EXCLUDED.joined_at)",
            )
            .bind(session_id)
            .bind(student_id)
            .execute(pool)
            .await;
        }
    }
}

async fn record_attendance_leave(pool: &PgPool, session_id: Uuid, student_id: Uuid) {
    let _ = sqlx::query(
        "UPDATE session_attendance SET left_at = NOW() \
         WHERE session_id = $1 AND student_id = $2",
    )
    .bind(session_id)
    .bind(student_id)
    .execute(pool)
    .await;
}

/// AF-019 phase 5: removes the user from the session's LiveKit room, in the
/// background (a slow or absent LiveKit must not hold the caller). Errors are
/// only logged: she may not be connected to the audio at all.
pub fn drop_from_media(state: &AppState, session_id: Uuid, user_id: Uuid) {
    let livekit = state.livekit.clone();
    tokio::spawn(async move {
        let call = livekit.remove_participant(session_id, user_id);
        match tokio::time::timeout(std::time::Duration::from_secs(10), call).await {
            Ok(Ok(())) => tracing::info!(%session_id, %user_id, "observer removed from LiveKit room"),
            // "participant does not exist" is normal (she never connected the
            // audio, or already left); anything else means she may still listen.
            Ok(Err(e)) if e.to_string().contains("participant does not exist") => {
                tracing::debug!(%session_id, %user_id, "LiveKit remove participant: not in the room")
            }
            Ok(Err(e)) => tracing::warn!(%session_id, %user_id, error = %e, "LiveKit remove participant failed"),
            Err(_) => tracing::warn!(%session_id, %user_id, "LiveKit remove participant timed out"),
        }
    });
}

/// AF-019 phase 5: listening must not outlive the scope. After a change of
/// supervision (`PUT /api/admin/supervision/{teacher_id}`) or of a role,
/// checks every observer in the live sessions of `teacher_id` again, from the
/// database; who no longer observes is dropped from the WebSocket and from
/// LiveKit.
pub async fn recheck_observers(state: &AppState, teacher_id: Uuid) {
    for (session_id, room_id, user_id) in state.rooms.observers_of_teacher(teacher_id).await {
        if !still_observes(&state.db, room_id, user_id).await
            && state.rooms.disconnect_from(session_id, user_id).await
        {
            tracing::info!(%session_id, %user_id, "observer out of scope, dropped");
            drop_from_media(state, session_id, user_id);
        }
    }
}

/// Is the user still an observer of the halaqah? A database error keeps her
/// (the next join checks again).
async fn still_observes(pool: &PgPool, room_id: Uuid, user_id: Uuid) -> bool {
    let check = async {
        let role: Option<String> = sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(pool)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let Some(role) = role.as_deref().and_then(Role::parse) else {
            return Ok(false);
        };
        let actor = Actor {
            id: user_id,
            role,
            settings: crate::authz::RoleSettings::for_role(pool, role)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        };
        let access = authz::room_relation(pool, actor, room_id).await?;
        Ok::<bool, StatusCode>(
            access.is_some_and(|a| a.live_ws_role(actor) == Some(LiveRole::Observer)),
        )
    };
    match check.await {
        Ok(keep) => keep,
        Err(_) => {
            tracing::warn!(%room_id, %user_id, "observer re-check failed; kept");
            true
        }
    }
}

/// Called when a session ends via REST — closes sockets and attendance.
pub async fn on_session_ended(state: &AppState, session_id: Uuid) {
    // AF-007: stop the session's running recording (best effort, logged).
    crate::recording::stop_for_session(state, session_id).await;
    state.rooms.close_session(session_id).await;
    let _ = sqlx::query(
        "UPDATE session_attendance SET left_at = NOW() \
         WHERE session_id = $1 AND left_at IS NULL",
    )
    .bind(session_id)
    .execute(&state.db)
    .await;
}

pub async fn ws_session_handler(
    ws: WebSocketUpgrade,
    Path(session_id): Path<Uuid>,
    Query(query): Query<WsTokenQuery>,
    State(state): State<AppState>,
) -> Result<Response, (StatusCode, String)> {
    let claims = verify_token(&query.token, &state.config.jwt_secret).map_err(|e| {
        tracing::warn!(error = %e, "ws jwt invalid");
        (StatusCode::UNAUTHORIZED, "Invalid or expired token".to_string())
    })?;

    let meta = load_session_join_meta(&state.db, session_id, claims.sub)
        .await
        .map_err(|s| {
            let msg = match s {
                StatusCode::CONFLICT => crate::courses::CODE_IN_PERSON,
                StatusCode::NOT_FOUND => "not_found",
                StatusCode::FORBIDDEN => "forbidden",
                StatusCode::UNAUTHORIZED => "unauthorized",
                _ => "error",
            };
            (s, msg.to_string())
        })?;

    // AF-030 (contract 2.4): a حلقة on Google Meet has no Afifa room. The
    // refusal goes through the socket (a browser cannot read a refused
    // handshake): `error` with `code: venue_is_meet`, then the socket closes.
    // Same rule as the join link (`join_link::session_mode`), so the page and
    // the link never disagree.
    let mode = crate::join_link::session_mode(&state.db, session_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "session mode lookup failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "error".to_string())
        })?;
    if mode == Some(crate::join_link::Mode::GoogleMeet) {
        tracing::info!(%session_id, user_id = %claims.sub, "WebSocket join refused: the session is on Google Meet");
        return Ok(ws.on_upgrade(|mut socket| async move {
            let msg = ServerMessage::Error {
                message: "The session is on Google Meet".to_string(),
                code: Some(crate::api::ws::messages::CODE_VENUE_IS_MEET.to_string()),
            };
            if let Ok(text) = msg.to_ws_text() {
                let _ = socket.send(Message::Text(text.into())).await;
            }
            let _ = socket.close().await;
        }));
    }

    tracing::info!(
        %session_id,
        user_id = %claims.sub,
        "WebSocket session upgrade authorized"
    );

    Ok(ws.on_upgrade(move |socket| {
        handle_socket(
            socket,
            state,
            session_id,
            claims.sub,
            meta,
        )
    }))
}

async fn handle_socket(
    socket: WebSocket,
    state: AppState,
    session_id: Uuid,
    user_id: Uuid,
    meta: SessionJoinMeta,
) {
    let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
    let max_participants = (meta.max_students as usize).saturating_add(1);

    let initial = match state
        .rooms
        .join_session(
            session_id,
            meta.room_id,
            meta.teacher_id,
            user_id,
            meta.user_name.clone(),
            meta.participant_role.clone(),
            meta.account_role.clone(),
            tx.clone(),
            max_participants,
            crate::rooms::RoomManager::default_content_mode(&meta.halaqah_type),
        )
        .await
    {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!(err = e, "join_session failed");
            let mut socket = socket;
            let msg = match e {
                "room_full" => ServerMessage::error("Room is full"),
                "session_mismatch" => ServerMessage::error("Session mismatch"),
                _ => ServerMessage::error("Could not join session"),
            };
            if let Ok(text) = msg.to_ws_text() {
                let _ = socket.send(Message::Text(text.into())).await;
            }
            let _ = socket.close().await;
            return;
        }
    };

    if meta.track_attendance {
        record_attendance_join(&state.db, session_id, user_id).await;
    }

    if let Ok(text) = initial.to_ws_text() {
        let _ = tx.send(Message::Text(text.into()));
    }

    let self_info = match &initial {
        ServerMessage::RoomState { participants, .. } => participants
            .iter()
            .find(|p| p.user_id == user_id)
            .cloned()
            .unwrap_or_else(|| crate::api::ws::messages::ParticipantInfo {
                user_id,
                name: meta.user_name.clone(),
                role: meta.participant_role.clone(),
                account_role: meta.account_role.clone(),
                is_muted: meta.participant_role != crate::rooms::TEACHER_ROLE,
                joined_at: chrono::Utc::now(),
            }),
        _ => crate::api::ws::messages::ParticipantInfo {
            user_id,
            name: meta.user_name.clone(),
            role: meta.participant_role.clone(),
            account_role: meta.account_role.clone(),
            is_muted: meta.participant_role != crate::rooms::TEACHER_ROLE,
            joined_at: chrono::Utc::now(),
        },
    };

    let joined = ServerMessage::UserJoined { user: self_info };
    state.rooms.broadcast(session_id, &joined, Some(user_id)).await;

    let (mut sink, mut stream) = socket.split();

    let send_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if sink.send(msg).await.is_err() {
                break;
            }
        }
    });

    let teacher_id = meta.teacher_id;
    while let Some(result) = stream.next().await {
        // AF-019 phase 4 (T-STALE): a role change removed her from the
        // session (`RoomManager::disconnect_user`); stop reading at once.
        // Phase 5: also when another tab of hers replaced this connection.
        if !state.rooms.is_connection(session_id, user_id, &tx).await {
            break;
        }
        match result {
            Ok(Message::Text(text)) => {
                let msg = match serde_json::from_str::<ClientMessage>(&text) {
                    Ok(m) => m,
                    Err(e) => {
                        tracing::warn!(
                            error = %e,
                            text_preview = %text.chars().take(200).collect::<String>(),
                            "websocket client message JSON parse failed"
                        );
                        continue;
                    }
                };
                handle_client_message(
                    &state,
                    session_id,
                    user_id,
                    teacher_id,
                    &msg,
                )
                .await;
            }
            Ok(Message::Ping(p)) => {
                let _ = tx.send(Message::Pong(p));
            }
            Ok(Message::Close(_)) | Err(_) => break,
            _ => {}
        }
    }

    send_task.abort();
    // AF-019 phase 5: only this connection leaves. When a second tab replaced
    // it, the second one stays in the list (and in LiveKit).
    let removed = state.rooms.leave_connection(session_id, user_id, &tx).await;
    if removed {
        let left = ServerMessage::UserLeft { user_id };
        state.rooms.broadcast(session_id, &left, Some(user_id)).await;
        // No hidden listening: an observer out of the list is out of the
        // audio too.
        if meta.participant_role == crate::rooms::OBSERVER_ROLE {
            drop_from_media(&state, session_id, user_id);
        }
    }

    if meta.track_attendance {
        record_attendance_leave(&state.db, session_id, user_id).await;
    }

    tracing::info!(%session_id, %user_id, "WebSocket session disconnected");
}

async fn handle_client_message(
    state: &AppState,
    session_id: Uuid,
    user_id: Uuid,
    teacher_id: Uuid,
    msg: &ClientMessage,
) {
    state.rooms.touch_activity(session_id).await;
    match msg {
        ClientMessage::Ping => {
            state.rooms.send_to(session_id, user_id, &ServerMessage::Pong).await;
        }
        ClientMessage::Mute { muted } => {
            match state.rooms.set_mute(session_id, user_id, *muted).await {
                Ok(()) => {}
                Err("cannot_unmute") => {
                    state
                        .rooms
                        .send_error(
                            session_id,
                            user_id,
                            "Only the active reciter can unmute",
                        )
                        .await;
                }
                Err(_) => {
                    state
                        .rooms
                        .send_error(session_id, user_id, "Mute failed")
                        .await;
                }
            }
        }
        ClientMessage::SetReciter { user_id: target } => {
            if user_id != teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Only the teacher can set reciter")
                    .await;
                return;
            }
            let previous_active_reciter = state.rooms.get_active_reciter(session_id).await;
            if let Err(e) = state
                .rooms
                .set_active_reciter(session_id, *target, user_id)
                .await
            {
                let m = match e {
                    "forbidden" => "Forbidden",
                    "unknown_user" => "User not in session",
                    "no_session" => "Session not found",
                    _ => "set-reciter failed",
                };
                state.rooms.send_error(session_id, user_id, m).await;
            } else {
                if let Some(old_reciter_id) = previous_active_reciter {
                    if old_reciter_id != *target {
                        if let Err(e) = state
                            .livekit
                            .set_participant_can_publish(session_id, old_reciter_id, false)
                            .await
                        {
                            tracing::warn!(
                                "Failed to revoke publish rights for previous reciter {}: {}",
                                old_reciter_id,
                                e,
                            );
                        }
                    }
                }
                if let Err(e) = state
                    .livekit
                    .set_participant_can_publish(session_id, *target, true)
                    .await
                {
                    tracing::warn!(
                        "Failed to grant publish rights to new reciter {}: {}",
                        target,
                        e,
                    );
                }
            }
        }
        ClientMessage::ClearReciter => {
            if user_id != teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Only the teacher can clear reciter")
                    .await;
                return;
            }
            let previous_active_reciter = state.rooms.get_active_reciter(session_id).await;
            if let Err(e) = state
                .rooms
                .clear_active_reciter(session_id, user_id)
                .await
            {
                let m = match e {
                    "forbidden" => "Forbidden",
                    "no_session" => "Session not found",
                    _ => "clear-reciter failed",
                };
                state.rooms.send_error(session_id, user_id, m).await;
            } else if let Some(old_reciter_id) = previous_active_reciter {
                if let Err(e) = state
                    .livekit
                    .set_participant_can_publish(session_id, old_reciter_id, false)
                    .await
                {
                    tracing::warn!(
                        "Failed to revoke publish rights for previous reciter {}: {}",
                        old_reciter_id,
                        e,
                    );
                }
            }
        }
        ClientMessage::CurrentAyah { surah, ayah } => {
            if user_id != teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Only the teacher can set ayah")
                    .await;
                return;
            }
            if state
                .rooms
                .set_current_ayah(session_id, *surah, *ayah, user_id)
                .await
                .is_err()
            {
                state
                    .rooms
                    .send_error(session_id, user_id, "current-ayah failed")
                    .await;
            }
        }
        ClientMessage::ClearAyah => {
            if user_id != teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Only the teacher can clear ayah")
                    .await;
                return;
            }
            if state
                .rooms
                .clear_current_ayah(session_id, user_id)
                .await
                .is_err()
            {
                state
                    .rooms
                    .send_error(session_id, user_id, "clear-ayah failed")
                    .await;
            }
        }
        ClientMessage::CurrentPage { page } => {
            tracing::debug!(%user_id, page = *page, "SYNCDBG recv current-page");
            if user_id != teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Only the teacher can set page")
                    .await;
                return;
            }
            match state
                .rooms
                .set_current_page(session_id, *page, user_id)
                .await
            {
                Ok(()) => {}
                Err("invalid_page") => {
                    state
                        .rooms
                        .send_error(session_id, user_id, "Invalid page")
                        .await;
                }
                Err(_) => {
                    state
                        .rooms
                        .send_error(session_id, user_id, "current-page failed")
                        .await;
                }
            }
        }
        ClientMessage::SetContentMode { mode } => {
            if user_id != teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Only the teacher can set content mode")
                    .await;
                return;
            }
            match state
                .rooms
                .set_content_mode(session_id, mode, user_id)
                .await
            {
                Ok(()) => {}
                Err("invalid_mode") => {
                    state
                        .rooms
                        .send_error(session_id, user_id, "Invalid content mode")
                        .await;
                }
                Err(_) => {
                    state
                        .rooms
                        .send_error(session_id, user_id, "set-content-mode failed")
                        .await;
                }
            }
        }
        ClientMessage::GradeNotification {
            student_id,
            grade,
            notes,
        } => {
            if user_id != teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Only the teacher can send grades")
                    .await;
                return;
            }
            let msg = ServerMessage::GradeNotification {
                grade: grade.clone(),
                notes: notes.clone(),
            };
            state
                .rooms
                .send_to(session_id, *student_id, &msg)
                .await;
        }
        ClientMessage::CreateAnnotation {
            recitation_id,
            surah,
            ayah,
            word_position,
            error_severity,
            error_category,
            teacher_comment,
            annotation_kind,
        } => {
            if user_id != teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Only the teacher can create annotations")
                    .await;
                return;
            }

            let valid_sev = matches!(error_severity.as_str(), "jali" | "khafi");
            let valid_cat = matches!(
                error_category.as_str(),
                "harf" | "haraka" | "kalima" | "waqf_qabih" | "makharij" | "sifat"
                    | "tafkhim" | "madd" | "ghunnah" | "noon_sakin" | "meem_sakin"
                    | "waqf_ibtida" | "shadda" | "other"
            );
            let valid_kind = matches!(
                annotation_kind.as_str(),
                "error" | "repeat" | "good" | "note"
            );
            if !valid_sev || !valid_cat || !valid_kind {
                tracing::warn!(
                    %session_id,
                    %error_severity,
                    %error_category,
                    %annotation_kind,
                    "create-annotation: invalid payload fields"
                );
                state
                    .rooms
                    .send_error(session_id, user_id, "Invalid annotation payload")
                    .await;
                return;
            }

            let ctx = match crate::api::handlers::error_annotations_db::fetch_recitation_context(
                &state.db,
                *recitation_id,
            )
            .await
            {
                Ok(Some(ctx)) => ctx,
                _ => {
                    tracing::warn!(
                        %session_id,
                        %recitation_id,
                        "create-annotation: recitation not found"
                    );
                    state
                        .rooms
                        .send_error(session_id, user_id, "Recitation not found")
                        .await;
                    return;
                }
            };
            // Recitation must belong to this live session; teacher_id on row may be NULL on legacy rows.
            if ctx.2 != Some(session_id) {
                tracing::warn!(
                    %session_id,
                    rec_session = ?ctx.2,
                    %recitation_id,
                    "create-annotation: recitation session mismatch"
                );
                state
                    .rooms
                    .send_error(session_id, user_id, "Recitation not in this session")
                    .await;
                return;
            }
            if let Some(row_teacher) = ctx.0 {
                if row_teacher != teacher_id {
                    tracing::warn!(
                        %session_id,
                        %recitation_id,
                        row_teacher = %row_teacher,
                        room_teacher = %teacher_id,
                        "create-annotation: teacher mismatch on recitation row"
                    );
                    state
                        .rooms
                        .send_error(session_id, user_id, "Not your recitation")
                        .await;
                    return;
                }
            }

            let input = crate::api::handlers::error_annotations_db::CreateAnnotationInput {
                recitation_id: *recitation_id,
                surah: *surah,
                ayah: *ayah,
                word_position: *word_position,
                error_severity: error_severity.clone(),
                error_category: error_category.clone(),
                teacher_comment: teacher_comment.clone(),
                annotation_kind: annotation_kind.clone(),
            };

            match crate::api::handlers::error_annotations_db::insert_annotation(&state.db, &input).await {
                Ok(outcome) => {
                    tracing::info!(
                        %session_id,
                        annotation_id = %outcome.annotation.id,
                        %recitation_id,
                        "annotation created (ws)"
                    );
                    for id in &outcome.deleted_ids {
                        let rm = ServerMessage::AnnotationRemoved {
                            annotation_id: *id,
                        };
                        state.rooms.broadcast(session_id, &rm, None).await;
                    }
                    let msg = ServerMessage::AnnotationAdded {
                        annotation: outcome.annotation,
                    };
                    state.rooms.broadcast(session_id, &msg, None).await;
                }
                Err(e) => {
                    tracing::warn!(error = %e, "insert annotation (ws) failed");
                    state
                        .rooms
                        .send_error(session_id, user_id, "Annotation save failed")
                        .await;
                }
            }
        }
        ClientMessage::RemoveAnnotation { annotation_id } => {
            if user_id != teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Only the teacher can remove annotations")
                    .await;
                return;
            }

            let row = match crate::api::handlers::error_annotations_db::fetch_annotation_for_delete(
                &state.db,
                *annotation_id,
            )
            .await
            {
                Ok(Some(r)) => r,
                _ => {
                    state
                        .rooms
                        .send_error(session_id, user_id, "Annotation not found")
                        .await;
                    return;
                }
            };
            if row.1 != Some(teacher_id) {
                state
                    .rooms
                    .send_error(session_id, user_id, "Not your annotation")
                    .await;
                return;
            }

            match crate::api::handlers::error_annotations_db::delete_annotation_row(
                &state.db,
                *annotation_id,
            )
            .await
            {
                Ok(n) if n > 0 => {
                    let msg = ServerMessage::AnnotationRemoved {
                        annotation_id: *annotation_id,
                    };
                    state.rooms.broadcast(session_id, &msg, None).await;
                }
                _ => {
                    state
                        .rooms
                        .send_error(session_id, user_id, "Annotation delete failed")
                        .await;
                }
            }
        }
        ClientMessage::StrokeAdd {
            page,
            points,
            color,
            width,
        } => {
            if user_id != teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Only the teacher can draw")
                    .await;
                return;
            }
            let points = match crate::api::handlers::session_strokes::validate_stroke_payload(
                *page, points, color, *width,
            ) {
                Ok(p) => p,
                Err(code) => {
                    let msg = match code {
                        "invalid_page" => "Invalid stroke page",
                        "invalid_color" => "Invalid stroke color",
                        "invalid_width" => "Invalid stroke width",
                        _ => "Invalid stroke payload",
                    };
                    state.rooms.send_error(session_id, user_id, msg).await;
                    return;
                }
            };
            match crate::api::handlers::session_strokes::insert_stroke(
                &state.db,
                session_id,
                *page,
                points,
                color,
                *width,
                user_id,
            )
            .await
            {
                Ok(stroke) => {
                    let msg = ServerMessage::StrokeAdded { stroke };
                    state.rooms.broadcast(session_id, &msg, None).await;
                }
                Err(e) => {
                    tracing::error!(error = %e, %session_id, "stroke-add insert failed");
                    state
                        .rooms
                        .send_error(session_id, user_id, "stroke-add failed")
                        .await;
                }
            }
        }
        ClientMessage::StrokeUndo { page } => {
            if user_id != teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Only the teacher can undo strokes")
                    .await;
                return;
            }
            if let Some(p) = page {
                if !(1..=604).contains(p) {
                    state
                        .rooms
                        .send_error(session_id, user_id, "Invalid undo page")
                        .await;
                    return;
                }
            }
            match crate::api::handlers::session_strokes::delete_last_teacher_stroke(
                &state.db,
                session_id,
                *page,
                user_id,
            )
            .await
            {
                Ok(Some(stroke_id)) => {
                    let msg = ServerMessage::StrokeRemoved { stroke_id };
                    state.rooms.broadcast(session_id, &msg, None).await;
                }
                Ok(None) => {
                    // Nothing to undo — silent no-op.
                }
                Err(e) => {
                    tracing::error!(error = %e, %session_id, "stroke-undo failed");
                    state
                        .rooms
                        .send_error(session_id, user_id, "stroke-undo failed")
                        .await;
                }
            }
        }
        ClientMessage::StrokesClear { page } => {
            if user_id != teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Only the teacher can clear strokes")
                    .await;
                return;
            }
            if let Some(p) = page {
                if !(1..=604).contains(p) {
                    state
                        .rooms
                        .send_error(session_id, user_id, "Invalid clear page")
                        .await;
                    return;
                }
            }
            match crate::api::handlers::session_strokes::clear_strokes_for_surface(
                &state.db,
                session_id,
                *page,
            )
            .await
            {
                Ok(_) => {
                    let msg = ServerMessage::StrokesCleared { page: *page };
                    state.rooms.broadcast(session_id, &msg, None).await;
                }
                Err(e) => {
                    tracing::error!(error = %e, %session_id, "strokes-clear failed");
                    state
                        .rooms
                        .send_error(session_id, user_id, "strokes-clear failed")
                        .await;
                }
            }
        }
        ClientMessage::RaiseHand => {
            if user_id == teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Students only can raise hand")
                    .await;
                return;
            }
            if state.rooms.raise_hand(session_id, user_id).await.is_err() {
                state
                    .rooms
                    .send_error(session_id, user_id, "raise-hand failed")
                    .await;
            }
        }
        ClientMessage::LowerHand => {
            if user_id == teacher_id {
                state
                    .rooms
                    .send_error(session_id, user_id, "Students only can lower hand")
                    .await;
                return;
            }
            if state.rooms.lower_hand(session_id, user_id).await.is_err() {
                state
                    .rooms
                    .send_error(session_id, user_id, "lower-hand failed")
                    .await;
            }
        }
    }
}
