// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use std::collections::BTreeSet;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{Datelike, DateTime, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde::Deserialize;
use serde_json::json;
use sqlx::postgres::PgConnection;
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::api::extractors::AuthenticatedUser;
use crate::api::types::{
    CreateSessionsResponse, DeleteGroupResult, Paginated, SessionAttendanceRow, SessionDetailResponse,
    SessionLivePublicItem, SessionPublic, SessionStatsResponse,
};
use crate::api::AppState;
use crate::authz::{self, Permission, Refused, Role};
use crate::notifications::{enqueue, format_session_time_dual, TemplateVars};
use crate::services::ics::{build_session_ics, ics_calendar_response, SessionIcsInput};
use crate::timezone::{default_timezone, parse_tz};

#[derive(FromRow)]
struct SessionLivePublicRow {
    #[sqlx(flatten)]
    session: SessionPublic,
    is_room_teacher: bool,
    my_enrollment_status: Option<String>,
    requires_approval: bool,
    enrollment_open: bool,
}

#[derive(Deserialize)]
pub struct ListSessionsQuery {
    pub room_id: Option<Uuid>,
    pub status: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

fn push_session_list_filters<'a>(
    qb: &mut QueryBuilder<'a, sqlx::Postgres>,
    params: &'a ListSessionsQuery,
) {
    // Archived halaqat must not appear in calendar, home, or room session lists.
    qb.push(" AND r.is_active = true");
    if let Some(rid) = params.room_id {
        qb.push(" AND s.room_id = ");
        qb.push_bind(rid);
    }
    if let Some(st) = &params.status {
        let t = st.trim();
        if matches!(t, "scheduled" | "in_progress" | "completed" | "cancelled") {
            qb.push(" AND s.status::text = ");
            qb.push_bind(t);
        }
    }
    if let Some(from) = params.from {
        qb.push(" AND s.scheduled_at >= ");
        qb.push_bind(from);
    }
    if let Some(to) = params.to {
        qb.push(" AND s.scheduled_at <= ");
        qb.push_bind(to);
    }
}

#[derive(Deserialize)]
pub struct CreateSessionRequest {
    /// When null, a private halaqah is auto-created for the teacher (session-first flow).
    pub room_id: Option<Uuid>,
    pub title: Option<String>,
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: Option<i32>,
    pub notes: Option<String>,
    /// Days of week: 0 = Monday … 6 = Sunday
    pub repeat_days: Option<Vec<i16>>,
    pub repeat_weeks: Option<i32>,
    pub repeat_end_date: Option<DateTime<Utc>>,
    /// Optional name for an auto-created halaqah when `room_id` is null.
    pub group_name: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateSessionRequest {
    pub title: Option<String>,
    pub scheduled_at: Option<DateTime<Utc>>,
    pub duration_minutes: Option<i32>,
    pub status: Option<String>,
    pub notes: Option<String>,
}

#[derive(Deserialize)]
pub struct AttendanceUpdateRequest {
    pub attendance: Vec<AttendanceItem>,
}

#[derive(Deserialize)]
pub struct AttendanceItem {
    pub student_id: Uuid,
    pub attended: bool,
    pub attendance_note: Option<String>,
}

fn json_err(status: StatusCode, code: &'static str) -> (StatusCode, Json<serde_json::Value>) {
    (status, Json(json!({ "code": code })))
}

/// A refused session change: the unchanged `{"code": "forbidden"}`, the
/// `permission_disabled` body when the teacher's switch is off (AF-019 phase
/// 2), or `404 {"code": "not_found"}` outside a supervisor's scope (phase 4).
fn denied(r: impl Into<Refused>) -> (StatusCode, Json<serde_json::Value>) {
    r.into().json()
}

/// AF-024: the course rules on these routes (`courses::guard_session_change`)
/// for the room of a session; a free room passes.
async fn course_guard(
    state: &AppState,
    actor: authz::Actor,
    room_id: Uuid,
    change: crate::courses::SessionChange,
) -> Result<(), (StatusCode, Json<serde_json::Value>)> {
    let facts = crate::courses::series_of_room(&state.db, room_id)
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
    match facts {
        Some(f) => crate::courses::guard_session_change(&f, actor, change, Utc::now()).map_err(|g| g.json()),
        None => Ok(()),
    }
}

/// Returns true if another non-cancelled session overlaps [start, start + duration).
async fn has_overlap(
    pool: &PgPool,
    room_id: Uuid,
    start: DateTime<Utc>,
    duration_minutes: i32,
    exclude_session_id: Option<Uuid>,
) -> Result<bool, StatusCode> {
    if duration_minutes <= 0 {
        return Ok(true);
    }
    let end = start + Duration::minutes(duration_minutes as i64);
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM sessions s
            WHERE s.room_id = $1
            AND s.status::text <> 'cancelled'
            AND ($2::uuid IS NULL OR s.id <> $2)
            AND s.scheduled_at < $3
            AND $4 < s.scheduled_at + (s.duration_minutes || ' minutes')::interval
        )",
    )
    .bind(room_id)
    .bind(exclude_session_id)
    .bind(end)
    .bind(start)
    .fetch_one(pool)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(exists)
}

async fn has_overlap_tx(
    conn: &mut PgConnection,
    room_id: Uuid,
    start: DateTime<Utc>,
    duration_minutes: i32,
    exclude_session_id: Option<Uuid>,
) -> Result<bool, StatusCode> {
    if duration_minutes <= 0 {
        return Ok(true);
    }
    let end = start + Duration::minutes(duration_minutes as i64);
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM sessions s
            WHERE s.room_id = $1
            AND s.status::text <> 'cancelled'
            AND ($2::uuid IS NULL OR s.id <> $2)
            AND s.scheduled_at < $3
            AND $4 < s.scheduled_at + (s.duration_minutes || ' minutes')::interval
        )",
    )
    .bind(room_id)
    .bind(exclude_session_id)
    .bind(end)
    .bind(start)
    .fetch_one(conn)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(exists)
}

/// One session as the API reports it (venue rule applied, see
/// [`crate::google::apply_session_venue`]).
pub(crate) async fn fetch_session_public(
    state: &AppState,
    session_id: Uuid,
) -> Result<Option<SessionPublic>, StatusCode> {
    let row: Option<SessionPublic> = sqlx::query_as::<Postgres, SessionPublic>(
        "SELECT s.id, s.room_id, r.name AS room_name, r.teacher_id, s.title, s.scheduled_at, s.duration_minutes, \
         s.status::text AS status, s.notes, s.recurrence_group_id, s.recurrence_rule, s.schedule_id, s.created_at, s.started_at, \
         r.timezone AS room_timezone, COALESCE(s.venue, r.venue) AS venue, NULL::text AS meet_url, (COALESCE(NULLIF(btrim(s.meet_link), ''), NULLIF(btrim(r.meet_link), '')) IS NOT NULL) AS has_meet_link, s.sequence_no, r.delivery_mode, r.course_id, (SELECT c.name_ar FROM courses c WHERE c.id = r.course_id) AS course_name, (SELECT c.surah FROM courses c WHERE c.id = r.course_id) AS course_surah, \n         (SELECT p.name_ar FROM places p WHERE p.id = COALESCE(s.place_id, r.place_id)) AS place_name \
         FROM sessions s \
         INNER JOIN rooms r ON r.id = s.room_id \
         WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let enabled = crate::join_link::meet_delivery_enabled_or_default(&state.db).await;
    Ok(row.map(|mut session| {
        crate::google::apply_session_venue(&mut session, enabled);
        session
    }))
}

/// [`crate::google::apply_session_venue`] on every session of a list, and
/// (AF-030, contract 2.2) the join code where the actor may see it.
async fn apply_venue_rules(
    state: &AppState,
    actor: authz::Actor,
    sessions: &mut [SessionPublic],
) -> Result<(), StatusCode> {
    let enabled = crate::join_link::meet_delivery_enabled_or_default(&state.db).await;
    for session in sessions.iter_mut() {
        crate::google::apply_session_venue(session, enabled);
    }
    crate::join_link::fill_session_codes(&state.db, actor, sessions)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn list_sessions(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(params): Query<ListSessionsQuery>,
) -> Result<Json<Paginated<SessionPublic>>, StatusCode> {
    let limit = params.limit.unwrap_or(50).clamp(1, 100);
    let offset = params.offset.unwrap_or(0).max(0);

    let mut qb_count = QueryBuilder::new(
        "SELECT COUNT(s.id)::bigint FROM sessions s INNER JOIN rooms r ON r.id = s.room_id WHERE 1=1",
    );
    authz::push_room_scope(&mut qb_count, auth.actor(), "r");
    push_session_list_filters(&mut qb_count, &params);
    let total: i64 = qb_count
        .build_query_scalar()
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut qb = QueryBuilder::new(
        "SELECT s.id, s.room_id, r.name AS room_name, r.teacher_id, s.title, s.scheduled_at, s.duration_minutes, \
         s.status::text AS status, s.notes, s.recurrence_group_id, s.recurrence_rule, s.schedule_id, s.created_at, s.started_at, \
         r.timezone AS room_timezone, COALESCE(s.venue, r.venue) AS venue, NULL::text AS meet_url, (COALESCE(NULLIF(btrim(s.meet_link), ''), NULLIF(btrim(r.meet_link), '')) IS NOT NULL) AS has_meet_link, s.sequence_no, r.delivery_mode, r.course_id, (SELECT c.name_ar FROM courses c WHERE c.id = r.course_id) AS course_name, (SELECT c.surah FROM courses c WHERE c.id = r.course_id) AS course_surah, \n         (SELECT p.name_ar FROM places p WHERE p.id = COALESCE(s.place_id, r.place_id)) AS place_name \
         FROM sessions s \
         INNER JOIN rooms r ON r.id = s.room_id \
         WHERE 1=1",
    );
    authz::push_room_scope(&mut qb, auth.actor(), "r");
    push_session_list_filters(&mut qb, &params);
    qb.push(" ORDER BY s.scheduled_at ASC");
    qb.push(" LIMIT ");
    qb.push_bind(limit);
    qb.push(" OFFSET ");
    qb.push_bind(offset);
    let mut rows = qb
        .build_query_as::<SessionPublic>()
        .fetch_all(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    apply_venue_rules(&state, auth.actor(), &mut rows).await?;
    Ok(Json(Paginated {
        items: rows,
        total,
        limit,
        offset,
    }))
}

pub async fn session_stats(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<SessionStatsResponse>, StatusCode> {
    let (total, completed, scheduled, cancelled): (i64, i64, i64, i64) = match auth.role {
        Role::Admin | Role::PlatformStaff => sqlx::query_as(
            "SELECT COUNT(*)::bigint, \
             COUNT(*) FILTER (WHERE s.status::text = 'completed')::bigint, \
             COUNT(*) FILTER (WHERE s.status::text = 'scheduled')::bigint, \
             COUNT(*) FILTER (WHERE s.status::text = 'cancelled')::bigint \
             FROM sessions s \
             INNER JOIN rooms r ON r.id = s.room_id \
             WHERE r.is_active = true",
        )
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        Role::Teacher => sqlx::query_as(
            "SELECT COUNT(*)::bigint, \
             COUNT(*) FILTER (WHERE s.status::text = 'completed')::bigint, \
             COUNT(*) FILTER (WHERE s.status::text = 'scheduled')::bigint, \
             COUNT(*) FILTER (WHERE s.status::text = 'cancelled')::bigint \
             FROM sessions s \
             INNER JOIN rooms r ON r.id = s.room_id \
             WHERE r.teacher_id = $1 AND r.is_active = true",
        )
        .bind(auth.id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        // AF-019 phase 4 (study 6.4): the teacher's figures over her scope.
        Role::Supervisor => sqlx::query_as(&format!(
            "SELECT COUNT(*)::bigint, \
             COUNT(*) FILTER (WHERE s.status::text = 'completed')::bigint, \
             COUNT(*) FILTER (WHERE s.status::text = 'scheduled')::bigint, \
             COUNT(*) FILTER (WHERE s.status::text = 'cancelled')::bigint \
             FROM sessions s \
             INNER JOIN rooms r ON r.id = s.room_id \
             WHERE {} AND r.is_active = true",
            authz::supervisor_scope_sql("r.teacher_id", "$1")
        ))
        .bind(auth.id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        Role::Student => sqlx::query_as(
            "SELECT COUNT(*)::bigint, \
             COUNT(*) FILTER (WHERE s.status::text = 'completed')::bigint, \
             COUNT(*) FILTER (WHERE s.status::text = 'scheduled')::bigint, \
             COUNT(*) FILTER (WHERE s.status::text = 'cancelled')::bigint \
             FROM sessions s \
             INNER JOIN rooms r ON r.id = s.room_id \
             WHERE r.is_active = true \
             AND EXISTS (SELECT 1 FROM enrollments e WHERE e.room_id = s.room_id AND e.student_id = $1 AND e.status = 'approved')",
        )
        .bind(auth.id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
    };

    let avg_attendance_pct: f64 = if completed == 0 {
        0.0
    } else {
        let avg: Option<f64> = match auth.role {
            Role::Admin | Role::PlatformStaff => sqlx::query_scalar(
                "SELECT AVG(sub.pct)::float8 FROM ( \
                    SELECT CASE WHEN COUNT(*) = 0 THEN 0 ELSE \
                    (COUNT(*) FILTER (WHERE sa.attended))::float8 / COUNT(*)::float8 * 100 END AS pct \
                    FROM session_attendance sa \
                    INNER JOIN sessions s ON s.id = sa.session_id \
                    INNER JOIN rooms r ON r.id = s.room_id \
                    WHERE s.status::text = 'completed' AND r.is_active = true \
                    GROUP BY sa.session_id \
                ) sub",
            )
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            Role::Teacher => sqlx::query_scalar(
                "SELECT AVG(sub.pct)::float8 FROM ( \
                    SELECT CASE WHEN COUNT(*) = 0 THEN 0 ELSE \
                    (COUNT(*) FILTER (WHERE sa.attended))::float8 / COUNT(*)::float8 * 100 END AS pct \
                    FROM session_attendance sa \
                    INNER JOIN sessions s ON s.id = sa.session_id \
                    INNER JOIN rooms r ON r.id = s.room_id \
                    WHERE s.status::text = 'completed' AND r.teacher_id = $1 AND r.is_active = true \
                    GROUP BY sa.session_id \
                ) sub",
            )
            .bind(auth.id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            Role::Supervisor => sqlx::query_scalar(&format!(
                "SELECT AVG(sub.pct)::float8 FROM ( \
                    SELECT CASE WHEN COUNT(*) = 0 THEN 0 ELSE \
                    (COUNT(*) FILTER (WHERE sa.attended))::float8 / COUNT(*)::float8 * 100 END AS pct \
                    FROM session_attendance sa \
                    INNER JOIN sessions s ON s.id = sa.session_id \
                    INNER JOIN rooms r ON r.id = s.room_id \
                    WHERE s.status::text = 'completed' AND {} AND r.is_active = true \
                    GROUP BY sa.session_id \
                ) sub",
                authz::supervisor_scope_sql("r.teacher_id", "$1")
            ))
            .bind(auth.id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            Role::Student => Some(0.0),
        };
        avg.unwrap_or(0.0)
    };

    Ok(Json(SessionStatsResponse {
        total,
        completed,
        scheduled,
        cancelled,
        avg_attendance_pct: (avg_attendance_pct * 10.0).round() / 10.0,
    }))
}

pub async fn list_for_room(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Result<Json<Vec<SessionPublic>>, StatusCode> {
    authz::require_member(&state.db, auth.actor(), room_id).await?;
    let mut qb = QueryBuilder::new(
        "SELECT s.id, s.room_id, r.name AS room_name, r.teacher_id, s.title, s.scheduled_at, s.duration_minutes, \
         s.status::text AS status, s.notes, s.recurrence_group_id, s.recurrence_rule, s.schedule_id, s.created_at, \
         r.timezone AS room_timezone, COALESCE(s.venue, r.venue) AS venue, NULL::text AS meet_url, (COALESCE(NULLIF(btrim(s.meet_link), ''), NULLIF(btrim(r.meet_link), '')) IS NOT NULL) AS has_meet_link, s.sequence_no, r.delivery_mode, r.course_id, (SELECT c.name_ar FROM courses c WHERE c.id = r.course_id) AS course_name, (SELECT c.surah FROM courses c WHERE c.id = r.course_id) AS course_surah, \n         (SELECT p.name_ar FROM places p WHERE p.id = COALESCE(s.place_id, r.place_id)) AS place_name \
         FROM sessions s \
         INNER JOIN rooms r ON r.id = s.room_id \
         WHERE s.room_id = ",
    );
    qb.push_bind(room_id);
    qb.push(" AND r.is_active = true");
    authz::push_room_scope(&mut qb, auth.actor(), "r");
    qb.push(" ORDER BY s.scheduled_at ASC");
    let mut rows = qb
        .build_query_as::<SessionPublic>()
        .fetch_all(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    apply_venue_rules(&state, auth.actor(), &mut rows).await?;
    Ok(Json(rows))
}

/// `GET /api/sessions/upcoming` query.
#[derive(Deserialize, Default)]
pub struct UpcomingQuery {
    /// AF-065: `true` = only the حلقات of the halaqat she teaches herself
    /// (the «حلقاتي» block of a مشرفة المنصة, who otherwise sees every one).
    #[serde(default)]
    pub mine: Option<bool>,
}

pub async fn upcoming(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<UpcomingQuery>,
) -> Result<Json<Vec<SessionPublic>>, StatusCode> {
    let mut qb = QueryBuilder::new(
        "SELECT s.id, s.room_id, r.name AS room_name, r.teacher_id, s.title, s.scheduled_at, s.duration_minutes, \
         s.status::text AS status, s.notes, s.recurrence_group_id, s.recurrence_rule, s.schedule_id, s.created_at, \
         r.timezone AS room_timezone, COALESCE(s.venue, r.venue) AS venue, NULL::text AS meet_url, (COALESCE(NULLIF(btrim(s.meet_link), ''), NULLIF(btrim(r.meet_link), '')) IS NOT NULL) AS has_meet_link, s.sequence_no, r.delivery_mode, r.course_id, (SELECT c.name_ar FROM courses c WHERE c.id = r.course_id) AS course_name, (SELECT c.surah FROM courses c WHERE c.id = r.course_id) AS course_surah, \n         (SELECT p.name_ar FROM places p WHERE p.id = COALESCE(s.place_id, r.place_id)) AS place_name \
         FROM sessions s \
         INNER JOIN rooms r ON r.id = s.room_id \
         WHERE s.status::text = 'scheduled' \
         AND r.is_active = true",
    );
    authz::push_room_scope(&mut qb, auth.actor(), "r");
    if q.mine == Some(true) {
        // Hers to start: a حلقة stays here until its scheduled end, so the
        // start button does not vanish the minute it is due.
        qb.push(" AND s.scheduled_at + make_interval(mins => s.duration_minutes) > NOW() AND r.teacher_id = ");
        qb.push_bind(auth.id);
    } else {
        qb.push(" AND s.scheduled_at > NOW()");
    }
    qb.push(" ORDER BY s.scheduled_at ASC LIMIT 5");
    let mut rows = qb
        .build_query_as::<SessionPublic>()
        .fetch_all(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    apply_venue_rules(&state, auth.actor(), &mut rows).await?;
    Ok(Json(rows))
}

/// All `in_progress` sessions in **active public** rooms (discovery). Includes whether the caller is
/// the room teacher and (for students) enrollment status in that room.
pub async fn list_live_public_sessions(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<Vec<SessionLivePublicItem>>, StatusCode> {
    let rows = sqlx::query_as::<_, SessionLivePublicRow>(
        r#"SELECT s.id, s.room_id, r.name AS room_name, r.teacher_id, s.title, s.scheduled_at, s.duration_minutes,
                  s.status::text AS status, s.notes, s.recurrence_group_id, s.recurrence_rule, s.schedule_id, s.created_at,
                  r.timezone AS room_timezone, COALESCE(s.venue, r.venue) AS venue,
                  (COALESCE(NULLIF(btrim(s.meet_link), ''), NULLIF(btrim(r.meet_link), '')) IS NOT NULL) AS has_meet_link,
                  (r.teacher_id = $1) AS is_room_teacher,
                  (SELECT e.status::text FROM enrollments e WHERE e.room_id = s.room_id AND e.student_id = $1 LIMIT 1) AS my_enrollment_status,
                  r.requires_approval,
                  r.enrollment_open
           FROM sessions s
           INNER JOIN rooms r ON r.id = s.room_id
           WHERE s.status::text = 'in_progress' AND r.is_public = true AND r.is_active = true
           ORDER BY s.scheduled_at ASC"#,
    )
    .bind(auth.id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let enabled = crate::join_link::meet_delivery_enabled_or_default(&state.db).await;
    let mut room_ids: Vec<Uuid> = rows.iter().map(|r| r.session.room_id).collect();
    room_ids.sort();
    room_ids.dedup();
    // AF-030 (contract 2.2): the join code only where the caller is staff or
    // holds an approved seat (the list itself is every public room's).
    let codes = crate::join_link::visible_codes(&state.db, auth.actor(), &room_ids)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let out: Vec<SessionLivePublicItem> = rows
        .into_iter()
        .map(|mut row| {
            crate::google::apply_session_venue(&mut row.session, enabled);
            row.session.join_code = codes.get(&row.session.room_id).cloned();
            row
        })
        .map(|row| SessionLivePublicItem {
            session: row.session,
            is_room_teacher: row.is_room_teacher,
            my_enrollment_status: row.my_enrollment_status,
            requires_approval: row.requires_approval,
            enrollment_open: row.enrollment_open,
        })
        .collect();

    Ok(Json(out))
}

pub async fn get_session(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<SessionDetailResponse>, StatusCode> {
    let session = fetch_session_public(&state, id)
        .await?
        .ok_or(StatusCode::NOT_FOUND)?;
    let access = authz::room_relation(&state.db, auth.actor(), session.room_id)
        .await?
        .ok_or(StatusCode::NOT_FOUND)?;
    access.require_member()?;
    // AF-030 (contract 2.2): a member is staff or holds an approved seat.
    let mut session = session;
    crate::join_link::fill_session_codes(&state.db, auth.actor(), std::slice::from_mut(&mut session))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let attendance: Vec<SessionAttendanceRow> = sqlx::query_as::<Postgres, SessionAttendanceRow>(&attendance_sql())
    .bind(id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let attendance = attendance_for_viewer(attendance, &auth);
    Ok(Json(SessionDetailResponse {
        session,
        attendance,
        capabilities: access.capabilities(),
    }))
}

/// Attendance rows of a session with the student's short and full name (AF-017).
fn attendance_sql() -> String {
    format!(
        "SELECT sa.student_id, u.name AS student_name, {full} AS student_full_name, \
         sa.attended, sa.attendance_note, sa.joined_at, sa.left_at, \
         sa.join_clicks, sa.attendance_source, sa.status \
         FROM session_attendance sa \
         INNER JOIN users u ON u.id = sa.student_id \
         WHERE sa.session_id = $1 \
         ORDER BY u.name ASC",
        full = crate::name_parts::sql_full_name("u.")
    )
}

/// Full names are for teachers and admins; a student sees the short names.
/// AF-019 (S12): a student gets her own row only, never the class sheet with
/// the teacher's notes about the others.
fn attendance_for_viewer(mut rows: Vec<SessionAttendanceRow>, auth: &AuthenticatedUser) -> Vec<SessionAttendanceRow> {
    match auth.role {
        Role::Student => {
            rows.retain(|row| row.student_id == auth.id);
            for row in &mut rows {
                row.student_full_name = row.student_name.clone();
            }
        }
        // The supervisor reads the whole sheet of a halaqah in her scope
        // (study 6.2; AF-017 full names: "a supervisor in scope").
        Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Teacher => {}
    }
    rows
}

#[allow(clippy::too_many_arguments)]
async fn insert_session_tx(
    tx: &mut PgConnection,
    room_id: Uuid,
    title: Option<&str>,
    scheduled_at: DateTime<Utc>,
    duration: i32,
    notes: Option<&str>,
    recurrence_group_id: Option<Uuid>,
    recurrence_rule: Option<&str>,
) -> Result<Uuid, sqlx::Error> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, title, scheduled_at, duration_minutes, notes, recurrence_group_id, recurrence_rule) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         RETURNING id",
    )
    .bind(room_id)
    .bind(title)
    .bind(scheduled_at)
    .bind(duration)
    .bind(notes)
    .bind(recurrence_group_id)
    .bind(recurrence_rule)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended) \
         SELECT $1, e.student_id, false FROM enrollments e WHERE e.room_id = $2 AND e.status = 'approved'",
    )
    .bind(id)
    .bind(room_id)
    .execute(&mut *tx)
    .await?;
    Ok(id)
}

/// Private invite-only halaqah used when a teacher creates a session without picking a room.
async fn auto_create_private_halaqah(
    tx: &mut PgConnection,
    teacher_id: Uuid,
    name: &str,
) -> Result<Uuid, sqlx::Error> {
    let new_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO rooms \
         (id, name, teacher_id, max_students, is_active, riwaya, halaqah_type, \
          is_public, enrollment_open, requires_approval, setup_completed_at, timezone) \
         VALUES ($1, $2, $3, 20, true, 'hafs', 'hifz'::halaqah_type, \
                 false, true, false, NOW(), \
                 COALESCE((SELECT timezone FROM users WHERE id = $3), $4))",
    )
    .bind(new_id)
    .bind(name)
    .bind(teacher_id)
    .bind(default_timezone())
    .execute(&mut *tx)
    .await?;
    Ok(new_id)
}

async fn emit_halaqah_created_and_share(
    state: &AppState,
    auth: &AuthenticatedUser,
    room_id: Uuid,
    teacher_id: Uuid,
    instant: bool,
) {
    crate::services::product_events::track(
        &state.db,
        "halaqah_created",
        Some(auth.id),
        Some(auth.role.key()),
        serde_json::json!({
            "room_id": room_id,
            "halaqah_type": "hifz",
            "instant": instant,
        }),
    )
    .await;

    // AF-019 phase 2: no invitation link for a teacher whose
    // `teacher_invite_students` switch is off.
    if !auth.can(Permission::Invite) {
        return;
    }
    if let Ok((_, newly_created)) =
        crate::api::handlers::share::ensure_halaqah_share_link(&state.db, room_id, teacher_id).await
    {
        if newly_created {
            crate::services::product_events::track(
                &state.db,
                "invite_link_created",
                Some(auth.id),
                Some(auth.role.key()),
                serde_json::json!({ "room_id": room_id, "target_type": "halaqah" }),
            )
            .await;
        }
    }
}

pub async fn create_session(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<CreateSessionRequest>,
) -> Result<(StatusCode, Json<CreateSessionsResponse>), (StatusCode, Json<serde_json::Value>)> {
    let duration = req.duration_minutes.unwrap_or(60);
    if duration <= 0 {
        return Err(json_err(StatusCode::BAD_REQUEST, "bad_request"));
    }

    let repeat_days_raw = req.repeat_days.as_deref().unwrap_or(&[]);
    let is_repeat = !repeat_days_raw.is_empty();

    let mut days_set = BTreeSet::new();
    for &d in repeat_days_raw {
        if !(0..=6).contains(&d) {
            return Err(json_err(StatusCode::BAD_REQUEST, "bad_request"));
        }
        days_set.insert(d);
    }
    let days: Vec<i16> = days_set.into_iter().collect();

    if !is_repeat && req.scheduled_at < Utc::now() - Duration::minutes(2) {
        return Err(json_err(StatusCode::BAD_REQUEST, "session_past"));
    }

    let mut halaqah_created = false;
    let (room_id, teacher_id, room_timezone) = if let Some(rid) = req.room_id {
        let room_row: Option<(Uuid, Uuid, String)> =
            sqlx::query_as::<Postgres, (Uuid, Uuid, String)>(
                "SELECT id, teacher_id, timezone FROM rooms WHERE id = $1",
            )
            .bind(rid)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        let (id, teacher_id, room_timezone) =
            room_row.ok_or_else(|| json_err(StatusCode::NOT_FOUND, "not_found"))?;
        authz::check_room(&state.db, auth.actor(), Permission::SessionsManage, teacher_id)
            .await
            .map_err(denied)?;
        // AF-024: a course series' حلقات are generated, never added by hand.
        course_guard(&state, auth.actor(), id, crate::courses::SessionChange::Create).await?;
        (id, teacher_id, room_timezone)
    } else {
        // A teacher's session without a halaqah makes her own private one
        // (it needs both her `teacher_create_rooms` and
        // `teacher_manage_sessions` switches); the admin picks a halaqah.
        match authz::check(auth.actor(), Permission::SessionAutoRoom) {
            Ok(()) => {}
            Err(authz::Denial::Disabled) => return Err(denied(authz::Denial::Disabled)),
            Err(authz::Denial::Forbidden | authz::Denial::Hidden) => {
                return Err(json_err(StatusCode::BAD_REQUEST, "room_required"))
            }
        }
        let teacher_id = auth.id;
        let room_name = req
            .group_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("حلقات {}", auth.name.trim()));
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        let conn: &mut PgConnection = &mut tx;
        let room_id = auto_create_private_halaqah(conn, teacher_id, &room_name)
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        let room_timezone: String = sqlx::query_scalar("SELECT timezone FROM rooms WHERE id = $1")
            .bind(room_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        tx.commit()
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        halaqah_created = true;
        (room_id, teacher_id, room_timezone)
    };

    if !is_repeat {
        if has_overlap(&state.db, room_id, req.scheduled_at, duration, None)
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?
        {
            return Err(json_err(StatusCode::CONFLICT, "session_overlap"));
        }
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        let conn: &mut PgConnection = &mut tx;
        let session_id = insert_session_tx(
            conn,
            room_id,
            req.title.as_deref(),
            req.scheduled_at,
            duration,
            req.notes.as_deref(),
            None,
            None,
        )
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        crate::google::sync::enqueue_room_sync(&mut *tx, room_id)
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        tx.commit()
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        let session = fetch_session_public(&state, session_id)
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?
            .ok_or_else(|| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;

        if halaqah_created {
            emit_halaqah_created_and_share(&state, &auth, room_id, teacher_id, false).await;
        }

        crate::services::product_events::track(
            &state.db,
            "session_scheduled",
            Some(auth.id),
            Some(auth.role.key()),
            serde_json::json!({
                "session_id": session_id,
                "room_id": room_id,
                "recurring": false,
            }),
        )
        .await;

        return Ok((
            StatusCode::CREATED,
            Json(CreateSessionsResponse {
                sessions: vec![session],
                count: 1,
            }),
        ));
    }

    let start = req.scheduled_at;
    let room_tz = parse_tz(&room_timezone);
    // Weekly repeats use wall-clock time of the first occurrence in the halaqah timezone.
    let first_local = start.with_timezone(&room_tz);
    let start_time = first_local.time();
    let start_d = first_local.date_naive();
    let start_monday = start_d - Duration::days(start_d.weekday().num_days_from_monday() as i64);

    let (num_weeks, end_d_opt): (i64, Option<NaiveDate>) = if let Some(end_dt) = req.repeat_end_date {
        let end_local = end_dt.with_timezone(&room_tz).date_naive();
        let end_monday = end_local - Duration::days(end_local.weekday().num_days_from_monday() as i64);
        if end_monday < start_monday {
            return Err(json_err(StatusCode::BAD_REQUEST, "bad_request"));
        }
        let nw = ((end_monday - start_monday).num_days() / 7) + 1;
        (nw, Some(end_local))
    } else {
        let nw = req.repeat_weeks.unwrap_or(4).clamp(1, 12) as i64;
        (nw, None)
    };

    let recurrence_rule = format!(
        "weekly:{}",
        days.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(",")
    );
    let group_id = Uuid::new_v4();

    let mut candidates: Vec<DateTime<Utc>> = Vec::new();
    for week_offset in 0..num_weeks {
        let monday = start_monday + Duration::weeks(week_offset);
        for &day in &days {
            let session_date = monday + Duration::days(day as i64);
            if let Some(end_d) = end_d_opt {
                if session_date > end_d {
                    continue;
                }
            }
            let naive = NaiveDateTime::new(session_date, start_time);
            let mapped = room_tz.from_local_datetime(&naive);
            let Some(local_dt) = mapped.single().or_else(|| mapped.earliest()) else {
                continue;
            };
            candidates.push(local_dt.with_timezone(&Utc));
        }
    }
    candidates.sort();
    candidates.dedup();

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
    let conn: &mut PgConnection = &mut tx;
    let mut created_ids: Vec<Uuid> = Vec::new();

    for scheduled_at in candidates {
        if scheduled_at <= Utc::now() {
            continue;
        }
        if has_overlap_tx(conn, room_id, scheduled_at, duration, None)
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?
        {
            continue;
        }
        let id = insert_session_tx(
            conn,
            room_id,
            req.title.as_deref(),
            scheduled_at,
            duration,
            req.notes.as_deref(),
            Some(group_id),
            Some(&recurrence_rule),
        )
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        created_ids.push(id);
    }

    crate::google::sync::enqueue_room_sync(&mut *tx, room_id)
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
    tx.commit()
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;

    if created_ids.is_empty() {
        return Err(json_err(StatusCode::BAD_REQUEST, "no_sessions_generated"));
    }

    let mut sessions: Vec<SessionPublic> = Vec::with_capacity(created_ids.len());
    for id in &created_ids {
        if let Some(s) = fetch_session_public(&state, *id)
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?
        {
            sessions.push(s);
        }
    }

    if halaqah_created {
        emit_halaqah_created_and_share(&state, &auth, room_id, teacher_id, false).await;
    }

    let first_session_id = created_ids.first().copied();
    crate::services::product_events::track(
        &state.db,
        "session_scheduled",
        Some(auth.id),
        Some(auth.role.key()),
        serde_json::json!({
            "session_id": first_session_id,
            "room_id": room_id,
            "recurring": true,
            "occurrences": sessions.len(),
        }),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        Json(CreateSessionsResponse {
            count: sessions.len(),
            sessions,
        }),
    ))
}

pub async fn delete_recurrence_group(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(group_id): Path<Uuid>,
) -> Result<Json<DeleteGroupResult>, (StatusCode, Json<serde_json::Value>)> {
    let sample: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT s.room_id, r.teacher_id FROM sessions s \
         INNER JOIN rooms r ON r.id = s.room_id \
         WHERE s.recurrence_group_id = $1 LIMIT 1",
    )
    .bind(group_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;

    let Some((group_room_id, teacher_id)) = sample else {
        return Err(json_err(StatusCode::NOT_FOUND, "not_found"));
    };

    authz::check_room(&state.db, auth.actor(), Permission::SessionsManage, teacher_id)
        .await
        .map_err(denied)?;
    course_guard(&state, auth.actor(), group_room_id, crate::courses::SessionChange::MoveOrDelete).await?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
    // AF-024 fix pass 2 (finding 6): their queued course reminders go nowhere.
    let doomed: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM sessions WHERE recurrence_group_id = $1 AND status::text = 'scheduled' AND scheduled_at > NOW()",
    )
    .bind(group_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
    crate::courses::series::release_reminders(&mut tx, &doomed)
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
    let result = sqlx::query(
        "DELETE FROM sessions WHERE recurrence_group_id = $1 \
         AND status::text = 'scheduled' AND scheduled_at > NOW()",
    )
    .bind(group_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
    crate::google::sync::enqueue_room_sync(&mut *tx, group_room_id)
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
    tx.commit()
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;

    Ok(Json(DeleteGroupResult {
        deleted: result.rows_affected() as i32,
    }))
}

fn parse_status(s: &str) -> Option<&'static str> {
    match s.trim() {
        "scheduled" => Some("scheduled"),
        "in_progress" => Some("in_progress"),
        "completed" => Some("completed"),
        "cancelled" => Some("cancelled"),
        _ => None,
    }
}

/// A status change to "in progress" or "completed" and nothing else: running
/// a planned session, not managing it.
fn is_start_or_end_only(req: &UpdateSessionRequest) -> bool {
    req.title.is_none()
        && req.scheduled_at.is_none()
        && req.duration_minutes.is_none()
        && req.notes.is_none()
        && matches!(
            req.status.as_deref().map(str::trim),
            Some("in_progress") | Some("completed")
        )
}

pub async fn update_session(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateSessionRequest>,
) -> Result<Json<UpdatedSession>, (StatusCode, Json<serde_json::Value>)> {
    let session = fetch_session_public(&state, id)
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?
        .ok_or((StatusCode::NOT_FOUND, Json(json!({ "code": "not_found" }))))?;
    if session.status == "completed" {
        return Err((StatusCode::BAD_REQUEST, Json(json!({ "code": "session_completed" }))));
    }
    if let Err(refused) =
        authz::check_room(&state.db, auth.actor(), Permission::SessionsManage, session.teacher_id).await
    {
        // AF-019 phase 2: with `teacher_manage_sessions` off she still starts
        // and ends the sessions planned for her (status only, nothing moved);
        // `session_run` is checked below.
        let start_or_end = refused == Refused::Disabled && is_start_or_end_only(&req);
        if !start_or_end {
            return Err(denied(refused));
        }
    }
    // AF-019 phase 5: organising is not running. Starting or ending a session
    // also needs `session_run` on its halaqah, so a supervisor who organises
    // her teacher's sessions never starts or ends one (a plain 403, whatever
    // `supervisor_manage` says).
    if matches!(
        req.status.as_deref().map(str::trim),
        Some("in_progress") | Some("completed")
    ) {
        authz::check_room(&state.db, auth.actor(), Permission::SessionRun, session.teacher_id)
            .await
            .map_err(denied)?;
    }
    // AF-024: on a course series, moving or cancelling a حلقة is closed to
    // its أميرة from registration on (D11, `use_change_request`); a
    // read-only course refuses every change; a حضوري حلقة never starts a live
    // room (B9). Titles and notes stay hers.
    if let Some(facts) = crate::courses::series_of_room(&state.db, session.room_id)
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?
    {
        let now = Utc::now();
        if let Some(course) = &facts.course {
            if crate::courses::read_only(course, now) {
                return Err(crate::courses::Guard::new(StatusCode::CONFLICT, crate::courses::CODE_COURSE_READ_ONLY).json());
            }
        }
        let moves = req.scheduled_at.is_some_and(|t| t != session.scheduled_at)
            || req.duration_minutes.is_some_and(|d| d != session.duration_minutes)
            || matches!(req.status.as_deref().map(str::trim), Some("cancelled") | Some("scheduled"))
                && req.status.as_deref().map(str::trim) != Some(session.status.as_str());
        if moves {
            crate::courses::guard_session_change(&facts, auth.actor(), crate::courses::SessionChange::MoveOrDelete, now)
                .map_err(|g| g.json())?;
        }
        if req.status.as_deref().map(str::trim) == Some("in_progress") {
            crate::courses::guard_join(&facts).map_err(|g| g.json())?;
        }
        // Fix pass 1 (finding 5): a حلقة title has no control or bidi characters.
        if let Some(title) = req.title.as_deref() {
            crate::text_policy::check(title).map_err(|c| json_err(StatusCode::BAD_REQUEST, c))?;
        }
    }
    let new_start = req.scheduled_at.unwrap_or(session.scheduled_at);
    let new_duration = req.duration_minutes.unwrap_or(session.duration_minutes);
    if new_duration <= 0 {
        return Err((StatusCode::BAD_REQUEST, Json(json!({ "code": "bad_request" }))));
    }
    if (req.scheduled_at.is_some() || req.duration_minutes.is_some())
        && has_overlap(&state.db, session.room_id, new_start, new_duration, Some(id))
            .await
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?
    {
        return Err((StatusCode::CONFLICT, Json(json!({ "code": "session_overlap" }))));
    }
    let status_bind: Option<&str> = match &req.status {
        None => None,
        Some(s) => Some(parse_status(s).ok_or((StatusCode::BAD_REQUEST, Json(json!({ "code": "bad_request" }))))?),
    };
    if status_bind == Some("in_progress") && session.status != "in_progress" {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;

        // Serialize "start session" transitions per teacher to prevent race conditions where
        // two concurrent requests both pass the in-progress check. AF-039:
        // inside the lock, her forgotten حلقات (past their scheduled end) are
        // completed; one still inside its time refuses the start as before.
        crate::session_life::lock_teacher(&mut tx, session.teacher_id)
            .await
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;
        let check = crate::session_life::clear_for_start(
            &mut tx,
            &state.rooms,
            session.teacher_id,
            id,
            crate::audit::Who::from(&auth),
            Utc::now(),
        )
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;

        if let crate::session_life::StartCheck::Busy {
            active_session_id: active_id,
        } = check
        {
            return Err((
                StatusCode::CONFLICT,
                Json(json!({
                    "code": "session_already_in_progress",
                    "active_session_id": active_id
                })),
            ));
        }

        sqlx::query(
            "UPDATE sessions SET \
             title = COALESCE($1, title), \
             scheduled_at = COALESCE($2, scheduled_at), \
             duration_minutes = COALESCE($3, duration_minutes), \
             notes = COALESCE($4, notes), \
             status = CASE WHEN $5 IS NULL THEN status ELSE $5::text::session_status END \
             WHERE id = $6",
        )
        .bind(req.title.as_ref())
        .bind(req.scheduled_at)
        .bind(req.duration_minutes)
        .bind(req.notes.as_ref())
        .bind(status_bind)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;

        // AF-035: every start writes its moment.
        crate::session_life::mark_started(&mut tx, id, Utc::now())
            .await
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;

        crate::google::sync::enqueue_room_sync(&mut *tx, session.room_id)
            .await
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;

        tx.commit()
            .await
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;

        let updated = fetch_session_public(&state, id)
            .await
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?
            .ok_or((StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;

        notify_session_update(&state, &session, &updated).await;

        // AF-039: the ordinary end of each forgotten حلقة.
        crate::session_life::after_auto_completed(&state, check.ended()).await;
        // AF-035: a Google-made Meet room is opened.
        let meet_open = crate::session_life::after_start(&state, id, Utc::now()).await;

        if updated.status == "in_progress" && session.status != "in_progress" {
            crate::services::product_events::track(
                &state.db,
                "session_started",
                Some(auth.id),
                Some(auth.role.key()),
                serde_json::json!({
                    "session_id": id,
                    "room_id": session.room_id,
                }),
            )
            .await;
        }

        return Ok(Json(UpdatedSession {
            ended_previous: crate::session_life::ended_previous(check.ended()),
            meet_open,
            session: updated,
        }));
    }
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;
    sqlx::query(
        "UPDATE sessions SET \
         title = COALESCE($1, title), \
         scheduled_at = COALESCE($2, scheduled_at), \
         duration_minutes = COALESCE($3, duration_minutes), \
         notes = COALESCE($4, notes), \
         status = CASE WHEN $5 IS NULL THEN status ELSE $5::text::session_status END \
         WHERE id = $6",
    )
    .bind(req.title.as_ref())
    .bind(req.scheduled_at)
    .bind(req.duration_minutes)
    .bind(req.notes.as_ref())
    .bind(status_bind)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;
    // AF-024 fix pass 2 (finding 6): a حلقة moved or cancelled here drops the
    // course reminder queued for its old time (a moved one gets a new one).
    let moved = req.scheduled_at.is_some_and(|t| t != session.scheduled_at)
        || (status_bind == Some("cancelled") && session.status != "cancelled");
    if moved {
        crate::courses::series::release_reminders(&mut tx, &[id])
            .await
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;
    }
    crate::google::sync::enqueue_room_sync(&mut *tx, session.room_id)
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;
    tx.commit()
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;
    let updated = fetch_session_public(&state, id)
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?
        .ok_or((StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;

    notify_session_update(&state, &session, &updated).await;

    if status_bind == Some("completed") && session.status != "completed" {
        crate::services::product_events::track(
            &state.db,
            "session_completed",
            Some(auth.id),
            Some(auth.role.key()),
            serde_json::json!({
                "session_id": id,
                "room_id": session.room_id,
            }),
        )
        .await;
        // AF-039: the one end path (live room, recording, LiveKit room,
        // summary e-mails; AF-035's Meet close).
        crate::session_life::on_completed(&state, id, crate::session_life::EndKind::Page).await;
    } else if updated.status == "cancelled" && session.status == "in_progress" {
        // AF-035 fix pass 1 (review 9): a running حلقة cancelled is ended
        // like any end (live room, LiveKit room, its Google-made Meet room
        // closed), without the summaries; the cancel bookkeeping above
        // (reminders released, calendar) stays.
        crate::session_life::on_completed(&state, id, crate::session_life::EndKind::Cancelled).await;
    } else if updated.status == "cancelled" {
        crate::api::ws::signaling::on_session_ended(&state, id).await;
    }

    Ok(Json(UpdatedSession {
        session: updated,
        ended_previous: None,
        meet_open: None,
    }))
}

/// AF-039: the answer of `PUT /api/sessions/{id}`: the session, and the
/// forgotten حلقة its start completed (`null` otherwise).
#[derive(serde::Serialize)]
pub struct UpdatedSession {
    #[serde(flatten)]
    pub session: SessionPublic,
    pub ended_previous: Option<crate::session_life::EndedPrevious>,
    /// AF-035: a start opened the حلقة's Meet room made by Afifa: `ok`,
    /// `failed` (retried for 5 minutes; she admits students in Meet
    /// meanwhile), `unmanaged` (her Google permission is dead: the room was
    /// not opened); null otherwise.
    pub meet_open: Option<&'static str>,
}

pub async fn delete_session(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, Json<serde_json::Value>)> {
    let session = fetch_session_public(&state, id)
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?
        .ok_or((StatusCode::NOT_FOUND, Json(json!({ "code": "not_found" }))))?;
    if session.status.as_str() == "in_progress" {
        return Err((StatusCode::BAD_REQUEST, Json(json!({ "code": "session_delete_forbidden" }))));
    }
    authz::check_room(&state.db, auth.actor(), Permission::SessionsManage, session.teacher_id)
        .await
        .map_err(denied)?;
    course_guard(&state, auth.actor(), session.room_id, crate::courses::SessionChange::MoveOrDelete).await?;
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;
    // AF-024 fix pass 2 (finding 6): the reminder queued for it goes nowhere.
    crate::courses::series::release_reminders(&mut tx, &[id])
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;
    sqlx::query("DELETE FROM sessions WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;
    crate::google::sync::enqueue_room_sync(&mut *tx, session.room_id)
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;
    tx.commit()
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn update_attendance(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(req): Json<AttendanceUpdateRequest>,
) -> Result<Json<Vec<SessionAttendanceRow>>, (StatusCode, Json<serde_json::Value>)> {
    // AF-024 phase D: mapped onto the statuses and the sheet's rules (the
    // أميرة's window, the read-only مقرر, the audit after confirmation).
    let items: Vec<(Uuid, bool, Option<String>)> = req
        .attendance
        .iter()
        .map(|i| (i.student_id, i.attended, i.attendance_note.clone()))
        .collect();
    if let Err(e) = super::attendance::write_legacy(&state, &auth, id, &items).await {
        let mut body = e.extra;
        body.insert("code".into(), serde_json::Value::from(e.code));
        if e.code == authz::PERMISSION_DISABLED {
            body.insert("error".into(), serde_json::Value::from(e.code));
        }
        return Err((e.status, Json(serde_json::Value::Object(body))));
    }
    let attendance: Vec<SessionAttendanceRow> = sqlx::query_as::<Postgres, SessionAttendanceRow>(&attendance_sql())
    .bind(id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "code": "server_error" }))))?;
    Ok(Json(attendance))
}

#[derive(sqlx::FromRow)]
struct SessionNotifyEnrollee {
    id: Uuid,
    email: String,
    preferred_language: String,
    timezone: Option<String>,
}

async fn notify_session_update(
    state: &AppState,
    before: &SessionPublic,
    after: &SessionPublic,
) {
    let cancelled = after.status == "cancelled" && before.status != "cancelled";
    let rescheduled = after.status == "scheduled"
        && before.status == "scheduled"
        && after.scheduled_at != before.scheduled_at;

    if !cancelled && !rescheduled {
        return;
    }

    let room_tz: String = sqlx::query_scalar("SELECT timezone FROM rooms WHERE id = $1")
        .bind(after.room_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| default_timezone().to_string());

    let enrollees: Vec<SessionNotifyEnrollee> = match sqlx::query_as(
        "SELECT u.id, u.email, u.preferred_language, u.timezone \
         FROM enrollments e \
         JOIN users u ON u.id = e.student_id \
         WHERE e.room_id = $1 AND e.status = 'approved'",
    )
    .bind(after.room_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(
                error = %e,
                session_id = %after.id,
                "failed to fetch enrollees for session notification"
            );
            return;
        }
    };

    let base = state.config.app_base_url.trim_end_matches('/');
    // AF-030 (plan 7.2 row 4): a rescheduled حلقة carries the join link.
    let link = crate::join_link::mail_link(&state.db, &state.config.public_base_url, after.room_id)
        .await
        .ok()
        .flatten();
    // No title: the templates then name the halaqah instead (never an English placeholder).
    let session_title = after.title.clone().unwrap_or_default();
    let template_key = if cancelled {
        "session_cancelled"
    } else {
        "session_rescheduled"
    };

    for enrollee in enrollees {
        let session_time = format_session_time_dual(
            after.scheduled_at,
            &enrollee.preferred_language,
            &room_tz,
            enrollee.timezone.as_deref(),
        );
        let vars = if cancelled {
            TemplateVars::new()
                .with("session_title", session_title.clone())
                .with("room_name", after.room_name.clone())
                .with("session_time", session_time)
                .with("app_url", format!("{base}/rooms/{}", after.room_id))
        } else {
            let vars = TemplateVars::new()
                .with("session_title", session_title.clone())
                .with("room_name", after.room_name.clone())
                .with("session_time", session_time)
                .with("session_url", format!("{base}/sessions/{}", after.id));
            match &link {
                Some(link) => link.add_to(vars),
                None => vars,
            }
        };
        if let Err(e) = enqueue(
            &state.db,
            &state.config,
            template_key,
            &enrollee.preferred_language,
            &enrollee.email,
            Some(enrollee.id),
            vars,
        )
        .await
        {
            tracing::error!(
                error = %e,
                session_id = %after.id,
                user_id = %enrollee.id,
                template_key,
                "failed to enqueue session notification"
            );
        }
    }
}

pub async fn session_ics(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<axum::response::Response, StatusCode> {
    let session = fetch_session_public(&state, id)
        .await?
        .ok_or(StatusCode::NOT_FOUND)?;

    authz::require_member(&state.db, auth.actor(), session.room_id).await?;

    let teacher_name: String = sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
        .bind(session.teacher_id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // AF-030 (plan 7.2 row 9): `URL` and description are the series' join
    // link (whoever may read this file — the series' staff and approved
    // seats — may see it), with the fixed sentence, or the place for a حضوري
    // series; never a Meet address. Without a visible code (an older seat
    // state): the حلقة's page, as before.
    let base = state.config.public_base_url.trim_end_matches('/');
    let codes = crate::join_link::visible_codes(&state.db, auth.actor(), &[session.room_id])
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let join_url = match codes.get(&session.room_id) {
        Some(display) => format!("{base}/j/{display}"),
        None => format!("{base}/sessions/{id}"),
    };
    let locale: String = sqlx::query_scalar("SELECT preferred_language FROM users WHERE id = $1")
        .bind(auth.id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .unwrap_or_else(|| "ar".to_string());
    let note = if session.delivery_mode.as_deref() == Some(crate::courses::DELIVERY_IN_PERSON) {
        session.place_name.clone().filter(|p| !p.trim().is_empty())
    } else {
        Some(crate::notifications::join_sentence(&locale).to_string())
    };

    let body = build_session_ics(&SessionIcsInput {
        session_id: session.id,
        title: session.title,
        room_name: session.room_name,
        teacher_name,
        scheduled_at: session.scheduled_at,
        duration_minutes: session.duration_minutes,
        join_url,
        note,
    });

    Ok(ics_calendar_response(body))
}

#[derive(Deserialize)]
pub struct InstantSessionRequest {
    pub room_id: Option<Uuid>,
    /// When true, always auto-create a new halaqah (picker “حلقة جديدة”).
    #[serde(default)]
    pub create_new: bool,
}

#[derive(serde::Serialize)]
pub struct InstantSessionResponse {
    pub session_id: Uuid,
    pub room_id: Uuid,
    /// The halaqah's invitation token; `null` for a teacher whose
    /// `teacher_invite_students` switch is off (AF-019 phase 2).
    pub share_token: Option<String>,
    /// AF-039 (fix pass 1, review 10): the forgotten حلقة of hers this start
    /// completed (`{id, title, scheduled_at}`), as the other start answers
    /// say; null otherwise (also when her running حلقة was reused).
    pub ended_previous: Option<crate::session_life::EndedPrevious>,
}

/// The halaqah's invitation token for the instant-session answer, creating
/// the link when there is none. `None`, and no link created, for a teacher
/// whose `teacher_invite_students` switch is off (AF-019 phase 2).
async fn instant_share_token(
    state: &AppState,
    auth: &AuthenticatedUser,
    room_id: Uuid,
) -> Result<Option<String>, (StatusCode, Json<serde_json::Value>)> {
    if !auth.can(Permission::Invite) {
        return Ok(None);
    }
    let (share_token, newly_created) =
        crate::api::handlers::share::ensure_halaqah_share_link(&state.db, room_id, auth.id)
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
    if newly_created {
        crate::services::product_events::track(
            &state.db,
            "invite_link_created",
            Some(auth.id),
            Some(auth.role.key()),
            serde_json::json!({ "room_id": room_id, "target_type": "halaqah" }),
        )
        .await;
    }
    Ok(Some(share_token))
}

/// AF-065: an instant حلقة starts only in a halaqah the caller teaches
/// herself; a مشرفة المنصة and the admin are refused in another أميرة's (she
/// could be left with two running حلقات). Starting a scheduled حلقة of hers
/// (`PUT /api/sessions/{id}`) is another matter and stays open to staff.
/// Asked after `authz::check_room`: a supervisor gets 404 outside her scope.
fn check_instant_own_room(auth: &AuthenticatedUser, owner_id: Uuid) -> Result<(), (StatusCode, Json<serde_json::Value>)> {
    if owner_id != auth.id {
        return Err(json_err(StatusCode::FORBIDDEN, "forbidden"));
    }
    Ok(())
}

/// May an instant start make a halaqah in the caller's name? Her
/// `teacher_create_rooms` switch (AF-019 phase 2); never for a role that does
/// not teach (AF-065: the super admin).
fn check_instant_new_room(auth: &AuthenticatedUser) -> Result<(), (StatusCode, Json<serde_json::Value>)> {
    if !authz::is_teaching_role(auth.role) {
        return Err(json_err(StatusCode::FORBIDDEN, "forbidden"));
    }
    authz::check(auth.actor(), Permission::RoomCreate).map_err(denied)
}

/// Start an in-progress session immediately, in a halaqah the caller teaches.
/// Silently creates a private halaqah when the teacher has none.
pub async fn create_instant_session(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<InstantSessionRequest>,
) -> Result<(StatusCode, Json<InstantSessionResponse>), (StatusCode, Json<serde_json::Value>)> {
    if !auth.can(Permission::SessionInstant) {
        return Err(json_err(StatusCode::FORBIDDEN, "forbidden"));
    }

    let teacher_id = auth.id;
    let duration = 60i32;
    let now = Utc::now();

    // AF-019 phase 4: a named halaqah is checked before her live session is
    // reused, so a halaqah she may not manage is refused (a supervisor: 403
    // on her teachers', 404 outside her scope) instead of answering with her
    // own live session.
    if let Some(rid) = req.room_id {
        let owner_id: Uuid = sqlx::query_scalar("SELECT teacher_id FROM rooms WHERE id = $1 AND is_active = true")
            .bind(rid)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?
            .ok_or_else(|| json_err(StatusCode::NOT_FOUND, "not_found"))?;
        authz::check_room(&state.db, auth.actor(), Permission::SessionInstant, owner_id)
            .await
            .map_err(|r| json_err(r.status(), r.code()))?;
        check_instant_own_room(&auth, owner_id)?;
        // AF-024: a course series has no hand-made (instant) حلقة.
        course_guard(&state, auth.actor(), rid, crate::courses::SessionChange::Create).await?;
    }

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;

    // Serialize per-teacher so concurrent instant starts cannot create two
    // live sessions (the lock every start takes, AF-039).
    crate::session_life::lock_teacher(&mut tx, teacher_id)
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;

    // AF-039 (fix pass 1, review 10): her forgotten حلقات (past their
    // scheduled end) are completed, as every other start does (audit
    // `session_auto_completed`, `ended_previous` in the answer); one still
    // inside its time is reused as before. The new حلقة's id is chosen
    // first so the audit rows name it.
    let new_session_id = Uuid::new_v4();
    let check = crate::session_life::clear_for_start(
        &mut tx,
        &state.rooms,
        teacher_id,
        new_session_id,
        crate::audit::Who::from(&auth),
        now,
    )
    .await
    .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
    if let crate::session_life::StartCheck::Busy {
        active_session_id: session_id,
    } = check
    {
        let room_id: Uuid = sqlx::query_scalar("SELECT room_id FROM sessions WHERE id = $1")
            .bind(session_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        tx.commit()
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;

        let share_token = instant_share_token(&state, &auth, room_id).await?;

        return Ok((
            StatusCode::OK,
            Json(InstantSessionResponse {
                session_id,
                room_id,
                share_token,
                ended_previous: None,
            }),
        ));
    }

    let mut halaqah_created = false;
    let room_id = if let Some(rid) = req.room_id {
        let row: Option<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT id, teacher_id FROM rooms WHERE id = $1 AND is_active = true",
        )
        .bind(rid)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        let (id, owner_id) =
            row.ok_or_else(|| json_err(StatusCode::NOT_FOUND, "not_found"))?;
        authz::check_room(&state.db, auth.actor(), Permission::SessionInstant, owner_id)
            .await
            .map_err(|r| json_err(r.status(), r.code()))?;
        check_instant_own_room(&auth, owner_id)?;
        id
    } else if req.create_new {
        check_instant_new_room(&auth)?;
        let room_name = format!("حلقات {}", auth.name.trim());
        let conn: &mut PgConnection = &mut *tx;
        let new_id = auto_create_private_halaqah(conn, teacher_id, &room_name)
            .await
            .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
        halaqah_created = true;
        new_id
    } else {
        let rooms: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM rooms WHERE teacher_id = $1 AND is_active = true ORDER BY created_at ASC",
        )
        .bind(teacher_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;

        match rooms.as_slice() {
            [] => {
                // Her first halaqah is created here: the same rule.
                check_instant_new_room(&auth)?;
                let room_name = format!("حلقات {}", auth.name.trim());
                let conn: &mut PgConnection = &mut *tx;
                let new_id = auto_create_private_halaqah(conn, teacher_id, &room_name)
                    .await
                    .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
                halaqah_created = true;
                new_id
            }
            [only] => {
                // AF-065: as for a named halaqah, never inside a course series.
                course_guard(&state, auth.actor(), *only, crate::courses::SessionChange::Create).await?;
                *only
            }
            _ => {
                let _ = tx.rollback().await;
                return Err(json_err(StatusCode::BAD_REQUEST, "room_required"));
            }
        }
    };

    let session_id: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (id, room_id, title, scheduled_at, duration_minutes, status, started_at) \
         VALUES ($4, $1, NULL, $2, $3, 'in_progress'::session_status, $2) \
         RETURNING id",
    )
    .bind(room_id)
    .bind(now)
    .bind(duration)
    .bind(new_session_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;

    sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended) \
         SELECT $1, e.student_id, false FROM enrollments e \
         WHERE e.room_id = $2 AND e.status = 'approved'",
    )
    .bind(session_id)
    .bind(room_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;

    crate::google::sync::enqueue_room_sync(&mut *tx, room_id)
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;

    tx.commit()
        .await
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"))?;
    // AF-039: the ordinary end of each forgotten حلقة.
    crate::session_life::after_auto_completed(&state, check.ended()).await;

    if halaqah_created {
        crate::services::product_events::track(
            &state.db,
            "halaqah_created",
            Some(auth.id),
            Some(auth.role.key()),
            serde_json::json!({
                "room_id": room_id,
                "halaqah_type": "hifz",
                "instant": true,
            }),
        )
        .await;
    }

    crate::services::product_events::track(
        &state.db,
        "session_started",
        Some(auth.id),
        Some(auth.role.key()),
        serde_json::json!({
            "session_id": session_id,
            "room_id": room_id,
            "instant": true,
            "halaqah_created": halaqah_created,
        }),
    )
    .await;

    let share_token = instant_share_token(&state, &auth, room_id).await?;

    Ok((
        StatusCode::CREATED,
        Json(InstantSessionResponse {
            session_id,
            room_id,
            share_token,
            ended_previous: crate::session_life::ended_previous(check.ended()),
        }),
    ))
}
