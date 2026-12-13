// SPDX-License-Identifier: AGPL-3.0-or-later

//! Issuing certificates (AF-018 plan section 6 and the contract's scope rules), the issue
//! candidates, the staff list and "my certificates".
//!
//! Issuing only inserts rows, in one transaction: one certificate per student with a snapshot
//! of the template document and of every resolved value, so a later template edit changes
//! nothing on issued certificates. Files are rendered from the snapshot when asked for.

use std::collections::{BTreeSet, HashMap};

use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

use super::templates::{load_template, TemplateRow};
use super::{bad_request, doc_error, forbidden, not_found, public_host, require, today, ApiResult};
use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::{self, Permission, Role};
use crate::certificates::doc::{check_free_text, placeholder, CertificateDoc, Requirement, Values};
use crate::certificates::hijri::{check_hijri, format_gregorian, format_hijri, HijriError};
use crate::certificates::kind::Kind;
use crate::certificates::serial;
use crate::name_parts::{sql_full_name, sql_has_parts};

/// At most this many students per request (plan section 6, "Limits").
pub const MAX_STUDENTS: usize = 200;
/// Longest achievement text.
pub const MAX_ACHIEVEMENT_CHARS: usize = 200;
/// Longest grade text.
pub const MAX_GRADE_CHARS: usize = 40;
/// The issue date may be at most this many months back.
pub const MAX_MONTHS_BACK: u32 = 24;

// ---------------------------------------------------------------------------------------------
// The certificate answer (contract)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct CertRow {
    pub id: Uuid,
    pub serial: String,
    pub template_id: Option<Uuid>,
    pub template_name: Option<String>,
    pub kind: String,
    pub student_id: Uuid,
    pub printed_name: String,
    pub current_full_name: String,
    pub room_id: Option<Uuid>,
    pub room_name: Option<String>,
    pub achievement: Option<String>,
    pub grade: Option<String>,
    pub issued_on: NaiveDate,
    pub hijri_year: i32,
    pub hijri_month: i32,
    pub hijri_day: i32,
    pub status: String,
    pub issued_by: Option<Uuid>,
    pub issued_by_name: Option<String>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub replaced_by_serial: Option<String>,
    pub created_at: DateTime<Utc>,
    pub seen_at: Option<DateTime<Utc>>,
}

/// `SELECT … FROM certificates c …` with the joins the answer needs (no `WHERE`).
pub(crate) fn cert_select() -> String {
    format!(
        "SELECT c.id, c.serial, c.template_id, COALESCE(t.name, c.snapshot->>'template_name') AS template_name, \
         c.kind, c.student_id, c.printed_name, {full} AS current_full_name, c.room_id, \
         c.snapshot->'values'->>'room_name' AS room_name, c.achievement, c.grade, c.issued_on, \
         c.hijri_year, c.hijri_month, c.hijri_day, c.status, c.issued_by, ib.name AS issued_by_name, \
         c.revoked_at, rb.serial AS replaced_by_serial, c.created_at, c.seen_at \
         FROM certificates c \
         JOIN users u ON u.id = c.student_id \
         LEFT JOIN certificate_templates t ON t.id = c.template_id \
         LEFT JOIN users ib ON ib.id = c.issued_by \
         LEFT JOIN certificates rb ON rb.id = c.replaced_by",
        full = sql_full_name("u.")
    )
}

impl CertRow {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "serial": serial::display(&self.serial),
            "template_id": self.template_id,
            "template_name": self.template_name,
            "kind": self.kind,
            "student_id": self.student_id,
            "printed_name": self.printed_name,
            "current_full_name": self.current_full_name,
            "name_changed": self.printed_name != self.current_full_name,
            "room_id": self.room_id,
            "room_name": self.room_name,
            "achievement": self.achievement,
            "grade": self.grade,
            "issued_on": self.issued_on,
            "hijri": { "y": self.hijri_year, "m": self.hijri_month, "d": self.hijri_day },
            "status": self.status,
            "issued_by": self.issued_by,
            "issued_by_name": self.issued_by_name,
            "revoked_at": self.revoked_at,
            "replaced_by_serial": self.replaced_by_serial.as_deref().map(serial::display),
            "created_at": self.created_at,
            "seen_at": self.seen_at,
        })
    }
}

pub(crate) async fn load_certs(conn: &mut PgConnection, ids: &[Uuid]) -> ApiResult<Vec<CertRow>> {
    let rows: Vec<CertRow> = sqlx::query_as(&format!(
        "{} WHERE c.id = ANY($1) ORDER BY array_position($1, c.id)",
        cert_select()
    ))
    .bind(ids)
    .fetch_all(conn)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------------------------
// Planning an issue (shared by issuing and the issue preview)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct HijriBody {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StudentBody {
    pub id: Uuid,
    #[serde(default)]
    pub achievement: Option<String>,
    #[serde(default)]
    pub grade: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
pub struct IssueBody {
    pub template_id: Uuid,
    #[serde(default)]
    pub room_id: Option<Uuid>,
    pub issued_on: NaiveDate,
    pub hijri: HijriBody,
    #[serde(default)]
    pub achievement: Option<String>,
    #[serde(default)]
    pub grade: Option<String>,
    pub students: Vec<StudentBody>,
    #[serde(default)]
    pub force: bool,
    /// Queue the `certificate_issued` e-mail (default true).
    #[serde(default = "yes")]
    pub send_email: bool,
}

/// The halaqah a certificate is issued in, with its teacher's names.
#[derive(Debug, Clone)]
pub(crate) struct RoomInfo {
    pub id: Uuid,
    pub name: String,
    pub teacher_full_name: String,
    pub teacher_name: String,
}

/// One student to issue to, with the effective texts.
#[derive(Debug, Clone)]
pub(crate) struct PlannedStudent {
    pub id: Uuid,
    pub full_name: String,
    pub short_name: String,
    pub achievement: Option<String>,
    pub grade: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct IssuePlan {
    pub template: TemplateRow,
    pub doc: CertificateDoc,
    pub kind: Kind,
    pub room: Option<RoomInfo>,
    pub issued_on: NaiveDate,
    pub hijri: HijriBody,
    pub students: Vec<PlannedStudent>,
}

/// `404 {error: "not_found", students: [...]}`.
fn students_error(status: StatusCode, code: &'static str, ids: &[Uuid]) -> CodedError {
    CodedError::new(status, code).with("students", json!(ids))
}

/// May the actor issue from this template? Not published: `409
/// certificate_template_not_published`; not opened to her: `403`.
pub(crate) fn check_template_open(user: &AuthenticatedUser, t: &TemplateRow) -> ApiResult<()> {
    if !t.is_published() {
        return Err(CodedError::new(
            StatusCode::CONFLICT,
            "certificate_template_not_published",
        ));
    }
    if !authz::issues_from_template(user.role, t.teachers_can_issue) {
        return Err(forbidden());
    }
    Ok(())
}

/// The halaqah by id, checked with the room relation for `CertificatesIssue`: `404` when it
/// does not exist or is outside a supervisor's scope, `403` for another teacher's.
pub(crate) async fn issuing_room(
    state: &AppState,
    user: &AuthenticatedUser,
    room_id: Uuid,
) -> ApiResult<RoomInfo> {
    authz::require_room(
        &state.db,
        user.actor(),
        room_id,
        Permission::CertificatesIssue,
    )
    .await
    .map_err(CodedError::from)?;
    let full = sql_full_name("tu.");
    let (name, teacher_full_name, teacher_name): (String, String, String) = sqlx::query_as(&format!(
        "SELECT r.name, {full}, tu.name FROM rooms r JOIN users tu ON tu.id = r.teacher_id WHERE r.id = $1"
    ))
    .bind(room_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(not_found)?;
    Ok(RoomInfo {
        id: room_id,
        name,
        teacher_full_name,
        teacher_name,
    })
}

fn text_field(
    state: &AppState,
    raw: Option<&str>,
    max: usize,
    path: &str,
) -> ApiResult<Option<String>> {
    let v = super::clean_line(raw, max).map_err(|_| {
        bad_request("certificate_field_too_long")
            .with("field", path)
            .with("max", max)
    })?;
    if let Some(text) = &v {
        check_free_text(path, text, state.config.certificates.validate_options())
            .map_err(|e| doc_error(&e))?;
    }
    Ok(v)
}

/// Every check of plan section 6 and the contract, in one place: the permission, the
/// template, the halaqah and the issuer's scope, the dates, the texts and each student.
pub(crate) async fn plan_issue(
    state: &AppState,
    user: &AuthenticatedUser,
    body: &IssueBody,
) -> ApiResult<IssuePlan> {
    require(user, Permission::CertificatesIssue)?;
    // Students: at least one, at most 200, each once.
    if body.students.is_empty() {
        return Err(bad_request("certificate_students_required"));
    }
    if body.students.len() > MAX_STUDENTS {
        return Err(bad_request("certificate_too_many_students").with("max", MAX_STUDENTS));
    }
    let mut seen = BTreeSet::new();
    let students: Vec<&StudentBody> = body.students.iter().filter(|s| seen.insert(s.id)).collect();

    // Template.
    let template = load_template(&state.db, body.template_id).await?;
    check_template_open(user, &template)?;
    let doc = template.parsed_doc()?;
    let kind = Kind::parse(&template.kind).ok_or_else(CodedError::server)?;
    doc.validate_publishable(state.config.certificates.validate_options())
        .map_err(|e| doc_error(&e[0]))?;
    let used = doc.placeholders_used();
    let needs = |r: Requirement| {
        used.iter()
            .any(|k| placeholder(k).and_then(|p| p.requires) == Some(r))
    };

    // Halaqah and scope.
    let room = match body.room_id {
        Some(id) => Some(issuing_room(state, user, id).await?),
        None => {
            if authz::issuer_needs_room(user.role) {
                return Err(bad_request("room_required"));
            }
            if needs(Requirement::Room) {
                return Err(bad_request("room_required").with("reason", "template"));
            }
            None
        }
    };

    // Dates: not in the future, at most two years back; the Hijri date near the computed one.
    let today = today(state);
    let earliest = today
        .checked_sub_months(chrono::Months::new(MAX_MONTHS_BACK))
        .unwrap_or(today);
    if body.issued_on > today || body.issued_on < earliest {
        return Err(bad_request("certificate_invalid_date").with("field", "issued_on"));
    }
    check_hijri(body.issued_on, body.hijri.y, body.hijri.m, body.hijri.d).map_err(|e| match e {
        HijriError::OutOfRange(field) => {
            bad_request("certificate_invalid_hijri").with("field", field)
        }
        HijriError::TooFar(days) => bad_request("certificate_invalid_hijri")
            .with("field", "hijri")
            .with("days", days),
    })?;

    // Texts: the defaults, then each student's override.
    let default_achievement = text_field(
        state,
        body.achievement.as_deref(),
        MAX_ACHIEVEMENT_CHARS,
        "achievement",
    )?;
    let default_grade = text_field(state, body.grade.as_deref(), MAX_GRADE_CHARS, "grade")?;

    // Students: who they are, and that each may receive this certificate from this issuer.
    let ids: Vec<Uuid> = students.iter().map(|s| s.id).collect();
    let full = sql_full_name("u.");
    let has = sql_has_parts("u.");
    let rows: Vec<(Uuid, String, String, String, String, String, bool)> = sqlx::query_as(&format!(
        "SELECT u.id, {full}, u.name, u.email, u.preferred_language, u.role::text, {has} \
         FROM users u WHERE u.id = ANY($1)"
    ))
    .bind(&ids)
    .fetch_all(&state.db)
    .await?;
    let by_id: HashMap<Uuid, _> = rows.into_iter().map(|r| (r.0, r)).collect();
    let approved: Vec<Uuid> = match &room {
        Some(r) => sqlx::query_scalar(
            "SELECT student_id FROM enrollments WHERE room_id = $1 AND status = 'approved' AND student_id = ANY($2)",
        )
        .bind(r.id)
        .bind(&ids)
        .fetch_all(&state.db)
        .await?,
        None => ids.clone(),
    };
    let unknown: Vec<Uuid> = ids
        .iter()
        .copied()
        .filter(|id| {
            let student = by_id
                .get(id)
                .and_then(|r| Role::parse(&r.5))
                .is_some_and(authz::receives_certificates);
            !student || !approved.contains(id)
        })
        .collect();
    if !unknown.is_empty() {
        return Err(students_error(StatusCode::NOT_FOUND, "not_found", &unknown));
    }
    let pending: Vec<Uuid> = ids.iter().copied().filter(|id| !by_id[id].6).collect();
    if !pending.is_empty() {
        return Err(students_error(
            StatusCode::CONFLICT,
            "certificate_name_incomplete",
            &pending,
        ));
    }

    let mut planned = Vec::with_capacity(students.len());
    let (mut need_achievement, mut need_grade) = (Vec::new(), Vec::new());
    for (i, s) in students.iter().enumerate() {
        let a = match s.achievement.as_deref() {
            Some(raw) => text_field(
                state,
                Some(raw),
                MAX_ACHIEVEMENT_CHARS,
                &format!("students[{i}].achievement"),
            )?,
            None => None,
        }
        .or_else(|| default_achievement.clone());
        let g = match s.grade.as_deref() {
            Some(raw) => text_field(
                state,
                Some(raw),
                MAX_GRADE_CHARS,
                &format!("students[{i}].grade"),
            )?,
            None => None,
        }
        .or_else(|| default_grade.clone());
        if needs(Requirement::Achievement) && a.is_none() {
            need_achievement.push(s.id);
        }
        if needs(Requirement::Grade) && g.is_none() {
            need_grade.push(s.id);
        }
        let r = &by_id[&s.id];
        planned.push(PlannedStudent {
            id: s.id,
            full_name: r.1.clone(),
            short_name: r.2.clone(),
            achievement: a,
            grade: g,
        });
    }
    for (field, list) in [("achievement", need_achievement), ("grade", need_grade)] {
        if !list.is_empty() {
            return Err(students_error(
                StatusCode::BAD_REQUEST,
                "certificate_field_required",
                &list,
            )
            .with("field", field));
        }
    }
    Ok(IssuePlan {
        template,
        doc,
        kind,
        room,
        issued_on: body.issued_on,
        hijri: body.hijri,
        students: planned,
    })
}

/// The values printed on one certificate (plan section 4); dates keep Latin digits, the
/// document's `digits` applies when it is drawn.
pub(crate) fn certificate_values(
    state: &AppState,
    plan: &IssuePlan,
    s: &PlannedStudent,
    serial_display: &str,
) -> Values {
    let mut v = Values::new();
    v.set("student_full_name", s.full_name.clone());
    v.set("student_short_name", s.short_name.clone());
    if let Some(room) = &plan.room {
        v.set("room_name", room.name.clone());
        v.set("teacher_full_name", room.teacher_full_name.clone());
        v.set("teacher_name", room.teacher_name.clone());
    }
    if let Some(a) = &s.achievement {
        v.set("achievement", a.clone());
    }
    if let Some(g) = &s.grade {
        v.set("grade", g.clone());
    }
    let d = plan.issued_on;
    v.set(
        "date_hijri",
        format_hijri(plan.hijri.y, plan.hijri.m, plan.hijri.d),
    );
    v.set(
        "date_gregorian",
        format_gregorian(d.year(), d.month(), d.day()),
    );
    v.set("date_gregorian_numeric", d.format("%Y-%m-%d").to_string());
    v.set("serial", serial_display);
    v.set(
        "verify_url",
        format!("{}/c/{serial_display}", public_host(state)),
    );
    v
}

/// Inserts one certificate with a fresh serial (another serial is drawn on the rare clash)
/// and its image references. Returns its id and stored serial.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_certificate(
    conn: &mut PgConnection,
    state: &AppState,
    plan: &IssuePlan,
    s: &PlannedStudent,
    issued_by: Uuid,
    doc_json: &Value,
) -> ApiResult<(Uuid, String)> {
    for _ in 0..8 {
        let stored = serial::generate();
        let values = certificate_values(state, plan, s, &serial::display(&stored));
        let snapshot = json!({
            "doc": doc_json,
            "values": values,
            "template_name": plan.template.name,
        });
        let id: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO certificates (serial, template_id, student_id, room_id, issued_by, kind, printed_name, \
             achievement, grade, issued_on, hijri_year, hijri_month, hijri_day, snapshot) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) \
             ON CONFLICT (serial) DO NOTHING RETURNING id",
        )
        .bind(&stored)
        .bind(plan.template.id)
        .bind(s.id)
        .bind(plan.room.as_ref().map(|r| r.id))
        .bind(issued_by)
        .bind(plan.kind.key())
        .bind(&s.full_name)
        .bind(&s.achievement)
        .bind(&s.grade)
        .bind(plan.issued_on)
        .bind(plan.hijri.y)
        .bind(plan.hijri.m as i32)
        .bind(plan.hijri.d as i32)
        .bind(&snapshot)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(id) = id {
            for asset in plan.doc.asset_ids() {
                sqlx::query(
                    "INSERT INTO certificate_asset_refs (asset_id, certificate_id) VALUES ($1, $2)",
                )
                .bind(asset)
                .bind(id)
                .execute(&mut *conn)
                .await?;
            }
            return Ok((id, stored));
        }
    }
    tracing::error!("eight serial clashes in a row");
    Err(CodedError::server())
}

/// Students of the plan who received the same certificate (template, halaqah, achievement)
/// in the last 24 hours and still hold it.
async fn recent_duplicates(state: &AppState, plan: &IssuePlan) -> ApiResult<Vec<Uuid>> {
    let ids: Vec<Uuid> = plan.students.iter().map(|s| s.id).collect();
    let achievements: Vec<Option<String>> = plan
        .students
        .iter()
        .map(|s| s.achievement.clone())
        .collect();
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT c.student_id FROM certificates c \
         JOIN unnest($2::uuid[], $3::text[]) AS x(sid, ach) \
           ON c.student_id = x.sid AND c.achievement IS NOT DISTINCT FROM x.ach \
         WHERE c.template_id = $1 AND c.room_id IS NOT DISTINCT FROM $4 AND c.status = 'issued' \
           AND c.created_at > now() - interval '24 hours'",
    )
    .bind(plan.template.id)
    .bind(&ids)
    .bind(&achievements)
    .bind(plan.room.as_ref().map(|r| r.id))
    .fetch_all(&state.db)
    .await?;
    Ok(ids.into_iter().filter(|id| rows.contains(id)).collect())
}

// ---------------------------------------------------------------------------------------------
// POST /certificates
// ---------------------------------------------------------------------------------------------

/// `POST /api/certificates`: issues to up to 200 students in one transaction and answers
/// `201` with the created certificates. Refusals: see [`plan_issue`]; the same certificate
/// within 24 hours is `409 {error: "certificate_duplicate", students}` unless `force`.
pub async fn issue_certificates(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Json(body): Json<IssueBody>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let plan = plan_issue(&state, &user, &body).await?;
    if !body.force {
        let dup = recent_duplicates(&state, &plan).await?;
        if !dup.is_empty() {
            return Err(students_error(
                StatusCode::CONFLICT,
                "certificate_duplicate",
                &dup,
            ));
        }
    }
    let doc_json = serde_json::to_value(&plan.doc).map_err(|_| CodedError::server())?;
    let mut tx = state.db.begin().await?;
    let mut created = Vec::with_capacity(plan.students.len());
    for s in &plan.students {
        let (id, _) = insert_certificate(&mut tx, &state, &plan, s, user.id, &doc_json).await?;
        created.push(id);
    }
    let rows = load_certs(&mut tx, &created).await?;
    tx.commit().await?;
    let items: Vec<Value> = rows.iter().map(CertRow::to_json).collect();
    Ok((StatusCode::CREATED, Json(Value::Array(items))))
}

// ---------------------------------------------------------------------------------------------
// GET /certificates/issue-candidates
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct CandidatesQuery {
    pub template_id: Option<Uuid>,
    pub room_id: Option<Uuid>,
    pub q: Option<String>,
}

/// Search results without a halaqah (admin): at most this many.
const CANDIDATE_SEARCH_LIMIT: i64 = 20;

/// `GET /api/certificates/issue-candidates?template_id=&room_id=&q=`: the approved students of
/// the halaqah (in her scope), or for the admin without a halaqah a search by name or e-mail
/// (`q`, two characters at least). Each with `full_name`, `short_name`, `email` (admin only),
/// `name_parts_pending` and her `existing` certificates from this template.
pub async fn issue_candidates(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Query(q): Query<CandidatesQuery>,
) -> ApiResult<Json<Value>> {
    require(&user, Permission::CertificatesIssue)?;
    if let Some(tid) = q.template_id {
        let t = load_template(&state.db, tid).await?;
        check_template_open(&user, &t)?;
    }
    let full = sql_full_name("u.");
    let has = sql_has_parts("u.");
    let rows: Vec<(Uuid, String, String, String, bool)> = match q.room_id {
        Some(room_id) => {
            issuing_room(&state, &user, room_id).await?;
            sqlx::query_as(&format!(
                "SELECT u.id, {full}, u.name, u.email, {has} FROM enrollments e JOIN users u ON u.id = e.student_id \
                 WHERE e.room_id = $1 AND e.status = 'approved' ORDER BY {full}"
            ))
            .bind(room_id)
            .fetch_all(&state.db)
            .await?
        }
        None => {
            if authz::issuer_needs_room(user.role) {
                return Err(bad_request("room_required"));
            }
            let term = q.q.as_deref().map(str::trim).unwrap_or("");
            if term.chars().count() < 2 {
                return Ok(Json(json!([])));
            }
            let like = format!(
                "%{}%",
                term.replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            );
            sqlx::query_as(&format!(
                "SELECT u.id, {full}, u.name, u.email, {has} FROM users u \
                 WHERE u.role::text IN {roles} AND ({full} ILIKE $1 OR u.name ILIKE $1 OR u.email ILIKE $1) \
                 ORDER BY {full} LIMIT $2",
                roles = authz::CERTIFICATE_RECIPIENT_ROLES_SQL
            ))
            .bind(&like)
            .bind(CANDIDATE_SEARCH_LIMIT)
            .fetch_all(&state.db)
            .await?
        }
    };
    let ids: Vec<Uuid> = rows.iter().map(|r| r.0).collect();
    let existing: Vec<(Uuid, Uuid, String, NaiveDate, String)> = match q.template_id {
        Some(tid) => {
            sqlx::query_as(
                "SELECT student_id, id, serial, issued_on, status FROM certificates \
             WHERE template_id = $1 AND student_id = ANY($2) ORDER BY created_at DESC",
            )
            .bind(tid)
            .bind(&ids)
            .fetch_all(&state.db)
            .await?
        }
        None => Vec::new(),
    };
    let show_email = user.can(Permission::CertificatesAll);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|(id, full_name, short_name, email, has_parts)| {
            let mine: Vec<Value> = existing
                .iter()
                .filter(|e| e.0 == id)
                .map(|e| json!({ "id": e.1, "serial": serial::display(&e.2), "issued_on": e.3, "status": e.4 }))
                .collect();
            let mut v = json!({
                "id": id,
                "full_name": full_name,
                "short_name": short_name,
                "name_parts_pending": !has_parts,
                "existing": mine,
            });
            if show_email {
                v["email"] = json!(email);
            }
            v
        })
        .collect();
    Ok(Json(Value::Array(items)))
}

// ---------------------------------------------------------------------------------------------
// GET /certificates, /certificates/mine, POST /certificates/mine/seen
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ListQuery {
    pub room_id: Option<Uuid>,
    pub student_id: Option<Uuid>,
    pub template_id: Option<Uuid>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

pub const DEFAULT_PER_PAGE: i64 = 25;
pub const MAX_PER_PAGE: i64 = 100;

fn push_list_filters(
    qb: &mut QueryBuilder<'_, Postgres>,
    user: &AuthenticatedUser,
    q: &ListQuery,
) -> ApiResult<()> {
    authz::push_certificate_scope(qb, user.actor(), "c");
    if let Some(r) = q.room_id {
        qb.push(" AND c.room_id = ").push_bind(r);
    }
    if let Some(s) = q.student_id {
        qb.push(" AND c.student_id = ").push_bind(s);
    }
    if let Some(t) = q.template_id {
        qb.push(" AND c.template_id = ").push_bind(t);
    }
    if let Some(status) = q.status.as_deref().filter(|s| !s.is_empty()) {
        if !matches!(status, "issued" | "revoked" | "replaced") {
            return Err(bad_request("invalid_status").with("field", "status"));
        }
        qb.push(" AND c.status = ").push_bind(status.to_string());
    }
    if let Some(term) = q.q.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        let like = format!(
            "%{}%",
            term.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        let full = sql_full_name("u.");
        qb.push(" AND (c.printed_name ILIKE ")
            .push_bind(like.clone());
        qb.push(format!(" OR {full} ILIKE ")).push_bind(like);
        if let Some(s) = serial::normalize(term) {
            qb.push(" OR c.serial = ").push_bind(s);
        }
        qb.push(")");
    }
    Ok(())
}

/// `GET /api/certificates`: `{items, total, page, per_page}` (pages from 1). The admin sees
/// every certificate; a teacher or a supervisor those she issued and those of halaqat in her
/// scope. Filters: `room_id`, `student_id`, `template_id`, `status`, `q` (name or serial).
pub async fn list_certificates(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    require(&user, Permission::CertificatesIssue)?;
    let page = q.page.unwrap_or(1).max(1);
    let per_page = q
        .per_page
        .unwrap_or(DEFAULT_PER_PAGE)
        .clamp(1, MAX_PER_PAGE);
    let mut count: QueryBuilder<Postgres> = QueryBuilder::new(
        "SELECT COUNT(*) FROM certificates c JOIN users u ON u.id = c.student_id WHERE TRUE",
    );
    push_list_filters(&mut count, &user, &q)?;
    let total: i64 = count.build_query_scalar().fetch_one(&state.db).await?;
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(format!("{} WHERE TRUE", cert_select()));
    push_list_filters(&mut qb, &user, &q)?;
    qb.push(" ORDER BY c.created_at DESC, c.id LIMIT ")
        .push_bind(per_page)
        .push(" OFFSET ")
        .push_bind((page - 1) * per_page);
    let rows: Vec<CertRow> = qb.build_query_as().fetch_all(&state.db).await?;
    Ok(Json(json!({
        "items": rows.iter().map(CertRow::to_json).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "per_page": per_page,
    })))
}

/// `GET /api/certificates/mine`: `{items, unseen_count}`: her certificates in force (revoked
/// and replaced ones are not listed), newest first. Reading does not mark them seen.
pub async fn my_certificates(
    State(state): State<AppState>,
    user: AuthenticatedUser,
) -> ApiResult<Json<Value>> {
    let rows: Vec<CertRow> = sqlx::query_as(&format!(
        "{} WHERE c.student_id = $1 AND c.status = 'issued' ORDER BY c.created_at DESC",
        cert_select()
    ))
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let unseen = rows.iter().filter(|r| r.seen_at.is_none()).count();
    Ok(Json(json!({
        "items": rows.iter().map(CertRow::to_json).collect::<Vec<_>>(),
        "unseen_count": unseen,
    })))
}

/// `POST /api/certificates/mine/seen`: marks all her certificates seen (the badge clears).
pub async fn mark_mine_seen(
    State(state): State<AppState>,
    user: AuthenticatedUser,
) -> ApiResult<Json<Value>> {
    let n = sqlx::query(
        "UPDATE certificates SET seen_at = now() WHERE student_id = $1 AND seen_at IS NULL",
    )
    .bind(user.id)
    .execute(&state.db)
    .await?
    .rows_affected();
    Ok(Json(json!({ "updated": n, "unseen_count": 0 })))
}

// ---------------------------------------------------------------------------------------------
// POST /certificates/preview (the issue form's confirm step)
// ---------------------------------------------------------------------------------------------

/// Serial printed on an issue preview.
pub const PREVIEW_SERIAL: &str = "AF-SAMPL-E0000";

/// `POST /api/certificates/preview`: the issue body (its first student only; `force` and
/// `send_email` ignored), checked exactly as issuing is, rendered at 1400 px with the typed
/// texts and dates and a sample serial. Answers `{png_base64, width_px, height_px}`; nothing
/// is stored.
pub async fn issue_preview(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Json(mut body): Json<IssueBody>,
) -> ApiResult<Json<Value>> {
    body.students.truncate(1);
    let plan = plan_issue(&state, &user, &body).await?;
    let values = certificate_values(&state, &plan, &plan.students[0], PREVIEW_SERIAL);
    let qr = super::verify_address(&state, PREVIEW_SERIAL);
    let r = super::render_png(
        &state,
        plan.doc,
        values,
        qr,
        super::templates::PREVIEW_WIDTH_PX,
        true,
    )
    .await?;
    use base64::Engine;
    Ok(Json(json!({
        "png_base64": base64::engine::general_purpose::STANDARD.encode(&r.png),
        "width_px": r.width_px,
        "height_px": r.height_px,
    })))
}
