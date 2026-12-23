// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019 phase 4: supervision (study 6.1, 6.2, 9.2).
//!
//! **Assignment** (`UsersManage`): `GET /api/admin/supervision`
//! (each supervisor with her teachers, and the teachers with none) and
//! `PUT /api/admin/supervision/{teacher_id}` `{supervisor_id | null}`. Role
//! integrity is kept here, in the transaction of the write, with both user
//! rows locked: the left side must be a `teacher` (`400 not_a_teacher`), the
//! right side one who may supervise ([`authz::is_supervising_role`]: a
//! مشرفة الأميرات or, AF-065 phase 2, a مشرفة المنصة, who may name herself;
//! `400 not_a_supervisor`). Each change writes one
//! audit row: `supervisor_assigned`, `supervisor_changed` or
//! `supervisor_unassigned`, with `{from, to}`. The role endpoint and the staff
//! invitation use the same helpers.
//!
//! **Her view** (`SupervisionView`): `GET /api/supervision/teachers` (hers;
//! the admin all, or `?supervisor_id=`), `GET /api/supervision/teachers/{id}`
//! and `.../students`: the figures of study 6.2 and the students' contact
//! details. A teacher outside her scope answers 404. Scope is read from
//! `teacher_supervision` on every request.

use std::net::IpAddr;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::AppState;
use crate::audit;
use crate::authz::{self, Permission, Role};

// ------------------------------------------------------------------ writes

/// A supervisor as other answers name her.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SupervisorRef {
    pub id: Uuid,
    pub name: String,
}

/// The teacher's supervisor, if any.
pub async fn supervisor_of<'e, E>(
    db: E,
    teacher_id: Uuid,
) -> Result<Option<SupervisorRef>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT u.id, u.name FROM teacher_supervision ts INNER JOIN users u ON u.id = ts.supervisor_id \
         WHERE ts.teacher_id = $1",
    )
    .bind(teacher_id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(id, name)| SupervisorRef { id, name }))
}

fn change_action(from: Option<Uuid>, to: Option<Uuid>) -> Option<audit::Action> {
    match (from, to) {
        (None, None) => None,
        (Some(a), Some(b)) if a == b => None,
        (None, Some(_)) => Some(audit::Action::SupervisorAssigned),
        (Some(_), Some(_)) => Some(audit::Action::SupervisorChanged),
        (Some(_), None) => Some(audit::Action::SupervisorUnassigned),
    }
}

/// Writes the teacher's assignment `from` → `to` and its audit row. Nothing
/// when they are the same. The caller has checked and locked both users.
async fn write_assignment(
    conn: &mut PgConnection,
    auth: &AuthenticatedUser,
    ip: IpAddr,
    teacher_id: Uuid,
    teacher_label: &str,
    from: Option<Uuid>,
    to: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let Some(action) = change_action(from, to) else {
        return Ok(());
    };
    match to {
        Some(sup) => {
            sqlx::query(
                "INSERT INTO teacher_supervision (teacher_id, supervisor_id, assigned_by, assigned_at) \
                 VALUES ($1, $2, $3, now()) \
                 ON CONFLICT (teacher_id) DO UPDATE SET supervisor_id = EXCLUDED.supervisor_id, \
                 assigned_by = EXCLUDED.assigned_by, assigned_at = EXCLUDED.assigned_at",
            )
            .bind(teacher_id)
            .bind(sup)
            .bind(auth.id)
            .execute(&mut *conn)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM teacher_supervision WHERE teacher_id = $1")
                .bind(teacher_id)
                .execute(&mut *conn)
                .await?;
        }
    }
    audit::record(
        conn,
        audit::Who::from(auth),
        action,
        audit::Target::user(teacher_id, teacher_label),
        serde_json::json!({
            "from": from.map(|u| u.to_string()),
            "to": to.map(|u| u.to_string()),
        }),
        audit::known_ip(ip),
    )
    .await
}

/// A new teacher with her supervisor (staff invitation).
pub(crate) async fn assign_new(
    conn: &mut PgConnection,
    auth: &AuthenticatedUser,
    ip: IpAddr,
    teacher_id: Uuid,
    teacher_label: &str,
    supervisor_id: Uuid,
) -> Result<(), sqlx::Error> {
    write_assignment(
        conn,
        auth,
        ip,
        teacher_id,
        teacher_label,
        None,
        Some(supervisor_id),
    )
    .await
}

/// A teacher stops being one (role change): her own row goes, with a
/// `supervisor_unassigned` row when she had a supervisor.
pub(crate) async fn remove_teacher(
    conn: &mut PgConnection,
    auth: &AuthenticatedUser,
    ip: IpAddr,
    teacher_id: Uuid,
    teacher_label: &str,
) -> Result<(), sqlx::Error> {
    let from: Option<Uuid> = sqlx::query_scalar(
        "SELECT supervisor_id FROM teacher_supervision WHERE teacher_id = $1 FOR UPDATE",
    )
    .bind(teacher_id)
    .fetch_optional(&mut *conn)
    .await?;
    write_assignment(conn, auth, ip, teacher_id, teacher_label, from, None).await
}

/// A supervisor stops being one (role change) or her account is deleted
/// (AF-065 phase 2): each of her teachers moves to `to`, or is left without
/// a supervisor; one audit row per teacher. Returns how many.
pub(crate) async fn move_all(
    conn: &mut PgConnection,
    auth: &AuthenticatedUser,
    ip: IpAddr,
    supervisor_id: Uuid,
    to: Option<Uuid>,
) -> Result<usize, sqlx::Error> {
    let teachers: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT ts.teacher_id, u.email FROM teacher_supervision ts INNER JOIN users u ON u.id = ts.teacher_id \
         WHERE ts.supervisor_id = $1 ORDER BY u.name, ts.teacher_id FOR UPDATE OF ts",
    )
    .bind(supervisor_id)
    .fetch_all(&mut *conn)
    .await?;
    for (teacher_id, email) in &teachers {
        write_assignment(conn, auth, ip, *teacher_id, email, Some(supervisor_id), to).await?;
    }
    Ok(teachers.len())
}

/// The role of a user, with her row locked; None when there is no such user
/// or the role is unknown to this build.
pub(crate) async fn lock_role(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<Role>, sqlx::Error> {
    let role: Option<String> =
        sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(conn)
            .await?;
    Ok(role.as_deref().and_then(Role::parse))
}

// ------------------------------------------------------- admin: assignment

/// `{supervisor_id: uuid | null}`; the key is required (`null` unassigns).
#[derive(Deserialize)]
pub struct AssignRequest {
    #[serde(deserialize_with = "nullable_uuid")]
    pub supervisor_id: Option<Uuid>,
}

fn nullable_uuid<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Uuid>, D::Error> {
    Option::<Uuid>::deserialize(d)
}

#[derive(Serialize)]
pub struct AssignResponse {
    pub teacher_id: Uuid,
    pub supervisor: Option<SupervisorRef>,
}

/// `PUT /api/admin/supervision/{teacher_id}`: assign, move or unassign.
pub async fn assign(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(teacher_id): Path<Uuid>,
    Json(req): Json<AssignRequest>,
) -> Result<Json<AssignResponse>, CodedError> {
    authz::require(auth.actor(), Permission::UsersManage)?;
    let mut tx = state.db.begin().await?;
    let teacher: Option<(String, String)> =
        sqlx::query_as("SELECT role::text, email FROM users WHERE id = $1 FOR UPDATE")
            .bind(teacher_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (role, email) = teacher.ok_or(CodedError::new(StatusCode::NOT_FOUND, "not_found"))?;
    match Role::parse(&role) {
        Some(Role::Teacher) => {}
        Some(Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Student) | None => {
            return Err(CodedError::new(StatusCode::BAD_REQUEST, "not_a_teacher"));
        }
    }
    if let Some(sup) = req.supervisor_id {
        if !lock_role(&mut tx, sup).await?.is_some_and(authz::is_supervising_role) {
            return Err(CodedError::new(StatusCode::BAD_REQUEST, "not_a_supervisor"));
        }
    }
    let from: Option<Uuid> = sqlx::query_scalar(
        "SELECT supervisor_id FROM teacher_supervision WHERE teacher_id = $1 FOR UPDATE",
    )
    .bind(teacher_id)
    .fetch_optional(&mut *tx)
    .await?;
    write_assignment(
        &mut tx,
        &auth,
        ip,
        teacher_id,
        &email,
        from,
        req.supervisor_id,
    )
    .await?;
    tx.commit().await?;
    // AF-019 phase 5: listening does not outlive the scope. A supervisor who
    // no longer has this teacher leaves her live sessions (WebSocket and
    // LiveKit).
    crate::api::ws::signaling::recheck_observers(&state, teacher_id).await;
    let supervisor = supervisor_of(&state.db, teacher_id).await?;
    Ok(Json(AssignResponse {
        teacher_id,
        supervisor,
    }))
}

/// A teacher on the admin's board.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct BoardTeacher {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub rooms_count: i64,
    pub students_count: i64,
    pub never_signed_in: bool,
    #[serde(skip)]
    pub supervisor_id: Option<Uuid>,
}

#[derive(Serialize)]
pub struct BoardSupervisor {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    /// AF-065 phase 2: `supervisor` or `platform_staff`.
    pub role: String,
    pub never_signed_in: bool,
    pub teachers: Vec<BoardTeacher>,
}

#[derive(Serialize)]
pub struct BoardResponse {
    pub supervisors: Vec<BoardSupervisor>,
    /// Teachers with no supervisor («بلا مشرفة»).
    pub unassigned: Vec<BoardTeacher>,
}

/// `GET /api/admin/supervision`: the مشرفات الأميرات first, then (AF-065
/// phase 2) the مشرفات المنصة, each with the أميرات assigned to her.
pub async fn board(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<BoardResponse>, CodedError> {
    authz::require(auth.actor(), Permission::UsersManage)?;
    let supervisors: Vec<(Uuid, String, String, String, bool)> = sqlx::query_as(&format!(
        "SELECT id, name, email, role::text, (last_seen_at IS NULL) FROM users \
         WHERE role IN {} ORDER BY (role = 'platform_staff'), name, id",
        authz::SUPERVISING_ROLES_SQL
    ))
    .fetch_all(&state.db)
    .await?;
    let teachers: Vec<BoardTeacher> = sqlx::query_as(
        "SELECT u.id, u.name, u.email, \
         (SELECT COUNT(*)::bigint FROM rooms r WHERE r.teacher_id = u.id AND r.is_active) AS rooms_count, \
         (SELECT COUNT(DISTINCT e.student_id)::bigint FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
          WHERE r.teacher_id = u.id AND r.is_active AND e.status = 'approved') AS students_count, \
         (u.last_seen_at IS NULL) AS never_signed_in, \
         ts.supervisor_id \
         FROM users u LEFT JOIN teacher_supervision ts ON ts.teacher_id = u.id \
         WHERE u.role = 'teacher'::user_role ORDER BY u.name, u.id",
    )
    .fetch_all(&state.db)
    .await?;
    let mut by_supervisor: std::collections::HashMap<Uuid, Vec<BoardTeacher>> = Default::default();
    let mut unassigned = Vec::new();
    for t in teachers {
        match t.supervisor_id {
            Some(sup) => by_supervisor.entry(sup).or_default().push(t),
            None => unassigned.push(t),
        }
    }
    let supervisors = supervisors
        .into_iter()
        .map(|(id, name, email, role, never_signed_in)| BoardSupervisor {
            id,
            name,
            email,
            role,
            never_signed_in,
            teachers: by_supervisor.remove(&id).unwrap_or_default(),
        })
        .collect();
    Ok(Json(BoardResponse {
        supervisors,
        unassigned,
    }))
}

// ------------------------------------------------------------- her view

/// One teacher with the figures of study 6.2.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct TeacherCard {
    pub id: Uuid,
    pub name: String,
    pub full_name: String,
    pub email: String,
    pub phone: Option<String>,
    pub country_code: Option<String>,
    pub qiraat_taught: Vec<String>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub calendar_connected: bool,
    /// AF-024: her institution (the places of her حضوري series).
    #[sqlx(default)]
    pub institution_code: Option<String>,
    #[serde(skip)]
    pub supervisor_id: Option<Uuid>,
    #[serde(skip)]
    pub supervisor_name: Option<String>,
    #[sqlx(skip)]
    pub supervisor: Option<SupervisorRef>,
    /// Active halaqat.
    pub rooms_count: i64,
    /// Distinct students with an approved enrolment in her active halaqat.
    pub students_count: i64,
    /// Requests waiting in her active halaqat.
    pub pending_count: i64,
    /// Completed sessions in the last 30 days.
    pub sessions_held_30d: i64,
    /// Cancelled sessions in the last 30 days.
    pub sessions_cancelled_30d: i64,
    /// Average share of students present (percent, one decimal) over the
    /// completed sessions of the last 30 days; null without any.
    pub attendance_rate_30d: Option<f64>,
    /// The last completed session.
    pub last_session_at: Option<DateTime<Utc>>,
    /// The next planned session.
    pub next_session_at: Option<DateTime<Utc>>,
}

fn card_select() -> String {
    format!(
        "SELECT u.id, u.name, {full} AS full_name, u.email, u.phone, u.country_code, u.qiraat_taught, u.last_seen_at, \
         EXISTS (SELECT 1 FROM google_credentials g WHERE g.user_id = u.id AND g.status = 'active' \
                 AND (' ' || g.scopes || ' ') LIKE '% https://www.googleapis.com/auth/calendar.events.owned %') AS calendar_connected, \
         u.university_code AS institution_code, \
         ts.supervisor_id, su.name AS supervisor_name, \
         (SELECT COUNT(*)::bigint FROM rooms r WHERE r.teacher_id = u.id AND r.is_active) AS rooms_count, \
         (SELECT COUNT(DISTINCT e.student_id)::bigint FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
          WHERE r.teacher_id = u.id AND r.is_active AND e.status = 'approved') AS students_count, \
         (SELECT COUNT(*)::bigint FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
          WHERE r.teacher_id = u.id AND r.is_active AND e.status = 'pending') AS pending_count, \
         (SELECT COUNT(*)::bigint FROM sessions s INNER JOIN rooms r ON r.id = s.room_id \
          WHERE r.teacher_id = u.id AND s.status::text = 'completed' AND s.scheduled_at >= now() - interval '30 days') \
          AS sessions_held_30d, \
         (SELECT COUNT(*)::bigint FROM sessions s INNER JOIN rooms r ON r.id = s.room_id \
          WHERE r.teacher_id = u.id AND s.status::text = 'cancelled' AND s.scheduled_at >= now() - interval '30 days') \
          AS sessions_cancelled_30d, \
         (SELECT ROUND(AVG(x.pct)::numeric, 1)::float8 FROM ( \
            SELECT COUNT(*) FILTER (WHERE sa.attended)::float8 / COUNT(*)::float8 * 100 AS pct \
            FROM session_attendance sa INNER JOIN sessions s ON s.id = sa.session_id \
            INNER JOIN rooms r ON r.id = s.room_id \
            WHERE r.teacher_id = u.id AND s.status::text = 'completed' \
              AND s.scheduled_at >= now() - interval '30 days' \
            GROUP BY sa.session_id) x) AS attendance_rate_30d, \
         (SELECT MAX(s.scheduled_at) FROM sessions s INNER JOIN rooms r ON r.id = s.room_id \
          WHERE r.teacher_id = u.id AND s.status::text = 'completed') AS last_session_at, \
         (SELECT MIN(s.scheduled_at) FROM sessions s INNER JOIN rooms r ON r.id = s.room_id \
          WHERE r.teacher_id = u.id AND s.status::text = 'scheduled' AND s.scheduled_at >= now()) AS next_session_at \
         FROM users u \
         LEFT JOIN teacher_supervision ts ON ts.teacher_id = u.id \
         LEFT JOIN users su ON su.id = ts.supervisor_id \
         WHERE u.role = 'teacher'::user_role",
        full = crate::name_parts::sql_full_name("u.")
    )
}

fn finish(mut cards: Vec<TeacherCard>) -> Vec<TeacherCard> {
    for c in &mut cards {
        c.supervisor = match (c.supervisor_id, c.supervisor_name.take()) {
            (Some(id), Some(name)) => Some(SupervisorRef { id, name }),
            _ => None,
        };
    }
    cards
}

/// Pushes "teacher `u.id` is one the actor sees here": all for the admin
/// (narrowed by `?supervisor_id=`), hers for a supervisor.
fn push_teachers_scope(
    qb: &mut QueryBuilder<'_, Postgres>,
    actor: authz::Actor,
    supervisor_id: Option<Uuid>,
) -> Result<(), StatusCode> {
    match actor.role {
        Role::Admin | Role::PlatformStaff => {
            if let Some(sup) = supervisor_id {
                qb.push(" AND ts.supervisor_id = ");
                qb.push_bind(sup);
            }
        }
        Role::Supervisor => {
            qb.push(" AND ts.supervisor_id = ");
            qb.push_bind(actor.id);
        }
        // Refused by `SupervisionView` before.
        Role::Teacher | Role::Student => return Err(StatusCode::FORBIDDEN),
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct TeachersQuery {
    /// Admin only: the teachers of this supervisor.
    pub supervisor_id: Option<Uuid>,
}

/// Her teachers taken together (the home page).
#[derive(Serialize)]
pub struct TeachersTotals {
    pub teachers: i64,
    /// Active halaqat of these teachers.
    pub rooms: i64,
    /// Distinct students approved in them.
    pub students: i64,
    /// Requests waiting in them.
    pub pending: i64,
    /// Sessions (not cancelled) from today to six days on.
    pub sessions_week: i64,
}

#[derive(Serialize)]
pub struct TeachersResponse {
    pub teachers: Vec<TeacherCard>,
    pub totals: TeachersTotals,
}

/// `GET /api/supervision/teachers`.
pub async fn list_teachers(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(params): Query<TeachersQuery>,
) -> Result<Json<TeachersResponse>, StatusCode> {
    authz::require(auth.actor(), Permission::SupervisionView)?;
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(card_select());
    push_teachers_scope(&mut qb, auth.actor(), params.supervisor_id)?;
    qb.push(" ORDER BY u.name, u.id");
    let cards = qb
        .build_query_as::<TeacherCard>()
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "supervision teachers");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;
    let cards = finish(cards);
    let ids: Vec<Uuid> = cards.iter().map(|c| c.id).collect();
    let totals = totals_of(&state.db, &ids).await?;
    Ok(Json(TeachersResponse {
        teachers: cards,
        totals,
    }))
}

async fn totals_of(db: &PgPool, teachers: &[Uuid]) -> Result<TeachersTotals, StatusCode> {
    let row: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT \
         (SELECT COUNT(*)::bigint FROM rooms r WHERE r.teacher_id = ANY($1) AND r.is_active), \
         (SELECT COUNT(DISTINCT e.student_id)::bigint FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
          WHERE r.teacher_id = ANY($1) AND r.is_active AND e.status = 'approved'), \
         (SELECT COUNT(*)::bigint FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
          WHERE r.teacher_id = ANY($1) AND r.is_active AND e.status = 'pending'), \
         (SELECT COUNT(*)::bigint FROM sessions s INNER JOIN rooms r ON r.id = s.room_id \
          WHERE r.teacher_id = ANY($1) AND r.is_active AND s.status::text <> 'cancelled' \
            AND s.scheduled_at >= date_trunc('day', now()) \
            AND s.scheduled_at < date_trunc('day', now()) + interval '7 days')",
    )
    .bind(teachers)
    .fetch_one(db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(TeachersTotals {
        teachers: teachers.len() as i64,
        rooms: row.0,
        students: row.1,
        pending: row.2,
        sessions_week: row.3,
    })
}

/// One teacher the actor sees, or 404 (not a teacher, or not hers).
async fn card_in_scope(
    db: &PgPool,
    auth: &AuthenticatedUser,
    teacher_id: Uuid,
) -> Result<TeacherCard, StatusCode> {
    authz::require(auth.actor(), Permission::SupervisionView)?;
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(card_select());
    qb.push(" AND u.id = ");
    qb.push_bind(teacher_id);
    push_teachers_scope(&mut qb, auth.actor(), None)?;
    let card = qb
        .build_query_as::<TeacherCard>()
        .fetch_optional(db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(finish(vec![card]).remove(0))
}

/// One of her halaqat in the teacher detail.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct TeacherRoom {
    pub id: Uuid,
    pub name: String,
    pub is_active: bool,
    pub is_public: bool,
    pub halaqah_type: String,
    pub riwaya: String,
    pub max_students: i32,
    pub enrolled_count: i64,
    pub pending_count: i64,
    pub created_at: DateTime<Utc>,
    pub next_session_at: Option<DateTime<Utc>>,
    pub last_session_at: Option<DateTime<Utc>>,
}

/// A recent or upcoming session in the teacher detail.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct TeacherSession {
    pub id: Uuid,
    pub room_id: Uuid,
    pub room_name: String,
    pub title: Option<String>,
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: i32,
    pub status: String,
    /// Attendance rows marked present, and all rows.
    pub attended_count: i64,
    pub attendance_count: i64,
}

#[derive(Serialize)]
pub struct TeacherDetail {
    #[serde(flatten)]
    pub card: TeacherCard,
    pub rooms: Vec<TeacherRoom>,
    /// Sessions of the last 30 days and the next 30, newest first.
    pub sessions: Vec<TeacherSession>,
}

/// `GET /api/supervision/teachers/{id}`.
pub async fn get_teacher(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(teacher_id): Path<Uuid>,
) -> Result<Json<TeacherDetail>, StatusCode> {
    let card = card_in_scope(&state.db, &auth, teacher_id).await?;
    let rooms: Vec<TeacherRoom> = sqlx::query_as(
        "SELECT r.id, r.name, r.is_active, r.is_public, r.halaqah_type::text AS halaqah_type, r.riwaya::text AS riwaya, \
         r.max_students, \
         (SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved') AS enrolled_count, \
         (SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'pending') AS pending_count, \
         r.created_at, \
         (SELECT MIN(s.scheduled_at) FROM sessions s WHERE s.room_id = r.id AND s.status::text = 'scheduled' \
          AND s.scheduled_at >= now()) AS next_session_at, \
         (SELECT MAX(s.scheduled_at) FROM sessions s WHERE s.room_id = r.id AND s.status::text = 'completed') \
          AS last_session_at \
         FROM rooms r WHERE r.teacher_id = $1 ORDER BY r.is_active DESC, r.created_at DESC",
    )
    .bind(teacher_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "supervision teacher rooms");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    let sessions: Vec<TeacherSession> = sqlx::query_as(
        "SELECT s.id, s.room_id, r.name AS room_name, s.title, s.scheduled_at, s.duration_minutes, \
         s.status::text AS status, \
         (SELECT COUNT(*)::bigint FROM session_attendance sa WHERE sa.session_id = s.id AND sa.attended) AS attended_count, \
         (SELECT COUNT(*)::bigint FROM session_attendance sa WHERE sa.session_id = s.id) AS attendance_count \
         FROM sessions s INNER JOIN rooms r ON r.id = s.room_id \
         WHERE r.teacher_id = $1 \
           AND s.scheduled_at >= now() - interval '30 days' AND s.scheduled_at < now() + interval '30 days' \
         ORDER BY s.scheduled_at DESC LIMIT 100",
    )
    .bind(teacher_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "supervision teacher sessions");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    Ok(Json(TeacherDetail {
        card,
        rooms,
        sessions,
    }))
}

/// A student of the teacher, with her contact details (study 6.2, D12).
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct TeacherStudent {
    pub id: Uuid,
    pub name: String,
    pub full_name: String,
    pub email: String,
    pub phone: Option<String>,
    pub country_code: Option<String>,
    pub country: Option<String>,
    /// The teacher's halaqat she is approved in: `[{id, name, since}]`.
    pub rooms: serde_json::Value,
    /// Her first approved enrolment with this teacher.
    pub since: Option<DateTime<Utc>>,
    /// Share of the completed sessions of these halaqat she attended
    /// (percent, one decimal); null without any.
    pub attendance_rate: Option<f64>,
    /// Her last record in this teacher's halaqat (or without a halaqah,
    /// graded by this teacher).
    pub last_recitation_at: Option<DateTime<Utc>>,
    /// AF-049 phase B3 (S2): the مقرر of her approved seat in one of this
    /// teacher's course series (published; among several, the D16 order:
    /// not archived first, then teaching starts latest). Not answered.
    #[serde(skip)]
    pub surah_course_id: Option<Uuid>,
    /// The highest آية of that مقرر's سورة her graded or completed
    /// recitations in its series cover (D12; the viewer's record scope, as
    /// `course_focus`); null while nothing is counted, and without such a
    /// seat or a سورة.
    #[sqlx(skip)]
    pub surah_furthest_ayah: Option<i32>,
    /// The آيات of that سورة; null without such a seat or a سورة.
    #[sqlx(skip)]
    pub surah_ayahs_total: Option<i32>,
}

/// `GET /api/supervision/teachers/{id}/students`.
pub async fn teacher_students(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(teacher_id): Path<Uuid>,
) -> Result<Json<Vec<TeacherStudent>>, StatusCode> {
    card_in_scope(&state.db, &auth, teacher_id).await?;
    let rows: Vec<TeacherStudent> = sqlx::query_as(&format!(
        "SELECT u.id, u.name, {full} AS full_name, u.email, u.phone, u.country_code, u.country, \
         (SELECT COALESCE(json_agg(json_build_object('id', r.id, 'name', r.name, 'since', e.enrolled_at) \
                                   ORDER BY e.enrolled_at), '[]'::json) \
          FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
          WHERE e.student_id = u.id AND r.teacher_id = $1 AND e.status = 'approved') AS rooms, \
         (SELECT MIN(e.enrolled_at) FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
          WHERE e.student_id = u.id AND r.teacher_id = $1 AND e.status = 'approved') AS since, \
         (SELECT ROUND((COUNT(*) FILTER (WHERE sa.attended)::numeric / NULLIF(COUNT(*), 0)::numeric) * 100, 1)::float8 \
          FROM session_attendance sa INNER JOIN sessions s ON s.id = sa.session_id \
          INNER JOIN rooms r ON r.id = s.room_id \
          WHERE sa.student_id = u.id AND r.teacher_id = $1 AND s.status::text = 'completed') AS attendance_rate, \
         (SELECT MAX(rec.created_at) FROM recitations rec \
          WHERE rec.student_id = u.id AND (rec.room_id IN (SELECT r.id FROM rooms r WHERE r.teacher_id = $1) \
                OR (rec.room_id IS NULL AND rec.teacher_id = $1))) AS last_recitation_at, \
         (SELECT c.id FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
          INNER JOIN courses c ON c.id = r.course_id \
          WHERE e.student_id = u.id AND r.teacher_id = $1 AND e.status = 'approved' AND c.published_at IS NOT NULL \
          ORDER BY (c.archived_at IS NULL) DESC, c.teaching_starts_on DESC, c.registration_opens_at DESC, \
          e.enrolled_at DESC, c.id LIMIT 1) AS surah_course_id \
         FROM users u \
         WHERE u.role = 'student'::user_role AND {of_teacher} \
         ORDER BY u.name, u.id",
        full = crate::name_parts::sql_full_name("u."),
        of_teacher = authz::students_of_teachers_sql("u.id", "$1"),
    ))
    .bind(teacher_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "supervision teacher students");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    // AF-049 phase B3 (S2): her place in her مقرر's سورة, one query for all.
    let pairs: Vec<(Uuid, Uuid)> = rows
        .iter()
        .filter_map(|r| r.surah_course_id.map(|c| (r.id, c)))
        .collect();
    let progress = crate::courses::focus::progress_of(&state.db, auth.actor(), &pairs)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "supervision teacher students: surah progress");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;
    let mut rows = rows;
    for r in &mut rows {
        if let Some(p) = r.surah_course_id.and_then(|c| progress.get(&(r.id, c))) {
            r.surah_furthest_ayah = p.coverage.furthest;
            r.surah_ayahs_total = Some(p.ayahs_total);
        }
    }
    Ok(Json(rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        assert_eq!(change_action(None, None), None);
        assert_eq!(change_action(Some(a), Some(a)), None);
        assert_eq!(
            change_action(None, Some(a)),
            Some(audit::Action::SupervisorAssigned)
        );
        assert_eq!(
            change_action(Some(a), Some(b)),
            Some(audit::Action::SupervisorChanged)
        );
        assert_eq!(
            change_action(Some(a), None),
            Some(audit::Action::SupervisorUnassigned)
        );
    }

    #[test]
    fn assign_body_needs_the_key() {
        assert!(serde_json::from_str::<AssignRequest>("{}").is_err());
        let r: AssignRequest = serde_json::from_str(r#"{"supervisor_id": null}"#).unwrap();
        assert_eq!(r.supervisor_id, None);
        let id = Uuid::from_u128(5);
        let r: AssignRequest =
            serde_json::from_str(&format!(r#"{{"supervisor_id": "{id}"}}"#)).unwrap();
        assert_eq!(r.supervisor_id, Some(id));
    }
}

// ------------------------------------------------------- AF-046 overview

#[derive(Deserialize, Default)]
pub struct OverviewQuery {
    pub academic_year_id: Option<Uuid>,
    /// The admin and مشرفة المنصة: the أميرات of this مشرفة only.
    pub supervisor_id: Option<Uuid>,
}

#[derive(Serialize)]
pub struct OverviewYear {
    pub id: Uuid,
    pub name: String,
}

#[derive(Serialize)]
pub struct OverviewCourse {
    pub id: Uuid,
    pub name_ar: String,
    pub state: crate::courses::CourseState,
}

#[derive(Serialize)]
pub struct OverviewTeacher {
    pub id: Uuid,
    pub name: String,
    pub supervisor_name: Option<String>,
    /// Courses of the year where she has a confirmed series.
    pub courses_count: i64,
    /// Her active series (drafts too) in the year's courses: series views
    /// (with `course_name`, `weekday`, `start_minute`, `duration_minutes`,
    /// `approval`, `enrolled_count`, `max_students`).
    pub series: Vec<crate::api::handlers::series::SeriesView>,
}

#[derive(Serialize, Default)]
pub struct OverviewGaps {
    /// أميرات with no confirmed series in the year.
    pub no_series: Vec<Uuid>,
    /// Their series waiting for approval, and returned.
    pub pending: i64,
    pub returned: i64,
}

#[derive(Serialize)]
pub struct SeriesOverview {
    /// `null` when there is no academic year at all.
    pub year: Option<OverviewYear>,
    pub courses: Vec<OverviewCourse>,
    pub teachers: Vec<OverviewTeacher>,
    pub gaps: OverviewGaps,
}

#[derive(sqlx::FromRow)]
struct OverviewTeacherRow {
    id: Uuid,
    name: String,
    supervisor_name: Option<String>,
}

/// AF-046 (build notes 1.7): `GET /api/supervision/series-overview
/// ?academic_year_id=&supervisor_id=`: a مشرفة sees her أميرات; the admin and
/// مشرفة المنصة every أميرة (or one مشرفة's with `supervisor_id`); others
/// `403`. Default year: the year of the first open course, else the newest.
/// The year's non-archived courses (published ones only for those who do not
/// manage courses), each أميرة with her series there, and the gaps.
pub async fn series_overview(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<OverviewQuery>,
) -> Result<Json<SeriesOverview>, CodedError> {
    let actor = auth.actor();
    authz::require(actor, Permission::SupervisionView)?;
    let now = Utc::now();
    let year = match q.academic_year_id {
        Some(id) => Some(
            crate::courses::years::load(&state.db, id)
                .await?
                .ok_or_else(|| CodedError::from(StatusCode::NOT_FOUND))?,
        ),
        None => match crate::courses::current_course(&state.db, now).await? {
            Some(c) => crate::courses::years::load(&state.db, c.academic_year_id).await?,
            None => match crate::courses::years::list(&state.db).await?.into_iter().next() {
                Some(y) => crate::courses::years::load(&state.db, y.id).await?,
                None => None,
            },
        },
    };
    let Some(year) = year else {
        return Ok(Json(SeriesOverview {
            year: None,
            courses: Vec::new(),
            teachers: Vec::new(),
            gaps: OverviewGaps::default(),
        }));
    };
    let manage = authz::allows(actor.role, Permission::CoursesManage, &actor.settings);
    let year_courses: Vec<crate::courses::Course> = sqlx::query_as(&format!(
        "SELECT {cols} FROM courses c WHERE c.academic_year_id = $1 AND c.archived_at IS NULL \
         AND ($2 OR c.published_at IS NOT NULL) ORDER BY {order}",
        cols = crate::courses::COURSE_COLUMNS,
        order = crate::courses::OPEN_ORDER
    ))
    .bind(year.id)
    .bind(manage)
    .fetch_all(&state.db)
    .await?;
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
        "SELECT u.id, u.name, su.name AS supervisor_name FROM users u \
         LEFT JOIN teacher_supervision ts ON ts.teacher_id = u.id \
         LEFT JOIN users su ON su.id = ts.supervisor_id WHERE u.role = 'teacher'",
    );
    push_teachers_scope(&mut qb, actor, q.supervisor_id).map_err(CodedError::from)?;
    qb.push(" ORDER BY u.name, u.id");
    let rows: Vec<OverviewTeacherRow> = qb.build_query_as().fetch_all(&state.db).await?;
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let views =
        crate::api::handlers::series::views_of_teachers(&state.db, actor, &ids, &year_courses, now).await?;
    let mut gaps = OverviewGaps::default();
    let mut teachers = Vec::with_capacity(rows.len());
    for r in rows {
        let series: Vec<_> = views.iter().filter(|v| v.series.teacher_id == r.id).cloned().collect();
        let mut confirmed: Vec<Uuid> = series
            .iter()
            .filter(|v| v.series.series_state == crate::courses::SERIES_CONFIRMED)
            .map(|v| v.series.course_id)
            .collect();
        confirmed.sort();
        confirmed.dedup();
        for v in &series {
            match v.series.approval.as_deref() {
                Some(crate::courses::approval::PENDING) => gaps.pending += 1,
                Some(crate::courses::approval::RETURNED) => gaps.returned += 1,
                _ => {}
            }
        }
        if confirmed.is_empty() {
            gaps.no_series.push(r.id);
        }
        teachers.push(OverviewTeacher {
            id: r.id,
            name: r.name,
            supervisor_name: r.supervisor_name,
            courses_count: confirmed.len() as i64,
            series,
        });
    }
    Ok(Json(SeriesOverview {
        year: Some(OverviewYear { id: year.id, name: year.name }),
        courses: year_courses
            .iter()
            .map(|c| OverviewCourse {
                id: c.id,
                name_ar: c.name_ar.clone(),
                state: crate::courses::course_state(c, now),
            })
            .collect(),
        teachers,
        gaps,
    }))
}
