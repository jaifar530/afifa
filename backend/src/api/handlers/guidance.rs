// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-050 (plan `plans/AF-050-first-access-guidance.md` 4.2): `GET
//! /api/me/guidance`, the facts the website turns into the «ابدئي من هنا»
//! card and the menu's greyed entries. Facts only (counts, dates, booleans),
//! never screen states (D1); nothing is stored (D3).
//!
//! Any signed-in user. Every group is read in one statement of scalar
//! sub-selects, as `whats_new` and `room_stats` do. Two kinds of count:
//! - **year counts** look only at series of the open مقررات
//!   ([`courses::open_courses`], bound as one `uuid[]`): a free حلقة never
//!   counts there (D12) and they start again with a new year;
//! - **all-time counts** look at every active series in her reach, free ones
//!   too, any year (the `ever_*` flags ignore `is_active`, D21).
//!
//! Who gets which group: `student` the role student; `teaching` the teaching
//! roles ([`authz::is_teaching_role`]), over the series she teaches herself;
//! `scope` the holders of `supervision_view` (a مشرفة: her own series and her
//! أميرات's, [`authz::supervisor_scope_sql`]; staff and admin: everything);
//! `platform` the holders of `courses_manage`. A group she does not get is
//! `null`. A failing count fails the request (500).

use axum::{extract::State, http::StatusCode, Json};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::{self, Permission, Role};
use crate::courses::{self, course_state, Course, CourseState};
use crate::help_videos::{self as hv, MediaDir};

/// The answer (plan 4.2). Keys are the contract with the website.
#[derive(Debug, Serialize)]
pub struct Guidance {
    pub now: DateTime<Utc>,
    /// Published, not archived, not finished مقررات.
    pub open_courses: i64,
    /// `courses.series_approval`.
    pub series_approval: bool,
    /// What `GET /api/help/videos` would list for her (a row whose file is
    /// missing is not counted).
    pub help_videos: i64,
    /// The open مقرر in focus, or null.
    pub course: Option<GuidanceCourse>,
    pub student: Option<StudentFacts>,
    pub teaching: Option<TeachingFacts>,
    /// AF-065 phase 2: the مقرر the `teaching` steps speak about, when it is
    /// not `course`: a مشرفة المنصة keeps the staff focus there, and her own
    /// groups may be in another open مقرر. Null for everyone else, and
    /// while she has no active group in an open one.
    pub teaching_course: Option<GuidanceCourse>,
    pub scope: Option<ScopeFacts>,
    pub platform: Option<PlatformFacts>,
}

/// The مقرر in focus: fields `GET /api/courses/open` already gives every
/// signed-in user.
#[derive(Debug, Serialize)]
pub struct GuidanceCourse {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: Option<String>,
    pub academic_year_id: Uuid,
    pub academic_year: String,
    pub state: CourseState,
    pub registration_opens_at: DateTime<Utc>,
    pub registration_closes_at: DateTime<Utc>,
    pub teaching_starts_on: NaiveDate,
    /// The أميرة's last day to add a series herself ([`Course::last_day_to_add`]).
    pub last_day_to_add: NaiveDate,
}

impl GuidanceCourse {
    fn of(c: &Course, now: DateTime<Utc>) -> Self {
        GuidanceCourse {
            id: c.id,
            name_ar: c.name_ar.clone(),
            name_en: c.name_en.clone(),
            academic_year_id: c.academic_year_id,
            academic_year: c.academic_year.clone(),
            state: course_state(c, now),
            registration_opens_at: c.registration_opens_at,
            registration_closes_at: c.registration_closes_at,
            teaching_starts_on: c.teaching_starts_on,
            last_day_to_add: c.last_day_to_add(),
        }
    }
}

/// Her seat in an open مقرر (an approved one first).
#[derive(Debug, Serialize)]
pub struct Seat {
    pub status: String,
    pub room_id: Uuid,
    pub room_name: String,
    pub course_id: Uuid,
}

#[derive(Debug, Serialize)]
pub struct StudentFacts {
    pub seat: Option<Seat>,
    pub ever_seated: bool,
    pub attended: i64,
    pub rooms: i64,
    pub recitations: i64,
    pub certificates: i64,
}

#[derive(Debug, Serialize)]
pub struct TeachingFacts {
    pub series_confirmed: i64,
    pub series_draft: i64,
    pub series_pending: i64,
    pub series_returned: i64,
    pub series_offered: i64,
    pub course_students: i64,
    pub course_sessions_held: i64,
    pub ever_series: bool,
    pub rooms: i64,
    pub students: i64,
    pub sessions: i64,
    pub sessions_upcoming: i64,
    pub recitations: i64,
    pub change_requests: i64,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct ScopeFacts {
    pub teachers_with_series: i64,
    pub series_offered: i64,
    pub series_pending: i64,
    pub course_sessions_held: i64,
    pub ever_series: bool,
    pub teachers: i64,
    /// AF-065 phase 2: the أميرات assigned to her, whatever her role (for a
    /// مشرفة الأميرات the same as `teachers`; 0 for the admin). Her «أميراتي».
    pub assigned_teachers: i64,
    pub rooms: i64,
    pub students: i64,
    pub sessions: i64,
    pub sessions_held: i64,
    pub recitations: i64,
    pub change_requests: i64,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct PlatformFacts {
    pub courses_draft: i64,
    pub draft_course_id: Option<Uuid>,
    pub teachers: i64,
    pub supervisors: i64,
    pub students: i64,
    pub teachers_unassigned: i64,
    pub certificate_templates: i64,
}

/// A حلقة counts as held once its time is over and it was not cancelled, as
/// `GET /api/attendance/open` lists it: a حلقة in person, on Meet or never
/// started in Afifa keeps the status `scheduled`, so `completed` alone would
/// never tick «أقيمي حلقتكِ الأولى» for her. `$3` is the request's instant.
/// The step counts (`course_sessions_held`) also leave out a حلقة the أميرة
/// marked as not held (`not_held_reason`); `sessions_held` keeps it, since the
/// attendance page still lists it.
const HELD_SQL: &str =
    "s.status <> 'cancelled' AND s.scheduled_at + make_interval(mins => s.duration_minutes) <= $3";

fn failed(e: sqlx::Error) -> StatusCode {
    tracing::error!(error = %e, "guidance facts query failed");
    StatusCode::INTERNAL_SERVER_ERROR
}

/// `GET /api/me/guidance`.
pub async fn my_guidance(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<Guidance>, StatusCode> {
    let now = Utc::now();
    let mut conn = state.db.acquire().await.map_err(failed)?;
    let series_approval = courses::settings::series_approval(&mut *conn).await.map_err(failed)?;
    let open = courses::open_courses(&mut *conn, now).await.map_err(failed)?;
    let open_ids: Vec<Uuid> = open.iter().map(|c| c.id).collect();

    let (student, seat_course) = student_facts(&mut conn, &auth, &open_ids).await?;
    let (teaching, series_course) = teaching_facts(&mut conn, &auth, &open_ids, now).await?;
    let scope = scope_facts(&mut conn, &auth, &open_ids, now).await?;
    let platform = platform_facts(&mut conn, &auth).await?;
    drop(conn);

    // The مقرر in focus (4.2): a student's seat, else the first open one in
    // registration; a teaching role's series, else the first in preparing;
    // anyone else the first open one (`courses::current_course`). AF-065
    // phase 1: a مشرفة المنصة who teaches keeps the staff focus, so her
    // «ابدئي من هنا» card does not change (the platform facts are hers).
    let focus = if student.is_some() {
        focus_course(&open, now, seat_course, Some(CourseState::Registration))
    } else if teaching.is_some() && platform.is_none() {
        focus_course(&open, now, series_course, Some(CourseState::Preparing))
    } else {
        focus_course(&open, now, None, None)
    };

    let teaching_course = match (&platform, series_course) {
        (Some(_), Some(id)) => open.iter().find(|c| c.id == id),
        _ => None,
    };

    let help_videos = hv::list_for_rank(
        &state.db,
        &MediaDir::from_config(&state.config),
        authz::help_video_rank(auth.role),
        None,
        false,
    )
    .await
    .map_err(failed)?
    .len() as i64;

    Ok(Json(Guidance {
        now,
        open_courses: open.len() as i64,
        series_approval,
        help_videos,
        course: focus.map(|c| GuidanceCourse::of(c, now)),
        student,
        teaching,
        teaching_course: teaching_course.map(|c| GuidanceCourse::of(c, now)),
        scope,
        platform,
    }))
}

/// `preferred` when it is open, else the first open one in `state`, else
/// the first open one. `open` is in [`courses::OPEN_ORDER`].
fn focus_course(
    open: &[Course],
    now: DateTime<Utc>,
    preferred: Option<Uuid>,
    state: Option<CourseState>,
) -> Option<&Course> {
    preferred
        .and_then(|id| open.iter().find(|c| c.id == id))
        .or_else(|| state.and_then(|s| open.iter().find(|c| course_state(c, now) == s)))
        .or_else(|| open.first())
}

#[derive(sqlx::FromRow)]
struct StudentRow {
    seat_status: Option<String>,
    seat_room_id: Option<Uuid>,
    seat_room_name: Option<String>,
    seat_course_id: Option<Uuid>,
    ever_seated: bool,
    attended: i64,
    rooms: i64,
    recitations: i64,
    certificates: i64,
}

/// The role student: her own rows only (`student_id = $1`). Returns the
/// group and the مقرر of her seat.
async fn student_facts(
    conn: &mut PgConnection,
    auth: &AuthenticatedUser,
    open_ids: &[Uuid],
) -> Result<(Option<StudentFacts>, Option<Uuid>), StatusCode> {
    match auth.role {
        Role::Student => {}
        Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Teacher => return Ok((None, None)),
    }
    let row: StudentRow = sqlx::query_as(&format!(
        "SELECT seat.status AS seat_status, seat.room_id AS seat_room_id, seat.room_name AS seat_room_name, \
                seat.course_id AS seat_course_id, \
            EXISTS (SELECT 1 FROM enrollments e JOIN rooms r ON r.id = e.room_id \
                    WHERE e.student_id = $1 AND e.status = 'approved' AND r.course_id IS NOT NULL) AS ever_seated, \
            (SELECT COUNT(*) FROM session_attendance sa JOIN sessions s ON s.id = sa.session_id \
                JOIN rooms r ON r.id = s.room_id \
             WHERE sa.student_id = $1 AND sa.attended AND r.course_id = ANY($2)) AS attended, \
            (SELECT COUNT(*) FROM enrollments e JOIN rooms r ON r.id = e.room_id \
             WHERE e.student_id = $1 AND e.status = 'approved' AND r.is_active) AS rooms, \
            (SELECT COUNT(*) FROM recitations rc WHERE rc.student_id = $1) AS recitations, \
            (SELECT COUNT(*) FROM certificates c WHERE c.student_id = $1 AND {visible}) AS certificates \
         FROM (SELECT 1) AS one \
         LEFT JOIN LATERAL ( \
            SELECT e.status, e.room_id, r.name AS room_name, r.course_id \
            FROM enrollments e JOIN rooms r ON r.id = e.room_id \
            WHERE e.student_id = $1 AND r.course_id = ANY($2) AND e.status IN ('pending', 'approved') \
            ORDER BY (e.status = 'approved') DESC, array_position($2, r.course_id), e.enrolled_at \
            LIMIT 1) AS seat ON TRUE",
        visible = authz::CERTIFICATE_VISIBLE_SQL,
    ))
    .bind(auth.id)
    .bind(open_ids)
    .fetch_one(&mut *conn)
    .await
    .map_err(failed)?;
    let seat = match (row.seat_status, row.seat_room_id, row.seat_room_name, row.seat_course_id) {
        (Some(status), Some(room_id), Some(room_name), Some(course_id)) => Some(Seat {
            status,
            room_id,
            room_name,
            course_id,
        }),
        _ => None,
    };
    let course = seat.as_ref().map(|s| s.course_id);
    Ok((
        Some(StudentFacts {
            seat,
            ever_seated: row.ever_seated,
            attended: row.attended,
            rooms: row.rooms,
            recitations: row.recitations,
            certificates: row.certificates,
        }),
        course,
    ))
}

#[derive(sqlx::FromRow)]
struct TeachingRow {
    series_confirmed: i64,
    series_draft: i64,
    series_pending: i64,
    series_returned: i64,
    series_offered: i64,
    course_students: i64,
    course_sessions_held: i64,
    ever_series: bool,
    rooms: i64,
    students: i64,
    sessions: i64,
    sessions_upcoming: i64,
    recitations: i64,
    change_requests: i64,
    focus_course_id: Option<Uuid>,
}

/// The teaching roles, over the series she teaches herself
/// (`r.teacher_id = $1`; a مشرفة's أميرات are in `scope`, not here). Returns
/// the group and the first open مقرر where she has an active series.
async fn teaching_facts(
    conn: &mut PgConnection,
    auth: &AuthenticatedUser,
    open_ids: &[Uuid],
    now: DateTime<Utc>,
) -> Result<(Option<TeachingFacts>, Option<Uuid>), StatusCode> {
    if !authz::is_teaching_role(auth.role) {
        return Ok((None, None));
    }
    let row: TeachingRow = sqlx::query_as(&format!(
        "SELECT \
            (SELECT COUNT(*) FROM rooms r WHERE r.teacher_id = $1 AND r.course_id = ANY($2) AND r.is_active \
               AND r.series_state = 'confirmed') AS series_confirmed, \
            (SELECT COUNT(*) FROM rooms r WHERE r.teacher_id = $1 AND r.course_id = ANY($2) AND r.is_active \
               AND r.series_state = 'draft') AS series_draft, \
            (SELECT COUNT(*) FROM rooms r WHERE r.teacher_id = $1 AND r.course_id = ANY($2) AND r.is_active \
               AND r.series_approval = 'pending') AS series_pending, \
            (SELECT COUNT(*) FROM rooms r WHERE r.teacher_id = $1 AND r.course_id = ANY($2) AND r.is_active \
               AND r.series_approval = 'returned') AS series_returned, \
            (SELECT COUNT(*) FROM rooms r WHERE r.teacher_id = $1 AND r.course_id = ANY($2) \
               AND {offered}) AS series_offered, \
            (SELECT COUNT(*) FROM enrollments e JOIN rooms r ON r.id = e.room_id \
             WHERE r.teacher_id = $1 AND r.course_id = ANY($2) AND e.status = 'approved') AS course_students, \
            (SELECT COUNT(*) FROM sessions s JOIN rooms r ON r.id = s.room_id \
             WHERE r.teacher_id = $1 AND r.course_id = ANY($2) AND {held} AND s.not_held_reason IS NULL) \
               AS course_sessions_held, \
            EXISTS (SELECT 1 FROM rooms r WHERE r.teacher_id = $1 AND r.course_id IS NOT NULL \
                    AND r.series_state = 'confirmed') AS ever_series, \
            (SELECT COUNT(*) FROM rooms r WHERE r.teacher_id = $1 AND r.is_active) AS rooms, \
            (SELECT COUNT(DISTINCT e.student_id) FROM enrollments e JOIN rooms r ON r.id = e.room_id \
             WHERE r.teacher_id = $1 AND r.is_active AND e.status = 'approved') AS students, \
            (SELECT COUNT(*) FROM sessions s JOIN rooms r ON r.id = s.room_id \
             WHERE r.teacher_id = $1 AND r.is_active AND s.status <> 'cancelled') AS sessions, \
            (SELECT COUNT(*) FROM sessions s JOIN rooms r ON r.id = s.room_id \
             WHERE r.teacher_id = $1 AND r.is_active AND s.status = 'scheduled' AND s.scheduled_at > $3) \
               AS sessions_upcoming, \
            (SELECT COUNT(*) FROM recitations rc WHERE rc.teacher_id = $1) AS recitations, \
            (SELECT COUNT(*) FROM session_change_requests q WHERE q.requested_by = $1) AS change_requests, \
            (SELECT r.course_id FROM rooms r WHERE r.teacher_id = $1 AND r.is_active AND r.course_id = ANY($2) \
             ORDER BY array_position($2, r.course_id) LIMIT 1) AS focus_course_id",
        offered = courses::approval::OFFERED_SQL,
        held = HELD_SQL,
    ))
    .bind(auth.id)
    .bind(open_ids)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
    .map_err(failed)?;
    Ok((
        Some(TeachingFacts {
            series_confirmed: row.series_confirmed,
            series_draft: row.series_draft,
            series_pending: row.series_pending,
            series_returned: row.series_returned,
            series_offered: row.series_offered,
            course_students: row.course_students,
            course_sessions_held: row.course_sessions_held,
            ever_series: row.ever_series,
            rooms: row.rooms,
            students: row.students,
            sessions: row.sessions,
            sessions_upcoming: row.sessions_upcoming,
            recitations: row.recitations,
            change_requests: row.change_requests,
        }),
        row.focus_course_id,
    ))
}

/// Holders of `supervision_view`. `$1` is [`authz::record_scope_param`]:
/// a مشرفة's id (her own series and her أميرات's,
/// [`authz::supervisor_scope_sql`]), or NULL for staff and the admin (every
/// series). Records through [`authz::record_scope_sql`]; change requests as
/// `GET /api/change-requests` lists them (course series, any status, never
/// her own; none without `change_request_decide`).
async fn scope_facts(
    conn: &mut PgConnection,
    auth: &AuthenticatedUser,
    open_ids: &[Uuid],
    now: DateTime<Utc>,
) -> Result<Option<ScopeFacts>, StatusCode> {
    if !auth.can(Permission::SupervisionView) {
        return Ok(None);
    }
    let actor = auth.actor();
    let in_scope = format!(
        "($1::uuid IS NULL OR {})",
        authz::supervisor_scope_sql("r.teacher_id", "$1")
    );
    let row: ScopeFacts = sqlx::query_as(&format!(
        "SELECT \
            (SELECT COUNT(DISTINCT r.teacher_id) FROM rooms r JOIN users u ON u.id = r.teacher_id \
             WHERE u.role = 'teacher' AND r.course_id = ANY($2) AND r.is_active \
               AND r.series_state = 'confirmed' AND {in_scope}) AS teachers_with_series, \
            (SELECT COUNT(*) FROM rooms r WHERE r.course_id = ANY($2) AND {offered} AND {in_scope}) \
               AS series_offered, \
            (SELECT COUNT(*) FROM rooms r WHERE r.course_id = ANY($2) AND r.is_active \
               AND r.series_approval = 'pending' AND {in_scope}) AS series_pending, \
            (SELECT COUNT(*) FROM sessions s JOIN rooms r ON r.id = s.room_id \
             WHERE r.course_id = ANY($2) AND {held4} AND s.not_held_reason IS NULL AND {in_scope}) \
               AS course_sessions_held, \
            EXISTS (SELECT 1 FROM rooms r WHERE r.course_id IS NOT NULL AND r.series_state = 'confirmed' \
                    AND {in_scope}) AS ever_series, \
            (CASE WHEN $1::uuid IS NULL THEN (SELECT COUNT(*) FROM users WHERE role = 'teacher') \
                  ELSE (SELECT COUNT(*) FROM teacher_supervision WHERE supervisor_id = $1) END) AS teachers, \
            (SELECT COUNT(*) FROM teacher_supervision WHERE supervisor_id = $5) AS assigned_teachers, \
            (SELECT COUNT(*) FROM rooms r WHERE r.is_active AND {in_scope}) AS rooms, \
            (SELECT COUNT(DISTINCT e.student_id) FROM enrollments e JOIN rooms r ON r.id = e.room_id \
             WHERE r.is_active AND e.status = 'approved' AND {in_scope}) AS students, \
            (SELECT COUNT(*) FROM sessions s JOIN rooms r ON r.id = s.room_id \
             WHERE r.is_active AND s.status <> 'cancelled' AND {in_scope}) AS sessions, \
            (SELECT COUNT(*) FROM sessions s JOIN rooms r ON r.id = s.room_id \
             WHERE r.is_active AND {held4} AND {in_scope}) AS sessions_held, \
            (SELECT COUNT(*) FROM recitations rc WHERE {records}) AS recitations, \
            (SELECT COUNT(*) FROM session_change_requests q JOIN rooms r ON r.id = q.room_id \
             WHERE $3 AND r.course_id IS NOT NULL \
               AND ($1::uuid IS NULL OR (r.teacher_id <> $1 AND {in_scope}))) AS change_requests",
        offered = courses::approval::OFFERED_SQL,
        records = authz::record_scope_sql(actor, "rc.", "$1"),
        held4 = HELD_SQL.replace("$3", "$4"),
    ))
    .bind(authz::record_scope_param(actor))
    .bind(open_ids)
    .bind(auth.can(Permission::ChangeRequestDecide))
    .bind(now)
    .bind(auth.id)
    .fetch_one(&mut *conn)
    .await
    .map_err(failed)?;
    Ok(Some(row))
}

/// Holders of `courses_manage`: the platform as a whole (accounts by role,
/// drafts, templates). Role names appear only in the SQL.
async fn platform_facts(
    conn: &mut PgConnection,
    auth: &AuthenticatedUser,
) -> Result<Option<PlatformFacts>, StatusCode> {
    if !auth.can(Permission::CoursesManage) {
        return Ok(None);
    }
    let row: PlatformFacts = sqlx::query_as(
        "SELECT \
            (SELECT COUNT(*) FROM courses WHERE published_at IS NULL AND archived_at IS NULL) AS courses_draft, \
            (SELECT id FROM courses WHERE published_at IS NULL AND archived_at IS NULL \
             ORDER BY updated_at DESC, id LIMIT 1) AS draft_course_id, \
            (SELECT COUNT(*) FROM users WHERE role = 'teacher') AS teachers, \
            (SELECT COUNT(*) FROM users WHERE role = 'supervisor') AS supervisors, \
            (SELECT COUNT(*) FROM users WHERE role = 'student') AS students, \
            (SELECT COUNT(*) FROM users u WHERE u.role = 'teacher' \
               AND NOT EXISTS (SELECT 1 FROM teacher_supervision ts WHERE ts.teacher_id = u.id)) \
               AS teachers_unassigned, \
            (SELECT COUNT(*) FROM certificate_templates) AS certificate_templates",
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(failed)?;
    Ok(Some(row))
}
