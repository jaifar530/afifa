// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::types::{
    EnrollmentCountResponse, EnrollmentPublic, EnrollmentWithStatus, JoinResult, MyEnrollmentStatus, StudentOption,
};
use crate::api::AppState;
use crate::authz::{self, Permission, Refused, Role};
use crate::config::AppConfig;
use crate::courses::emails::{enqueue_seat_mail, SeatMail};
use crate::courses::registration::{self, SeatError, SeatRefusal};
use crate::notifications::{enqueue, TemplateVars};

#[derive(Deserialize)]
pub struct ListStudentsQuery {
    pub exclude_room_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub struct CreateEnrollmentRequest {
    pub student_id: Uuid,
}

#[derive(Serialize)]
pub struct ApiMessage {
    pub message: &'static str,
    pub code: &'static str,
}

/// The error answer of the staff enrolment routes: the old `{message, code}`,
/// or a seat refusal of a course series (AF-024 phase C) with its fields
/// (`already_in_series` carries the student's series for «نقل»).
#[derive(Debug)]
pub enum EnrollError {
    Msg(StatusCode, &'static str, &'static str),
    Seat(SeatRefusal),
}

impl From<(StatusCode, Json<ApiMessage>)> for EnrollError {
    fn from((status, Json(m)): (StatusCode, Json<ApiMessage>)) -> Self {
        EnrollError::Msg(status, m.code, m.message)
    }
}

impl From<SeatRefusal> for EnrollError {
    fn from(r: SeatRefusal) -> Self {
        EnrollError::Seat(r)
    }
}

impl From<SeatError> for EnrollError {
    fn from(e: SeatError) -> Self {
        match e {
            SeatError::Refused(r) => EnrollError::Seat(r),
            SeatError::Db(e) => {
                tracing::error!(error = %e, "enrolment: database error");
                server_error_msg().into()
            }
        }
    }
}

impl axum::response::IntoResponse for EnrollError {
    fn into_response(self) -> axum::response::Response {
        match self {
            EnrollError::Msg(status, code, message) => (status, Json(ApiMessage { message, code })).into_response(),
            EnrollError::Seat(r) => r.into_response(),
        }
    }
}

/// The `{message, code}` answer of a seat refusal (routes whose body has no
/// other fields: join, share links).
pub fn seat_message(r: &SeatRefusal) -> (StatusCode, Json<ApiMessage>) {
    (r.status, Json(ApiMessage { message: r.message, code: r.code }))
}

/// The course of a room (`None` for a free halaqah or no such room).
async fn room_course(db: &sqlx::PgPool, room_id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    let row: Option<Option<Uuid>> = sqlx::query_scalar("SELECT course_id FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(db)
        .await?;
    Ok(row.flatten())
}

pub async fn list_students(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(params): Query<ListStudentsQuery>,
) -> Result<Json<Vec<StudentOption>>, Refused> {
    authz::require(auth.actor(), Permission::StudentsList)?;

    // Available-for-room listing (exclude_room_id), for direct enrolment:
    // the admin every student; AF-019 phase 5, a supervisor the students of
    // her scope, for a halaqah of her scope (`supervisor_manage`). Teachers
    // invite via share link.
    if let Some(rid) = params.exclude_room_id {
        authz::check(auth.actor(), Permission::EnrollDirect)?;
        let not_in_room = "NOT EXISTS (SELECT 1 FROM enrollments e WHERE e.student_id = u.id \
             AND e.room_id = $1 AND e.status IN ('approved', 'pending'))";
        let students = match auth.role {
            Role::Admin | Role::PlatformStaff => {
                sqlx::query_as::<_, StudentOption>(&format!(
                    "SELECT u.id, u.name FROM users u \
                     WHERE u.role = 'student'::user_role AND {not_in_room} \
                     ORDER BY u.name ASC"
                ))
                .bind(rid)
                .fetch_all(&state.db)
                .await
            }
            Role::Supervisor => {
                let teacher: Option<Uuid> = sqlx::query_scalar("SELECT teacher_id FROM rooms WHERE id = $1")
                    .bind(rid)
                    .fetch_optional(&state.db)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                let teacher = teacher.ok_or(StatusCode::NOT_FOUND)?;
                authz::check_room(&state.db, auth.actor(), Permission::EnrollDirect, teacher).await?;
                sqlx::query_as::<_, StudentOption>(&format!(
                    "SELECT u.id, u.name FROM users u \
                     WHERE u.role = 'student'::user_role AND {} AND {not_in_room} \
                     ORDER BY u.name ASC",
                    authz::students_in_scope_sql("u.id", "$2")
                ))
                .bind(rid)
                .bind(auth.id)
                .fetch_all(&state.db)
                .await
            }
            // Refused above (EnrollDirect).
            Role::Teacher | Role::Student => return Err(StatusCode::FORBIDDEN.into()),
        }
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        Ok(Json(students))
    } else {
        let students = match auth.role {
            Role::Admin | Role::PlatformStaff => {
                sqlx::query_as::<_, StudentOption>(
                    "SELECT id, name FROM users WHERE role = 'student'::user_role ORDER BY name ASC",
                )
                .fetch_all(&state.db)
                .await
            }
            // AF-019 (S1): a teacher lists only her own students.
            Role::Teacher => {
                sqlx::query_as::<_, StudentOption>(&format!(
                    "SELECT u.id, u.name FROM users u \
                     WHERE u.role = 'student'::user_role AND {} \
                     ORDER BY u.name ASC",
                    authz::students_of_teachers_sql("u.id", "$1")
                ))
                .bind(auth.id)
                .fetch_all(&state.db)
                .await
            }
            // AF-019 phase 4: a supervisor lists her own students and her
            // teachers' (study 6.3).
            Role::Supervisor => {
                sqlx::query_as::<_, StudentOption>(&format!(
                    "SELECT u.id, u.name FROM users u \
                     WHERE u.role = 'student'::user_role AND {} \
                     ORDER BY u.name ASC",
                    authz::students_in_scope_sql("u.id", "$1")
                ))
                .bind(auth.id)
                .fetch_all(&state.db)
                .await
            }
            // Refused above (StudentsList).
            Role::Student => return Err(StatusCode::FORBIDDEN.into()),
        }
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        Ok(Json(students))
    }
}

pub async fn enrollment_count(
    State(state): State<AppState>,
    _auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Result<Json<EnrollmentCountResponse>, StatusCode> {
    let row: Option<(i32,)> = sqlx::query_as("SELECT max_students FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((max_students,)) = row else {
        return Err(StatusCode::NOT_FOUND);
    };

    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM enrollments WHERE room_id = $1 AND status = 'approved'",
    )
    .bind(room_id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(EnrollmentCountResponse {
        count,
        max: max_students,
    }))
}

pub async fn list_enrollments(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Result<Json<Vec<EnrollmentPublic>>, StatusCode> {
    let room: Option<(Uuid,)> = sqlx::query_as("SELECT teacher_id FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((teacher_id,)) = room else {
        return Err(StatusCode::NOT_FOUND);
    };

    // AF-019 phase 4: her supervisor sees the lists; outside a supervisor's
    // scope 404.
    authz::check_room(&state.db, auth.actor(), Permission::EnrollmentsView, teacher_id)
        .await
        .map_err(Refused::status)?;

    let rows = sqlx::query_as::<_, EnrollmentPublic>(
        "SELECT e.id, e.student_id, u.name AS student_name, e.enrolled_at \
         FROM enrollments e \
         INNER JOIN users u ON u.id = e.student_id \
         WHERE e.room_id = $1 AND e.status = 'approved' \
         ORDER BY e.enrolled_at ASC",
    )
    .bind(room_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(rows))
}

/// `POST /api/rooms/{room_id}/enrollments {student_id}`: direct enrolment
/// by the admin or a supervisor in scope. A course series (AF-024 phase C)
/// follows the seat rules: capacity under the lock, one series per student
/// (`already_in_series` with her series, for «نقل»), confirmed series only,
/// refused once the course is read-only. Staff add at any time, also after
/// the registration window (late students, owner question 10).
pub async fn create_enrollment(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
    Json(req): Json<CreateEnrollmentRequest>,
) -> Result<(StatusCode, Json<EnrollmentPublic>), EnrollError> {
    direct_add_allowed(&state, &auth, req.student_id).await?;
    if room_course(&state.db, room_id).await.map_err(|_| server_error_msg())?.is_some() {
        return create_course_enrollment(&state, &auth, room_id, req.student_id).await;
    }
    Ok(create_free_enrollment(&state, &auth, room_id, req).await?)
}

/// Who may enrol whom directly (unchanged rules of the route).
async fn direct_add_allowed(
    state: &AppState,
    auth: &AuthenticatedUser,
    student_id: Uuid,
) -> Result<(), (StatusCode, Json<ApiMessage>)> {
    let req = CreateEnrollmentRequest { student_id };
    // Direct enrollment of existing accounts: the admin; AF-019 phase 5, a
    // supervisor for a student of her scope into a halaqah of her scope
    // (`supervisor_manage`). Teachers invite via share link.
    match authz::check(auth.actor(), Permission::EnrollDirect) {
        Ok(()) => {}
        Err(authz::Denial::Disabled) => return Err(refused_msg(Refused::Disabled)),
        Err(authz::Denial::Forbidden | authz::Denial::Hidden) => {
            return Err((
                StatusCode::FORBIDDEN,
                Json(ApiMessage {
                    message:
                        "إضافة الطالبات مباشرة متاحة للإدارة فقط. ادعي طالباتكِ عبر رابط الحلقات.",
                    code: "teacher_enroll_forbidden",
                }),
            ));
        }
    }
    // A supervisor cannot learn that a student outside her scope exists.
    authz::check_enroll_student(&state.db, auth.actor(), req.student_id)
        .await
        .map_err(|s| refused_msg(Refused::Status(s)))?;

    let is_student: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = $1 AND role = 'student'::user_role)",
    )
    .bind(req.student_id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMessage {
                message: "خطأ في الخادم",
                code: "server_error",
            }),
        )
    })?;

    if !is_student {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "المستخدم ليس طالبًا",
                code: "not_student",
            }),
        ));
    }

    Ok(())
}

/// A course series: the seat rules of phase C, then the same answer.
async fn create_course_enrollment(
    state: &AppState,
    auth: &AuthenticatedUser,
    room_id: Uuid,
    student_id: Uuid,
) -> Result<(StatusCode, Json<EnrollmentPublic>), EnrollError> {
    let teacher_id: Uuid = sqlx::query_scalar("SELECT teacher_id FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| server_error_msg())?
        .ok_or_else(|| move_error(StatusCode::NOT_FOUND, "not_found", "غير موجود"))?;
    authz::check_room(&state.db, auth.actor(), Permission::EnrollDirect, teacher_id)
        .await
        .map_err(refused_msg)?;
    let mut tx = state.db.begin().await.map_err(|_| server_error_msg())?;
    let seat = registration::staff_add(&mut tx, student_id, room_id, Utc::now()).await?;
    let row = sqlx::query_as::<_, EnrollmentPublic>(
        "SELECT e.id, e.student_id, u.name AS student_name, e.enrolled_at          FROM enrollments e INNER JOIN users u ON u.id = e.student_id WHERE e.id = $1",
    )
    .bind(seat.enrollment_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| server_error_msg())?;
    tx.commit().await.map_err(|_| server_error_msg())?;
    crate::services::product_events::track(
        &state.db,
        "student_enrolled",
        Some(auth.id),
        Some(auth.role.key()),
        serde_json::json!({ "room_id": room_id, "via": "teacher_added" }),
    )
    .await;
    Ok((StatusCode::CREATED, Json(row)))
}

/// A free halaqah: the route as it was.
async fn create_free_enrollment(
    state: &AppState,
    auth: &AuthenticatedUser,
    room_id: Uuid,
    req: CreateEnrollmentRequest,
) -> Result<(StatusCode, Json<EnrollmentPublic>), (StatusCode, Json<ApiMessage>)> {
    let mut tx = state.db.begin().await.map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMessage {
                message: "خطأ في الخادم",
                code: "server_error",
            }),
        )
    })?;

    let room_row: Option<(Uuid, i32)> = sqlx::query_as(
        "SELECT teacher_id, max_students FROM rooms WHERE id = $1 FOR UPDATE",
    )
    .bind(room_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMessage {
                message: "خطأ في الخادم",
                code: "server_error",
            }),
        )
    })?;

    let Some((teacher_id, max_students)) = room_row else {
        let _ = tx.rollback().await;
        return Err((
            StatusCode::NOT_FOUND,
            Json(ApiMessage {
                message: "غير موجود",
                code: "not_found",
            }),
        ));
    };

    if let Err(refused) =
        authz::check_room(&state.db, auth.actor(), Permission::EnrollDirect, teacher_id).await
    {
        let _ = tx.rollback().await;
        return Err(refused_msg(refused));
    }

    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM enrollments WHERE room_id = $1 AND status = 'approved'",
    )
    .bind(room_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMessage {
                message: "خطأ في الخادم",
                code: "server_error",
            }),
        )
    })?;

    if count >= max_students as i64 {
        let _ = tx.rollback().await;
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "الغرفة ممتلئة",
                code: "room_full",
            }),
        ));
    }

    let enrollment_id = Uuid::new_v4();

    let insert = sqlx::query(
        "INSERT INTO enrollments (id, room_id, student_id, status, enrolled_via) \
         VALUES ($1, $2, $3, 'approved', 'teacher_added')",
    )
    .bind(enrollment_id)
    .bind(room_id)
    .bind(req.student_id)
    .execute(&mut *tx)
    .await;

    if let Err(e) = insert {
        let _ = tx.rollback().await;
        if let Some(db) = e.as_database_error() {
            if db.code().as_deref() == Some("23505") {
                return Err((
                    StatusCode::CONFLICT,
                    Json(ApiMessage {
                        message: "الطالب مسجل بالفعل",
                        code: "duplicate_enrollment",
                    }),
                ));
            }
        }
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMessage {
                message: "خطأ في الخادم",
                code: "server_error",
            }),
        ));
    }

    sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended) \
         SELECT s.id, $1, false FROM sessions s \
         WHERE s.room_id = $2 AND s.status = 'scheduled'::session_status \
         ON CONFLICT (session_id, student_id) DO NOTHING",
    )
    .bind(req.student_id)
    .bind(room_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMessage {
                message: "خطأ في الخادم",
                code: "server_error",
            }),
        )
    })?;

    crate::google::sync::enqueue_room_attendees_sync(&mut *tx, room_id, crate::google::SendUpdates::All)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiMessage {
                    message: "خطأ في الخادم",
                    code: "server_error",
                }),
            )
        })?;

    let row = sqlx::query_as::<_, EnrollmentPublic>(
        "SELECT e.id, e.student_id, u.name AS student_name, e.enrolled_at \
         FROM enrollments e \
         INNER JOIN users u ON u.id = e.student_id \
         WHERE e.id = $1",
    )
    .bind(enrollment_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMessage {
                message: "خطأ في الخادم",
                code: "server_error",
            }),
        )
    })?;

    tx.commit().await.map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMessage {
                message: "خطأ في الخادم",
                code: "server_error",
            }),
        )
    })?;

    crate::services::product_events::track(
        &state.db,
        "student_enrolled",
        Some(auth.id),
        Some(auth.role.key()),
        serde_json::json!({
            "room_id": room_id,
            "via": "teacher_added",
        }),
    )
    .await;

    Ok((StatusCode::CREATED, Json(row)))
}

/// AF-024 phase E: a finished or archived مقرر is read-only, its
/// enrolments included (`409 course_read_only`). `true` when the room is a
/// series of such a course.
async fn course_read_only(db: &sqlx::PgPool, room_id: Uuid) -> Result<bool, sqlx::Error> {
    let Some(course_id) = room_course(db, room_id).await? else { return Ok(false) };
    Ok(crate::courses::load(db, course_id)
        .await?
        .is_some_and(|c| crate::courses::read_only(&c, Utc::now())))
}

fn read_only_message() -> (StatusCode, Json<ApiMessage>) {
    (
        StatusCode::CONFLICT,
        Json(ApiMessage {
            message: "انتهى المقرر أو أُرشف: لا تُغيَّر تسجيلاته",
            code: crate::courses::CODE_COURSE_READ_ONLY,
        }),
    )
}

/// `DELETE /api/rooms/{room_id}/enrollments/{enrollment_id}`: a student
/// leaves a halaqah by staff hand. Fix pass 1 (findings 6, 9): on a course
/// series, refused in a read-only مقرر (`course_read_only`) and, from
/// `registration_opens_at` on, to the أميرة herself (`use_supervisor`: the
/// admin or her مشرفة removes); the student and the room are locked as on
/// every seat path, and an `enrollment_removed` audit row is written. Her
/// attendance rows go only from حلقات that have not ended (one transaction).
pub async fn delete_enrollment(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path((room_id, enrollment_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, EnrollError> {
    let not_found = || move_error(StatusCode::NOT_FOUND, "not_found", "غير موجود");
    let room: Option<(Uuid, Option<Uuid>)> = sqlx::query_as("SELECT teacher_id, course_id FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| server_error_msg())?;
    let Some((teacher_id, course_id)) = room else {
        return Err(not_found());
    };

    // AF-019 phase 2: `403 permission_disabled` when her switch is off.
    authz::check_room(&state.db, auth.actor(), Permission::EnrollmentsManage, teacher_id)
        .await
        .map_err(refused_msg)?;

    let now = Utc::now();
    if let Some(course_id) = course_id {
        let course = crate::courses::load(&state.db, course_id)
            .await
            .map_err(|_| server_error_msg())?
            .ok_or_else(not_found)?;
        if crate::courses::read_only(&course, now) {
            return Err(move_error(
                StatusCode::CONFLICT,
                crate::courses::CODE_COURSE_READ_ONLY,
                "المقرر منتهٍ أو مؤرشف",
            ));
        }
        if crate::courses::locked_actor(auth.actor(), teacher_id) && crate::courses::series_locked_for_teacher(&course, now) {
            return Err(move_error(
                StatusCode::FORBIDDEN,
                "use_supervisor",
                "بعد بدء التسجيل تُخرج مشرفةُ الأميرات أو الإدارةُ الطالبةَ من الحلقات؛ تواصلي مع مشرفتكِ",
            ));
        }
    }

    let enrolled: Option<(Uuid, String, String, String, String)> = sqlx::query_as(
        "SELECT e.student_id, u.name, u.email, u.preferred_language, r.name \
         FROM enrollments e \
         JOIN users u ON u.id = e.student_id \
         JOIN rooms r ON r.id = e.room_id \
         WHERE e.id = $1 AND e.room_id = $2 AND e.status = 'approved'",
    )
    .bind(enrollment_id)
    .bind(room_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| server_error_msg())?;

    let Some((student_id, student_name, student_email, preferred_language, room_name)) = enrolled else {
        return Err(not_found());
    };

    let mut tx = state.db.begin().await.map_err(|_| server_error_msg())?;
    if course_id.is_some() {
        // The order of every seat path: the student, then the room.
        registration::lock_student(&mut tx, student_id).await?;
        registration::lock_rooms(&mut tx, &[room_id]).await.map_err(|_| server_error_msg())?;
    }
    let result = sqlx::query("DELETE FROM enrollments WHERE id = $1 AND room_id = $2")
        .bind(enrollment_id)
        .bind(room_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| server_error_msg())?;
    if result.rows_affected() == 0 {
        return Err(not_found());
    }
    registration::drop_seat_rows(&mut tx, student_id, room_id, now)
        .await
        .map_err(|_| server_error_msg())?;
    crate::google::sync::enqueue_room_attendees_sync(&mut *tx, room_id, crate::google::SendUpdates::All)
        .await
        .map_err(|_| server_error_msg())?;
    if course_id.is_some() {
        crate::audit::record(
            &mut tx,
            crate::audit::Who::from(&auth),
            crate::audit::Action::EnrollmentRemoved,
            crate::audit::Target::user(student_id, &student_email),
            serde_json::json!({ "student_id": student_id, "room_id": room_id }),
            crate::audit::known_ip(ip),
        )
        .await
        .map_err(|_| server_error_msg())?;
    }
    tx.commit().await.map_err(|_| server_error_msg())?;

    if auth.id != student_id {
        let base = state.config.app_base_url.trim_end_matches('/');
        let vars = TemplateVars::new()
            .with("name", student_name)
            .with("room_name", room_name)
            .with("app_url", format!("{base}/rooms"));
        let _ = enqueue(
            &state.db,
            &state.config,
            "enrollment_removed",
            &preferred_language,
            &student_email,
            Some(student_id),
            vars,
        )
        .await;
    }

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct MoveEnrollmentRequest {
    pub to_room_id: Uuid,
}

/// The new enrolment after a move.
#[derive(Serialize)]
pub struct MovedEnrollment {
    pub id: Uuid,
    pub room_id: Uuid,
    pub from_room_id: Uuid,
    pub student_id: Uuid,
    pub student_name: String,
    pub enrolled_at: DateTime<Utc>,
    /// AF-046: the move went from a series of one مقرر to a series of
    /// another (the dialog warns that her attendance share starts again).
    pub course_changed: bool,
}

fn move_error(status: StatusCode, code: &'static str, message: &'static str) -> EnrollError {
    EnrollError::Msg(status, code, message)
}

/// `POST /api/rooms/{room_id}/enrollments/{enrollment_id}/move` `{to_room_id}`
/// (AF-019 phase 5, study 9.2): moves an approved student to another active
/// halaqah. The admin across any halaqat; a supervisor when both halaqat are
/// in her scope (`supervisor_manage`; 404 outside it); never a teacher.
///
/// One transaction: the student row, both halaqat (in id order) and the
/// enrolment locked (AF-024 phase C: the same order as every seat request).
/// The old enrolment ends as a removal does (the row is deleted, with her
/// attendance rows of upcoming sessions there); the new one is approved, with
/// attendance rows for the upcoming sessions of the new halaqah. Calendar
/// guests of both halaqat are resynced through the outbox, and
/// `enrollment_moved` is audited. Refusals: 400 `same_room`; 409
/// `enrollment_not_approved`, `room_inactive`, `already_enrolled` (approved or
/// pending there), `room_full`. Into a course series (phase C): the move keeps
/// her in one series of that course (`already_in_series` when she holds
/// another seat there), `series_full`, `series_not_confirmed`, and
/// `course_read_only` when either course is finished or archived. Staff move
/// at any time, also after the registration window (D16).
pub async fn move_enrollment(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path((room_id, enrollment_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<MoveEnrollmentRequest>,
) -> Result<Json<MovedEnrollment>, EnrollError> {
    let not_found = || move_error(StatusCode::NOT_FOUND, "not_found", "غير موجود");
    let teacher_of = |id: Uuid| {
        let db = state.db.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>("SELECT teacher_id FROM rooms WHERE id = $1")
                .bind(id)
                .fetch_optional(&db)
                .await
                .map_err(|_| server_error_msg())
        }
    };
    let from_teacher = teacher_of(room_id).await?.ok_or_else(not_found)?;
    authz::check_room(&state.db, auth.actor(), Permission::EnrollmentMove, from_teacher)
        .await
        .map_err(refused_msg)?;
    if req.to_room_id == room_id {
        return Err(move_error(
            StatusCode::BAD_REQUEST,
            "same_room",
            "الطالبة في هذه الحلقات",
        ));
    }
    let to_teacher = teacher_of(req.to_room_id).await?.ok_or_else(not_found)?;
    authz::check_room(&state.db, auth.actor(), Permission::EnrollmentMove, to_teacher)
        .await
        .map_err(refused_msg)?;

    let mut tx = state.db.begin().await.map_err(|_| server_error_msg())?;
    // The student first (her id does not change), then both halaqat in a
    // fixed order, then the enrolment.
    let student_of: Option<Uuid> =
        sqlx::query_scalar("SELECT student_id FROM enrollments WHERE id = $1 AND room_id = $2")
            .bind(enrollment_id)
            .bind(room_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| server_error_msg())?;
    let Some(student_of) = student_of else {
        return Err(not_found());
    };
    registration::lock_student(&mut tx, student_of).await?;
    let rooms = registration::lock_rooms(&mut tx, &[room_id, req.to_room_id])
        .await
        .map_err(|_| server_error_msg())?;
    let (Some(from_room), Some(to_room)) = (
        rooms.iter().find(|r| r.id == room_id).cloned(),
        rooms.iter().find(|r| r.id == req.to_room_id).cloned(),
    ) else {
        return Err(not_found());
    };
    let max_students = to_room.max_students;
    let target_active = to_room.is_active;
    let course_changed = matches!((from_room.course_id, to_room.course_id), (Some(a), Some(b)) if a != b);
    let enrolment: Option<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT e.student_id, e.status, u.name, u.email FROM enrollments e \
         INNER JOIN users u ON u.id = e.student_id \
         WHERE e.id = $1 AND e.room_id = $2 FOR UPDATE OF e",
    )
    .bind(enrollment_id)
    .bind(room_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| server_error_msg())?;
    let Some((student_id, status, student_name, student_email)) = enrolment else {
        return Err(not_found());
    };
    if status != "approved" {
        return Err(move_error(
            StatusCode::CONFLICT,
            "enrollment_not_approved",
            "تسجيل الطالبة لم يُقبل بعد",
        ));
    }
    if !target_active {
        return Err(move_error(StatusCode::CONFLICT, "room_inactive", "الحلقات مؤرشفة"));
    }
    let there: Option<String> =
        sqlx::query_scalar("SELECT status FROM enrollments WHERE room_id = $1 AND student_id = $2 FOR UPDATE")
            .bind(req.to_room_id)
            .bind(student_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| server_error_msg())?;
    match there.as_deref() {
        Some("approved") | Some("pending") => {
            return Err(move_error(
                StatusCode::CONFLICT,
                "already_enrolled",
                "الطالبة مسجّلة في تلك الحلقات",
            ));
        }
        // An old rejection there is replaced by the move.
        Some(_) => {
            sqlx::query("DELETE FROM enrollments WHERE room_id = $1 AND student_id = $2")
                .bind(req.to_room_id)
                .bind(student_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| server_error_msg())?;
        }
        None => {}
    }
    // AF-024 phase C: the course rules of both halaqat.
    registration::move_rules(&mut tx, student_id, enrollment_id, &from_room, &to_room, Utc::now()).await?;
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM enrollments WHERE room_id = $1 AND status = 'approved'",
    )
    .bind(req.to_room_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| server_error_msg())?;
    if count >= max_students as i64 {
        if to_room.course_id.is_some() {
            return Err(registration::series_full().into());
        }
        return Err(move_error(StatusCode::CONFLICT, "room_full", "الحلقات ممتلئة"));
    }

    // The old enrolment ends as a removal does.
    sqlx::query("DELETE FROM enrollments WHERE id = $1")
        .bind(enrollment_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| server_error_msg())?;
    // Fix pass 1 (finding 9): her rows on ended or resolved حلقات stay.
    registration::drop_seat_rows(&mut tx, student_id, room_id, Utc::now())
        .await
        .map_err(|_| server_error_msg())?;
    // The new one, approved (`enrolled_via` keeps its CHECK values: staff
    // added her).
    let (new_id, enrolled_at): (Uuid, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO enrollments (room_id, student_id, status, enrolled_via) \
         VALUES ($1, $2, 'approved', 'teacher_added') RETURNING id, enrolled_at",
    )
    .bind(req.to_room_id)
    .bind(student_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| registration::map_unique(e, registration::Asker::Staff))?;
    sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended) \
         SELECT s.id, $1, false FROM sessions s \
         WHERE s.room_id = $2 AND s.status = 'scheduled'::session_status \
         ON CONFLICT (session_id, student_id) DO NOTHING",
    )
    .bind(student_id)
    .bind(req.to_room_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| server_error_msg())?;
    for room in [room_id, req.to_room_id] {
        crate::google::sync::enqueue_room_attendees_sync(&mut *tx, room, crate::google::SendUpdates::All)
            .await
            .map_err(|_| server_error_msg())?;
    }
    crate::audit::record(
        &mut tx,
        crate::audit::Who::from(&auth),
        crate::audit::Action::EnrollmentMoved,
        crate::audit::Target::user(student_id, &student_email),
        serde_json::json!({
            "student_id": student_id,
            "from_room_id": room_id,
            "to_room_id": req.to_room_id,
        }),
        crate::audit::known_ip(ip),
    )
    .await
    .map_err(|_| server_error_msg())?;
    tx.commit().await.map_err(|_| server_error_msg())?;

    Ok(Json(MovedEnrollment {
        id: new_id,
        room_id: req.to_room_id,
        from_room_id: room_id,
        student_id,
        student_name,
        enrolled_at,
        course_changed,
    }))
}

/// A refused approval or rejection: the unchanged `forbidden` message,
/// `permission_disabled` when the teacher's switch is off (AF-019 phase 2),
/// `not_found` outside a supervisor's scope (phase 4).
fn refused_msg(r: Refused) -> (StatusCode, Json<ApiMessage>) {
    let message = match r {
        Refused::Disabled => authz::PERMISSION_DISABLED_MESSAGE,
        Refused::Status(StatusCode::NOT_FOUND) => "غير موجود",
        Refused::Status(StatusCode::FORBIDDEN) => "غير مصرح",
        Refused::Status(_) => return server_error_msg(),
    };
    (r.status(), Json(ApiMessage { message, code: r.code() }))
}

fn server_error_msg() -> (StatusCode, Json<ApiMessage>) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ApiMessage {
            message: "خطأ في الخادم",
            code: "server_error",
        }),
    )
}

pub enum EnrollOutcome {
    Created { status: String },
    AlreadyEnrolled { status: String },
}

pub enum EnrollStudentError {
    NotFound,
    RoomNotAvailable,
    EnrollmentClosed,
    RoomFull,
    /// AF-024 phase C: a course series refused the seat.
    Course(SeatRefusal),
    Db(sqlx::Error),
}

/// A student enrols herself (`POST /api/rooms/{id}/join`, share links). A free
/// halaqah keeps its rules exactly. A course series (AF-024 phase C) goes
/// through [`registration::subscribe`]: inside the registration window, no
/// approval (an invite link's auto-approve changes nothing), one series per
/// student, `series_full`; the confirmation e-mail is queued in the same
/// transaction. Her own row in the room (any status) answers
/// `AlreadyEnrolled`, as before, so a link to her series still opens it after
/// the window.
pub async fn enroll_student(
    tx: &mut Transaction<'_, Postgres>,
    config: &AppConfig,
    room_id: Uuid,
    student_id: Uuid,
    force_approved: bool,
    enrolled_via: &str,
) -> Result<EnrollOutcome, EnrollStudentError> {
    let course: Option<Option<Uuid>> = sqlx::query_scalar("SELECT course_id FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(EnrollStudentError::Db)?;
    match course {
        None => return Err(EnrollStudentError::NotFound),
        Some(Some(_)) => return enroll_in_series(tx, config, room_id, student_id, enrolled_via).await,
        Some(None) => {}
    }
    let room_row: Option<(Uuid, i32, bool, bool, bool, bool)> = sqlx::query_as(
        "SELECT teacher_id, max_students, is_active, is_public, enrollment_open, requires_approval \
         FROM rooms WHERE id = $1 FOR UPDATE",
    )
    .bind(room_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(EnrollStudentError::Db)?;

    let Some((_, max_students, is_active, is_public, enrollment_open, requires_approval)) = room_row else {
        return Err(EnrollStudentError::NotFound);
    };

    if !is_active || !is_public {
        return Err(EnrollStudentError::RoomNotAvailable);
    }

    if !enrollment_open {
        return Err(EnrollStudentError::EnrollmentClosed);
    }

    let existing: Option<(String,)> = sqlx::query_as(
        "SELECT status FROM enrollments WHERE room_id = $1 AND student_id = $2",
    )
    .bind(room_id)
    .bind(student_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(EnrollStudentError::Db)?;

    if let Some((status,)) = existing {
        return Ok(EnrollOutcome::AlreadyEnrolled { status });
    }

    let approved_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM enrollments WHERE room_id = $1 AND status = 'approved'",
    )
    .bind(room_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(EnrollStudentError::Db)?;

    if approved_count >= max_students as i64 {
        return Err(EnrollStudentError::RoomFull);
    }

    let status = if force_approved || !requires_approval {
        "approved"
    } else {
        "pending"
    };
    let enrollment_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO enrollments (id, room_id, student_id, status, enrolled_via) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(enrollment_id)
    .bind(room_id)
    .bind(student_id)
    .bind(status)
    .bind(enrolled_via)
    .execute(&mut **tx)
    .await
    .map_err(EnrollStudentError::Db)?;

    if status == "approved" {
        let _ = sqlx::query(
            "INSERT INTO session_attendance (session_id, student_id, attended) \
             SELECT s.id, $1, false FROM sessions s \
             WHERE s.room_id = $2 AND s.status::text = 'scheduled' \
             ON CONFLICT (session_id, student_id) DO NOTHING",
        )
        .bind(student_id)
        .bind(room_id)
        .execute(&mut **tx)
        .await;
        crate::google::sync::enqueue_room_attendees_sync(&mut **tx, room_id, crate::google::SendUpdates::All)
            .await
            .map_err(EnrollStudentError::Db)?;
    }

    Ok(EnrollOutcome::Created {
        status: status.to_string(),
    })
}

async fn enroll_in_series(
    tx: &mut Transaction<'_, Postgres>,
    config: &AppConfig,
    room_id: Uuid,
    student_id: Uuid,
    enrolled_via: &str,
) -> Result<EnrollOutcome, EnrollStudentError> {
    let existing: Option<String> =
        sqlx::query_scalar("SELECT status FROM enrollments WHERE room_id = $1 AND student_id = $2")
            .bind(room_id)
            .bind(student_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(EnrollStudentError::Db)?;
    if let Some(status) = existing {
        return Ok(EnrollOutcome::AlreadyEnrolled { status });
    }
    let now = Utc::now();
    match registration::subscribe(tx, student_id, room_id, enrolled_via, now).await {
        Ok(seat) => {
            enqueue_seat_mail(tx, config, SeatMail::Subscribed, seat.room_id, student_id, None, now)
                .await
                .map_err(EnrollStudentError::Db)?;
            Ok(EnrollOutcome::Created { status: "approved".to_string() })
        }
        Err(SeatError::Refused(r)) => Err(EnrollStudentError::Course(r)),
        Err(SeatError::Db(e)) => Err(EnrollStudentError::Db(e)),
    }
}

pub async fn notify_pending_enrollment_request(
    state: &AppState,
    room_id: Uuid,
    student_id: Uuid,
) {
    if let Ok(Some((teacher_id, teacher_name, teacher_email, preferred_language, room_name, student_name))) =
        sqlx::query_as::<_, (Uuid, String, String, String, String, String)>(
            "SELECT t.id, t.name, t.email, t.preferred_language, r.name, u.name \
             FROM rooms r \
             JOIN users t ON t.id = r.teacher_id \
             JOIN users u ON u.id = $1 \
             WHERE r.id = $2",
        )
        .bind(student_id)
        .bind(room_id)
        .fetch_optional(&state.db)
        .await
    {
        let base = state.config.app_base_url.trim_end_matches('/');
        let vars = TemplateVars::new()
            .with("name", teacher_name)
            .with("student_name", student_name)
            .with("room_name", room_name)
            .with("app_url", format!("{base}/rooms/{room_id}"));
        let _ = enqueue(
            &state.db,
            &state.config,
            "enrollment_requested",
            &preferred_language,
            &teacher_email,
            Some(teacher_id),
            vars,
        )
        .await;
    }
}

fn enroll_student_http_error(err: EnrollStudentError) -> (StatusCode, Json<ApiMessage>) {
    match err {
        EnrollStudentError::NotFound => (
            StatusCode::NOT_FOUND,
            Json(ApiMessage {
                message: "غير موجود",
                code: "not_found",
            }),
        ),
        EnrollStudentError::RoomNotAvailable => (
            StatusCode::FORBIDDEN,
            Json(ApiMessage {
                message: "الغرفة غير متاحة",
                code: "room_not_available",
            }),
        ),
        EnrollStudentError::EnrollmentClosed => (
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "التسجيل مغلق",
                code: "enrollment_closed",
            }),
        ),
        EnrollStudentError::RoomFull => (
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "الغرفة ممتلئة",
                code: "room_full",
            }),
        ),
        EnrollStudentError::Course(r) => seat_message(&r),
        EnrollStudentError::Db(_) => server_error_msg(),
    }
}

pub async fn my_enrollment(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Result<Json<MyEnrollmentStatus>, StatusCode> {
    let row: Option<(Uuid, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, status, enrolled_at FROM enrollments WHERE room_id = $1 AND student_id = $2",
    )
    .bind(room_id)
    .bind(auth.id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    match row {
        Some((id, status, at)) => Ok(Json(MyEnrollmentStatus {
            status: Some(status),
            enrollment_id: Some(id),
            enrolled_at: Some(at),
        })),
        None => Ok(Json(MyEnrollmentStatus {
            status: None,
            enrollment_id: None,
            enrolled_at: None,
        })),
    }
}

/// `DELETE /api/rooms/{room_id}/my-enrollment`: she leaves. A course series
/// (AF-024 phase C, D16): only inside the registration window
/// (`registration_not_open`, `registration_closed`; outside it only staff
/// remove her); a free halaqah as before.
pub async fn cancel_my_enrollment(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    match room_course(&state.db, room_id).await {
        Ok(Some(_)) => match leave_series(&state, auth.id, room_id).await {
            Ok(()) => StatusCode::NO_CONTENT.into_response(),
            Err(e) => e.into_response(),
        },
        Ok(None) => match cancel_free_enrollment(&state, &auth, room_id).await {
            Ok(s) => s.into_response(),
            Err(s) => s.into_response(),
        },
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// D16: she leaves her course series inside the window.
pub async fn leave_series(state: &AppState, student_id: Uuid, room_id: Uuid) -> Result<(), EnrollError> {
    let mut tx = state.db.begin().await.map_err(|_| server_error_msg())?;
    registration::leave(&mut tx, student_id, room_id, Utc::now()).await?;
    tx.commit().await.map_err(|_| server_error_msg())?;
    Ok(())
}

async fn cancel_free_enrollment(
    state: &AppState,
    auth: &AuthenticatedUser,
    room_id: Uuid,
) -> Result<StatusCode, StatusCode> {
    let enrollment: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, status::text FROM enrollments WHERE room_id = $1 AND student_id = $2",
    )
    .bind(room_id)
    .bind(auth.id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((enrollment_id, status)) = enrollment else {
        return Err(StatusCode::NOT_FOUND);
    };

    if status != "pending" && status != "approved" {
        return Err(StatusCode::BAD_REQUEST);
    }

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    sqlx::query("DELETE FROM enrollments WHERE id = $1")
        .bind(enrollment_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if status == "approved" {
        crate::google::sync::enqueue_room_attendees_sync(&mut *tx, room_id, crate::google::SendUpdates::All)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    tx.commit()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Fix pass 1 (finding 9): only the rows of حلقات still to come go.
    if status == "approved" {
        if let Ok(mut conn) = state.db.acquire().await {
            let _ = registration::drop_seat_rows(&mut conn, auth.id, room_id, Utc::now()).await;
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

pub async fn join_room(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Result<(StatusCode, Json<JoinResult>), (StatusCode, Json<ApiMessage>)> {
    if !auth.can(Permission::RoomJoin) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ApiMessage {
                message: "هذا الإجراء للطلاب فقط",
                code: "students_only",
            }),
        ));
    }

    // AF-024: no subscribing while the university e-mail check is pending.
    crate::api::handlers::university_email::refuse_if_pending(&state, &auth, room_id)
        .await
        .map_err(|g| (g.status, Json(ApiMessage { message: g.message, code: g.code })))?;

    let mut tx = state.db.begin().await.map_err(|_| server_error_msg())?;

    let outcome = enroll_student(&mut tx, &state.config, room_id, auth.id, false, "self_join")
        .await
        .map_err(enroll_student_http_error)?;

    let (status, created) = match outcome {
        EnrollOutcome::Created { status } => (status, true),
        EnrollOutcome::AlreadyEnrolled { status } => {
            let _ = tx.rollback().await;
            let (code, msg): (&'static str, &'static str) = match status.as_str() {
                "approved" => ("already_enrolled", "أنت مسجل بالفعل"),
                "pending" => ("already_pending", "طلبك قيد المراجعة"),
                "rejected" => ("previously_rejected", "تم رفض طلبك سابقًا"),
                _ => ("already_enrolled", "أنت مسجل بالفعل"),
            };
            return Err((StatusCode::CONFLICT, Json(ApiMessage { message: msg, code })));
        }
    };

    tx.commit().await.map_err(|_| server_error_msg())?;

    if created && status == "pending" {
        notify_pending_enrollment_request(&state, room_id, auth.id).await;
    }

    if created && status == "approved" {
        crate::services::product_events::track(
            &state.db,
            "student_enrolled",
            Some(auth.id),
            Some(auth.role.key()),
            serde_json::json!({
                "room_id": room_id,
                "via": "self_join",
            }),
        )
        .await;
    }

    let message = if status == "pending" {
        "تم إرسال طلب التحاق وبانتظار موافقة أميرة الحلقات".to_string()
    } else {
        "تم التسجيل بنجاح".to_string()
    };

    Ok((
        StatusCode::CREATED,
        Json(JoinResult {
            status,
            message,
        }),
    ))
}

pub async fn list_pending_enrollments(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Result<Json<Vec<EnrollmentWithStatus>>, StatusCode> {
    let room: Option<(Uuid,)> = sqlx::query_as("SELECT teacher_id FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((teacher_id,)) = room else {
        return Err(StatusCode::NOT_FOUND);
    };

    // AF-019 phase 4: her supervisor sees the lists; outside a supervisor's
    // scope 404.
    authz::check_room(&state.db, auth.actor(), Permission::EnrollmentsView, teacher_id)
        .await
        .map_err(Refused::status)?;

    let rows = sqlx::query_as::<_, EnrollmentWithStatus>(
        "SELECT e.id, e.student_id, u.name AS student_name, e.enrolled_at, e.status \
         FROM enrollments e INNER JOIN users u ON u.id = e.student_id \
         WHERE e.room_id = $1 AND e.status = 'pending' \
         ORDER BY e.enrolled_at ASC",
    )
    .bind(room_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(rows))
}

/// `PUT /api/rooms/{room_id}/enrollments/{id}/approve`. A course series has
/// no approval step (B10), but a pending row there (made before, or by hand)
/// is approved under the seat rules (AF-024 phase C): student and room
/// locked, capacity under the lock (`series_full`), never a second seat in the
/// course (`already_in_series`), refused once the course is read-only.
pub async fn approve_enrollment(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path((room_id, enrollment_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<EnrollmentPublic>, EnrollError> {
    if room_course(&state.db, room_id).await.map_err(|_| server_error_msg())?.is_some() {
        return approve_in_series(&state, &auth, room_id, enrollment_id).await;
    }
    Ok(approve_free_enrollment(&state, &auth, room_id, enrollment_id).await?)
}

async fn approve_in_series(
    state: &AppState,
    auth: &AuthenticatedUser,
    room_id: Uuid,
    enrollment_id: Uuid,
) -> Result<Json<EnrollmentPublic>, EnrollError> {
    let teacher_id: Uuid = sqlx::query_scalar("SELECT teacher_id FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| server_error_msg())?
        .ok_or_else(|| move_error(StatusCode::NOT_FOUND, "not_found", "غير موجود"))?;
    authz::check_room(&state.db, auth.actor(), Permission::EnrollmentsManage, teacher_id)
        .await
        .map_err(refused_msg)?;
    let mut tx = state.db.begin().await.map_err(|_| server_error_msg())?;
    registration::approve(&mut tx, room_id, enrollment_id, Utc::now()).await?;
    let row = sqlx::query_as::<_, EnrollmentPublic>(
        "SELECT e.id, e.student_id, u.name AS student_name, e.enrolled_at \
         FROM enrollments e INNER JOIN users u ON u.id = e.student_id WHERE e.id = $1",
    )
    .bind(enrollment_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| server_error_msg())?;
    tx.commit().await.map_err(|_| server_error_msg())?;
    Ok(Json(row))
}

async fn approve_free_enrollment(
    state: &AppState,
    auth: &AuthenticatedUser,
    room_id: Uuid,
    enrollment_id: Uuid,
) -> Result<Json<EnrollmentPublic>, (StatusCode, Json<ApiMessage>)> {
    let room: Option<(Uuid,)> = sqlx::query_as("SELECT teacher_id FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| server_error_msg())?;

    let Some((teacher_id,)) = room else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ApiMessage {
                message: "غير موجود",
                code: "not_found",
            }),
        ));
    };

    authz::check_room(&state.db, auth.actor(), Permission::EnrollmentsManage, teacher_id)
        .await
        .map_err(refused_msg)?;

    let current: Option<(String, Uuid, String)> = sqlx::query_as(
        "SELECT status, student_id, enrolled_via FROM enrollments WHERE id = $1 AND room_id = $2",
    )
    .bind(enrollment_id)
    .bind(room_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| server_error_msg())?;

    let Some((status, student_id, enrolled_via)) = current else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ApiMessage {
                message: "غير موجود",
                code: "not_found",
            }),
        ));
    };

    if status != "pending" {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "الطلب ليس قيد الانتظار",
                code: "not_pending",
            }),
        ));
    }

    let room_info: (i32,) = sqlx::query_as("SELECT max_students FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| server_error_msg())?;

    let approved_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM enrollments WHERE room_id = $1 AND status = 'approved'",
    )
    .bind(room_id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| server_error_msg())?;

    if approved_count >= room_info.0 as i64 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "الغرفة ممتلئة",
                code: "room_full",
            }),
        ));
    }

    let mut tx = state.db.begin().await.map_err(|_| server_error_msg())?;
    sqlx::query("UPDATE enrollments SET status = 'approved' WHERE id = $1")
        .bind(enrollment_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| server_error_msg())?;
    crate::google::sync::enqueue_room_attendees_sync(&mut *tx, room_id, crate::google::SendUpdates::All)
        .await
        .map_err(|_| server_error_msg())?;
    tx.commit().await.map_err(|_| server_error_msg())?;

    let _ = sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended) \
         SELECT s.id, $1, false FROM sessions s \
         WHERE s.room_id = $2 AND s.status::text = 'scheduled' \
         ON CONFLICT (session_id, student_id) DO NOTHING",
    )
    .bind(student_id)
    .bind(room_id)
    .execute(&state.db)
    .await;

    if let Ok(Some((student_name, student_email, preferred_language, room_name, teacher_name))) =
        sqlx::query_as::<_, (String, String, String, String, String)>(
            "SELECT u.name, u.email, u.preferred_language, r.name, t.name \
             FROM enrollments e \
             JOIN users u ON u.id = e.student_id \
             JOIN rooms r ON r.id = e.room_id \
             JOIN users t ON t.id = r.teacher_id \
             WHERE e.id = $1",
        )
        .bind(enrollment_id)
        .fetch_optional(&state.db)
        .await
    {
        let app_url = state.config.app_base_url.trim_end_matches('/').to_string();
        let vars = TemplateVars::new()
            .with("name", student_name)
            .with("room_name", room_name)
            .with("teacher_name", teacher_name)
            .with("app_url", app_url);
        let _ = enqueue(
            &state.db,
            &state.config,
            "enrollment_approved",
            &preferred_language,
            &student_email,
            Some(student_id),
            vars,
        )
        .await;
    }

    let row = sqlx::query_as::<_, EnrollmentPublic>(
        "SELECT e.id, e.student_id, u.name AS student_name, e.enrolled_at \
         FROM enrollments e INNER JOIN users u ON u.id = e.student_id WHERE e.id = $1",
    )
    .bind(enrollment_id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| server_error_msg())?;

    let via = if enrolled_via == "share_link" {
        "share_link"
    } else {
        "self_join"
    };
    crate::services::product_events::track(
        &state.db,
        "student_enrolled",
        Some(auth.id),
        Some(auth.role.key()),
        serde_json::json!({
            "room_id": room_id,
            "via": via,
        }),
    )
    .await;

    Ok(Json(row))
}

pub async fn reject_enrollment(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path((room_id, enrollment_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, (StatusCode, Json<ApiMessage>)> {
    let room: Option<(Uuid,)> = sqlx::query_as("SELECT teacher_id FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| server_error_msg())?;

    let Some((teacher_id,)) = room else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ApiMessage {
                message: "غير موجود",
                code: "not_found",
            }),
        ));
    };

    authz::check_room(&state.db, auth.actor(), Permission::EnrollmentsManage, teacher_id)
        .await
        .map_err(refused_msg)?;
    // AF-024 phase E: nothing changes in a read-only مقرر.
    if course_read_only(&state.db, room_id).await.map_err(|_| server_error_msg())? {
        return Err(read_only_message());
    }

    let current: Option<(String,)> = sqlx::query_as(
        "SELECT status FROM enrollments WHERE id = $1 AND room_id = $2",
    )
    .bind(enrollment_id)
    .bind(room_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| server_error_msg())?;

    let Some((status,)) = current else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ApiMessage {
                message: "غير موجود",
                code: "not_found",
            }),
        ));
    };

    if status != "pending" {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "الطلب ليس قيد الانتظار",
                code: "not_pending",
            }),
        ));
    }

    sqlx::query("UPDATE enrollments SET status = 'rejected' WHERE id = $1")
        .bind(enrollment_id)
        .execute(&state.db)
        .await
        .map_err(|_| server_error_msg())?;

    if let Ok(Some((student_id, student_name, student_email, preferred_language, room_name))) =
        sqlx::query_as::<_, (Uuid, String, String, String, String)>(
            "SELECT u.id, u.name, u.email, u.preferred_language, r.name \
             FROM enrollments e \
             JOIN users u ON u.id = e.student_id \
             JOIN rooms r ON r.id = e.room_id \
             WHERE e.id = $1",
        )
        .bind(enrollment_id)
        .fetch_optional(&state.db)
        .await
    {
        let app_url = state.config.app_base_url.trim_end_matches('/').to_string();
        let vars = TemplateVars::new()
            .with("name", student_name)
            .with("room_name", room_name)
            .with("app_url", app_url);
        let _ = enqueue(
            &state.db,
            &state.config,
            "enrollment_rejected",
            &preferred_language,
            &student_email,
            Some(student_id),
            vars,
        )
        .await;
    }

    Ok(StatusCode::NO_CONTENT)
}
