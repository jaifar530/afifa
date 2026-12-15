// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase B: series (سلاسل الحلقات) of a مقرر, their titles and place.
//! Study R4, R5, R6, R9, R19, D3-D7, D11, D13, D24, D25; notes B9, B10.
//!
//! - `GET /api/courses/{course_id}/series[?teacher_id=]`: the series in the
//!   caller's scope (her own; a supervisor's own and her أميرات'; all for the
//!   admin), each with what the caller may do on it.
//! - `POST /api/courses/{course_id}/series/preview {weekday, start_minute,
//!   duration_minutes?}`: the weeks a slot would get (nothing written).
//! - `POST /api/courses/{course_id}/series {teacher_id?, weekday, start_minute,
//!   duration_minutes?, delivery_mode, place_id?, name?, draft?}` → `201`.
//!   Her own (no `teacher_id`, or her id): until registration opens for an
//!   أميرة (`403 series_add_closed` from `registration_opens_at` on), at any
//!   time for a supervisor who teaches; a draft if `draft: true`. For an
//!   أميرة: the admin (anyone, any time) or her supervisor (in scope, behind
//!   `supervisor_manage`); confirmed at once. A confirmed series gets every
//!   future week of the course at once (one transaction).
//! - `PUT /api/series/{id}`: slot (moves the future حلقات), name; the mode
//!   and place of a draft. `POST /api/series/{id}/confirm`;
//!   `DELETE /api/series/{id}` (no students, no held حلقة). Same rule as adding.
//! - `PUT /api/series/{id}/capacity {max_students}`: the admin, a supervisor
//!   in scope; never the أميرة (`403 capacity_locked`); never below the
//!   approved count (`409 capacity_below_count`).
//! - `PUT /api/series/{id}/place {place_id}`: all future حلقات;
//!   `PUT /api/sessions/{id}/place {place_id|null}`: one. The أميرة while
//!   `teacher_change_place` is on; students are e-mailed.
//! - `GET /api/series/{id}/sessions`, `PUT /api/series/{id}/titles
//!   {titles: [{session_id, title}]}`, `PUT /api/sessions/{id}/title {title}`.
//!
//! A finished or archived course is read-only (`409 course_read_only`).
//! Errors: `{"error": code, "code": code}`.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, QueryBuilder};
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::{self, Actor, Permission, Role, RoomRelation};
use crate::courses::schedule::Slot;
use crate::courses::series::{self as sync, SyncCounts};
use crate::courses::{
    self, course_state, Course, CourseState, SeriesFacts, CODE_COURSE_READ_ONLY, CODE_SERIES_ADD_CLOSED,
    DELIVERY_IN_PERSON, DELIVERY_ONLINE, SERIES_CONFIRMED, SERIES_DRAFT,
};

const SERIES_SELECT: &str = "SELECT r.id, r.name, r.teacher_id, u.name AS teacher_name, r.course_id, r.delivery_mode, \
     r.institution_code, i.name_ar AS institution_name, r.place_id, p.name_ar AS place_name, r.series_state, \
     r.series_weekday AS weekday, r.series_start_minute AS start_minute, \
     r.series_duration_minutes AS duration_minutes, r.max_students, r.timezone, \
     (SELECT COUNT(*) FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved') AS enrolled_count, \
     (SELECT COUNT(*) FROM enrollments e WHERE e.room_id = r.id AND e.status = 'pending') AS pending_count, \
     (SELECT COUNT(*) FROM sessions s WHERE s.room_id = r.id AND s.status <> 'cancelled') AS sessions_count, \
     (SELECT COUNT(*) FROM sessions s WHERE s.room_id = r.id AND s.status <> 'cancelled' AND s.title IS NULL) \
        AS untitled_count, \
     (SELECT MIN(s.scheduled_at) FROM sessions s WHERE s.room_id = r.id AND s.status <> 'cancelled') AS first_session_at, \
     (SELECT MAX(s.scheduled_at) FROM sessions s WHERE s.room_id = r.id AND s.status <> 'cancelled') AS last_session_at, \
     r.series_added_by AS added_by, r.created_at, \
     substr(r.join_code, 1, 4) || '-' || substr(r.join_code, 5) AS join_code \
     FROM rooms r JOIN users u ON u.id = r.teacher_id \
     LEFT JOIN institutions i ON i.code = r.institution_code \
     LEFT JOIN places p ON p.id = r.place_id \
     WHERE r.course_id IS NOT NULL";

fn err(status: StatusCode, code: &'static str) -> CodedError {
    CodedError::new(status, code)
}

/// How the actor acts on a series of an أميرة.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Acting {
    /// Her own series.
    Own,
    /// The admin, or a supervisor for a teacher of hers.
    ForTeacher,
}

/// Who may add, confirm, re-time or delete a series of `teacher_id` in
/// `course` at `now` (C2, D24, D25). Pure, given the relation.
fn series_right(
    rel: RoomRelation,
    actor: Actor,
    teacher_id: Uuid,
    course: &Course,
    now: DateTime<Utc>,
) -> Result<Acting, CodedError> {
    let state = course_state(course, now);
    if matches!(state, CourseState::Finished | CourseState::Archived) {
        return Err(err(StatusCode::CONFLICT, CODE_COURSE_READ_ONLY));
    }
    if state == CourseState::Draft && rel != RoomRelation::Admin {
        return Err(err(StatusCode::NOT_FOUND, "not_found"));
    }
    match rel {
        RoomRelation::Owner => {
            rel.check(actor, Permission::SeriesManage)?;
            if courses::locked_actor(actor, teacher_id) && courses::series_locked_for_teacher(course, now) {
                return Err(err(StatusCode::FORBIDDEN, CODE_SERIES_ADD_CLOSED));
            }
            Ok(Acting::Own)
        }
        RoomRelation::Admin | RoomRelation::Supervisor => {
            rel.check(actor, Permission::SeriesAddForTeacher)?;
            Ok(Acting::ForTeacher)
        }
        RoomRelation::Student(_) | RoomRelation::PublicVisitor | RoomRelation::None => {
            rel.check(actor, Permission::SeriesManage)?;
            Err(CodedError::from(StatusCode::FORBIDDEN))
        }
    }
}

/// D13: the admin and a supervisor in scope; never the أميرة.
fn capacity_right(rel: RoomRelation, actor: Actor, teacher_id: Uuid) -> Result<(), CodedError> {
    if courses::locked_actor(actor, teacher_id) {
        return Err(err(StatusCode::FORBIDDEN, courses::CODE_CAPACITY_LOCKED));
    }
    Ok(rel.check(actor, Permission::SeriesCapacityEdit)?)
}

#[derive(Serialize, sqlx::FromRow, Clone)]
pub struct SeriesRow {
    pub id: Uuid,
    pub name: String,
    pub teacher_id: Uuid,
    pub teacher_name: String,
    pub course_id: Uuid,
    pub delivery_mode: String,
    pub institution_code: Option<String>,
    pub institution_name: Option<String>,
    pub place_id: Option<Uuid>,
    pub place_name: Option<String>,
    pub series_state: String,
    pub weekday: i16,
    pub start_minute: i16,
    pub duration_minutes: i32,
    pub max_students: i32,
    pub timezone: String,
    pub enrolled_count: i64,
    pub pending_count: i64,
    pub sessions_count: i64,
    pub untitled_count: i64,
    pub first_session_at: Option<DateTime<Utc>>,
    pub last_session_at: Option<DateTime<Utc>>,
    pub added_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    /// AF-030 (contract 2.2): the series' join code `xxxx-xxxx`. These rows
    /// go only to the series' staff (students are refused, lists are scoped).
    pub join_code: Option<String>,
}

#[derive(Serialize)]
pub struct SeriesView {
    #[serde(flatten)]
    pub series: SeriesRow,
    /// Slot, name, confirm, delete (the date rule included).
    pub can_edit: bool,
    pub can_delete: bool,
    pub can_confirm: bool,
    pub can_edit_capacity: bool,
    pub can_change_place: bool,
    pub can_edit_titles: bool,
}

async fn fetch_series_row(db: &sqlx::PgPool, room_id: Uuid) -> Result<Option<SeriesRow>, sqlx::Error> {
    sqlx::query_as(&format!("{SERIES_SELECT} AND r.id = $1"))
        .bind(room_id)
        .fetch_optional(db)
        .await
}

fn flags(rel: RoomRelation, actor: Actor, row: SeriesRow, course: &Course, now: DateTime<Utc>) -> SeriesView {
    let read_only = courses::read_only(course, now);
    let can_edit = series_right(rel, actor, row.teacher_id, course, now).is_ok();
    let has_students = row.enrolled_count + row.pending_count > 0;
    SeriesView {
        can_delete: can_edit && !has_students,
        can_confirm: can_edit && row.series_state == SERIES_DRAFT,
        can_edit_capacity: !read_only && capacity_right(rel, actor, row.teacher_id).is_ok(),
        can_change_place: !read_only
            && row.delivery_mode == DELIVERY_IN_PERSON
            && rel.check(actor, Permission::SeriesPlaceChange).is_ok(),
        can_edit_titles: !read_only && rel.check(actor, Permission::SessionTitles).is_ok(),
        can_edit,
        series: row,
    }
}

async fn view_of(state: &AppState, actor: Actor, room_id: Uuid, now: DateTime<Utc>) -> Result<SeriesView, CodedError> {
    let row = fetch_series_row(&state.db, room_id).await?.ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    let course = courses::load(&state.db, row.course_id).await?.ok_or(CodedError::server())?;
    let rel = authz::teacher_relation(&state.db, actor, row.teacher_id).await?;
    Ok(flags(rel, actor, row, &course, now))
}

fn no_students(auth: &AuthenticatedUser) -> Result<(), CodedError> {
    match auth.role {
        Role::Student => Err(CodedError::from(StatusCode::FORBIDDEN)),
        Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Teacher => Ok(()),
    }
}

/// The course, visible to the actor: a draft only to the admin.
async fn visible_course(state: &AppState, actor: Actor, course_id: Uuid) -> Result<Course, CodedError> {
    let course = courses::load(&state.db, course_id).await?.ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    if course.published_at.is_none() && !authz::allows(actor.role, Permission::CoursesManage, &actor.settings) {
        return Err(CodedError::from(StatusCode::NOT_FOUND));
    }
    Ok(course)
}

#[derive(Deserialize, Default)]
pub struct ListQuery {
    pub teacher_id: Option<Uuid>,
}

/// `GET /api/courses/{course_id}/series`.
pub async fn list_series(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(course_id): Path<Uuid>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<SeriesView>>, CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let course = visible_course(&state, actor, course_id).await?;
    let mut qb = QueryBuilder::new(SERIES_SELECT);
    qb.push(" AND r.course_id = ");
    qb.push_bind(course_id);
    authz::push_room_scope(&mut qb, actor, "r");
    if let Some(t) = q.teacher_id {
        qb.push(" AND r.teacher_id = ");
        qb.push_bind(t);
    }
    qb.push(" ORDER BY u.name, r.series_weekday, r.series_start_minute");
    let rows: Vec<SeriesRow> = qb.build_query_as().fetch_all(&state.db).await?;
    let now = Utc::now();
    let mut relations: HashMap<Uuid, RoomRelation> = HashMap::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let rel = match relations.get(&row.teacher_id) {
            Some(r) => *r,
            None => {
                let r = authz::teacher_relation(&state.db, actor, row.teacher_id).await?;
                relations.insert(row.teacher_id, r);
                r
            }
        };
        out.push(flags(rel, actor, row, &course, now));
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct SlotBody {
    pub weekday: i16,
    pub start_minute: i16,
    pub duration_minutes: Option<i32>,
}

#[derive(Serialize)]
pub struct WeekView {
    pub sequence_no: i32,
    pub local_date: NaiveDate,
    pub starts_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct PreviewResponse {
    pub weeks: Vec<WeekView>,
    pub count: usize,
    pub timezone: String,
    pub duration_minutes: i32,
}

fn slot_of(course: &Course, b: &SlotBody) -> Result<Slot, CodedError> {
    let slot = Slot {
        weekday: b.weekday,
        start_minute: b.start_minute,
        duration_minutes: b.duration_minutes.unwrap_or(course.default_duration_minutes),
    };
    if !slot.is_valid() {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_slot"));
    }
    Ok(slot)
}

/// `POST /api/courses/{course_id}/series/preview`.
pub async fn preview_series(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(course_id): Path<Uuid>,
    Json(b): Json<SlotBody>,
) -> Result<Json<PreviewResponse>, CodedError> {
    no_students(&auth)?;
    authz::check(auth.actor(), Permission::SeriesManage)?;
    let course = visible_course(&state, auth.actor(), course_id).await?;
    let slot = slot_of(&course, &b)?;
    let breaks = courses::breaks(&state.db, course_id).await?;
    let weeks: Vec<WeekView> = sync::preview_weeks(&course, &breaks, slot, Utc::now())
        .into_iter()
        .map(|w| WeekView { sequence_no: w.sequence_no, local_date: w.local_date, starts_at: w.starts_at })
        .collect();
    Ok(Json(PreviewResponse {
        count: weeks.len(),
        weeks,
        timezone: course.timezone.clone(),
        duration_minutes: slot.duration_minutes,
    }))
}

#[derive(Deserialize)]
pub struct CreateSeriesBody {
    pub teacher_id: Option<Uuid>,
    pub weekday: i16,
    pub start_minute: i16,
    pub duration_minutes: Option<i32>,
    pub delivery_mode: String,
    pub place_id: Option<Uuid>,
    pub name: Option<String>,
    #[serde(default)]
    pub draft: bool,
}

#[derive(Serialize)]
pub struct SeriesWriteResponse {
    #[serde(flatten)]
    pub series: SeriesView,
    /// حلقات added, cancelled and moved by this call.
    pub sessions: SyncCounts,
}

fn parse_mode(m: &str) -> Result<&'static str, CodedError> {
    match m.trim() {
        DELIVERY_ONLINE => Ok(DELIVERY_ONLINE),
        DELIVERY_IN_PERSON => Ok(DELIVERY_IN_PERSON),
        _ => Err(err(StatusCode::BAD_REQUEST, "invalid_delivery_mode")),
    }
}

fn series_name(raw: Option<&str>, course: &Course, slot: Slot) -> Result<String, CodedError> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(courses::default_series_name(&course.name_ar, slot)),
        Some(n) if (2..=120).contains(&n.chars().count()) => {
            // Fix pass 1 (finding 5): no control or bidi characters.
            crate::text_policy::check(n).map_err(|c| err(StatusCode::BAD_REQUEST, c))?;
            Ok(n.to_string())
        }
        Some(_) => Err(err(StatusCode::BAD_REQUEST, "invalid_name")),
    }
}

/// The place of a حضوري series: enabled, of the أميرة's institution (owner
/// question 12). Returns its name.
async fn check_place(
    conn: &mut PgConnection,
    place_id: Uuid,
    institution_code: Option<&str>,
) -> Result<String, CodedError> {
    let Some(code) = institution_code else {
        return Err(err(StatusCode::BAD_REQUEST, "teacher_without_institution"));
    };
    let row: Option<(String, String, bool)> =
        sqlx::query_as("SELECT institution_code, name_ar, enabled FROM places WHERE id = $1")
            .bind(place_id)
            .fetch_optional(&mut *conn)
            .await?;
    match row {
        Some((inst, name, true)) if inst == code => Ok(name),
        _ => Err(err(StatusCode::BAD_REQUEST, "place_not_allowed")),
    }
}

/// The teacher a series is added for: a teaching account.
async fn teacher_institution(conn: &mut PgConnection, teacher_id: Uuid) -> Result<Option<String>, CodedError> {
    let row: Option<(Option<String>,)> = sqlx::query_as(&format!(
        "SELECT university_code FROM users WHERE id = $1 AND role IN {}",
        authz::TEACHING_ROLES_SQL
    ))
    .bind(teacher_id)
    .fetch_optional(&mut *conn)
    .await?;
    match row {
        Some((code,)) => Ok(code),
        None => Err(err(StatusCode::BAD_REQUEST, "invalid_teacher")),
    }
}

/// `POST /api/courses/{course_id}/series`.
pub async fn create_series(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(course_id): Path<Uuid>,
    Json(b): Json<CreateSeriesBody>,
) -> Result<(StatusCode, Json<SeriesWriteResponse>), CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    let course = visible_course(&state, actor, course_id).await?;
    let teacher_id = b.teacher_id.unwrap_or(auth.id);
    let rel = authz::teacher_relation(&state.db, actor, teacher_id).await?;
    let acting = series_right(rel, actor, teacher_id, &course, now)?;
    let slot = slot_of(&course, &SlotBody {
        weekday: b.weekday,
        start_minute: b.start_minute,
        duration_minutes: b.duration_minutes,
    })?;
    let mode = parse_mode(&b.delivery_mode)?;
    let name = series_name(b.name.as_deref(), &course, slot)?;
    let draft = b.draft && acting == Acting::Own;

    let mut tx = state.db.begin().await?;
    let institution = teacher_institution(&mut tx, teacher_id).await?;
    let place_id = if mode == DELIVERY_IN_PERSON {
        let place = b.place_id.ok_or(err(StatusCode::BAD_REQUEST, "place_required"))?;
        check_place(&mut tx, place, institution.as_deref()).await?;
        Some(place)
    } else {
        None
    };
    let room_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO rooms (id, name, teacher_id, max_students, is_active, riwaya, halaqah_type, is_public, \
         enrollment_open, requires_approval, setup_completed_at, timezone, website_listed, course_id, delivery_mode, \
         institution_code, place_id, series_state, series_weekday, series_start_minute, series_duration_minutes, \
         series_added_by) \
         VALUES ($1, $2, $3, $4, true, 'hafs', 'hifz'::halaqah_type, false, true, false, NOW(), $5, false, $6, $7, \
         $8, $9, $10, $11, $12, $13, $14)",
    )
    .bind(room_id)
    .bind(&name)
    .bind(teacher_id)
    .bind(course.default_capacity)
    .bind(&course.timezone)
    .bind(course_id)
    .bind(mode)
    .bind(&institution)
    .bind(place_id)
    .bind(if draft { SERIES_DRAFT } else { SERIES_CONFIRMED })
    .bind(slot.weekday)
    .bind(slot.start_minute)
    .bind(slot.duration_minutes)
    .bind(auth.id)
    .execute(&mut *tx)
    .await?;
    let counts = if draft {
        SyncCounts::default()
    } else {
        let breaks = courses::breaks(&mut *tx, course_id).await?;
        let before = sync::Before { course: &course, breaks: &breaks, slot };
        sync::sync_sessions(&mut tx, room_id, &course, &breaks, slot, before, now, true).await?
    };
    tx.commit().await?;
    tracing::info!(actor = %auth.id, teacher = %teacher_id, room = %room_id, added = counts.added, "series added");
    let series = view_of(&state, actor, room_id, Utc::now()).await?;
    Ok((StatusCode::CREATED, Json(SeriesWriteResponse { series, sessions: counts })))
}

/// The locked series of a course, its course and the actor's relation.
async fn locked_series(
    conn: &mut PgConnection,
    state: &AppState,
    actor: Actor,
    room_id: Uuid,
) -> Result<(SeriesFacts, Course, RoomRelation), CodedError> {
    let facts = courses::series_of_room_locked(conn, room_id)
        .await?
        .ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    let rel = authz::teacher_relation(&state.db, actor, facts.teacher_id).await?;
    // Outside her scope: 404 for a supervisor, 403 otherwise, before
    // anything about the series is told.
    if rel == RoomRelation::None {
        return Err(authz::hidden_or_forbidden(actor.role).into());
    }
    let Some(course) = facts.course.clone() else {
        return Err(err(StatusCode::BAD_REQUEST, "not_a_series"));
    };
    Ok((facts, course, rel))
}

#[derive(Deserialize)]
pub struct UpdateSeriesBody {
    pub weekday: Option<i16>,
    pub start_minute: Option<i16>,
    pub duration_minutes: Option<i32>,
    pub name: Option<String>,
    /// Drafts only (D5: the mode is fixed once confirmed).
    pub delivery_mode: Option<String>,
    /// Drafts only; a confirmed series uses `PUT /api/series/{id}/place`.
    pub place_id: Option<Uuid>,
}

/// `PUT /api/series/{id}`.
pub async fn update_series(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
    Json(b): Json<UpdateSeriesBody>,
) -> Result<Json<SeriesWriteResponse>, CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    let mut tx = state.db.begin().await?;
    let (facts, course, rel) = locked_series(&mut tx, &state, actor, room_id).await?;
    let old = facts.slot.ok_or(CodedError::server())?;
    let slot = Slot {
        weekday: b.weekday.unwrap_or(old.weekday),
        start_minute: b.start_minute.unwrap_or(old.start_minute),
        duration_minutes: b.duration_minutes.unwrap_or(old.duration_minutes),
    };
    let slot_changed = slot != old;
    let mode_changed = b.delivery_mode.as_deref().is_some_and(|m| m.trim() != facts.delivery_mode);
    let place_changed = b.place_id.is_some() && b.place_id != facts.place_id;
    let name_only = !slot_changed && !mode_changed && !place_changed;
    if name_only {
        // A name is not the series' time: her own at any time until the
        // course is read-only.
        if courses::read_only(&course, now) {
            return Err(err(StatusCode::CONFLICT, CODE_COURSE_READ_ONLY));
        }
        rel.check(actor, Permission::SeriesManage)?;
    } else {
        series_right(rel, actor, facts.teacher_id, &course, now)?;
    }
    if !slot.is_valid() {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_slot"));
    }
    let draft = facts.series_state.as_deref() == Some(SERIES_DRAFT);
    if (mode_changed || place_changed) && !draft {
        return Err(err(StatusCode::CONFLICT, "use_place_change"));
    }
    let mode = match b.delivery_mode.as_deref() {
        Some(m) => parse_mode(m)?,
        None => parse_mode(&facts.delivery_mode)?,
    };
    let place_id = if mode == DELIVERY_IN_PERSON {
        let place = b.place_id.or(facts.place_id).ok_or(err(StatusCode::BAD_REQUEST, "place_required"))?;
        if place_changed || mode_changed {
            check_place(&mut tx, place, facts.institution_code.as_deref()).await?;
        }
        Some(place)
    } else {
        None
    };
    let name = match b.name.as_deref() {
        Some(n) => Some(series_name(Some(n), &course, slot)?),
        None => None,
    };
    sqlx::query(
        "UPDATE rooms SET name = COALESCE($2, name), series_weekday = $3, series_start_minute = $4, \
         series_duration_minutes = $5, delivery_mode = $6, place_id = $7 WHERE id = $1",
    )
    .bind(room_id)
    .bind(name)
    .bind(slot.weekday)
    .bind(slot.start_minute)
    .bind(slot.duration_minutes)
    .bind(mode)
    .bind(place_id)
    .execute(&mut *tx)
    .await?;
    let counts = if slot_changed && !draft {
        let breaks = courses::breaks(&mut *tx, course.id).await?;
        // Fix pass 2 (finding 1): the stored حلقات were placed under the
        // old slot.
        let before = sync::Before { course: &course, breaks: &breaks, slot: old };
        sync::sync_sessions(&mut tx, room_id, &course, &breaks, slot, before, now, true).await?
    } else {
        SyncCounts::default()
    };
    // Fix pass 1 (finding 10): a confirmed series re-timed tells each of
    // its students once (not per حلقة).
    if counts != SyncCounts::default() {
        courses::emails::enqueue_series_retimed(
            &mut tx,
            &state.config,
            room_id,
            courses::emails::Retimed::Slot { weekday: slot.weekday, start_minute: slot.start_minute },
            now,
        )
        .await?;
    }
    tx.commit().await?;
    let series = view_of(&state, actor, room_id, Utc::now()).await?;
    Ok(Json(SeriesWriteResponse { series, sessions: counts }))
}

/// `POST /api/series/{id}/confirm`: a draft becomes confirmed and gets its
/// weeks. A second confirm (or two at once) answers `409
/// series_already_confirmed` and generates nothing more.
pub async fn confirm_series(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Result<Json<SeriesWriteResponse>, CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    let mut tx = state.db.begin().await?;
    let (facts, course, rel) = locked_series(&mut tx, &state, actor, room_id).await?;
    series_right(rel, actor, facts.teacher_id, &course, now)?;
    if facts.series_state.as_deref() != Some(SERIES_DRAFT) {
        return Err(err(StatusCode::CONFLICT, "series_already_confirmed"));
    }
    // AF-024 phase E: a draft copied from last year may carry a place that
    // was disabled since (or is not of her institution): she picks another.
    // Fix pass 2 (finding 8): checked against her institution of now, which
    // the series takes.
    let institution = teacher_institution(&mut tx, facts.teacher_id).await?;
    if facts.in_person() {
        let place = facts.place_id.ok_or(err(StatusCode::BAD_REQUEST, "place_required"))?;
        check_place(&mut tx, place, institution.as_deref()).await?;
    }
    if institution != facts.institution_code {
        sqlx::query("UPDATE rooms SET institution_code = $2 WHERE id = $1")
            .bind(room_id)
            .bind(&institution)
            .execute(&mut *tx)
            .await?;
    }
    let slot = facts.slot.ok_or(CodedError::server())?;
    sqlx::query("UPDATE rooms SET series_state = 'confirmed' WHERE id = $1")
        .bind(room_id)
        .execute(&mut *tx)
        .await?;
    let breaks = courses::breaks(&mut *tx, course.id).await?;
    let before = sync::Before { course: &course, breaks: &breaks, slot };
    let counts = sync::sync_sessions(&mut tx, room_id, &course, &breaks, slot, before, now, true).await?;
    tx.commit().await?;
    let series = view_of(&state, actor, room_id, Utc::now()).await?;
    Ok(Json(SeriesWriteResponse { series, sessions: counts }))
}

/// `DELETE /api/series/{id}`: a series with no students (approved or
/// pending: move them first, AF-019) and no حلقة held yet.
pub async fn delete_series(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Result<StatusCode, CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    let mut tx = state.db.begin().await?;
    let (facts, course, rel) = locked_series(&mut tx, &state, actor, room_id).await?;
    series_right(rel, actor, facts.teacher_id, &course, now)?;
    // Fix pass 1 (finding 8): history is a حلقة that started (its time has
    // come: a حضوري or unstarted online one stays `scheduled`), ran, or has a
    // confirmed or «لم تُعقد» sheet; deleting would erase it (the room
    // cascades to its حلقات and their attendance).
    let (students, held): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM enrollments WHERE room_id = $1 AND status IN ('approved', 'pending')), \
                (SELECT COUNT(*) FROM sessions WHERE room_id = $1 AND (status IN ('in_progress', 'completed') \
                   OR attendance_confirmed_at IS NOT NULL OR not_held_reason IS NOT NULL \
                   OR (scheduled_at <= $2 AND status <> 'cancelled')))",
    )
    .bind(room_id)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;
    if students > 0 {
        return Err(err(StatusCode::CONFLICT, "series_has_students"));
    }
    if held > 0 {
        return Err(err(StatusCode::CONFLICT, "series_has_history"));
    }
    crate::google::sync::enqueue_room_sync(&mut *tx, room_id).await?;
    sqlx::query("DELETE FROM share_links WHERE target_id = $1 AND target_type IN ('halaqah', 'invite')")
        .bind(room_id)
        .execute(&mut *tx)
        .await?;
    // AF-035: its Meet rooms go with it (cascade); closed after the commit.
    let retired = crate::google::meet_space::active_of_room(&mut tx, room_id).await?;
    sqlx::query("DELETE FROM rooms WHERE id = $1").bind(room_id).execute(&mut *tx).await?;
    tx.commit().await?;
    crate::google::meet_space::close_all(&state, &retired).await;
    tracing::info!(actor = %auth.id, room = %room_id, "series deleted");
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct CapacityBody {
    pub max_students: i32,
}

/// The capacity rules without writing (for `PUT /api/rooms/{id}` on a
/// course series): the admin or a supervisor in scope, never the أميرة,
/// never below the approved count.
pub async fn check_capacity(
    db: &sqlx::PgPool,
    rel: RoomRelation,
    actor: Actor,
    facts: &SeriesFacts,
    max_students: i32,
    now: DateTime<Utc>,
) -> Result<(), CodedError> {
    let Some(course) = &facts.course else { return Ok(()) };
    if courses::read_only(course, now) {
        return Err(err(StatusCode::CONFLICT, CODE_COURSE_READ_ONLY));
    }
    capacity_right(rel, actor, facts.teacher_id)?;
    let approved: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM enrollments WHERE room_id = $1 AND status = 'approved'")
            .bind(facts.room_id)
            .fetch_one(db)
            .await?;
    if (max_students as i64) < approved {
        return Err(err(StatusCode::CONFLICT, "capacity_below_count").with("approved_count", approved));
    }
    Ok(())
}

/// Checks and writes a new capacity in `conn` (the room row locked by the
/// caller or here): the admin or a supervisor in scope, never below the
/// approved count. Shared with `PUT /api/rooms/{id}`.
pub async fn set_capacity(
    conn: &mut PgConnection,
    rel: RoomRelation,
    actor: Actor,
    facts: &SeriesFacts,
    max_students: i32,
    now: DateTime<Utc>,
) -> Result<(), CodedError> {
    let Some(course) = &facts.course else {
        return Err(err(StatusCode::BAD_REQUEST, "not_a_series"));
    };
    if courses::read_only(course, now) {
        return Err(err(StatusCode::CONFLICT, CODE_COURSE_READ_ONLY));
    }
    capacity_right(rel, actor, facts.teacher_id)?;
    if !(1..=500).contains(&max_students) {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_value"));
    }
    let approved: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM enrollments WHERE room_id = $1 AND status = 'approved'")
            .bind(facts.room_id)
            .fetch_one(&mut *conn)
            .await?;
    if (max_students as i64) < approved {
        return Err(err(StatusCode::CONFLICT, "capacity_below_count").with("approved_count", approved));
    }
    sqlx::query("UPDATE rooms SET max_students = $2 WHERE id = $1")
        .bind(facts.room_id)
        .bind(max_students)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// `PUT /api/series/{id}/capacity`.
pub async fn update_capacity(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
    Json(b): Json<CapacityBody>,
) -> Result<Json<SeriesView>, CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    let mut tx = state.db.begin().await?;
    let (facts, _course, rel) = locked_series(&mut tx, &state, actor, room_id).await?;
    set_capacity(&mut tx, rel, actor, &facts, b.max_students, now).await?;
    tx.commit().await?;
    Ok(Json(view_of(&state, actor, room_id, Utc::now()).await?))
}

#[derive(Deserialize)]
pub struct PlaceBody {
    pub place_id: Option<Uuid>,
}

#[derive(Serialize)]
pub struct PlaceChangeResponse {
    pub place_id: Option<Uuid>,
    pub place_name: Option<String>,
    /// Students e-mailed.
    pub notified: usize,
    pub changed: bool,
}

/// Checks the place-change right on a حضوري course series.
fn place_right(facts: &SeriesFacts, course: &Course, rel: RoomRelation, actor: Actor, now: DateTime<Utc>) -> Result<(), CodedError> {
    if courses::read_only(course, now) {
        return Err(err(StatusCode::CONFLICT, CODE_COURSE_READ_ONLY));
    }
    rel.check(actor, Permission::SeriesPlaceChange)?;
    if !facts.in_person() {
        return Err(err(StatusCode::BAD_REQUEST, "not_in_person"));
    }
    Ok(())
}

/// `PUT /api/series/{id}/place`: every future حلقة of the series moves to
/// the place; past حلقات keep the place they had. Students are e-mailed once.
pub async fn change_series_place(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
    Json(b): Json<PlaceBody>,
) -> Result<Json<PlaceChangeResponse>, CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    let mut tx = state.db.begin().await?;
    let (facts, course, rel) = locked_series(&mut tx, &state, actor, room_id).await?;
    place_right(&facts, &course, rel, actor, now)?;
    let place = b.place_id.ok_or(err(StatusCode::BAD_REQUEST, "place_required"))?;
    let place_name = check_place(&mut tx, place, facts.institution_code.as_deref()).await?;
    let changed = facts.place_id != Some(place);
    let mut notified = 0;
    if changed {
        // Past حلقات that followed the series keep the old place.
        sqlx::query(
            "UPDATE sessions SET place_id = $2 WHERE room_id = $1 AND place_id IS NULL \
             AND NOT (status = 'scheduled' AND scheduled_at > $3)",
        )
        .bind(room_id)
        .bind(facts.place_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE sessions SET place_id = NULL WHERE room_id = $1 AND status = 'scheduled' AND scheduled_at > $2",
        )
        .bind(room_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE rooms SET place_id = $2 WHERE id = $1")
            .bind(room_id)
            .bind(place)
            .execute(&mut *tx)
            .await?;
        notified = courses::emails::enqueue_place_changed(
            &mut tx,
            &state.config,
            room_id,
            &place_name,
            &courses::emails::PlaceScope::AllFuture,
            now,
        )
        .await?;
        crate::google::sync::enqueue_room_sync(&mut *tx, room_id).await?;
    }
    tx.commit().await?;
    Ok(Json(PlaceChangeResponse { place_id: Some(place), place_name: Some(place_name), notified, changed }))
}

#[derive(sqlx::FromRow)]
struct SessionBrief {
    room_id: Uuid,
    title: Option<String>,
    sequence_no: Option<i32>,
    scheduled_at: DateTime<Utc>,
    status: String,
    place_id: Option<Uuid>,
}

async fn session_brief(db: &sqlx::PgPool, id: Uuid) -> Result<SessionBrief, CodedError> {
    let row: Option<SessionBrief> = sqlx::query_as(
        "SELECT room_id, title, sequence_no, scheduled_at, status::text AS status, place_id FROM sessions WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    row.ok_or_else(|| CodedError::from(StatusCode::NOT_FOUND))
}

/// `PUT /api/sessions/{id}/place {place_id}`: one future حلقة; `null` or the
/// series' own place returns it to the series' place.
pub async fn change_session_place(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(session_id): Path<Uuid>,
    Json(b): Json<PlaceBody>,
) -> Result<Json<PlaceChangeResponse>, CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    let s = session_brief(&state.db, session_id).await?;
    let mut tx = state.db.begin().await?;
    let (facts, course, rel) = locked_series(&mut tx, &state, actor, s.room_id).await?;
    place_right(&facts, &course, rel, actor, now)?;
    if s.status != "scheduled" || s.scheduled_at <= now {
        return Err(err(StatusCode::CONFLICT, "session_past"));
    }
    let target = b.place_id.or(facts.place_id).ok_or(err(StatusCode::BAD_REQUEST, "place_required"))?;
    let place_name = check_place(&mut tx, target, facts.institution_code.as_deref()).await?;
    let stored = if Some(target) == facts.place_id { None } else { Some(target) };
    let before = s.place_id.or(facts.place_id);
    let changed = before != Some(target);
    let mut notified = 0;
    if changed || s.place_id != stored {
        sqlx::query("UPDATE sessions SET place_id = $2 WHERE id = $1")
            .bind(session_id)
            .bind(stored)
            .execute(&mut *tx)
            .await?;
    }
    if changed {
        notified = courses::emails::enqueue_place_changed(
            &mut tx,
            &state.config,
            s.room_id,
            &place_name,
            &courses::emails::PlaceScope::One {
                title: s.title.clone(),
                sequence_no: s.sequence_no,
                scheduled_at: s.scheduled_at,
            },
            now,
        )
        .await?;
        crate::google::sync::enqueue_room_sync(&mut *tx, s.room_id).await?;
    }
    tx.commit().await?;
    Ok(Json(PlaceChangeResponse { place_id: Some(target), place_name: Some(place_name), notified, changed }))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct SeriesSession {
    pub id: Uuid,
    pub sequence_no: Option<i32>,
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: i32,
    pub title: Option<String>,
    pub status: String,
    /// The حلقة's own place (null = the series' place).
    pub place_id: Option<Uuid>,
    /// The place it is held at (its own, else the series').
    pub place_name: Option<String>,
}

#[derive(Serialize)]
pub struct SeriesSessions {
    pub room_id: Uuid,
    pub name: String,
    pub timezone: String,
    pub delivery_mode: String,
    /// The institution whose places a حضوري series may use.
    pub institution_code: Option<String>,
    /// The series' own place (a حلقة without its own place is held there).
    pub place_id: Option<Uuid>,
    pub can_edit_titles: bool,
    pub can_change_place: bool,
    pub sessions: Vec<SeriesSession>,
}

async fn series_sessions(
    state: &AppState,
    actor: Actor,
    room_id: Uuid,
    now: DateTime<Utc>,
) -> Result<SeriesSessions, CodedError> {
    let access = authz::room_relation(&state.db, actor, room_id)
        .await?
        .ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    access.check(Permission::EnrollmentsView)?;
    let facts = courses::series_of_room(&state.db, room_id)
        .await?
        .ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    let (name, timezone): (String, String) = sqlx::query_as("SELECT name, timezone FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_one(&state.db)
        .await?;
    let sessions: Vec<SeriesSession> = sqlx::query_as(
        "SELECT s.id, s.sequence_no, s.scheduled_at, s.duration_minutes, s.title, s.status::text AS status, \
         s.place_id, p.name_ar AS place_name \
         FROM sessions s JOIN rooms r ON r.id = s.room_id \
         LEFT JOIN places p ON p.id = COALESCE(s.place_id, r.place_id) \
         WHERE s.room_id = $1 ORDER BY s.scheduled_at",
    )
    .bind(room_id)
    .fetch_all(&state.db)
    .await?;
    let read_only = facts.course.as_ref().is_some_and(|c| courses::read_only(c, now));
    let rel = authz::teacher_relation(&state.db, actor, facts.teacher_id).await?;
    Ok(SeriesSessions {
        room_id,
        name,
        timezone,
        delivery_mode: facts.delivery_mode.clone(),
        institution_code: facts.institution_code.clone(),
        place_id: facts.place_id,
        can_edit_titles: !read_only && facts.is_course_series() && rel.check(actor, Permission::SessionTitles).is_ok(),
        can_change_place: !read_only
            && facts.is_course_series()
            && facts.in_person()
            && rel.check(actor, Permission::SeriesPlaceChange).is_ok(),
        sessions,
    })
}

/// `GET /api/series/{id}/sessions`: every حلقة of the series with its week
/// number, title and place (the «عناوين الحلقات» table).
pub async fn list_series_sessions(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Result<Json<SeriesSessions>, CodedError> {
    no_students(&auth)?;
    Ok(Json(series_sessions(&state, auth.actor(), room_id, Utc::now()).await?))
}

#[derive(Deserialize)]
pub struct TitleItem {
    pub session_id: Uuid,
    pub title: Option<String>,
}

#[derive(Deserialize)]
pub struct TitlesBody {
    pub titles: Vec<TitleItem>,
}

#[derive(Deserialize)]
pub struct TitleBody {
    pub title: Option<String>,
}

fn clean_title(t: Option<&str>) -> Result<Option<String>, CodedError> {
    match t.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(None),
        Some(t) if t.chars().count() <= 200 => {
            crate::text_policy::check(t).map_err(|c| err(StatusCode::BAD_REQUEST, c))?;
            Ok(Some(t.to_string()))
        }
        Some(_) => Err(err(StatusCode::BAD_REQUEST, "invalid_title")),
    }
}

/// The titles right on a room (R6, D7): the أميرة on her own, her supervisor
/// (organising), the admin; refused once the course is read-only.
async fn titles_right(state: &AppState, actor: Actor, room_id: Uuid, now: DateTime<Utc>) -> Result<(), CodedError> {
    let facts = courses::series_of_room(&state.db, room_id)
        .await?
        .ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    let rel = authz::teacher_relation(&state.db, actor, facts.teacher_id).await?;
    rel.check(actor, Permission::SessionTitles)?;
    // Fix pass 1 (finding 12): titles are a course series' (a free room
    // keeps `PUT /api/sessions/{id}` behind `teacher_manage_sessions`).
    if !facts.is_course_series() {
        return Err(err(StatusCode::BAD_REQUEST, "not_a_series"));
    }
    if facts.course.as_ref().is_some_and(|c| courses::read_only(c, now)) {
        return Err(err(StatusCode::CONFLICT, CODE_COURSE_READ_ONLY));
    }
    Ok(())
}

/// `PUT /api/series/{id}/titles`: several titles at once; an empty title
/// returns the حلقة to «الحلقة N».
pub async fn update_titles(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
    Json(b): Json<TitlesBody>,
) -> Result<Json<SeriesSessions>, CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    titles_right(&state, actor, room_id, now).await?;
    if b.titles.len() > 200 {
        return Err(err(StatusCode::BAD_REQUEST, "too_many_titles"));
    }
    let mut tx = state.db.begin().await?;
    for item in &b.titles {
        let title = clean_title(item.title.as_deref())?;
        let n = sqlx::query("UPDATE sessions SET title = $3 WHERE id = $1 AND room_id = $2")
            .bind(item.session_id)
            .bind(room_id)
            .bind(title)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if n == 0 {
            return Err(err(StatusCode::BAD_REQUEST, "session_not_in_series"));
        }
    }
    crate::google::sync::enqueue_room_sync(&mut *tx, room_id).await?;
    tx.commit().await?;
    Ok(Json(series_sessions(&state, actor, room_id, Utc::now()).await?))
}

/// `PUT /api/sessions/{id}/title`.
pub async fn update_session_title(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(session_id): Path<Uuid>,
    Json(b): Json<TitleBody>,
) -> Result<Json<SeriesSession>, CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let s = session_brief(&state.db, session_id).await?;
    titles_right(&state, actor, s.room_id, Utc::now()).await?;
    let title = clean_title(b.title.as_deref())?;
    let mut tx = state.db.begin().await?;
    sqlx::query("UPDATE sessions SET title = $2 WHERE id = $1")
        .bind(session_id)
        .bind(title)
        .execute(&mut *tx)
        .await?;
    crate::google::sync::enqueue_room_sync(&mut *tx, s.room_id).await?;
    tx.commit().await?;
    let row: SeriesSession = sqlx::query_as(
        "SELECT s.id, s.sequence_no, s.scheduled_at, s.duration_minutes, s.title, s.status::text AS status, \
         s.place_id, p.name_ar AS place_name \
         FROM sessions s JOIN rooms r ON r.id = s.room_id \
         LEFT JOIN places p ON p.id = COALESCE(s.place_id, r.place_id) WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(row))
}
