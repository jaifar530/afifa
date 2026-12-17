// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024: المقرر (the course of an academic year) and its series.
//!
//! Study `plans/AF-024-academic-year-model.md` 4.1-4.3, phase 1. A course has
//! a registration window (two instants) and a teaching period (two dates in
//! its zone). Its state is derived from the dates and the two flags
//! (`published_at`, `archived_at`) by [`course_state`]; nothing stores it.
//!
//! The seams the later phases use: [`current_course`], [`course_state`],
//! [`registration_open`], [`series_locked_for_teacher`], [`read_only`],
//! [`schedule::generate`] and [`SeriesFacts`] (with [`series_of_room`]).
//! Phase C: [`registration`] (a student's seat: subscribe, switch, leave,
//! staff add, move and approval rules).
//!
//! Every function that depends on the time takes `now` (build note B5).

pub mod approval;
pub mod emails;
pub mod focus;
pub mod one_course;
pub mod registration;
pub mod requests;
pub mod schedule;
pub mod series;
pub mod settings;
pub mod surah;
pub mod teaching;
pub mod years;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use sqlx::PgExecutor;
use uuid::Uuid;

use crate::timezone::parse_tz;
use schedule::{BreakRange, Slot};

/// A `courses` row.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Course {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: Option<String>,
    pub academic_year: String,
    /// AF-046: the year record (migration 098); `academic_year` is its name.
    pub academic_year_id: Uuid,
    pub timezone: String,
    pub registration_opens_at: DateTime<Utc>,
    pub registration_closes_at: DateTime<Utc>,
    pub teaching_starts_on: NaiveDate,
    pub teaching_ends_on: NaiveDate,
    pub default_capacity: i32,
    pub default_duration_minutes: i32,
    pub late_after_minutes: i32,
    pub attendance_reminder_after_minutes: i32,
    pub attendance_notice_hour: i16,
    pub teacher_attendance_edit_days: i32,
    pub attendance_certificate_percent: i16,
    /// AF-035 (plan 5.9.3): the share of the held time a student must stay in
    /// a Google-made Meet room to count as attended (0..100, default 50).
    pub meet_min_presence_percent: i16,
    pub published_at: Option<DateTime<Utc>>,
    pub archived_at: Option<DateTime<Utc>>,
    pub cloned_from_id: Option<Uuid>,
    /// AF-046 (migration 099): one short line for the student's card (each
    /// at most 300 characters).
    pub description_ar: Option<String>,
    pub description_en: Option<String>,
    /// AF-046: first key of the open courses' order ([`OPEN_ORDER`]).
    pub sort_order: i32,
    /// AF-049 (migration 100): the one سورة of the مقرر (1..114), or null for
    /// a مقرر made by name only ([`mod@surah`]).
    pub surah: Option<i16>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// AF-046: the longest course description (characters).
pub const DESCRIPTION_MAX: usize = 300;

/// Columns of [`Course`] for `SELECT {COURSE_COLUMNS} FROM courses c`.
pub const COURSE_COLUMNS: &str = "c.id, c.name_ar, c.name_en, c.academic_year, c.academic_year_id, c.timezone, \
     c.registration_opens_at, c.registration_closes_at, c.teaching_starts_on, c.teaching_ends_on, \
     c.default_capacity, c.default_duration_minutes, c.late_after_minutes, \
     c.attendance_reminder_after_minutes, c.attendance_notice_hour, c.teacher_attendance_edit_days, \
     c.attendance_certificate_percent, c.meet_min_presence_percent, c.published_at, c.archived_at, c.cloned_from_id, \
     c.description_ar, c.description_en, c.sort_order, c.surah, c.created_at, c.updated_at";

/// Where a course stands (study 4.2): never stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CourseState {
    /// Not published: only the admin sees it.
    Draft,
    /// Published, before registration opens: the أميرات prepare their series.
    Preparing,
    /// Inside the registration window.
    Registration,
    /// After registration closed, until the last teaching day ends.
    Running,
    /// After the last teaching day: read-only.
    Finished,
    /// Archived by the admin: read-only.
    Archived,
}

impl CourseState {
    pub fn key(self) -> &'static str {
        match self {
            CourseState::Draft => "draft",
            CourseState::Preparing => "preparing",
            CourseState::Registration => "registration",
            CourseState::Running => "running",
            CourseState::Finished => "finished",
            CourseState::Archived => "archived",
        }
    }
}

impl Course {
    pub fn tz(&self) -> Tz {
        parse_tz(&self.timezone)
    }

    /// The instant the last teaching day ends (midnight after it, course zone).
    pub fn teaching_end_instant(&self) -> DateTime<Utc> {
        teaching_end_instant(self.tz(), self.teaching_ends_on)
    }

    /// The instant the first teaching day starts (course zone).
    pub fn teaching_start_instant(&self) -> DateTime<Utc> {
        schedule::local_instant(self.tz(), self.teaching_starts_on, 0)
    }

    /// The last day an أميرة adds her series herself (D26): the day before
    /// registration opens, in the course zone.
    pub fn last_day_to_add(&self) -> NaiveDate {
        let opens_local = self.registration_opens_at.with_timezone(&self.tz()).date_naive();
        opens_local - Duration::days(1)
    }
}

/// Midnight after `ends_on` in `tz`.
pub fn teaching_end_instant(tz: Tz, ends_on: NaiveDate) -> DateTime<Utc> {
    schedule::local_instant(tz, ends_on + Duration::days(1), 0)
}

/// The state of `c` at `now`. Boundaries: registration opens at exactly
/// `registration_opens_at` (inclusive) and closes at exactly
/// `registration_closes_at` (exclusive); the course is finished from the
/// midnight after its last teaching day.
pub fn course_state(c: &Course, now: DateTime<Utc>) -> CourseState {
    if c.archived_at.is_some() {
        CourseState::Archived
    } else if c.published_at.is_none() {
        CourseState::Draft
    } else if now >= c.teaching_end_instant() {
        CourseState::Finished
    } else if now < c.registration_opens_at {
        CourseState::Preparing
    } else if now < c.registration_closes_at {
        CourseState::Registration
    } else {
        CourseState::Running
    }
}

/// Students may subscribe (phase C): published, not archived, inside the
/// window, and teaching not over.
pub fn registration_open(c: &Course, now: DateTime<Utc>) -> bool {
    course_state(c, now) == CourseState::Registration
}

/// C2, D24: from `registration_opens_at` on, the أميرة no longer adds,
/// confirms, deletes or re-times a series herself, and no longer moves or
/// deletes its حلقات (D11).
pub fn series_locked_for_teacher(c: &Course, now: DateTime<Utc>) -> bool {
    now >= c.registration_opens_at
}

/// A finished or archived course is read-only for everyone (the admin may
/// still archive or unarchive it).
pub fn read_only(c: &Course, now: DateTime<Utc>) -> bool {
    matches!(course_state(c, now), CourseState::Finished | CourseState::Archived)
}

/// The dates of a course as typed, checked before any write.
#[derive(Clone, Debug)]
pub struct CourseDates {
    pub timezone: Tz,
    pub registration_opens_at: DateTime<Utc>,
    pub registration_closes_at: DateTime<Utc>,
    pub teaching_starts_on: NaiveDate,
    pub teaching_ends_on: NaiveDate,
}

/// The refusal code of a bad set of dates, or `Ok`.
/// - `registration_order`: registration must open before it closes;
/// - `teaching_order`: the first teaching day must not be after the last;
/// - `registration_after_teaching`: registration must open before teaching ends.
pub fn validate_dates(d: &CourseDates) -> Result<(), &'static str> {
    if d.registration_opens_at >= d.registration_closes_at {
        return Err("registration_order");
    }
    if d.teaching_starts_on > d.teaching_ends_on {
        return Err("teaching_order");
    }
    if d.registration_opens_at >= teaching_end_instant(d.timezone, d.teaching_ends_on) {
        return Err("registration_after_teaching");
    }
    Ok(())
}

/// The whole period of a course: from registration opening to the end of
/// teaching. Two courses whose periods meet are refused (`course_overlap`).
pub fn period(d: &CourseDates) -> (DateTime<Utc>, DateTime<Utc>) {
    let start = d.registration_opens_at.min(schedule::local_instant(d.timezone, d.teaching_starts_on, 0));
    (start, teaching_end_instant(d.timezone, d.teaching_ends_on))
}

/// Break ranges must lie in order (`break_order`); one outside the teaching
/// period is allowed (it simply has no effect).
pub fn validate_breaks(breaks: &[BreakRange]) -> Result<(), &'static str> {
    if breaks.iter().any(|b| b.starts_on > b.ends_on) {
        return Err("break_order");
    }
    if breaks.len() > 60 {
        return Err("too_many_breaks");
    }
    Ok(())
}

/// Serialises every write that could make two courses overlap.
pub const COURSE_WRITE_LOCK: i64 = 0x4146_3032_3401;

/// Loads one course.
pub async fn load<'e, E: PgExecutor<'e>>(db: E, id: Uuid) -> Result<Option<Course>, sqlx::Error> {
    sqlx::query_as::<_, Course>(&format!("SELECT {COURSE_COLUMNS} FROM courses c WHERE c.id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await
}

/// The break ranges of a course.
pub async fn breaks<'e, E: PgExecutor<'e>>(db: E, course_id: Uuid) -> Result<Vec<BreakRange>, sqlx::Error> {
    let rows: Vec<(NaiveDate, NaiveDate)> = sqlx::query_as(
        "SELECT starts_on, ends_on FROM course_breaks WHERE course_id = $1 ORDER BY starts_on",
    )
    .bind(course_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(starts_on, ends_on)| BreakRange { starts_on, ends_on })
        .collect())
}

/// The order of the open courses (AF-046 build notes 1.3): the admin's sort
/// order, then registration opening, then the Arabic name, then the id, so
/// two opening at the same instant always come in one order.
pub const OPEN_ORDER: &str = "c.sort_order ASC, c.registration_opens_at ASC, c.name_ar ASC, c.id ASC";

/// AF-046: every open course: published, not archived, not finished (the
/// state from the dates), in [`OPEN_ORDER`].
pub async fn open_courses<'e, E: PgExecutor<'e>>(db: E, now: DateTime<Utc>) -> Result<Vec<Course>, sqlx::Error> {
    let candidates: Vec<Course> = sqlx::query_as::<_, Course>(&format!(
        "SELECT {COURSE_COLUMNS} FROM courses c \
         WHERE c.published_at IS NOT NULL AND c.archived_at IS NULL \
         AND c.teaching_ends_on >= ($1::timestamptz - interval '2 days')::date \
         ORDER BY {OPEN_ORDER}"
    ))
    .bind(now)
    .fetch_all(db)
    .await?;
    Ok(candidates.into_iter().filter(|c| course_state(c, now) != CourseState::Finished).collect())
}

/// The course the website treats as current (study 4.1): published, not
/// archived, not finished; the one whose registration opens first (so a
/// running course comes before next year's, published early). AF-046: the
/// first of [`open_courses`] (deterministic tie-break).
pub async fn current_course<'e, E: PgExecutor<'e>>(
    db: E,
    now: DateTime<Utc>,
) -> Result<Option<Course>, sqlx::Error> {
    Ok(open_courses(db, now).await?.into_iter().next())
}

/// What a room is as a series (null `course` for a free halaqah).
#[derive(Clone, Debug)]
pub struct SeriesFacts {
    pub room_id: Uuid,
    pub teacher_id: Uuid,
    pub course: Option<Course>,
    pub delivery_mode: String,
    pub series_state: Option<String>,
    pub slot: Option<Slot>,
    pub place_id: Option<Uuid>,
    pub institution_code: Option<String>,
}

impl SeriesFacts {
    pub fn is_course_series(&self) -> bool {
        self.course.is_some()
    }

    pub fn in_person(&self) -> bool {
        self.delivery_mode == DELIVERY_IN_PERSON
    }
}

pub const DELIVERY_ONLINE: &str = "online";
pub const DELIVERY_IN_PERSON: &str = "in_person";
pub const SERIES_DRAFT: &str = "draft";
pub const SERIES_CONFIRMED: &str = "confirmed";

#[derive(sqlx::FromRow)]
struct SeriesRow {
    id: Uuid,
    teacher_id: Uuid,
    course_id: Option<Uuid>,
    delivery_mode: String,
    series_state: Option<String>,
    series_weekday: Option<i16>,
    series_start_minute: Option<i16>,
    series_duration_minutes: Option<i32>,
    place_id: Option<Uuid>,
    institution_code: Option<String>,
}

const SERIES_SELECT: &str = "SELECT r.id, r.teacher_id, r.course_id, r.delivery_mode, r.series_state, \
     r.series_weekday, r.series_start_minute, r.series_duration_minutes, r.place_id, r.institution_code \
     FROM rooms r";

async fn facts_from_row(db: &sqlx::PgPool, row: SeriesRow) -> Result<SeriesFacts, sqlx::Error> {
    let course = match row.course_id {
        Some(id) => load(db, id).await?,
        None => None,
    };
    Ok(facts(row, course))
}

fn facts(row: SeriesRow, course: Option<Course>) -> SeriesFacts {
    let slot = match (row.series_weekday, row.series_start_minute, row.series_duration_minutes) {
        (Some(weekday), Some(start_minute), Some(duration_minutes)) => Some(Slot {
            weekday,
            start_minute,
            duration_minutes,
        }),
        _ => None,
    };
    SeriesFacts {
        room_id: row.id,
        teacher_id: row.teacher_id,
        course,
        delivery_mode: row.delivery_mode,
        series_state: row.series_state,
        slot,
        place_id: row.place_id,
        institution_code: row.institution_code,
    }
}

/// The series facts of a room, or `None` when it does not exist.
pub async fn series_of_room(db: &sqlx::PgPool, room_id: Uuid) -> Result<Option<SeriesFacts>, sqlx::Error> {
    let row: Option<SeriesRow> = sqlx::query_as(&format!("{SERIES_SELECT} WHERE r.id = $1"))
        .bind(room_id)
        .fetch_optional(db)
        .await?;
    match row {
        Some(row) => Ok(Some(facts_from_row(db, row).await?)),
        None => Ok(None),
    }
}

/// [`series_of_room`] inside a transaction, the room row locked
/// (`FOR UPDATE`), so a confirm, an edit or a delete see one state.
pub async fn series_of_room_locked(
    conn: &mut sqlx::PgConnection,
    room_id: Uuid,
) -> Result<Option<SeriesFacts>, sqlx::Error> {
    let row: Option<SeriesRow> = sqlx::query_as(&format!("{SERIES_SELECT} WHERE r.id = $1 FOR UPDATE"))
        .bind(room_id)
        .fetch_optional(&mut *conn)
        .await?;
    let Some(row) = row else { return Ok(None) };
    let course = match row.course_id {
        Some(id) => load(&mut *conn, id).await?,
        None => None,
    };
    Ok(Some(facts(row, course)))
}

/// The series facts of the room of a session.
pub async fn series_of_session(db: &sqlx::PgPool, session_id: Uuid) -> Result<Option<SeriesFacts>, sqlx::Error> {
    let room: Option<Uuid> = sqlx::query_scalar("SELECT room_id FROM sessions WHERE id = $1")
        .bind(session_id)
        .fetch_optional(db)
        .await?;
    match room {
        Some(room_id) => series_of_room(db, room_id).await,
        None => Ok(None),
    }
}

/// The refusal codes the guards below answer.
pub const CODE_SERIES_ADD_CLOSED: &str = "series_add_closed";
pub const CODE_USE_CHANGE_REQUEST: &str = "use_change_request";
pub const CODE_COURSE_READ_ONLY: &str = "course_read_only";
pub const CODE_COURSE_SERIES_GENERATED: &str = "course_series_generated";
pub const CODE_COURSE_ROOM_LOCKED: &str = "course_room_locked";
pub const CODE_CAPACITY_LOCKED: &str = "capacity_locked";
pub const CODE_IN_PERSON: &str = "in_person_session";

/// A refusal of the guards: status and code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guard {
    pub status: axum::http::StatusCode,
    pub code: &'static str,
}

impl Guard {
    pub const fn new(status: axum::http::StatusCode, code: &'static str) -> Guard {
        Guard { status, code }
    }

    pub fn json(self) -> (axum::http::StatusCode, axum::Json<serde_json::Value>) {
        (self.status, axum::Json(serde_json::json!({ "error": self.code, "code": self.code })))
    }
}

impl axum::response::IntoResponse for Guard {
    fn into_response(self) -> axum::response::Response {
        self.json().into_response()
    }
}

/// What someone wants to do to the حلقات of a room (the old session and
/// schedule routes, and the series routes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionChange {
    /// A new session or schedule by hand: a course series' حلقات are
    /// generated, never added by hand.
    Create,
    /// Move one (time or duration), or delete or cancel it.
    MoveOrDelete,
}

/// Is the actor the series' own أميرة acting as a teacher (not the admin,
/// not a supervisor acting for one of her teachers)? A supervisor on her own
/// series is not locked (D25: "a مشرفة who teaches adds her own series
/// herself at any time").
pub fn locked_actor(actor: crate::authz::Actor, teacher_id: Uuid) -> bool {
    use crate::authz::Role;
    match actor.role {
        Role::Teacher => actor.id == teacher_id,
        Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Student => false,
    }
}

/// The course rules on the old routes (trap list in the report): a free
/// room passes; a course series refuses hand-made حلقات, any change once the
/// course is finished or archived, and, from registration on, moving or
/// deleting حلقات by its أميرة (D11, `use_change_request`).
pub fn guard_session_change(
    facts: &SeriesFacts,
    actor: crate::authz::Actor,
    change: SessionChange,
    now: DateTime<Utc>,
) -> Result<(), Guard> {
    use axum::http::StatusCode;
    let Some(course) = &facts.course else { return Ok(()) };
    if read_only(course, now) {
        return Err(Guard::new(StatusCode::CONFLICT, CODE_COURSE_READ_ONLY));
    }
    match change {
        SessionChange::Create => Err(Guard::new(StatusCode::CONFLICT, CODE_COURSE_SERIES_GENERATED)),
        SessionChange::MoveOrDelete => {
            if locked_actor(actor, facts.teacher_id) && series_locked_for_teacher(course, now) {
                Err(Guard::new(StatusCode::FORBIDDEN, CODE_USE_CHANGE_REQUEST))
            } else {
                Ok(())
            }
        }
    }
}

/// Archiving or restoring a course series through the old room routes: as
/// deleting the series (`series_add_closed` for its أميرة from registration
/// on; read-only once finished).
pub fn guard_series_archive(
    facts: &SeriesFacts,
    actor: crate::authz::Actor,
    now: DateTime<Utc>,
) -> Result<(), Guard> {
    use axum::http::StatusCode;
    let Some(course) = &facts.course else { return Ok(()) };
    if read_only(course, now) {
        return Err(Guard::new(StatusCode::CONFLICT, CODE_COURSE_READ_ONLY));
    }
    if locked_actor(actor, facts.teacher_id) && series_locked_for_teacher(course, now) {
        return Err(Guard::new(StatusCode::FORBIDDEN, CODE_SERIES_ADD_CLOSED));
    }
    Ok(())
}

/// Starting or joining a حضوري حلقة: no audio room, no recording, no Meet (B9).
pub fn guard_join(facts: &SeriesFacts) -> Result<(), Guard> {
    if facts.in_person() {
        Err(Guard::new(axum::http::StatusCode::CONFLICT, CODE_IN_PERSON))
    } else {
        Ok(())
    }
}

/// Is the room of this session a حضوري series? (one query)
pub async fn session_in_person(db: &sqlx::PgPool, session_id: Uuid) -> Result<bool, sqlx::Error> {
    let mode: Option<String> = sqlx::query_scalar(
        "SELECT r.delivery_mode FROM sessions s JOIN rooms r ON r.id = s.room_id WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_optional(db)
    .await?;
    Ok(mode.as_deref() == Some(DELIVERY_IN_PERSON))
}

/// Arabic weekday names, 0 = Monday.
pub const WEEKDAYS_AR: [&str; 7] = ["الاثنين", "الثلاثاء", "الأربعاء", "الخميس", "الجمعة", "السبت", "الأحد"];

/// «HH:MM» of a start minute.
pub fn clock(minute: i16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// The default name of a course series: «<course> · <weekday> <time>».
pub fn default_series_name(course_name: &str, slot: Slot) -> String {
    let day = WEEKDAYS_AR[slot.weekday.clamp(0, 6) as usize];
    format!("{course_name} · {day} {}", clock(slot.start_minute))
}

/// The name of a series whose course goes from `old_course` to `new_course`
/// (the clone, AF-049 D8): the new course's default name when the series
/// still carries the old course's default name; `None` for a name given by
/// hand (it stays).
pub fn series_name_after_rename(
    series_name: &str,
    old_course: &str,
    new_course: &str,
    slot: Slot,
) -> Option<String> {
    (series_name == default_series_name(old_course, slot))
        .then(|| default_series_name(new_course, slot))
}

/// AF-049 (D8): after a course was renamed from `old_course` to `new_course`,
/// every series of it that still carries the old default name takes the new
/// one ([`series_name_after_rename`]). Returns how many were renamed.
pub async fn rename_default_series(
    conn: &mut sqlx::PgConnection,
    course_id: Uuid,
    old_course: &str,
    new_course: &str,
) -> Result<u64, sqlx::Error> {
    let rows: Vec<(Uuid, String, i16, i16, i32)> = sqlx::query_as(
        "SELECT id, name, series_weekday, series_start_minute, series_duration_minutes FROM rooms \
         WHERE course_id = $1 AND series_weekday IS NOT NULL AND series_start_minute IS NOT NULL \
         AND series_duration_minutes IS NOT NULL ORDER BY id FOR UPDATE",
    )
    .bind(course_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut renamed = 0;
    for (id, name, weekday, start_minute, duration_minutes) in rows {
        let slot = Slot {
            weekday,
            start_minute,
            duration_minutes,
        };
        if let Some(new_name) = series_name_after_rename(&name, old_course, new_course, slot) {
            sqlx::query("UPDATE rooms SET name = $2 WHERE id = $1")
                .bind(id)
                .bind(&new_name)
                .execute(&mut *conn)
                .await?;
            renamed += 1;
        }
    }
    Ok(renamed)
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

    /// Registration 2027-01-10 08:00 .. 2027-01-20 08:00 Muscat (04:00 UTC),
    /// teaching 2027-01-24 .. 2027-05-30.
    fn course() -> Course {
        Course {
            id: Uuid::from_u128(1),
            name_ar: "سورة مريم".into(),
            name_en: None,
            academic_year: "2026/2027".into(),
            academic_year_id: Uuid::from_u128(99),
            timezone: "Asia/Muscat".into(),
            registration_opens_at: utc("2027-01-10T04:00:00Z"),
            registration_closes_at: utc("2027-01-20T04:00:00Z"),
            teaching_starts_on: d(2027, 1, 24),
            teaching_ends_on: d(2027, 5, 30),
            default_capacity: 15,
            default_duration_minutes: 60,
            late_after_minutes: 10,
            attendance_reminder_after_minutes: 60,
            attendance_notice_hour: 8,
            teacher_attendance_edit_days: 7,
            attendance_certificate_percent: 75,
            meet_min_presence_percent: 50,
            published_at: Some(utc("2026-12-01T00:00:00Z")),
            archived_at: None,
            cloned_from_id: None,
            description_ar: None,
            description_en: None,
            sort_order: 0,
            surah: None,
            created_at: utc("2026-12-01T00:00:00Z"),
            updated_at: utc("2026-12-01T00:00:00Z"),
        }
    }

    /// The state at each boundary instant.
    #[test]
    fn state_at_each_boundary() {
        let c = course();
        let s = |t: &str| course_state(&c, utc(t));
        assert_eq!(s("2027-01-10T03:59:59Z"), CourseState::Preparing);
        assert_eq!(s("2027-01-10T04:00:00Z"), CourseState::Registration);
        assert_eq!(s("2027-01-20T03:59:59Z"), CourseState::Registration);
        assert_eq!(s("2027-01-20T04:00:00Z"), CourseState::Running);
        // The last teaching day ends at midnight Muscat = 20:00 UTC.
        assert_eq!(s("2027-05-30T19:59:59Z"), CourseState::Running);
        assert_eq!(s("2027-05-30T20:00:00Z"), CourseState::Finished);
        let mut draft = c.clone();
        draft.published_at = None;
        assert_eq!(course_state(&draft, utc("2027-01-15T00:00:00Z")), CourseState::Draft);
        let mut archived = c.clone();
        archived.archived_at = Some(utc("2027-01-01T00:00:00Z"));
        assert_eq!(course_state(&archived, utc("2027-01-15T00:00:00Z")), CourseState::Archived);
        assert!(registration_open(&c, utc("2027-01-10T04:00:00Z")));
        assert!(!registration_open(&c, utc("2027-01-20T04:00:00Z")));
        assert!(!registration_open(&draft, utc("2027-01-15T00:00:00Z")));
        assert!(read_only(&c, utc("2027-05-30T20:00:00Z")));
        assert!(!read_only(&c, utc("2027-05-30T19:59:59Z")));
        assert!(read_only(&archived, utc("2027-01-15T00:00:00Z")));
    }

    /// The أميرة's lock starts at exactly `registration_opens_at`.
    #[test]
    fn teacher_lock_at_exactly_registration_opens_at() {
        let c = course();
        assert!(!series_locked_for_teacher(&c, utc("2027-01-10T03:59:59Z")));
        assert!(series_locked_for_teacher(&c, utc("2027-01-10T04:00:00Z")));
        assert!(series_locked_for_teacher(&c, utc("2027-03-01T00:00:00Z")));
        assert_eq!(c.last_day_to_add(), d(2027, 1, 9));
    }

    #[test]
    fn date_validation() {
        let ok = CourseDates {
            timezone: chrono_tz::Asia::Muscat,
            registration_opens_at: utc("2027-01-10T04:00:00Z"),
            registration_closes_at: utc("2027-01-20T04:00:00Z"),
            teaching_starts_on: d(2027, 1, 24),
            teaching_ends_on: d(2027, 5, 30),
        };
        assert_eq!(validate_dates(&ok), Ok(()));
        let mut bad = ok.clone();
        bad.registration_closes_at = bad.registration_opens_at;
        assert_eq!(validate_dates(&bad), Err("registration_order"));
        let mut bad = ok.clone();
        bad.teaching_ends_on = d(2027, 1, 23);
        assert_eq!(validate_dates(&bad), Err("teaching_order"));
        // Registration opening on the last teaching day (before its end) is
        // allowed; at its end it is not.
        let mut edge = ok.clone();
        edge.registration_opens_at = utc("2027-05-30T19:59:00Z");
        edge.registration_closes_at = utc("2027-06-10T00:00:00Z");
        assert_eq!(validate_dates(&edge), Ok(()));
        edge.registration_opens_at = utc("2027-05-30T20:00:00Z");
        assert_eq!(validate_dates(&edge), Err("registration_after_teaching"));
        // A one-day teaching period is fine.
        let mut one = ok.clone();
        one.teaching_ends_on = one.teaching_starts_on;
        assert_eq!(validate_dates(&one), Ok(()));
        let (start, end) = period(&ok);
        assert_eq!(start, ok.registration_opens_at);
        assert_eq!(end, utc("2027-05-30T20:00:00Z"));
    }

    #[test]
    fn guards() {
        use crate::authz::{Actor, Role, RoleSettings};
        let t = Uuid::from_u128(7);
        let teacher = Actor { id: t, role: Role::Teacher, settings: RoleSettings::DEFAULTS };
        let other_teacher = Actor { id: Uuid::from_u128(8), ..teacher };
        let supervisor_owner = Actor { role: Role::Supervisor, ..teacher };
        let admin = Actor { id: Uuid::from_u128(9), role: Role::Admin, ..teacher };
        let facts = SeriesFacts {
            room_id: Uuid::from_u128(2),
            teacher_id: t,
            course: Some(course()),
            delivery_mode: DELIVERY_ONLINE.into(),
            series_state: Some(SERIES_CONFIRMED.into()),
            slot: None,
            place_id: None,
            institution_code: None,
        };
        let before = utc("2027-01-09T00:00:00Z");
        let after = utc("2027-01-10T04:00:00Z");
        let finished = utc("2027-06-01T00:00:00Z");
        let mv = SessionChange::MoveOrDelete;
        assert_eq!(guard_session_change(&facts, teacher, mv, before), Ok(()));
        assert_eq!(guard_session_change(&facts, teacher, mv, after).unwrap_err().code, CODE_USE_CHANGE_REQUEST);
        assert_eq!(guard_session_change(&facts, admin, mv, after), Ok(()));
        assert_eq!(guard_session_change(&facts, supervisor_owner, mv, after), Ok(()));
        // Not her series: the room relation refuses that elsewhere; this
        // guard does not lock someone else.
        assert_eq!(guard_session_change(&facts, other_teacher, mv, after), Ok(()));
        assert_eq!(
            guard_session_change(&facts, admin, SessionChange::Create, before).unwrap_err().code,
            CODE_COURSE_SERIES_GENERATED
        );
        assert_eq!(guard_session_change(&facts, admin, mv, finished).unwrap_err().code, CODE_COURSE_READ_ONLY);
        assert_eq!(guard_series_archive(&facts, teacher, after).unwrap_err().code, CODE_SERIES_ADD_CLOSED);
        assert_eq!(guard_series_archive(&facts, teacher, before), Ok(()));
        let free = SeriesFacts { course: None, ..facts.clone() };
        assert_eq!(guard_session_change(&free, teacher, SessionChange::Create, after), Ok(()));
        let in_person = SeriesFacts { delivery_mode: DELIVERY_IN_PERSON.into(), ..facts };
        assert_eq!(guard_join(&in_person).unwrap_err().code, CODE_IN_PERSON);
    }

    #[test]
    fn names() {
        let slot = Slot { weekday: 6, start_minute: 20 * 60 + 5, duration_minutes: 60 };
        assert_eq!(default_series_name("سورة مريم", slot), "سورة مريم · الأحد 20:05");
    }

    /// AF-049 (D8): a series that still carries the old course's default
    /// name takes the new one; any other name stays.
    #[test]
    fn series_names_after_a_course_rename() {
        let slot = Slot {
            weekday: 6,
            start_minute: 20 * 60 + 5,
            duration_minutes: 60,
        };
        let after = |name: &str| series_name_after_rename(name, "سورة مريم", "سورة الملك", slot);
        assert_eq!(
            after("سورة مريم · الأحد 20:05").as_deref(),
            Some("سورة الملك · الأحد 20:05")
        );
        assert_eq!(after("حلقة الفجر"), None);
        // Another slot's default name is a name given by hand for this one.
        assert_eq!(after("سورة مريم · السبت 20:05"), None);
    }
}
