// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase D: the in-app notifications list (study section 7, decision
//! 5; migration 079). Nothing depends on e-mail alone: the reminder jobs
//! write here whether e-mail is on or off, and later phases use [`notify`].
//!
//! An entry is a `kind` and a JSON `payload`; the website draws the text in
//! the reader's language. A `dedupe_key` (unique per user) makes a job that
//! runs twice write one entry.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

/// Title reminders of the day (D8): `{date, sessions: [...]}`.
pub const KIND_TITLE_REMINDER: &str = "title_reminder";
/// A حلقة of hers ended and its attendance is open (D32).
pub const KIND_ATTENDANCE_DUE: &str = "attendance_due";
/// A حلقة of one of her أميرات entered its second day open (D33).
pub const KIND_ATTENDANCE_NOTICE: &str = "attendance_notice";
/// Fix pass 1 (finding 2): the student took a seat or switched series:
/// `{room_id, room_name, teacher_name, change: subscribed|switched,
/// left_room_name}`. Written every time (the e-mail goes at most once an
/// hour).
pub const KIND_SERIES_SEAT: &str = "series_seat";
/// Fix pass 1 (finding 2): the place of her series, or of one of its حلقات,
/// changed: `{room_id, room_name, place_name, scope: all|one, session_id,
/// sequence_no, title, scheduled_at, timezone}`. One entry per series that
/// carries the latest place (the e-mail goes at most once an hour).
pub const KIND_PLACE_CHANGED: &str = "place_changed";

/// AF-024 phase E: a new change request for the decider (her مشرفة, or the
/// admins): the request's payload (`courses::requests::payload`).
pub const KIND_CHANGE_REQUEST: &str = "change_request";
/// AF-024 phase E: her change request was approved or rejected (`status`).
pub const KIND_CHANGE_REQUEST_DECIDED: &str = "change_request_decided";

/// AF-036: a reminder before a حلقة (stage A, hours before; stage B,
/// minutes before): `{session_id, room_id, room_name, title, sequence_no,
/// scheduled_at, timezone, stage, link: "/j/<code>", join_url, audience:
/// student|teacher, students, minutes}`. Never a Meet address.
pub const KIND_SESSION_REMINDER_A: &str = "session_reminder_a";
pub const KIND_SESSION_REMINDER_B: &str = "session_reminder_b";
/// AF-036 (R9), to the super admins: tomorrow's reminder e-mails exceed the
/// day's allowance: `{date, total, allowance, a_mails, b_mails,
/// without_mail, sessions_short}`.
pub const KIND_REMINDER_FORECAST: &str = "reminder_forecast";
/// AF-036, to the super admins: the month's e-mails passed 80% of
/// `EMAIL_MONTHLY_BUDGET`: `{month, sent, budget}`.
pub const KIND_EMAIL_MONTH_80: &str = "email_month_80";

/// AF-035 (plan 5.7): Google grants of أميرات crossed a threshold while
/// Google has not verified the app, for every super admin:
/// `{count, threshold: 50 | 80, cap: 100, guard: bool}` (once per threshold).
pub const KIND_GOOGLE_GRANTS: &str = "google_grants";

/// AF-035 (plan 5.4, the check before a حلقة): Google no longer has her
/// Meet room (not found, or no permission), so Afifa made a new one in her
/// account and the link now leads to it. To the series' أميرة only (no
/// e-mail): `{room_id, room_name, session_id, scheduled_at, timezone, scope:
/// room|session, reason: not_found|no_permission}`. Never the address.
pub const KIND_MEET_SPACE_REPLACED: &str = "meet_space_replaced";

/// AF-035 (plan 5.9.4): the sheet confirmed itself from Google Meet's list,
/// for the أميرة (`att.meet.autoConfirmedNote`): `{session_id, room_id,
/// present, absent}`. Link `/sessions/{id}/attendance`.
pub const KIND_MEET_ATTENDANCE_AUTO_CONFIRMED: &str = "meet_attendance_auto_confirmed";
/// AF-035 (plan 5.9.6): AF-024's reminder moment, for a sheet read from
/// Google with students left (`att.meet.reminderLeft`): `{session_id,
/// room_id, left}`. Link `/sessions/{id}/attendance`.
pub const KIND_MEET_ATTENDANCE_LEFT: &str = "meet_attendance_left";
/// AF-035 (plan 5.8 point 5): someone not registered was in her حلقة («ليست
/// من طالباتي», or the sheet closed by itself with unassigned participants;
/// `att.meet.notRegisteredNote`): `{session_id, room_id}`. Link
/// `/sessions/{id}/attendance`.
pub const KIND_MEET_ATTENDANCE_UNREGISTERED: &str = "meet_attendance_unregistered";

/// AF-047 (plan 3.3): a certificate was handed over to her («التسليم»), to the student:
/// `{certificate_id, kind, template_name}`, dedupe key `certificate_released:<id>`. Link
/// `/certificates`. Written whether or not an e-mail goes with it.
pub const KIND_CERTIFICATE_RELEASED: &str = "certificate_released";

/// AF-049 phase B3 (WZ4, plan D24): 30 days before the last teaching day of a مقرر, to every
/// admin and مشرفة المنصة, once per مقرر («حان وقت إعداد مقرر العام القادم»): `{course_id,
/// course_name, surah, academic_year, teaching_ends_on, link: "/admin/courses/setup?from=<id>"}`,
/// dedupe key `course_next_year:<course id>`. No e-mail.
pub const KIND_COURSE_NEXT_YEAR: &str = "course_next_year";

/// Every kind the website knows how to draw.
pub const KINDS: [&str; 20] = [
    KIND_TITLE_REMINDER,
    KIND_ATTENDANCE_DUE,
    KIND_ATTENDANCE_NOTICE,
    KIND_CHANGE_REQUEST,
    KIND_CHANGE_REQUEST_DECIDED,
    KIND_SERIES_SEAT,
    KIND_PLACE_CHANGED,
    KIND_SESSION_REMINDER_A,
    KIND_SESSION_REMINDER_B,
    KIND_REMINDER_FORECAST,
    KIND_EMAIL_MONTH_80,
    KIND_GOOGLE_GRANTS,
    KIND_MEET_SPACE_REPLACED,
    KIND_MEET_ATTENDANCE_AUTO_CONFIRMED,
    KIND_MEET_ATTENDANCE_LEFT,
    KIND_MEET_ATTENDANCE_UNREGISTERED,
    KIND_CERTIFICATE_RELEASED,
    crate::courses::approval::KIND_SERIES_PENDING_APPROVAL,
    crate::courses::approval::KIND_SERIES_APPROVAL_DECIDED,
    KIND_COURSE_NEXT_YEAR,
];

/// Adds an entry for `user_id`. With a `dedupe_key` a second call for the
/// same user and key does nothing; `true` when a row was written.
pub async fn notify(
    conn: &mut PgConnection,
    user_id: Uuid,
    kind: &str,
    payload: Value,
    dedupe_key: Option<&str>,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let written = sqlx::query(
        "INSERT INTO in_app_notifications (user_id, kind, payload, dedupe_key, created_at) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (user_id, dedupe_key) WHERE dedupe_key IS NOT NULL DO NOTHING",
    )
    .bind(user_id)
    .bind(kind)
    .bind(&payload)
    .bind(dedupe_key)
    .bind(now)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok(written > 0)
}

/// [`notify`] for each of `user_ids` in one statement, with one `dedupe_key`: a user who
/// already holds the key keeps her entry as it is (read or not). Returns how many entries were
/// written.
pub async fn notify_each(
    conn: &mut PgConnection,
    user_ids: &[Uuid],
    kind: &str,
    payload: Value,
    dedupe_key: &str,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    if user_ids.is_empty() {
        return Ok(0);
    }
    Ok(sqlx::query(
        "INSERT INTO in_app_notifications (user_id, kind, payload, dedupe_key, created_at) \
         SELECT u, $2, $3, $4, $5 FROM UNNEST($1::uuid[]) AS u \
         ON CONFLICT (user_id, dedupe_key) WHERE dedupe_key IS NOT NULL DO NOTHING",
    )
    .bind(user_ids)
    .bind(kind)
    .bind(&payload)
    .bind(dedupe_key)
    .bind(now)
    .execute(&mut *conn)
    .await?
    .rows_affected())
}

/// Like [`notify`], but a second call with the same key replaces the entry
/// (payload, time) and makes it unread again: the entry carries the latest.
pub async fn notify_latest(
    conn: &mut PgConnection,
    user_id: Uuid,
    kind: &str,
    payload: Value,
    dedupe_key: &str,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO in_app_notifications (user_id, kind, payload, dedupe_key, created_at) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (user_id, dedupe_key) WHERE dedupe_key IS NOT NULL \
         DO UPDATE SET kind = EXCLUDED.kind, payload = EXCLUDED.payload, created_at = EXCLUDED.created_at, read_at = NULL",
    )
    .bind(user_id)
    .bind(kind)
    .bind(&payload)
    .bind(dedupe_key)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Entry {
    pub id: Uuid,
    pub kind: String,
    pub payload: Value,
    pub created_at: DateTime<Utc>,
    pub read_at: Option<DateTime<Utc>>,
}

pub const DEFAULT_LIMIT: i64 = 30;
pub const MAX_LIMIT: i64 = 100;

/// Her entries, newest first (before `before` when given).
pub async fn list(
    db: &PgPool,
    user_id: Uuid,
    limit: i64,
    before: Option<DateTime<Utc>>,
) -> Result<Vec<Entry>, sqlx::Error> {
    sqlx::query_as::<_, Entry>(
        "SELECT id, kind, payload, created_at, read_at FROM in_app_notifications \
         WHERE user_id = $1 AND ($2::timestamptz IS NULL OR created_at < $2) \
         ORDER BY created_at DESC, id DESC LIMIT $3",
    )
    .bind(user_id)
    .bind(before)
    .bind(limit.clamp(1, MAX_LIMIT))
    .fetch_all(db)
    .await
}

pub async fn unread_count(db: &PgPool, user_id: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM in_app_notifications WHERE user_id = $1 AND read_at IS NULL")
        .bind(user_id)
        .fetch_one(db)
        .await
}

/// Marks one of her entries read; `false` when it is not hers or not there.
pub async fn mark_read(db: &PgPool, user_id: Uuid, id: Uuid, now: DateTime<Utc>) -> Result<bool, sqlx::Error> {
    let n = sqlx::query(
        "UPDATE in_app_notifications SET read_at = COALESCE(read_at, $3) WHERE id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(user_id)
    .bind(now)
    .execute(db)
    .await?
    .rows_affected();
    Ok(n > 0)
}

pub async fn mark_all_read(db: &PgPool, user_id: Uuid, now: DateTime<Utc>) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query("UPDATE in_app_notifications SET read_at = $2 WHERE user_id = $1 AND read_at IS NULL")
        .bind(user_id)
        .bind(now)
        .execute(db)
        .await?
        .rows_affected())
}
