// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024: writing a series' حلقات (study 4.2 "Weekly rule").
//!
//! [`sync_sessions`] brings the stored future حلقات of one confirmed series
//! in line with its course calendar and slot, in the caller's transaction:
//! confirming a series (every week from the first teaching day, future weeks
//! only), changing its slot, and applying a change of the course's dates or
//! breaks all go through it. Past حلقات (those that started at or before
//! `now`, and any not `scheduled`) are never touched.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

use super::schedule::{self, BreakRange, Existing, Slot, SyncPlan, Week};
use super::Course;

/// How many حلقات a sync added, cancelled and changed (moved or renumbered).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SyncCounts {
    pub added: usize,
    pub cancelled: usize,
    pub changed: usize,
}

impl SyncCounts {
    pub fn add(&mut self, other: SyncCounts) {
        self.added += other.added;
        self.cancelled += other.cancelled;
        self.changed += other.changed;
    }
}

/// The stored future حلقات of a series that a sync may touch.
pub async fn future_sessions(
    conn: &mut PgConnection,
    room_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Vec<Existing>, sqlx::Error> {
    let rows: Vec<(Uuid, DateTime<Utc>, Option<i32>)> = sqlx::query_as(
        "SELECT id, scheduled_at, sequence_no FROM sessions \
         WHERE room_id = $1 AND status = 'scheduled' AND scheduled_at > $2 \
         ORDER BY scheduled_at",
    )
    .bind(room_id)
    .bind(now)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, scheduled_at, sequence_no)| Existing { id, scheduled_at, sequence_no })
        .collect())
}

/// The full calendar of a series in its course.
pub fn weeks_of(course: &Course, breaks: &[BreakRange], slot: Slot) -> Vec<Week> {
    schedule::generate(course.tz(), course.teaching_starts_on, course.teaching_ends_on, breaks, slot)
}

/// What a sync would do, without writing.
pub async fn plan(
    conn: &mut PgConnection,
    room_id: Uuid,
    course: &Course,
    breaks: &[BreakRange],
    slot: Slot,
    now: DateTime<Utc>,
    move_kept: bool,
) -> Result<(SyncPlan, SyncCounts), sqlx::Error> {
    let existing = future_sessions(conn, room_id, now).await?;
    let weeks = weeks_of(course, breaks, slot);
    let plan = schedule::plan_sync(course.tz(), &weeks, &existing, now);
    let counts = SyncCounts {
        added: plan.add.len(),
        cancelled: plan.cancel.len(),
        changed: plan.changed_keeps(&existing, move_kept),
    };
    Ok((plan, counts))
}

/// Applies the sync in the caller's transaction (the room row should be
/// locked). `move_kept`: the slot changed, so kept حلقات take the new time
/// and duration; otherwise they keep their time (one moved by a request
/// stays moved) and only get their new week number. Cancelled حلقات are
/// marked `cancelled` (not deleted): their attendance rows stay. No e-mail
/// is sent per حلقة (decision in the report).
pub async fn sync_sessions(
    conn: &mut PgConnection,
    room_id: Uuid,
    course: &Course,
    breaks: &[BreakRange],
    slot: Slot,
    now: DateTime<Utc>,
    move_kept: bool,
) -> Result<SyncCounts, sqlx::Error> {
    let (plan, counts) = plan(conn, room_id, course, breaks, slot, now, move_kept).await?;
    if !plan.cancel.is_empty() {
        sqlx::query("UPDATE sessions SET status = 'cancelled'::session_status WHERE id = ANY($1)")
            .bind(&plan.cancel)
            .execute(&mut *conn)
            .await?;
    }
    for (id, week) in &plan.keep {
        if move_kept {
            sqlx::query(
                "UPDATE sessions SET sequence_no = $2, scheduled_at = $3, duration_minutes = $4 WHERE id = $1",
            )
            .bind(id)
            .bind(week.sequence_no)
            .bind(week.starts_at)
            .bind(slot.duration_minutes)
            .execute(&mut *conn)
            .await?;
        } else {
            sqlx::query("UPDATE sessions SET sequence_no = $2 WHERE id = $1 AND sequence_no IS DISTINCT FROM $2")
                .bind(id)
                .bind(week.sequence_no)
                .execute(&mut *conn)
                .await?;
        }
    }
    let rule = format!("weekly:{}", slot.weekday);
    for week in &plan.add {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (room_id, title, scheduled_at, duration_minutes, recurrence_group_id, \
             recurrence_rule, sequence_no) VALUES ($1, NULL, $2, $3, $1, $4, $5) RETURNING id",
        )
        .bind(room_id)
        .bind(week.starts_at)
        .bind(slot.duration_minutes)
        .bind(&rule)
        .bind(week.sequence_no)
        .fetch_one(&mut *conn)
        .await?;
        sqlx::query(
            "INSERT INTO session_attendance (session_id, student_id, attended) \
             SELECT $1, e.student_id, false FROM enrollments e WHERE e.room_id = $2 AND e.status = 'approved'",
        )
        .bind(id)
        .bind(room_id)
        .execute(&mut *conn)
        .await?;
    }
    if counts != SyncCounts::default() {
        crate::google::sync::enqueue_room_sync(&mut *conn, room_id).await?;
    }
    Ok(counts)
}

/// The weeks a slot would get, for the preview of the add form (future
/// weeks only, as a confirm would create them).
pub fn preview_weeks(course: &Course, breaks: &[BreakRange], slot: Slot, now: DateTime<Utc>) -> Vec<Week> {
    schedule::future_weeks(&weeks_of(course, breaks, slot), now)
}

/// The end of a حلقة.
pub fn ends_at(starts_at: DateTime<Utc>, duration_minutes: i32) -> DateTime<Utc> {
    starts_at + Duration::minutes(duration_minutes as i64)
}
