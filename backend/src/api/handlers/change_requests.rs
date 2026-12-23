// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase E: change requests (study R8, D9-D11, owner question 5).
//!
//! - `POST /api/sessions/{id}/change-requests {kind: time|cancel,
//!   proposed_date?, proposed_start_minute?, reason}` → `201`: the أميرة asks
//!   about one future حلقة of her own series (`ChangeRequestCreate`, room
//!   relation `Owner`). The date and time are read in the course zone.
//! - `POST /api/series/{id}/change-requests {proposed_weekday,
//!   proposed_start_minute, reason}` → `201`: the whole series, while
//!   `teacher_change_series_time` is on (`403 permission_disabled` when off).
//! - `POST /api/change-requests/{id}/withdraw`: hers, while pending.
//! - `POST /api/change-requests/{id}/approve {note?}`,
//!   `POST /api/change-requests/{id}/reject {note}`: her مشرفة (in scope),
//!   the admin always; never on one's own request (`403 own_request`),
//!   whatever her role has become since (AF-065: an أميرة raised to مشرفة
//!   المنصة leaves hers to a colleague or the admin).
//! - `GET /api/me/change-requests`: her own, every state.
//! - `GET /api/change-requests?status=pending|decided|all`: the ones the
//!   caller decides (`ChangeRequestDecide`).
//! - `GET /api/change-requests/{id}/preview` (fix pass 2, finding 5): what an
//!   approval would do now (what moves, what stays and why, or the refusal),
//!   for the deciders.
//!
//! Refusals (`{error, code}`): `session_started`, `session_cancelled`,
//! `request_pending` (one pending per حلقة / per series), `request_not_pending`,
//! `course_read_only` (approving only: withdraw and reject change nothing, fix
//! pass 2 finding 7), `series_not_confirmed`, `switch_off` (approving a series
//! request while `teacher_change_series_time` is off, fix pass 2 finding 4)
//! (409); `proposed_in_past`, `proposed_outside_period`, `proposed_in_break`,
//! `proposed_same_time`, `proposed_outside_week` (a one-time move leaves its
//! course week), `proposed_collides` (it meets another حلقة of the series)
//! (400 when asking, 409 when the proposal went stale before the decision);
//! `reason_required`, `reason_too_long`, `note_required`, `note_too_long`,
//! `invalid_text`, `proposed_time_required`, `invalid_kind`, `invalid_slot`,
//! `series_cancel_not_allowed`, `not_a_series` (400); `too_many_requests`
//! (429, more than ten asked in one Asia/Muscat day, fix pass 2 finding 9).
//!
//! Fix pass 2 (finding 4): with `supervisor_manage` off a مشرفة no longer
//! decides (`permission_disabled`); her أميرات' requests go to the admins and
//! her list shows them read-only.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgConnection, QueryBuilder};
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::audit;
use crate::authz::{self, Actor, Denial, Permission, Role, RoleSettings, RoomRelation};
use crate::courses::requests::{
    self as rq, Described, StudentNotice, KIND_CANCEL, KIND_TIME, SCOPE_ONE, SCOPE_SERIES, STATUS_APPROVED,
    STATUS_PENDING, STATUS_REJECTED,
};
use crate::courses::schedule::Slot;
use crate::courses::teaching;
use crate::courses::{self, Course, SeriesFacts, CODE_COURSE_READ_ONLY, SERIES_CONFIRMED};
use crate::in_app;
use crate::notifications::course_jobs::{notice_target, NoticeTarget};

const REQUEST_SELECT: &str = "SELECT q.id, q.room_id, r.name AS room_name, r.teacher_id, t.name AS teacher_name, \
     r.timezone, r.course_id, c.name_ar AS course_name, q.session_id, s.sequence_no, s.title AS session_title, \
     s.scheduled_at AS session_at, s.status::text AS session_status, q.scope, q.kind, q.proposed_date, \
     q.proposed_weekday, q.proposed_start_minute, q.proposed_at, q.original_at, q.original_weekday, \
     q.original_start_minute, q.reason, q.status, q.requested_by, q.decided_by, d.name AS decided_by_name, \
     q.decided_at, q.decision_note, q.applied_count, q.created_at, ts.supervisor_id, sv.name AS supervisor_name, \
     (t.role::text = 'supervisor') AS teacher_is_supervisor, c.timezone AS course_tz, \
     c.teaching_ends_on AS course_ends_on, (c.archived_at IS NOT NULL) AS course_archived \
     FROM session_change_requests q JOIN rooms r ON r.id = q.room_id JOIN users t ON t.id = r.teacher_id \
     JOIN courses c ON c.id = r.course_id \
     LEFT JOIN sessions s ON s.id = q.session_id LEFT JOIN users d ON d.id = q.decided_by \
     LEFT JOIN teacher_supervision ts ON ts.teacher_id = r.teacher_id LEFT JOIN users sv ON sv.id = ts.supervisor_id \
     WHERE TRUE";

fn err(status: StatusCode, code: &'static str) -> CodedError {
    CodedError::new(status, code)
}

fn no_students(auth: &AuthenticatedUser) -> Result<(), CodedError> {
    match auth.role {
        Role::Student => Err(CodedError::from(StatusCode::FORBIDDEN)),
        Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Teacher => Ok(()),
    }
}

/// Her own request: she asked for it, or it is on a series she teaches.
fn is_own(actor: Actor, teacher_id: Uuid, requested_by: Option<Uuid>) -> bool {
    teacher_id == actor.id || requested_by == Some(actor.id)
}

/// Who decides a request on a series, by the actor's relation to its أميرة:
/// her مشرفة and the admin; never the one who asked (her own series, also a
/// مشرفة who teaches: that goes to the admin, as D33 does). `own`
/// ([`is_own`]) comes before the relation: a مشرفة المنصة is `Admin` to her
/// own series too (AF-065).
fn decide_right(rel: RoomRelation, actor: Actor, own: bool) -> Result<(), CodedError> {
    if own {
        return Err(err(StatusCode::FORBIDDEN, "own_request"));
    }
    match rel {
        RoomRelation::Admin | RoomRelation::Supervisor => Ok(rel.check(actor, Permission::ChangeRequestDecide)?),
        RoomRelation::Owner => Err(err(StatusCode::FORBIDDEN, "own_request")),
        RoomRelation::Student(_) | RoomRelation::PublicVisitor => Err(CodedError::from(StatusCode::FORBIDDEN)),
        RoomRelation::None => Err(authz::hidden_or_forbidden(actor.role).into()),
    }
}

#[derive(Serialize, sqlx::FromRow, Clone)]
pub struct RequestRow {
    pub id: Uuid,
    pub room_id: Uuid,
    pub room_name: String,
    pub teacher_id: Uuid,
    pub teacher_name: String,
    pub timezone: String,
    pub course_id: Option<Uuid>,
    /// AF-046: the Arabic name of the مقرر.
    pub course_name: String,
    pub session_id: Option<Uuid>,
    pub sequence_no: Option<i32>,
    pub session_title: Option<String>,
    pub session_at: Option<DateTime<Utc>>,
    pub session_status: Option<String>,
    pub scope: String,
    pub kind: String,
    pub proposed_date: Option<NaiveDate>,
    pub proposed_weekday: Option<i16>,
    pub proposed_start_minute: Option<i16>,
    pub proposed_at: Option<DateTime<Utc>>,
    pub original_at: Option<DateTime<Utc>>,
    pub original_weekday: Option<i16>,
    pub original_start_minute: Option<i16>,
    pub reason: String,
    pub status: String,
    pub requested_by: Option<Uuid>,
    pub decided_by: Option<Uuid>,
    pub decided_by_name: Option<String>,
    pub decided_at: Option<DateTime<Utc>>,
    pub decision_note: Option<String>,
    pub applied_count: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub supervisor_id: Option<Uuid>,
    pub supervisor_name: Option<String>,
    #[serde(skip)]
    pub teacher_is_supervisor: bool,
    #[serde(skip)]
    pub course_tz: String,
    #[serde(skip)]
    pub course_ends_on: NaiveDate,
    #[serde(skip)]
    pub course_archived: bool,
}

impl RequestRow {
    fn own(&self, actor: Actor) -> bool {
        is_own(actor, self.teacher_id, self.requested_by)
    }

    /// The مقرر is finished or archived (fix pass 2, finding 7).
    fn read_only(&self, now: DateTime<Utc>) -> bool {
        self.course_archived
            || now >= courses::teaching_end_instant(crate::timezone::parse_tz(&self.course_tz), self.course_ends_on)
    }
}

#[derive(Serialize)]
pub struct RequestView {
    #[serde(flatten)]
    pub request: RequestRow,
    /// Who decides: `supervisor` (her مشرفة) or `admins`.
    pub decider: &'static str,
    /// Approve or reject (pending, and the caller decides it).
    pub can_decide: bool,
    /// Fix pass 2 (findings 4, 7): approving is possible now (not on a
    /// read-only مقرر, not a series request while its switch is off);
    /// rejecting needs only `can_decide`.
    pub can_approve: bool,
    pub can_withdraw: bool,
}

/// The switches a request's view and its routing read, once per call.
#[derive(Clone, Copy)]
struct Switches {
    supervisor_manage: bool,
    series_time: bool,
}

impl Switches {
    async fn load<'e, E: sqlx::PgExecutor<'e>>(db: E) -> Result<Switches, sqlx::Error> {
        let s = RoleSettings::load(db).await?;
        Ok(Switches { supervisor_manage: s.supervisor_manage, series_time: s.teacher_change_series_time })
    }
}

/// Who decides a request of this أميرة: her مشرفة, or the admins when she
/// has none, is a مشرفة herself, or (fix pass 2, finding 4) while
/// `supervisor_manage` is off.
fn decider_target(teacher_is_supervisor: bool, supervisor: Option<Uuid>, supervisor_manage: bool) -> NoticeTarget {
    match notice_target(teacher_is_supervisor, supervisor) {
        NoticeTarget::Supervisor(id) if supervisor_manage => NoticeTarget::Supervisor(id),
        NoticeTarget::Supervisor(_) | NoticeTarget::Admins => NoticeTarget::Admins,
    }
}

fn decider_of(row: &RequestRow, switches: Switches) -> &'static str {
    match decider_target(row.teacher_is_supervisor, row.supervisor_id, switches.supervisor_manage) {
        NoticeTarget::Supervisor(_) => "supervisor",
        NoticeTarget::Admins => "admins",
    }
}

fn view(row: RequestRow, rel: RoomRelation, actor: Actor, switches: Switches, now: DateTime<Utc>) -> RequestView {
    let pending = row.status == STATUS_PENDING;
    let can_decide = pending && decide_right(rel, actor, row.own(actor)).is_ok();
    let can_approve =
        can_decide && !row.read_only(now) && (row.scope != SCOPE_SERIES || switches.series_time);
    RequestView {
        decider: decider_of(&row, switches),
        can_decide,
        can_approve,
        // As `withdraw` checks it (an أميرة raised to مشرفة المنصة no longer
        // asks or withdraws).
        can_withdraw: pending
            && rel == RoomRelation::Owner
            && rel.check(actor, Permission::ChangeRequestCreate).is_ok(),
        request: row,
    }
}

async fn fetch_row(db: &sqlx::PgPool, id: Uuid) -> Result<Option<RequestRow>, sqlx::Error> {
    sqlx::query_as(&format!("{REQUEST_SELECT} AND q.id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await
}

async fn view_of(state: &AppState, actor: Actor, id: Uuid) -> Result<RequestView, CodedError> {
    let row = fetch_row(&state.db, id).await?.ok_or(CodedError::server())?;
    let rel = authz::teacher_relation(&state.db, actor, row.teacher_id).await?;
    let switches = Switches::load(&state.db).await?;
    Ok(view(row, rel, actor, switches, Utc::now()))
}

/// The series of a room, locked, with its course and the actor's relation;
/// outside the actor's scope: 404 for a supervisor, 403 otherwise.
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
    if rel == RoomRelation::None {
        return Err(authz::hidden_or_forbidden(actor.role).into());
    }
    let Some(course) = facts.course.clone() else {
        return Err(err(StatusCode::BAD_REQUEST, "not_a_series"));
    };
    Ok((facts, course, rel))
}

fn text_code(code: &'static str, too_long: &'static str) -> &'static str {
    if code == "text_too_long" {
        too_long
    } else {
        code
    }
}

/// The أميرة's right to ask on this series: hers, a confirmed series of a
/// course that is not read-only.
fn ask_right(facts: &SeriesFacts, course: &Course, rel: RoomRelation, actor: Actor, now: DateTime<Utc>) -> Result<(), CodedError> {
    rel.check(actor, Permission::ChangeRequestCreate)?;
    if courses::read_only(course, now) {
        return Err(err(StatusCode::CONFLICT, CODE_COURSE_READ_ONLY));
    }
    if facts.series_state.as_deref() != Some(SERIES_CONFIRMED) {
        return Err(err(StatusCode::CONFLICT, "series_not_confirmed"));
    }
    Ok(())
}

/// Who is told of a new request: her مشرفة, or every admin when she has
/// none or is a مشرفة herself (as the attendance notice, D33), or (fix pass
/// 2, finding 4) while `supervisor_manage` is off.
async fn deciders(conn: &mut PgConnection, teacher_id: Uuid) -> Result<Vec<Uuid>, sqlx::Error> {
    let (is_supervisor, supervisor): (bool, Option<Uuid>) = sqlx::query_as(
        "SELECT (u.role::text = 'supervisor'), ts.supervisor_id FROM users u \
         LEFT JOIN teacher_supervision ts ON ts.teacher_id = u.id WHERE u.id = $1",
    )
    .bind(teacher_id)
    .fetch_one(&mut *conn)
    .await?;
    let switches = Switches::load(&mut *conn).await?;
    match decider_target(is_supervisor, supervisor, switches.supervisor_manage) {
        NoticeTarget::Supervisor(id) => Ok(vec![id]),
        // AF-031 (P11): super admins and platform staff.
        NoticeTarget::Admins => {
            sqlx::query_scalar(&format!(
                "SELECT id FROM users WHERE role IN {} ORDER BY created_at",
                authz::ADMIN_ROLES_SQL
            ))
            .fetch_all(&mut *conn)
            .await
        }
    }
}

/// What the deciders' entry of a new request says.
#[derive(sqlx::FromRow)]
struct NewRequestFacts {
    room_id: Uuid,
    teacher_id: Uuid,
    room_name: String,
    room_tz: String,
    teacher_name: String,
    session_id: Option<Uuid>,
    sequence_no: Option<i32>,
    title: Option<String>,
    scope: String,
    kind: String,
    original_at: Option<DateTime<Utc>>,
    proposed_at: Option<DateTime<Utc>>,
    proposed_weekday: Option<i16>,
    proposed_start_minute: Option<i16>,
}

/// One in-app entry per decider for a new request.
async fn tell_deciders(conn: &mut PgConnection, request_id: Uuid, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
    let f: NewRequestFacts = sqlx::query_as(
        "SELECT q.room_id, r.teacher_id, r.name AS room_name, r.timezone AS room_tz, t.name AS teacher_name, \
         q.session_id, s.sequence_no, s.title, q.scope, q.kind, q.original_at, q.proposed_at, \
         q.proposed_weekday, q.proposed_start_minute FROM session_change_requests q \
         JOIN rooms r ON r.id = q.room_id JOIN users t ON t.id = r.teacher_id \
         LEFT JOIN sessions s ON s.id = q.session_id WHERE q.id = $1",
    )
    .bind(request_id)
    .fetch_one(&mut *conn)
    .await?;
    let d = Described {
        scope: &f.scope,
        kind: &f.kind,
        room_name: &f.room_name,
        room_tz: &f.room_tz,
        title: f.title.as_deref(),
        sequence_no: f.sequence_no,
        original_at: f.original_at,
        proposed_at: f.proposed_at,
        proposed_weekday: f.proposed_weekday,
        proposed_start_minute: f.proposed_start_minute,
    };
    let payload = rq::payload(request_id, &d, f.room_id, f.session_id, &f.teacher_name, STATUS_PENDING);
    let teacher_id = f.teacher_id;
    let key = rq::new_entry_key(request_id);
    for user in deciders(conn, teacher_id).await? {
        in_app::notify(conn, user, in_app::KIND_CHANGE_REQUEST, payload.clone(), Some(&key), now).await?;
    }
    Ok(())
}

/// A pending request already there: `409 request_pending` with its id.
fn pending_refusal(id: Uuid) -> CodedError {
    err(StatusCode::CONFLICT, "request_pending").with("request_id", id.to_string())
}

/// Fix pass 2 (finding 9): at most [`rq::DAILY_REQUESTS`] asked by one user
/// per Asia/Muscat day (withdrawn ones count). Takes the asker's lock, so two
/// asks at once on two series count right.
async fn check_daily_limit(conn: &mut PgConnection, user_id: Uuid, now: DateTime<Utc>) -> Result<(), CodedError> {
    rq::lock_asker(conn, user_id).await?;
    if rq::asked_today(conn, user_id, now).await? >= rq::DAILY_REQUESTS {
        return Err(err(StatusCode::TOO_MANY_REQUESTS, "too_many_requests"));
    }
    Ok(())
}

/// A unique violation on one of the "one pending" indexes (two requests at
/// once) becomes `request_pending`, never a 500.
fn map_insert(e: sqlx::Error) -> CodedError {
    if let sqlx::Error::Database(db) = &e {
        if db.code().as_deref() == Some("23505") {
            return err(StatusCode::CONFLICT, "request_pending");
        }
    }
    CodedError::from(e)
}

#[derive(Deserialize)]
pub struct OneBody {
    pub kind: Option<String>,
    pub proposed_date: Option<NaiveDate>,
    pub proposed_start_minute: Option<i16>,
    pub reason: Option<String>,
}

/// `POST /api/sessions/{id}/change-requests`.
pub async fn create_for_session(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(session_id): Path<Uuid>,
    Json(b): Json<OneBody>,
) -> Result<(StatusCode, Json<RequestView>), CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    let room_id: Uuid = sqlx::query_scalar("SELECT room_id FROM sessions WHERE id = $1")
        .bind(session_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    let mut tx = state.db.begin().await?;
    let (facts, course, rel) = locked_series(&mut tx, &state, actor, room_id).await?;
    ask_right(&facts, &course, rel, actor, now)?;
    let (status, scheduled_at, duration): (String, DateTime<Utc>, i32) =
        sqlx::query_as("SELECT status::text, scheduled_at, duration_minutes FROM sessions WHERE id = $1 FOR UPDATE")
            .bind(session_id)
            .fetch_one(&mut *tx)
            .await?;
    rq::session_open_to_request(&status, scheduled_at, now).map_err(|c| err(StatusCode::CONFLICT, c))?;
    let kind = match b.kind.as_deref().map(str::trim) {
        Some(KIND_TIME) => KIND_TIME,
        Some(KIND_CANCEL) => KIND_CANCEL,
        _ => return Err(err(StatusCode::BAD_REQUEST, "invalid_kind")),
    };
    let reason = rq::clean_text(b.reason.as_deref(), "reason_required")
        .map_err(|c| err(StatusCode::BAD_REQUEST, text_code(c, "reason_too_long")))?;
    let (date, minute, proposed_at) = if kind == KIND_TIME {
        let (Some(date), Some(minute)) = (b.proposed_date, b.proposed_start_minute) else {
            return Err(err(StatusCode::BAD_REQUEST, "proposed_time_required"));
        };
        let breaks = courses::breaks(&mut *tx, course.id).await?;
        let at = rq::one_time_target(&course, &breaks, date, minute, scheduled_at, now)
            .map_err(|c| err(StatusCode::BAD_REQUEST, c))?;
        // Fix pass 2 (finding 2): not onto another حلقة of the series.
        if rq::collides(&mut tx, room_id, at, duration, session_id).await? {
            return Err(err(StatusCode::BAD_REQUEST, rq::CODE_COLLIDES));
        }
        (Some(date), Some(minute), Some(at))
    } else {
        (None, None, None)
    };
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM session_change_requests WHERE session_id = $1 AND status = 'pending'",
    )
    .bind(session_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = existing {
        return Err(pending_refusal(id));
    }
    check_daily_limit(&mut tx, auth.id, now).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO session_change_requests (room_id, session_id, scope, kind, proposed_date, proposed_start_minute, \
         proposed_at, original_at, reason, requested_by, created_at, updated_at) \
         VALUES ($1, $2, 'one', $3, $4, $5, $6, $7, $8, $9, $10, $10) RETURNING id",
    )
    .bind(room_id)
    .bind(session_id)
    .bind(kind)
    .bind(date)
    .bind(minute)
    .bind(proposed_at)
    .bind(scheduled_at)
    .bind(&reason)
    .bind(auth.id)
    .bind(now)
    .fetch_one(&mut *tx)
    .await
    .map_err(map_insert)?;
    tell_deciders(&mut tx, id, now).await?;
    tx.commit().await?;
    tracing::info!(actor = %auth.id, request = %id, session = %session_id, kind, "change request");
    Ok((StatusCode::CREATED, Json(view_of(&state, actor, id).await?)))
}

#[derive(Deserialize)]
pub struct SeriesBody {
    pub kind: Option<String>,
    pub proposed_weekday: Option<i16>,
    pub proposed_start_minute: Option<i16>,
    pub reason: Option<String>,
}

/// `POST /api/series/{id}/change-requests`.
pub async fn create_for_series(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
    Json(b): Json<SeriesBody>,
) -> Result<(StatusCode, Json<RequestView>), CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    if b.kind.as_deref().map(str::trim).is_some_and(|k| k != KIND_TIME) {
        return Err(err(StatusCode::BAD_REQUEST, "series_cancel_not_allowed"));
    }
    let mut tx = state.db.begin().await?;
    let (facts, course, rel) = locked_series(&mut tx, &state, actor, room_id).await?;
    ask_right(&facts, &course, rel, actor, now)?;
    rel.check(actor, Permission::ChangeRequestSeries)?;
    let reason = rq::clean_text(b.reason.as_deref(), "reason_required")
        .map_err(|c| err(StatusCode::BAD_REQUEST, text_code(c, "reason_too_long")))?;
    let (Some(weekday), Some(minute)) = (b.proposed_weekday, b.proposed_start_minute) else {
        return Err(err(StatusCode::BAD_REQUEST, "proposed_time_required"));
    };
    let old = facts.slot.ok_or(CodedError::server())?;
    let new_slot = Slot { weekday, start_minute: minute, duration_minutes: old.duration_minutes };
    if !new_slot.is_valid() {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_slot"));
    }
    if new_slot == old {
        return Err(err(StatusCode::BAD_REQUEST, rq::CODE_SAME_TIME));
    }
    // AF-046 (1.4): not into an hour another confirmed series of hers holds
    // (checked again, under her lock, when it is approved).
    teaching::check_hour(&mut tx, facts.teacher_id, &course, new_slot, Some(room_id)).await?;
    let plan = rq::plan_series_move(&mut tx, room_id, &course, new_slot, now).await?;
    if plan.moves.is_empty() {
        return Err(err(StatusCode::BAD_REQUEST, rq::CODE_OUTSIDE_PERIOD));
    }
    // Fix pass 2 (finding 3): never two حلقات on one time.
    if plan.collides {
        return Err(err(StatusCode::BAD_REQUEST, rq::CODE_COLLIDES));
    }
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM session_change_requests WHERE room_id = $1 AND scope = 'series' AND status = 'pending'",
    )
    .bind(room_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = existing {
        return Err(pending_refusal(id));
    }
    check_daily_limit(&mut tx, auth.id, now).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO session_change_requests (room_id, scope, kind, proposed_weekday, proposed_start_minute, \
         original_weekday, original_start_minute, reason, requested_by, created_at, updated_at) \
         VALUES ($1, 'series', 'time', $2, $3, $4, $5, $6, $7, $8, $8) RETURNING id",
    )
    .bind(room_id)
    .bind(weekday)
    .bind(minute)
    .bind(old.weekday)
    .bind(old.start_minute)
    .bind(&reason)
    .bind(auth.id)
    .bind(now)
    .fetch_one(&mut *tx)
    .await
    .map_err(map_insert)?;
    tell_deciders(&mut tx, id, now).await?;
    tx.commit().await?;
    tracing::info!(actor = %auth.id, request = %id, room = %room_id, "series change request");
    Ok((StatusCode::CREATED, Json(view_of(&state, actor, id).await?)))
}

/// The room of a request (unlocked; the caller locks the room first, then the
/// request, the same order as creating one).
async fn request_room(db: &sqlx::PgPool, id: Uuid) -> Result<Uuid, CodedError> {
    sqlx::query_scalar("SELECT room_id FROM session_change_requests WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(CodedError::from(StatusCode::NOT_FOUND))
}

/// The series of a request the actor is about to decide (its room locked),
/// or the refusal: her own first, then by her relation to its أميرة.
async fn locked_to_decide(
    conn: &mut PgConnection,
    state: &AppState,
    actor: Actor,
    id: Uuid,
) -> Result<(SeriesFacts, Course), CodedError> {
    let (room_id, requested_by): (Uuid, Option<Uuid>) =
        sqlx::query_as("SELECT room_id, requested_by FROM session_change_requests WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?
            .ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    if requested_by == Some(actor.id) {
        return Err(err(StatusCode::FORBIDDEN, "own_request"));
    }
    let (facts, course, rel) = locked_series(conn, state, actor, room_id).await?;
    decide_right(rel, actor, is_own(actor, facts.teacher_id, requested_by))?;
    Ok((facts, course))
}

#[derive(sqlx::FromRow)]
struct Locked {
    session_id: Option<Uuid>,
    scope: String,
    kind: String,
    status: String,
    proposed_date: Option<NaiveDate>,
    proposed_weekday: Option<i16>,
    proposed_start_minute: Option<i16>,
    proposed_at: Option<DateTime<Utc>>,
    original_at: Option<DateTime<Utc>>,
}

async fn lock_request(conn: &mut PgConnection, id: Uuid) -> Result<Locked, CodedError> {
    sqlx::query_as(
        "SELECT session_id, scope, kind, status, proposed_date, proposed_weekday, proposed_start_minute, proposed_at, \
         original_at FROM session_change_requests WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(CodedError::from(StatusCode::NOT_FOUND))
}

fn not_pending(status: &str) -> CodedError {
    err(StatusCode::CONFLICT, "request_not_pending").with("status", status.to_string())
}

/// `POST /api/change-requests/{id}/withdraw`.
pub async fn withdraw(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<RequestView>, CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    let room_id = request_room(&state.db, id).await?;
    let mut tx = state.db.begin().await?;
    let (_facts, _course, rel) = locked_series(&mut tx, &state, actor, room_id).await?;
    if rel != RoomRelation::Owner {
        return Err(CodedError::from(StatusCode::FORBIDDEN));
    }
    rel.check(actor, Permission::ChangeRequestCreate)?;
    let q = lock_request(&mut tx, id).await?;
    if q.status != STATUS_PENDING {
        return Err(not_pending(&q.status));
    }
    // Fix pass 2 (finding 7): withdrawing changes nothing in the timetable,
    // so it stays possible on a read-only مقرر.
    sqlx::query("UPDATE session_change_requests SET status = 'withdrawn', updated_at = $2 WHERE id = $1")
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    rq::close_new_entries(&mut tx, id, now).await?;
    tx.commit().await?;
    Ok(Json(view_of(&state, actor, id).await?))
}

#[derive(Deserialize, Default)]
pub struct DecideBody {
    #[serde(default)]
    pub note: Option<String>,
}

/// `POST /api/change-requests/{id}/approve`.
pub async fn approve(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    body: Option<Json<DecideBody>>,
) -> Result<Json<RequestView>, CodedError> {
    let b = body.map(|Json(b)| b).unwrap_or_default();
    decide(&state, &auth, id, true, b.note.as_deref()).await
}

/// `POST /api/change-requests/{id}/reject`.
pub async fn reject(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    body: Option<Json<DecideBody>>,
) -> Result<Json<RequestView>, CodedError> {
    let b = body.map(|Json(b)| b).unwrap_or_default();
    decide(&state, &auth, id, false, b.note.as_deref()).await
}

/// What an approval did, for the audit row.
struct Applied {
    count: i32,
    from: serde_json::Value,
    to: serde_json::Value,
    /// The حلقة's new instant (one حلقة moved).
    new_at: Option<DateTime<Utc>>,
}

async fn decide(
    state: &AppState,
    auth: &AuthenticatedUser,
    id: Uuid,
    approved: bool,
    note: Option<&str>,
) -> Result<Json<RequestView>, CodedError> {
    no_students(auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    let note = if approved {
        match note.map(str::trim).filter(|n| !n.is_empty()) {
            None => None,
            Some(n) => Some(
                rq::clean_text(Some(n), "note_required")
                    .map_err(|c| err(StatusCode::BAD_REQUEST, text_code(c, "note_too_long")))?,
            ),
        }
    } else {
        Some(
            rq::clean_text(note, "note_required")
                .map_err(|c| err(StatusCode::BAD_REQUEST, text_code(c, "note_too_long")))?,
        )
    };
    let mut tx = state.db.begin().await?;
    let (facts, course) = locked_to_decide(&mut tx, state, actor, id).await?;
    let room_id = facts.room_id;
    let q = lock_request(&mut tx, id).await?;
    if q.status != STATUS_PENDING {
        return Err(not_pending(&q.status));
    }
    if approved {
        approval_open(&mut tx, &course, &q, now).await?;
    }
    let (room_name, room_tz, teacher_name): (String, String, String) = sqlx::query_as(
        "SELECT r.name, r.timezone, u.name FROM rooms r JOIN users u ON u.id = r.teacher_id WHERE r.id = $1",
    )
    .bind(room_id)
    .fetch_one(&mut *tx)
    .await?;
    let (title, sequence_no): (Option<String>, Option<i32>) = match q.session_id {
        Some(sid) => sqlx::query_as("SELECT title, sequence_no FROM sessions WHERE id = $1")
            .bind(sid)
            .fetch_one(&mut *tx)
            .await?,
        None => (None, None),
    };
    let mut proposed_at = q.proposed_at;
    let applied = if approved {
        let a = apply(&mut tx, state, &facts, &course, &q, id, now).await?;
        if a.new_at.is_some() {
            proposed_at = a.new_at;
        }
        Some(a)
    } else {
        None
    };
    sqlx::query(
        "UPDATE session_change_requests SET status = $2, decided_by = $3, decided_at = $4, decision_note = $5, \
         applied_count = $6, proposed_at = COALESCE($7, proposed_at), updated_at = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(if approved { STATUS_APPROVED } else { STATUS_REJECTED })
    .bind(auth.id)
    .bind(now)
    .bind(note.as_deref())
    .bind(applied.as_ref().map(|a| a.count))
    .bind(proposed_at)
    .execute(&mut *tx)
    .await?;
    let d = Described {
        scope: &q.scope,
        kind: &q.kind,
        room_name: &room_name,
        room_tz: &room_tz,
        title: title.as_deref(),
        sequence_no,
        original_at: q.original_at,
        proposed_at,
        proposed_weekday: q.proposed_weekday,
        proposed_start_minute: q.proposed_start_minute,
    };
    let label = match q.session_id {
        Some(_) => format!("{room_name} — {}", rq::describe(&d, "ar", None)),
        None => room_name.clone(),
    };
    let target = match q.session_id {
        Some(sid) => audit::Target::session(sid, &label),
        None => audit::Target::room(room_id, &label),
    };
    let details = match &applied {
        Some(a) => json!({ "request_id": id, "scope": q.scope, "kind": q.kind, "from": a.from, "to": a.to,
                           "applied_count": a.count, "note": note }),
        None => json!({ "request_id": id, "scope": q.scope, "kind": q.kind, "note": note }),
    };
    audit::record(
        &mut tx,
        audit::Who::from(auth),
        if approved { audit::Action::ChangeRequestApproved } else { audit::Action::ChangeRequestRejected },
        target,
        details,
        None,
    )
    .await?;
    rq::close_new_entries(&mut tx, id, now).await?;
    let status = if approved { STATUS_APPROVED } else { STATUS_REJECTED };
    let mut payload = rq::payload(id, &d, room_id, q.session_id, &teacher_name, status);
    payload["note"] = json!(note);
    in_app::notify(
        &mut tx,
        facts.teacher_id,
        in_app::KIND_CHANGE_REQUEST_DECIDED,
        payload,
        Some(&rq::decided_entry_key(id)),
        now,
    )
    .await?;
    rq::email_teacher_decided(&mut tx, &state.config, facts.teacher_id, &d, approved, note.as_deref()).await?;
    tx.commit().await?;
    tracing::info!(actor = %auth.id, request = %id, approved, "change request decided");
    Ok(Json(view_of(state, actor, id).await?))
}

/// May a pending request be approved now? Not on a read-only مقرر (reject
/// and withdraw still may: they change nothing, fix pass 2 finding 7), and a
/// series request not while `teacher_change_series_time` is off (fix pass 2,
/// finding 4: R8 "only if the admin enables it" holds at approval too).
async fn approval_open(conn: &mut PgConnection, course: &Course, q: &Locked, now: DateTime<Utc>) -> Result<(), CodedError> {
    if courses::read_only(course, now) {
        return Err(err(StatusCode::CONFLICT, CODE_COURSE_READ_ONLY));
    }
    if q.scope == SCOPE_SERIES && !Switches::load(&mut *conn).await?.series_time {
        return Err(err(StatusCode::CONFLICT, "switch_off"));
    }
    Ok(())
}

/// The approval's writes (the room row is locked): the حلقة moved or
/// cancelled, or the series moved; students e-mailed; Calendar follows. Fix
/// pass 2: the حلقة never lands on another (findings 2, 3), and what a
/// request placed off the weekly pattern is marked (`placed_by_request_id`,
/// finding 1) so the weekly sync leaves it there; a moved or cancelled
/// حلقة drops its queued reminder (finding 6).
#[allow(clippy::too_many_arguments)]
async fn apply(
    conn: &mut PgConnection,
    state: &AppState,
    facts: &SeriesFacts,
    course: &Course,
    q: &Locked,
    request_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Applied, CodedError> {
    let room_id = facts.room_id;
    let conflict = |c: &'static str| err(StatusCode::CONFLICT, c);
    let applied = match (q.scope.as_str(), q.session_id) {
        (SCOPE_ONE, Some(sid)) => {
            let (status, scheduled_at, title, duration): (String, DateTime<Utc>, Option<String>, i32) =
                sqlx::query_as(
                    "SELECT status::text, scheduled_at, title, duration_minutes FROM sessions WHERE id = $1 FOR UPDATE",
                )
                .bind(sid)
                .fetch_one(&mut *conn)
                .await?;
            rq::session_open_to_request(&status, scheduled_at, now).map_err(conflict)?;
            if q.kind == KIND_CANCEL {
                sqlx::query(
                    "UPDATE sessions SET status = 'cancelled'::session_status, placed_by_request_id = $2 WHERE id = $1",
                )
                .bind(sid)
                .bind(request_id)
                .execute(&mut *conn)
                .await?;
                rq::forget_reminders(conn, sid).await?;
                rq::email_students(
                    conn,
                    &state.config,
                    room_id,
                    &StudentNotice::Cancelled { title: title.as_deref(), at: scheduled_at },
                )
                .await?;
                Applied { count: 1, from: json!(scheduled_at), to: json!("cancelled"), new_at: None }
            } else {
                let (Some(date), Some(minute)) = (q.proposed_date, q.proposed_start_minute) else {
                    return Err(CodedError::server());
                };
                let breaks = courses::breaks(&mut *conn, course.id).await?;
                let at = rq::one_time_target(course, &breaks, date, minute, scheduled_at, now).map_err(conflict)?;
                if rq::collides(conn, room_id, at, duration, sid).await? {
                    return Err(conflict(rq::CODE_COLLIDES));
                }
                sqlx::query("UPDATE sessions SET scheduled_at = $2, placed_by_request_id = $3 WHERE id = $1")
                    .bind(sid)
                    .bind(at)
                    .bind(request_id)
                    .execute(&mut *conn)
                    .await?;
                rq::forget_reminders(conn, sid).await?;
                rq::email_students(
                    conn,
                    &state.config,
                    room_id,
                    &StudentNotice::Moved { session_id: sid, title: title.as_deref(), at },
                )
                .await?;
                Applied { count: 1, from: json!(scheduled_at), to: json!(at), new_at: Some(at) }
            }
        }
        (SCOPE_SERIES, None) => {
            let old = facts.slot.ok_or(CodedError::server())?;
            let (Some(weekday), Some(minute)) = (q.proposed_weekday, q.proposed_start_minute) else {
                return Err(CodedError::server());
            };
            let new_slot = Slot { weekday, start_minute: minute, duration_minutes: old.duration_minutes };
            // AF-046 (1.4): the series' new slot keeps her hour, whoever
            // approves (her row locked after the room's, as a slot change).
            teaching::lock_teacher(conn, facts.teacher_id).await?;
            teaching::check_hour(conn, facts.teacher_id, course, new_slot, Some(room_id)).await?;
            let plan = rq::plan_series_move(conn, room_id, course, new_slot, now).await?;
            let Some(first) = plan.moves.first().map(|m| m.to) else {
                return Err(conflict(rq::CODE_OUTSIDE_PERIOD));
            };
            if plan.collides {
                return Err(conflict(rq::CODE_COLLIDES));
            }
            let kept = rq::kept_lines(conn, &plan).await?;
            rq::apply_series_move(conn, room_id, course, old, new_slot, &plan, request_id).await?;
            rq::email_students(
                conn,
                &state.config,
                room_id,
                &StudentNotice::SeriesMoved { weekday, first, kept: &kept },
            )
            .await?;
            Applied {
                count: plan.moves.len() as i32,
                from: json!({ "weekday": old.weekday, "start_minute": old.start_minute }),
                to: json!({ "weekday": weekday, "start_minute": minute }),
                new_at: None,
            }
        }
        _ => return Err(CodedError::server()),
    };
    crate::google::sync::enqueue_room_sync(&mut *conn, room_id).await?;
    Ok(applied)
}

/// One حلقة in a preview.
#[derive(Serialize)]
pub struct PreviewItem {
    pub session_id: Uuid,
    pub sequence_no: Option<i32>,
    pub title: Option<String>,
    /// Where it is now.
    pub at: DateTime<Utc>,
    /// Where it goes (moves only).
    pub to: Option<DateTime<Utc>>,
    /// Why it stays (`past`, `outside_period`, `in_break`, `same_time`,
    /// `placed_by_request`, `collides`; kept ones only).
    pub reason: Option<&'static str>,
}

/// What approving a request would do now (fix pass 2, finding 5).
#[derive(Serialize)]
pub struct Preview {
    pub request_id: Uuid,
    pub scope: String,
    pub kind: String,
    /// The course zone the times are read in.
    pub timezone: String,
    pub moves: Vec<PreviewItem>,
    pub unchanged: Vec<PreviewItem>,
    pub cancels: Vec<PreviewItem>,
    /// The code an approval would be refused with now, if any.
    pub refusal: Option<&'static str>,
}

async fn session_facts(conn: &mut PgConnection, ids: &[Uuid]) -> Result<HashMap<Uuid, (Option<i32>, Option<String>)>, sqlx::Error> {
    let rows: Vec<(Uuid, Option<i32>, Option<String>)> =
        sqlx::query_as("SELECT id, sequence_no, title FROM sessions WHERE id = ANY($1)")
            .bind(ids)
            .fetch_all(&mut *conn)
            .await?;
    Ok(rows.into_iter().map(|(id, n, t)| (id, (n, t))).collect())
}

/// `GET /api/change-requests/{id}/preview`: for those who decide it, what an
/// approval would move, what it would keep where it is and why, or the
/// refusal it would get now. Writes nothing.
pub async fn preview(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Preview>, CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let now = Utc::now();
    let mut tx = state.db.begin().await?;
    let (facts, course) = locked_to_decide(&mut tx, &state, actor, id).await?;
    let room_id = facts.room_id;
    let q = lock_request(&mut tx, id).await?;
    let mut out = Preview {
        request_id: id,
        scope: q.scope.clone(),
        kind: q.kind.clone(),
        timezone: course.timezone.clone(),
        moves: Vec::new(),
        unchanged: Vec::new(),
        cancels: Vec::new(),
        refusal: None,
    };
    if q.status != STATUS_PENDING {
        out.refusal = Some("request_not_pending");
    } else if let Err(e) = approval_open(&mut tx, &course, &q, now).await {
        out.refusal = Some(e.code);
    }
    match (q.scope.as_str(), q.session_id) {
        (SCOPE_SERIES, None) => {
            if let (Some(old), Some(weekday), Some(minute)) = (facts.slot, q.proposed_weekday, q.proposed_start_minute) {
                let new_slot = Slot { weekday, start_minute: minute, duration_minutes: old.duration_minutes };
                let plan = rq::plan_series_move(&mut tx, room_id, &course, new_slot, now).await?;
                let ids: Vec<Uuid> =
                    plan.moves.iter().map(|m| m.id).chain(plan.unchanged.iter().map(|k| k.id)).collect();
                let names = session_facts(&mut tx, &ids).await?;
                let title = |id: &Uuid| names.get(id).and_then(|(_, t)| t.clone());
                let number = |id: &Uuid| names.get(id).and_then(|(n, _)| *n);
                out.moves = plan
                    .moves
                    .iter()
                    .map(|m| PreviewItem {
                        session_id: m.id,
                        sequence_no: m.sequence_no,
                        title: title(&m.id),
                        at: m.from,
                        to: Some(m.to),
                        reason: None,
                    })
                    .collect();
                out.unchanged = plan
                    .unchanged
                    .iter()
                    .map(|k| PreviewItem {
                        session_id: k.id,
                        sequence_no: number(&k.id),
                        title: title(&k.id),
                        at: k.at,
                        to: None,
                        reason: Some(k.reason),
                    })
                    .collect();
                if out.refusal.is_none() {
                    if plan.moves.is_empty() {
                        out.refusal = Some(rq::CODE_OUTSIDE_PERIOD);
                    } else if plan.collides {
                        out.refusal = Some(rq::CODE_COLLIDES);
                    } else if teaching::time_clash(&mut tx, facts.teacher_id, &course, new_slot, Some(room_id))
                        .await?
                        .is_some()
                    {
                        // AF-046 (1.4): another series of hers holds that hour.
                        out.refusal = Some(teaching::CODE_TEACHER_TIME_CLASH);
                    }
                }
            }
        }
        (SCOPE_ONE, Some(sid)) => {
            let (status, at, duration, sequence_no, title): (String, DateTime<Utc>, i32, Option<i32>, Option<String>) =
                sqlx::query_as(
                    "SELECT status::text, scheduled_at, duration_minutes, sequence_no, title FROM sessions WHERE id = $1",
                )
                .bind(sid)
                .fetch_one(&mut *tx)
                .await?;
            let item = |to: Option<DateTime<Utc>>| PreviewItem {
                session_id: sid,
                sequence_no,
                title: title.clone(),
                at,
                to,
                reason: None,
            };
            let target = match rq::session_open_to_request(&status, at, now) {
                Err(code) => Err(code),
                Ok(()) if q.kind == KIND_CANCEL => Ok(None),
                Ok(()) => match (q.proposed_date, q.proposed_start_minute) {
                    (Some(date), Some(minute)) => {
                        let breaks = courses::breaks(&mut *tx, course.id).await?;
                        match rq::one_time_target(&course, &breaks, date, minute, at, now) {
                            Ok(to) if rq::collides(&mut tx, room_id, to, duration, sid).await? => Err(rq::CODE_COLLIDES),
                            other => other.map(Some),
                        }
                    }
                    _ => Err("proposed_time_required"),
                },
            };
            match target {
                Ok(None) => out.cancels.push(item(None)),
                Ok(Some(to)) => out.moves.push(item(Some(to))),
                Err(code) => {
                    out.refusal.get_or_insert(code);
                }
            }
        }
        _ => return Err(CodedError::server()),
    }
    tx.rollback().await?;
    Ok(Json(out))
}

/// `GET /api/me/change-requests`: the أميرة's own requests, newest first.
/// AF-046: `?course_id=` keeps one مقرر.
pub async fn my_requests(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<RequestView>>, CodedError> {
    no_students(&auth)?;
    let actor = auth.actor();
    let rows: Vec<RequestRow> = sqlx::query_as(&format!(
        "{REQUEST_SELECT} AND r.teacher_id = $1 AND ($2::uuid IS NULL OR r.course_id = $2) \
         ORDER BY q.created_at DESC LIMIT 300"
    ))
    .bind(auth.id)
    .bind(q.course_id)
    .fetch_all(&state.db)
    .await?;
    let switches = Switches::load(&state.db).await?;
    let now = Utc::now();
    Ok(Json(rows.into_iter().map(|r| view(r, RoomRelation::Owner, actor, switches, now)).collect()))
}

#[derive(Deserialize, Default)]
pub struct ListQuery {
    pub status: Option<String>,
    /// AF-046: only the requests of one مقرر.
    pub course_id: Option<Uuid>,
}

/// `GET /api/change-requests?status=pending|decided|all`: the requests the
/// caller decides (her أميرات' for a مشرفة, not her own; all for the admin).
pub async fn list_to_decide(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<RequestView>>, CodedError> {
    let actor = auth.actor();
    authz::check(actor, Permission::ChangeRequestDecide)?;
    let mut qb = QueryBuilder::new(REQUEST_SELECT);
    match q.status.as_deref().unwrap_or("pending") {
        "pending" => {
            qb.push(" AND q.status = 'pending'");
        }
        "decided" => {
            qb.push(" AND q.status IN ('approved', 'rejected', 'expired')");
        }
        "all" => {}
        _ => return Err(err(StatusCode::BAD_REQUEST, "invalid_filter")),
    }
    if let Some(course_id) = q.course_id {
        qb.push(" AND r.course_id = ");
        qb.push_bind(course_id);
    }
    qb.push(" AND ");
    authz::push_teacher_in_scope(&mut qb, actor, "r.teacher_id");
    qb.push(" ORDER BY q.created_at DESC LIMIT 300");
    let rows: Vec<RequestRow> = qb.build_query_as().fetch_all(&state.db).await?;
    let switches = Switches::load(&state.db).await?;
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
        // Her own requests go to the admin: not in her list (she has
        // `/api/me/change-requests`). AF-065: one she asked for before she
        // became مشرفة المنصة stays listed, read-only, for another to decide.
        // With `supervisor_manage` off (fix pass 2, finding 4) her أميرات'
        // requests stay listed, read-only (decided by the admins).
        let own = row.own(actor);
        let listed = decide_right(rel, actor, own).is_ok()
            || (own && rel != RoomRelation::Owner)
            || (rel == RoomRelation::Supervisor
                && rel.check(actor, Permission::ChangeRequestDecide) == Err(Denial::Disabled));
        if !listed {
            continue;
        }
        out.push(view(row, rel, actor, switches, now));
    }
    Ok(Json(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authz::RoleSettings;

    fn actor(role: Role) -> Actor {
        Actor { id: Uuid::from_u128(1), role, settings: RoleSettings::DEFAULTS }
    }

    /// Her مشرفة and the admin decide; the one who asked never does, a
    /// مشرفة out of scope gets 404, a teacher 403.
    #[test]
    fn who_decides() {
        assert!(decide_right(RoomRelation::Admin, actor(Role::Admin), false).is_ok());
        assert!(decide_right(RoomRelation::Supervisor, actor(Role::Supervisor), false).is_ok());
        let own = decide_right(RoomRelation::Owner, actor(Role::Supervisor), true).unwrap_err();
        assert_eq!(own.code, "own_request");
        assert_eq!(decide_right(RoomRelation::Owner, actor(Role::Teacher), true).unwrap_err().code, "own_request");
        assert_eq!(decide_right(RoomRelation::None, actor(Role::Supervisor), false).unwrap_err().status, StatusCode::NOT_FOUND);
        assert_eq!(decide_right(RoomRelation::None, actor(Role::Teacher), false).unwrap_err().status, StatusCode::FORBIDDEN);
        // AF-065: her own is refused before any relation (a مشرفة المنصة is
        // `Admin` to her own series), by the teacher or by who asked.
        for role in [Role::PlatformStaff, Role::Admin] {
            assert_eq!(decide_right(RoomRelation::Admin, actor(role), true).unwrap_err().code, "own_request");
        }
        let (me, other) = (actor(Role::PlatformStaff), Uuid::from_u128(2));
        assert!(is_own(me, me.id, None) && is_own(me, other, Some(me.id)));
        assert!(!is_own(me, other, Some(other)) && !is_own(me, other, None));
        // Fix pass 2 (finding 4): behind `supervisor_manage` (the admin is
        // not).
        let mut off = actor(Role::Supervisor);
        off.settings.supervisor_manage = false;
        assert_eq!(decide_right(RoomRelation::Supervisor, off, false).unwrap_err().code, "permission_disabled");
        let mut admin = actor(Role::Admin);
        admin.settings.supervisor_manage = false;
        assert!(decide_right(RoomRelation::Admin, admin, false).is_ok());
    }

    /// Fix pass 2 (finding 4): with `supervisor_manage` off her أميرات'
    /// requests go to the admins.
    #[test]
    fn f04_deciders_follow_the_switch() {
        let s = Some(Uuid::from_u128(7));
        assert!(matches!(decider_target(false, s, true), NoticeTarget::Supervisor(_)));
        assert!(matches!(decider_target(false, s, false), NoticeTarget::Admins));
        assert!(matches!(decider_target(true, s, true), NoticeTarget::Admins));
        assert!(matches!(decider_target(false, None, true), NoticeTarget::Admins));
    }
}
