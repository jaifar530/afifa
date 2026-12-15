// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-039: starting a حلقة while an earlier one of the same أميرة was left
//! `in_progress`, and the one end path every completion goes through.
//!
//! **Start.** Every start path (`PUT /api/sessions/{id}` with status
//! `in_progress`, the join link's `{"start": true}`, and AF-035's automatic
//! start) takes the per-أميرة advisory lock ([`lock_teacher`]) and then calls
//! [`clear_for_start`] in the same transaction:
//!
//! - another `in_progress` حلقة of hers whose scheduled end
//!   (`scheduled_at + duration_minutes`) is **before** `now` was forgotten: it
//!   is completed (status, calendar sync queued, audit row
//!   `session_auto_completed` with `reason: "next_started"`, the new حلقة's
//!   id and how many people were still connected; build notes D5);
//! - one still inside its scheduled time blocks the start:
//!   [`StartCheck::Busy`] (the callers answer `409
//!   session_already_in_progress` as before) and nothing is changed.
//!
//! After the commit the caller runs [`after_auto_completed`], which gives each
//! forgotten حلقة the ordinary end ([`on_completed`]).
//!
//! **End.** [`on_completed`] is what follows a completion, whoever made it:
//! the live room is told (`session-ended`), the recording stops, open
//! attendance rows get `left_at`, the LiveKit room is deleted, and (except for
//! the stale-completion job, as before) the session summary e-mails are
//! queued. AF-035 phase B2 adds its Meet close here (the marked hook).

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::api::AppState;
use crate::audit;
use crate::rooms::RoomManager;

/// The `reason` of a `session_auto_completed` audit row written by a start.
pub const REASON_NEXT_STARTED: &str = "next_started";

/// Time the LiveKit call of an end may take (it runs in the background).
const LIVEKIT_TIMEOUT: Duration = Duration::from_secs(10);

/// The forgotten حلقة a start completed, as the start answers carry it
/// (`ended_previous`).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct EndedPrevious {
    pub id: Uuid,
    pub title: Option<String>,
    pub scheduled_at: DateTime<Utc>,
}

/// One حلقة completed by [`clear_for_start`].
#[derive(Clone, Debug)]
pub struct AutoEnded {
    pub id: Uuid,
    pub room_id: Uuid,
    pub title: Option<String>,
    pub scheduled_at: DateTime<Utc>,
    /// People still connected to its live room when it was completed.
    pub connected: usize,
}

/// What [`clear_for_start`] found.
#[derive(Clone, Debug)]
pub enum StartCheck {
    /// Nothing blocks the start; these forgotten حلقات were completed in the
    /// transaction (newest first).
    Clear { ended: Vec<AutoEnded> },
    /// Another حلقة of hers is still inside its scheduled time: nothing was
    /// changed.
    Busy { active_session_id: Uuid },
}

impl StartCheck {
    /// The completed حلقات (empty when busy).
    pub fn ended(&self) -> &[AutoEnded] {
        match self {
            StartCheck::Clear { ended } => ended,
            StartCheck::Busy { .. } => &[],
        }
    }
}

/// The value of `ended_previous` in a start answer: the most recent of the
/// completed حلقات (by scheduled start), or `None`.
pub fn ended_previous(ended: &[AutoEnded]) -> Option<EndedPrevious> {
    ended
        .iter()
        .max_by_key(|e| e.scheduled_at)
        .map(|e| EndedPrevious {
            id: e.id,
            title: e.title.clone(),
            scheduled_at: e.scheduled_at,
        })
}

/// Serialises every start of the أميرة's حلقات (the transaction-scoped
/// advisory lock on her id, the key the session PUT has always used).
pub async fn lock_teacher(conn: &mut PgConnection, teacher_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(teacher_id.to_string())
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// A started حلقة that has passed its scheduled end at `now` (the end itself
/// still counts as inside its time).
pub fn past_its_end(
    scheduled_at: DateTime<Utc>,
    duration_minutes: i32,
    now: DateTime<Utc>,
) -> bool {
    scheduled_at + chrono::Duration::minutes(i64::from(duration_minutes.max(0))) < now
}

#[derive(sqlx::FromRow)]
struct Running {
    id: Uuid,
    room_id: Uuid,
    room_name: String,
    title: Option<String>,
    scheduled_at: DateTime<Utc>,
    duration_minutes: i32,
}

/// Before `new_session_id` of `teacher_id` starts at `now`, inside the lock of
/// [`lock_teacher`] and on its transaction: completes her forgotten حلقات
/// (past their scheduled end) or reports the one that blocks the start. `who`
/// is written on the audit rows (the أميرة, or [`audit::Who::System`] for an
/// automatic start); `rooms` gives the number of people still connected.
pub async fn clear_for_start(
    conn: &mut PgConnection,
    rooms: &RoomManager,
    teacher_id: Uuid,
    new_session_id: Uuid,
    who: audit::Who<'_>,
    now: DateTime<Utc>,
) -> Result<StartCheck, sqlx::Error> {
    let running: Vec<Running> = sqlx::query_as(
        "SELECT s.id, s.room_id, r.name AS room_name, s.title, s.scheduled_at, s.duration_minutes \
         FROM sessions s JOIN rooms r ON r.id = s.room_id \
         WHERE r.teacher_id = $1 AND s.status::text = 'in_progress' AND s.id <> $2 \
         ORDER BY s.scheduled_at DESC, s.id \
         FOR UPDATE OF s",
    )
    .bind(teacher_id)
    .bind(new_session_id)
    .fetch_all(&mut *conn)
    .await?;
    if let Some(busy) = running
        .iter()
        .find(|r| !past_its_end(r.scheduled_at, r.duration_minutes, now))
    {
        return Ok(StartCheck::Busy {
            active_session_id: busy.id,
        });
    }
    let mut ended = Vec::with_capacity(running.len());
    for r in running {
        let done = sqlx::query(
            "UPDATE sessions SET status = 'completed'::session_status \
             WHERE id = $1 AND status::text = 'in_progress'",
        )
        .bind(r.id)
        .execute(&mut *conn)
        .await?
        .rows_affected();
        if done == 0 {
            continue;
        }
        crate::google::sync::enqueue_room_sync(&mut *conn, r.room_id).await?;
        let connected = rooms.participant_count(r.id).await;
        let label = format!("{} / {}", r.room_name, r.id);
        audit::record(
            &mut *conn,
            who,
            audit::Action::SessionAutoCompleted,
            audit::Target::session(r.id, &label),
            json!({
                "reason": REASON_NEXT_STARTED,
                "new_session_id": new_session_id,
                "connected": connected,
                "scheduled_at": r.scheduled_at,
                "duration_minutes": r.duration_minutes,
            }),
            None,
        )
        .await?;
        tracing::info!(
            session_id = %r.id,
            %new_session_id,
            connected,
            "forgotten session completed: the teacher started her next one"
        );
        ended.push(AutoEnded {
            id: r.id,
            room_id: r.room_id,
            title: r.title,
            scheduled_at: r.scheduled_at,
            connected,
        });
    }
    Ok(StartCheck::Clear { ended })
}

/// After the start committed: the ordinary end of every حلقة that
/// [`clear_for_start`] completed.
pub async fn after_auto_completed(state: &AppState, ended: &[AutoEnded]) {
    for e in ended {
        on_completed(state, e.id, EndKind::NextStarted).await;
    }
}

/// Who completed a حلقة (what [`on_completed`] does differs only in the
/// summaries).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndKind {
    /// Ended on its page (`PUT /api/sessions/{id}` with `completed`).
    Page,
    /// Completed because the أميرة started her next حلقة (AF-039).
    NextStarted,
    /// AF-030's stale-completion job (30 minutes after its end, nobody in
    /// its room): no summary e-mails, as before.
    Stale,
    /// AF-035 fix pass 1 (review 9): a running حلقة cancelled on its page
    /// (`PUT /api/sessions/{id}` with `cancelled`): the live room, LiveKit
    /// and the Meet room are ended as for any end; no summary e-mails.
    Cancelled,
}

/// What follows the completion of `session_id` (already `completed` in the
/// database, or `cancelled` while it ran: [`EndKind::Cancelled`]): the live
/// room hears `session-ended` and leaves memory, the recording stops, open
/// attendance rows are closed, the LiveKit room is deleted (in the
/// background, logged), and the summary e-mails are queued (not for
/// [`EndKind::Stale`] nor [`EndKind::Cancelled`]).
pub async fn on_completed(state: &AppState, session_id: Uuid, kind: EndKind) {
    crate::api::ws::signaling::on_session_ended(state, session_id).await;
    let livekit = state.livekit.clone();
    tokio::spawn(async move {
        match tokio::time::timeout(LIVEKIT_TIMEOUT, livekit.delete_room(session_id)).await {
            Ok(Ok(())) => tracing::debug!(%session_id, "LiveKit room deleted at the end"),
            Ok(Err(e)) => {
                tracing::debug!(%session_id, error = %e, "LiveKit delete room at the end")
            }
            Err(_) => tracing::warn!(%session_id, "LiveKit delete room at the end timed out"),
        }
    });
    if !matches!(kind, EndKind::Stale | EndKind::Cancelled) {
        let room: Result<Option<(Uuid, String)>, sqlx::Error> = sqlx::query_as(
            "SELECT r.id, r.name FROM sessions s JOIN rooms r ON r.id = s.room_id WHERE s.id = $1",
        )
        .bind(session_id)
        .fetch_optional(&state.db)
        .await;
        match room {
            Ok(Some((room_id, room_name))) => {
                if let Err(e) = crate::notifications::enqueue_session_summaries(
                    &state.db,
                    &state.config,
                    session_id,
                    room_id,
                    &room_name,
                )
                .await
                {
                    tracing::error!(error = %e, %session_id, "failed to enqueue session summary emails");
                }
            }
            Ok(None) => {}
            Err(e) => {
                tracing::error!(error = %e, %session_id, "session end: could not read the room")
            }
        }
    }
    // AF-035 phase B2: the Google-made Meet room of the حلقة goes back to
    // its rest access (every end: page, next started, stale job), and an
    // early end on its page tells the attendance reader.
    crate::google::meet_life::on_session_completed(state, session_id, kind, Utc::now()).await;
}

/// AF-035: every start writes the moment (`sessions.started_at`), any mode;
/// called in the start's transaction once the status is `in_progress`.
pub async fn mark_started(
    conn: &mut PgConnection,
    session_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE sessions SET started_at = $2 WHERE id = $1 AND status::text = 'in_progress'",
    )
    .bind(session_id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// AF-035: after a start committed (every start path): the Google-made Meet
/// room of the حلقة is opened. The start answers carry the result as
/// `meet_open` (`ok` | `failed` | `unmanaged`; `None` when the حلقة is not
/// held in a room Afifa made).
pub async fn after_start(
    state: &AppState,
    session_id: Uuid,
    now: DateTime<Utc>,
) -> Option<&'static str> {
    crate::google::meet_life::open_at_start(state, session_id, now).await
}

/// AF-035 (plan 5.4): the automatic start of a scheduled حلقة whose أميرة
/// is in its Meet room without having pressed «ابدئي الحلقة». The same start
/// as hers: her lock, [`clear_for_start`] (by the server), `in_progress`,
/// `started_at`, calendar sync, then [`after_auto_completed`] and
/// [`after_start`]. Audit `session_auto_started` (actor `system`, `details`
/// from the caller). Nothing happens when her switch to run حلقات is off,
/// when the حلقة is no longer `scheduled`, or when another of hers is still
/// inside its time. `Ok(Some(meet_open))` when it started.
pub async fn start_automatically(
    state: &AppState,
    session_id: Uuid,
    teacher_id: Uuid,
    details: serde_json::Value,
    now: DateTime<Utc>,
) -> Result<Option<Option<&'static str>>, sqlx::Error> {
    let role: Option<String> = sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
        .bind(teacher_id)
        .fetch_optional(&state.db)
        .await?;
    let Some(role) = role.as_deref().and_then(crate::authz::Role::parse) else {
        return Ok(None);
    };
    let settings = crate::authz::RoleSettings::for_role(&state.db, role).await?;
    if !crate::authz::allows(role, crate::authz::Permission::SessionRun, &settings) {
        tracing::info!(%session_id, "automatic start skipped: her switch to run sessions is off");
        return Ok(None);
    }
    let mut tx = state.db.begin().await?;
    lock_teacher(&mut tx, teacher_id).await?;
    let row: Option<(String, Uuid, String)> = sqlx::query_as(
        "SELECT s.status::text, s.room_id, r.name FROM sessions s JOIN rooms r ON r.id = s.room_id \
         WHERE s.id = $1 FOR UPDATE OF s",
    )
    .bind(session_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((status, room_id, room_name)) = row else {
        return Ok(None);
    };
    if status != "scheduled" {
        return Ok(None);
    }
    let check = clear_for_start(
        &mut tx,
        &state.rooms,
        teacher_id,
        session_id,
        audit::Who::System,
        now,
    )
    .await?;
    let StartCheck::Clear { ended } = check else {
        tracing::info!(%session_id, "automatic start skipped: another session of hers is still running");
        return Ok(None);
    };
    sqlx::query(
        "UPDATE sessions SET status = 'in_progress'::session_status \
         WHERE id = $1 AND status::text = 'scheduled'",
    )
    .bind(session_id)
    .execute(&mut *tx)
    .await?;
    mark_started(&mut tx, session_id, now).await?;
    crate::google::sync::enqueue_room_sync(&mut *tx, room_id).await?;
    let label = format!("{room_name} / {session_id}");
    audit::record(
        &mut tx,
        audit::Who::System,
        audit::Action::SessionAutoStarted,
        audit::Target::session(session_id, &label),
        details,
        None,
    )
    .await?;
    tx.commit().await?;
    after_auto_completed(state, &ended).await;
    crate::services::product_events::track(
        &state.db,
        "session_started",
        Some(teacher_id),
        Some(role.key()),
        json!({ "session_id": session_id, "room_id": room_id,
                "venue": crate::join_link::VENUE_MEET, "via": "auto_start" }),
    )
    .await;
    Ok(Some(after_start(state, session_id, now).await))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_end_itself_is_still_inside_the_time() {
        let start = Utc.with_ymd_and_hms(2026, 12, 14, 13, 0, 0).unwrap();
        let end = start + chrono::Duration::minutes(60);
        assert!(!past_its_end(start, 60, end - chrono::Duration::minutes(1)));
        assert!(!past_its_end(start, 60, end));
        assert!(past_its_end(start, 60, end + chrono::Duration::seconds(1)));
        // A negative duration counts as zero.
        assert!(past_its_end(
            start,
            -5,
            start + chrono::Duration::seconds(1)
        ));
    }

    #[test]
    fn ended_previous_is_the_latest() {
        let t = |h| Utc.with_ymd_and_hms(2026, 12, 14, h, 0, 0).unwrap();
        let e = |h, title: &str| AutoEnded {
            id: Uuid::new_v4(),
            room_id: Uuid::new_v4(),
            title: Some(title.into()),
            scheduled_at: t(h),
            connected: 0,
        };
        assert_eq!(ended_previous(&[]), None);
        let list = [e(9, "a"), e(11, "b"), e(10, "c")];
        let p = ended_previous(&list).unwrap();
        assert_eq!(p.title.as_deref(), Some("b"));
        assert_eq!(p.scheduled_at, t(11));
    }
}
