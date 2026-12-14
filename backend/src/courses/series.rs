// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024: writing a series' حلقات (study 4.2 "Weekly rule").
//!
//! [`sync_sessions`] brings the stored future حلقات of one confirmed series
//! in line with its course calendar and slot, in the caller's transaction:
//! confirming a series (every week from the first teaching day, future weeks
//! only), changing its slot, and applying a change of the course's dates or
//! breaks all go through it. Past حلقات (those that started at or before
//! `now`, and any not `scheduled`) are never touched.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

use super::schedule::{self, BreakRange, Existing, Slot, SyncCalendar, SyncPlan, Week};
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
    let rows: Vec<(Uuid, DateTime<Utc>, Option<i32>, bool)> = sqlx::query_as(
        "SELECT id, scheduled_at, sequence_no, placed_by_request_id IS NOT NULL FROM sessions \
         WHERE room_id = $1 AND status = 'scheduled' AND scheduled_at > $2 \
         ORDER BY scheduled_at",
    )
    .bind(room_id)
    .bind(now)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, scheduled_at, sequence_no, placed_by_request)| Existing {
            id,
            scheduled_at,
            sequence_no,
            placed_by_request,
        })
        .collect())
}

/// Fix pass 2 (finding 1): the local dates (course zone) of a series' حلقات
/// that already filled their week: held ones (started at or before `now`,
/// not cancelled) and ones a change request cancelled.
///
/// Review 3 (finding 1): a request-placed حلقة that a sync cancelled (its
/// date fell in a break or left the period) keeps its request mark, and fills
/// its week while its date is still removed under `breaks` and the course's
/// dates. So applying the same change twice adds nothing, and the week comes
/// back once that date is open again.
pub async fn filled_dates(
    conn: &mut PgConnection,
    room_id: Uuid,
    course: &Course,
    breaks: &[BreakRange],
    now: DateTime<Utc>,
) -> Result<Vec<NaiveDate>, sqlx::Error> {
    let rows: Vec<(DateTime<Utc>, bool)> = sqlx::query_as(
        "SELECT s.scheduled_at, (s.status::text = 'cancelled' AND r.kind = 'time') AS parked \
         FROM sessions s LEFT JOIN session_change_requests r ON r.id = s.placed_by_request_id \
         WHERE s.room_id = $1 \
         AND ((s.status::text <> 'cancelled' AND s.scheduled_at <= $2) \
              OR (s.status::text = 'cancelled' AND s.placed_by_request_id IS NOT NULL))",
    )
    .bind(room_id)
    .bind(now)
    .fetch_all(&mut *conn)
    .await?;
    let tz = course.tz();
    let removed = |d: NaiveDate| {
        d < course.teaching_starts_on || d > course.teaching_ends_on || breaks.iter().any(|b| b.contains(d))
    };
    Ok(rows
        .into_iter()
        .map(|(t, parked)| (t.with_timezone(&tz).date_naive(), parked))
        .filter(|(d, parked)| !parked || removed(*d))
        .map(|(d, _)| d)
        .collect())
}

/// The full calendar of a series in its course.
pub fn weeks_of(course: &Course, breaks: &[BreakRange], slot: Slot) -> Vec<Week> {
    schedule::generate(course.tz(), course.teaching_starts_on, course.teaching_ends_on, breaks, slot)
}

/// The calendar a series' stored حلقات were placed under, before a change
/// (fix pass 2, finding 1): the course's dates and breaks before a schedule
/// change, the slot before a slot edit. Their course weeks and week numbers
/// are read in it.
#[derive(Clone, Copy)]
pub struct Before<'a> {
    pub course: &'a Course,
    pub breaks: &'a [BreakRange],
    pub slot: Slot,
}

/// What a sync would do, without writing.
#[allow(clippy::too_many_arguments)]
pub async fn plan(
    conn: &mut PgConnection,
    room_id: Uuid,
    course: &Course,
    breaks: &[BreakRange],
    slot: Slot,
    before: Before<'_>,
    now: DateTime<Utc>,
    move_kept: bool,
) -> Result<(SyncPlan, SyncCounts), sqlx::Error> {
    let (plan, counts, _) = plan_of(conn, room_id, course, breaks, slot, before, now, move_kept).await?;
    Ok((plan, counts))
}

#[allow(clippy::too_many_arguments)]
async fn plan_of(
    conn: &mut PgConnection,
    room_id: Uuid,
    course: &Course,
    breaks: &[BreakRange],
    slot: Slot,
    before: Before<'_>,
    now: DateTime<Utc>,
    move_kept: bool,
) -> Result<(SyncPlan, SyncCounts, Vec<Existing>), sqlx::Error> {
    let existing = future_sessions(conn, room_id, now).await?;
    let filled = filled_dates(conn, room_id, course, breaks, now).await?;
    let weeks = weeks_of(course, breaks, slot);
    let old_weeks = weeks_of(before.course, before.breaks, before.slot);
    let cal = SyncCalendar {
        tz: course.tz(),
        anchor: before.course.teaching_starts_on,
        starts_on: course.teaching_starts_on,
        ends_on: course.teaching_ends_on,
        breaks,
        weeks: &weeks,
        old_weeks: &old_weeks,
        filled: &filled,
    };
    let plan = schedule::plan_sync(&cal, &existing, now);
    let counts = SyncCounts {
        added: plan.add.len(),
        cancelled: plan.cancel.len(),
        changed: plan.changed_keeps(&existing, move_kept),
    };
    Ok((plan, counts, existing))
}

/// Applies the sync in the caller's transaction (the room row should be
/// locked). `move_kept`: the slot changed, so kept حلقات take the new time
/// and duration; otherwise they keep their time and only get their new week
/// number. A حلقة placed by a request stays where it is either way (fix pass
/// 2, finding 1). Cancelled حلقات are marked `cancelled` (not deleted): their
/// attendance rows stay. A moved or cancelled حلقة drops its queued reminder
/// (fix pass 2, finding 6). No e-mail is sent per حلقة (decision in the
/// report).
#[allow(clippy::too_many_arguments)]
pub async fn sync_sessions(
    conn: &mut PgConnection,
    room_id: Uuid,
    course: &Course,
    breaks: &[BreakRange],
    slot: Slot,
    before: Before<'_>,
    now: DateTime<Utc>,
    move_kept: bool,
) -> Result<SyncCounts, sqlx::Error> {
    let (plan, counts, existing) = plan_of(conn, room_id, course, breaks, slot, before, now, move_kept).await?;
    if !plan.cancel.is_empty() {
        // A request-placed حلقة the sync cancels (its date left the period or
        // fell in a break) keeps its request mark: `filled_dates` counts its
        // week while that date stays removed (review 3, finding 1), and its
        // week comes back once the date is open again.
        sqlx::query("UPDATE sessions SET status = 'cancelled'::session_status WHERE id = ANY($1)")
        .bind(&plan.cancel)
        .execute(&mut *conn)
        .await?;
        release_reminders(conn, &plan.cancel).await?;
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
    if move_kept {
        let moved: Vec<Uuid> = plan
            .keep
            .iter()
            .filter(|(id, w)| existing.iter().any(|e| e.id == *id && e.scheduled_at != w.starts_at))
            .map(|(id, _)| *id)
            .collect();
        release_reminders(conn, &moved).await?;
    }
    for (id, n) in &plan.renumber {
        sqlx::query("UPDATE sessions SET sequence_no = $2 WHERE id = $1 AND sequence_no IS DISTINCT FROM $2")
            .bind(id)
            .bind(n)
            .execute(&mut *conn)
            .await?;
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

/// Fix pass 2 (finding 6): حلقات that moved or were cancelled. The course
/// reminder queued for their old time (linked to its claim) is dropped while
/// it still waits (`queued`, held by the budget or not; AF-036: also the
/// reminder stages A and B), and the course claim is
/// released so the reminder of the new time goes.
pub async fn release_reminders(conn: &mut PgConnection, session_ids: &[Uuid]) -> Result<(), sqlx::Error> {
    if session_ids.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "UPDATE notifications SET status = 'dropped', \
         last_error = 'the session moved or was cancelled before the reminder went' \
         WHERE status = 'queued' AND id IN (SELECT notification_id FROM reminder_claims \
           WHERE session_id = ANY($1) AND kind IN ('course_reminder', 'remind_a', 'remind_b') \
           AND notification_id IS NOT NULL)",
    )
    .bind(session_ids)
    .execute(&mut *conn)
    .await?;
    // AF-036: the stage claims (`remind_a`, `remind_b`) carry the start in
    // their key, so a moved حلقة gets new reminders without releasing them;
    // their e-mails for the old time were dropped above.
    sqlx::query("DELETE FROM reminder_claims WHERE session_id = ANY($1) AND kind = 'course_reminder'")
        .bind(session_ids)
        .execute(&mut *conn)
        .await?;
    Ok(())
}
