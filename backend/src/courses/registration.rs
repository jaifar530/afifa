// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase C: a student's seat in a series (study phase 2; R15-R17, R20,
//! D12-D16; notes B3, B4, B10).
//!
//! Every way into a course series goes through this module, inside the
//! caller's transaction:
//! - [`subscribe`]: the student herself (the «اختاري حلقتك» page, `POST
//!   /api/rooms/{id}/join`, share links). Only inside the registration window,
//!   no approval step, first come first served.
//! - [`switch`]: inside the window, from her series to another of the same
//!   course in one step (she is never in two, never in none).
//! - [`leave`]: inside the window.
//! - [`staff_add`]: the admin or a مشرفة in scope, at any time until the
//!   course is read-only (late students, owner question 10).
//! - [`move_rules`] and [`approve`]: the AF-019 move and the approval of a
//!   pending row.
//!
//! The rule of C3: at most one pending or approved enrolment per student
//! among the series of one course. Rooms outside any course are not counted
//! and keep their old rules (the handlers never call this module for them).
//!
//! AF-046 (build notes 1.3, D1): at most one pending or approved enrolment
//! per student among the series of every course of one academic year,
//! checked here on subscribe, switch, staff add, approve and move
//! (`already_in_other_course`, with her seat), and backed by the unique index
//! `enrollments_one_seat_per_year` of migration 098. A switch also moves her
//! from a series of another course of the same year when both registration
//! windows are open.
//!
//! Locks, always in this order so that two of these calls never wait on each
//! other: the student's `users` row (`FOR NO KEY UPDATE`, which does not block
//! foreign-key checks elsewhere), then the room rows in id order (`FOR
//! UPDATE`). Seats are counted after both. The partial unique index of
//! migration 075 is the backstop: a violation is answered `already_in_series`,
//! never a 500.
//!
//! Every function that depends on the time takes `now` (build note B5).

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

use super::{course_state, Course, CourseState, SERIES_CONFIRMED};

/// The registration window of a course at `now`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Window {
    /// Not published, or before `registration_opens_at`.
    NotOpen,
    /// From `registration_opens_at` (inclusive) to `registration_closes_at`
    /// (exclusive).
    Open,
    /// From `registration_closes_at` on (also finished and archived).
    Closed,
}

/// The window of `c` at `now` (boundaries of [`course_state`]).
pub fn window(c: &Course, now: DateTime<Utc>) -> Window {
    match course_state(c, now) {
        CourseState::Draft | CourseState::Preparing => Window::NotOpen,
        CourseState::Registration => Window::Open,
        CourseState::Running | CourseState::Finished | CourseState::Archived => Window::Closed,
    }
}

pub const CODE_ALREADY_IN_SERIES: &str = "already_in_series";
pub const CODE_ALREADY_ENROLLED: &str = "already_enrolled";
pub const CODE_DUPLICATE_ENROLLMENT: &str = "duplicate_enrollment";
pub const CODE_REGISTRATION_NOT_OPEN: &str = "registration_not_open";
pub const CODE_REGISTRATION_CLOSED: &str = "registration_closed";
pub const CODE_SERIES_FULL: &str = "series_full";
pub const CODE_NOT_IN_SERIES: &str = "not_in_series";
pub const CODE_SERIES_NOT_CONFIRMED: &str = "series_not_confirmed";
pub const CODE_SERIES_INACTIVE: &str = "series_inactive";
pub const CODE_NOT_A_SERIES: &str = "not_a_series";
pub const CODE_NOT_PENDING: &str = "not_pending";
/// Fix pass 1 (finding 2): six seat changes a day.
pub const CODE_TOO_MANY_SEAT_CHANGES: &str = "too_many_seat_changes";
/// AF-046: she holds a seat in another course of the same academic year.
pub const CODE_ALREADY_IN_OTHER_COURSE: &str = "already_in_other_course";

/// Fix pass 1 (finding 2): seat changes a student makes herself (subscribe,
/// switch, leave) per Asia/Muscat day.
pub const MAX_SEAT_CHANGES_PER_DAY: i64 = 6;

/// The unique index of migration 075.
pub const ONE_SERIES_INDEX: &str = "enrollments_one_series_per_course";

/// `enrolled_via` of a seat taken by a switch (migration 076).
pub const VIA_SWITCH: &str = "series_switch";

/// AF-046: the seat a student holds in another course of the year (the
/// pointer of `already_in_other_course`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct OtherSeat {
    #[serde(skip)]
    pub enrollment_id: Uuid,
    pub room_id: Uuid,
    pub room_name: String,
    pub course_id: Uuid,
    pub course_name: String,
    pub status: String,
}

/// A refusal of the seat rules: status, code, an Arabic message for the old
/// `{message, code}` answers, and what the website needs to help.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatRefusal {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: &'static str,
    /// `already_in_series`: the series she is in, and that enrolment (the
    /// staff's pointer to «نقل»).
    pub series_id: Option<Uuid>,
    pub enrollment_id: Option<Uuid>,
    /// `registration_not_open`: when it opens.
    pub opens_at: Option<DateTime<Utc>>,
    /// AF-046 `already_in_other_course`: her seat in the other course
    /// (`room_id`, `room_name`, `course_id`, `course_name` in the body).
    /// Boxed: keeps the refusal small (it travels in every `Result`).
    pub other: Option<Box<OtherSeat>>,
}

impl SeatRefusal {
    const fn new(status: StatusCode, code: &'static str, message: &'static str) -> SeatRefusal {
        SeatRefusal { status, code, message, series_id: None, enrollment_id: None, opens_at: None, other: None }
    }

    /// The JSON body: `{error, code, message, series_id?, enrollment_id?,
    /// opens_at?, room_id?, room_name?, course_id?, course_name?}`.
    pub fn body(&self) -> serde_json::Value {
        let mut body = serde_json::json!({ "error": self.code, "code": self.code, "message": self.message });
        if let Some(id) = self.series_id {
            body["series_id"] = serde_json::json!(id);
        }
        if let Some(id) = self.enrollment_id {
            body["enrollment_id"] = serde_json::json!(id);
        }
        if let Some(at) = self.opens_at {
            body["opens_at"] = serde_json::json!(at);
        }
        if let Some(o) = &self.other {
            body["room_id"] = serde_json::json!(o.room_id);
            body["room_name"] = serde_json::json!(o.room_name);
            body["course_id"] = serde_json::json!(o.course_id);
            body["course_name"] = serde_json::json!(o.course_name);
        }
        body
    }
}

impl axum::response::IntoResponse for SeatRefusal {
    fn into_response(self) -> axum::response::Response {
        (self.status, axum::Json(self.body())).into_response()
    }
}

/// A refusal or a database error.
#[derive(Debug)]
pub enum SeatError {
    Refused(SeatRefusal),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for SeatError {
    fn from(e: sqlx::Error) -> Self {
        SeatError::Db(e)
    }
}

impl From<SeatRefusal> for SeatError {
    fn from(r: SeatRefusal) -> Self {
        SeatError::Refused(r)
    }
}

/// Who asks: the student herself, or staff (admin, مشرفة). Only the message
/// of `already_in_series` differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asker {
    Student,
    Staff,
}

fn not_found() -> SeatRefusal {
    SeatRefusal::new(StatusCode::NOT_FOUND, "not_found", "غير موجود")
}

fn not_a_series() -> SeatRefusal {
    SeatRefusal::new(StatusCode::BAD_REQUEST, CODE_NOT_A_SERIES, "ليست سلسلة حلقات في مقرر")
}

fn not_open(opens_at: DateTime<Utc>) -> SeatRefusal {
    SeatRefusal {
        opens_at: Some(opens_at),
        ..SeatRefusal::new(StatusCode::CONFLICT, CODE_REGISTRATION_NOT_OPEN, "لم تبدأ فترة التسجيل بعد")
    }
}

fn closed() -> SeatRefusal {
    SeatRefusal::new(StatusCode::CONFLICT, CODE_REGISTRATION_CLOSED, "انتهت فترة التسجيل")
}

fn full() -> SeatRefusal {
    SeatRefusal::new(StatusCode::CONFLICT, CODE_SERIES_FULL, "سلسلة الحلقات مكتملة")
}

fn already_enrolled(asker: Asker) -> SeatRefusal {
    match asker {
        Asker::Student => SeatRefusal::new(StatusCode::CONFLICT, CODE_ALREADY_ENROLLED, "أنتِ مشتركة في هذه السلسلة"),
        Asker::Staff => SeatRefusal::new(StatusCode::CONFLICT, CODE_DUPLICATE_ENROLLMENT, "الطالبة مسجلة بالفعل"),
    }
}

/// `already_in_series`, with her series when known.
pub fn already_in_series(asker: Asker, series_id: Option<Uuid>, enrollment_id: Option<Uuid>) -> SeatRefusal {
    let message = match asker {
        Asker::Student => "أنتِ مشتركة في سلسلة أخرى من هذا المقرر؛ يمكنكِ الانتقال إلى سلسلة أخرى أثناء فترة التسجيل",
        Asker::Staff => "الطالبة مشتركة في سلسلة أخرى من هذا المقرر؛ استخدمي «نقل» من تلك السلسلة لنقلها",
    };
    SeatRefusal {
        series_id,
        enrollment_id,
        ..SeatRefusal::new(StatusCode::CONFLICT, CODE_ALREADY_IN_SERIES, message)
    }
}

/// AF-046: `already_in_other_course`, with her seat when known (the unique
/// index backstop does not know it).
pub fn already_in_other_course(asker: Asker, other: Option<OtherSeat>) -> SeatRefusal {
    let message = match asker {
        Asker::Student => "أنتِ مسجّلة في مقرر آخر من هذا العام الدراسي؛ لكل طالبة مقرر واحد في العام",
        Asker::Staff => "الطالبة مسجّلة في مقرر آخر من هذا العام الدراسي؛ استخدمي «نقل» من سلسلتها لنقلها",
    };
    SeatRefusal {
        other: other.map(Box::new),
        ..SeatRefusal::new(StatusCode::CONFLICT, CODE_ALREADY_IN_OTHER_COURSE, message)
    }
}

fn read_only() -> SeatRefusal {
    SeatRefusal::new(StatusCode::CONFLICT, super::CODE_COURSE_READ_ONLY, "المقرر منتهٍ أو مؤرشف")
}

fn not_confirmed() -> SeatRefusal {
    SeatRefusal::new(StatusCode::CONFLICT, CODE_SERIES_NOT_CONFIRMED, "السلسلة مسودة لم تُعتمد بعد")
}

fn not_approved() -> SeatRefusal {
    SeatRefusal::new(
        StatusCode::CONFLICT,
        super::approval::CODE_SERIES_NOT_APPROVED,
        "السلسلة بانتظار الموافقة عليها أو أُعيدت للتعديل",
    )
}

fn inactive() -> SeatRefusal {
    SeatRefusal::new(StatusCode::CONFLICT, CODE_SERIES_INACTIVE, "سلسلة الحلقات مؤرشفة")
}

fn not_in_series() -> SeatRefusal {
    SeatRefusal::new(StatusCode::CONFLICT, CODE_NOT_IN_SERIES, "لستِ مشتركة في سلسلة من هذا المقرر")
}

fn not_pending() -> SeatRefusal {
    SeatRefusal::new(StatusCode::BAD_REQUEST, CODE_NOT_PENDING, "الطلب ليس قيد الانتظار")
}

fn too_many_changes() -> SeatRefusal {
    SeatRefusal::new(
        StatusCode::TOO_MANY_REQUESTS,
        CODE_TOO_MANY_SEAT_CHANGES,
        "غيّرتِ سلسلتكِ ٦ مرات اليوم؛ يمكنكِ التغيير مرة أخرى غدًا",
    )
}

/// Fix pass 1 (finding 2): refused once she made [`MAX_SEAT_CHANGES_PER_DAY`]
/// seat changes on the Asia/Muscat day of `now`. Call with her row locked.
async fn check_seat_changes(conn: &mut PgConnection, student_id: Uuid, now: DateTime<Utc>) -> Result<(), SeatError> {
    let (start, end) = crate::timezone::muscat_day_bounds(now);
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM seat_changes WHERE student_id = $1 AND created_at >= $2 AND created_at < $3",
    )
    .bind(student_id)
    .bind(start)
    .bind(end)
    .fetch_one(&mut *conn)
    .await?;
    if n >= MAX_SEAT_CHANGES_PER_DAY {
        return Err(too_many_changes().into());
    }
    Ok(())
}

async fn log_seat_change(
    conn: &mut PgConnection,
    student_id: Uuid,
    kind: &str,
    room_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO seat_changes (student_id, kind, room_id, created_at) VALUES ($1, $2, $3, $4)")
        .bind(student_id)
        .bind(kind)
        .bind(room_id)
        .bind(now)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Fix pass 1 (finding 9): when a student leaves a room (switch, leave,
/// staff move or removal, and leaving a free room), her attendance rows go
/// only from حلقات that have not ended and are not resolved (confirmed or
/// «لم تُعقد»); a past sheet keeps her row (a saved, unconfirmed حضوري sheet
/// too).
pub async fn drop_seat_rows(
    conn: &mut PgConnection,
    student_id: Uuid,
    room_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "DELETE FROM session_attendance sa USING sessions s \
         WHERE sa.session_id = s.id AND sa.student_id = $1 AND s.room_id = $2 \
         AND s.status = 'scheduled'::session_status \
         AND s.attendance_confirmed_at IS NULL AND s.not_held_reason IS NULL \
         AND s.scheduled_at + make_interval(mins => s.duration_minutes) > $3",
    )
    .bind(student_id)
    .bind(room_id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// A unique violation becomes `already_in_series` (the index of migration
/// 075), `already_in_other_course` (AF-046, the index of migration 098) or
/// "already in this one" (`UNIQUE (room_id, student_id)`).
pub fn map_unique(e: sqlx::Error, asker: Asker) -> SeatError {
    if let Some(db) = e.as_database_error() {
        if db.code().as_deref() == Some("23505") {
            return SeatError::Refused(match db.constraint() {
                Some(ONE_SERIES_INDEX) => already_in_series(asker, None, None),
                Some(super::years::ONE_SEAT_PER_YEAR_INDEX) => already_in_other_course(asker, None),
                _ => already_enrolled(asker),
            });
        }
    }
    SeatError::Db(e)
}

/// A room row, locked.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct LockedRoom {
    pub id: Uuid,
    pub teacher_id: Uuid,
    pub course_id: Option<Uuid>,
    pub max_students: i32,
    pub is_active: bool,
    pub series_state: Option<String>,
    /// AF-046 (1.6): `null`, `pending`, `approved` or `returned`.
    pub series_approval: Option<String>,
}

/// Locks the student's `users` row: every seat request of one student waits
/// for the one before (two subscribes at the same moment give one seat).
pub async fn lock_student(conn: &mut PgConnection, student_id: Uuid) -> Result<(), SeatError> {
    let found: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE")
        .bind(student_id)
        .fetch_optional(&mut *conn)
        .await?;
    found.map(|_| ()).ok_or(SeatError::Refused(not_found()))
}

/// Locks rooms in id order (the same order everywhere).
pub async fn lock_rooms(conn: &mut PgConnection, ids: &[Uuid]) -> Result<Vec<LockedRoom>, sqlx::Error> {
    let mut ids = ids.to_vec();
    ids.sort();
    ids.dedup();
    sqlx::query_as(
        "SELECT id, teacher_id, course_id, max_students, is_active, series_state, series_approval FROM rooms \
         WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(ids)
    .fetch_all(&mut *conn)
    .await
}

async fn lock_room(conn: &mut PgConnection, id: Uuid) -> Result<LockedRoom, SeatError> {
    lock_rooms(conn, &[id]).await?.into_iter().next().ok_or(SeatError::Refused(not_found()))
}

/// The course of a room (none for a free halaqah or a missing room). A
/// room's course never changes once set, so this is read without a lock.
pub async fn course_of_room(conn: &mut PgConnection, room_id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    let row: Option<Option<Uuid>> = sqlx::query_scalar("SELECT course_id FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(row.flatten())
}

async fn course(conn: &mut PgConnection, room: &LockedRoom) -> Result<Course, SeatError> {
    let id = room.course_id.ok_or(SeatError::Refused(not_a_series()))?;
    super::load(&mut *conn, id).await?.ok_or(SeatError::Refused(not_found()))
}

/// Her pending or approved enrolment in a course: `(room_id, enrollment_id)`.
pub async fn series_in_course(
    conn: &mut PgConnection,
    student_id: Uuid,
    course_id: Uuid,
) -> Result<Option<(Uuid, Uuid)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT room_id, id FROM enrollments \
         WHERE student_id = $1 AND course_id = $2 AND status IN ('pending', 'approved') \
         ORDER BY enrolled_at LIMIT 1",
    )
    .bind(student_id)
    .bind(course_id)
    .fetch_optional(&mut *conn)
    .await
}

/// AF-046: her pending or approved seat in another course of the academic
/// year of `course` (not counting the enrolment `except`, the one being
/// moved or approved). Call with her row locked.
pub async fn seat_elsewhere_in_year(
    conn: &mut PgConnection,
    student_id: Uuid,
    course: &Course,
    except: Option<Uuid>,
) -> Result<Option<OtherSeat>, sqlx::Error> {
    sqlx::query_as(
        "SELECT e.id AS enrollment_id, e.room_id, r.name AS room_name, c.id AS course_id, \
         c.name_ar AS course_name, e.status \
         FROM enrollments e JOIN rooms r ON r.id = e.room_id JOIN courses c ON c.id = r.course_id \
         WHERE e.student_id = $1 AND c.academic_year_id = $2 AND c.id <> $3 \
         AND e.status IN ('pending', 'approved') AND ($4::uuid IS NULL OR e.id <> $4) \
         ORDER BY e.enrolled_at, e.id LIMIT 1",
    )
    .bind(student_id)
    .bind(course.academic_year_id)
    .bind(course.id)
    .bind(except)
    .fetch_optional(&mut *conn)
    .await
}

/// AF-046: refuses `already_in_other_course` when she holds a seat in another
/// course of the year of `course` (besides `except`).
async fn one_seat_per_year(
    conn: &mut PgConnection,
    student_id: Uuid,
    course: &Course,
    except: Option<Uuid>,
    asker: Asker,
) -> Result<(), SeatError> {
    match seat_elsewhere_in_year(conn, student_id, course, except).await? {
        Some(other) => Err(already_in_other_course(asker, Some(other)).into()),
        None => Ok(()),
    }
}

async fn approved_count(conn: &mut PgConnection, room_id: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM enrollments WHERE room_id = $1 AND status = 'approved'")
        .bind(room_id)
        .fetch_one(&mut *conn)
        .await
}

/// What a student can see: a published course and a series offered to
/// students (confirmed, active; AF-046: not pending or returned, the same
/// answer as for a draft). Anything else is 404 for her.
fn student_visible(room: &LockedRoom, course: &Course) -> Result<(), SeatRefusal> {
    if course.published_at.is_none()
        || !super::approval::offered_to_students(
            room.series_state.as_deref(),
            room.is_active,
            room.series_approval.as_deref(),
        )
    {
        return Err(not_found());
    }
    Ok(())
}

/// What staff can add to: not read-only, confirmed, active.
fn staff_target(room: &LockedRoom, course: &Course, now: DateTime<Utc>) -> Result<(), SeatRefusal> {
    if super::read_only(course, now) {
        return Err(read_only());
    }
    if room.series_state.as_deref() != Some(SERIES_CONFIRMED) {
        return Err(not_confirmed());
    }
    if !room.is_active {
        return Err(inactive());
    }
    // AF-046 (1.6): not while it waits for approval or was returned.
    if !super::approval::approval_offers(room.series_approval.as_deref()) {
        return Err(not_approved());
    }
    Ok(())
}

fn window_open(course: &Course, now: DateTime<Utc>) -> Result<(), SeatRefusal> {
    match window(course, now) {
        Window::NotOpen => Err(not_open(course.registration_opens_at)),
        Window::Closed => Err(closed()),
        Window::Open => Ok(()),
    }
}

/// The seat she was given.
#[derive(Clone, Debug, Serialize)]
pub struct Seat {
    pub enrollment_id: Uuid,
    pub room_id: Uuid,
    pub course_id: Uuid,
    pub student_id: Uuid,
    pub enrolled_at: DateTime<Utc>,
    /// After a switch: the series she left.
    pub left_room_id: Option<Uuid>,
}

/// Inserts an approved seat, with her attendance rows for the room's
/// upcoming حلقات and the Calendar guests resync. An old rejection of hers in
/// the room is replaced.
async fn insert_seat(
    conn: &mut PgConnection,
    room_id: Uuid,
    student_id: Uuid,
    via: &str,
    asker: Asker,
) -> Result<(Uuid, DateTime<Utc>), SeatError> {
    sqlx::query("DELETE FROM enrollments WHERE room_id = $1 AND student_id = $2 AND status = 'rejected'")
        .bind(room_id)
        .bind(student_id)
        .execute(&mut *conn)
        .await?;
    let (id, at): (Uuid, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO enrollments (room_id, student_id, status, enrolled_via) \
         VALUES ($1, $2, 'approved', $3) RETURNING id, enrolled_at",
    )
    .bind(room_id)
    .bind(student_id)
    .bind(via)
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| map_unique(e, asker))?;
    add_attendance_rows(conn, room_id, student_id).await?;
    Ok((id, at))
}

async fn add_attendance_rows(conn: &mut PgConnection, room_id: Uuid, student_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended) \
         SELECT s.id, $1, false FROM sessions s \
         WHERE s.room_id = $2 AND s.status = 'scheduled'::session_status \
         ON CONFLICT (session_id, student_id) DO NOTHING",
    )
    .bind(student_id)
    .bind(room_id)
    .execute(&mut *conn)
    .await?;
    crate::google::sync::enqueue_room_attendees_sync(&mut *conn, room_id, crate::google::SendUpdates::All).await
}

/// Ends an enrolment as a removal does: the row, her attendance rows of the
/// room's حلقات still to come ([`drop_seat_rows`]), the Calendar guests resync.
async fn end_seat(
    conn: &mut PgConnection,
    enrollment_id: Uuid,
    room_id: Uuid,
    student_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM enrollments WHERE id = $1").bind(enrollment_id).execute(&mut *conn).await?;
    drop_seat_rows(conn, student_id, room_id, now).await?;
    crate::google::sync::enqueue_room_attendees_sync(&mut *conn, room_id, crate::google::SendUpdates::All).await
}

/// D12, D15: the student subscribes herself to a course series. Inside the
/// window only; no approval; refused when she already has a series of the
/// course (`already_in_series`), when it is hers already
/// (`already_enrolled`), when it is full (`series_full`). The caller checks
/// her university e-mail first (phase A's `refuse_if_pending`).
pub async fn subscribe(
    conn: &mut PgConnection,
    student_id: Uuid,
    room_id: Uuid,
    via: &str,
    now: DateTime<Utc>,
) -> Result<Seat, SeatError> {
    lock_student(conn, student_id).await?;
    let room = lock_room(conn, room_id).await?;
    let course = course(conn, &room).await?;
    student_visible(&room, &course)?;
    window_open(&course, now)?;
    if let Some((series, enrollment)) = series_in_course(conn, student_id, course.id).await? {
        return Err(if series == room_id {
            already_enrolled(Asker::Student)
        } else {
            already_in_series(Asker::Student, Some(series), Some(enrollment))
        }
        .into());
    }
    one_seat_per_year(conn, student_id, &course, None, Asker::Student).await?;
    check_seat_changes(conn, student_id, now).await?;
    if approved_count(conn, room_id).await? >= i64::from(room.max_students) {
        return Err(full().into());
    }
    let (enrollment_id, enrolled_at) = insert_seat(conn, room_id, student_id, via, Asker::Student).await?;
    log_seat_change(conn, student_id, "subscribe", room_id, now).await?;
    Ok(Seat { enrollment_id, room_id, course_id: course.id, student_id, enrolled_at, left_room_id: None })
}

/// D16: inside the window, from her series to `to_room_id` (same course) in
/// one step. The new series full: refused, she keeps her seat.
///
/// AF-046: also from her series in another course of the target's academic
/// year, when both courses' windows are open (the source's closed:
/// `registration_closed`); the old seat is freed in the same transaction and
/// the change counts against the six a day.
pub async fn switch(
    conn: &mut PgConnection,
    student_id: Uuid,
    to_room_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Seat, SeatError> {
    lock_student(conn, student_id).await?;
    let course_id = course_of_room(conn, to_room_id).await?.ok_or(SeatError::Refused(not_found()))?;
    let (from_room_id, from_enrollment, across) = match series_in_course(conn, student_id, course_id).await? {
        Some((room, enrollment)) => (room, enrollment, false),
        None => {
            let target_course = super::load(&mut *conn, course_id).await?.ok_or(SeatError::Refused(not_found()))?;
            let other = seat_elsewhere_in_year(conn, student_id, &target_course, None)
                .await?
                .ok_or(SeatError::Refused(not_in_series()))?;
            (other.room_id, other.enrollment_id, true)
        }
    };
    if from_room_id == to_room_id {
        return Err(already_enrolled(Asker::Student).into());
    }
    let rooms = lock_rooms(conn, &[from_room_id, to_room_id]).await?;
    let target = rooms.iter().find(|r| r.id == to_room_id).cloned().ok_or(SeatError::Refused(not_found()))?;
    let course = course(conn, &target).await?;
    student_visible(&target, &course)?;
    window_open(&course, now)?;
    if across {
        let source = rooms.iter().find(|r| r.id == from_room_id).cloned().ok_or(SeatError::Refused(not_found()))?;
        let source_course = self::course(conn, &source).await?;
        if window(&source_course, now) != Window::Open {
            return Err(closed().into());
        }
    }
    check_seat_changes(conn, student_id, now).await?;
    if approved_count(conn, to_room_id).await? >= i64::from(target.max_students) {
        return Err(full().into());
    }
    end_seat(conn, from_enrollment, from_room_id, student_id, now).await?;
    let (enrollment_id, enrolled_at) = insert_seat(conn, to_room_id, student_id, VIA_SWITCH, Asker::Student).await?;
    log_seat_change(conn, student_id, "switch", to_room_id, now).await?;
    Ok(Seat {
        enrollment_id,
        room_id: to_room_id,
        course_id: course.id,
        student_id,
        enrolled_at,
        left_room_id: Some(from_room_id),
    })
}

/// D16: she leaves her series inside the window (the seat is free at once).
/// Outside it only staff remove her.
pub async fn leave(conn: &mut PgConnection, student_id: Uuid, room_id: Uuid, now: DateTime<Utc>) -> Result<(), SeatError> {
    lock_student(conn, student_id).await?;
    let room = lock_room(conn, room_id).await?;
    let course = course(conn, &room).await?;
    let mine: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM enrollments WHERE room_id = $1 AND student_id = $2 AND status IN ('pending', 'approved')",
    )
    .bind(room_id)
    .bind(student_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(enrollment_id) = mine else { return Err(not_found().into()) };
    window_open(&course, now)?;
    check_seat_changes(conn, student_id, now).await?;
    end_seat(conn, enrollment_id, room_id, student_id, now).await?;
    log_seat_change(conn, student_id, "leave", room_id, now).await?;
    Ok(())
}

/// Question 10: the admin or a مشرفة in scope adds a student (late students
/// after the window, or any time before the course is read-only). Capacity
/// and the one-series rule still apply. The caller checked the rights.
pub async fn staff_add(
    conn: &mut PgConnection,
    student_id: Uuid,
    room_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Seat, SeatError> {
    lock_student(conn, student_id).await?;
    let room = lock_room(conn, room_id).await?;
    let course = course(conn, &room).await?;
    staff_target(&room, &course, now)?;
    if let Some((series, enrollment)) = series_in_course(conn, student_id, course.id).await? {
        return Err(if series == room_id {
            already_enrolled(Asker::Staff)
        } else {
            already_in_series(Asker::Staff, Some(series), Some(enrollment))
        }
        .into());
    }
    one_seat_per_year(conn, student_id, &course, None, Asker::Staff).await?;
    if approved_count(conn, room_id).await? >= i64::from(room.max_students) {
        return Err(full().into());
    }
    let (enrollment_id, enrolled_at) = insert_seat(conn, room_id, student_id, "teacher_added", Asker::Staff).await?;
    Ok(Seat { enrollment_id, room_id, course_id: course.id, student_id, enrolled_at, left_room_id: None })
}

/// The course rules of an AF-019 move, the rooms and the student already
/// locked by the caller (student first): a source or target course that is
/// read-only is refused; a target series must be confirmed and active; the
/// student must not hold another seat in the target's course besides the one
/// being moved (`already_in_series`). Capacity is the caller's (it answers
/// `series_full` for a course target).
pub async fn move_rules(
    conn: &mut PgConnection,
    student_id: Uuid,
    moving_enrollment_id: Uuid,
    from: &LockedRoom,
    to: &LockedRoom,
    now: DateTime<Utc>,
) -> Result<(), SeatError> {
    if from.course_id.is_some() {
        let source = course(conn, from).await?;
        if super::read_only(&source, now) {
            return Err(read_only().into());
        }
    }
    if to.course_id.is_none() {
        return Ok(());
    }
    let target = course(conn, to).await?;
    staff_target(to, &target, now)?;
    if let Some((series, enrollment)) = series_in_course(conn, student_id, target.id).await? {
        if enrollment != moving_enrollment_id {
            return Err(already_in_series(Asker::Staff, Some(series), Some(enrollment)).into());
        }
    }
    // AF-046: the seat being moved may be in another course of the year (a
    // move across courses frees it); any other seat of that year refuses.
    one_seat_per_year(conn, student_id, &target, Some(moving_enrollment_id), Asker::Staff).await?;
    Ok(())
}

/// The full refusal for a course target (the move's capacity check).
pub fn series_full() -> SeatRefusal {
    full()
}

/// Approval of a pending row in a course series: student and room locked,
/// capacity counted under the lock, never a second seat in the course.
/// Returns the student.
pub async fn approve(
    conn: &mut PgConnection,
    room_id: Uuid,
    enrollment_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Uuid, SeatError> {
    let student: Option<Uuid> =
        sqlx::query_scalar("SELECT student_id FROM enrollments WHERE id = $1 AND room_id = $2")
            .bind(enrollment_id)
            .bind(room_id)
            .fetch_optional(&mut *conn)
            .await?;
    let student_id = student.ok_or(SeatError::Refused(not_found()))?;
    lock_student(conn, student_id).await?;
    let room = lock_room(conn, room_id).await?;
    let course = course(conn, &room).await?;
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM enrollments WHERE id = $1 AND room_id = $2 FOR UPDATE")
            .bind(enrollment_id)
            .bind(room_id)
            .fetch_optional(&mut *conn)
            .await?;
    match status.as_deref() {
        None => return Err(not_found().into()),
        Some("pending") => {}
        Some(_) => return Err(not_pending().into()),
    }
    staff_target(&room, &course, now)?;
    if let Some((series, other)) = series_in_course(conn, student_id, course.id).await? {
        if other != enrollment_id {
            return Err(already_in_series(Asker::Staff, Some(series), Some(other)).into());
        }
    }
    one_seat_per_year(conn, student_id, &course, Some(enrollment_id), Asker::Staff).await?;
    if approved_count(conn, room_id).await? >= i64::from(room.max_students) {
        return Err(full().into());
    }
    sqlx::query("UPDATE enrollments SET status = 'approved' WHERE id = $1")
        .bind(enrollment_id)
        .execute(&mut *conn)
        .await
        .map_err(|e| map_unique(e, Asker::Staff))?;
    add_attendance_rows(conn, room_id, student_id).await?;
    Ok(student_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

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
            teaching_starts_on: NaiveDate::from_ymd_opt(2027, 1, 24).unwrap(),
            teaching_ends_on: NaiveDate::from_ymd_opt(2027, 5, 30).unwrap(),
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

    /// The window at its exact boundary instants.
    #[test]
    fn window_boundaries() {
        let c = course();
        let w = |t: &str| window(&c, utc(t));
        assert_eq!(w("2027-01-10T03:59:59.999999Z"), Window::NotOpen);
        assert_eq!(w("2027-01-10T04:00:00Z"), Window::Open);
        assert_eq!(w("2027-01-20T03:59:59.999999Z"), Window::Open);
        assert_eq!(w("2027-01-20T04:00:00Z"), Window::Closed);
        assert_eq!(w("2027-06-01T00:00:00Z"), Window::Closed);
        let draft = Course { published_at: None, ..c.clone() };
        assert_eq!(window(&draft, utc("2027-01-15T00:00:00Z")), Window::NotOpen);
        let archived = Course { archived_at: Some(utc("2027-01-01T00:00:00Z")), ..c };
        assert_eq!(window(&archived, utc("2027-01-15T00:00:00Z")), Window::Closed);
    }

    #[test]
    fn refusal_bodies() {
        let r = already_in_series(Asker::Staff, Some(Uuid::from_u128(5)), Some(Uuid::from_u128(6)));
        let b = r.body();
        assert_eq!(b["code"], "already_in_series");
        assert_eq!(b["error"], "already_in_series");
        assert_eq!(b["series_id"], Uuid::from_u128(5).to_string());
        assert!(b["message"].as_str().unwrap().contains("نقل"));
        let n = not_open(utc("2027-01-10T04:00:00Z")).body();
        assert_eq!(n["code"], "registration_not_open");
        assert_eq!(n["opens_at"], "2027-01-10T04:00:00Z");
        assert_eq!(full().status, StatusCode::CONFLICT);
    }
}
