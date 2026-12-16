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
//! Errors: `{"error": code, "code": code}`. Codes: `course_overlap` (409),
//! `course_read_only` (409), `registration_order`, `teaching_order`,
//! `registration_after_teaching`, `break_order`, `invalid_name`,
//! `invalid_value`, `use_schedule_change` (400), `course_not_published`,
//! `course_not_empty`, `course_has_series` (409).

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
}

#[derive(Serialize)]
pub struct CourseView {
    #[serde(flatten)]
    pub course: Course,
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

async fn totals(db: &sqlx::PgPool, course_id: Uuid, now: DateTime<Utc>) -> Result<CourseTotals, sqlx::Error> {
    let mut t: CourseTotals = sqlx::query_as(&format!(
        "SELECT \
           (SELECT COUNT(*) FROM users u WHERE u.role = 'teacher' \
              OR EXISTS (SELECT 1 FROM rooms r WHERE r.teacher_id = u.id AND r.course_id = $1))::bigint AS teachers_total, \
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
              WHERE r.course_id = $1 AND q.status <> 'withdrawn')::bigint AS requests_total",
        open = crate::attendance::open_where("$2")
    ))
    .bind(course_id)
    .bind(now)
    .fetch_one(db)
    .await?;
    t.attendance_percent = attendance_percent(t.attendance_attended, t.attendance_counted);
    Ok(t)
}

/// Whole percent, rounded half up; `None` with nothing counted.
fn attendance_percent(attended: i64, counted: i64) -> Option<i64> {
    (counted > 0).then(|| (attended * 100 + counted / 2) / counted)
}

async fn view(db: &sqlx::PgPool, course: Course, with_totals: bool, now: DateTime<Utc>) -> Result<CourseView, CodedError> {
    let breaks = load_breaks(db, course.id).await?;
    let totals = if with_totals { Some(totals(db, course.id, now).await?) } else { None };
    Ok(CourseView {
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
    let name_ar = text(b.name_ar.as_deref().unwrap_or(""), 2, 120)?;
    let name_en = match b.name_en.clone().flatten() {
        Some(n) if !n.trim().is_empty() => Some(text(&n, 2, 120)?),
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

    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    // AF-046: the year by id, else the text matched by key.
    let year = required_year(&mut tx, &b, auth.id).await?;
    check_overlap(&mut tx, None, &dates).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, name_en, academic_year, timezone, registration_opens_at, \
         registration_closes_at, teaching_starts_on, teaching_ends_on, default_capacity, default_duration_minutes, \
         late_after_minutes, attendance_reminder_after_minutes, attendance_notice_hour, \
         teacher_attendance_edit_days, attendance_certificate_percent, created_by, meet_min_presence_percent, \
         academic_year_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, COALESCE($9, 15), COALESCE($10, 60), COALESCE($11, 10), \
         COALESCE($12, 60), COALESCE($13, 8), COALESCE($14, 7), COALESCE($15, 75), $16, COALESCE($17, 50), $18) \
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
    let now = Utc::now();
    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    let c = courses::load(&mut *tx, id).await?.ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    if courses::read_only(&c, now) {
        return Err(CodedError::new(StatusCode::CONFLICT, courses::CODE_COURSE_READ_ONLY));
    }
    let name_ar = match &b.name_ar {
        Some(n) => text(n, 2, 120)?,
        None => c.name_ar.clone(),
    };
    let name_en = match &b.name_en {
        None => c.name_en.clone(),
        Some(None) => None,
        Some(Some(n)) if n.trim().is_empty() => None,
        Some(Some(n)) => Some(text(n, 2, 120)?),
    };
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
         academic_year_id = $16, updated_at = NOW() WHERE id = $1",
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
    .execute(&mut *tx)
    .await
    .map_err(year_move_error)?;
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

/// `POST /api/admin/courses/{id}/clone` → `201`: next year's مقرر (D1, 4.1),
/// a draft (unpublished) with `cloned_from_id`, from the dates and names in
/// the body; numbers not given are taken from the source, breaks are not
/// copied (they belong to a year). Every confirmed, active series of the
/// source becomes a **draft** for the same أميرة: weekday, time, duration,
/// mode, place; her institution of now (fix pass 2, finding 8: listed in
/// `institution_changed` when it is not last year's); capacity from the new
/// course's default; no students, حلقات, titles, requests or attendance. An
/// أميرة who no longer teaches (role changed) is skipped and listed.
pub async fn clone_course(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(source_id): Path<Uuid>,
    Json(b): Json<CourseBody>,
) -> Result<(StatusCode, Json<CloneResult>), CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let src = load_or_404(&state.db, source_id).await?;
    let name_ar = text(b.name_ar.as_deref().unwrap_or(""), 2, 120)?;
    let name_en = match b.name_en.clone() {
        None => src.name_en.clone(),
        Some(Some(n)) if !n.trim().is_empty() => Some(text(&n, 2, 120)?),
        Some(_) => None,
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
    let capacity = b.default_capacity.unwrap_or(src.default_capacity);

    let mut tx = state.db.begin().await?;
    lock_courses(&mut tx).await?;
    // AF-046: the year by id, else the text matched by key.
    let year = required_year(&mut tx, &b, auth.id).await?;
    check_overlap(&mut tx, None, &dates).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, name_en, academic_year, timezone, registration_opens_at, \
         registration_closes_at, teaching_starts_on, teaching_ends_on, default_capacity, default_duration_minutes, \
         late_after_minutes, attendance_reminder_after_minutes, attendance_notice_hour, \
         teacher_attendance_edit_days, attendance_certificate_percent, cloned_from_id, created_by, \
         meet_min_presence_percent, academic_year_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19) RETURNING id",
    )
    .bind(&name_ar)
    .bind(&name_en)
    .bind(&year.name)
    .bind(&timezone)
    .bind(opens)
    .bind(closes)
    .bind(starts_on)
    .bind(ends_on)
    .bind(capacity)
    .bind(b.default_duration_minutes.unwrap_or(src.default_duration_minutes))
    .bind(b.late_after_minutes.unwrap_or(src.late_after_minutes))
    .bind(b.attendance_reminder_after_minutes.unwrap_or(src.attendance_reminder_after_minutes))
    .bind(b.attendance_notice_hour.unwrap_or(src.attendance_notice_hour))
    .bind(b.teacher_attendance_edit_days.unwrap_or(src.teacher_attendance_edit_days))
    .bind(b.attendance_certificate_percent.unwrap_or(src.attendance_certificate_percent))
    .bind(source_id)
    .bind(auth.id)
    .bind(b.meet_min_presence_percent.unwrap_or(src.meet_min_presence_percent))
    .bind(year.id)
    .fetch_one(&mut *tx)
    .await?;
    replace_breaks(&mut tx, id, &breaks).await?;

    let series: Vec<SourceSeries> = sqlx::query_as(&format!(
        "SELECT r.id, r.name, r.teacher_id, u.name AS teacher_name, (u.role IN {teaching}) AS teaching, \
         u.university_code AS teacher_institution, r.series_weekday, r.series_start_minute, \
         r.series_duration_minutes, r.delivery_mode, r.institution_code, r.place_id, \
         p.enabled AS place_enabled, p.institution_code AS place_institution \
         FROM rooms r JOIN users u ON u.id = r.teacher_id LEFT JOIN places p ON p.id = r.place_id \
         WHERE r.course_id = $1 AND r.series_state = 'confirmed' AND r.is_active \
         ORDER BY u.name, r.series_weekday, r.series_start_minute, r.id",
        teaching = authz::TEACHING_ROLES_SQL
    ))
    .bind(source_id)
    .fetch_all(&mut *tx)
    .await?;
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
        let name = if s.name == courses::default_series_name(&src.name_ar, slot) {
            courses::default_series_name(&name_ar, slot)
        } else {
            s.name.clone()
        };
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
        .bind(capacity)
        .bind(&timezone)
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
        &mut tx,
        audit::Who::from(&auth),
        audit::Action::CourseCloned,
        audit::Target::course(id, &name_ar),
        json!({ "source_id": source_id, "drafts": drafts, "skipped": skipped.len() }),
        None,
    )
    .await?;
    tx.commit().await?;
    tracing::info!(admin = %auth.id, source = %source_id, course = %id, drafts, "course cloned");
    let c = load_or_404(&state.db, id).await?;
    let course = view(&state.db, c, true, Utc::now()).await?;
    Ok((StatusCode::CREATED, Json(CloneResult { course, drafts, skipped, needs_place, institution_changed })))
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
    /// Phase B2 (migration 099) fills these; null until then.
    pub description_ar: Option<String>,
    pub description_en: Option<String>,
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
    /// Confirmed, active series offered to students.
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
    /// A teaching account: her active series in this course.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub my_series_count: Option<i64>,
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
        let (series_count, seats_free): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*)::bigint, COALESCE(SUM(GREATEST(r.max_students - \
               (SELECT COUNT(*) FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved'), 0)), 0)::bigint \
             FROM rooms r WHERE r.course_id = $1 AND r.series_state = 'confirmed' AND r.is_active",
        )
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
        out.push(OpenCourse {
            id: c.id,
            name_ar: c.name_ar.clone(),
            name_en: c.name_en.clone(),
            description_ar: None,
            description_en: None,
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
