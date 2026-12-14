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
//! 2. towards Google Meet: stops a running recording (AF-007) and, after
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
/// `stamp`: the حلقة's `venue_changed_at` written by this switch.
pub async fn after_switch(
    state: &AppState,
    session_id: Uuid,
    to: Mode,
    join_code: &str,
    stamp: Option<DateTime<Utc>>,
) {
    let msg = ServerMessage::VenueChanged {
        venue: to.key().to_string(),
        join_code: super::display(join_code),
    };
    state.rooms.broadcast(session_id, &msg, None).await;
    if to != Mode::GoogleMeet {
        return;
    }
    // AF-007: nothing is recorded in Meet. In the background: a slow
    // recorder must not hold the أميرة's answer (the call has its timeout).
    let st = state.clone();
    tokio::spawn(async move {
        crate::recording::stop_for_session(&st, session_id).await;
    });
    if let Some(stamp) = stamp {
        schedule_close(state, session_id, stamp);
    }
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
