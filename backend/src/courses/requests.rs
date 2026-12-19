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
use serde::Serialize;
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
/// Fix pass 2 (finding 7): closed by `run-jobs` once its حلقة started or its
/// مقرر finished (nobody can act on it any more).
pub const STATUS_EXPIRED: &str = "expired";

/// Fix pass 2 (finding 9): requests one أميرة may ask per Asia/Muscat day
/// (asked, whatever became of them).
pub const DAILY_REQUESTS: i64 = 10;

/// Longest reason or decision note, in characters.
pub const MAX_TEXT_CHARS: usize = 500;

/// The refusal codes of a proposed time.
pub const CODE_IN_PAST: &str = "proposed_in_past";
pub const CODE_OUTSIDE_PERIOD: &str = "proposed_outside_period";
pub const CODE_IN_BREAK: &str = "proposed_in_break";
pub const CODE_SAME_TIME: &str = "proposed_same_time";
/// Fix pass 2 (finding 1): a one-time move stays inside its own course week.
pub const CODE_OUTSIDE_WEEK: &str = "proposed_outside_week";
/// Fix pass 2 (findings 2, 3): the new time meets another حلقة of the series.
pub const CODE_COLLIDES: &str = "proposed_collides";

/// A reason or a note: line breaks and tabs typed in the box become spaces,
/// then trimmed, 1..=500 characters, and (fix pass 2, finding 10) no other
/// control character and no bidi control (`invalid_text`, fix pass 1's
/// rule for typed names).
pub fn clean_text(raw: Option<&str>, missing: &'static str) -> Result<String, &'static str> {
    let flat: String = raw.unwrap_or("").replace("\r\n", " ").replace(['\r', '\n', '\t'], " ");
    let t = flat.trim();
    if t.is_empty() {
        return Err(missing);
    }
    if t.chars().count() > MAX_TEXT_CHARS {
        return Err("text_too_long");
    }
    crate::text_policy::check(t)?;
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
/// refusal: outside the مقرر's teaching period, inside a break, in the past
/// (at or before `now`), outside the حلقة's own course week (fix pass 2,
/// finding 1: weeks counted from the first teaching day, as the series move
/// and the weekly sync count them), or the time it already has.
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
    let tz = course.tz();
    let at = schedule::local_instant(tz, date, minute);
    if !in_period(course, date) {
        return Err(CODE_OUTSIDE_PERIOD);
    }
    if breaks.iter().any(|b| b.contains(date)) {
        return Err(CODE_IN_BREAK);
    }
    if at <= now {
        return Err(CODE_IN_PAST);
    }
    let start = course.teaching_starts_on;
    if schedule::course_week(start, date) != schedule::course_week(start, current.with_timezone(&tz).date_naive()) {
        return Err(CODE_OUTSIDE_WEEK);
    }
    if at == current {
        return Err(CODE_SAME_TIME);
    }
    Ok(at)
}

/// Fix pass 2 (finding 2): does `[at, at + duration)` meet another حلقة of
/// the room (not cancelled; `exclude` is the حلقة being moved)? The rule of
/// the session routes (`session_overlap`).
pub async fn collides(
    conn: &mut PgConnection,
    room_id: Uuid,
    at: DateTime<Utc>,
    duration_minutes: i32,
    exclude: Uuid,
) -> Result<bool, sqlx::Error> {
    let end = at + Duration::minutes(duration_minutes.max(1) as i64);
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sessions s WHERE s.room_id = $1 AND s.status::text <> 'cancelled' \
         AND s.id <> $2 AND s.scheduled_at < $3 \
         AND $4 < s.scheduled_at + make_interval(mins => s.duration_minutes))",
    )
    .bind(room_id)
    .bind(exclude)
    .bind(end)
    .bind(at)
    .fetch_one(&mut *conn)
    .await
}

/// A future حلقة of a series as stored (scheduled, after `now`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stored {
    pub id: Uuid,
    pub scheduled_at: DateTime<Utc>,
    pub sequence_no: Option<i32>,
    pub duration_minutes: i32,
    /// Placed off the weekly pattern by an approved request (fix pass 2,
    /// finding 1): a series move keeps it where it is.
    pub placed_by_request: bool,
}

/// Why a series move keeps a حلقة where it is (fix pass 2, finding 5: the
/// decider's preview and the students' e-mail say it).
pub const KEPT_PAST: &str = "past";
pub const KEPT_OUTSIDE_PERIOD: &str = "outside_period";
pub const KEPT_IN_BREAK: &str = "in_break";
pub const KEPT_SAME_TIME: &str = "same_time";
pub const KEPT_PLACED_BY_REQUEST: &str = "placed_by_request";
pub const KEPT_COLLIDES: &str = "collides";

/// One حلقة a series move keeps where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Kept {
    pub id: Uuid,
    pub at: DateTime<Utc>,
    pub sequence_no: Option<i32>,
    pub reason: &'static str,
}

impl Kept {
    /// Kept off the new pattern: the weekly sync must leave it there.
    pub fn off_pattern(&self) -> bool {
        !matches!(self.reason, KEPT_SAME_TIME | KEPT_PLACED_BY_REQUEST)
    }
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
    /// Kept where they are, in date order, with the reason (`KEPT_*`).
    pub unchanged: Vec<Kept>,
    /// Fix pass 2 (finding 3): the result would still put two حلقات of the
    /// series on one time (a حلقة kept in place meets one that moved): the
    /// move is refused (`proposed_collides`).
    pub collides: bool,
}

fn overlap(a: (DateTime<Utc>, i32), b: (DateTime<Utc>, i32)) -> bool {
    let end = |(t, d): (DateTime<Utc>, i32)| t + Duration::minutes(d.max(1) as i64);
    a.0 < end(b) && b.0 < end(a)
}

/// Moves each future حلقة of a series to the new weekday and time **of its
/// own course week** (weeks counted from the first teaching day, so in Oman,
/// where teaching starts on a Sunday, a Sunday حلقة moved to Tuesday lands
/// two days later), wall-clock in the course zone. Past حلقات are never part
/// of it; cancelled ones stay cancelled and no week is added. The week number
/// follows the new slot's calendar.
///
/// Fix pass 2 (finding 3), in two passes: first the حلقات that stay are
/// decided (placed by a request, the new day past, outside the period or in
/// a break, already at the new time) and their time windows taken, with
/// those of `fixed` (the series' other حلقات that do not move: held or
/// started); then the others move in date order unless their new window
/// meets a taken one (they stay too). If a حلقة kept in place still meets
/// one that moved, `collides` is set.
pub fn series_move(
    course: &Course,
    breaks: &[BreakRange],
    new_slot: Slot,
    stored: &[Stored],
    fixed: &[(DateTime<Utc>, i32)],
    now: DateTime<Utc>,
) -> SeriesMove {
    let tz = course.tz();
    let start = course.teaching_starts_on;
    let first = schedule::first_on_weekday(start, new_slot.weekday);
    let calendar = schedule::generate(tz, start, course.teaching_ends_on, breaks, new_slot);
    let mut out = SeriesMove::default();
    let mut sorted: Vec<Stored> = stored.iter().copied().filter(|s| s.scheduled_at > now).collect();
    sorted.sort_by_key(|s| s.scheduled_at);
    let mut taken: Vec<(DateTime<Utc>, i32)> = fixed.to_vec();
    let mut candidates = Vec::new();
    for s in sorted {
        let local = s.scheduled_at.with_timezone(&tz).date_naive();
        let week = schedule::course_week(start, local);
        let target_date = first + Duration::days(7 * week);
        let target = schedule::local_instant(tz, target_date, new_slot.start_minute);
        let reason = if s.placed_by_request {
            Some(KEPT_PLACED_BY_REQUEST)
        } else if week < 0 || !in_period(course, target_date) {
            Some(KEPT_OUTSIDE_PERIOD)
        } else if breaks.iter().any(|b| b.contains(target_date)) {
            Some(KEPT_IN_BREAK)
        } else if target <= now {
            Some(KEPT_PAST)
        } else if target == s.scheduled_at {
            Some(KEPT_SAME_TIME)
        } else {
            None
        };
        match reason {
            Some(reason) => {
                taken.push((s.scheduled_at, s.duration_minutes));
                out.unchanged.push(Kept { id: s.id, at: s.scheduled_at, sequence_no: s.sequence_no, reason });
            }
            None => candidates.push((s, target_date, target)),
        }
    }
    let mut kept_late: Vec<(DateTime<Utc>, i32)> = Vec::new();
    for (s, target_date, target) in candidates {
        if taken.iter().any(|w| overlap(*w, (target, s.duration_minutes))) {
            taken.push((s.scheduled_at, s.duration_minutes));
            kept_late.push((s.scheduled_at, s.duration_minutes));
            out.unchanged.push(Kept {
                id: s.id,
                at: s.scheduled_at,
                sequence_no: s.sequence_no,
                reason: KEPT_COLLIDES,
            });
            continue;
        }
        taken.push((target, s.duration_minutes));
        let sequence_no = calendar
            .iter()
            .find(|w| w.local_date == target_date)
            .map(|w| w.sequence_no)
            .or(s.sequence_no);
        out.moves.push(Move { id: s.id, from: s.scheduled_at, to: target, sequence_no });
    }
    // A حلقة kept because its new time was taken may sit where an earlier
    // one moved to.
    let durations = |id: Uuid| stored.iter().find(|s| s.id == id).map_or(60, |s| s.duration_minutes);
    out.collides = out
        .moves
        .iter()
        .any(|m| kept_late.iter().any(|w| overlap(*w, (m.to, durations(m.id)))));
    out.unchanged.sort_by_key(|k| k.at);
    out
}

/// A stored حلقة as read: id, start, number, duration, placed by a request.
type StoredRow = (Uuid, DateTime<Utc>, Option<i32>, i32, bool);

/// The stored future حلقات of a series (scheduled, after `now`).
pub async fn stored_future(conn: &mut PgConnection, room_id: Uuid, now: DateTime<Utc>) -> Result<Vec<Stored>, sqlx::Error> {
    let rows: Vec<StoredRow> = sqlx::query_as(
        "SELECT id, scheduled_at, sequence_no, duration_minutes, placed_by_request_id IS NOT NULL FROM sessions \
         WHERE room_id = $1 AND status = 'scheduled' AND scheduled_at > $2 ORDER BY scheduled_at",
    )
    .bind(room_id)
    .bind(now)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, scheduled_at, sequence_no, duration_minutes, placed_by_request)| Stored {
            id,
            scheduled_at,
            sequence_no,
            duration_minutes,
            placed_by_request,
        })
        .collect())
}

/// The series' other حلقات a move never touches but must not meet: not
/// cancelled and not a future scheduled one (held, started, or running).
pub async fn fixed_windows(
    conn: &mut PgConnection,
    room_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Vec<(DateTime<Utc>, i32)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT scheduled_at, duration_minutes FROM sessions WHERE room_id = $1 \
         AND status::text <> 'cancelled' AND NOT (status::text = 'scheduled' AND scheduled_at > $2)",
    )
    .bind(room_id)
    .bind(now)
    .fetch_all(&mut *conn)
    .await
}

/// The series move a request would make now (read under the room lock).
pub async fn plan_series_move(
    conn: &mut PgConnection,
    room_id: Uuid,
    course: &Course,
    new_slot: Slot,
    now: DateTime<Utc>,
) -> Result<SeriesMove, sqlx::Error> {
    let breaks = super::breaks(&mut *conn, course.id).await?;
    let stored = stored_future(conn, room_id, now).await?;
    let fixed = fixed_windows(conn, room_id, now).await?;
    Ok(series_move(course, &breaks, new_slot, &stored, &fixed, now))
}

/// Writes a series move (the room row locked by the caller): the حلقات, the
/// room's slot and, when the series still has its default name, the name.
/// Fix pass 2 (finding 1): the حلقات it keeps off the new pattern (new day
/// past, outside the period, in a break, or taken) are marked as placed by
/// `request_id`, so the weekly sync leaves them where they are.
pub async fn apply_series_move(
    conn: &mut PgConnection,
    room_id: Uuid,
    course: &Course,
    old_slot: Slot,
    new_slot: Slot,
    plan: &SeriesMove,
    request_id: Uuid,
) -> Result<(), sqlx::Error> {
    for m in &plan.moves {
        sqlx::query("UPDATE sessions SET scheduled_at = $2, sequence_no = $3 WHERE id = $1")
            .bind(m.id)
            .bind(m.to)
            .bind(m.sequence_no)
            .execute(&mut *conn)
            .await?;
    }
    let moved: Vec<Uuid> = plan.moves.iter().map(|m| m.id).collect();
    super::series::release_reminders(conn, &moved).await?;
    let off: Vec<Uuid> = plan.unchanged.iter().filter(|k| k.off_pattern()).map(|k| k.id).collect();
    sqlx::query("UPDATE sessions SET placed_by_request_id = $2 WHERE id = ANY($1)")
        .bind(&off)
        .bind(request_id)
        .execute(&mut *conn)
        .await?;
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

/// A moved or cancelled حلقة: the reminder queued for its old time is
/// dropped (fix pass 2, finding 6) and the claim released, so a moved one
/// gets its reminder again for its new time.
pub async fn forget_reminders(conn: &mut PgConnection, session_id: Uuid) -> Result<(), sqlx::Error> {
    super::series::release_reminders(conn, &[session_id]).await
}

/// Fix pass 2 (finding 9): requests `user_id` asked on the Asia/Muscat day of
/// `now`. Call with the advisory lock of [`lock_asker`] held.
pub async fn asked_today(conn: &mut PgConnection, user_id: Uuid, now: DateTime<Utc>) -> Result<i64, sqlx::Error> {
    let (start, end) = crate::timezone::muscat_day_bounds(now);
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM session_change_requests WHERE requested_by = $1 AND created_at >= $2 AND created_at < $3",
    )
    .bind(user_id)
    .bind(start)
    .bind(end)
    .fetch_one(&mut *conn)
    .await
}

/// Serialises the asks of one user (two at once on two series count right).
/// Taken after the room lock; nothing else takes this lock, so it cannot
/// deadlock with the room locks.
pub async fn lock_asker(conn: &mut PgConnection, user_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("change_requests:{user_id}"))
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
    /// naming the new weekday and the first moved حلقة, and (fix pass 2,
    /// finding 5) the حلقات that keep their time.
    SeriesMoved { weekday: i16, first: DateTime<Utc>, kept: &'a [KeptLine] },
}

/// A حلقة a series move kept at its own time, as the students' e-mail names it.
#[derive(Clone, Debug)]
pub struct KeptLine {
    pub title: Option<String>,
    pub sequence_no: Option<i32>,
    pub at: DateTime<Utc>,
}

/// The kept حلقات of a series move that keep a time other than the new one
/// (fix pass 2, finding 5), in date order.
pub async fn kept_lines(conn: &mut PgConnection, plan: &SeriesMove) -> Result<Vec<KeptLine>, sqlx::Error> {
    let ids: Vec<Uuid> = plan.unchanged.iter().filter(|k| k.reason != KEPT_SAME_TIME).map(|k| k.id).collect();
    let rows: Vec<(Option<String>, Option<i32>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT title, sequence_no, scheduled_at FROM sessions WHERE id = ANY($1) ORDER BY scheduled_at",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows.into_iter().map(|(title, sequence_no, at)| KeptLine { title, sequence_no, at }).collect())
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
    // AF-030 (plan 7.2 row 4): a moved حلقة carries the join link.
    let link = crate::join_link::mail_link(&mut *conn, &config.public_base_url, room_id).await?;
    let students = approved_students(conn, room_id).await?;
    let n = students.len();
    for s in students {
        let locale = s.preferred_language.as_str();
        let (key, mut vars) = match notice {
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
            StudentNotice::SeriesMoved { weekday, first, kept } => (
                "session_rescheduled",
                TemplateVars::new()
                    .with("scope", "series")
                    .with("room_name", room_name.clone())
                    .with("weekday", super::emails::weekday_name(*weekday, locale))
                    .with("session_time", format_session_time_dual(*first, locale, &room_tz, s.timezone.as_deref()))
                    .with("session_url", format!("{base}/rooms/{room_id}"))
                    .with_list_lines(
                        kept.iter()
                            .map(|k| {
                                format!(
                                    "{} — {}",
                                    super::emails::session_label(k.title.as_deref(), k.sequence_no, locale),
                                    format_session_time_dual(k.at, locale, &room_tz, s.timezone.as_deref())
                                )
                            })
                            .collect(),
                    ),
            ),
        };
        if key == "session_rescheduled" {
            if let Some(link) = &link {
                vars = link.add_to(vars);
            }
        }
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
                "ar" => format!("نقل حلقات «{}» إلى يوم {day} الساعة {clock}", d.room_name),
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

/// A pending request as the expiry job reads it.
#[derive(sqlx::FromRow)]
struct PendingFacts {
    id: Uuid,
    room_id: Uuid,
    teacher_id: Uuid,
    room_name: String,
    room_tz: String,
    teacher_name: String,
    session_id: Option<Uuid>,
    sequence_no: Option<i32>,
    title: Option<String>,
    session_status: Option<String>,
    session_at: Option<DateTime<Utc>>,
    scope: String,
    kind: String,
    original_at: Option<DateTime<Utc>>,
    proposed_at: Option<DateTime<Utc>>,
    proposed_weekday: Option<i16>,
    proposed_start_minute: Option<i16>,
    course_tz: String,
    course_ends_on: NaiveDate,
    course_archived: bool,
}

const PENDING_SELECT: &str = "SELECT q.id, q.room_id, r.teacher_id, r.name AS room_name, r.timezone AS room_tz, \
     t.name AS teacher_name, q.session_id, s.sequence_no, s.title, s.status::text AS session_status, \
     s.scheduled_at AS session_at, q.scope, q.kind, q.original_at, q.proposed_at, q.proposed_weekday, \
     q.proposed_start_minute, c.timezone AS course_tz, c.teaching_ends_on AS course_ends_on, \
     (c.archived_at IS NOT NULL) AS course_archived \
     FROM session_change_requests q JOIN rooms r ON r.id = q.room_id JOIN users t ON t.id = r.teacher_id \
     JOIN courses c ON c.id = r.course_id LEFT JOIN sessions s ON s.id = q.session_id \
     WHERE q.status = 'pending'";

impl PendingFacts {
    /// Nobody can act on it any more: its مقرر finished or was archived, or
    /// its حلقة started or was cancelled.
    fn stale(&self, now: DateTime<Utc>) -> bool {
        let finished = self.course_archived
            || now >= super::teaching_end_instant(crate::timezone::parse_tz(&self.course_tz), self.course_ends_on);
        let session_gone = match (self.session_id, self.session_status.as_deref(), self.session_at) {
            (Some(_), Some(status), Some(at)) => session_open_to_request(status, at, now).is_err(),
            _ => false,
        };
        finished || session_gone
    }
}

/// Fix pass 2 (finding 7, `run-jobs` and the scheduler tick): every pending
/// request nobody can act on any more (its مقرر finished or was archived,
/// its حلقة started or was cancelled) becomes `expired`: the deciders'
/// entries are marked read and the أميرة gets an in-app line «انتهت صلاحية
/// الطلب». Room row, then request row, as every other path. Returns how many.
pub async fn expire_stale(pool: &sqlx::PgPool, now: DateTime<Utc>) -> Result<usize, sqlx::Error> {
    let pending: Vec<PendingFacts> = sqlx::query_as(PENDING_SELECT).fetch_all(pool).await?;
    let mut n = 0;
    for p in pending.into_iter().filter(|p| p.stale(now)) {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT 1 FROM rooms WHERE id = $1 FOR UPDATE").bind(p.room_id).execute(&mut *tx).await?;
        let still: Option<String> =
            sqlx::query_scalar("SELECT status FROM session_change_requests WHERE id = $1 FOR UPDATE")
                .bind(p.id)
                .fetch_optional(&mut *tx)
                .await?;
        if still.as_deref() != Some(STATUS_PENDING) {
            tx.rollback().await?;
            continue;
        }
        sqlx::query(
            "UPDATE session_change_requests SET status = 'expired', decided_at = $2, updated_at = $2 WHERE id = $1",
        )
        .bind(p.id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        close_new_entries(&mut tx, p.id, now).await?;
        let d = Described {
            scope: &p.scope,
            kind: &p.kind,
            room_name: &p.room_name,
            room_tz: &p.room_tz,
            title: p.title.as_deref(),
            sequence_no: p.sequence_no,
            original_at: p.original_at,
            proposed_at: p.proposed_at,
            proposed_weekday: p.proposed_weekday,
            proposed_start_minute: p.proposed_start_minute,
        };
        let body = payload(p.id, &d, p.room_id, p.session_id, &p.teacher_name, STATUS_EXPIRED);
        crate::in_app::notify(
            &mut tx,
            p.teacher_id,
            crate::in_app::KIND_CHANGE_REQUEST_DECIDED,
            body,
            Some(&decided_entry_key(p.id)),
            now,
        )
        .await?;
        tx.commit().await?;
        n += 1;
    }
    if n > 0 {
        tracing::info!(expired = n, "pending change requests expired");
    }
    Ok(n)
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
            academic_year_id: Uuid::from_u128(99),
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
            meet_min_presence_percent: 50,
            published_at: Some(utc("2026-11-01T00:00:00Z")),
            archived_at: None,
            cloned_from_id: None,
            description_ar: None,
            description_en: None,
            sort_order: 0,
            surah: None,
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

    /// Fix pass 2 (finding 10): fix pass 1's rule for typed names; a line
    /// break typed in the box is a space.
    #[test]
    fn f10_control_and_bidi_characters_refused() {
        for bad in ["سفر\u{202E}عائلي", "\u{2066}مرض", "x\u{0007}y", "a\u{200F}b", "a\u{0085}b"] {
            assert_eq!(clean_text(Some(bad), "reason_required"), Err("invalid_text"), "{bad:?}");
        }
        assert_eq!(clean_text(Some("مرض\r\nشديد\tجدًا\n"), "reason_required"), Ok("مرض شديد جدًا".to_string()));
        assert_eq!(clean_text(Some("\n\n"), "note_required"), Err("note_required"));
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
        // The last teaching day is inside (for a حلقة of the last week); the
        // day after is not.
        let last = utc("2027-01-31T16:00:00Z");
        assert!(one_time_target(&c, &[], d(2027, 1, 31), 23 * 60, last, now).is_ok());
        assert_eq!(one_time_target(&c, &[], d(2027, 2, 1), 600, last, now), Err(CODE_OUTSIDE_PERIOD));
        assert_eq!(one_time_target(&c, &[], d(2027, 1, 2), 600, current, now), Err(CODE_OUTSIDE_PERIOD));
        // Past (at or before now), for a حلقة of the first week.
        let first = utc("2027-01-03T16:00:00Z");
        assert_eq!(one_time_target(&c, &[], d(2027, 1, 5), 4 * 60, first, now), Err(CODE_IN_PAST));
        assert!(one_time_target(&c, &[], d(2027, 1, 5), 4 * 60 + 1, first, now).is_ok());
        // A break.
        let breaks = [BreakRange { starts_on: d(2027, 1, 11), ends_on: d(2027, 1, 13) }];
        assert_eq!(one_time_target(&c, &breaks, d(2027, 1, 12), 600, current, now), Err(CODE_IN_BREAK));
        // Same time.
        assert_eq!(one_time_target(&c, &[], d(2027, 1, 10), 20 * 60, current, now), Err(CODE_SAME_TIME));
        assert_eq!(one_time_target(&c, &[], d(2027, 1, 10), 1440, current, now), Err("invalid_slot"));
    }

    /// Fix pass 2 (finding 1): a one-time move stays inside the حلقة's own
    /// course week (Sunday 01-10 .. Saturday 01-16 here, counted from the
    /// first teaching day).
    #[test]
    fn f01_one_time_move_stays_in_its_course_week() {
        let c = course();
        let now = utc("2027-01-05T00:00:00Z");
        let current = utc("2027-01-10T16:00:00Z");
        assert!(one_time_target(&c, &[], d(2027, 1, 16), 23 * 60, current, now).is_ok(), "its Saturday");
        assert!(one_time_target(&c, &[], d(2027, 1, 11), 20 * 60, current, now).is_ok(), "its Monday");
        assert_eq!(one_time_target(&c, &[], d(2027, 1, 17), 600, current, now), Err(CODE_OUTSIDE_WEEK));
        assert_eq!(one_time_target(&c, &[], d(2027, 1, 9), 600, current, now), Err(CODE_OUTSIDE_WEEK));
        assert_eq!(one_time_target(&c, &[], d(2027, 1, 31), 23 * 60, current, now), Err(CODE_OUTSIDE_WEEK));
        // A حلقة already moved inside its week keeps that week.
        let moved = utc("2027-01-15T16:00:00Z");
        assert!(one_time_target(&c, &[], d(2027, 1, 10), 20 * 60, moved, now).is_ok());
    }

    fn stored(id: u128, at: &str, seq: i32) -> Stored {
        Stored {
            id: Uuid::from_u128(id),
            scheduled_at: utc(at),
            sequence_no: Some(seq),
            duration_minutes: 60,
            placed_by_request: false,
        }
    }

    fn kept_ids(plan: &SeriesMove) -> Vec<Uuid> {
        plan.unchanged.iter().map(|k| k.id).collect()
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
        let plan = series_move(&c, &[], slot(1, 18 * 60), &all, &[], now);
        let tos: Vec<_> = plan.moves.iter().map(|m| (m.id, m.to, m.sequence_no)).collect();
        assert_eq!(
            tos,
            vec![
                (Uuid::from_u128(2), utc("2027-01-12T14:00:00Z"), Some(2)),
                (Uuid::from_u128(3), utc("2027-01-19T14:00:00Z"), Some(3)),
                (Uuid::from_u128(4), utc("2027-01-26T14:00:00Z"), Some(4)),
            ]
        );
        assert_eq!(kept_ids(&plan), vec![Uuid::from_u128(5)]);
        assert_eq!(plan.unchanged[0].reason, KEPT_OUTSIDE_PERIOD);
        // Moving to Monday: the Monday of the week after each Sunday.
        let plan = series_move(&c, &[], slot(0, 18 * 60), &all, &[], now);
        assert_eq!(plan.moves[0].to, utc("2027-01-11T14:00:00Z"));
        assert_eq!(kept_ids(&plan), vec![Uuid::from_u128(5)]);
        assert!(!plan.collides);
    }

    /// The current week: a new time already past keeps the حلقة where it is;
    /// a break keeps it; two in one week do not both move to one day.
    #[test]
    fn series_move_edges() {
        let c = course();
        let sunday = stored(2, "2027-01-10T16:00:00Z", 2);
        // Now Sunday 2027-01-10 at 10:00 Muscat; moving to Sunday 08:00 is past.
        let now = utc("2027-01-10T06:00:00Z");
        let plan = series_move(&c, &[], slot(6, 8 * 60), &[sunday], &[], now);
        assert!(plan.moves.is_empty());
        assert_eq!(kept_ids(&plan), vec![sunday.id]);
        assert_eq!(plan.unchanged[0].reason, KEPT_PAST);
        // Later the same day is fine.
        let plan = series_move(&c, &[], slot(6, 21 * 60), &[sunday], &[], now);
        assert_eq!(plan.moves[0].to, utc("2027-01-10T17:00:00Z"));
        // A break over the Tuesday.
        let breaks = [BreakRange { starts_on: d(2027, 1, 12), ends_on: d(2027, 1, 12) }];
        let plan = series_move(&c, &breaks, slot(1, 18 * 60), &[sunday], &[], now);
        assert_eq!(kept_ids(&plan), vec![sunday.id]);
        assert_eq!(plan.unchanged[0].reason, KEPT_IN_BREAK);
        // Two حلقات in one course week (one moved there by a staff route).
        let extra = stored(9, "2027-01-11T16:00:00Z", 2);
        let plan = series_move(&c, &[], slot(1, 18 * 60), &[sunday, extra], &[], now);
        assert_eq!(plan.moves.len(), 1);
        assert_eq!(kept_ids(&plan), vec![extra.id]);
        assert_eq!(plan.unchanged[0].reason, KEPT_COLLIDES);
        // The same slot moves nothing.
        let plan = series_move(&c, &[], slot(6, 20 * 60), &[sunday], &[], now);
        assert!(plan.moves.is_empty());
        assert_eq!(plan.unchanged[0].reason, KEPT_SAME_TIME);
    }

    /// Fix pass 2 (finding 3, R2): week 2's حلقة sits on week 1's Monday
    /// 18:00 (moved there by the admin). Moving the series to Monday 18:00
    /// keeps both where they are (the slot is taken: the one already there
    /// stays first); a request-placed حلقة stays; a held حلقة's time counts.
    /// To Monday 18:30, week 1's Sunday would move onto the one that stays:
    /// `collides`.
    #[test]
    fn f03_series_move_in_two_passes() {
        let c = course();
        let now = utc("2027-01-01T00:00:00Z");
        let w1 = stored(1, "2027-01-03T16:00:00Z", 1);
        let w2 = stored(2, "2027-01-04T14:00:00Z", 2);
        let w3 = stored(3, "2027-01-17T16:00:00Z", 3);
        let plan = series_move(&c, &[], slot(0, 18 * 60), &[w1, w2, w3], &[], now);
        assert_eq!(plan.moves.iter().map(|m| m.id).collect::<Vec<_>>(), vec![w3.id]);
        assert_eq!(kept_ids(&plan), vec![w1.id, w2.id]);
        assert_eq!(
            plan.unchanged.iter().map(|k| k.reason).collect::<Vec<_>>(),
            vec![KEPT_COLLIDES, KEPT_SAME_TIME]
        );
        assert!(!plan.collides);
        let plan = series_move(&c, &[], slot(0, 18 * 60 + 30), &[w1, w2, w3], &[], now);
        assert!(plan.collides, "{plan:?}");
        // A request-placed حلقة stays and its time is taken.
        let mut placed = stored(4, "2027-01-11T16:00:00Z", 2);
        placed.placed_by_request = true;
        let w2b = stored(5, "2027-01-10T16:00:00Z", 2);
        let plan = series_move(&c, &[], slot(0, 20 * 60), &[w2b, placed], &[], now);
        assert_eq!(kept_ids(&plan), vec![w2b.id, placed.id]);
        assert_eq!(plan.unchanged[1].reason, KEPT_PLACED_BY_REQUEST);
        assert_eq!(plan.unchanged[0].reason, KEPT_COLLIDES);
        // A held حلقة (started, running long) blocks its window too.
        let now = utc("2027-01-10T15:30:00Z");
        let w = stored(6, "2027-01-10T16:00:00Z", 2);
        let plan = series_move(&c, &[], slot(6, 19 * 60 + 45), &[w], &[(utc("2027-01-10T15:00:00Z"), 60)], now);
        assert_eq!(plan.unchanged[0].reason, KEPT_COLLIDES, "{plan:?}");
    }

    /// Riyadh is one hour behind Muscat: the wall clock is kept in the
    /// course zone.
    #[test]
    fn series_move_wall_clock_in_the_course_zone() {
        let mut c = course();
        c.timezone = "Asia/Riyadh".into();
        let s = stored(2, "2027-01-10T17:00:00Z", 2);
        let plan = series_move(&c, &[], slot(1, 18 * 60), &[s], &[], utc("2027-01-08T00:00:00Z"));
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
        assert_eq!(describe(&d, "ar", None), "نقل حلقات «سلسلة أ» إلى يوم الثلاثاء الساعة 18:00");
        assert!(describe(&d, "en", None).contains("Tuesday at 18:00"));
        let one = Described { scope: SCOPE_ONE, kind: KIND_CANCEL, sequence_no: Some(3), original_at: Some(utc("2027-01-10T16:00:00Z")), ..d };
        assert!(describe(&one, "ar", None).starts_with("إلغاء الحلقة ٣"));
        let mv = Described { kind: KIND_TIME, proposed_at: Some(utc("2027-01-12T14:00:00Z")), ..one };
        assert!(describe(&mv, "fr", None).starts_with("Déplacer La séance 3 du"));
    }
}
