// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use std::collections::HashMap;

use axum::extract::ws::Message;
use chrono::{DateTime, Utc};
use tokio::sync::mpsc;
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::api::ws::messages::{AyahPosition, ParticipantInfo, ServerMessage};

/// In-memory live session state (WebSocket senders).
pub struct SessionState {
    #[allow(dead_code)]
    pub session_id: Uuid,
    pub room_id: Uuid,
    pub teacher_id: Uuid,
    pub participants: HashMap<Uuid, ParticipantState>,
    pub active_reciter_id: Option<Uuid>,
    pub current_ayah: Option<AyahPosition>,
    pub current_page: Option<i32>,
    /// Live content surface: `"mushaf"` | `"board"`.
    pub content_mode: String,
    /// Students with hand raised, ordered by raise time (oldest first).
    pub raised_hands: Vec<Uuid>,
    /// Updated on join, leave, and any client activity (for empty-session idle timeout).
    pub last_activity: DateTime<Utc>,
}

pub struct ParticipantState {
    pub user_id: Uuid,
    pub name: String,
    pub role: String,
    /// AF-019 phase 5: the account role, shown to everyone.
    pub account_role: String,
    pub is_muted: bool,
    pub joined_at: chrono::DateTime<chrono::Utc>,
    pub tx: mpsc::UnboundedSender<Message>,
}

/// AF-019 (S9): session role of someone who only listens (the admin; phase 5
/// also a supervisor in her teacher's session). Not counted against the
/// room's seats, never the reciter, no raised hand, always in the list.
pub const OBSERVER_ROLE: &str = "observer";
/// Session role of the halaqah's teacher in a live session (not the account
/// role; `authz::LiveRole` decides who gets it).
pub const TEACHER_ROLE: &str = "teacher";
/// Session role of an approved student in a live session.
pub const STUDENT_ROLE: &str = "student";

pub struct RoomManager {
    sessions: RwLock<HashMap<Uuid, SessionState>>,
}

impl RoomManager {
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
        }
    }

    fn is_teacher_user(session: &SessionState, user_id: Uuid) -> bool {
        user_id == session.teacher_id
    }

    /// Default live content mode — always mushaf; board is opt-in via the teacher toggle.
    pub fn default_content_mode(_halaqah_type: &str) -> String {
        "mushaf".to_string()
    }

    /// Adds or replaces a participant's outbound channel.
    /// `max_participants` is typically `max_students + 1` (teacher + students).
    /// If `user_id` is already connected, the old WebSocket receives an error and is replaced (latest tab wins).
    /// `default_content_mode` is applied only when the in-memory session is first created.
    #[allow(clippy::too_many_arguments)]
    pub async fn join_session(
        &self,
        session_id: Uuid,
        room_id: Uuid,
        teacher_id: Uuid,
        user_id: Uuid,
        name: String,
        role: String,
        account_role: String,
        tx: mpsc::UnboundedSender<Message>,
        max_participants: usize,
        _default_content_mode: String,
    ) -> Result<ServerMessage, &'static str> {
        let mut guard = self.sessions.write().await;
        let session = guard.entry(session_id).or_insert_with(|| SessionState {
            session_id,
            room_id,
            teacher_id,
            participants: HashMap::new(),
            active_reciter_id: None,
            current_ayah: None,
            current_page: None,
            // Always mushaf for new live rooms (ignore legacy hifz→board seeding).
            content_mode: "mushaf".to_string(),
            raised_hands: Vec::new(),
            last_activity: Utc::now(),
        });

        if session.room_id != room_id || session.teacher_id != teacher_id {
            return Err("session_mismatch");
        }

        if let Some(old) = session.participants.remove(&user_id) {
            let _ = Self::send_json(
                &old.tx,
                &ServerMessage::error("Connected from another tab"),
            );
        } else if role != OBSERVER_ROLE
            && session.participants.values().filter(|p| p.role != OBSERVER_ROLE).count() >= max_participants
        {
            // AF-019 (S9): observers (the admin) take no seat.
            return Err("room_full");
        }

        // Legacy hifz rooms were seeded as `board`. If the teacher is (re)joining an
        // otherwise empty live room, re-seed mushaf as the default surface.
        if role == TEACHER_ROLE
            && session.participants.is_empty()
            && session.content_mode == "board"
        {
            session.content_mode = "mushaf".to_string();
        }

        session.last_activity = Utc::now();

        let joined_at = Utc::now();
        let is_teacher = role == TEACHER_ROLE;
        let is_muted = !is_teacher;

        session.participants.insert(
            user_id,
            ParticipantState {
                user_id,
                name: name.clone(),
                role: role.clone(),
                account_role,
                is_muted,
                joined_at,
                tx,
            },
        );

        RoomManager::apply_classroom_mute_rules(session);

        Ok(ServerMessage::RoomState {
            participants: Self::participant_infos(session),
            active_reciter_id: session.active_reciter_id,
            current_ayah: session.current_ayah.clone(),
            current_page: session.current_page,
            content_mode: session.content_mode.clone(),
            raised_hands: session.raised_hands.clone(),
            session_id,
            room_id,
        })
    }

    fn participant_infos(session: &SessionState) -> Vec<ParticipantInfo> {
        let mut v: Vec<ParticipantInfo> = session
            .participants
            .values()
            .map(|p| ParticipantInfo {
                user_id: p.user_id,
                name: p.name.clone(),
                role: p.role.clone(),
                account_role: p.account_role.clone(),
                is_muted: p.is_muted,
                joined_at: p.joined_at,
            })
            .collect();
        v.sort_by_key(|p| p.joined_at);
        v
    }

    /// Enforces: non-reciter students muted; teacher never auto-muted by rules here.
    fn apply_classroom_mute_rules(session: &mut SessionState) {
        let reciter = session.active_reciter_id;
        let teacher_id = session.teacher_id;
        let uids: Vec<Uuid> = session.participants.keys().copied().collect();
        for uid in uids {
            if uid == teacher_id {
                continue;
            }
            if let Some(p) = session.participants.get_mut(&uid) {
                p.is_muted = Some(uid) != reciter;
            }
        }
    }

    pub async fn leave_session(&self, session_id: Uuid, user_id: Uuid) {
        self.leave_session_if(session_id, user_id, None).await;
    }

    /// AF-019 phase 5: leaves only if `tx` is still her connection. A second
    /// tab replaces the first (see [`Self::join_session`]); when the first
    /// one closes, the second stays in the list (no hidden listener). Returns
    /// whether she was removed.
    pub async fn leave_connection(
        &self,
        session_id: Uuid,
        user_id: Uuid,
        tx: &mpsc::UnboundedSender<Message>,
    ) -> bool {
        self.leave_session_if(session_id, user_id, Some(tx)).await
    }

    async fn leave_session_if(
        &self,
        session_id: Uuid,
        user_id: Uuid,
        only: Option<&mpsc::UnboundedSender<Message>>,
    ) -> bool {
        let mut guard = self.sessions.write().await;
        let Some(session) = guard.get_mut(&session_id) else {
            return false;
        };
        match (session.participants.get(&user_id), only) {
            (None, _) => return false,
            (Some(p), Some(tx)) if !p.tx.same_channel(tx) => return false,
            (Some(_), _) => {}
        }
        session.participants.remove(&user_id);
        let hand_was_raised = Self::remove_raised_hand(session, user_id);
        session.last_activity = Utc::now();
        if session.active_reciter_id == Some(user_id) {
            session.active_reciter_id = None;
        }
        let empty = session.participants.is_empty();
        if empty {
            // Drop empty rooms immediately so the next join re-seeds content_mode
            // (avoids a stale `board` default sticking across reconnects).
            guard.remove(&session_id);
        }
        drop(guard);
        if hand_was_raised && !empty {
            let msg = ServerMessage::HandChanged {
                user_id,
                raised: false,
            };
            self.broadcast(session_id, &msg, None).await;
        }
        true
    }

    fn remove_raised_hand(session: &mut SessionState, user_id: Uuid) -> bool {
        let before = session.raised_hands.len();
        session.raised_hands.retain(|id| *id != user_id);
        session.raised_hands.len() != before
    }

    pub async fn touch_activity(&self, session_id: Uuid) {
        let mut guard = self.sessions.write().await;
        if let Some(session) = guard.get_mut(&session_id) {
            session.last_activity = Utc::now();
        }
    }

    /// Sessions with no participants whose last activity is older than the cutoff (e.g. 10 minutes ago).
    pub async fn inactive_empty_sessions(&self, idle_before: DateTime<Utc>) -> Vec<Uuid> {
        let guard = self.sessions.read().await;
        guard
            .iter()
            .filter(|(_, s)| s.participants.is_empty() && s.last_activity < idle_before)
            .map(|(id, _)| *id)
            .collect()
    }

    /// AF-030: the sessions whose live room is held in memory (people may
    /// be connected). The stuck-حلقة job and the join link's rule 1 leave
    /// these alone (D7).
    pub async fn session_ids(&self) -> Vec<Uuid> {
        self.sessions.read().await.keys().copied().collect()
    }

    /// AF-039: how many people are connected to the session's live room
    /// (0 when it is not held in memory).
    pub async fn participant_count(&self, session_id: Uuid) -> usize {
        self.sessions
            .read()
            .await
            .get(&session_id)
            .map_or(0, |s| s.participants.len())
    }

    /// Active reciter after any room mutation (e.g. sync SFU after leave).
    pub async fn get_active_reciter(&self, session_id: Uuid) -> Option<Uuid> {
        let guard = self.sessions.read().await;
        guard
            .get(&session_id)
            .and_then(|s| s.active_reciter_id)
    }

    pub async fn is_active_reciter(&self, session_id: Uuid, user_id: Uuid) -> bool {
        let guard = self.sessions.read().await;
        guard
            .get(&session_id)
            .map(|s| s.active_reciter_id == Some(user_id))
            .unwrap_or(false)
    }

    fn send_json(
        tx: &mpsc::UnboundedSender<Message>,
        msg: &ServerMessage,
    ) -> Result<(), ()> {
        let text = msg.to_ws_text().map_err(|_| ())?;
        tx.send(Message::Text(text.into())).map_err(|_| ())
    }

    pub async fn broadcast(
        &self,
        session_id: Uuid,
        message: &ServerMessage,
        exclude_user_id: Option<Uuid>,
    ) {
        let guard = self.sessions.read().await;
        let Some(session) = guard.get(&session_id) else {
            if matches!(message, ServerMessage::CurrentPage { .. }) {
                tracing::debug!("SYNCDBG broadcast current-page recipients=0 (no session)");
            }
            return;
        };
        let mut sent = 0usize;
        for (uid, p) in &session.participants {
            if exclude_user_id == Some(*uid) {
                continue;
            }
            if Self::send_json(&p.tx, message).is_ok() {
                sent += 1;
            }
        }
        if matches!(message, ServerMessage::CurrentPage { .. }) {
            tracing::debug!(
                "SYNCDBG broadcast current-page recipients={} exclude={:?} participants={}",
                sent,
                exclude_user_id,
                session.participants.len()
            );
        }
    }

    pub async fn send_to(&self, session_id: Uuid, user_id: Uuid, message: &ServerMessage) {
        let guard = self.sessions.read().await;
        let Some(session) = guard.get(&session_id) else {
            return;
        };
        let Some(p) = session.participants.get(&user_id) else {
            return;
        };
        let _ = Self::send_json(&p.tx, message);
    }

    pub async fn send_error(&self, session_id: Uuid, user_id: Uuid, message: impl Into<String>) {
        let msg = ServerMessage::error(message);
        self.send_to(session_id, user_id, &msg).await;
    }

    pub async fn set_active_reciter(
        &self,
        session_id: Uuid,
        new_reciter: Uuid,
        requester_id: Uuid,
    ) -> Result<(), &'static str> {
        let mut guard = self.sessions.write().await;
        let session = guard
            .get_mut(&session_id)
            .ok_or("no_session")?;

        if !Self::is_teacher_user(session, requester_id) {
            return Err("forbidden");
        }

        match session.participants.get(&new_reciter) {
            None => return Err("unknown_user"),
            // AF-019 (S9): an observer only listens.
            Some(p) if p.role == OBSERVER_ROLE => return Err("forbidden"),
            Some(_) => {}
        }

        session.active_reciter_id = Some(new_reciter);
        let hand_lowered = Self::remove_raised_hand(session, new_reciter);
        Self::apply_classroom_mute_rules(session);

        let reciter_msg = ServerMessage::ReciterChanged {
            user_id: session.active_reciter_id,
        };
        for p in session.participants.values() {
            let _ = Self::send_json(&p.tx, &reciter_msg);
        }
        for p in session.participants.values() {
            let m = ServerMessage::MuteChanged {
                user_id: p.user_id,
                muted: p.is_muted,
            };
            let _ = Self::send_json(&p.tx, &m);
        }
        if hand_lowered {
            let hand_msg = ServerMessage::HandChanged {
                user_id: new_reciter,
                raised: false,
            };
            for p in session.participants.values() {
                let _ = Self::send_json(&p.tx, &hand_msg);
            }
        }
        Ok(())
    }

    pub async fn clear_active_reciter(
        &self,
        session_id: Uuid,
        requester_id: Uuid,
    ) -> Result<(), &'static str> {
        let mut guard = self.sessions.write().await;
        let session = guard
            .get_mut(&session_id)
            .ok_or("no_session")?;

        if !Self::is_teacher_user(session, requester_id) {
            return Err("forbidden");
        }

        session.active_reciter_id = None;
        Self::apply_classroom_mute_rules(session);

        let reciter_msg = ServerMessage::ReciterChanged {
            user_id: session.active_reciter_id,
        };
        for p in session.participants.values() {
            let _ = Self::send_json(&p.tx, &reciter_msg);
        }
        for p in session.participants.values() {
            let m = ServerMessage::MuteChanged {
                user_id: p.user_id,
                muted: p.is_muted,
            };
            let _ = Self::send_json(&p.tx, &m);
        }
        Ok(())
    }

    pub async fn set_mute(
        &self,
        session_id: Uuid,
        user_id: Uuid,
        muted: bool,
    ) -> Result<(), &'static str> {
        let mut guard = self.sessions.write().await;
        let session = guard
            .get_mut(&session_id)
            .ok_or("no_session")?;

        let teacher_id = session.teacher_id;
        let active_reciter = session.active_reciter_id;
        let Some(p) = session.participants.get_mut(&user_id) else {
            return Err("not_in_session");
        };

        if user_id == teacher_id {
            p.is_muted = muted;
        } else if active_reciter != Some(user_id) {
            if !muted {
                return Err("cannot_unmute");
            }
            p.is_muted = true;
        } else {
            p.is_muted = muted;
        }

        let m = ServerMessage::MuteChanged { user_id, muted: p.is_muted };
        drop(guard);
        self.broadcast(session_id, &m, None).await;
        Ok(())
    }

    pub async fn set_current_ayah(
        &self,
        session_id: Uuid,
        surah: i32,
        ayah: i32,
        requester_id: Uuid,
    ) -> Result<(), &'static str> {
        let mut guard = self.sessions.write().await;
        let session = guard
            .get_mut(&session_id)
            .ok_or("no_session")?;

        if !Self::is_teacher_user(session, requester_id) {
            return Err("forbidden");
        }

        session.current_ayah = Some(AyahPosition { surah, ayah });
        let msg = ServerMessage::CurrentAyah { surah, ayah };
        drop(guard);
        self.broadcast(session_id, &msg, None).await;
        Ok(())
    }

    pub async fn clear_current_ayah(
        &self,
        session_id: Uuid,
        requester_id: Uuid,
    ) -> Result<(), &'static str> {
        let mut guard = self.sessions.write().await;
        let session = guard
            .get_mut(&session_id)
            .ok_or("no_session")?;

        if !Self::is_teacher_user(session, requester_id) {
            return Err("forbidden");
        }

        session.current_ayah = None;
        let msg = ServerMessage::AyahCleared;
        drop(guard);
        self.broadcast(session_id, &msg, None).await;
        Ok(())
    }

    pub async fn set_current_page(
        &self,
        session_id: Uuid,
        page: i32,
        requester_id: Uuid,
    ) -> Result<(), &'static str> {
        if !(1..=604).contains(&page) {
            return Err("invalid_page");
        }
        let mut guard = self.sessions.write().await;
        let session = guard
            .get_mut(&session_id)
            .ok_or("no_session")?;

        if !Self::is_teacher_user(session, requester_id) {
            return Err("forbidden");
        }

        session.current_page = Some(page);
        let msg = ServerMessage::CurrentPage { page };
        drop(guard);
        self.broadcast(session_id, &msg, None).await;
        Ok(())
    }

    pub async fn set_content_mode(
        &self,
        session_id: Uuid,
        mode: &str,
        requester_id: Uuid,
    ) -> Result<(), &'static str> {
        if mode != "mushaf" && mode != "board" {
            return Err("invalid_mode");
        }
        let mut guard = self.sessions.write().await;
        let session = guard
            .get_mut(&session_id)
            .ok_or("no_session")?;

        if !Self::is_teacher_user(session, requester_id) {
            return Err("forbidden");
        }

        session.content_mode = mode.to_string();
        let msg = ServerMessage::ContentModeChanged {
            mode: mode.to_string(),
        };
        drop(guard);
        self.broadcast(session_id, &msg, None).await;
        Ok(())
    }

    /// Student raises hand. Teachers are rejected.
    pub async fn raise_hand(
        &self,
        session_id: Uuid,
        user_id: Uuid,
    ) -> Result<(), &'static str> {
        let mut guard = self.sessions.write().await;
        let session = guard.get_mut(&session_id).ok_or("no_session")?;
        if Self::is_teacher_user(session, user_id) {
            return Err("forbidden");
        }
        match session.participants.get(&user_id) {
            None => return Err("unknown_user"),
            // AF-019 (S9): an observer only listens.
            Some(p) if p.role == OBSERVER_ROLE => return Err("forbidden"),
            Some(_) => {}
        }
        if session.raised_hands.contains(&user_id) {
            return Ok(());
        }
        session.raised_hands.push(user_id);
        let msg = ServerMessage::HandChanged {
            user_id,
            raised: true,
        };
        drop(guard);
        self.broadcast(session_id, &msg, None).await;
        Ok(())
    }

    /// Student lowers hand.
    pub async fn lower_hand(
        &self,
        session_id: Uuid,
        user_id: Uuid,
    ) -> Result<(), &'static str> {
        let mut guard = self.sessions.write().await;
        let session = guard.get_mut(&session_id).ok_or("no_session")?;
        if Self::is_teacher_user(session, user_id) {
            return Err("forbidden");
        }
        if !Self::remove_raised_hand(session, user_id) {
            return Ok(());
        }
        let msg = ServerMessage::HandChanged {
            user_id,
            raised: false,
        };
        drop(guard);
        self.broadcast(session_id, &msg, None).await;
        Ok(())
    }

    /// Is the user still a participant of the session? The socket loop stops
    /// reading her messages once she is not (AF-019 phase 4, T-STALE).
    pub async fn has_participant(&self, session_id: Uuid, user_id: Uuid) -> bool {
        let guard = self.sessions.read().await;
        guard
            .get(&session_id)
            .is_some_and(|s| s.participants.contains_key(&user_id))
    }

    /// AF-019 phase 5: is `tx` still the user's connection in the session
    /// (not removed, not replaced by another tab)?
    pub async fn is_connection(&self, session_id: Uuid, user_id: Uuid, tx: &mpsc::UnboundedSender<Message>) -> bool {
        let guard = self.sessions.read().await;
        guard
            .get(&session_id)
            .and_then(|s| s.participants.get(&user_id))
            .is_some_and(|p| p.tx.same_channel(tx))
    }

    /// AF-019 phase 5: the user's session role in the session (`teacher`,
    /// `student`, `observer`), or None when she is not in its list. A LiveKit
    /// token for an observer needs it (no hidden listening).
    pub async fn participant_role(&self, session_id: Uuid, user_id: Uuid) -> Option<String> {
        let guard = self.sessions.read().await;
        guard
            .get(&session_id)
            .and_then(|s| s.participants.get(&user_id))
            .map(|p| p.role.clone())
    }

    /// AF-019 phase 5: (session, halaqah, user) of every observer in the live
    /// sessions of `teacher_id`, to check them again after a change of
    /// supervision or role.
    pub async fn observers_of_teacher(&self, teacher_id: Uuid) -> Vec<(Uuid, Uuid, Uuid)> {
        let guard = self.sessions.read().await;
        guard
            .iter()
            .filter(|(_, s)| s.teacher_id == teacher_id)
            .flat_map(|(sid, s)| {
                s.participants
                    .values()
                    .filter(|p| p.role == OBSERVER_ROLE)
                    .map(move |p| (*sid, s.room_id, p.user_id))
            })
            .collect()
    }

    /// AF-019 phase 5: drops the user from one live session: a close frame,
    /// out of the list (no seat, no hand), `UserLeft` to the others. Returns
    /// whether she was there.
    pub async fn disconnect_from(&self, session_id: Uuid, user_id: Uuid) -> bool {
        let tx = {
            let guard = self.sessions.read().await;
            guard
                .get(&session_id)
                .and_then(|s| s.participants.get(&user_id))
                .map(|p| p.tx.clone())
        };
        let Some(tx) = tx else {
            return false;
        };
        let _ = tx.send(Message::Close(None));
        if self.leave_connection(session_id, user_id, &tx).await {
            let left = ServerMessage::UserLeft { user_id };
            self.broadcast(session_id, &left, Some(user_id)).await;
        }
        true
    }

    /// AF-019 phase 4 (T-STALE): after a change of her role, closes every
    /// live-session socket of the user: a close frame is sent and she leaves
    /// the session at once (no more broadcasts, no seat, no raised hand). Her
    /// next join reads the new role from the database. Returns the sessions
    /// she was in (phase 5: the caller also removes her from their LiveKit
    /// rooms).
    pub async fn disconnect_user(&self, user_id: Uuid) -> Vec<Uuid> {
        let sessions: Vec<Uuid> = {
            let guard = self.sessions.read().await;
            guard
                .iter()
                .filter(|(_, s)| s.participants.contains_key(&user_id))
                .map(|(sid, _)| *sid)
                .collect()
        };
        for session_id in &sessions {
            self.disconnect_from(*session_id, user_id).await;
        }
        sessions
    }

    /// AF-030 (plan 4.3, contract 2.4): the حلقة moved to Google Meet. Drops
    /// the session's room from memory **without** ending the حلقة: whoever is
    /// still connected gets `error` with `code` (`venue_is_meet`) and a close
    /// frame, never `session-ended`. Returns the users who were connected (the
    /// caller removes them from the LiveKit room).
    pub async fn close_for_venue_change(&self, session_id: Uuid, code: &str) -> Vec<Uuid> {
        let Some(mut session) = self.sessions.write().await.remove(&session_id) else {
            return Vec::new();
        };
        let notice = ServerMessage::Error {
            message: "The session moved to Google Meet".to_string(),
            code: Some(code.to_string()),
        };
        let mut users = Vec::with_capacity(session.participants.len());
        for (uid, p) in session.participants.drain() {
            let _ = Self::send_json(&p.tx, &notice);
            let _ = p.tx.send(Message::Close(None));
            users.push(uid);
        }
        users
    }

    /// Broadcast `session-ended`, drop all senders, remove session.
    pub async fn close_session(&self, session_id: Uuid) {
        let mut guard = self.sessions.write().await;
        let Some(mut session) = guard.remove(&session_id) else {
            return;
        };

        let ended = ServerMessage::SessionEnded;
        let text = match ended.to_ws_text() {
            Ok(t) => t,
            Err(_) => return,
        };

        for (_uid, p) in session.participants.drain() {
            let _ = p.tx.send(Message::Text(text.clone().into()));
        }
    }
}

impl Default for RoomManager {
    fn default() -> Self {
        Self::new()
    }
}
