// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::json;
use sqlx::{PgPool, Postgres, QueryBuilder};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::riwaya::parse_riwaya;
use crate::api::extractors::AuthenticatedUser;
use crate::api::ws::messages::ServerMessage;
use crate::api::types::{
    GradeCounts, Paginated, RecitationPublic, RecitationStatsResponse, StudentProgressResponse, SurahBestGrade,
    SurahCount,
};
use crate::api::AppState;
use crate::authz::{self, Permission, Role};
use crate::notifications::{enqueue, grade_label, recitation_ref, TemplateVars};
use crate::rooms::STUDENT_ROLE;

#[derive(Deserialize)]
pub struct ListRecitationsQuery {
    pub student_id: Option<Uuid>,
    pub room_id: Option<Uuid>,
    pub session_id: Option<Uuid>,
    pub surah: Option<i32>,
    pub grade: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    /// Optional max rows (1–100), applied after ordering by `created_at DESC`.
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub riwaya: Option<String>,
    pub turn_type: Option<String>,
    /// Filter by plan lifecycle status (`planned`, `in_progress`, …).
    pub plan_status: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateRecitationRequest {
    pub student_id: Uuid,
    pub room_id: Option<Uuid>,
    pub session_id: Option<Uuid>,
    pub surah: i32,
    pub ayah_start: i32,
    pub ayah_end: i32,
    pub grade: Option<String>,
    pub teacher_notes: Option<String>,
    pub riwaya: Option<String>,
    pub turn_type: Option<String>,
    pub pages_count: Option<f64>,
    pub star_rating: Option<i16>,
    /// When `"planned"`, creates a next-target / plan row (grade forced NULL).
    /// Omitted: existing behavior (`session_id` ⇒ planned, else None).
    pub plan_status: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateRecitationRequest {
    pub surah: Option<i32>,
    pub ayah_start: Option<i32>,
    pub ayah_end: Option<i32>,
    pub grade: Option<String>,
    pub teacher_notes: Option<String>,
    pub turn_type: Option<String>,
    pub pages_count: Option<f64>,
    pub star_rating: Option<i16>,
}

async fn fetch_recitation_public(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<RecitationPublic>, StatusCode> {
    let row: Option<RecitationPublic> = sqlx::query_as::<Postgres, RecitationPublic>(
        "SELECT rec.id, rec.student_id, u.name AS student_name, rec.room_id, rm.name AS room_name, \
         rec.session_id, rec.surah, rec.ayah_start, rec.ayah_end, rec.grade::text AS grade, \
         rec.teacher_notes, rec.teacher_id, t.name AS teacher_name, rec.recording_path, rec.created_at, \
         rec.riwaya, rec.turn_type::text AS turn_type, rec.pages_count, rec.star_rating, \
         rec.order_index, rec.plan_status \
         FROM recitations rec \
         LEFT JOIN users u ON u.id = rec.student_id \
         LEFT JOIN rooms rm ON rm.id = rec.room_id \
         LEFT JOIN users t ON t.id = rec.teacher_id \
         WHERE rec.id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(row)
}

fn parse_turn_type(s: &str) -> Result<&str, StatusCode> {
    match s.trim() {
        "dars" | "tathbit" | "muraja" => Ok(s.trim()),
        _ => Err(StatusCode::BAD_REQUEST),
    }
}

fn validate_star_rating(r: i16) -> Result<i16, StatusCode> {
    if (1..=5).contains(&r) {
        Ok(r)
    } else {
        Err(StatusCode::BAD_REQUEST)
    }
}

fn parse_grade(s: &str) -> Option<&'static str> {
    match s.trim() {
        "excellent" => Some("excellent"),
        "good" => Some("good"),
        "needs_work" => Some("needs_work"),
        "weak" => Some("weak"),
        _ => None,
    }
}

fn grade_rank(g: &str) -> i32 {
    match g {
        "excellent" => 4,
        "good" => 3,
        "needs_work" => 2,
        "weak" => 1,
        _ => 0,
    }
}

fn compute_streak(dates: &HashSet<NaiveDate>, today: NaiveDate) -> i32 {
    if !dates.contains(&today) {
        return 0;
    }
    let mut streak = 1;
    let mut d = today;
    loop {
        d = match d.pred_opt() {
            Some(x) => x,
            None => break,
        };
        if dates.contains(&d) {
            streak += 1;
        } else {
            break;
        }
    }
    streak
}

fn push_recitation_list_filters<'a>(
    qb: &mut QueryBuilder<'a, Postgres>,
    auth: &'a AuthenticatedUser,
    params: &'a ListRecitationsQuery,
) -> Result<(), StatusCode> {
    authz::push_graded_scope(qb, auth.actor(), "rec");
    if let Some(filter_sid) = params.student_id {
        qb.push(" AND rec.student_id = ");
        qb.push_bind(filter_sid);
    }
    if let Some(rid) = params.room_id {
        qb.push(" AND rec.room_id = ");
        qb.push_bind(rid);
    }
    if let Some(ses) = params.session_id {
        qb.push(" AND rec.session_id = ");
        qb.push_bind(ses);
    }
    if let Some(s) = params.surah {
        qb.push(" AND rec.surah = ");
        qb.push_bind(s);
    }
    if let Some(ref g) = params.grade {
        let t = g.trim();
        if parse_grade(t).is_some() {
            qb.push(" AND rec.grade::text = ");
            qb.push_bind(t);
        }
    }
    if let Some(from) = params.from {
        qb.push(" AND rec.created_at >= ");
        qb.push_bind(from);
    }
    if let Some(to) = params.to {
        qb.push(" AND rec.created_at <= ");
        qb.push_bind(to);
    }
    if let Some(ref rw) = params.riwaya {
        if let Some(r) = parse_riwaya(rw) {
            qb.push(" AND rec.riwaya = ");
            qb.push_bind(r);
        }
    }
    if let Some(ref tt) = params.turn_type {
        if parse_turn_type(tt).is_ok() {
            qb.push(" AND rec.turn_type::text = ");
            qb.push_bind(tt.trim());
        }
    }
    if let Some(ref ps) = params.plan_status {
        let t = ps.trim();
        if matches!(
            t,
            "planned" | "in_progress" | "paused" | "completed" | "skipped"
        ) {
            qb.push(" AND rec.plan_status = ");
            qb.push_bind(t);
        }
    }
    // Hide recitations from archived halaqat everywhere (feeds, stats consumers, room tabs).
    qb.push(
        " AND EXISTS (SELECT 1 FROM rooms r WHERE r.id = rec.room_id AND r.is_active = true)",
    );
    Ok(())
}

pub async fn list_recitations(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(params): Query<ListRecitationsQuery>,
) -> Result<Json<Paginated<RecitationPublic>>, StatusCode> {
    if let Some(sid) = params.student_id {
        match auth.role {
            Role::Student if sid != auth.id => return Err(StatusCode::FORBIDDEN),
            Role::Student | Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Teacher => {}
        }
    }

    let limit = params.limit.unwrap_or(50).clamp(1, 100);
    let offset = params.offset.unwrap_or(0).max(0);

    let mut qb_count = QueryBuilder::new("SELECT COUNT(*)::bigint FROM recitations rec WHERE 1=1");
    push_recitation_list_filters(&mut qb_count, &auth, &params)?;
    let total: i64 = qb_count
        .build_query_scalar()
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut qb = QueryBuilder::new(
        "SELECT rec.id, rec.student_id, u.name AS student_name, rec.room_id, rm.name AS room_name, \
         rec.session_id, rec.surah, rec.ayah_start, rec.ayah_end, rec.grade::text AS grade, \
         rec.teacher_notes, rec.teacher_id, t.name AS teacher_name, rec.recording_path, rec.created_at, \
         rec.riwaya, rec.turn_type::text AS turn_type, rec.pages_count, rec.star_rating, \
         rec.order_index, rec.plan_status \
         FROM recitations rec \
         LEFT JOIN users u ON u.id = rec.student_id \
         LEFT JOIN rooms rm ON rm.id = rec.room_id \
         LEFT JOIN users t ON t.id = rec.teacher_id \
         WHERE 1=1",
    );
    push_recitation_list_filters(&mut qb, &auth, &params)?;
    if params.session_id.is_some() {
        qb.push(" ORDER BY rec.order_index ASC, rec.created_at ASC");
    } else {
        qb.push(" ORDER BY rec.created_at DESC");
    }
    qb.push(" LIMIT ");
    qb.push_bind(limit);
    qb.push(" OFFSET ");
    qb.push_bind(offset);
    let rows = qb
        .build_query_as::<RecitationPublic>()
        .fetch_all(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(Paginated {
        items: rows,
        total,
        limit,
        offset,
    }))
}

pub async fn get_recitation(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<RecitationPublic>, StatusCode> {
    let rec = fetch_recitation_public(&state.db, id)
        .await?
        .ok_or(StatusCode::NOT_FOUND)?;
    // AF-019 phase 4: a supervisor by her scope (404 outside it).
    authz::check_record_view(&state.db, auth.actor(), rec.student_id, rec.room_id, rec.teacher_id)
        .await?;
    Ok(Json(rec))
}

pub async fn create_recitation(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<CreateRecitationRequest>,
) -> Result<(StatusCode, Json<RecitationPublic>), StatusCode> {
    authz::require(auth.actor(), Permission::RecordsWrite)?;
    if req.surah < 1 || req.surah > 114 {
        return Err(StatusCode::BAD_REQUEST);
    }
    if req.ayah_start < 1 || req.ayah_start > req.ayah_end {
        return Err(StatusCode::BAD_REQUEST);
    }
    let student_role: Option<String> = sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
        .bind(req.student_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if student_role.as_deref() != Some("student") {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut room_id = req.room_id;
    let session_id = req.session_id;
    if let Some(sid) = session_id {
        let row: Option<(Uuid, Uuid)> = sqlx::query_as("SELECT id, room_id FROM sessions WHERE id = $1")
            .bind(sid)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let (_, sess_room) = row.ok_or(StatusCode::NOT_FOUND)?;
        if let Some(rid) = room_id {
            if rid != sess_room {
                return Err(StatusCode::BAD_REQUEST);
            }
        } else {
            room_id = Some(sess_room);
        }
    }
    if let Some(rid) = room_id {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM rooms WHERE id = $1)")
            .bind(rid)
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if !exists {
            return Err(StatusCode::NOT_FOUND);
        }
    }

    // AF-019 (S3): a teacher records only in her own halaqah, for a student
    // approved in it; without a halaqah, only for one of her own students.
    // A supervisor records only in her own halaqah (404 outside her scope).
    authz::check_record_for(&state.db, auth.actor(), req.student_id, room_id).await?;

    let rec_riwaya: String = if let Some(ref r) = req.riwaya {
        parse_riwaya(r).ok_or(StatusCode::BAD_REQUEST)?.to_string()
    } else if let Some(rid) = room_id {
        sqlx::query_scalar::<_, String>("SELECT riwaya::text FROM rooms WHERE id = $1")
            .bind(rid)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .unwrap_or_else(|| "hafs".to_string())
    } else {
        "hafs".to_string()
    };

    let explicit_planned = match req.plan_status.as_deref() {
        None => false,
        Some("planned") => true,
        Some(_) => return Err(StatusCode::BAD_REQUEST),
    };
    if explicit_planned && room_id.is_none() {
        // student_id + room + ayah range required for quick next-target creation
        return Err(StatusCode::BAD_REQUEST);
    }

    let grade_sql: Option<&str> = if explicit_planned {
        None
    } else {
        req.grade.as_ref().and_then(|s| parse_grade(s))
    };
    let turn_type = req.turn_type.as_deref().unwrap_or("dars");
    parse_turn_type(turn_type)?;
    let star_rating = match req.star_rating {
        None => None,
        Some(r) => Some(validate_star_rating(r)?),
    };

    let order_index: i32 = if let Some(sid) = session_id {
        sqlx::query_scalar(
            "SELECT COALESCE(MAX(order_index), -1) + 1 FROM recitations WHERE session_id = $1",
        )
        .bind(sid)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    } else if explicit_planned {
        let rid = room_id.ok_or(StatusCode::BAD_REQUEST)?;
        sqlx::query_scalar(
            "SELECT COALESCE(MAX(order_index), -1) + 1 FROM recitations \
             WHERE student_id = $1 AND room_id = $2 AND plan_status = 'planned'",
        )
        .bind(req.student_id)
        .bind(rid)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    } else {
        0
    };

    // Explicit planned, or session-linked rows start as planned; lifecycle uses dedicated POSTs.
    let plan_status: Option<&'static str> = if explicit_planned {
        Some("planned")
    } else {
        match session_id {
            Some(_) => Some("planned"),
            None => None,
        }
    };

    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO recitations \
         (student_id, room_id, session_id, surah, ayah_start, ayah_end, grade, teacher_notes, teacher_id, riwaya, turn_type, pages_count, star_rating, order_index, plan_status) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::turn_type, $12, $13, $14, $15) \
         RETURNING id",
    )
    .bind(req.student_id)
    .bind(room_id)
    .bind(session_id)
    .bind(req.surah)
    .bind(req.ayah_start)
    .bind(req.ayah_end)
    .bind(grade_sql)
    .bind(req.teacher_notes.as_ref())
    .bind(auth.id)
    .bind(&rec_riwaya)
    .bind(turn_type)
    .bind(req.pages_count)
    .bind(star_rating)
    .bind(order_index)
    .bind(plan_status)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let rec = fetch_recitation_public(&state.db, id)
        .await?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;

    crate::services::product_events::track(
        &state.db,
        "recitation_logged",
        Some(auth.id),
        Some(auth.role.key()),
        serde_json::json!({
            "recitation_id": id,
            "session_id": session_id,
            "room_id": room_id,
        }),
    )
    .await;

    if let Some(grade) = grade_sql {
        if let Ok(Some((student_name, student_email, preferred_language))) =
            sqlx::query_as::<_, (String, String, String)>(
                "SELECT name, email, preferred_language FROM users WHERE id = $1",
            )
            .bind(req.student_id)
            .fetch_optional(&state.db)
            .await
        {
            let locale = preferred_language.as_str();
            let ref_str = recitation_ref(req.surah, req.ayah_start, req.ayah_end, locale);
            let label = grade_label(grade, locale);
            let base = state.config.app_base_url.trim_end_matches('/');
            let vars = TemplateVars::new()
                .with("name", student_name)
                .with("recitation_ref", ref_str)
                .with("grade_label", label)
                .with("app_url", format!("{base}/recitations"));
            let _ = enqueue(
                &state.db,
                &state.config,
                "recitation_feedback",
                locale,
                &student_email,
                Some(req.student_id),
                vars,
            )
            .await;
        }
    }

    Ok((StatusCode::CREATED, Json(rec)))
}

pub async fn update_recitation(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateRecitationRequest>,
) -> Result<Json<RecitationPublic>, StatusCode> {
    let existing = fetch_recitation_public(&state.db, id)
        .await?
        .ok_or(StatusCode::NOT_FOUND)?;
    authz::check_record_write(&state.db, auth.actor(), existing.room_id, existing.teacher_id).await?;
    let surah = req.surah.unwrap_or(existing.surah);
    let ayah_start = req.ayah_start.unwrap_or(existing.ayah_start);
    let ayah_end = req.ayah_end.unwrap_or(existing.ayah_end);
    if !(1..=114).contains(&surah) || ayah_start < 1 || ayah_start > ayah_end {
        return Err(StatusCode::BAD_REQUEST);
    }
    let grade_val: Option<&str> = match &req.grade {
        None => existing.grade.as_deref().and_then(parse_grade),
        Some(s) => parse_grade(s),
    };
    let notes_val = req.teacher_notes.clone().or(existing.teacher_notes.clone());
    let turn_type = match req.turn_type.as_deref() {
        Some(s) => parse_turn_type(s)?.to_string(),
        None => existing.turn_type.clone(),
    };
    let pages_count = req.pages_count.or(existing.pages_count);
    let star_rating = match req.star_rating {
        None => existing.star_rating,
        Some(r) => Some(validate_star_rating(r)?),
    };

    // Do not derive plan_status from grade; transitions are POST /recitations/:id/{start|...}.
    let plan_status_val: Option<String> = existing.plan_status.clone();

    sqlx::query(
        "UPDATE recitations SET surah = $1, ayah_start = $2, ayah_end = $3, grade = $4, teacher_notes = $5, \
         turn_type = $6::turn_type, pages_count = $7, star_rating = $8, plan_status = $9 WHERE id = $10",
    )
    .bind(surah)
    .bind(ayah_start)
    .bind(ayah_end)
    .bind(grade_val)
    .bind(notes_val.as_ref())
    .bind(&turn_type)
    .bind(pages_count)
    .bind(star_rating)
    .bind(plan_status_val.as_deref())
    .bind(id)
    .execute(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let updated = fetch_recitation_public(&state.db, id)
        .await?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

pub async fn delete_recitation(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, StatusCode> {
    let existing = fetch_recitation_public(&state.db, id)
        .await?
        .ok_or(StatusCode::NOT_FOUND)?;
    authz::check_record_write(&state.db, auth.actor(), existing.room_id, existing.teacher_id).await?;
    sqlx::query("DELETE FROM recitations WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct ReorderPlansRequest {
    pub plan_ids: Vec<Uuid>,
}

async fn require_session_teacher_or_admin(
    pool: &PgPool,
    auth: &AuthenticatedUser,
    session_id: Uuid,
) -> Result<(), (StatusCode, Json<serde_json::Value>)> {
    let row: Option<(Uuid,)> = sqlx::query_as(
        "SELECT r.teacher_id FROM sessions s INNER JOIN rooms r ON r.id = s.room_id WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_optional(pool)
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "code": "server_error" })),
        )
    })?;

    let teacher_id = row
        .map(|(tid,)| tid)
        .ok_or((StatusCode::NOT_FOUND, Json(json!({ "code": "not_found" }))))?;

    authz::check_room(pool, auth.actor(), Permission::RecordsWrite, teacher_id)
        .await
        .map_err(|r| match r {
            // Unchanged body of the plain refusal.
            authz::Refused::Disabled => (StatusCode::FORBIDDEN, Json(json!({ "code": "forbidden" }))),
            other => other.json(),
        })
}

pub async fn reorder_session_plans(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(session_id): Path<Uuid>,
    Json(req): Json<ReorderPlansRequest>,
) -> Result<StatusCode, (StatusCode, Json<serde_json::Value>)> {
    require_session_teacher_or_admin(&state.db, &auth, session_id).await?;

    let mut tx = state.db.begin().await.map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "code": "server_error" })),
        )
    })?;

    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM recitations WHERE session_id = $1")
        .bind(session_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "code": "server_error" })),
            )
        })?;

    if total as usize != req.plan_ids.len() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "code": "stale_plan_list" })),
        ));
    }

    for pid in &req.plan_ids {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM recitations WHERE id = $1 AND session_id = $2)",
        )
        .bind(pid)
        .bind(session_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "code": "server_error" })),
            )
        })?;
        if !exists {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(json!({ "code": "plan_not_in_session" })),
            ));
        }
    }

    for (i, plan_id) in req.plan_ids.iter().enumerate() {
        sqlx::query("UPDATE recitations SET order_index = $1 WHERE id = $2")
            .bind(i as i32)
            .bind(plan_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "code": "server_error" })),
                )
            })?;
    }

    tx.commit().await.map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "code": "server_error" })),
        )
    })?;

    Ok(StatusCode::NO_CONTENT)
}

async fn fetch_plan_for_transition(
    db: &PgPool,
    rec_id: Uuid,
) -> Result<RecitationPublic, StatusCode> {
    let rec = fetch_recitation_public(db, rec_id)
        .await?
        .ok_or(StatusCode::NOT_FOUND)?;
    if rec.session_id.is_none() {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(rec)
}

async fn require_recitation_teacher_or_admin_for_plan(
    pool: &PgPool,
    auth: &AuthenticatedUser,
    rec: &RecitationPublic,
) -> Result<(), StatusCode> {
    authz::check_record_write(pool, auth.actor(), rec.room_id, rec.teacher_id).await
}

async fn broadcast_plan_status(
    state: &AppState,
    session_id: Uuid,
    rec_id: Uuid,
    new_status: &str,
    active_reciter_id: Option<Uuid>,
) {
    let msg = ServerMessage::PlanStatusChanged {
        recitation_id: rec_id,
        plan_status: new_status.to_string(),
        active_reciter_id,
    };
    state.rooms.broadcast(session_id, &msg, None).await;
}

fn allowed_plan_transition(_from: Option<&str>, to: &str) -> bool {
    matches!(
        to,
        "planned" | "in_progress" | "paused" | "completed" | "skipped"
    )
}

/// AF-069: tells LiveKit whether this طالبة may publish audio now: only while
/// she has the turn (`ws::signaling` does the same for `set-reciter` and
/// `clear-reciter`). In the background, so a grade neither waits for LiveKit
/// nor fails with it. The turn is read again after every call: whatever
/// changed meanwhile, the last word is the right one.
fn sync_microphone(state: &AppState, session_id: Uuid, student_id: Uuid) {
    let state = state.clone();
    tokio::spawn(async move {
        loop {
            // The أميرة publishes by her own right, an observer never does.
            match state.rooms.participant_role(session_id, student_id).await {
                Some(role) if role != STUDENT_ROLE => return,
                _ => {}
            }
            let has_turn = state.rooms.is_active_reciter(session_id, student_id).await;
            let call = state.livekit.set_participant_can_publish(session_id, student_id, has_turn);
            match tokio::time::timeout(std::time::Duration::from_secs(10), call).await {
                Ok(Ok(())) => {}
                // Not in the audio: nothing to take back.
                Ok(Err(e)) if e.to_string().contains("participant does not exist") => return,
                Ok(Err(e)) => {
                    tracing::warn!(%session_id, %student_id, has_turn, error = %e, "LiveKit publish right not changed");
                    return;
                }
                Err(_) => {
                    tracing::warn!(%session_id, %student_id, has_turn, "LiveKit publish right timed out");
                    return;
                }
            }
            if state.rooms.is_active_reciter(session_id, student_id).await == has_turn {
                return;
            }
        }
    });
}

/// Her turn is over: it was graded, paused or skipped. The microphone is taken
/// back also when the server no longer lists her (her phone lost the
/// WebSocket): her audio may still be up.
async fn end_turn(state: &AppState, session_id: Uuid, student_id: Uuid, room_req: Uuid) {
    if state.rooms.is_active_reciter(session_id, student_id).await {
        let _ = state.rooms.clear_active_reciter(session_id, room_req).await;
    }
    // Nobody in the live room: a record kept outside a running حلقة.
    if state.rooms.participant_count(session_id).await > 0 {
        sync_microphone(state, session_id, student_id);
    }
}

/// RoomManager APIs require the session teacher as `requester_id`, not the admin caller.
fn room_requester_id(rec: &RecitationPublic) -> Result<Uuid, StatusCode> {
    rec.teacher_id.ok_or(StatusCode::BAD_REQUEST)
}

pub async fn start_plan(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<RecitationPublic>, StatusCode> {
    let rec = fetch_plan_for_transition(&state.db, id).await?;
    require_recitation_teacher_or_admin_for_plan(&state.db, &auth, &rec).await?;
    let session_id = rec.session_id.ok_or(StatusCode::BAD_REQUEST)?;
    let student_id = rec.student_id.ok_or(StatusCode::BAD_REQUEST)?;
    let room_req = room_requester_id(&rec)?;

    if !allowed_plan_transition(rec.plan_status.as_deref(), "in_progress") {
        return Err(StatusCode::BAD_REQUEST);
    }

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let auto_paused: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE recitations SET plan_status = 'paused' \
         WHERE session_id = $1 AND plan_status = 'in_progress' AND id <> $2 \
         RETURNING id",
    )
    .bind(session_id)
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    sqlx::query("UPDATE recitations SET plan_status = 'in_progress' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    tx.commit()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let previous = state.rooms.get_active_reciter(session_id).await;
    if let Err(e) = state
        .rooms
        .set_active_reciter(session_id, student_id, room_req)
        .await
    {
        tracing::debug!(?e, session_id = %session_id, "set_active_reciter skipped (no live room or student not in session)");
    } else {
        // AF-069: the microphone passes on with the turn.
        if let Some(previous) = previous.filter(|p| *p != student_id) {
            sync_microphone(&state, session_id, previous);
        }
        sync_microphone(&state, session_id, student_id);
    }

    for paused_id in auto_paused {
        broadcast_plan_status(&state, session_id, paused_id, "paused", None).await;
    }
    broadcast_plan_status(
        &state,
        session_id,
        id,
        "in_progress",
        Some(student_id),
    )
    .await;

    let updated = fetch_recitation_public(&state.db, id)
        .await?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

pub async fn pause_plan(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<RecitationPublic>, StatusCode> {
    let rec = fetch_plan_for_transition(&state.db, id).await?;
    require_recitation_teacher_or_admin_for_plan(&state.db, &auth, &rec).await?;
    let session_id = rec.session_id.ok_or(StatusCode::BAD_REQUEST)?;
    let room_req = room_requester_id(&rec)?;

    if !allowed_plan_transition(rec.plan_status.as_deref(), "paused") {
        return Err(StatusCode::BAD_REQUEST);
    }

    sqlx::query("UPDATE recitations SET plan_status = 'paused' WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if let Some(sid) = rec.student_id {
        end_turn(&state, session_id, sid, room_req).await;
    }

    broadcast_plan_status(&state, session_id, id, "paused", None).await;

    let updated = fetch_recitation_public(&state.db, id)
        .await?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

pub async fn skip_plan(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<RecitationPublic>, StatusCode> {
    let rec = fetch_plan_for_transition(&state.db, id).await?;
    require_recitation_teacher_or_admin_for_plan(&state.db, &auth, &rec).await?;
    let session_id = rec.session_id.ok_or(StatusCode::BAD_REQUEST)?;
    let room_req = room_requester_id(&rec)?;

    if !allowed_plan_transition(rec.plan_status.as_deref(), "skipped") {
        return Err(StatusCode::BAD_REQUEST);
    }

    sqlx::query("UPDATE recitations SET plan_status = 'skipped' WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if let Some(sid) = rec.student_id {
        end_turn(&state, session_id, sid, room_req).await;
    }

    broadcast_plan_status(&state, session_id, id, "skipped", None).await;

    let updated = fetch_recitation_public(&state.db, id)
        .await?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

#[derive(Deserialize)]
pub struct ReopenPlanRequest {
    #[serde(default = "reopen_default_clear_grade")]
    pub clear_grade: bool,
}

fn reopen_default_clear_grade() -> bool {
    true
}

pub async fn reopen_plan(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(req): Json<ReopenPlanRequest>,
) -> Result<Json<RecitationPublic>, StatusCode> {
    let rec = fetch_plan_for_transition(&state.db, id).await?;
    require_recitation_teacher_or_admin_for_plan(&state.db, &auth, &rec).await?;
    let session_id = rec.session_id.ok_or(StatusCode::BAD_REQUEST)?;

    if !allowed_plan_transition(rec.plan_status.as_deref(), "planned") {
        return Err(StatusCode::BAD_REQUEST);
    }

    if req.clear_grade {
        sqlx::query(
            "UPDATE recitations SET plan_status = 'planned', grade = NULL, star_rating = NULL \
             WHERE id = $1",
        )
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    } else {
        sqlx::query("UPDATE recitations SET plan_status = 'planned' WHERE id = $1")
            .bind(id)
            .execute(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    broadcast_plan_status(&state, session_id, id, "planned", None).await;

    let updated = fetch_recitation_public(&state.db, id)
        .await?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

#[derive(Deserialize, Default)]
pub struct CompletePlanRequest {
    pub grade: Option<String>,
    pub teacher_notes: Option<String>,
    pub star_rating: Option<i16>,
}

pub async fn complete_plan(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(req): Json<CompletePlanRequest>,
) -> Result<Json<RecitationPublic>, StatusCode> {
    let rec = fetch_plan_for_transition(&state.db, id).await?;
    require_recitation_teacher_or_admin_for_plan(&state.db, &auth, &rec).await?;
    let session_id = rec.session_id.ok_or(StatusCode::BAD_REQUEST)?;
    let room_req = room_requester_id(&rec)?;

    if !allowed_plan_transition(rec.plan_status.as_deref(), "completed") {
        return Err(StatusCode::BAD_REQUEST);
    }

    let grade_val: Option<&str> = match &req.grade {
        Some(g) => parse_grade(g.trim()),
        None => None,
    };
    if req.grade.is_some() && grade_val.is_none() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let star_rating = match req.star_rating {
        None => None,
        Some(r) => Some(validate_star_rating(r)?),
    };

    if grade_val.is_some() || req.teacher_notes.is_some() || req.star_rating.is_some() {
        sqlx::query(
            "UPDATE recitations \
             SET plan_status = 'completed', \
                 grade = COALESCE($1, grade), \
                 teacher_notes = COALESCE($2, teacher_notes), \
                 star_rating = COALESCE($3, star_rating) \
             WHERE id = $4",
        )
        .bind(grade_val)
        .bind(req.teacher_notes.as_ref())
        .bind(star_rating)
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    } else {
        sqlx::query("UPDATE recitations SET plan_status = 'completed' WHERE id = $1")
            .bind(id)
            .execute(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    if let Some(sid) = rec.student_id {
        end_turn(&state, session_id, sid, room_req).await;
    }

    broadcast_plan_status(&state, session_id, id, "completed", None).await;

    let updated = fetch_recitation_public(&state.db, id)
        .await?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

/// The most recited surahs in the actor's feed ([`authz::push_graded_scope`]:
/// all for the admin, graded by her for a teacher, her own for a student,
/// her scope for a supervisor), active halaqat only.
async fn top_surahs(pool: &PgPool, actor: authz::Actor) -> Result<Vec<SurahCount>, StatusCode> {
    let mut qb = QueryBuilder::new(
        "SELECT rec.surah, COUNT(*)::bigint AS count FROM recitations rec \
         INNER JOIN rooms r ON r.id = rec.room_id WHERE r.is_active = true",
    );
    authz::push_graded_scope(&mut qb, actor, "rec");
    qb.push(" GROUP BY rec.surah ORDER BY COUNT(*) DESC LIMIT 10");
    let rows: Vec<(i32, i64)> = qb
        .build_query_as::<(i32, i64)>()
        .fetch_all(pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(rows
        .into_iter()
        .map(|(surah, count)| SurahCount { surah, count })
        .collect())
}

pub async fn stats(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<RecitationStatsResponse>, StatusCode> {
    let (total, excellent, good, needs_work, weak, recent_count): (i64, i64, i64, i64, i64, i64) =
        match auth.role {
            Role::Admin | Role::PlatformStaff => sqlx::query_as(
                "SELECT \
                 COUNT(*)::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'excellent')::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'good')::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'needs_work')::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'weak')::bigint, \
                 COUNT(*) FILTER (WHERE rec.created_at >= NOW() - INTERVAL '7 days')::bigint \
                 FROM recitations rec \
                 INNER JOIN rooms r ON r.id = rec.room_id \
                 WHERE r.is_active = true",
            )
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            Role::Teacher => sqlx::query_as(
                "SELECT \
                 COUNT(*)::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'excellent')::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'good')::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'needs_work')::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'weak')::bigint, \
                 COUNT(*) FILTER (WHERE rec.created_at >= NOW() - INTERVAL '7 days')::bigint \
                 FROM recitations rec \
                 INNER JOIN rooms r ON r.id = rec.room_id \
                 WHERE rec.teacher_id = $1 AND r.is_active = true",
            )
            .bind(auth.id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            // AF-019 phase 4 (study 6.4): the records of the active halaqat
            // in her scope.
            Role::Supervisor => sqlx::query_as(&format!(
                "SELECT \
                 COUNT(*)::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'excellent')::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'good')::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'needs_work')::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'weak')::bigint, \
                 COUNT(*) FILTER (WHERE rec.created_at >= NOW() - INTERVAL '7 days')::bigint \
                 FROM recitations rec \
                 INNER JOIN rooms r ON r.id = rec.room_id \
                 WHERE r.is_active = true AND {}",
                authz::supervisor_scope_sql("r.teacher_id", "$1")
            ))
            .bind(auth.id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            Role::Student => sqlx::query_as(
                "SELECT \
                 COUNT(*)::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'excellent')::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'good')::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'needs_work')::bigint, \
                 COUNT(*) FILTER (WHERE rec.grade = 'weak')::bigint, \
                 COUNT(*) FILTER (WHERE rec.created_at >= NOW() - INTERVAL '7 days')::bigint \
                 FROM recitations rec \
                 LEFT JOIN rooms r ON r.id = rec.room_id \
                 WHERE rec.student_id = $1 AND (rec.room_id IS NULL OR r.is_active = true)",
            )
            .bind(auth.id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        };
    let by_surah = top_surahs(&state.db, auth.actor()).await?;
    Ok(Json(RecitationStatsResponse {
        total,
        by_grade: GradeCounts {
            excellent,
            good,
            needs_work,
            weak,
        },
        by_surah,
        recent_count,
    }))
}

pub async fn list_by_student(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(student_id): Path<Uuid>,
) -> Result<Json<Vec<RecitationPublic>>, StatusCode> {
    authz::student_relation(&state.db, auth.actor(), student_id)
        .await?
        .require_records(auth.role)?;
    let mut qb = QueryBuilder::new(
        "SELECT rec.id, rec.student_id, u.name AS student_name, rec.room_id, rm.name AS room_name, \
         rec.session_id, rec.surah, rec.ayah_start, rec.ayah_end, rec.grade::text AS grade, \
         rec.teacher_notes, rec.teacher_id, t.name AS teacher_name, rec.recording_path, rec.created_at, \
         rec.riwaya, rec.turn_type::text AS turn_type, rec.pages_count, rec.star_rating, \
         rec.order_index, rec.plan_status \
         FROM recitations rec \
         LEFT JOIN users u ON u.id = rec.student_id \
         LEFT JOIN rooms rm ON rm.id = rec.room_id \
         LEFT JOIN users t ON t.id = rec.teacher_id \
         WHERE rec.student_id = ",
    );
    qb.push_bind(student_id);
    // AF-019 (S4): same narrowing as the progress page.
    authz::push_record_scope(&mut qb, auth.actor(), "rec");
    qb.push(" ORDER BY rec.created_at DESC");
    let rows = qb
        .build_query_as::<RecitationPublic>()
        .fetch_all(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

pub async fn student_progress(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(student_id): Path<Uuid>,
) -> Result<Json<StudentProgressResponse>, StatusCode> {
    authz::student_relation(&state.db, auth.actor(), student_id)
        .await?
        .require_records(auth.role)?;
    // AF-019 (S4): a teacher counts only the records of her own halaqat (and
    // the records without a halaqah that she graded). NULL: no narrowing.
    let viewer = authz::record_scope_param(auth.actor());
    let scope = authz::record_scope_sql(auth.actor(), "recitations.", "$2");
    let student_name: String = sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
        .bind(student_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let total_recitations: i64 =
        sqlx::query_scalar(&format!("SELECT COUNT(*)::bigint FROM recitations WHERE student_id = $1 AND {scope}"))
            .bind(student_id)
            .bind(viewer)
            .fetch_one(&state.db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows: Vec<(i32, Option<String>)> = sqlx::query_as(
        &format!("SELECT surah, grade::text FROM recitations WHERE student_id = $1 AND {scope}"),
    )
    .bind(student_id)
            .bind(viewer)
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut surahs: HashSet<i32> = HashSet::new();
    let mut best: HashMap<i32, String> = HashMap::new();
    for (surah, grade_opt) in rows {
        surahs.insert(surah);
        if let Some(g) = grade_opt.as_ref().and_then(|s| parse_grade(s)) {
            best.entry(surah)
                .and_modify(|e| {
                    if grade_rank(g) > grade_rank(e.as_str()) {
                        *e = g.to_string();
                    }
                })
                .or_insert_with(|| g.to_string());
        }
    }
    let mut surahs_covered: Vec<i32> = surahs.into_iter().collect();
    surahs_covered.sort_unstable();
    let surah_best_grades: Vec<SurahBestGrade> = surahs_covered
        .iter()
        .map(|s| SurahBestGrade {
            surah: *s,
            best_grade: best.get(s).cloned(),
        })
        .collect();
    let (ex, g, nw, w): (i64, i64, i64, i64) = sqlx::query_as(
        &format!("SELECT \
         COUNT(*) FILTER (WHERE grade = 'excellent')::bigint, \
         COUNT(*) FILTER (WHERE grade = 'good')::bigint, \
         COUNT(*) FILTER (WHERE grade = 'needs_work')::bigint, \
         COUNT(*) FILTER (WHERE grade = 'weak')::bigint \
         FROM recitations WHERE student_id = $1 AND {scope}"),
    )
    .bind(student_id)
            .bind(viewer)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let recent_recitations: i64 =
        sqlx::query_scalar(
            &format!("SELECT COUNT(*)::bigint FROM recitations WHERE student_id = $1 AND {scope} AND created_at >= NOW() - INTERVAL '7 days'"),
        )
        .bind(student_id)
            .bind(viewer)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let last_recitation_date: Option<DateTime<Utc>> = sqlx::query_scalar(
        &format!("SELECT MAX(created_at) FROM recitations WHERE student_id = $1 AND {scope}"),
    )
    .bind(student_id)
            .bind(viewer)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let date_rows: Vec<NaiveDate> = sqlx::query_scalar(
        &format!("SELECT DISTINCT (created_at AT TIME ZONE 'UTC')::date FROM recitations WHERE student_id = $1 AND {scope}"),
    )
    .bind(student_id)
            .bind(viewer)
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let set: HashSet<NaiveDate> = date_rows.into_iter().collect();
    let now = Utc::now();
    let today = now.date_naive();
    let streak_days = compute_streak(&set, today);
    // AF-049 (contract 5): her progress in the سورة of her مقرر, under the
    // same record scope as the keys above.
    let course_focus =
        crate::courses::focus::course_focus(&state.db, auth.actor(), student_id, now)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "student progress: course focus");
                StatusCode::INTERNAL_SERVER_ERROR
            })?;
    Ok(Json(StudentProgressResponse {
        student_name,
        total_recitations,
        surahs_covered,
        surah_best_grades,
        grade_distribution: GradeCounts {
            excellent: ex,
            good: g,
            needs_work: nw,
            weak: w,
        },
        recent_recitations,
        last_recitation_date,
        streak_days,
        course_focus,
    }))
}
