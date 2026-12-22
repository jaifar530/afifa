// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::{FromRow, QueryBuilder};
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::types::{Paginated, RoomFirstSession, RoomPublic, RoomStatsResponse, TeacherOption};
use crate::api::AppState;
use crate::authz::{self, Permission, Refused, Role, RoomAccess};
use crate::entitlements::EntitlementContext;
use crate::riwaya::parse_riwaya;
use crate::timezone::{default_timezone, validate_iana_timezone};

/// Next upcoming scheduled session, else most recent scheduled — same rule as share card.
pub async fn fetch_first_session(
    db: &sqlx::PgPool,
    room_id: Uuid,
) -> Result<Option<RoomFirstSession>, sqlx::Error> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        scheduled_at: DateTime<Utc>,
        duration_minutes: i32,
        status: String,
    }

    let upcoming: Option<Row> = sqlx::query_as(
        "SELECT id, scheduled_at, duration_minutes, status::text AS status FROM sessions \
         WHERE room_id = $1 AND status = 'scheduled' AND scheduled_at >= NOW() \
         ORDER BY scheduled_at ASC LIMIT 1",
    )
    .bind(room_id)
    .fetch_optional(db)
    .await?;

    let row = match upcoming {
        Some(r) => Some(r),
        None => {
            sqlx::query_as(
                "SELECT id, scheduled_at, duration_minutes, status::text AS status FROM sessions \
                 WHERE room_id = $1 AND status = 'scheduled' \
                 ORDER BY scheduled_at DESC LIMIT 1",
            )
            .bind(room_id)
            .fetch_optional(db)
            .await?
        }
    };

    Ok(row.map(|r| RoomFirstSession {
        id: r.id,
        scheduled_at: r.scheduled_at,
        duration_minutes: r.duration_minutes,
        status: r.status,
    }))
}

async fn fetch_primary_share_token(
    db: &sqlx::PgPool,
    room_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT token FROM share_links \
         WHERE target_id = $1 AND target_type IN ('halaqah', 'invite') \
         AND revoked_at IS NULL \
         AND (expires_at IS NULL OR expires_at > NOW()) \
         AND (max_uses IS NULL OR use_count < max_uses) \
         ORDER BY created_at ASC LIMIT 1",
    )
    .bind(room_id)
    .fetch_optional(db)
    .await
}

async fn enrich_room_detail(db: &sqlx::PgPool, mut room: RoomPublic) -> Result<RoomPublic, StatusCode> {
    room.first_session = fetch_first_session(db, room.id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    room.share_token = fetch_primary_share_token(db, room.id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(room)
}

/// Distinguish "field absent" from "field present and null".
/// Lets PUT requests express both "leave unchanged" and "clear to NULL".
fn deserialize_some<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Some(Option::deserialize(deserializer)?))
}

/// AF-024: the answer of a refused room change. The bare statuses and the
/// switch refusal of AF-019 stay as they were ([`Refused`]); the course rules
/// answer `{"error", "code"}` ([`CodedError`]).
pub enum RoomError {
    Refused(Refused),
    Coded(CodedError),
}

impl From<StatusCode> for RoomError {
    fn from(s: StatusCode) -> Self {
        RoomError::Refused(Refused::Status(s))
    }
}

impl From<Refused> for RoomError {
    fn from(r: Refused) -> Self {
        RoomError::Refused(r)
    }
}

impl From<CodedError> for RoomError {
    fn from(e: CodedError) -> Self {
        RoomError::Coded(e)
    }
}

impl From<crate::courses::Guard> for RoomError {
    fn from(g: crate::courses::Guard) -> Self {
        RoomError::Coded(CodedError::new(g.status, g.code))
    }
}

impl axum::response::IntoResponse for RoomError {
    fn into_response(self) -> axum::response::Response {
        match self {
            RoomError::Refused(r) => r.into_response(),
            RoomError::Coded(e) => e.into_response(),
        }
    }
}

/// AF-024 (B10, D13, D23): what the old room routes may change on a course
/// series. The capacity follows the series rule (never the أميرة, never
/// below the approved count); the zone, visibility, approval and enrolment
/// switch come from the مقرر; archiving is deleting the series.
async fn course_room_guard(
    state: &AppState,
    actor: authz::Actor,
    existing: &RoomPublic,
    req: &UpdateRoomRequest,
) -> Result<(), RoomError> {
    let Some(facts) = crate::courses::series_of_room(&state.db, existing.id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    else {
        return Ok(());
    };
    let Some(course) = &facts.course else { return Ok(()) };
    let now = Utc::now();
    if crate::courses::read_only(course, now) {
        return Err(CodedError::new(StatusCode::CONFLICT, crate::courses::CODE_COURSE_READ_ONLY).into());
    }
    let locked = |changed: bool| -> Result<(), RoomError> {
        if changed {
            Err(CodedError::new(StatusCode::BAD_REQUEST, crate::courses::CODE_COURSE_ROOM_LOCKED).into())
        } else {
            Ok(())
        }
    };
    // Fix pass 1 (finding 5): a series name has no control or bidi characters.
    if let Some(name) = req.name.as_deref() {
        crate::text_policy::check(name).map_err(|c| CodedError::new(StatusCode::BAD_REQUEST, c))?;
    }
    // Fix pass 1 (finding 14): capacity only through `PUT /api/series/{id}/capacity`.
    if req.max_students.is_some_and(|m| m != existing.max_students) {
        return Err(CodedError::new(StatusCode::BAD_REQUEST, "use_series_capacity").into());
    }
    locked(req.timezone.as_deref().is_some_and(|tz| tz.trim() != existing.timezone))?;
    locked(req.is_public == Some(true) && !existing.is_public)?;
    locked(req.requires_approval == Some(true) && !existing.requires_approval)?;
    locked(req.enrollment_open.is_some_and(|o| o != existing.enrollment_open))?;
    if req.is_active.is_some_and(|a| a != existing.is_active) {
        crate::courses::guard_series_archive(&facts, actor, now)?;
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct ListRoomsQuery {
    pub search: Option<String>,
    pub active: Option<bool>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    /// One of: hifz | tilawa | muraja | tajweed.
    pub halaqah_type: Option<String>,
    /// Validated via `parse_riwaya`.
    pub riwaya: Option<String>,
    /// Student-only: approved | pending | rejected | none (no enrollment).
    pub my_status: Option<String>,
    /// `Some(true)` = only public rooms; omitted = no filter.
    pub is_public: Option<bool>,
    /// AF-046: only the series of this مقرر.
    pub course_id: Option<Uuid>,
    /// AF-065: `true` = only the halaqat she teaches herself (her «حلقاتي»
    /// and the instant start; staff otherwise see every halaqah).
    pub mine: Option<bool>,
}

#[derive(Deserialize)]
pub struct CreateRoomRequest {
    pub name: String,
    pub teacher_id: Option<Uuid>,
    pub max_students: Option<i32>,
    pub riwaya: Option<String>,
    /// `hifz` | `tilawa` | `muraja` | `tajweed`
    pub halaqah_type: Option<String>,
    pub is_public: Option<bool>,
    pub enrollment_open: Option<bool>,
    pub requires_approval: Option<bool>,
    pub description: Option<String>,
    /// ISO 8601 timestamp; NULL means continuous enrollment.
    pub enrollment_deadline_at: Option<DateTime<Utc>>,
    /// IANA timezone; defaults to Asia/Muscat when omitted or invalid.
    pub timezone: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateRoomRequest {
    pub name: Option<String>,
    pub max_students: Option<i32>,
    pub is_active: Option<bool>,
    pub riwaya: Option<String>,
    pub halaqah_type: Option<String>,
    pub is_public: Option<bool>,
    pub enrollment_open: Option<bool>,
    pub requires_approval: Option<bool>,
    /// Pass `Some(Some(text))` to set, `Some(None)` to clear, `None` to leave unchanged.
    #[serde(default, deserialize_with = "deserialize_some")]
    pub description: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub enrollment_deadline_at: Option<Option<DateTime<Utc>>>,
    /// Optional IANA timezone update.
    pub timezone: Option<String>,
}

fn validate_description(s: Option<&str>) -> Result<(), StatusCode> {
    if let Some(text) = s {
        if text.len() > 2000 {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    Ok(())
}

fn validate_deadline(d: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Result<(), StatusCode> {
    if let Some(dt) = d {
        if dt < now - Duration::days(1) {
            return Err(StatusCode::BAD_REQUEST);
        }
        if dt > now + Duration::days(365 * 10) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    Ok(())
}

fn parse_halaqah_type(s: &str) -> Result<&str, StatusCode> {
    match s {
        "hifz" | "tilawa" | "muraja" | "tajweed" => Ok(s),
        _ => Err(StatusCode::BAD_REQUEST),
    }
}

/// The admin picks a halaqah's teacher among the teaching roles (study 6.4).
/// The account role of a halaqah's teacher (`teacher`, or `supervisor` for a
/// supervisor who teaches), for the entitlements seam.
async fn teacher_role_key(state: &AppState, id: Uuid) -> Result<String, StatusCode> {
    sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn is_valid_teacher(state: &AppState, id: Uuid) -> Result<bool, StatusCode> {
    let ok: bool = sqlx::query_scalar(&format!(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = $1 AND role IN {})",
        authz::TEACHING_ROLES_SQL
    ))
    .bind(id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ok)
}

pub async fn room_stats(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<RoomStatsResponse>, StatusCode> {
    // Figures per role (study 6.4: a supervisor gets the teacher arm over her scope).
    match auth.role {
        Role::Admin | Role::PlatformStaff => {
            let row: (i64, i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT COUNT(*)::bigint FROM rooms) AS total,
                        (SELECT COUNT(*)::bigint FROM rooms WHERE is_active) AS active,
                        (SELECT COUNT(*)::bigint FROM rooms WHERE NOT is_active) AS inactive,
                        (SELECT COUNT(*)::bigint FROM enrollments WHERE status = 'pending') AS pending,
                        (SELECT COUNT(*)::bigint FROM rooms WHERE is_active = false) AS archived",
            )
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            Ok(Json(RoomStatsResponse {
                total: row.0,
                active: row.1,
                inactive: row.2,
                pending_count_total: row.3,
                archived_count: row.4,
            }))
        }
        Role::Teacher => {
            let row: (i64, i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT COUNT(*)::bigint FROM rooms WHERE teacher_id = $1),
                        (SELECT COUNT(*)::bigint FROM rooms WHERE teacher_id = $1 AND is_active),
                        (SELECT COUNT(*)::bigint FROM rooms WHERE teacher_id = $1 AND NOT is_active),
                        (SELECT COUNT(*)::bigint FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
                         WHERE r.teacher_id = $1 AND e.status = 'pending'),
                        (SELECT COUNT(*)::bigint FROM rooms WHERE teacher_id = $1 AND is_active = false)",
            )
            .bind(auth.id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            Ok(Json(RoomStatsResponse {
                total: row.0,
                active: row.1,
                inactive: row.2,
                pending_count_total: row.3,
                archived_count: row.4,
            }))
        }
        Role::Supervisor => {
            // Her own halaqat and her teachers' (study 6.3).
            let scope = authz::supervisor_scope_sql("rm.teacher_id", "$1");
            let rscope = authz::supervisor_scope_sql("r.teacher_id", "$1");
            let row: (i64, i64, i64, i64, i64) = sqlx::query_as(&format!(
                "SELECT (SELECT COUNT(*)::bigint FROM rooms rm WHERE {scope}),
                        (SELECT COUNT(*)::bigint FROM rooms rm WHERE {scope} AND rm.is_active),
                        (SELECT COUNT(*)::bigint FROM rooms rm WHERE {scope} AND NOT rm.is_active),
                        (SELECT COUNT(*)::bigint FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
                         WHERE {rscope} AND e.status = 'pending'),
                        (SELECT COUNT(*)::bigint FROM rooms rm WHERE {scope} AND rm.is_active = false)"
            ))
            .bind(auth.id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            Ok(Json(RoomStatsResponse {
                total: row.0,
                active: row.1,
                inactive: row.2,
                pending_count_total: row.3,
                archived_count: row.4,
            }))
        }
        Role::Student => {
            let total: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM rooms WHERE is_active = true")
                .fetch_one(&state.db)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            Ok(Json(RoomStatsResponse {
                total,
                active: total,
                inactive: 0,
                pending_count_total: 0,
                archived_count: 0,
            }))
        }
    }
}

pub async fn list_teachers(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<Vec<TeacherOption>>, StatusCode> {
    authz::require(auth.actor(), Permission::RoomAssignTeacher)?;

    // AF-019 phase 4: the role says which of them are supervisors who teach.
    let teachers = sqlx::query_as::<_, TeacherOption>(&format!(
        "SELECT id, name, role::text AS role FROM users WHERE role IN {} ORDER BY name ASC",
        authz::TEACHING_ROLES_SQL
    ))
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(teachers))
}

fn push_room_list_filters(
    qb: &mut QueryBuilder<'_, sqlx::Postgres>,
    auth: &AuthenticatedUser,
    params: &ListRoomsQuery,
) -> Result<(), StatusCode> {
    authz::push_room_list_scope(qb, auth.actor(), "r");

    if let Some(s) = &params.search {
        let t = s.trim();
        if !t.is_empty() {
            let pattern = format!("%{}%", t);
            qb.push(" AND r.name ILIKE ");
            qb.push_bind(pattern);
        }
    }

    if let Some(active) = params.active {
        qb.push(" AND r.is_active = ");
        qb.push_bind(active);
    }

    // AF-046: the series of one مقرر.
    if let Some(course_id) = params.course_id {
        qb.push(" AND r.course_id = ");
        qb.push_bind(course_id);
    }

    // AF-065: the halaqat she teaches herself.
    if params.mine == Some(true) {
        qb.push(" AND r.teacher_id = ");
        qb.push_bind(auth.id);
    }

    if let Some(ref ht) = params.halaqah_type {
        let v = parse_halaqah_type(ht.trim())?.to_string();
        qb.push(" AND r.halaqah_type::text = ");
        qb.push_bind(v);
    }

    if let Some(ref rw) = params.riwaya {
        let v = parse_riwaya(rw.trim()).ok_or(StatusCode::BAD_REQUEST)?.to_string();
        qb.push(" AND r.riwaya::text = ");
        qb.push_bind(v);
    }

    // The student's own enrolment filter (`e_my` is joined for students only).
    let student_filter = match auth.role {
        Role::Student => params.my_status.as_ref(),
        Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Teacher => None,
    };
    if let Some(ms) = student_filter {
        match ms.trim() {
            "approved" => {
                qb.push(" AND e_my.status = ");
                qb.push_bind("approved");
            }
            "pending" => {
                qb.push(" AND e_my.status = ");
                qb.push_bind("pending");
            }
            "rejected" => {
                qb.push(" AND e_my.status = ");
                qb.push_bind("rejected");
            }
            "none" => {
                qb.push(" AND e_my.status IS NULL");
            }
            _ => return Err(StatusCode::BAD_REQUEST),
        }
    }

    if let Some(public) = params.is_public {
        qb.push(" AND r.is_public = ");
        qb.push_bind(public);
    }

    Ok(())
}

pub async fn list_rooms(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(params): Query<ListRoomsQuery>,
) -> Result<Json<Paginated<RoomPublic>>, StatusCode> {
    let limit = params.limit.unwrap_or(50).clamp(1, 100);
    let offset = params.offset.unwrap_or(0).max(0);

    let mut qb_count = match auth.role {
        Role::Student => {
            let mut b = QueryBuilder::new(
                "SELECT COUNT(r.id)::bigint \
                 FROM rooms r \
                 INNER JOIN users u ON u.id = r.teacher_id \
                 LEFT JOIN enrollments e_my ON e_my.room_id = r.id AND e_my.student_id = ",
            );
            b.push_bind(auth.id);
            b.push(" WHERE 1=1");
            b
        }
        Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Teacher => QueryBuilder::new(
            "SELECT COUNT(r.id)::bigint FROM rooms r INNER JOIN users u ON u.id = r.teacher_id WHERE 1=1",
        ),
    };
    push_room_list_filters(&mut qb_count, &auth, &params)?;
    let total: i64 = qb_count
        .build_query_scalar()
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut qb = match auth.role {
        Role::Student => {
            let mut b = QueryBuilder::new(
                "SELECT r.id, r.name, r.teacher_id, u.name AS teacher_name, r.max_students, r.is_active, r.created_at, \
                 r.riwaya::text AS riwaya, r.halaqah_type::text AS halaqah_type, \
                 COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved'), 0) AS enrolled_count, \
                 COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id), 0) AS sessions_count, \
                 r.is_public, r.enrollment_open, r.requires_approval, \
                 COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'pending'), 0) AS pending_count, \
                 e_my.status AS my_status, \
                 r.description, r.enrollment_deadline_at, r.setup_completed_at, \
             COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id AND s.status = 'completed'), 0) AS completed_sessions_count, \
                 r.timezone, r.venue, r.website_listed, r.course_id, (SELECT c.name_ar FROM courses c WHERE c.id = r.course_id) AS course_name, (SELECT c.surah FROM courses c WHERE c.id = r.course_id) AS course_surah, r.delivery_mode, r.series_state, r.join_code, \n             (SELECT p.name_ar FROM places p WHERE p.id = r.place_id) AS place_name \
                 FROM rooms r \
                 INNER JOIN users u ON u.id = r.teacher_id \
                 LEFT JOIN enrollments e_my ON e_my.room_id = r.id AND e_my.student_id = ",
            );
            b.push_bind(auth.id);
            b.push(" WHERE 1=1");
            b
        }
        Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Teacher => QueryBuilder::new(
            "SELECT r.id, r.name, r.teacher_id, u.name AS teacher_name, r.max_students, r.is_active, r.created_at, \
             r.riwaya::text AS riwaya, r.halaqah_type::text AS halaqah_type, \
             COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved'), 0) AS enrolled_count, \
             COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id), 0) AS sessions_count, \
             r.is_public, r.enrollment_open, r.requires_approval, \
             COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'pending'), 0) AS pending_count, \
             CAST(NULL AS TEXT) AS my_status, \
             r.description, r.enrollment_deadline_at, r.setup_completed_at, \
             COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id AND s.status = 'completed'), 0) AS completed_sessions_count, \
             r.timezone, r.venue, r.website_listed, r.course_id, (SELECT c.name_ar FROM courses c WHERE c.id = r.course_id) AS course_name, (SELECT c.surah FROM courses c WHERE c.id = r.course_id) AS course_surah, r.delivery_mode, r.series_state, r.join_code, \n             (SELECT p.name_ar FROM places p WHERE p.id = r.place_id) AS place_name \
             FROM rooms r \
             INNER JOIN users u ON u.id = r.teacher_id \
             WHERE 1=1",
        ),
    };

    push_room_list_filters(&mut qb, &auth, &params)?;
    qb.push(" ORDER BY r.created_at DESC");
    qb.push(" LIMIT ");
    qb.push_bind(limit);
    qb.push(" OFFSET ");
    qb.push_bind(offset);

    let mut rooms = qb
        .build_query_as::<RoomPublic>()
        .fetch_all(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // AF-019 phase 5: each item says what the caller may do on it. The list is
    // already scoped (`push_room_list_scope`), so a supervisor's halaqah that
    // is not her own is one of her teachers'.
    let actor = auth.actor();
    for room in &mut rooms {
        let own = room.my_status.as_deref().and_then(authz::EnrollmentStatus::parse);
        let supervises = actor.role == Role::Supervisor && room.teacher_id != actor.id;
        let access = RoomAccess::new(actor, room.teacher_id, room.is_public, room.is_active, own, supervises);
        room.capabilities = Some(access.capabilities());
        // AF-030 (contract 2.2): staff and approved students only.
        room.join_code = room
            .join_code
            .take()
            .filter(|_| access.sees_join_code())
            .map(|c| crate::join_link::display(&c));
    }

    Ok(Json(Paginated {
        items: rooms,
        total,
        limit,
        offset,
    }))
}

pub async fn get_room(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<RoomPublic>, StatusCode> {
    let room = match auth.role {
        Role::Student => sqlx::query_as::<_, RoomPublic>(
            "SELECT r.id, r.name, r.teacher_id, u.name AS teacher_name, r.max_students, r.is_active, r.created_at, \
             r.riwaya::text AS riwaya, r.halaqah_type::text AS halaqah_type, \
             COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved'), 0) AS enrolled_count, \
             COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id), 0) AS sessions_count, \
             r.is_public, r.enrollment_open, r.requires_approval, \
             COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'pending'), 0) AS pending_count, \
             (SELECT e.status FROM enrollments e WHERE e.room_id = r.id AND e.student_id = $2 LIMIT 1) AS my_status, \
             r.description, r.enrollment_deadline_at, r.setup_completed_at, \
             COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id AND s.status = 'completed'), 0) AS completed_sessions_count, \
             r.timezone, r.venue, r.website_listed, r.course_id, (SELECT c.name_ar FROM courses c WHERE c.id = r.course_id) AS course_name, (SELECT c.surah FROM courses c WHERE c.id = r.course_id) AS course_surah, r.delivery_mode, r.series_state, r.join_code, \n             (SELECT p.name_ar FROM places p WHERE p.id = r.place_id) AS place_name \
             FROM rooms r \
             INNER JOIN users u ON u.id = r.teacher_id \
             WHERE r.id = $1",
        )
        .bind(id)
        .bind(auth.id)
        .fetch_optional(&state.db)
        .await,
        Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Teacher => sqlx::query_as::<_, RoomPublic>(
            "SELECT r.id, r.name, r.teacher_id, u.name AS teacher_name, r.max_students, r.is_active, r.created_at, \
             r.riwaya::text AS riwaya, r.halaqah_type::text AS halaqah_type, \
             COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved'), 0) AS enrolled_count, \
             COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id), 0) AS sessions_count, \
             r.is_public, r.enrollment_open, r.requires_approval, \
             COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'pending'), 0) AS pending_count, \
             CAST(NULL AS TEXT) AS my_status, \
             r.description, r.enrollment_deadline_at, r.setup_completed_at, \
             COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id AND s.status = 'completed'), 0) AS completed_sessions_count, \
             r.timezone, r.venue, r.website_listed, r.course_id, (SELECT c.name_ar FROM courses c WHERE c.id = r.course_id) AS course_name, (SELECT c.surah FROM courses c WHERE c.id = r.course_id) AS course_surah, r.delivery_mode, r.series_state, r.join_code, \n             (SELECT p.name_ar FROM places p WHERE p.id = r.place_id) AS place_name \
             FROM rooms r \
             INNER JOIN users u ON u.id = r.teacher_id \
             WHERE r.id = $1",
        )
        .bind(id)
        .fetch_optional(&state.db)
        .await,
    }
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .ok_or(StatusCode::NOT_FOUND)?;

    // AF-019: the room relation decides. Another teacher's halaqah answers
    // 404 (S2), and so does one outside a supervisor's scope (phase 4); a
    // student needs an active halaqah that is public or where she has a
    // pending or approved enrolment. `my_status` is the student's row.
    let own = room.my_status.as_deref().and_then(authz::EnrollmentStatus::parse);
    let supervises = authz::supervises(&state.db, auth.actor(), room.teacher_id).await?;
    let access = RoomAccess::new(
        auth.actor(),
        room.teacher_id,
        room.is_public,
        room.is_active,
        own,
        supervises,
    );
    access.check_view()?;

    let mut room = enrich_room_detail(&state.db, room).await?;
    // AF-030 (contract 2.2): the join code for staff and approved students only.
    room.join_code = room
        .join_code
        .take()
        .filter(|_| access.sees_join_code())
        .map(|c| crate::join_link::display(&c));
    // AF-019 (S2): the invitation token goes to those who may use it to invite
    // (the owner, the admin, her supervisor while she organises it) and to
    // approved students (the live room code).
    if !access.sees_share_token() {
        room.share_token = None;
    }
    room.capabilities = Some(access.capabilities());
    Ok(Json(room))
}

pub async fn create_room(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<CreateRoomRequest>,
) -> Result<Json<RoomPublic>, Refused> {
    // The admin chooses the teacher (below); a teacher creates for herself (a
    // teacher_id in her request is ignored); a supervisor for herself or,
    // AF-019 phase 5, for a teacher of hers (`supervisor_manage`; 404 outside
    // her scope). AF-019 phase 2: a switch answers `403 permission_disabled`.
    let chosen = if auth.can(Permission::RoomAssignTeacher) {
        authz::check(auth.actor(), Permission::RoomCreate)?;
        None
    } else {
        Some(
            authz::room_create_teacher(&state.db, auth.actor(), req.teacher_id, req.is_public == Some(true))
                .await?,
        )
    };

    let name = req.name.trim();
    if name.is_empty() {
        return Err(StatusCode::BAD_REQUEST.into());
    }

    let max_students = req.max_students.unwrap_or(20);
    if max_students < 1 {
        return Err(StatusCode::BAD_REQUEST.into());
    }

    let teacher_id = match chosen {
        Some(tid) => tid,
        None => {
            let tid = req.teacher_id.ok_or(StatusCode::BAD_REQUEST)?;
            if !is_valid_teacher(&state, tid).await? {
                return Err(StatusCode::BAD_REQUEST.into());
            }
            tid
        }
    };

    let id = Uuid::new_v4();

    let riwaya = req
        .riwaya
        .as_deref()
        .and_then(parse_riwaya)
        .unwrap_or("hafs");

    let halaqah_type = req.halaqah_type.as_deref().unwrap_or("hifz");
    parse_halaqah_type(halaqah_type)?;

    let is_public = req.is_public.unwrap_or(false);
    let enrollment_open = req.enrollment_open.unwrap_or(true);
    let requires_approval = req.requires_approval.unwrap_or(true);

    validate_description(req.description.as_deref())?;
    validate_deadline(req.enrollment_deadline_at, Utc::now())?;

    let timezone = req
        .timezone
        .as_deref()
        .and_then(validate_iana_timezone)
        .map(|s| s.to_string())
        .unwrap_or_else(|| default_timezone().to_string());

    // Quota enforcement (open-core seam). No-op in community: `quota()` is None,
    // so neither branch runs — not even the COUNT query. The cloud build injects a
    // provider that returns Some(limit) and these checks bite. Enforcement logic is
    // identical across editions; only the limit value comes from the provider.
    let ent = state
        .entitlements
        .resolve(&EntitlementContext {
            user_id: teacher_id,
            // AF-019 phase 4 (study 6.4): the halaqah teacher's real role.
            role: teacher_role_key(&state, teacher_id).await?,
        })
        .await;

    // max_halaqat: number of active rooms this teacher owns.
    // NOTE: counted per-teacher — the only dimension core knows. Org-level caps,
    // if ever needed, are enforced in cloud's own routes, never by changing this.
    if let Some(limit) = ent.quota("max_halaqat") {
        let current: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM rooms WHERE teacher_id = $1 AND is_active = true",
        )
        .bind(teacher_id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if current >= limit {
            return Err(StatusCode::FORBIDDEN.into());
        }
    }

    // max_students_per_halaqah: ceiling on the room's configured capacity.
    if let Some(limit) = ent.quota("max_students_per_halaqah") {
        if (max_students as i64) > limit {
            return Err(StatusCode::FORBIDDEN.into());
        }
    }

    sqlx::query(
        "INSERT INTO rooms (id, name, teacher_id, max_students, is_active, riwaya, halaqah_type, is_public, enrollment_open, requires_approval, description, enrollment_deadline_at, timezone) \
         VALUES ($1, $2, $3, $4, true, $5, $6::halaqah_type, $7, $8, $9, $10, $11, $12)",
    )
    .bind(id)
    .bind(name)
    .bind(teacher_id)
    .bind(max_students)
    .bind(riwaya)
    .bind(halaqah_type)
    .bind(is_public)
    .bind(enrollment_open)
    .bind(requires_approval)
    .bind(req.description)
    .bind(req.enrollment_deadline_at)
    .bind(&timezone)
    .execute(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = ?e, "create_room insert failed");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    let room = sqlx::query_as::<_, RoomPublic>(
        "SELECT r.id, r.name, r.teacher_id, u.name AS teacher_name, r.max_students, r.is_active, r.created_at, \
         r.riwaya::text AS riwaya, r.halaqah_type::text AS halaqah_type, \
         COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved'), 0) AS enrolled_count, \
         COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id), 0) AS sessions_count, \
         r.is_public, r.enrollment_open, r.requires_approval, \
         COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'pending'), 0) AS pending_count, \
         CAST(NULL AS TEXT) AS my_status, \
         r.description, r.enrollment_deadline_at, r.setup_completed_at, \
             COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id AND s.status = 'completed'), 0) AS completed_sessions_count, \
         r.timezone, r.venue, r.website_listed, r.course_id, (SELECT c.name_ar FROM courses c WHERE c.id = r.course_id) AS course_name, (SELECT c.surah FROM courses c WHERE c.id = r.course_id) AS course_surah, r.delivery_mode, r.series_state, \n             (SELECT p.name_ar FROM places p WHERE p.id = r.place_id) AS place_name \
         FROM rooms r \
         INNER JOIN users u ON u.id = r.teacher_id \
         WHERE r.id = $1",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    crate::services::product_events::track(
        &state.db,
        "halaqah_created",
        Some(auth.id),
        Some(auth.role.key()),
        serde_json::json!({
            "room_id": id,
            "halaqah_type": halaqah_type,
        }),
    )
    .await;

    Ok(Json(room))
}

pub async fn update_room(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateRoomRequest>,
) -> Result<Json<RoomPublic>, RoomError> {
    let existing = sqlx::query_as::<_, RoomPublic>(
        "SELECT r.id, r.name, r.teacher_id, u.name AS teacher_name, r.max_students, r.is_active, r.created_at, \
         r.riwaya::text AS riwaya, r.halaqah_type::text AS halaqah_type, \
         COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved'), 0) AS enrolled_count, \
         COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id), 0) AS sessions_count, \
         r.is_public, r.enrollment_open, r.requires_approval, \
         COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'pending'), 0) AS pending_count, \
         CAST(NULL AS TEXT) AS my_status, \
         r.description, r.enrollment_deadline_at, r.setup_completed_at, \
             COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id AND s.status = 'completed'), 0) AS completed_sessions_count, \
         r.timezone, r.venue, r.website_listed, r.course_id, (SELECT c.name_ar FROM courses c WHERE c.id = r.course_id) AS course_name, (SELECT c.surah FROM courses c WHERE c.id = r.course_id) AS course_surah, r.delivery_mode, r.series_state, \n             (SELECT p.name_ar FROM places p WHERE p.id = r.place_id) AS place_name \
         FROM rooms r \
         INNER JOIN users u ON u.id = r.teacher_id \
         WHERE r.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .ok_or(StatusCode::NOT_FOUND)?;

    let actor = auth.actor();
    // A bare 403 as before; 404 outside a supervisor's scope (phase 4). No
    // teacher switch refuses an edit; `supervisor_manage` off answers
    // `permission_disabled` to a supervisor on her teacher's halaqah (phase 5).
    authz::check_room(&state.db, actor, Permission::RoomEdit, existing.teacher_id).await?;
    // Parts of an edit behind their own switch (AF-019 phase 2): archive or
    // restore, and making a private halaqah public.
    if req.is_active.is_some_and(|a| a != existing.is_active) {
        authz::check_room(&state.db, actor, Permission::RoomArchive, existing.teacher_id).await?;
    }
    if req.is_public == Some(true) && !existing.is_public {
        authz::check_room(&state.db, actor, Permission::RoomMakePublic, existing.teacher_id).await?;
    }
    // AF-024: a course series keeps the مقرر's rules.
    course_room_guard(&state, actor, &existing, &req).await?;

    if req.name.is_none()
        && req.max_students.is_none()
        && req.is_active.is_none()
        && req.riwaya.is_none()
        && req.halaqah_type.is_none()
        && req.is_public.is_none()
        && req.enrollment_open.is_none()
        && req.requires_approval.is_none()
        && req.description.is_none()
        && req.enrollment_deadline_at.is_none()
        && req.timezone.is_none()
    {
        return Err(StatusCode::BAD_REQUEST.into());
    }

    if let Some(ref desc_opt) = req.description {
        validate_description(desc_opt.as_deref())?;
    }
    if let Some(deadline_opt) = &req.enrollment_deadline_at {
        validate_deadline(*deadline_opt, Utc::now())?;
    }

    let timezone = if let Some(ref tz) = req.timezone {
        validate_iana_timezone(tz.trim())
            .ok_or(StatusCode::BAD_REQUEST)?
            .to_string()
    } else {
        existing.timezone.clone()
    };

    if let Some(new_max) = req.max_students {
        let ent = state
            .entitlements
            .resolve(&EntitlementContext {
                user_id: existing.teacher_id,
                role: teacher_role_key(&state, existing.teacher_id).await?,
            })
            .await;
        if let Some(limit) = ent.quota("max_students_per_halaqah") {
            if (new_max as i64) > limit {
                return Err(StatusCode::FORBIDDEN.into());
            }
        }
    }

    let name = req.name.map(|n| n.trim().to_string()).unwrap_or(existing.name.clone());
    let max_students = req.max_students.unwrap_or(existing.max_students);
    let is_active = req.is_active.unwrap_or(existing.is_active);
    let riwaya = req
        .riwaya
        .as_deref()
        .map(|s| parse_riwaya(s).ok_or(StatusCode::BAD_REQUEST))
        .transpose()?
        .map(|s| s.to_string())
        .unwrap_or(existing.riwaya.clone());
    let halaqah_type: String = if let Some(ref s) = req.halaqah_type {
        parse_halaqah_type(s.trim())?.to_string()
    } else {
        existing.halaqah_type.clone()
    };
    let is_public = req.is_public.unwrap_or(existing.is_public);
    let enrollment_open = req.enrollment_open.unwrap_or(existing.enrollment_open);
    let requires_approval = req.requires_approval.unwrap_or(existing.requires_approval);

    if name.is_empty() || max_students < 1 {
        return Err(StatusCode::BAD_REQUEST.into());
    }

    // Same cleanup as archive when deactivating via PUT.
    if existing.is_active && !is_active {
        end_open_activity_for_room(&state, id).await?;
    }
    // Orphan live sessions from archives before this fix would resume on restore — clear them.
    if !existing.is_active && is_active {
        let live_ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM sessions WHERE room_id = $1 AND status::text = 'in_progress'",
        )
        .bind(id)
        .fetch_all(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if !live_ids.is_empty() {
            sqlx::query(
                "UPDATE sessions SET status = 'cancelled'::session_status \
                 WHERE room_id = $1 AND status::text = 'in_progress'",
            )
            .bind(id)
            .execute(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            for sid in live_ids {
                crate::api::ws::signaling::on_session_ended(&state, sid).await;
            }
        }
    }

    let desc_present = req.description.is_some();
    let desc_sql: Option<String> = req.description.clone().and_then(|x| x);
    let deadline_present = req.enrollment_deadline_at.is_some();
    let deadline_sql: Option<DateTime<Utc>> = req.enrollment_deadline_at.clone().and_then(|x| x);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    sqlx::query(
        "UPDATE rooms SET name = $1, max_students = $2, is_active = $3, riwaya = $4, \
         halaqah_type = $5::halaqah_type, is_public = $6, enrollment_open = $7, requires_approval = $8, \
         description = CASE WHEN $9 THEN $10 ELSE description END, \
         enrollment_deadline_at = CASE WHEN $11 THEN $12 ELSE enrollment_deadline_at END, \
         timezone = $13 \
         WHERE id = $14",
    )
    .bind(&name)
    .bind(max_students)
    .bind(is_active)
    .bind(&riwaya)
    .bind(&halaqah_type)
    .bind(is_public)
    .bind(enrollment_open)
    .bind(requires_approval)
    .bind(desc_present)
    .bind(desc_sql)
    .bind(deadline_present)
    .bind(deadline_sql)
    .bind(&timezone)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    // Name, time zone and archive state show up in the Google events.
    crate::google::sync::enqueue_room_sync(&mut *tx, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    // AF-035: archived through the edit: its Meet rooms are retired too.
    let retired = if existing.is_active && !is_active {
        crate::google::meet_space::retire_room(&mut tx, id)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    } else {
        Vec::new()
    };
    tx.commit()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    crate::google::meet_space::close_all(&state, &retired).await;

    let room = sqlx::query_as::<_, RoomPublic>(
        "SELECT r.id, r.name, r.teacher_id, u.name AS teacher_name, r.max_students, r.is_active, r.created_at, \
         r.riwaya::text AS riwaya, r.halaqah_type::text AS halaqah_type, \
         COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved'), 0) AS enrolled_count, \
         COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id), 0) AS sessions_count, \
         r.is_public, r.enrollment_open, r.requires_approval, \
         COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'pending'), 0) AS pending_count, \
         CAST(NULL AS TEXT) AS my_status, \
         r.description, r.enrollment_deadline_at, r.setup_completed_at, \
             COALESCE((SELECT COUNT(*)::bigint FROM sessions s WHERE s.room_id = r.id AND s.status = 'completed'), 0) AS completed_sessions_count, \
         r.timezone, r.venue, r.website_listed, r.course_id, (SELECT c.name_ar FROM courses c WHERE c.id = r.course_id) AS course_name, (SELECT c.surah FROM courses c WHERE c.id = r.course_id) AS course_surah, r.delivery_mode, r.series_state, \n             (SELECT p.name_ar FROM places p WHERE p.id = r.place_id) AS place_name \
         FROM rooms r \
         INNER JOIN users u ON u.id = r.teacher_id \
         WHERE r.id = $1",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(room))
}

/// Cancel live + future scheduled sessions and pause recurring schedules for a room.
/// Completes WS/attendance cleanup for any session that was `in_progress`.
async fn end_open_activity_for_room(state: &AppState, room_id: Uuid) -> Result<(), StatusCode> {
    let live_ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM sessions WHERE room_id = $1 AND status::text = 'in_progress'",
    )
    .bind(room_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    sqlx::query(
        "UPDATE sessions SET status = 'cancelled'::session_status \
         WHERE room_id = $1 AND status::text IN ('in_progress', 'scheduled')",
    )
    .bind(room_id)
    .execute(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    sqlx::query("UPDATE schedules SET is_active = false WHERE room_id = $1 AND is_active = true")
        .bind(room_id)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    for sid in live_ids {
        crate::api::ws::signaling::on_session_ended(state, sid).await;
    }
    Ok(())
}

/// Deactivates the room (archive). Historical enrollments, completed sessions, and recitations are preserved.
/// Live and future scheduled sessions are cancelled so teacher/student live UI clears immediately.
pub async fn delete_room(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, RoomError> {
    let row: Option<(Uuid, bool)> = sqlx::query_as("SELECT teacher_id, is_active FROM rooms WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((teacher_id, was_active)) = row else {
        return Err(StatusCode::NOT_FOUND.into());
    };

    authz::check_room(&state.db, auth.actor(), Permission::RoomArchive, teacher_id).await?;
    // AF-024: archiving a course series is deleting it (series rules).
    if was_active {
        if let Some(facts) = crate::courses::series_of_room(&state.db, id)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        {
            crate::courses::guard_series_archive(&facts, auth.actor(), Utc::now())?;
        }
    }

    if !was_active {
        return Ok(StatusCode::NO_CONTENT);
    }

    end_open_activity_for_room(&state, id).await?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let result = sqlx::query("UPDATE rooms SET is_active = false WHERE id = $1 AND is_active = true")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if result.rows_affected() == 0 {
        return Err(StatusCode::NOT_FOUND.into());
    }
    // Future sessions were cancelled above: cancel them in Google too.
    crate::google::sync::enqueue_room_sync(&mut *tx, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    // AF-035: its Meet rooms made by Afifa are retired (closed after the commit).
    let retired = crate::google::meet_space::retire_room(&mut tx, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    crate::google::meet_space::close_all(&state, &retired).await;

    Ok(StatusCode::NO_CONTENT)
}

/// Permanently removes an **archived** room and its related data (sessions, enrollments, schedules,
/// recitations for that room, share links). Active rooms must be archived first.
pub async fn purge_room(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, StatusCode> {
    // AF-019 (S5): deleting a halaqah with its sessions, attendance and
    // recitations for good is for the admin only; a teacher archives.
    authz::require(auth.actor(), Permission::RoomPurge)?;

    let row: Option<(Uuid, bool, String)> =
        sqlx::query_as("SELECT teacher_id, is_active, name FROM rooms WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((teacher_id, is_active, room_name)) = row else {
        return Err(StatusCode::NOT_FOUND);
    };

    if is_active {
        return Err(StatusCode::CONFLICT);
    }

    // Clear any leftover live state before cascades remove sessions.
    end_open_activity_for_room(&state, id).await?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Recitations SET NULL on room/session delete — remove them explicitly for a true purge.
    sqlx::query(
        "DELETE FROM recitations \
         WHERE room_id = $1 \
            OR session_id IN (SELECT id FROM sessions WHERE room_id = $1)",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // share_links has no FK to rooms/sessions.
    sqlx::query(
        "DELETE FROM share_links \
         WHERE (target_type IN ('halaqah', 'invite') AND target_id = $1) \
            OR (target_type = 'session' AND target_id IN (SELECT id FROM sessions WHERE room_id = $1))",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // The links go with the room: queue the Google deletions first.
    crate::google::sync::enqueue_room_release(&mut *tx, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    // AF-035: its Meet rooms go with it (cascade); closed after the commit.
    let retired = crate::google::meet_space::active_of_room(&mut tx, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let result = sqlx::query("DELETE FROM rooms WHERE id = $1 AND is_active = false")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if result.rows_affected() == 0 {
        return Err(StatusCode::NOT_FOUND);
    }

    // AF-019 phase 2: the purge is audited in the same transaction.
    crate::audit::record(
        &mut tx,
        crate::audit::Who::from(&auth),
        crate::audit::Action::RoomPurged,
        crate::audit::Target::room(id, &room_name),
        serde_json::json!({ "name": room_name, "teacher_id": teacher_id }),
        crate::audit::known_ip(ip),
    )
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    tx.commit()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    crate::google::meet_space::close_all(&state, &retired).await;

    Ok(StatusCode::NO_CONTENT)
}

#[derive(serde::Serialize)]
pub struct SetupCompleteResponse {
    pub setup_completed_at: DateTime<Utc>,
}

#[derive(serde::Serialize)]
pub struct SetupErrorBody {
    pub code: &'static str,
    pub message: &'static str,
}

/// Mark room setup complete once at least one session exists. Idempotent.
pub async fn complete_room_setup(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<SetupCompleteResponse>, (StatusCode, Json<SetupErrorBody>)> {
    let row: Option<(Uuid, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT teacher_id, setup_completed_at FROM rooms WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(SetupErrorBody {
                        code: "server_error",
                        message: "server error",
                    }),
                )
            })?;

    let Some((teacher_id, existing)) = row else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(SetupErrorBody {
                code: "not_found",
                message: "room not found",
            }),
        ));
    };

    if let Err(refused) =
        authz::check_room(&state.db, auth.actor(), Permission::RoomEdit, teacher_id).await
    {
        let (code, message) = match refused {
            Refused::Disabled => (authz::PERMISSION_DISABLED, authz::PERMISSION_DISABLED_MESSAGE),
            Refused::Status(StatusCode::NOT_FOUND) => ("not_found", "room not found"),
            Refused::Status(StatusCode::FORBIDDEN) => ("forbidden", "forbidden"),
            Refused::Status(_) => ("server_error", "server error"),
        };
        return Err((refused.status(), Json(SetupErrorBody { code, message })));
    }

    if let Some(at) = existing {
        return Ok(Json(SetupCompleteResponse {
            setup_completed_at: at,
        }));
    }

    let session_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM sessions WHERE room_id = $1",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(SetupErrorBody {
                code: "server_error",
                message: "server error",
            }),
        )
    })?;

    if session_count < 1 {
        return Err((
            StatusCode::CONFLICT,
            Json(SetupErrorBody {
                code: "no_session",
                message: "schedule a session before completing setup",
            }),
        ));
    }

    let at: DateTime<Utc> = sqlx::query_scalar(
        "UPDATE rooms SET setup_completed_at = NOW() \
         WHERE id = $1 AND setup_completed_at IS NULL \
         RETURNING setup_completed_at",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(SetupErrorBody {
                code: "server_error",
                message: "server error",
            }),
        )
    })?;

    Ok(Json(SetupCompleteResponse {
        setup_completed_at: at,
    }))
}

#[derive(Debug, Serialize)]
pub struct StudentMemoryLastStop {
    pub surah: i32,
    pub ayah_end: i32,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct StudentMemoryNextTarget {
    pub surah: i32,
    pub ayah_start: i32,
    pub ayah_end: i32,
    pub recitation_id: Uuid,
}

#[derive(Debug, Serialize)]
pub struct StudentMemoryRow {
    pub student_id: Uuid,
    pub student_name: String,
    pub last_stop: Option<StudentMemoryLastStop>,
    /// AF-052: her newest graded or completed recitation of this series'
    /// مقرر's سورة in this room (the rule of `last_stop`, filtered to that
    /// سورة). Null in a free حلقة, under a مقرر with no سورة, and while she
    /// has none.
    pub surah_last_stop: Option<StudentMemoryLastStop>,
    pub recurring_error: Option<String>,
    pub next_target: Option<StudentMemoryNextTarget>,
    /// AF-049 phase B3 (S2): in a course series whose مقرر has a سورة, the
    /// highest آية of that سورة her graded or completed recitations in the
    /// مقرر's series cover (D12; the viewer's record scope, as
    /// `course_focus`); null while nothing is counted, and outside such a
    /// series.
    pub surah_furthest_ayah: Option<i32>,
    /// The آيات of that سورة; null outside a course series with a سورة.
    pub surah_ayahs_total: Option<i32>,
}

#[derive(FromRow)]
struct StudentMemoryDbRow {
    student_id: Uuid,
    student_name: String,
    last_stop_surah: Option<i32>,
    last_stop_ayah_end: Option<i32>,
    last_stop_at: Option<DateTime<Utc>>,
    surah_stop_surah: Option<i32>,
    surah_stop_ayah_end: Option<i32>,
    surah_stop_at: Option<DateTime<Utc>>,
    recurring_error: Option<String>,
    next_surah: Option<i32>,
    next_ayah_start: Option<i32>,
    next_ayah_end: Option<i32>,
    next_recitation_id: Option<Uuid>,
}

/// GET `/api/rooms/{id}/student-memory` — per-enrollee last stop, recurring error, next target.
pub async fn student_memory(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<StudentMemoryRow>>, StatusCode> {
    // AF-052: the سورة of the series' مقرر (null in a free حلقة or a مقرر
    // without one) feeds `surah_last_stop`.
    let room: Option<(Uuid, Option<Uuid>, Option<i16>)> = sqlx::query_as(
        "SELECT r.teacher_id, r.course_id, c.surah \
         FROM rooms r LEFT JOIN courses c ON c.id = r.course_id \
         WHERE r.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let (teacher_id, course_id, course_surah) = room.ok_or(StatusCode::NOT_FOUND)?;
    // Her supervisor sees it too (phase 4); 404 outside a supervisor's scope.
    authz::check_room(&state.db, auth.actor(), Permission::EnrollmentsView, teacher_id)
        .await
        .map_err(Refused::status)?;

    let rows: Vec<StudentMemoryDbRow> = sqlx::query_as(
        "SELECT e.student_id, u.name AS student_name, \
                ls.surah AS last_stop_surah, ls.ayah_end AS last_stop_ayah_end, \
                ls.created_at AS last_stop_at, \
                ss.surah AS surah_stop_surah, ss.ayah_end AS surah_stop_ayah_end, \
                ss.created_at AS surah_stop_at, \
                re.error_category AS recurring_error, \
                nt.surah AS next_surah, nt.ayah_start AS next_ayah_start, \
                nt.ayah_end AS next_ayah_end, nt.id AS next_recitation_id \
         FROM enrollments e \
         INNER JOIN users u ON u.id = e.student_id \
         LEFT JOIN LATERAL ( \
             SELECT r.surah, r.ayah_end, r.created_at \
             FROM recitations r \
             WHERE r.room_id = e.room_id \
               AND r.student_id = e.student_id \
               AND (r.grade IS NOT NULL OR r.plan_status = 'completed') \
             ORDER BY r.created_at DESC \
             LIMIT 1 \
         ) ls ON TRUE \
         LEFT JOIN LATERAL ( \
             SELECT r.surah, r.ayah_end, r.created_at \
             FROM recitations r \
             WHERE $2::int IS NOT NULL \
               AND r.room_id = e.room_id \
               AND r.student_id = e.student_id \
               AND r.surah = $2::int \
               AND (r.grade IS NOT NULL OR r.plan_status = 'completed') \
             ORDER BY r.created_at DESC \
             LIMIT 1 \
         ) ss ON TRUE \
         LEFT JOIN LATERAL ( \
             SELECT ea.error_category::text AS error_category \
             FROM error_annotations ea \
             INNER JOIN recitations r ON r.id = ea.recitation_id \
             WHERE r.room_id = e.room_id \
               AND r.student_id = e.student_id \
               AND ea.annotation_kind = 'error' \
               AND ea.status = 'open' \
             GROUP BY ea.error_category \
             ORDER BY COUNT(*) DESC \
             LIMIT 1 \
         ) re ON TRUE \
         LEFT JOIN LATERAL ( \
             SELECT r.id, r.surah, r.ayah_start, r.ayah_end \
             FROM recitations r \
             WHERE r.room_id = e.room_id \
               AND r.student_id = e.student_id \
               AND r.plan_status = 'planned' \
             ORDER BY r.order_index ASC, r.created_at ASC \
             LIMIT 1 \
         ) nt ON TRUE \
         WHERE e.room_id = $1 AND e.status = 'approved' \
         ORDER BY u.name ASC",
    )
    .bind(id)
    .bind(course_surah.map(i32::from))
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // AF-049 phase B3 (S2): her place in the سورة of this series' مقرر.
    let progress = match course_id {
        Some(course) => {
            let pairs: Vec<(Uuid, Uuid)> = rows.iter().map(|r| (r.student_id, course)).collect();
            crate::courses::focus::progress_of(&state.db, auth.actor(), &pairs)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        }
        None => Default::default(),
    };

    let out = rows
        .into_iter()
        .map(|r| {
            let surah = course_id.and_then(|c| progress.get(&(r.student_id, c)));
            let last_stop = match (r.last_stop_surah, r.last_stop_ayah_end, r.last_stop_at) {
                (Some(surah), Some(ayah_end), Some(at)) => Some(StudentMemoryLastStop {
                    surah,
                    ayah_end,
                    at,
                }),
                _ => None,
            };
            let surah_last_stop = match (r.surah_stop_surah, r.surah_stop_ayah_end, r.surah_stop_at)
            {
                (Some(surah), Some(ayah_end), Some(at)) => Some(StudentMemoryLastStop {
                    surah,
                    ayah_end,
                    at,
                }),
                _ => None,
            };
            let next_target = match (
                r.next_surah,
                r.next_ayah_start,
                r.next_ayah_end,
                r.next_recitation_id,
            ) {
                (Some(surah), Some(ayah_start), Some(ayah_end), Some(recitation_id)) => {
                    Some(StudentMemoryNextTarget {
                        surah,
                        ayah_start,
                        ayah_end,
                        recitation_id,
                    })
                }
                _ => None,
            };
            StudentMemoryRow {
                student_id: r.student_id,
                student_name: r.student_name,
                last_stop,
                surah_last_stop,
                recurring_error: r.recurring_error,
                next_target,
                surah_furthest_ayah: surah.and_then(|p| p.coverage.furthest),
                surah_ayahs_total: surah.map(|p| p.ayahs_total),
            }
        })
        .collect();

    Ok(Json(out))
}
