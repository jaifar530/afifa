// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-030: the live side of a switch of a حلقة in progress (plan 4.3,
//! contract 2.4, D8).
//!
//! `PUT /api/sessions/{id}/venue` decides that the mode in effect of a حلقة in
//! progress changed and stores it (`venue_changed_at/by`, audit
//! `session_venue_switched`). Then [`after_switch`]:
//!
//! 1. sends `venue-changed {venue, join_code}` to every WebSocket connection
//!    of the حلقة (never the Meet address);
//! 2. towards Google Meet: opens the room when it is one Afifa made in the
//!    أميرة's Google account (AF-035 fix pass 1, review 1:
//!    `meet_life::open_at_start`, as a start does; its result is the venue
//!    answer's `meet_open`), stops a running recording (AF-007) and, after
//!    [`GRACE`] (`AppState::venue_switch_grace`), closes the Afifa room
//!    ([`close_after_switch`]) **without** ending the حلقة: it stays
//!    `in_progress` and the stuck-حلقة job completes it 30 minutes after its
//!    scheduled end.
//!
//! The close re-reads the حلقة when it fires (D8) and does nothing unless it
//! is still `in_progress`, Meet is still in effect, and no later switch
//! happened (`venue_changed_at` is still the one of this switch), so a quick
//! switch back, an end in the same minute, or a second switch never empties a
//! room that is in use.

use std::time::Duration;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::Mode;
use crate::api::ws::messages::{ServerMessage, CODE_VENUE_IS_MEET};
use crate::api::AppState;

/// Plan 4.3: the Afifa room stays open this long after a switch to Meet, so
/// everyone sees the notice and can press «انتقلي الآن».
pub const GRACE: Duration = Duration::from_secs(60);

/// Time the LiveKit calls of the close may take.
const LIVEKIT_TIMEOUT: Duration = Duration::from_secs(10);

/// After a committed switch of `session_id` to `to` (its mode in effect).
/// `stamp`: the حلقة's `venue_changed_at` written by this switch. Returns
/// `meet_open` (`ok` | `failed` | `unmanaged`) when the switch was to a Meet
/// room Afifa made, else `None`.
pub async fn after_switch(
    state: &AppState,
    session_id: Uuid,
    to: Mode,
    join_code: &str,
    stamp: Option<DateTime<Utc>>,
) -> Option<&'static str> {
    let msg = ServerMessage::VenueChanged {
        venue: to.key().to_string(),
        join_code: super::display(join_code),
    };
    state.rooms.broadcast(session_id, &msg, None).await;
    if to != Mode::GoogleMeet {
        return None;
    }
    // AF-035 fix pass 1 (review 1): the room was closed at the start (the
    // حلقة began in the Afifa room); students sent to it must not knock.
    // `None` for a pasted link.
    let meet_open = crate::google::meet_life::open_at_start(state, session_id, Utc::now()).await;
    // AF-007: nothing is recorded in Meet. In the background: a slow
    // recorder must not hold the أميرة's answer (the call has its timeout).
    let st = state.clone();
    tokio::spawn(async move {
        crate::recording::stop_for_session(&st, session_id).await;
    });
    if let Some(stamp) = stamp {
        schedule_close(state, session_id, stamp);
    }
    meet_open
}

/// Runs [`close_after_switch`] after `AppState::venue_switch_grace`.
pub fn schedule_close(state: &AppState, session_id: Uuid, stamp: DateTime<Utc>) {
    let st = state.clone();
    let grace = state.venue_switch_grace;
    tokio::spawn(async move {
        tokio::time::sleep(grace).await;
        close_after_switch(&st, session_id, stamp).await;
    });
}

/// The delayed close of the Afifa room after a switch to Meet (D8). Returns
/// whether it closed the room. Reads the حلقة again: nothing happens unless
/// it is still `in_progress`, Meet is in effect, and its `venue_changed_at`
/// is still `stamp`. Then everyone still connected gets `error` with code
/// `venue_is_meet` and a close frame (not `session-ended`), the room leaves
/// the server's memory, and the LiveKit room is emptied. The حلقة is not
/// completed.
pub async fn close_after_switch(state: &AppState, session_id: Uuid, stamp: DateTime<Utc>) -> bool {
    // (status, venue_changed_at) of the حلقة now.
    type Now = (String, Option<DateTime<Utc>>);
    let row: Result<Option<Now>, sqlx::Error> =
        sqlx::query_as("SELECT status::text, venue_changed_at FROM sessions WHERE id = $1")
            .bind(session_id)
            .fetch_optional(&state.db)
            .await;
    let (status, changed_at) = match row {
        Ok(Some(r)) => r,
        Ok(None) => return false,
        Err(e) => {
            tracing::warn!(%session_id, error = %e, "venue switch: could not read the session; room left open");
            return false;
        }
    };
    if status != "in_progress" || changed_at != Some(stamp) {
        tracing::info!(%session_id, %status, "venue switch: the session changed since; room left alone");
        return false;
    }
    match super::session_mode(&state.db, session_id).await {
        Ok(Some(Mode::GoogleMeet)) => {}
        Ok(_) => {
            tracing::info!(%session_id, "venue switch: Meet no longer in effect; room left alone");
            return false;
        }
        Err(e) => {
            tracing::warn!(%session_id, error = %e, "venue switch: could not read the mode; room left open");
            return false;
        }
    }
    let users = state
        .rooms
        .close_for_venue_change(session_id, CODE_VENUE_IS_MEET)
        .await;
    for user_id in &users {
        crate::api::ws::signaling::drop_from_media(state, session_id, *user_id);
    }
    // Also whoever holds a token without the WebSocket.
    let livekit = state.livekit.clone();
    tokio::spawn(async move {
        match tokio::time::timeout(LIVEKIT_TIMEOUT, livekit.delete_room(session_id)).await {
            Ok(Ok(())) => {
                tracing::info!(%session_id, "LiveKit room closed after the switch to Meet")
            }
            Ok(Err(e)) => {
                tracing::debug!(%session_id, error = %e, "LiveKit delete room after the switch")
            }
            Err(_) => tracing::warn!(%session_id, "LiveKit delete room timed out"),
        }
    });
    tracing::info!(%session_id, users = users.len(), "Afifa room closed after the switch to Google Meet");
    true
}

/// AF-030 review L2 (AF-035 build notes D6): a running حلقة whose mode in
/// effect changed because the admin turned the Meet switch on or off.
#[derive(Clone, Debug)]
pub struct AdminMoved {
    pub session_id: Uuid,
    pub to: Mode,
    pub join_code: String,
    pub stamp: DateTime<Utc>,
}

/// On the transaction that stores the admin's switch (`on` is its new value,
/// changed from `!on`): every `in_progress` online حلقة whose mode in effect
/// changes with it (its mode, own or the series', is Meet and a pasted link
/// exists) gets `venue_changed_at/by` and an audit row
/// `session_venue_switched` `{from, to, apply_to_series: false, by:
/// "admin_switch"}`, exactly as the أميرة's own switch. The caller runs
/// [`after_admin_switch`] after the commit.
pub async fn admin_switch_changed(
    conn: &mut sqlx::PgConnection,
    who: crate::audit::Who<'_>,
    ip: Option<std::net::IpAddr>,
    admin_id: Uuid,
    on: bool,
) -> Result<Vec<AdminMoved>, sqlx::Error> {
    type Row = (Uuid, String, String, DateTime<Utc>);
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "UPDATE sessions s SET venue_changed_at = now(), venue_changed_by = $1 \
         FROM rooms r \
         WHERE r.id = s.room_id AND s.status::text = 'in_progress' AND r.delivery_mode = 'online' \
           AND COALESCE(s.venue, r.venue) = '{meet}' AND {has_link} \
         RETURNING s.id, r.name, r.join_code, s.venue_changed_at",
        meet = super::VENUE_MEET,
        has_link = super::HAS_MEET_LINK_SQL,
    ))
    .bind(admin_id)
    .fetch_all(&mut *conn)
    .await?;
    let (from, to) = if on {
        (Mode::Livekit, Mode::GoogleMeet)
    } else {
        (Mode::GoogleMeet, Mode::Livekit)
    };
    let mut moved = Vec::with_capacity(rows.len());
    for (session_id, room_name, join_code, stamp) in rows {
        let label = format!("{room_name} / {session_id}");
        crate::audit::record(
            &mut *conn,
            who,
            crate::audit::Action::SessionVenueSwitched,
            crate::audit::Target::session(session_id, &label),
            serde_json::json!({ "from": from.key(), "to": to.key(), "apply_to_series": false, "by": "admin_switch" }),
            ip,
        )
        .await?;
        moved.push(AdminMoved {
            session_id,
            to,
            join_code,
            stamp,
        });
    }
    Ok(moved)
}

/// After the admin's switch committed: the switch protocol ([`after_switch`])
/// for every حلقة [`admin_switch_changed`] moved: the notice on its
/// WebSocket, and towards Meet the open of a Google-made room, the recording
/// stop and the close after the grace.
pub async fn after_admin_switch(state: &AppState, moved: &[AdminMoved]) {
    for m in moved {
        tracing::info!(session_id = %m.session_id, to = m.to.key(), "admin Meet switch: running session moves");
        let meet_open = after_switch(state, m.session_id, m.to, &m.join_code, Some(m.stamp)).await;
        if let Some(meet_open) = meet_open {
            tracing::info!(session_id = %m.session_id, meet_open, "admin Meet switch: Google-made room opened");
        }
    }
}

/// AF-030 review L8: on backend start, the LiveKit rooms of `in_progress`
/// حلقات held on Meet are deleted (a restart inside the grace lost the
/// delayed close). Idempotent; a missing room only logs. Returns the ids
/// asked for.
pub async fn close_meet_livekit_rooms_at_start(state: &AppState) -> Vec<Uuid> {
    let enabled = match super::meet_delivery_enabled(&state.db).await {
        Ok(on) => on,
        Err(e) => {
            tracing::warn!(error = %e, "start-up: could not read the Meet switch; LiveKit rooms left alone");
            return Vec::new();
        }
    };
    if !enabled {
        return Vec::new();
    }
    let ids: Vec<Uuid> = match sqlx::query_scalar(&format!(
        "SELECT s.id FROM sessions s JOIN rooms r ON r.id = s.room_id \
         WHERE s.status::text = 'in_progress' AND r.delivery_mode = 'online' \
           AND COALESCE(s.venue, r.venue) = '{meet}' AND {has_link}",
        meet = super::VENUE_MEET,
        has_link = super::HAS_MEET_LINK_SQL,
    ))
    .fetch_all(&state.db)
    .await
    {
        Ok(ids) => ids,
        Err(e) => {
            tracing::warn!(error = %e, "start-up: could not list the running Meet sessions");
            return Vec::new();
        }
    };
    for session_id in &ids {
        match tokio::time::timeout(LIVEKIT_TIMEOUT, state.livekit.delete_room(*session_id)).await {
            Ok(Ok(())) => tracing::info!(%session_id, "start-up: LiveKit room of a Meet session deleted"),
            Ok(Err(e)) => tracing::debug!(%session_id, error = %e, "start-up: LiveKit delete room (none there?)"),
            Err(_) => tracing::warn!(%session_id, "start-up: LiveKit delete room timed out"),
        }
    }
    ids
}
