// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase B: المقررات (study 4.1-4.2, R1, R2, D21, D26, section 6).
//!
//! Admin (`Permission::CoursesManage`):
//! - `GET/POST /api/admin/courses`, `GET/PUT/DELETE /api/admin/courses/{id}`
//! - `POST /api/admin/courses/{id}/publish|archive|unarchive`
//! - `GET /api/admin/courses/{id}/teachers`: per أميرة, invited when and her
//!   confirmed and draft series (the progress screen)
//! - `POST /api/admin/courses/{id}/invitations`: the launch e-mail
//! - `POST /api/admin/courses/{id}/schedule-change/preview|apply`: new
//!   teaching dates or breaks; the preview counts the future حلقات that would
//!   be added or cancelled, the apply does it (past حلقات never change).
//! - Phase E: `POST /api/admin/courses/{id}/clone` (the body of a create):
//!   next year's مقرر «نسخ من مقرر سابق», every confirmed series of the
//!   source copied as a draft for the same أميرة (D1, 4.1). Archive is for a
//!   finished (or never published) course only (`409 course_not_finished`);
//!   archive, unarchive and clone write an audit row.
//!
//! Every signed-in user: `GET /api/courses/current` (the current course, or
//! null).
//!
//! AF-046 (build notes 1.2, 1.3):
//! - every signed-in user: `GET /api/courses/open` (every open course, with
//!   the caller's seat or series count, and the three course settings);
//! - `CoursesManage`: `GET/POST /api/admin/academic-years`,
//!   `PUT /api/admin/academic-years/{id}`; a course names its year by
//!   `academic_year_id` or (older clients) by the text, matched by key;
//!   moving a course to another year that would give a student two seats in
//!   one year is refused (`409 two_seats_in_year`, with `count`);
//!   `course_overlap` only while `courses.parallel` is off.
//!
//! AF-049 (plan 4.1, 6.3): the سورة of a مقرر (`surah`, D1-D8) on create,
//! clone, update and the year copy, with the derived names; `ayahs_total` on
//! every course answer; one مقرر a year while `courses.parallel` is off
//! (`409 year_has_course`, D17) on create, clone, the year copy, update when
//! the year changes, unarchive and the year merge. Phase B3 (A4): `totals`
//! adds `surah_students`, `surah_done`, `surah_average_percent` (null without
//! a سورة; [`courses::focus::surah_totals`]).
//!
//! Errors: `{"error": code, "code": code}`. Codes: `course_overlap` (409),
//! `course_read_only` (409), `registration_order`, `teaching_order`,
//! `registration_after_teaching`, `break_order`, `invalid_name`,
//! `invalid_value`, `use_schedule_change` (400), `course_not_published`,
//! `course_not_empty`, `course_has_series` (409); AF-049: `surah_required`,
//! `invalid_surah` (400), `year_has_course` (409).

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::audit;
use crate::authz::{self, Denial, Permission, Refused};
use crate::courses::schedule::BreakRange;
use crate::courses::{
    self, course_state, series::SyncCounts, Course, CourseDates, CourseState, Guard, COURSE_COLUMNS,
};
use crate::timezone::validate_iana_timezone;

impl From<Refused> for CodedError {
    fn from(r: Refused) -> Self {
        match r {
            Refused::Disabled => CodedError::new(StatusCode::FORBIDDEN, authz::PERMISSION_DISABLED)
                .with("message", authz::PERMISSION_DISABLED_MESSAGE),
            Refused::Status(s) => CodedError::from(s),
        }
    }
}

impl From<Denial> for CodedError {
    fn from(d: Denial) -> Self {
        CodedError::from(Refused::from(d))
    }
}

impl From<Guard> for CodedError {
    fn from(g: Guard) -> Self {
        CodedError::new(g.status, g.code)
    }
}

fn bad(code: &'static str) -> CodedError {
    CodedError::new(StatusCode::BAD_REQUEST, code)
}

fn some<'de, T, D>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Some(Option::deserialize(d)?))
}

#[derive(Deserialize, Clone)]
pub struct BreakBody {
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct CourseBody {
    pub name_ar: Option<String>,
    #[serde(default, deserialize_with = "some")]
    pub name_en: Option<Option<String>>,
    pub academic_year: Option<String>,
    /// AF-046: the year record; wins over `academic_year` (the text, which
    /// older clients still send: matched by key, a new year only when no key
    /// matches).
    pub academic_year_id: Option<Uuid>,
    pub timezone: Option<String>,
    pub registration_opens_at: Option<DateTime<Utc>>,
    pub registration_closes_at: Option<DateTime<Utc>>,
    pub teaching_starts_on: Option<NaiveDate>,
    pub teaching_ends_on: Option<NaiveDate>,
    pub default_capacity: Option<i32>,
    pub default_duration_minutes: Option<i32>,
    pub late_after_minutes: Option<i32>,
    pub attendance_reminder_after_minutes: Option<i32>,
    pub attendance_notice_hour: Option<i16>,
    pub teacher_attendance_edit_days: Option<i32>,
    pub attendance_certificate_percent: Option<i16>,
    /// AF-035: 0..100 (default 50).
    pub meet_min_presence_percent: Option<i16>,
    pub breaks: Option<Vec<BreakBody>>,
    /// AF-046 (migration 099): one line for the student's card, at most 300
    /// characters (`400 invalid_description`); `null` or empty clears it.
    #[serde(default, deserialize_with = "some")]
    pub description_ar: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub description_en: Option<Option<String>>,
    /// AF-046: first key of the open courses' order (-9999..9999, default 0).
    pub sort_order: Option<i32>,
    /// AF-046, clone only: copy the source's confirmed series as drafts
    /// (default true). «نسخ داخل العام» sends `false`.
    pub copy_series: Option<bool>,
    /// AF-049 (D1-D8): the سورة, 1..114 (`400 invalid_surah` otherwise).
    /// Create and clone: with no (or a blank) `name_ar` the names are derived
    /// from it. Update: absent = unchanged, `null` = cleared, a number = set.
    #[serde(default, deserialize_with = "some")]
    pub surah: Option<Option<serde_json::Value>>,
}

#[derive(Serialize, sqlx::FromRow, Clone)]
pub struct BreakView {
    pub id: Uuid,
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
    pub label: Option<String>,
}

#[derive(Serialize, Default, sqlx::FromRow)]
pub struct CourseTotals {
    /// Every أميرة (role teacher) and every supervisor with a series here.
    /// AF-046: with more than one open course, those invited to this course
    /// or with a series in it.
    pub teachers_total: i64,
    /// أميرات with at least one confirmed series.
    pub teachers_confirmed: i64,
    pub series_confirmed: i64,
    pub series_draft: i64,
    /// Seats of the confirmed series.
    pub seats_total: i64,
    pub enrolled_total: i64,
    /// AF-024 phase E, per-year figures. حلقات whose attendance was taken
    /// (confirmed, held; D28).
    pub sessions_confirmed: i64,
    /// Present or late on those حلقات (D36: late counts as attended).
    pub attendance_attended: i64,
    /// Present, late or absent on them (excused left out, D36).
    pub attendance_counted: i64,
    /// `attended / counted` in whole percent; null with nothing counted.
    #[sqlx(skip)]
    pub attendance_percent: Option<i64>,
    /// حلقات past their end with attendance still open (phase D's rule).
    pub attendance_open: i64,
    pub requests_pending: i64,
    /// Every change request of the course but the withdrawn ones.
    pub requests_total: i64,
    /// AF-046 (1.6): series waiting for approval.
    pub series_pending_approval: i64,
    /// AF-049 phase B3 (A4): students with an approved seat in the مقرر;
    /// null when the مقرر has no سورة (so are the two below).
    #[sqlx(skip)]
    pub surah_students: Option<i64>,
    /// Of those, the ones who covered every آية of the سورة (D12 rule).
    #[sqlx(skip)]
    pub surah_done: Option<i64>,
    /// The mean of each seated student's covered / total, whole percent
    /// (half up); null also with no student.
    #[sqlx(skip)]
    pub surah_average_percent: Option<i64>,
}

#[derive(Serialize)]
pub struct CourseView {
    #[serde(flatten)]
    pub course: Course,
    /// AF-049 (D15): the آيات of its سورة (رواية حفص); null without one.
    pub ayahs_total: Option<i32>,
    pub state: CourseState,
    pub last_day_to_add: NaiveDate,
    pub breaks: Vec<BreakView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub totals: Option<CourseTotals>,
}

fn text(value: &str, min: usize, max: usize) -> Result<String, CodedError> {
    let t = value.trim();
    let n = t.chars().count();
    if n < min || n > max {
        return Err(bad("invalid_name"));
    }
    // Fix pass 1 (finding 5): no control or bidi characters.
    crate::text_policy::check(t).map_err(bad)?;
    Ok(t.to_string())
}

/// AF-046: a course description as given: `None` not given, `Some(None)`
/// cleared (null or empty), `Some(Some(text))` (≤ 300 characters, the text
/// policy; `400 invalid_description`).
fn description(v: &Option<Option<String>>) -> Result<Option<Option<String>>, CodedError> {
    match v {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(t)) => {
            let t = t.trim();
            if t.is_empty() {
                return Ok(Some(None));
            }
            if t.chars().count() > courses::DESCRIPTION_MAX {
                return Err(bad("invalid_description"));
            }
            crate::text_policy::check(t).map_err(bad)?;
            Ok(Some(Some(t.to_string())))
        }
    }
}

/// AF-049: the `surah` of a body: `None` not given, `Some(None)` null,
/// `Some(Some(n))` for a whole number 1..114; anything else (another number,
/// a text, a fraction) → `400 invalid_surah`.
fn surah_of(b: &CourseBody) -> Result<Option<Option<i16>>, CodedError> {
    match &b.surah {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(v)) => {
            let n = v
                .as_i64()
                .ok_or_else(|| bad(courses::surah::CODE_INVALID_SURAH))?;
            Ok(Some(Some(courses::surah::check(n)?)))
        }
    }
}

/// AF-049 (D4, D7): a given, non-blank `name_ar`.
fn given_name_ar(b: &CourseBody) -> Option<&str> {
    b.name_ar
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
}

/// AF-049: a given `name_en`: `None` not given, `Some(None)` null or blank,
/// `Some(Some(text))` (2..120, `400 invalid_name`).
fn given_name_en(b: &CourseBody) -> Result<Option<Option<String>>, CodedError> {
    match &b.name_en {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(n)) if n.trim().is_empty() => Ok(Some(None)),
        Some(Some(n)) => Ok(Some(Some(text(n, 2, 120)?))),
    }
}

fn in_range<T: PartialOrd + Copy>(v: Option<T>, lo: T, hi: T) -> Result<(), CodedError> {
    match v {
        Some(x) if x < lo || x > hi => Err(bad("invalid_value")),
        _ => Ok(()),
    }
}

fn check_numbers(b: &CourseBody) -> Result<(), CodedError> {
    in_range(b.default_capacity, 1, 500)?;
    in_range(b.default_duration_minutes, 10, 300)?;
    in_range(b.late_after_minutes, 0, 120)?;
    in_range(b.attendance_reminder_after_minutes, 0, 1440)?;
    in_range(b.attendance_notice_hour, 0, 23)?;
    in_range(b.teacher_attendance_edit_days, 0, 365)?;
    in_range(b.attendance_certificate_percent, 0, 100)?;
    in_range(b.meet_min_presence_percent, 0, 100)?;
    in_range(b.sort_order, -9999, 9999)?;
    Ok(())
}

fn break_ranges(breaks: &[BreakBody]) -> Result<Vec<BreakRange>, CodedError> {
    let ranges: Vec<BreakRange> = breaks
        .iter()
        .map(|b| BreakRange { starts_on: b.starts_on, ends_on: b.ends_on })
        .collect();
    courses::validate_breaks(&ranges).map_err(bad)?;
    for b in breaks {
        if b.label.as_deref().is_some_and(|l| l.chars().count() > 120) {
            return Err(bad("invalid_name"));
        }
        // Fix pass 1 (finding 5): no control or bidi characters.
        if let Some(l) = b.label.as_deref() {
            crate::text_policy::check(l).map_err(bad)?;
        }
    }
    Ok(ranges)
}

/// Refuses a set of dates that meets another course's period (archived
/// courses do not count). The caller holds [`courses::COURSE_WRITE_LOCK`].
/// AF-046: only while `courses.parallel` is off (D6); the lock stays.
async fn check_overlap(conn: &mut PgConnection, self_id: Option<Uuid>, dates: &CourseDates) -> Result<(), CodedError> {
    if courses::settings::parallel(&mut *conn).await? {
        return Ok(());
    }
    let others: Vec<(Uuid, String, DateTime<Utc>, NaiveDate, NaiveDate)> = sqlx::query_as(
        "SELECT id, timezone, registration_opens_at, teaching_starts_on, teaching_ends_on FROM courses \
         WHERE archived_at IS NULL AND ($1::uuid IS NULL OR id <> $1)",
    )
    .bind(self_id)
    .fetch_all(&mut *conn)
    .await?;
    let (start, end) = courses::period(dates);
    for (id, tz, opens, starts_on, ends_on) in others {
        let other = CourseDates {
            timezone: crate::timezone::parse_tz(&tz),
            registration_opens_at: opens,
            registration_closes_at: opens,
            teaching_starts_on: starts_on,
            teaching_ends_on: ends_on,
        };
        let (o_start, o_end) = courses::period(&other);
        if start < o_end && o_start < end {
            return Err(CodedError::new(StatusCode::CONFLICT, "course_overlap").with("course_id", id.to_string()));
        }
    }
    Ok(())
}

async fn lock_courses(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(courses::COURSE_WRITE_LOCK)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// AF-046: the year a body names: `academic_year_id` (`400 year_not_found`
/// when unknown), else the text matched by key (a new year only when no key
/// matches), else `None`. Takes the years' lock when it may make one.
async fn year_of_body(
    conn: &mut PgConnection,
    b: &CourseBody,
    actor: Uuid,
) -> Result<Option<courses::years::AcademicYear>, CodedError> {
    if let Some(id) = b.academic_year_id {
        return courses::years::load(&mut *conn, id)
            .await?
            .map(Some)
            .ok_or_else(|| bad("year_not_found"));
    }
    match b.academic_year.as_deref() {
        Some(t) => {
            let name = text(t, 1, courses::years::NAME_MAX)?;
            Ok(Some(courses::years::find_or_create(&mut *conn, &name, Some(actor)).await?.0))
        }
        None => Ok(None),
    }
}

/// [`year_of_body`] where a year is required (create, clone):
/// `400 year_required` when the body names none.
async fn required_year(
    conn: &mut PgConnection,
    b: &CourseBody,
    actor: Uuid,
) -> Result<courses::years::AcademicYear, CodedError> {
    year_of_body(conn, b, actor)
        .await?
        .ok_or_else(|| bad(courses::years::CODE_YEAR_REQUIRED))
}

/// A unique violation of the one-seat-per-year index while a course changes
/// year: `409 two_seats_in_year` (the check before it found none; a seat
/// taken at the same moment did).
fn year_move_error(e: sqlx::Error) -> CodedError {
    if courses::years::is_one_seat_violation(&e) {
        CodedError::new(StatusCode::CONFLICT, courses::years::CODE_TWO_SEATS_IN_YEAR).with("count", 1)
    } else {
        CodedError::from(e)
    }
}

async fn load_breaks<'e, E: sqlx::PgExecutor<'e>>(db: E, course_id: Uuid) -> Result<Vec<BreakView>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, starts_on, ends_on, label FROM course_breaks WHERE course_id = $1 ORDER BY starts_on, ends_on",
    )
    .bind(course_id)
    .fetch_all(db)
    .await
}

async fn replace_breaks(conn: &mut PgConnection, course_id: Uuid, breaks: &[BreakBody]) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM course_breaks WHERE course_id = $1")
        .bind(course_id)
        .execute(&mut *conn)
        .await?;
    for b in breaks {
        let label = b.label.as_deref().map(str::trim).filter(|l| !l.is_empty());
        sqlx::query("INSERT INTO course_breaks (course_id, starts_on, ends_on, label) VALUES ($1, $2, $3, $4)")
            .bind(course_id)
            .bind(b.starts_on)
            .bind(b.ends_on)
            .bind(label)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

async fn totals(
    db: &sqlx::PgPool,
    course_id: Uuid,
    surah: Option<i16>,
    now: DateTime<Utc>,
) -> Result<CourseTotals, sqlx::Error> {
    // AF-046 (1.3): with more than one open course the أميرات of this one are
    // those invited to it or with a series in it.
    let several_open = courses::open_courses(db, now).await?.len() > 1;
    let mut t: CourseTotals = sqlx::query_as(&format!(
        "SELECT \
           (CASE WHEN $3 THEN (SELECT COUNT(*) FROM users u WHERE \
              EXISTS (SELECT 1 FROM course_invitations ci WHERE ci.course_id = $1 AND ci.teacher_id = u.id) \
              OR EXISTS (SELECT 1 FROM rooms r WHERE r.teacher_id = u.id AND r.course_id = $1)) \
            ELSE (SELECT COUNT(*) FROM users u WHERE u.role = 'teacher' \
              OR EXISTS (SELECT 1 FROM rooms r WHERE r.teacher_id = u.id AND r.course_id = $1)) END)::bigint \
              AS teachers_total, \
           (SELECT COUNT(DISTINCT r.teacher_id) FROM rooms r WHERE r.course_id = $1 AND r.series_state = 'confirmed')::bigint \
              AS teachers_confirmed, \
           (SELECT COUNT(*) FROM rooms r WHERE r.course_id = $1 AND r.series_state = 'confirmed')::bigint AS series_confirmed, \
           (SELECT COUNT(*) FROM rooms r WHERE r.course_id = $1 AND r.series_state = 'draft')::bigint AS series_draft, \
           COALESCE((SELECT SUM(r.max_students) FROM rooms r WHERE r.course_id = $1 AND r.series_state = 'confirmed'), 0)::bigint \
              AS seats_total, \
           (SELECT COUNT(*) FROM enrollments e JOIN rooms r ON r.id = e.room_id \
              WHERE r.course_id = $1 AND e.status = 'approved')::bigint AS enrolled_total, \
           (SELECT COUNT(*) FROM sessions s JOIN rooms r ON r.id = s.room_id WHERE r.course_id = $1 \
              AND s.attendance_confirmed_at IS NOT NULL AND s.not_held_reason IS NULL \
              AND s.status::text <> 'cancelled')::bigint AS sessions_confirmed, \
           (SELECT COUNT(*) FROM session_attendance sa JOIN sessions s ON s.id = sa.session_id \
              JOIN rooms r ON r.id = s.room_id WHERE r.course_id = $1 AND s.attendance_confirmed_at IS NOT NULL \
              AND s.not_held_reason IS NULL AND s.status::text <> 'cancelled' \
              AND sa.status IN ('present', 'late'))::bigint AS attendance_attended, \
           (SELECT COUNT(*) FROM session_attendance sa JOIN sessions s ON s.id = sa.session_id \
              JOIN rooms r ON r.id = s.room_id WHERE r.course_id = $1 AND s.attendance_confirmed_at IS NOT NULL \
              AND s.not_held_reason IS NULL AND s.status::text <> 'cancelled' \
              AND sa.status IN ('present', 'late', 'absent'))::bigint AS attendance_counted, \
           (SELECT COUNT(*) FROM sessions s JOIN rooms r ON r.id = s.room_id JOIN courses c ON c.id = r.course_id \
              WHERE r.course_id = $1 AND {open})::bigint AS attendance_open, \
           (SELECT COUNT(*) FROM session_change_requests q JOIN rooms r ON r.id = q.room_id \
              WHERE r.course_id = $1 AND q.status = 'pending')::bigint AS requests_pending, \
           (SELECT COUNT(*) FROM session_change_requests q JOIN rooms r ON r.id = q.room_id \
              WHERE r.course_id = $1 AND q.status <> 'withdrawn')::bigint AS requests_total, \
           (SELECT COUNT(*) FROM rooms r WHERE r.course_id = $1 AND r.series_approval = 'pending')::bigint \
              AS series_pending_approval",
        open = crate::attendance::open_where("$2")
    ))
    .bind(course_id)
    .bind(now)
    .bind(several_open)
    .fetch_one(db)
    .await?;
    t.attendance_percent = attendance_percent(t.attendance_attended, t.attendance_counted);
    // AF-049 phase B3 (A4): one more query, only for a مقرر with a سورة.
    if let Some(s) = courses::focus::surah_totals(db, course_id, surah).await? {
        t.surah_students = Some(s.students);
        t.surah_done = Some(s.done);
        t.surah_average_percent = s.average_percent;
    }
    Ok(t)
}

/// Whole percent, rounded half up; `None` with nothing counted.
fn attendance_percent(attended: i64, counted: i64) -> Option<i64> {
    (counted > 0).then(|| (attended * 100 + counted / 2) / counted)
}

async fn view(db: &sqlx::PgPool, course: Course, with_totals: bool, now: DateTime<Utc>) -> Result<CourseView, CodedError> {
    let breaks = load_breaks(db, course.id).await?;
    let totals = if with_totals { Some(totals(db, course.id, course.surah, now).await?) } else { None };
    Ok(CourseView {
        ayahs_total: courses::surah::ayahs_total(course.surah),
        state: course_state(&course, now),
        last_day_to_add: course.last_day_to_add(),
        breaks,
        totals,
        course,
    })
}

async fn load_or_404(db: &sqlx::PgPool, id: Uuid) -> Result<Course, CodedError> {
    courses::load(db, id).await?.ok_or_else(|| CodedError::from(StatusCode::NOT_FOUND))
}

/// `GET /api/admin/courses`: all courses, newest registration first.
pub async fn list_courses(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<Vec<CourseView>>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let rows: Vec<Course> = sqlx::query_as(&format!(
        "SELECT {COURSE_COLUMNS} FROM courses c ORDER BY c.registration_opens_at DESC"
    ))
    .fetch_all(&state.db)
    .await?;
    let now = Utc::now();
    let mut out = Vec::with_capacity(rows.len());
    for c in rows {
        out.push(view(&state.db, c, true, now).await?);
    }
    Ok(Json(out))
}

/// `GET /api/admin/courses/{id}`.
pub async fn get_course(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<CourseView>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let c = load_or_404(&state.db, id).await?;
    Ok(Json(view(&state.db, c, true, Utc::now()).await?))
}

/// `POST /api/admin/courses` → `201`. A new course is a draft (not published).
pub async fn create_course(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(b): Json<CourseBody>,
) -> Result<(StatusCode, Json<CourseView>), CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    // AF-049 (D2, D4, D7): a سورة, a name, or both; a given name wins.
    let surah = surah_of(&b)?.flatten();
    let (name_ar, derived) = match (given_name_ar(&b), surah) {
        (Some(n), _) => (text(n, 2, 120)?, false),
        (None, Some(s)) => (courses::surah::course_name_ar(s), true),
        (None, None) => return Err(bad(courses::surah::CODE_SURAH_REQUIRED)),
    };
    let name_en = match given_name_en(&b)? {
        Some(Some(n)) => Some(n),
        _ if derived => surah.map(courses::surah::course_name_en),
        _ => None,
    };
    let timezone = match b.timezone.as_deref() {
        None => crate::timezone::default_timezone().to_string(),
        Some(tz) => validate_iana_timezone(tz).ok_or(bad("invalid_timezone"))?.to_string(),
    };
    let (Some(opens), Some(closes), Some(starts_on), Some(ends_on)) = (
        b.registration_opens_at,
        b.registration_closes_at,
        b.teaching_starts_on,
        b.teaching_ends_on,
    ) else {
        return Err(bad("missing_dates"));
    };
    check_numbers(&b)?;
    let dates = CourseDates {
        timezone: crate::timezone::parse_tz(&timezone),
        registration_opens_at: opens,
        registration_closes_at: closes,
        teaching_starts_on: starts_on,
        teaching_ends_on: ends_on,
    };
    courses::validate_dates(&dates).map_err(bad)?;
    let breaks = b.breaks.clone().unwrap_or_default();
    break_ranges(&breaks)?;
    let description_ar = description(&b.description_ar)?.flatten();
    let description_en = description(&b.description_en)?.flatten();

    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    // AF-046: the year by id, else the text matched by key.
    let year = required_year(&mut tx, &b, auth.id).await?;
    check_overlap(&mut tx, None, &dates).await?;
    // AF-049 (D17): one مقرر a year while `courses.parallel` is off.
    courses::one_course::check(&mut tx, year.id, None).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, name_en, academic_year, timezone, registration_opens_at, \
         registration_closes_at, teaching_starts_on, teaching_ends_on, default_capacity, default_duration_minutes, \
         late_after_minutes, attendance_reminder_after_minutes, attendance_notice_hour, \
         teacher_attendance_edit_days, attendance_certificate_percent, created_by, meet_min_presence_percent, \
         academic_year_id, description_ar, description_en, sort_order, surah) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, COALESCE($9, 15), COALESCE($10, 60), COALESCE($11, 10), \
         COALESCE($12, 60), COALESCE($13, 8), COALESCE($14, 7), COALESCE($15, 75), $16, COALESCE($17, 50), $18, \
         $19, $20, COALESCE($21, 0), $22) \
         RETURNING id",
    )
    .bind(&name_ar)
    .bind(&name_en)
    .bind(&year.name)
    .bind(&timezone)
    .bind(opens)
    .bind(closes)
    .bind(starts_on)
    .bind(ends_on)
    .bind(b.default_capacity)
    .bind(b.default_duration_minutes)
    .bind(b.late_after_minutes)
    .bind(b.attendance_reminder_after_minutes)
    .bind(b.attendance_notice_hour)
    .bind(b.teacher_attendance_edit_days)
    .bind(b.attendance_certificate_percent)
    .bind(auth.id)
    .bind(b.meet_min_presence_percent)
    .bind(year.id)
    .bind(&description_ar)
    .bind(&description_en)
    .bind(b.sort_order)
    .bind(surah)
    .fetch_one(&mut *tx)
    .await?;
    replace_breaks(&mut tx, id, &breaks).await?;
    tx.commit().await?;
    tracing::info!(admin = %auth.id, course = %id, "course created");
    let c = load_or_404(&state.db, id).await?;
    Ok((StatusCode::CREATED, Json(view(&state.db, c, true, Utc::now()).await?)))
}

/// `PUT /api/admin/courses/{id}`: names, year, registration window, defaults
/// and the attendance values. The zone only while the course has no series.
/// Teaching dates and breaks: `use_schedule_change` (they move حلقات).
pub async fn update_course(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(b): Json<CourseBody>,
) -> Result<Json<CourseView>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    if b.teaching_starts_on.is_some() || b.teaching_ends_on.is_some() || b.breaks.is_some() {
        return Err(bad("use_schedule_change"));
    }
    check_numbers(&b)?;
    let surah_given = surah_of(&b)?;
    let given_en = given_name_en(&b)?;
    let now = Utc::now();
    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    let c = courses::load(&mut *tx, id).await?.ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    if courses::read_only(&c, now) {
        return Err(CodedError::new(StatusCode::CONFLICT, courses::CODE_COURSE_READ_ONLY));
    }
    // AF-049: `surah` absent = unchanged, null = cleared, a number = set.
    let surah = surah_given.unwrap_or(c.surah);
    let surah_changed = surah != c.surah;
    // D7, D8: a name given in the body wins; a derived name follows a new
    // سورة (a name given by hand stays, and clearing the سورة keeps the
    // names); a blank `name_ar` with a سورة asks for the derived names. A
    // name sent back unchanged (a form that sends every field) is not a
    // name given.
    let follows = surah_changed && courses::surah::is_derived_name(&c.name_ar, c.surah);
    let given_ar = b
        .name_ar
        .as_deref()
        .map(str::trim)
        .filter(|n| *n != c.name_ar);
    let (name_ar, derived) = match (given_ar, surah) {
        (Some(""), Some(s)) => (courses::surah::course_name_ar(s), true),
        (Some(n), _) => (text(n, 2, 120)?, false),
        (None, Some(s)) if follows => (courses::surah::course_name_ar(s), true),
        (None, _) => (c.name_ar.clone(), false),
    };
    let given_en = given_en.filter(|n| *n != c.name_en);
    let name_en = match given_en {
        Some(Some(n)) => Some(n),
        _ if derived => surah.map(courses::surah::course_name_en),
        Some(None) => None,
        None => c.name_en.clone(),
    };
    let description_ar = description(&b.description_ar)?.unwrap_or(c.description_ar.clone());
    let description_en = description(&b.description_en)?.unwrap_or(c.description_en.clone());
    // AF-046: a new year by id or text; moving the course into it must not
    // give a student two seats in one year (`409 two_seats_in_year`).
    let year = year_of_body(&mut tx, &b, auth.id).await?;
    let (academic_year_id, academic_year) = match year {
        Some(y) => (y.id, y.name),
        None => (c.academic_year_id, c.academic_year.clone()),
    };
    if academic_year_id != c.academic_year_id {
        let count = courses::years::students_with_two_seats(&mut tx, id, academic_year_id).await?;
        if count > 0 {
            return Err(
                CodedError::new(StatusCode::CONFLICT, courses::years::CODE_TWO_SEATS_IN_YEAR).with("count", count)
            );
        }
    }
    let timezone = match b.timezone.as_deref() {
        None => c.timezone.clone(),
        Some(tz) => {
            let tz = validate_iana_timezone(tz).ok_or(bad("invalid_timezone"))?.to_string();
            if tz != c.timezone {
                let has_series: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM rooms WHERE course_id = $1)")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await?;
                if has_series {
                    return Err(CodedError::new(StatusCode::CONFLICT, "course_has_series"));
                }
            }
            tz
        }
    };
    let dates = CourseDates {
        timezone: crate::timezone::parse_tz(&timezone),
        registration_opens_at: b.registration_opens_at.unwrap_or(c.registration_opens_at),
        registration_closes_at: b.registration_closes_at.unwrap_or(c.registration_closes_at),
        teaching_starts_on: c.teaching_starts_on,
        teaching_ends_on: c.teaching_ends_on,
    };
    courses::validate_dates(&dates).map_err(bad)?;
    check_overlap(&mut tx, Some(id), &dates).await?;
    // AF-049 (D17): only a move into another year can make two in one year;
    // an edit that keeps the year is never refused for this.
    if academic_year_id != c.academic_year_id {
        courses::one_course::check(&mut tx, academic_year_id, Some(id)).await?;
    }
    sqlx::query(
        "UPDATE courses SET name_ar = $2, name_en = $3, academic_year = $4, timezone = $5, \
         registration_opens_at = $6, registration_closes_at = $7, \
         default_capacity = COALESCE($8, default_capacity), \
         default_duration_minutes = COALESCE($9, default_duration_minutes), \
         late_after_minutes = COALESCE($10, late_after_minutes), \
         attendance_reminder_after_minutes = COALESCE($11, attendance_reminder_after_minutes), \
         attendance_notice_hour = COALESCE($12, attendance_notice_hour), \
         teacher_attendance_edit_days = COALESCE($13, teacher_attendance_edit_days), \
         attendance_certificate_percent = COALESCE($14, attendance_certificate_percent), \
         meet_min_presence_percent = COALESCE($15, meet_min_presence_percent), \
         academic_year_id = $16, description_ar = $17, description_en = $18, \
         sort_order = COALESCE($19, sort_order), surah = $20, updated_at = NOW() WHERE id = $1",
    )
    .bind(id)
    .bind(&name_ar)
    .bind(&name_en)
    .bind(&academic_year)
    .bind(&timezone)
    .bind(dates.registration_opens_at)
    .bind(dates.registration_closes_at)
    .bind(b.default_capacity)
    .bind(b.default_duration_minutes)
    .bind(b.late_after_minutes)
    .bind(b.attendance_reminder_after_minutes)
    .bind(b.attendance_notice_hour)
    .bind(b.teacher_attendance_edit_days)
    .bind(b.attendance_certificate_percent)
    .bind(b.meet_min_presence_percent)
    .bind(academic_year_id)
    .bind(&description_ar)
    .bind(&description_en)
    .bind(b.sort_order)
    .bind(surah)
    .execute(&mut *tx)
    .await
    .map_err(year_move_error)?;
    // D8: the series that still carry the old default name follow a derived
    // rename; one audit row for a changed سورة.
    let series_renamed = if derived && name_ar != c.name_ar {
        courses::rename_default_series(&mut tx, id, &c.name_ar, &name_ar).await?
    } else {
        0
    };
    if surah_changed {
        audit::record(
            &mut tx,
            audit::Who::from(&auth),
            audit::Action::CourseSurahChanged,
            audit::Target::course(id, &name_ar),
            json!({
                "surah": { "from": c.surah, "to": surah },
                "name_ar": { "from": c.name_ar, "to": name_ar },
                "series_renamed": series_renamed,
            }),
            None,
        )
        .await?;
    }
    if timezone != c.timezone {
        sqlx::query("UPDATE rooms SET timezone = $2 WHERE course_id = $1")
            .bind(id)
            .bind(&timezone)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    let c = load_or_404(&state.db, id).await?;
    Ok(Json(view(&state.db, c, true, Utc::now()).await?))
}

/// `DELETE /api/admin/courses/{id}`: only a draft course without series.
pub async fn delete_course(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    let c = courses::load(&mut *tx, id).await?.ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    if c.published_at.is_some() {
        return Err(CodedError::new(StatusCode::CONFLICT, "course_published"));
    }
    let has_series: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM rooms WHERE course_id = $1)")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if has_series {
        return Err(CodedError::new(StatusCode::CONFLICT, "course_not_empty"));
    }
    sqlx::query("DELETE FROM courses WHERE id = $1").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/admin/courses/{id}/publish`: the أميرات see it (state
/// preparing until registration opens). Idempotent.
pub async fn publish_course(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<CourseView>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let c = load_or_404(&state.db, id).await?;
    if courses::read_only(&c, Utc::now()) {
        return Err(CodedError::new(StatusCode::CONFLICT, courses::CODE_COURSE_READ_ONLY));
    }
    sqlx::query("UPDATE courses SET published_at = COALESCE(published_at, NOW()), updated_at = NOW() WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    let c = load_or_404(&state.db, id).await?;
    Ok(Json(view(&state.db, c, true, Utc::now()).await?))
}

/// May a course in this state be archived? A finished one (phase E: "a
/// finished مقرر can be archived"), one never published (it held nothing),
/// and an archived one again (nothing happens). A published course that is
/// preparing, registering or running is refused (`course_not_finished`).
pub fn may_archive(state: CourseState) -> bool {
    match state {
        CourseState::Finished | CourseState::Draft | CourseState::Archived => true,
        CourseState::Preparing | CourseState::Registration | CourseState::Running => false,
    }
}

/// `POST /api/admin/courses/{id}/archive`: read-only from now on.
pub async fn archive_course(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<CourseView>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let now = Utc::now();
    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    let c = courses::load(&mut *tx, id).await?.ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    if !may_archive(course_state(&c, now)) {
        return Err(CodedError::new(StatusCode::CONFLICT, "course_not_finished"));
    }
    if c.archived_at.is_none() {
        sqlx::query("UPDATE courses SET archived_at = $2, updated_at = NOW() WHERE id = $1")
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        audit::record(
            &mut tx,
            audit::Who::from(&auth),
            audit::Action::CourseArchived,
            audit::Target::course(id, &c.name_ar),
            json!({}),
            None,
        )
        .await?;
    }
    // AF-035: the series of a finished مقرر keep no Meet room.
    let retired = crate::google::meet_space::retire_course(&mut tx, id).await?;
    tx.commit().await?;
    crate::google::meet_space::close_all(&state, &retired).await;
    let c = load_or_404(&state.db, id).await?;
    Ok(Json(view(&state.db, c, true, Utc::now()).await?))
}

/// `POST /api/admin/courses/{id}/unarchive`: refused when it would overlap
/// another course.
pub async fn unarchive_course(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<CourseView>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    let c = courses::load(&mut *tx, id).await?.ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    if c.archived_at.is_some() {
        let dates = dates_of(&c);
        check_overlap(&mut tx, Some(id), &dates).await?;
        // AF-049 (D17): one مقرر a year while `courses.parallel` is off.
        courses::one_course::check(&mut tx, c.academic_year_id, Some(id)).await?;
        sqlx::query("UPDATE courses SET archived_at = NULL, updated_at = NOW() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        audit::record(
            &mut tx,
            audit::Who::from(&auth),
            audit::Action::CourseUnarchived,
            audit::Target::course(id, &c.name_ar),
            json!({}),
            None,
        )
        .await?;
    }
    tx.commit().await?;
    let c = load_or_404(&state.db, id).await?;
    Ok(Json(view(&state.db, c, true, Utc::now()).await?))
}

fn dates_of(c: &Course) -> CourseDates {
    CourseDates {
        timezone: c.tz(),
        registration_opens_at: c.registration_opens_at,
        registration_closes_at: c.registration_closes_at,
        teaching_starts_on: c.teaching_starts_on,
        teaching_ends_on: c.teaching_ends_on,
    }
}

/// A source series the clone did not copy, or copied with a place to fix.
#[derive(Serialize, Clone)]
pub struct CloneNote {
    pub room_id: Uuid,
    pub room_name: String,
    pub teacher_id: Uuid,
    pub teacher_name: String,
    /// `teacher_not_teaching` (her role changed: skipped),
    /// `place_unavailable` (copied; its place is disabled or no longer of
    /// her institution, so she picks another before confirming) or (fix pass
    /// 2, finding 8) `institution_changed` (copied with her institution of
    /// now, which is not last year's).
    pub reason: &'static str,
}

#[derive(Serialize)]
pub struct CloneResult {
    #[serde(flatten)]
    pub course: CourseView,
    /// Drafts made, one per copied series.
    pub drafts: usize,
    pub skipped: Vec<CloneNote>,
    pub needs_place: Vec<CloneNote>,
    /// Fix pass 2 (finding 8): drafts whose أميرة changed institution since
    /// last year; the draft carries the new one.
    pub institution_changed: Vec<CloneNote>,
}

#[derive(sqlx::FromRow)]
struct SourceSeries {
    id: Uuid,
    name: String,
    teacher_id: Uuid,
    teacher_name: String,
    teaching: bool,
    teacher_institution: Option<String>,
    series_weekday: i16,
    series_start_minute: i16,
    series_duration_minutes: i32,
    delivery_mode: String,
    institution_code: Option<String>,
    place_id: Option<Uuid>,
    place_enabled: Option<bool>,
    place_institution: Option<String>,
}

/// What the clone of one course made (AF-046: shared by the clone and the
/// year copy).
struct CloneOutcome {
    id: Uuid,
    drafts: usize,
    skipped: Vec<CloneNote>,
    needs_place: Vec<CloneNote>,
    institution_changed: Vec<CloneNote>,
}

/// The new course of a clone.
struct CloneSpec {
    name_ar: String,
    name_en: Option<String>,
    timezone: String,
    dates: CourseDates,
    breaks: Vec<BreakBody>,
    capacity: i32,
    duration: i32,
    late: i32,
    reminder: i32,
    notice_hour: i16,
    edit_days: i32,
    certificate_percent: i16,
    meet_percent: i16,
    description_ar: Option<String>,
    description_en: Option<String>,
    sort_order: i32,
    /// AF-049: the copy's سورة.
    surah: Option<i16>,
    year: courses::years::AcademicYear,
}

/// Makes the clone of `src` in `tx` (the courses' lock held by the caller):
/// `course_overlap` and (AF-049) `year_has_course` while `courses.parallel`
/// is off, the course (a draft with
/// `cloned_from_id`), its breaks, and with `copy_series` every confirmed,
/// active series of the source as a draft; one `course_cloned` audit row.
async fn clone_into(
    tx: &mut PgConnection,
    auth: &AuthenticatedUser,
    src: &Course,
    spec: &CloneSpec,
    copy_series: bool,
) -> Result<CloneOutcome, CodedError> {
    check_overlap(&mut *tx, None, &spec.dates).await?;
    courses::one_course::check(&mut *tx, spec.year.id, None).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, name_en, academic_year, timezone, registration_opens_at, \
         registration_closes_at, teaching_starts_on, teaching_ends_on, default_capacity, default_duration_minutes, \
         late_after_minutes, attendance_reminder_after_minutes, attendance_notice_hour, \
         teacher_attendance_edit_days, attendance_certificate_percent, cloned_from_id, created_by, \
         meet_min_presence_percent, academic_year_id, description_ar, description_en, sort_order, surah) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, \
         $22, $23) RETURNING id",
    )
    .bind(&spec.name_ar)
    .bind(&spec.name_en)
    .bind(&spec.year.name)
    .bind(&spec.timezone)
    .bind(spec.dates.registration_opens_at)
    .bind(spec.dates.registration_closes_at)
    .bind(spec.dates.teaching_starts_on)
    .bind(spec.dates.teaching_ends_on)
    .bind(spec.capacity)
    .bind(spec.duration)
    .bind(spec.late)
    .bind(spec.reminder)
    .bind(spec.notice_hour)
    .bind(spec.edit_days)
    .bind(spec.certificate_percent)
    .bind(src.id)
    .bind(auth.id)
    .bind(spec.meet_percent)
    .bind(spec.year.id)
    .bind(&spec.description_ar)
    .bind(&spec.description_en)
    .bind(spec.sort_order)
    .bind(spec.surah)
    .fetch_one(&mut *tx)
    .await?;
    replace_breaks(&mut *tx, id, &spec.breaks).await?;

    let series: Vec<SourceSeries> = if copy_series {
        sqlx::query_as(&format!(
            "SELECT r.id, r.name, r.teacher_id, u.name AS teacher_name, (u.role IN {teaching}) AS teaching, \
             u.university_code AS teacher_institution, r.series_weekday, r.series_start_minute, \
             r.series_duration_minutes, r.delivery_mode, r.institution_code, r.place_id, \
             p.enabled AS place_enabled, p.institution_code AS place_institution \
             FROM rooms r JOIN users u ON u.id = r.teacher_id LEFT JOIN places p ON p.id = r.place_id \
             WHERE r.course_id = $1 AND r.series_state = 'confirmed' AND r.is_active \
             ORDER BY u.name, r.series_weekday, r.series_start_minute, r.id",
            teaching = authz::TEACHING_ROLES_SQL
        ))
        .bind(src.id)
        .fetch_all(&mut *tx)
        .await?
    } else {
        Vec::new()
    };
    let note = |s: &SourceSeries, reason: &'static str| CloneNote {
        room_id: s.id,
        room_name: s.name.clone(),
        teacher_id: s.teacher_id,
        teacher_name: s.teacher_name.clone(),
        reason,
    };
    let mut drafts = 0;
    let mut skipped = Vec::new();
    let mut needs_place = Vec::new();
    let mut institution_changed = Vec::new();
    for s in &series {
        if !s.teaching {
            skipped.push(note(s, "teacher_not_teaching"));
            continue;
        }
        let slot = courses::schedule::Slot {
            weekday: s.series_weekday,
            start_minute: s.series_start_minute,
            duration_minutes: s.series_duration_minutes,
        };
        let name = courses::series_name_after_rename(&s.name, &src.name_ar, &spec.name_ar, slot)
            .unwrap_or_else(|| s.name.clone());
        if s.institution_code != s.teacher_institution {
            institution_changed.push(note(s, "institution_changed"));
        }
        if s.delivery_mode == courses::DELIVERY_IN_PERSON {
            let usable = s.place_enabled == Some(true)
                && s.place_institution.is_some()
                && s.place_institution == s.teacher_institution;
            if !usable {
                needs_place.push(note(s, "place_unavailable"));
            }
        }
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, max_students, is_active, riwaya, halaqah_type, is_public, \
             enrollment_open, requires_approval, setup_completed_at, timezone, website_listed, course_id, delivery_mode, \
             institution_code, place_id, series_state, series_weekday, series_start_minute, series_duration_minutes, \
             series_added_by, cloned_from_id) \
             VALUES (gen_random_uuid(), $1, $2, $3, true, 'hafs', 'hifz'::halaqah_type, false, true, false, NOW(), $4, \
             false, $5, $6, $7, $8, 'draft', $9, $10, $11, $12, $13)",
        )
        .bind(&name)
        .bind(s.teacher_id)
        .bind(spec.capacity)
        .bind(&spec.timezone)
        .bind(id)
        .bind(&s.delivery_mode)
        .bind(&s.teacher_institution)
        .bind(s.place_id)
        .bind(slot.weekday)
        .bind(slot.start_minute)
        .bind(slot.duration_minutes)
        .bind(auth.id)
        .bind(s.id)
        .execute(&mut *tx)
        .await?;
        drafts += 1;
    }
    audit::record(
        &mut *tx,
        audit::Who::from(auth),
        audit::Action::CourseCloned,
        audit::Target::course(id, &spec.name_ar),
        json!({
            "source_id": src.id, "drafts": drafts, "skipped": skipped.len(), "copy_series": copy_series,
            "surah": { "from": src.surah, "to": spec.surah },
        }),
        None,
    )
    .await?;
    Ok(CloneOutcome { id, drafts, skipped, needs_place, institution_changed })
}

/// `POST /api/admin/courses/{id}/clone` → `201`: next year's مقرر (D1, 4.1),
/// a draft (unpublished) with `cloned_from_id`, from the dates and names in
/// the body; numbers not given are taken from the source, breaks are not
/// copied (they belong to a year). Every confirmed, active series of the
/// source becomes a **draft** for the same أميرة: weekday, time, duration,
/// mode, place; her institution of now (fix pass 2, finding 8: listed in
/// `institution_changed` when it is not last year's); capacity from the new
/// course's default; no students, حلقات, titles, requests or attendance. An
/// أميرة who no longer teaches (role changed) is skipped and listed.
///
/// AF-046: `copy_series` (default true); «نسخ داخل العام» sends `false` with
/// the same `academic_year_id`. The description and sort order are the
/// source's unless the body gives them.
pub async fn clone_course(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(source_id): Path<Uuid>,
    Json(b): Json<CourseBody>,
) -> Result<(StatusCode, Json<CloneResult>), CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let src = load_or_404(&state.db, source_id).await?;
    // AF-049: the copy keeps the source's سورة unless the body gives one
    // (`null` clears it); a body name wins, else the names are derived from
    // the copy's سورة, else (no سورة) a name is required as before.
    let surah = surah_of(&b)?.unwrap_or(src.surah);
    let (name_ar, derived) = match (given_name_ar(&b), surah) {
        (Some(n), _) => (text(n, 2, 120)?, false),
        (None, Some(s)) => (courses::surah::course_name_ar(s), true),
        (None, None) => (text(b.name_ar.as_deref().unwrap_or(""), 2, 120)?, false),
    };
    let name_en = match given_name_en(&b)? {
        Some(Some(n)) => Some(n),
        _ if derived => surah.map(courses::surah::course_name_en),
        None => src.name_en.clone(),
        Some(None) => None,
    };
    let timezone = match b.timezone.as_deref() {
        None => src.timezone.clone(),
        Some(tz) => validate_iana_timezone(tz).ok_or(bad("invalid_timezone"))?.to_string(),
    };
    let (Some(opens), Some(closes), Some(starts_on), Some(ends_on)) = (
        b.registration_opens_at,
        b.registration_closes_at,
        b.teaching_starts_on,
        b.teaching_ends_on,
    ) else {
        return Err(bad("missing_dates"));
    };
    check_numbers(&b)?;
    let dates = CourseDates {
        timezone: crate::timezone::parse_tz(&timezone),
        registration_opens_at: opens,
        registration_closes_at: closes,
        teaching_starts_on: starts_on,
        teaching_ends_on: ends_on,
    };
    courses::validate_dates(&dates).map_err(bad)?;
    let breaks = b.breaks.clone().unwrap_or_default();
    break_ranges(&breaks)?;
    let description_ar = description(&b.description_ar)?.unwrap_or(src.description_ar.clone());
    let description_en = description(&b.description_en)?.unwrap_or(src.description_en.clone());

    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    // AF-046: the year by id, else the text matched by key.
    let year = required_year(&mut tx, &b, auth.id).await?;
    let spec = CloneSpec {
        name_ar,
        name_en,
        timezone,
        dates,
        breaks,
        capacity: b.default_capacity.unwrap_or(src.default_capacity),
        duration: b.default_duration_minutes.unwrap_or(src.default_duration_minutes),
        late: b.late_after_minutes.unwrap_or(src.late_after_minutes),
        reminder: b.attendance_reminder_after_minutes.unwrap_or(src.attendance_reminder_after_minutes),
        notice_hour: b.attendance_notice_hour.unwrap_or(src.attendance_notice_hour),
        edit_days: b.teacher_attendance_edit_days.unwrap_or(src.teacher_attendance_edit_days),
        certificate_percent: b.attendance_certificate_percent.unwrap_or(src.attendance_certificate_percent),
        meet_percent: b.meet_min_presence_percent.unwrap_or(src.meet_min_presence_percent),
        description_ar,
        description_en,
        sort_order: b.sort_order.unwrap_or(src.sort_order),
        surah,
        year,
    };
    let out = clone_into(&mut tx, &auth, &src, &spec, b.copy_series.unwrap_or(true)).await?;
    tx.commit().await?;
    tracing::info!(admin = %auth.id, source = %source_id, course = %out.id, drafts = out.drafts, "course cloned");
    let c = load_or_404(&state.db, out.id).await?;
    let course = view(&state.db, c, true, Utc::now()).await?;
    Ok((
        StatusCode::CREATED,
        Json(CloneResult {
            course,
            drafts: out.drafts,
            skipped: out.skipped,
            needs_place: out.needs_place,
            institution_changed: out.institution_changed,
        }),
    ))
}

#[derive(Deserialize, Default)]
pub struct CopyYearBody {
    /// The target year: by id, or by name (matched by key; a new year when no
    /// key matches).
    pub academic_year_id: Option<Uuid>,
    pub name: Option<String>,
    /// Whole weeks the dates move (1..104, default 52).
    pub weeks: Option<i64>,
}

#[derive(Serialize)]
pub struct CopyYearResult {
    pub year: courses::years::AcademicYear,
    pub courses: Vec<CloneResult>,
}

/// AF-046 (1.3): `POST /api/admin/academic-years/{id}/copy {academic_year_id
/// | name, weeks?}` → `201 {year, courses}`: every non-archived course of the
/// year copied into the target year (a draft each, `cloned_from_id`), its
/// registration window, teaching dates and breaks moved by `weeks` whole
/// weeks, its values, description and sort order kept, every confirmed
/// series copied as a draft (the clone's rules). The same year → `400
/// same_year`; while `courses.parallel` is off the copies may meet each other
/// or another course (`409 course_overlap`; nothing written), and (AF-049)
/// the target year may not end with two non-archived courses
/// (`409 year_has_course`; nothing written). Each copy keeps its سورة. One
/// `academic_year_copied` audit row plus the clone's row per course.
pub async fn copy_year(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(b): Json<CopyYearBody>,
) -> Result<(StatusCode, Json<CopyYearResult>), CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let weeks = b.weeks.unwrap_or(52);
    if !(1..=104).contains(&weeks) {
        return Err(bad("invalid_value"));
    }
    let shift = chrono::Duration::weeks(weeks);
    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    let source = courses::years::load(&mut *tx, id)
        .await?
        .ok_or_else(|| CodedError::from(StatusCode::NOT_FOUND))?;
    let target = if let Some(tid) = b.academic_year_id {
        courses::years::load(&mut *tx, tid).await?.ok_or_else(|| bad("year_not_found"))?
    } else if let Some(n) = b.name.as_deref() {
        let name = text(n, 1, courses::years::NAME_MAX)?;
        courses::years::find_or_create(&mut tx, &name, Some(auth.id)).await?.0
    } else {
        return Err(bad(courses::years::CODE_YEAR_REQUIRED));
    };
    if target.id == source.id {
        return Err(bad("same_year"));
    }
    let sources: Vec<Course> = sqlx::query_as(&format!(
        "SELECT {COURSE_COLUMNS} FROM courses c WHERE c.academic_year_id = $1 AND c.archived_at IS NULL \
         ORDER BY {order}",
        order = courses::OPEN_ORDER
    ))
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    let mut made = Vec::with_capacity(sources.len());
    let mut drafts = 0;
    for src in &sources {
        let breaks: Vec<BreakBody> = load_breaks(&mut *tx, src.id)
            .await?
            .into_iter()
            .map(|br| BreakBody { starts_on: br.starts_on + shift, ends_on: br.ends_on + shift, label: br.label })
            .collect();
        let spec = CloneSpec {
            name_ar: src.name_ar.clone(),
            name_en: src.name_en.clone(),
            timezone: src.timezone.clone(),
            dates: CourseDates {
                timezone: src.tz(),
                registration_opens_at: src.registration_opens_at + shift,
                registration_closes_at: src.registration_closes_at + shift,
                teaching_starts_on: src.teaching_starts_on + shift,
                teaching_ends_on: src.teaching_ends_on + shift,
            },
            breaks,
            capacity: src.default_capacity,
            duration: src.default_duration_minutes,
            late: src.late_after_minutes,
            reminder: src.attendance_reminder_after_minutes,
            notice_hour: src.attendance_notice_hour,
            edit_days: src.teacher_attendance_edit_days,
            certificate_percent: src.attendance_certificate_percent,
            meet_percent: src.meet_min_presence_percent,
            description_ar: src.description_ar.clone(),
            description_en: src.description_en.clone(),
            sort_order: src.sort_order,
            surah: src.surah,
            year: target.clone(),
        };
        let out = clone_into(&mut tx, &auth, src, &spec, true).await?;
        drafts += out.drafts;
        made.push(out);
    }
    audit::record(
        &mut tx,
        audit::Who::from(&auth),
        audit::Action::AcademicYearCopied,
        audit::Target::academic_year(target.id, &target.name),
        json!({ "source_year_id": id, "weeks": weeks, "courses": made.len(), "drafts": drafts }),
        None,
    )
    .await?;
    tx.commit().await?;
    tracing::info!(admin = %auth.id, from = %id, to = %target.id, courses = made.len(), "academic year copied");
    let now = Utc::now();
    let mut courses_out = Vec::with_capacity(made.len());
    for out in made {
        let c = load_or_404(&state.db, out.id).await?;
        courses_out.push(CloneResult {
            course: view(&state.db, c, true, now).await?,
            drafts: out.drafts,
            skipped: out.skipped,
            needs_place: out.needs_place,
            institution_changed: out.institution_changed,
        });
    }
    Ok((StatusCode::CREATED, Json(CopyYearResult { year: target, courses: courses_out })))
}

#[derive(Serialize)]
pub struct ArchiveYearResult {
    pub archived: i64,
    pub skipped: i64,
}

/// AF-046 (1.3): `POST /api/admin/academic-years/{id}/archive`: every
/// finished course of the year archived (as `.../courses/{id}/archive`: one
/// `course_archived` audit row each, its Meet rooms retired); the year's
/// other non-archived courses are left as they are and counted in `skipped`.
pub async fn archive_year(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<ArchiveYearResult>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let now = Utc::now();
    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    courses::years::load(&mut *tx, id)
        .await?
        .ok_or_else(|| CodedError::from(StatusCode::NOT_FOUND))?;
    let list: Vec<Course> = sqlx::query_as(&format!(
        "SELECT {COURSE_COLUMNS} FROM courses c WHERE c.academic_year_id = $1 AND c.archived_at IS NULL ORDER BY c.id"
    ))
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    let mut result = ArchiveYearResult { archived: 0, skipped: 0 };
    let mut retired = Vec::new();
    for c in &list {
        if course_state(c, now) != CourseState::Finished {
            result.skipped += 1;
            continue;
        }
        sqlx::query("UPDATE courses SET archived_at = $2, updated_at = NOW() WHERE id = $1")
            .bind(c.id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        audit::record(
            &mut tx,
            audit::Who::from(&auth),
            audit::Action::CourseArchived,
            audit::Target::course(c.id, &c.name_ar),
            json!({ "academic_year_id": id }),
            None,
        )
        .await?;
        retired.extend(crate::google::meet_space::retire_course(&mut tx, c.id).await?);
        result.archived += 1;
    }
    tx.commit().await?;
    crate::google::meet_space::close_all(&state, &retired).await;
    tracing::info!(admin = %auth.id, year = %id, archived = result.archived, "academic year archived");
    Ok(Json(result))
}

#[derive(Deserialize, Default)]
pub struct MergeYearBody {
    pub into_id: Option<Uuid>,
}

#[derive(Serialize)]
pub struct MergeYearResult {
    /// The year kept.
    pub year: courses::years::AcademicYear,
    pub courses_moved: i64,
}

/// AF-046 (1.3): `POST /api/admin/academic-years/{id}/merge {into_id}`:
/// every course of the year moves to `into_id` (their text takes its name)
/// and the year is deleted. Refused while a student holds a seat in both
/// (`409 two_seats_in_year` with `count`); the same year → `400 same_year`;
/// an unknown `into_id` → `400 year_not_found`; AF-049: while
/// `courses.parallel` is off, a merge that would leave the year with two
/// non-archived courses → `409 year_has_course`. One `academic_year_merged`
/// audit row.
pub async fn merge_year(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(b): Json<MergeYearBody>,
) -> Result<Json<MergeYearResult>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let into_id = b.into_id.ok_or_else(|| bad(courses::years::CODE_YEAR_REQUIRED))?;
    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    courses::years::lock(&mut tx).await?;
    let from = courses::years::load(&mut *tx, id)
        .await?
        .ok_or_else(|| CodedError::from(StatusCode::NOT_FOUND))?;
    if into_id == id {
        return Err(bad("same_year"));
    }
    let into = courses::years::load(&mut *tx, into_id).await?.ok_or_else(|| bad("year_not_found"))?;
    let count = courses::years::students_in_both(&mut tx, id, into_id).await?;
    if count > 0 {
        return Err(CodedError::new(StatusCode::CONFLICT, courses::years::CODE_TWO_SEATS_IN_YEAR).with("count", count));
    }
    // AF-049 (D17): one مقرر a year while `courses.parallel` is off.
    courses::one_course::check_merge(&mut tx, id, into_id).await?;
    let moved = sqlx::query(
        "UPDATE courses SET academic_year_id = $2, academic_year = $3, updated_at = NOW() WHERE academic_year_id = $1",
    )
    .bind(id)
    .bind(into_id)
    .bind(&into.name)
    .execute(&mut *tx)
    .await
    .map_err(year_move_error)?
    .rows_affected() as i64;
    sqlx::query("DELETE FROM academic_years WHERE id = $1").bind(id).execute(&mut *tx).await?;
    audit::record(
        &mut tx,
        audit::Who::from(&auth),
        audit::Action::AcademicYearMerged,
        audit::Target::academic_year(into.id, &into.name),
        json!({ "from_id": id, "from_name": from.name, "courses": moved }),
        None,
    )
    .await?;
    tx.commit().await?;
    tracing::info!(admin = %auth.id, from = %id, into = %into_id, moved, "academic years merged");
    Ok(Json(MergeYearResult { year: into, courses_moved: moved }))
}

/// The current course for any signed-in user, with the أميرة's lock.
#[derive(Serialize)]
pub struct CurrentCourse {
    pub course: Option<CourseView>,
    /// True from `registration_opens_at` on: an أميرة no longer adds her own
    /// series (C2).
    pub teacher_add_closed: bool,
}

/// `GET /api/courses/current`.
pub async fn current_course(
    State(state): State<AppState>,
    _auth: AuthenticatedUser,
) -> Result<Json<CurrentCourse>, CodedError> {
    let now = Utc::now();
    let Some(c) = courses::current_course(&state.db, now).await? else {
        return Ok(Json(CurrentCourse { course: None, teacher_add_closed: false }));
    };
    let closed = courses::series_locked_for_teacher(&c, now);
    Ok(Json(CurrentCourse { course: Some(view(&state.db, c, false, now).await?), teacher_add_closed: closed }))
}

/// AF-046: her seat in an open course (`my_seat`).
#[derive(Serialize, sqlx::FromRow)]
pub struct MySeat {
    pub room_id: Uuid,
    pub room_name: String,
    pub status: String,
}

/// AF-046: one course of `GET /api/courses/open`.
#[derive(Serialize)]
pub struct OpenCourse {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: Option<String>,
    /// Migration 099 (phase B2).
    pub description_ar: Option<String>,
    pub description_en: Option<String>,
    /// AF-049: its سورة (1..114, or null) and the آيات of it.
    pub surah: Option<i16>,
    pub ayahs_total: Option<i32>,
    pub academic_year_id: Uuid,
    pub academic_year: String,
    pub state: CourseState,
    pub registration_opens_at: DateTime<Utc>,
    pub registration_closes_at: DateTime<Utc>,
    pub teaching_starts_on: NaiveDate,
    pub teaching_ends_on: NaiveDate,
    pub last_day_to_add: NaiveDate,
    /// From `registration_opens_at` on (C2).
    pub teacher_add_closed: bool,
    /// Confirmed, active series offered to students (not pending or
    /// returned, 1.6).
    pub series_count: i64,
    /// Free seats over those series.
    pub seats_free: i64,
    /// The course zone and the default length of a series (build notes 1.3,
    /// listed for B2 at W2's request; given here already).
    pub timezone: String,
    pub default_duration_minutes: i32,
    /// A student: her seat in this course, or null.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub my_seat: Option<Option<MySeat>>,
    /// A student: her seat in another course of the same year, or null.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year_seat: Option<Option<courses::registration::OtherSeat>>,
    /// Phase R (plan M8a), a student: the name of the latest earlier year in
    /// which she held an approved seat in a course this one was copied from
    /// (`cloned_from_id`, followed back), or null. Information only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earlier_year: Option<Option<String>>,
    /// A teaching account: her active series in this course.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub my_series_count: Option<i64>,
    /// Phase R, a teaching account: a new confirmed series of hers in this
    /// course would be refused `teacher_course_limit` now (always `false` for
    /// a مشرفة, who is not bound). The website hides the add button on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_reached: Option<bool>,
}

/// Phase R (plan M8a): the latest earlier year (not `course`'s) in which the
/// student held an approved seat in a course that `course` was copied from,
/// following `cloned_from_id` back (at most 20 steps).
async fn earlier_year_of(
    conn: &mut PgConnection,
    student_id: Uuid,
    course: &Course,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "WITH RECURSIVE back(id, depth) AS ( \
           SELECT c.cloned_from_id, 1 FROM courses c WHERE c.id = $1 AND c.cloned_from_id IS NOT NULL \
           UNION ALL \
           SELECT c.cloned_from_id, b.depth + 1 FROM courses c JOIN back b ON c.id = b.id \
           WHERE c.cloned_from_id IS NOT NULL AND b.depth < 20) \
         SELECT y.name FROM back b JOIN courses c ON c.id = b.id JOIN academic_years y ON y.id = c.academic_year_id \
         WHERE c.academic_year_id <> $3 AND EXISTS (SELECT 1 FROM enrollments e JOIN rooms r ON r.id = e.room_id \
           WHERE r.course_id = c.id AND e.student_id = $2 AND e.status = 'approved') \
         ORDER BY b.depth LIMIT 1",
    )
    .bind(course.id)
    .bind(student_id)
    .bind(course.academic_year_id)
    .fetch_optional(&mut *conn)
    .await
}

#[derive(Serialize)]
pub struct OpenCourses {
    pub courses: Vec<OpenCourse>,
    pub parallel_courses: bool,
    pub teacher_course_limit: i64,
    pub series_approval: bool,
    pub now: DateTime<Utc>,
}

/// AF-046: `GET /api/courses/open`: the published, not archived, not
/// finished courses in their order, for any signed-in user.
pub async fn open_courses(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<OpenCourses>, CodedError> {
    let now = Utc::now();
    let is_student = auth.can(Permission::RoomJoin);
    let teaching = authz::is_teaching_role(auth.role);
    let mut conn = state.db.acquire().await?;
    let settings = courses::settings::load(&mut conn).await?;
    let mut out = Vec::new();
    for c in courses::open_courses(&mut *conn, now).await? {
        // AF-046 (1.6): only the series offered to students.
        let (series_count, seats_free): (i64, i64) = sqlx::query_as(&format!(
            "SELECT COUNT(*)::bigint, COALESCE(SUM(GREATEST(r.max_students - \
               (SELECT COUNT(*) FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved'), 0)), 0)::bigint \
             FROM rooms r WHERE r.course_id = $1 AND {offered}",
            offered = courses::approval::OFFERED_SQL
        ))
        .bind(c.id)
        .fetch_one(&mut *conn)
        .await?;
        let (my_seat, year_seat) = if is_student {
            let mine: Option<MySeat> = sqlx::query_as(
                "SELECT e.room_id, r.name AS room_name, e.status FROM enrollments e JOIN rooms r ON r.id = e.room_id \
                 WHERE e.student_id = $1 AND r.course_id = $2 AND e.status IN ('pending', 'approved') \
                 ORDER BY e.enrolled_at LIMIT 1",
            )
            .bind(auth.id)
            .bind(c.id)
            .fetch_optional(&mut *conn)
            .await?;
            let other = courses::registration::seat_elsewhere_in_year(&mut conn, auth.id, &c, None).await?;
            (Some(mine), Some(other))
        } else {
            (None, None)
        };
        let earlier_year = if is_student { Some(earlier_year_of(&mut conn, auth.id, &c).await?) } else { None };
        let my_series_count = if teaching {
            Some(
                sqlx::query_scalar::<_, i64>(
                    "SELECT COUNT(*)::bigint FROM rooms WHERE teacher_id = $1 AND course_id = $2 AND is_active",
                )
                .bind(auth.id)
                .bind(c.id)
                .fetch_one(&mut *conn)
                .await?,
            )
        } else {
            None
        };
        let limit_reached = if teaching {
            Some(courses::teaching::limit_refusal(&mut conn, auth.id, &c).await?.is_some())
        } else {
            None
        };
        out.push(OpenCourse {
            id: c.id,
            name_ar: c.name_ar.clone(),
            name_en: c.name_en.clone(),
            description_ar: c.description_ar.clone(),
            description_en: c.description_en.clone(),
            surah: c.surah,
            ayahs_total: courses::surah::ayahs_total(c.surah),
            academic_year_id: c.academic_year_id,
            academic_year: c.academic_year.clone(),
            state: course_state(&c, now),
            registration_opens_at: c.registration_opens_at,
            registration_closes_at: c.registration_closes_at,
            teaching_starts_on: c.teaching_starts_on,
            teaching_ends_on: c.teaching_ends_on,
            last_day_to_add: c.last_day_to_add(),
            teacher_add_closed: courses::series_locked_for_teacher(&c, now),
            series_count,
            seats_free,
            timezone: c.timezone.clone(),
            default_duration_minutes: c.default_duration_minutes,
            my_seat,
            year_seat,
            my_series_count,
            limit_reached,
            earlier_year,
        });
    }
    Ok(Json(OpenCourses {
        courses: out,
        parallel_courses: settings.parallel_courses,
        teacher_course_limit: settings.teacher_course_limit,
        series_approval: settings.series_approval,
        now,
    }))
}

#[derive(Deserialize)]
pub struct YearBody {
    pub name: Option<String>,
}

fn year_exists(id: Uuid) -> CodedError {
    CodedError::new(StatusCode::CONFLICT, courses::years::CODE_YEAR_EXISTS).with("id", id.to_string())
}

/// AF-046: `GET /api/admin/academic-years`: every year with its figures,
/// newest first.
pub async fn list_years(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<Vec<courses::years::YearSummary>>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    Ok(Json(courses::years::list(&state.db).await?))
}

/// AF-046: `POST /api/admin/academic-years {name}` → `201` the year; a name
/// whose key exists → `409 year_exists` with `id`.
pub async fn create_year(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(b): Json<YearBody>,
) -> Result<(StatusCode, Json<courses::years::AcademicYear>), CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let name = text(b.name.as_deref().unwrap_or(""), 1, courses::years::NAME_MAX)?;
    let mut tx = state.db.begin().await?;
    courses::years::lock(&mut tx).await?;
    if let Some(y) = courses::years::find_by_name(&mut *tx, &name).await? {
        return Err(year_exists(y.id));
    }
    let y = courses::years::insert(&mut tx, &name, Some(auth.id)).await?;
    tx.commit().await?;
    tracing::info!(admin = %auth.id, year = %y.id, "academic year created");
    Ok((StatusCode::CREATED, Json(y)))
}

/// AF-046: `PUT /api/admin/academic-years/{id} {name}`: rename; every
/// course of the year takes the new name as its text. A key of another year
/// → `409 year_exists`.
pub async fn rename_year(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(b): Json<YearBody>,
) -> Result<Json<courses::years::AcademicYear>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let name = text(b.name.as_deref().unwrap_or(""), 1, courses::years::NAME_MAX)?;
    let mut tx = state.db.begin().await?;
    // The courses' lock too: a course write reads the year's name.
    lock_courses(&mut tx).await?;
    courses::years::lock(&mut tx).await?;
    if let Some(other) = courses::years::find_by_name(&mut *tx, &name).await? {
        if other.id != id {
            return Err(year_exists(other.id));
        }
    }
    let y = courses::years::rename(&mut tx, id, &name)
        .await?
        .ok_or_else(|| CodedError::from(StatusCode::NOT_FOUND))?;
    tx.commit().await?;
    tracing::info!(admin = %auth.id, year = %id, "academic year renamed");
    Ok(Json(y))
}

/// One row of the progress screen.
#[derive(Serialize, sqlx::FromRow)]
pub struct TeacherProgress {
    pub teacher_id: Uuid,
    pub name: String,
    pub email: String,
    pub role: String,
    pub institution_code: Option<String>,
    pub institution_name: Option<String>,
    pub supervisor_id: Option<Uuid>,
    pub supervisor_name: Option<String>,
    pub invited_first_at: Option<DateTime<Utc>>,
    pub invited_last_at: Option<DateTime<Utc>>,
    pub invite_count: i32,
    pub confirmed_series: i64,
    pub draft_series: i64,
}

/// `GET /api/admin/courses/{id}/teachers`: every أميرة (and every supervisor
/// with a series here), invited when, confirmed and draft series.
pub async fn course_teachers(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<TeacherProgress>>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    load_or_404(&state.db, id).await?;
    let rows: Vec<TeacherProgress> = sqlx::query_as(
        "SELECT u.id AS teacher_id, u.name, u.email, u.role::text AS role, u.university_code AS institution_code, \
         i.name_ar AS institution_name, ts.supervisor_id, sv.name AS supervisor_name, \
         ci.first_sent_at AS invited_first_at, ci.last_sent_at AS invited_last_at, \
         COALESCE(ci.sent_count, 0) AS invite_count, \
         (SELECT COUNT(*) FROM rooms r WHERE r.teacher_id = u.id AND r.course_id = $1 AND r.series_state = 'confirmed') \
            AS confirmed_series, \
         (SELECT COUNT(*) FROM rooms r WHERE r.teacher_id = u.id AND r.course_id = $1 AND r.series_state = 'draft') \
            AS draft_series \
         FROM users u \
         LEFT JOIN institutions i ON i.code = u.university_code \
         LEFT JOIN teacher_supervision ts ON ts.teacher_id = u.id \
         LEFT JOIN users sv ON sv.id = ts.supervisor_id \
         LEFT JOIN course_invitations ci ON ci.course_id = $1 AND ci.teacher_id = u.id \
         WHERE u.role = 'teacher' OR EXISTS (SELECT 1 FROM rooms r WHERE r.teacher_id = u.id AND r.course_id = $1) \
         ORDER BY u.name",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize, Default)]
pub struct InviteBody {
    /// The chosen أميرات; absent or empty: every أميرة (role teacher).
    #[serde(default)]
    pub teacher_ids: Option<Vec<Uuid>>,
    /// The re-send: only those with no confirmed series in this course.
    #[serde(default)]
    pub only_without_series: bool,
}

#[derive(Serialize, Default)]
pub struct InviteResult {
    /// E-mails queued.
    pub sent: usize,
    /// Skipped: invited less than an hour ago.
    pub skipped_recent: usize,
    /// Skipped by the re-send: she already has a confirmed series.
    pub skipped_has_series: usize,
}

/// `POST /api/admin/courses/{id}/invitations`: one launch e-mail per chosen
/// أميرة (D21). A send is claimed by one upsert per أميرة that succeeds only
/// when her last one is at least an hour old, in the same transaction as the
/// e-mail, so a double click or two admins never mail twice.
pub async fn send_invitations(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(b): Json<InviteBody>,
) -> Result<Json<InviteResult>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let now = Utc::now();
    let c = load_or_404(&state.db, id).await?;
    match course_state(&c, now) {
        CourseState::Draft => return Err(CodedError::new(StatusCode::CONFLICT, "course_not_published")),
        CourseState::Finished | CourseState::Archived => {
            return Err(CodedError::new(StatusCode::CONFLICT, courses::CODE_COURSE_READ_ONLY))
        }
        CourseState::Preparing | CourseState::Registration | CourseState::Running => {}
    }
    let chosen: Vec<Uuid> = b.teacher_ids.clone().unwrap_or_default();
    let mut recipients: Vec<(Uuid, i64)> = if chosen.is_empty() {
        sqlx::query_as(
            "SELECT u.id, (SELECT COUNT(*) FROM rooms r WHERE r.teacher_id = u.id AND r.course_id = $1 \
             AND r.series_state = 'confirmed') FROM users u WHERE u.role = 'teacher' ORDER BY u.id",
        )
        .bind(id)
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as(&format!(
            "SELECT u.id, (SELECT COUNT(*) FROM rooms r WHERE r.teacher_id = u.id AND r.course_id = $1 \
             AND r.series_state = 'confirmed') FROM users u WHERE u.id = ANY($2) AND u.role IN {} ORDER BY u.id",
            authz::TEACHING_ROLES_SQL
        ))
        .bind(id)
        .bind(&chosen)
        .fetch_all(&state.db)
        .await?
    };
    let mut result = InviteResult::default();
    if b.only_without_series {
        let before = recipients.len();
        recipients.retain(|(_, confirmed)| *confirmed == 0);
        result.skipped_has_series = before - recipients.len();
    }
    let mut tx = state.db.begin().await?;
    for (teacher_id, _) in recipients {
        let claimed: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO course_invitations (course_id, teacher_id, first_sent_at, last_sent_at, sent_count, last_sent_by) \
             VALUES ($1, $2, $3, $3, 1, $4) \
             ON CONFLICT (course_id, teacher_id) DO UPDATE SET last_sent_at = EXCLUDED.last_sent_at, \
               sent_count = course_invitations.sent_count + 1, last_sent_by = EXCLUDED.last_sent_by \
             WHERE course_invitations.last_sent_at <= EXCLUDED.last_sent_at - interval '1 hour' \
             RETURNING teacher_id",
        )
        .bind(id)
        .bind(teacher_id)
        .bind(now)
        .bind(auth.id)
        .fetch_optional(&mut *tx)
        .await?;
        if claimed.is_some() {
            courses::emails::enqueue_launch(&mut tx, &state.config, &c, teacher_id).await?;
            result.sent += 1;
        } else {
            result.skipped_recent += 1;
        }
    }
    tx.commit().await?;
    tracing::info!(admin = %auth.id, course = %id, sent = result.sent, "course launch e-mails");
    Ok(Json(result))
}

#[derive(Deserialize)]
pub struct ScheduleChangeBody {
    pub teaching_starts_on: NaiveDate,
    pub teaching_ends_on: NaiveDate,
    #[serde(default)]
    pub breaks: Vec<BreakBody>,
}

#[derive(Serialize)]
pub struct SeriesChange {
    pub room_id: Uuid,
    pub name: String,
    pub teacher_name: String,
    #[serde(flatten)]
    pub counts: SyncCounts,
}

#[derive(Serialize)]
pub struct ScheduleChangeResult {
    #[serde(flatten)]
    pub totals: SyncCounts,
    pub series: Vec<SeriesChange>,
    /// True when written (`apply`).
    pub applied: bool,
}

/// Validates the new calendar and runs the sync on every confirmed series of
/// the course, in `tx`; writes only when `apply`.
async fn schedule_change(
    state: &AppState,
    auth: &AuthenticatedUser,
    id: Uuid,
    b: &ScheduleChangeBody,
    apply: bool,
) -> Result<ScheduleChangeResult, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let now = Utc::now();
    let breaks_input = break_ranges(&b.breaks)?;
    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    let c = courses::load(&mut *tx, id).await?.ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    if courses::read_only(&c, now) {
        return Err(CodedError::new(StatusCode::CONFLICT, courses::CODE_COURSE_READ_ONLY));
    }
    let mut dates = dates_of(&c);
    dates.teaching_starts_on = b.teaching_starts_on;
    dates.teaching_ends_on = b.teaching_ends_on;
    courses::validate_dates(&dates).map_err(bad)?;
    check_overlap(&mut tx, Some(id), &dates).await?;
    let mut new_course = c.clone();
    new_course.teaching_starts_on = b.teaching_starts_on;
    new_course.teaching_ends_on = b.teaching_ends_on;
    // Fix pass 2 (finding 1): the stored حلقات are read in the calendar they
    // were placed under (the dates and breaks before this change).
    let old_breaks = courses::breaks(&mut *tx, id).await?;

    let series: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT r.id, r.name, u.name FROM rooms r JOIN users u ON u.id = r.teacher_id \
         WHERE r.course_id = $1 AND r.series_state = 'confirmed' ORDER BY r.id FOR UPDATE OF r",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    let mut totals = SyncCounts::default();
    let mut out = Vec::new();
    for (room_id, name, teacher_name) in series {
        let Some(facts) = courses::series_of_room_locked(&mut tx, room_id).await? else { continue };
        let Some(slot) = facts.slot else { continue };
        let before = courses::series::Before { course: &c, breaks: &old_breaks, slot };
        let counts = if apply {
            let counts = courses::series::sync_sessions(
                &mut tx,
                room_id,
                &new_course,
                &breaks_input,
                slot,
                before,
                now,
                false,
            )
            .await?;
            // Fix pass 1 (finding 10): weeks added or cancelled: one summary
            // to each of its students.
            if counts.added + counts.cancelled > 0 {
                courses::emails::enqueue_series_retimed(
                    &mut tx,
                    &state.config,
                    room_id,
                    courses::emails::Retimed::Weeks { added: counts.added, cancelled: counts.cancelled },
                    now,
                )
                .await?;
            }
            counts
        } else {
            courses::series::plan(&mut tx, room_id, &new_course, &breaks_input, slot, before, now, false).await?.1
        };
        totals.add(counts);
        if counts != SyncCounts::default() {
            out.push(SeriesChange { room_id, name, teacher_name, counts });
        }
    }
    if apply {
        sqlx::query("UPDATE courses SET teaching_starts_on = $2, teaching_ends_on = $3, updated_at = NOW() WHERE id = $1")
            .bind(id)
            .bind(b.teaching_starts_on)
            .bind(b.teaching_ends_on)
            .execute(&mut *tx)
            .await?;
        replace_breaks(&mut tx, id, &b.breaks).await?;
        tx.commit().await?;
        tracing::info!(admin = %auth.id, course = %id, added = totals.added, cancelled = totals.cancelled, "course dates changed");
    } else {
        tx.rollback().await?;
    }
    Ok(ScheduleChangeResult { totals, series: out, applied: apply })
}

/// `POST /api/admin/courses/{id}/schedule-change/preview`: what a change of
/// the teaching dates or breaks would do to the future حلقات. Writes nothing.
pub async fn preview_schedule_change(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ScheduleChangeBody>,
) -> Result<Json<ScheduleChangeResult>, CodedError> {
    Ok(Json(schedule_change(&state, &auth, id, &b, false).await?))
}

/// `POST /api/admin/courses/{id}/schedule-change/apply`: saves the dates and
/// breaks and adds or cancels the future حلقات of every confirmed series
/// (renumbering the kept ones). Past حلقات never change. Applying the same
/// change twice does nothing the second time.
pub async fn apply_schedule_change(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ScheduleChangeBody>,
) -> Result<Json<ScheduleChangeResult>, CodedError> {
    Ok(Json(schedule_change(&state, &auth, id, &b, true).await?))
}
