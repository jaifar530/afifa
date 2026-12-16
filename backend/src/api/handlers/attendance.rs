// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase D: the attendance sheet, the lists of open attendance, the
//! teaching banners and the in-app notifications list (study section 12,
//! owner comment C4; study section 7 decision 5).
//!
//! | Route | Who |
//! |---|---|
//! | `GET /api/sessions/{id}/attendance-sheet` | the أميرة, her مشرفة, the admin |
//! | `PUT /api/sessions/{id}/attendance-sheet` `{rows, confirm}` | the أميرة (D34 window), her مشرفة (switch), the admin |
//! | `POST /api/sessions/{id}/attendance-sheet/not-held` `{reason}` | same |
//! | `GET /api/attendance/open` | `supervision_view`: her أميرات / everyone |
//! | `GET /api/attendance/overview?course_id=` | `supervision_view` |
//! | `GET /api/me/teaching-reminders` | a teaching role: her untitled حلقات and open sheets |
//! | `GET /api/me/notifications`, `…/unread`, `POST …/{id}/read`, `POST …/read-all` | everyone signed in |
//! | `GET /api/sessions/{id}/join-hits` | whoever may see the sheet (AF-030) |

use std::collections::{BTreeMap, HashMap};

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::attendance::{self, rules, CourseRules, Editor, SessionFacts, Status, Write};
use crate::audit;
use crate::authz::{self, Denial, Permission, RoomRelation};
use crate::courses;
use crate::in_app;

type ApiResult<T> = Result<T, CodedError>;

pub(crate) fn denial(d: Denial) -> CodedError {
    match d {
        Denial::Forbidden => CodedError::new(StatusCode::FORBIDDEN, "forbidden"),
        Denial::Disabled => CodedError::new(StatusCode::FORBIDDEN, authz::PERMISSION_DISABLED)
            .with("message", authz::PERMISSION_DISABLED_MESSAGE),
        Denial::Hidden => CodedError::new(StatusCode::NOT_FOUND, "not_found"),
    }
}

/// The actor's relation to the حلقة's series (404 for a supervisor outside
/// her scope, 403 for another teacher or a student).
pub(crate) async fn relation(state: &AppState, auth: &AuthenticatedUser, facts: &SessionFacts) -> ApiResult<RoomRelation> {
    let relation = authz::teacher_relation(&state.db, auth.actor(), facts.teacher_id)
        .await
        .map_err(CodedError::from)?;
    match relation {
        RoomRelation::Admin | RoomRelation::Owner | RoomRelation::Supervisor => Ok(relation),
        other => Err(denial(other.check(auth.actor(), Permission::AttendanceEdit).err().unwrap_or(Denial::Forbidden))),
    }
}

/// D34: who writes. The أميرة on her own series (`attendance_edit`), her
/// مشرفة behind `supervisor_edit_attendance`, the admin. Fix pass 1 (finding
/// 11): on a free room (`course_room` false) the مشرفة only views, as AF-019
/// gave her; D34 is for course حلقات.
pub(crate) fn editor_of(auth: &AuthenticatedUser, relation: RoomRelation, course_room: bool) -> Result<Editor, Denial> {
    match relation {
        RoomRelation::Admin => Ok(Editor::Admin),
        RoomRelation::Owner => relation.check(auth.actor(), Permission::AttendanceEdit).map(|_| Editor::Owner),
        RoomRelation::Supervisor if !course_room => Err(Denial::Forbidden),
        RoomRelation::Supervisor => relation
            .check(auth.actor(), Permission::AttendanceSupervise)
            .map(|_| Editor::Supervisor),
        other => Err(other.check(auth.actor(), Permission::AttendanceEdit).err().unwrap_or(Denial::Forbidden)),
    }
}

pub(crate) async fn load(state: &AppState, id: Uuid) -> ApiResult<SessionFacts> {
    attendance::load_facts(&state.db, id)
        .await?
        .ok_or_else(|| CodedError::new(StatusCode::NOT_FOUND, "not_found"))
}

/// The sheet as the website draws it.
pub(crate) async fn sheet_json(state: &AppState, auth: &AuthenticatedUser, id: Uuid, now: DateTime<Utc>) -> ApiResult<Value> {
    let facts = load(state, id).await?;
    let rel = relation(state, auth, &facts).await?;
    let course = attendance::course_of(&state.db, &facts).await?;
    let rules_of = course.as_ref().map(CourseRules::from_course);
    let kind = facts.kind(crate::join_link::meet_delivery_enabled_or_default(&state.db).await);
    let late_after = rules_of
        .as_ref()
        .map(|r| r.late_after_minutes)
        .unwrap_or(rules::DEFAULT_LATE_AFTER_MINUTES);
    let mut rows = attendance::load_rows(&state.db, id, kind).await?;
    // AF-035 (plan 5.9.8): once Google's list is read, an undecided student
    // was not in the room (or stayed too little): the proposal is «غائبة»,
    // whatever the link openings say.
    let meet_read = attendance::meet::read_for_sheet(&state.db, id).await?;
    for row in &mut rows {
        if row.status.is_none() {
            row.proposed = if meet_read {
                Some(Status::Absent)
            } else {
                rules::proposal(kind, facts.scheduled_at, late_after, row.joined_at)
            };
        }
    }
    let due_at = rules::due_at(facts.scheduled_at, facts.duration_minutes);
    let tracked = attendance::tracked(&facts, course.as_ref());
    let due = tracked && !facts.cancelled() && !rows.is_empty() && now >= due_at;
    let editor = editor_of(auth, rel, facts.course_id.is_some());
    let refusal: Option<&str> = match editor {
        Err(d) => Some(d.code()),
        Ok(_) if facts.cancelled() => Some("session_cancelled"),
        Ok(e) => rules::edit_refusal(e, rules_of.as_ref(), facts.attendance_confirmed_at, now),
    };
    let edit_until = match (editor, rules_of.as_ref(), facts.attendance_confirmed_at) {
        (Ok(Editor::Owner), Some(r), Some(at)) => Some(rules::edit_until(r.tz, at, r.edit_days)),
        _ => None,
    };
    let notice_at = rules_of
        .as_ref()
        .map(|r| rules::notice_at(r.tz, facts.scheduled_at, r.notice_hour));
    let (reminder_sent_at, supervisor_told_at) = attendance::chase_times(&state.db, id).await?;
    let to_supervisor: bool = sqlx::query_scalar(&format!(
        "SELECT {NOTICE_TO_SUPERVISOR_SQL} FROM users tu WHERE tu.id = $1"
    ))
    .bind(facts.teacher_id)
    .fetch_one(&state.db)
    .await?;
    let tz = course
        .as_ref()
        .map(|c| c.timezone.clone())
        .unwrap_or_else(|| facts.room_timezone.clone());
    // AF-035 (build notes 1.4): Google's list for a حلقة in a Google-made room.
    let meet = attendance::meet::sheet_block(
        &state.db,
        id,
        refusal.is_none(),
        kind == attendance::SheetKind::Meet,
        now,
    )
    .await?;
    Ok(json!({
        "session_id": facts.id,
        "room_id": facts.room_id,
        "room_name": facts.room_name,
        "teacher_id": facts.teacher_id,
        "teacher_name": facts.teacher_name,
        "title": facts.title,
        "sequence_no": facts.sequence_no,
        "scheduled_at": facts.scheduled_at,
        "duration_minutes": facts.duration_minutes,
        "session_status": facts.status,
        "timezone": tz,
        "kind": kind.key(),
        "course_id": facts.course_id,
        "late_after_minutes": late_after,
        "tracked": tracked,
        "due": due,
        "due_at": due_at,
        "notice_at": notice_at,
        "state": attendance::sheet_state(&facts, due),
        "confirmed_at": facts.attendance_confirmed_at,
        "confirmed_by_name": facts.confirmed_by_name,
        "not_held_reason": facts.not_held_reason,
        "venue_switched_at": facts.venue_changed_at,
        "reminder_sent_at": reminder_sent_at,
        "supervisor_told_at": supervisor_told_at,
        "notice_to": notice_to(to_supervisor),
        "editor": editor.ok().map(|e| match e {
            Editor::Admin => "admin",
            Editor::Owner => "teacher",
            Editor::Supervisor => "supervisor",
        }),
        "can_edit": refusal.is_none(),
        "refusal": refusal,
        "edit_until": edit_until,
        "can_confirm_now": facts.course_id.is_some() && now >= facts.scheduled_at,
        "rows": rows,
        "meet": meet,
    }))
}

/// One opening of the join link, as `GET /api/sessions/{id}/join-hits`
/// returns it (contract 2.5).
#[derive(Debug, serde::Serialize, sqlx::FromRow)]
pub struct JoinHit {
    pub user_id: Uuid,
    pub name: String,
    pub relation: String,
    pub mode: Option<String>,
    pub outcome: String,
    pub hit_at: DateTime<Utc>,
}

/// Most rows one answer carries (the oldest first).
const JOIN_HITS_LIMIT: i64 = 1000;

/// `GET /api/sessions/{id}/join-hits` (AF-030, plan 7.1): the log of the
/// join link for one حلقة, oldest first, for whoever may see its sheet.
pub async fn join_hits(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<JoinHit>>> {
    let facts = load(&state, id).await?;
    relation(&state, &auth, &facts).await?;
    let hits: Vec<JoinHit> = sqlx::query_as(&format!(
        "SELECT h.user_id, {full} AS name, h.relation, h.mode, h.outcome, h.hit_at \
         FROM join_link_hits h JOIN users u ON u.id = h.user_id \
         WHERE h.session_id = $1 ORDER BY h.hit_at, h.id LIMIT $2",
        full = crate::name_parts::sql_full_name("u.")
    ))
    .bind(id)
    .bind(JOIN_HITS_LIMIT)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(hits))
}

/// `GET /api/sessions/{id}/attendance-sheet`
pub async fn get_sheet(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    Ok(Json(sheet_json(&state, &auth, id, Utc::now()).await?))
}

#[derive(Deserialize)]
pub struct SheetRowBody {
    pub student_id: Uuid,
    pub status: Option<String>,
}

#[derive(Deserialize)]
pub struct SheetBody {
    #[serde(default)]
    pub rows: Vec<SheetRowBody>,
    #[serde(default)]
    pub confirm: bool,
}

fn parse_status(s: Option<&str>) -> ApiResult<Option<Status>> {
    match s.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(v) => Status::parse(v)
            .map(Some)
            .ok_or_else(|| CodedError::new(StatusCode::BAD_REQUEST, "invalid_status").with("status", v)),
    }
}

/// Decides the editor and writes.
async fn write_as(state: &AppState, auth: &AuthenticatedUser, id: Uuid, op: Write) -> ApiResult<()> {
    let facts = load(state, id).await?;
    let rel = relation(state, auth, &facts).await?;
    let editor = editor_of(auth, rel, facts.course_id.is_some()).map_err(denial)?;
    attendance::write(&state.db, audit::Who::from(auth), auth.id, editor, id, op, Utc::now()).await
}

/// `PUT /api/sessions/{id}/attendance-sheet` `{rows: [{student_id, status}], confirm}`.
/// Answers the sheet. `409 attendance_incomplete {students}` when confirming
/// with a row undecided.
pub async fn save_sheet(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SheetBody>,
) -> ApiResult<Json<Value>> {
    if body.rows.len() > 500 {
        return Err(CodedError::new(StatusCode::BAD_REQUEST, "bad_request"));
    }
    let mut changes = Vec::with_capacity(body.rows.len());
    for r in &body.rows {
        changes.push((r.student_id, parse_status(r.status.as_deref())?));
    }
    write_as(&state, &auth, id, Write::Statuses { changes, notes: None, confirm: body.confirm }).await?;
    Ok(Json(sheet_json(&state, &auth, id, Utc::now()).await?))
}

#[derive(Deserialize)]
pub struct NotHeldBody {
    #[serde(default)]
    pub reason: String,
}

/// `POST /api/sessions/{id}/attendance-sheet/not-held` `{reason}`: «لم تُعقد».
pub async fn not_held(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NotHeldBody>,
) -> ApiResult<Json<Value>> {
    write_as(&state, &auth, id, Write::NotHeld { reason: body.reason }).await?;
    Ok(Json(sheet_json(&state, &auth, id, Utc::now()).await?))
}

/// The old `PUT /api/sessions/{id}/attendance` (present/absent and a note),
/// kept for API clients: mapped onto the statuses and the same rules (the
/// window, the lock, the audit). `excused` → excused absence; present with
/// `late` → late; present → present; absent → absent. Only the أميرة and
/// the admin, as before (the مشرفة uses the sheet).
pub async fn write_legacy(
    state: &AppState,
    auth: &AuthenticatedUser,
    id: Uuid,
    items: &[(Uuid, bool, Option<String>)],
) -> ApiResult<()> {
    let facts = load(state, id).await?;
    let rel = authz::teacher_relation(&state.db, auth.actor(), facts.teacher_id)
        .await
        .map_err(CodedError::from)?;
    rel.check(auth.actor(), Permission::AttendanceEdit).map_err(denial)?;
    let editor = match rel {
        RoomRelation::Admin => Editor::Admin,
        _ => Editor::Owner,
    };
    let changes = items
        .iter()
        .map(|(sid, attended, note)| (*sid, Some(legacy_status(*attended, note.as_deref()))))
        .collect();
    let notes = Some(items.iter().map(|(sid, _, note)| (*sid, note.clone())).collect());
    attendance::write(
        &state.db,
        audit::Who::from(auth),
        auth.id,
        editor,
        id,
        Write::Statuses { changes, notes, confirm: false },
        Utc::now(),
    )
    .await
}

/// The old route's present/absent and note as a status (same mapping as
/// migration 077).
pub fn legacy_status(attended: bool, note: Option<&str>) -> Status {
    match (attended, note) {
        (_, Some("excused")) => Status::Excused,
        (true, Some("late")) => Status::Late,
        (true, _) => Status::Present,
        (false, _) => Status::Absent,
    }
}

// ---------------------------------------------------------------------------
// Lists (D35)
// ---------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct OpenRow {
    session_id: Uuid,
    room_id: Uuid,
    room_name: String,
    teacher_id: Uuid,
    teacher_name: String,
    teacher_full_name: String,
    sequence_no: Option<i32>,
    title: Option<String>,
    scheduled_at: DateTime<Utc>,
    duration_minutes: i32,
    timezone: String,
    /// AF-046: the مقرر of the حلقة.
    course_id: Uuid,
    course_name: String,
    students: i64,
    reminder_sent_at: Option<DateTime<Utc>>,
    supervisor_told_at: Option<DateTime<Utc>>,
    /// D33: her مشرفة is told; false when the admins are (no مشرفة, or the
    /// أميرة is a مشرفة herself).
    notice_to_supervisor: bool,
}

/// `notice_to` in the JSON: who hears of an open sheet the next morning.
fn notice_to(to_supervisor: bool) -> &'static str {
    if to_supervisor {
        "supervisor"
    } else {
        "admins"
    }
}

/// SQL (on `users tu`, the أميرة): the notice of her sheets goes
/// to her مشرفة (`course_jobs::notice_target`).
const NOTICE_TO_SUPERVISOR_SQL: &str =
    "(tu.role::text <> 'supervisor' AND EXISTS (SELECT 1 FROM teacher_supervision ts WHERE ts.teacher_id = tu.id))";

fn open_select() -> String {
    format!(
        "SELECT s.id AS session_id, s.room_id, r.name AS room_name, r.teacher_id, tu.name AS teacher_name, \
         {full} AS teacher_full_name, s.sequence_no, s.title, s.scheduled_at, s.duration_minutes, c.timezone, \
         c.id AS course_id, c.name_ar AS course_name, \
         (SELECT COUNT(*) FROM session_attendance sa WHERE sa.session_id = s.id) AS students, \
         {sent} AS reminder_sent_at, {told} AS supervisor_told_at, \
         {notice} AS notice_to_supervisor \
         FROM sessions s JOIN rooms r ON r.id = s.room_id JOIN courses c ON c.id = r.course_id \
         JOIN users tu ON tu.id = r.teacher_id \
         WHERE ",
        full = crate::name_parts::sql_full_name("tu."),
        notice = NOTICE_TO_SUPERVISOR_SQL,
        sent = attendance::REMINDER_SENT_SQL,
        told = attendance::SUPERVISOR_TOLD_SQL,
    )
}

fn open_json(r: &OpenRow, now: DateTime<Utc>) -> Value {
    let due_at = rules::due_at(r.scheduled_at, r.duration_minutes);
    json!({
        "session_id": r.session_id,
        "room_id": r.room_id,
        "room_name": r.room_name,
        "teacher_id": r.teacher_id,
        "teacher_name": r.teacher_name,
        "teacher_full_name": r.teacher_full_name,
        "sequence_no": r.sequence_no,
        "title": r.title,
        "scheduled_at": r.scheduled_at,
        "due_at": due_at,
        "timezone": r.timezone,
        "course_id": r.course_id,
        "course_name": r.course_name,
        "students": r.students,
        "age_minutes": (now - due_at).num_minutes().max(0),
        "reminder_sent_at": r.reminder_sent_at,
        "supervisor_told_at": r.supervisor_told_at,
        "notice_to": notice_to(r.notice_to_supervisor),
    })
}

/// AF-046: the optional `?course_id=` filter of the lists.
#[derive(Deserialize, Default)]
pub struct CourseFilter {
    pub course_id: Option<Uuid>,
}

/// `GET /api/attendance/open`: «حضور لم يؤخذ», open حلقات past their end of
/// the أميرات in her scope (the admin: all), oldest first. AF-046: each row
/// names its مقرر; `?course_id=` keeps one.
pub async fn open_list(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(f): Query<CourseFilter>,
) -> ApiResult<Json<Value>> {
    authz::check(auth.actor(), Permission::SupervisionView).map_err(denial)?;
    let now = Utc::now();
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(open_select());
    attendance::push_open_where(&mut qb, now);
    if let Some(course_id) = f.course_id {
        qb.push(" AND c.id = ");
        qb.push_bind(course_id);
    }
    qb.push(" AND ");
    authz::push_teacher_in_scope(&mut qb, auth.actor(), "r.teacher_id");
    qb.push(" ORDER BY s.scheduled_at ASC LIMIT 500");
    let rows: Vec<OpenRow> = qb.build_query_as().fetch_all(&state.db).await?;
    Ok(Json(json!({ "items": rows.iter().map(|r| open_json(r, now)).collect::<Vec<_>>() })))
}

#[derive(Deserialize)]
pub struct OverviewQuery {
    pub course_id: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
struct SeriesRow {
    room_id: Uuid,
    room_name: String,
    teacher_id: Uuid,
    teacher_name: String,
    teacher_full_name: String,
}

#[derive(sqlx::FromRow)]
struct PastRow {
    room_id: Uuid,
    teacher_id: Uuid,
    scheduled_at: DateTime<Utc>,
    attendance_confirmed_at: Option<DateTime<Utc>>,
    not_held_reason: Option<String>,
    students: i64,
}

/// A student's marks in one series: short and full name, the latest date,
/// the statuses newest first.
type StudentMarks = (String, String, DateTime<Utc>, Vec<Status>);

/// An untitled حلقة for the banner (AF-046: with its مقرر).
type UntitledRow = (Uuid, Uuid, String, Option<i32>, DateTime<Utc>, String, Uuid, String);

#[derive(sqlx::FromRow)]
struct MarkRow {
    room_id: Uuid,
    student_id: Uuid,
    student_name: String,
    student_full_name: String,
    status: String,
    scheduled_at: DateTime<Utc>,
}

/// `GET /api/attendance/overview?course_id=` (default: the current مقرر):
/// per أميرة the حلقات confirmed on the day, confirmed late, open and not
/// held; per series the attendance rate (D36 rule: excused left out); the
/// students whose last three confirmed حلقات were unexcused absences.
pub async fn overview(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<OverviewQuery>,
) -> ApiResult<Json<Value>> {
    authz::check(auth.actor(), Permission::SupervisionView).map_err(denial)?;
    let now = Utc::now();
    let course = match q.course_id {
        Some(id) => courses::load(&state.db, id).await?,
        None => courses::current_course(&state.db, now).await?,
    };
    let Some(course) = course else {
        return Ok(Json(json!({ "course": Value::Null, "teachers": [], "series": [], "absences": [] })));
    };
    let r = CourseRules::from_course(&course);

    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(format!(
        "SELECT r.id AS room_id, r.name AS room_name, r.teacher_id, tu.name AS teacher_name, {full} AS teacher_full_name \
         FROM rooms r JOIN users tu ON tu.id = r.teacher_id \
         WHERE r.series_state = 'confirmed' AND r.course_id = ",
        full = crate::name_parts::sql_full_name("tu.")
    ));
    qb.push_bind(course.id);
    qb.push(" AND ");
    authz::push_teacher_in_scope(&mut qb, auth.actor(), "r.teacher_id");
    qb.push(" ORDER BY tu.name, r.name");
    let series: Vec<SeriesRow> = qb.build_query_as().fetch_all(&state.db).await?;
    let room_ids: Vec<Uuid> = series.iter().map(|s| s.room_id).collect();

    let past: Vec<PastRow> = sqlx::query_as(
        "SELECT s.room_id, r.teacher_id, s.scheduled_at, s.attendance_confirmed_at, s.not_held_reason, \
         (SELECT COUNT(*) FROM session_attendance sa WHERE sa.session_id = s.id) AS students \
         FROM sessions s JOIN rooms r ON r.id = s.room_id \
         WHERE s.room_id = ANY($1) AND s.status::text <> 'cancelled' \
         AND s.scheduled_at + make_interval(mins => s.duration_minutes) <= $2",
    )
    .bind(&room_ids)
    .bind(now)
    .fetch_all(&state.db)
    .await?;

    let marks: Vec<MarkRow> = sqlx::query_as(&format!(
        "SELECT s.room_id, sa.student_id, u.name AS student_name, {full} AS student_full_name, sa.status, s.scheduled_at \
         FROM session_attendance sa JOIN sessions s ON s.id = sa.session_id JOIN users u ON u.id = sa.student_id \
         WHERE s.room_id = ANY($1) AND s.attendance_confirmed_at IS NOT NULL AND s.not_held_reason IS NULL \
         AND s.status::text <> 'cancelled' AND sa.status IS NOT NULL \
         ORDER BY s.scheduled_at DESC",
        full = crate::name_parts::sql_full_name("u.")
    ))
    .bind(&room_ids)
    .fetch_all(&state.db)
    .await?;

    // Per أميرة.
    let mut teachers: BTreeMap<Uuid, (String, String, [u32; 4])> = BTreeMap::new();
    for s in &series {
        teachers
            .entry(s.teacher_id)
            .or_insert_with(|| (s.teacher_name.clone(), s.teacher_full_name.clone(), [0; 4]));
    }
    let mut held: HashMap<Uuid, u32> = HashMap::new();
    for p in past.iter().filter(|p| p.students > 0) {
        let Some(t) = teachers.get_mut(&p.teacher_id) else { continue };
        let idx = match (&p.not_held_reason, p.attendance_confirmed_at) {
            (Some(_), _) => 3,
            (None, None) => 2,
            (None, Some(at)) => {
                *held.entry(p.room_id).or_default() += 1;
                if rules::confirmed_on_time(at, rules::notice_at(r.tz, p.scheduled_at, r.notice_hour)) {
                    0
                } else {
                    1
                }
            }
        };
        t.2[idx] += 1;
    }
    let teachers_json: Vec<Value> = teachers
        .iter()
        .map(|(id, (name, full, c))| {
            json!({
                "teacher_id": id, "name": name, "full_name": full,
                "on_time": c[0], "late": c[1], "open": c[2], "not_held": c[3],
            })
        })
        .collect();

    // Per series, and the streaks (marks are newest first).
    let mut by_room: HashMap<Uuid, Vec<Status>> = HashMap::new();
    let mut by_student: BTreeMap<(Uuid, Uuid), StudentMarks> = BTreeMap::new();
    for m in &marks {
        let Some(st) = Status::parse(&m.status) else { continue };
        by_room.entry(m.room_id).or_default().push(st);
        by_student
            .entry((m.room_id, m.student_id))
            .or_insert_with(|| (m.student_name.clone(), m.student_full_name.clone(), m.scheduled_at, Vec::new()))
            .3
            .push(st);
    }
    let series_json: Vec<Value> = series
        .iter()
        .map(|s| {
            let (a, n) = rules::share(by_room.get(&s.room_id).map(Vec::as_slice).unwrap_or(&[]));
            json!({
                "room_id": s.room_id, "name": s.room_name, "teacher_id": s.teacher_id,
                "teacher_name": s.teacher_name, "held": held.get(&s.room_id).copied().unwrap_or(0),
                "attended": a, "counted": n, "percent": rules::percent(a, n),
            })
        })
        .collect();
    let names: HashMap<Uuid, &SeriesRow> = series.iter().map(|s| (s.room_id, s)).collect();
    let absences: Vec<Value> = by_student
        .iter()
        .filter_map(|((room, student), (name, full, last, sts))| {
            let streak = rules::unexcused_streak(sts);
            (streak >= rules::ABSENCE_STREAK).then(|| {
                let s = names.get(room);
                json!({
                    "student_id": student, "name": name, "full_name": full, "room_id": room,
                    "room_name": s.map(|s| s.room_name.clone()), "teacher_name": s.map(|s| s.teacher_name.clone()),
                    "streak": streak, "last_at": last,
                })
            })
        })
        .collect();

    Ok(Json(json!({
        "course": { "id": course.id, "name_ar": course.name_ar, "timezone": course.timezone,
                    "attendance_certificate_percent": course.attendance_certificate_percent },
        "teachers": teachers_json,
        "series": series_json,
        "absences": absences,
    })))
}

// ---------------------------------------------------------------------------
// Banners (D8, D32)
// ---------------------------------------------------------------------------

/// The banner window of untitled حلقات (D8: "the next 7 days").
pub const UNTITLED_DAYS: i64 = 7;

/// `GET /api/me/teaching-reminders`: her untitled course حلقات of the next 7
/// days and her open sheets (with whether her مشرفة was told). Empty for a
/// role that does not teach.
pub async fn my_teaching_reminders(State(state): State<AppState>, auth: AuthenticatedUser) -> ApiResult<Json<Value>> {
    if !authz::is_teaching_role(auth.role) {
        return Ok(Json(json!({ "untitled": [], "open_attendance": [] })));
    }
    let now = Utc::now();
    let untitled: Vec<UntitledRow> = sqlx::query_as(
        "SELECT s.id, s.room_id, r.name, s.sequence_no, s.scheduled_at, c.timezone, c.id, c.name_ar \
         FROM sessions s JOIN rooms r ON r.id = s.room_id JOIN courses c ON c.id = r.course_id \
         WHERE r.teacher_id = $1 AND r.series_state = 'confirmed' AND r.is_active \
         AND c.published_at IS NOT NULL AND c.archived_at IS NULL \
         AND s.status::text <> 'cancelled' AND (s.title IS NULL OR btrim(s.title) = '') \
         AND s.scheduled_at > $2 AND s.scheduled_at <= $3 \
         ORDER BY s.scheduled_at LIMIT 50",
    )
    .bind(auth.id)
    .bind(now)
    .bind(now + Duration::days(UNTITLED_DAYS))
    .fetch_all(&state.db)
    .await?;
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(open_select());
    attendance::push_open_where(&mut qb, now);
    qb.push(" AND r.teacher_id = ");
    qb.push_bind(auth.id);
    qb.push(" ORDER BY s.scheduled_at ASC LIMIT 50");
    let open: Vec<OpenRow> = qb.build_query_as().fetch_all(&state.db).await?;
    Ok(Json(json!({
        "untitled": untitled.iter().map(|(id, room, name, n, at, tz, course_id, course_name)| json!({
            "session_id": id, "room_id": room, "room_name": name, "sequence_no": n,
            "scheduled_at": at, "timezone": tz, "course_id": course_id, "course_name": course_name,
        })).collect::<Vec<_>>(),
        "open_attendance": open.iter().map(|r| open_json(r, now)).collect::<Vec<_>>(),
    })))
}

// ---------------------------------------------------------------------------
// In-app notifications (study section 7, decision 5)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct InboxQuery {
    pub limit: Option<i64>,
    pub before: Option<DateTime<Utc>>,
}

/// `GET /api/me/notifications?limit=&before=`: `{items, unread}`.
pub async fn my_notifications(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<InboxQuery>,
) -> ApiResult<Json<Value>> {
    let items = in_app::list(&state.db, auth.id, q.limit.unwrap_or(in_app::DEFAULT_LIMIT), q.before).await?;
    let unread = in_app::unread_count(&state.db, auth.id).await?;
    Ok(Json(json!({ "items": items, "unread": unread })))
}

/// `GET /api/me/notifications/unread`: `{unread}` (the bell).
pub async fn my_unread(State(state): State<AppState>, auth: AuthenticatedUser) -> ApiResult<Json<Value>> {
    let unread = in_app::unread_count(&state.db, auth.id).await?;
    Ok(Json(json!({ "unread": unread })))
}

/// `POST /api/me/notifications/{id}/read`: 404 when not hers.
pub async fn mark_read(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    if !in_app::mark_read(&state.db, auth.id, id, Utc::now()).await? {
        return Err(CodedError::new(StatusCode::NOT_FOUND, "not_found"));
    }
    let unread = in_app::unread_count(&state.db, auth.id).await?;
    Ok(Json(json!({ "unread": unread })))
}

/// `POST /api/me/notifications/read-all`
pub async fn mark_all_read(State(state): State<AppState>, auth: AuthenticatedUser) -> ApiResult<Json<Value>> {
    in_app::mark_all_read(&state.db, auth.id, Utc::now()).await?;
    Ok(Json(json!({ "unread": 0 })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_mapping_matches_migration_077() {
        assert_eq!(legacy_status(true, Some("excused")), Status::Excused);
        assert_eq!(legacy_status(false, Some("excused")), Status::Excused);
        assert_eq!(legacy_status(true, Some("late")), Status::Late);
        assert_eq!(legacy_status(true, None), Status::Present);
        assert_eq!(legacy_status(true, Some("note")), Status::Present);
        assert_eq!(legacy_status(false, Some("late")), Status::Absent);
        assert_eq!(legacy_status(false, None), Status::Absent);
    }
}
