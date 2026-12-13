// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase E: change requests (study R8, D9-D11, owner question 5).
//!
//! The أميرة asks to move or cancel one of her future حلقات, or (behind the
//! switch `role.teacher_change_series_time`) to move her whole series to
//! another weekday and time. Her مشرفة decides; with no مشرفة (or when the
//! أميرة is a مشرفة herself) the admin; the admin may always decide.
//!
//! This module holds the pure rules (every one takes `now`, note B5) and the
//! writes an approval makes, in the caller's transaction: the حلقة moves or
//! is cancelled, students are e-mailed (`session_rescheduled` /
//! `session_cancelled`, as the session routes do), Google Calendar follows
//! through the room sync. The HTTP side is `api/handlers/change_requests.rs`.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::schedule::{self, BreakRange, Slot};
use super::Course;
use crate::config::AppConfig;
use crate::notifications::{enqueue_in_tx, format_session_time_dual, TemplateVars};

pub const SCOPE_ONE: &str = "one";
pub const SCOPE_SERIES: &str = "series";
pub const KIND_TIME: &str = "time";
pub const KIND_CANCEL: &str = "cancel";

pub const STATUS_PENDING: &str = "pending";
pub const STATUS_APPROVED: &str = "approved";
pub const STATUS_REJECTED: &str = "rejected";
pub const STATUS_WITHDRAWN: &str = "withdrawn";

/// Longest reason or decision note, in characters.
pub const MAX_TEXT_CHARS: usize = 500;

/// The refusal codes of a proposed time.
pub const CODE_IN_PAST: &str = "proposed_in_past";
pub const CODE_OUTSIDE_PERIOD: &str = "proposed_outside_period";
pub const CODE_IN_BREAK: &str = "proposed_in_break";
pub const CODE_SAME_TIME: &str = "proposed_same_time";

/// A reason or a note: trimmed, 1..=500 characters.
pub fn clean_text(raw: Option<&str>, missing: &'static str) -> Result<String, &'static str> {
    let t = raw.map(str::trim).unwrap_or("");
    if t.is_empty() {
        return Err(missing);
    }
    if t.chars().count() > MAX_TEXT_CHARS {
        return Err("text_too_long");
    }
    Ok(t.to_string())
}

/// Is a حلقة still open to a request: scheduled and not started at `now`.
/// `Err` holds the refusal code.
pub fn session_open_to_request(status: &str, scheduled_at: DateTime<Utc>, now: DateTime<Utc>) -> Result<(), &'static str> {
    match status {
        "cancelled" => Err("session_cancelled"),
        "scheduled" if scheduled_at > now => Ok(()),
        _ => Err("session_started"),
    }
}

fn in_period(course: &Course, d: NaiveDate) -> bool {
    course.teaching_starts_on <= d && d <= course.teaching_ends_on
}

/// The instant of one حلقة moved to `date` at `minute` (course zone), or the
/// refusal: in the past (at or before `now`), outside the مقرر's teaching
/// period, inside a break, or the time it already has.
pub fn one_time_target(
    course: &Course,
    breaks: &[BreakRange],
    date: NaiveDate,
    minute: i16,
    current: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<DateTime<Utc>, &'static str> {
    if !(0..1440).contains(&minute) {
        return Err("invalid_slot");
    }
    let at = schedule::local_instant(course.tz(), date, minute);
    if !in_period(course, date) {
        return Err(CODE_OUTSIDE_PERIOD);
    }
    if breaks.iter().any(|b| b.contains(date)) {
        return Err(CODE_IN_BREAK);
    }
    if at <= now {
        return Err(CODE_IN_PAST);
    }
    if at == current {
        return Err(CODE_SAME_TIME);
    }
    Ok(at)
}

/// A future حلقة of a series as stored (scheduled, after `now`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stored {
    pub id: Uuid,
    pub scheduled_at: DateTime<Utc>,
    pub sequence_no: Option<i32>,
}

/// One حلقة of a series move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    pub id: Uuid,
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub sequence_no: Option<i32>,
}

/// What moving a series to a new slot does to its future حلقات.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeriesMove {
    /// In date order.
    pub moves: Vec<Move>,
    /// Kept where they are: the new day of their week is past, outside the
    /// teaching period or in a break, or another حلقة already took it.
    pub unchanged: Vec<Uuid>,
}

/// Moves each future حلقة of a series to the new weekday and time **of its
/// own course week** (weeks counted from the first teaching day, so in Oman,
/// where teaching starts on a Sunday, a Sunday حلقة moved to Tuesday lands
/// two days later), wall-clock in the course zone. Past حلقات are never part
/// of it; cancelled ones stay cancelled and no week is added. A حلقة whose
/// new day would be past, outside the teaching period or in a break keeps its
/// time (decision in the report). The week number follows the new slot's
/// calendar.
pub fn series_move(
    course: &Course,
    breaks: &[BreakRange],
    new_slot: Slot,
    stored: &[Stored],
    now: DateTime<Utc>,
) -> SeriesMove {
    let tz = course.tz();
    let start = course.teaching_starts_on;
    let first = schedule::first_on_weekday(start, new_slot.weekday);
    let calendar = schedule::generate(tz, start, course.teaching_ends_on, breaks, new_slot);
    let mut out = SeriesMove::default();
    let mut taken: Vec<NaiveDate> = Vec::new();
    let mut sorted: Vec<Stored> = stored.iter().copied().filter(|s| s.scheduled_at > now).collect();
    sorted.sort_by_key(|s| s.scheduled_at);
    for s in sorted {
        let local = s.scheduled_at.with_timezone(&tz).date_naive();
        let week = (local - start).num_days().div_euclid(7);
        let target_date = first + Duration::days(7 * week);
        let target = schedule::local_instant(tz, target_date, new_slot.start_minute);
        let ok = week >= 0
            && in_period(course, target_date)
            && !breaks.iter().any(|b| b.contains(target_date))
            && target > now
            && !taken.contains(&target_date);
        if !ok {
            out.unchanged.push(s.id);
            continue;
        }
        taken.push(target_date);
        if target == s.scheduled_at {
            out.unchanged.push(s.id);
            continue;
        }
        let sequence_no = calendar
            .iter()
            .find(|w| w.local_date == target_date)
            .map(|w| w.sequence_no)
            .or(s.sequence_no);
        out.moves.push(Move { id: s.id, from: s.scheduled_at, to: target, sequence_no });
    }
    out
}

/// The stored future حلقات of a series (scheduled, after `now`).
pub async fn stored_future(conn: &mut PgConnection, room_id: Uuid, now: DateTime<Utc>) -> Result<Vec<Stored>, sqlx::Error> {
    let rows: Vec<(Uuid, DateTime<Utc>, Option<i32>)> = sqlx::query_as(
        "SELECT id, scheduled_at, sequence_no FROM sessions \
         WHERE room_id = $1 AND status = 'scheduled' AND scheduled_at > $2 ORDER BY scheduled_at",
    )
    .bind(room_id)
    .bind(now)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, scheduled_at, sequence_no)| Stored { id, scheduled_at, sequence_no })
        .collect())
}

/// Writes a series move (the room row locked by the caller): the حلقات, the
/// room's slot and, when the series still has its default name, the name.
pub async fn apply_series_move(
    conn: &mut PgConnection,
    room_id: Uuid,
    course: &Course,
    old_slot: Slot,
    new_slot: Slot,
    plan: &SeriesMove,
) -> Result<(), sqlx::Error> {
    for m in &plan.moves {
        sqlx::query("UPDATE sessions SET scheduled_at = $2, sequence_no = $3 WHERE id = $1")
            .bind(m.id)
            .bind(m.to)
            .bind(m.sequence_no)
            .execute(&mut *conn)
            .await?;
        forget_reminders(conn, m.id).await?;
    }
    let old_name = super::default_series_name(&course.name_ar, old_slot);
    let new_name = super::default_series_name(&course.name_ar, new_slot);
    sqlx::query(
        "UPDATE rooms SET series_weekday = $2, series_start_minute = $3, \
         name = CASE WHEN name = $4 THEN $5 ELSE name END WHERE id = $1",
    )
    .bind(room_id)
    .bind(new_slot.weekday)
    .bind(new_slot.start_minute)
    .bind(old_name)
    .bind(new_name)
    .execute(&mut *conn)
    .await?;
    sqlx::query("UPDATE sessions SET recurrence_rule = $2 WHERE room_id = $1 AND recurrence_group_id = $1")
        .bind(room_id)
        .bind(format!("weekly:{}", new_slot.weekday))
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// A moved حلقة gets its student reminder again for its new time (the claim
/// of the old time is dropped).
pub async fn forget_reminders(conn: &mut PgConnection, session_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM reminder_claims WHERE session_id = $1 AND kind = 'course_reminder'")
        .bind(session_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Student {
    id: Uuid,
    email: String,
    preferred_language: String,
    timezone: Option<String>,
}

async fn approved_students(conn: &mut PgConnection, room_id: Uuid) -> Result<Vec<Student>, sqlx::Error> {
    sqlx::query_as(
        "SELECT u.id, u.email, u.preferred_language, u.timezone FROM enrollments e \
         JOIN users u ON u.id = e.student_id WHERE e.room_id = $1 AND e.status = 'approved' ORDER BY u.id",
    )
    .bind(room_id)
    .fetch_all(&mut *conn)
    .await
}

/// What the students of a series are told after an approval.
pub enum StudentNotice<'a> {
    /// One حلقة moved: `session_rescheduled`.
    Moved { session_id: Uuid, title: Option<&'a str>, at: DateTime<Utc> },
    /// One حلقة cancelled: `session_cancelled`.
    Cancelled { title: Option<&'a str>, at: DateTime<Utc> },
    /// The series moved: one `session_rescheduled` each (scope `series`),
    /// naming the new weekday and the first moved حلقة.
    SeriesMoved { weekday: i16, first: DateTime<Utc> },
}

/// One e-mail per approved student, in the caller's transaction, with the
/// templates and fields of the session routes. Returns how many.
pub async fn email_students(
    conn: &mut PgConnection,
    config: &AppConfig,
    room_id: Uuid,
    notice: &StudentNotice<'_>,
) -> Result<usize, sqlx::Error> {
    let (room_name, room_tz): (String, String) = sqlx::query_as("SELECT name, timezone FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_one(&mut *conn)
        .await?;
    let base = config.app_base_url.trim_end_matches('/').to_string();
    let students = approved_students(conn, room_id).await?;
    let n = students.len();
    for s in students {
        let locale = s.preferred_language.as_str();
        let (key, vars) = match notice {
            StudentNotice::Moved { session_id, title, at } => (
                "session_rescheduled",
                TemplateVars::new()
                    .with("session_title", title.unwrap_or_default().to_string())
                    .with("room_name", room_name.clone())
                    .with("session_time", format_session_time_dual(*at, locale, &room_tz, s.timezone.as_deref()))
                    .with("session_url", format!("{base}/sessions/{session_id}")),
            ),
            StudentNotice::Cancelled { title, at } => (
                "session_cancelled",
                TemplateVars::new()
                    .with("session_title", title.unwrap_or_default().to_string())
                    .with("room_name", room_name.clone())
                    .with("session_time", format_session_time_dual(*at, locale, &room_tz, s.timezone.as_deref()))
                    .with("app_url", format!("{base}/rooms/{room_id}")),
            ),
            StudentNotice::SeriesMoved { weekday, first } => (
                "session_rescheduled",
                TemplateVars::new()
                    .with("scope", "series")
                    .with("room_name", room_name.clone())
                    .with("weekday", super::emails::weekday_name(*weekday, locale))
                    .with("session_time", format_session_time_dual(*first, locale, &room_tz, s.timezone.as_deref()))
                    .with("session_url", format!("{base}/rooms/{room_id}")),
            ),
        };
        enqueue_in_tx(conn, config, key, locale, &s.email, Some(s.id), vars).await?;
    }
    Ok(n)
}

/// The facts of a request the decided e-mail and in-app entry describe.
pub struct Described<'a> {
    pub scope: &'a str,
    pub kind: &'a str,
    pub room_name: &'a str,
    pub room_tz: &'a str,
    pub title: Option<&'a str>,
    pub sequence_no: Option<i32>,
    pub original_at: Option<DateTime<Utc>>,
    pub proposed_at: Option<DateTime<Utc>>,
    pub proposed_weekday: Option<i16>,
    pub proposed_start_minute: Option<i16>,
}

/// One line saying what was asked, in the reader's language.
pub fn describe(d: &Described<'_>, locale: &str, user_tz: Option<&str>) -> String {
    let label = super::emails::session_label(d.title, d.sequence_no, locale);
    let time = |t: Option<DateTime<Utc>>| {
        t.map(|t| format_session_time_dual(t, locale, d.room_tz, user_tz)).unwrap_or_default()
    };
    match (d.scope, d.kind, locale) {
        (SCOPE_SERIES, _, _) => {
            let day = super::emails::weekday_name(d.proposed_weekday.unwrap_or(0), locale);
            let clock = super::clock(d.proposed_start_minute.unwrap_or(0));
            match locale {
                "ar" => format!("نقل سلسلة «{}» إلى يوم {day} الساعة {clock}", d.room_name),
                "fr" => format!("Déplacer la série « {} » au {day} à {clock}", d.room_name),
                _ => format!("Move the series \"{}\" to {day} at {clock}", d.room_name),
            }
        }
        (_, KIND_CANCEL, "ar") => format!("إلغاء {label} ({})", time(d.original_at)),
        (_, KIND_CANCEL, "fr") => format!("Annuler {label} ({})", time(d.original_at)),
        (_, KIND_CANCEL, _) => format!("Cancel {label} ({})", time(d.original_at)),
        (_, _, "ar") => format!("نقل {label} من {} إلى {}", time(d.original_at), time(d.proposed_at)),
        (_, _, "fr") => format!("Déplacer {label} du {} au {}", time(d.original_at), time(d.proposed_at)),
        _ => format!("Move {label} from {} to {}", time(d.original_at), time(d.proposed_at)),
    }
}

/// The decided e-mail to the أميرة (`change_request_decided`, class change).
pub async fn email_teacher_decided(
    conn: &mut PgConnection,
    config: &AppConfig,
    teacher_id: Uuid,
    d: &Described<'_>,
    approved: bool,
    note: Option<&str>,
) -> Result<(), sqlx::Error> {
    let row: Option<(String, String, String, Option<String>)> =
        sqlx::query_as("SELECT email, name, preferred_language, timezone FROM users WHERE id = $1")
            .bind(teacher_id)
            .fetch_optional(&mut *conn)
            .await?;
    let Some((email, name, locale, user_tz)) = row else { return Ok(()) };
    let vars = TemplateVars::new()
        .with("name", name)
        .with("room_name", d.room_name.to_string())
        .with("what", describe(d, &locale, user_tz.as_deref()))
        .with("decision", if approved { STATUS_APPROVED } else { STATUS_REJECTED })
        .with("note", note.unwrap_or_default().to_string())
        .with("app_url", format!("{}/my-change-requests", config.app_base_url.trim_end_matches('/')));
    enqueue_in_tx(conn, config, "change_request_decided", &locale, &email, Some(teacher_id), vars).await
}

/// The in-app payload of a request (both kinds of entry).
pub fn payload(
    request_id: Uuid,
    d: &Described<'_>,
    room_id: Uuid,
    session_id: Option<Uuid>,
    teacher_name: &str,
    status: &str,
) -> serde_json::Value {
    json!({
        "request_id": request_id,
        "room_id": room_id,
        "room_name": d.room_name,
        "session_id": session_id,
        "sequence_no": d.sequence_no,
        "title": d.title,
        "scope": d.scope,
        "kind": d.kind,
        "teacher_name": teacher_name,
        "status": status,
        "original_at": d.original_at,
        "proposed_at": d.proposed_at,
        "proposed_weekday": d.proposed_weekday,
        "proposed_start_minute": d.proposed_start_minute,
        "timezone": d.room_tz,
    })
}

/// The dedupe key of the decider's entry for a request (marked read once the
/// request is decided or withdrawn).
pub fn new_entry_key(request_id: Uuid) -> String {
    format!("change_request:{request_id}")
}

pub fn decided_entry_key(request_id: Uuid) -> String {
    format!("change_request_decided:{request_id}")
}

/// Marks the deciders' entries of a request read.
pub async fn close_new_entries(conn: &mut PgConnection, request_id: Uuid, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE in_app_notifications SET read_at = $2 WHERE dedupe_key = $1 AND read_at IS NULL")
        .bind(new_entry_key(request_id))
        .bind(now)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// Teaching Sunday 2027-01-03 .. Sunday 2027-01-31 in Muscat (UTC+4).
    fn course() -> Course {
        Course {
            id: Uuid::from_u128(1),
            name_ar: "سورة مريم".into(),
            name_en: None,
            academic_year: "2026/2027".into(),
            timezone: "Asia/Muscat".into(),
            registration_opens_at: utc("2026-12-01T04:00:00Z"),
            registration_closes_at: utc("2026-12-20T04:00:00Z"),
            teaching_starts_on: d(2027, 1, 3),
            teaching_ends_on: d(2027, 1, 31),
            default_capacity: 15,
            default_duration_minutes: 60,
            late_after_minutes: 10,
            attendance_reminder_after_minutes: 60,
            attendance_notice_hour: 8,
            teacher_attendance_edit_days: 7,
            attendance_certificate_percent: 75,
            published_at: Some(utc("2026-11-01T00:00:00Z")),
            archived_at: None,
            cloned_from_id: None,
            created_at: utc("2026-11-01T00:00:00Z"),
            updated_at: utc("2026-11-01T00:00:00Z"),
        }
    }

    fn slot(weekday: i16, start_minute: i16) -> Slot {
        Slot { weekday, start_minute, duration_minutes: 60 }
    }

    #[test]
    fn text_rules() {
        assert_eq!(clean_text(Some("  مرض "), "reason_required"), Ok("مرض".to_string()));
        assert_eq!(clean_text(Some("  "), "reason_required"), Err("reason_required"));
        assert_eq!(clean_text(None, "note_required"), Err("note_required"));
        assert_eq!(clean_text(Some(&"x".repeat(501)), "reason_required"), Err("text_too_long"));
        assert!(clean_text(Some(&"ع".repeat(500)), "reason_required").is_ok());
    }

    #[test]
    fn open_to_request() {
        let at = utc("2027-01-10T16:00:00Z");
        assert_eq!(session_open_to_request("scheduled", at, utc("2027-01-10T15:59:59Z")), Ok(()));
        assert_eq!(session_open_to_request("scheduled", at, at), Err("session_started"));
        assert_eq!(session_open_to_request("in_progress", at, utc("2027-01-10T15:00:00Z")), Err("session_started"));
        assert_eq!(session_open_to_request("completed", at, utc("2027-01-10T15:00:00Z")), Err("session_started"));
        assert_eq!(session_open_to_request("cancelled", at, utc("2027-01-10T15:00:00Z")), Err("session_cancelled"));
    }

    /// The proposed date and time are read in the course zone; past, outside
    /// the period, in a break and unchanged are refused.
    #[test]
    fn one_time_rules() {
        let c = course();
        let now = utc("2027-01-05T00:00:00Z");
        let current = utc("2027-01-10T16:00:00Z");
        // Tuesday 2027-01-12 at 18:30 Muscat = 14:30 UTC.
        assert_eq!(one_time_target(&c, &[], d(2027, 1, 12), 18 * 60 + 30, current, now), Ok(utc("2027-01-12T14:30:00Z")));
        // The last teaching day is inside; the day after is not.
        assert!(one_time_target(&c, &[], d(2027, 1, 31), 23 * 60, current, now).is_ok());
        assert_eq!(one_time_target(&c, &[], d(2027, 2, 1), 600, current, now), Err(CODE_OUTSIDE_PERIOD));
        assert_eq!(one_time_target(&c, &[], d(2027, 1, 2), 600, current, now), Err(CODE_OUTSIDE_PERIOD));
        // Past (at or before now).
        assert_eq!(one_time_target(&c, &[], d(2027, 1, 5), 4 * 60, current, now), Err(CODE_IN_PAST));
        assert!(one_time_target(&c, &[], d(2027, 1, 5), 4 * 60 + 1, current, now).is_ok());
        // A break.
        let breaks = [BreakRange { starts_on: d(2027, 1, 11), ends_on: d(2027, 1, 13) }];
        assert_eq!(one_time_target(&c, &breaks, d(2027, 1, 12), 600, current, now), Err(CODE_IN_BREAK));
        // Same time.
        assert_eq!(one_time_target(&c, &[], d(2027, 1, 10), 20 * 60, current, now), Err(CODE_SAME_TIME));
        assert_eq!(one_time_target(&c, &[], d(2027, 1, 10), 1440, current, now), Err("invalid_slot"));
    }

    fn stored(id: u128, at: &str, seq: i32) -> Stored {
        Stored { id: Uuid::from_u128(id), scheduled_at: utc(at), sequence_no: Some(seq) }
    }

    /// Sundays 20:00 → Tuesdays 18:00: each moves two days later in its own
    /// course week (weeks counted from the first teaching day, a Sunday);
    /// past حلقات are not part of it; the last Sunday's Tuesday is after the
    /// period, so it stays.
    #[test]
    fn series_move_in_course_weeks() {
        let c = course();
        let all = [
            stored(1, "2027-01-03T16:00:00Z", 1),
            stored(2, "2027-01-10T16:00:00Z", 2),
            stored(3, "2027-01-17T16:00:00Z", 3),
            stored(4, "2027-01-24T16:00:00Z", 4),
            stored(5, "2027-01-31T16:00:00Z", 5),
        ];
        let now = utc("2027-01-08T00:00:00Z");
        let plan = series_move(&c, &[], slot(1, 18 * 60), &all, now);
        let tos: Vec<_> = plan.moves.iter().map(|m| (m.id, m.to, m.sequence_no)).collect();
        assert_eq!(
            tos,
            vec![
                (Uuid::from_u128(2), utc("2027-01-12T14:00:00Z"), Some(2)),
                (Uuid::from_u128(3), utc("2027-01-19T14:00:00Z"), Some(3)),
                (Uuid::from_u128(4), utc("2027-01-26T14:00:00Z"), Some(4)),
            ]
        );
        assert_eq!(plan.unchanged, vec![Uuid::from_u128(5)]);
        // Moving to Monday: the Monday of the week after each Sunday.
        let plan = series_move(&c, &[], slot(0, 18 * 60), &all, now);
        assert_eq!(plan.moves[0].to, utc("2027-01-11T14:00:00Z"));
        assert_eq!(plan.unchanged, vec![Uuid::from_u128(5)]);
    }

    /// The current week: a new time already past keeps the حلقة where it is;
    /// a break keeps it; two in one week do not both move to one day.
    #[test]
    fn series_move_edges() {
        let c = course();
        let sunday = stored(2, "2027-01-10T16:00:00Z", 2);
        // Now Sunday 2027-01-10 at 10:00 Muscat; moving to Sunday 08:00 is past.
        let now = utc("2027-01-10T06:00:00Z");
        let plan = series_move(&c, &[], slot(6, 8 * 60), &[sunday], now);
        assert!(plan.moves.is_empty());
        assert_eq!(plan.unchanged, vec![sunday.id]);
        // Later the same day is fine.
        let plan = series_move(&c, &[], slot(6, 21 * 60), &[sunday], now);
        assert_eq!(plan.moves[0].to, utc("2027-01-10T17:00:00Z"));
        // A break over the Tuesday.
        let breaks = [BreakRange { starts_on: d(2027, 1, 12), ends_on: d(2027, 1, 12) }];
        let plan = series_move(&c, &breaks, slot(1, 18 * 60), &[sunday], now);
        assert_eq!(plan.unchanged, vec![sunday.id]);
        // Two حلقات in one course week (one moved there by a request).
        let extra = stored(9, "2027-01-11T16:00:00Z", 2);
        let plan = series_move(&c, &[], slot(1, 18 * 60), &[sunday, extra], now);
        assert_eq!(plan.moves.len(), 1);
        assert_eq!(plan.unchanged, vec![extra.id]);
        // The same slot moves nothing.
        let plan = series_move(&c, &[], slot(6, 20 * 60), &[sunday], now);
        assert!(plan.moves.is_empty());
    }

    /// Riyadh is one hour behind Muscat: the wall clock is kept in the
    /// course zone.
    #[test]
    fn series_move_wall_clock_in_the_course_zone() {
        let mut c = course();
        c.timezone = "Asia/Riyadh".into();
        let s = stored(2, "2027-01-10T17:00:00Z", 2);
        let plan = series_move(&c, &[], slot(1, 18 * 60), &[s], utc("2027-01-08T00:00:00Z"));
        assert_eq!(plan.moves[0].to, utc("2027-01-12T15:00:00Z"));
    }

    #[test]
    fn describes_in_three_languages() {
        let d = Described {
            scope: SCOPE_SERIES,
            kind: KIND_TIME,
            room_name: "سلسلة أ",
            room_tz: "Asia/Muscat",
            title: None,
            sequence_no: None,
            original_at: None,
            proposed_at: None,
            proposed_weekday: Some(1),
            proposed_start_minute: Some(18 * 60),
        };
        assert_eq!(describe(&d, "ar", None), "نقل سلسلة «سلسلة أ» إلى يوم الثلاثاء الساعة 18:00");
        assert!(describe(&d, "en", None).contains("Tuesday at 18:00"));
        let one = Described { scope: SCOPE_ONE, kind: KIND_CANCEL, sequence_no: Some(3), original_at: Some(utc("2027-01-10T16:00:00Z")), ..d };
        assert!(describe(&one, "ar", None).starts_with("إلغاء الحلقة ٣"));
        let mv = Described { kind: KIND_TIME, proposed_at: Some(utc("2027-01-12T14:00:00Z")), ..one };
        assert!(describe(&mv, "fr", None).starts_with("Déplacer La séance 3 du"));
    }
}
