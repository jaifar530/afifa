// SPDX-License-Identifier: AGPL-3.0-or-later

//! Issuing certificates (AF-018 plan section 6 and the contract's scope rules), the issue
//! candidates, the staff list and "my certificates".
//!
//! Issuing only inserts rows, in one transaction: one certificate per student with a snapshot
//! of the template document and of every resolved value, so a later template edit changes
//! nothing on issued certificates. Files are rendered from the snapshot when asked for.
//!
//! AF-047: a certificate is issued held (`released_at` NULL) unless the issuer, holding
//! `certificates_release`, asks `release: true`; the student sees it only once handed over
//! ([`authz::CERTIFICATE_VISIBLE_SQL`]). The hand-over itself is in [`super::release`].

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
    /// AF-047: when it was handed over to the student (`None`: held), and by whom.
    pub released_at: Option<DateTime<Utc>>,
    pub released_by: Option<Uuid>,
    pub released_by_name: Option<String>,
}

/// `SELECT … FROM certificates c …` with the joins the answer needs (no `WHERE`).
pub(crate) fn cert_select() -> String {
    format!(
        "SELECT c.id, c.serial, c.template_id, COALESCE(t.name, c.snapshot->>'template_name') AS template_name, \
         c.kind, c.student_id, c.printed_name, {full} AS current_full_name, c.room_id, \
         c.snapshot->'values'->>'room_name' AS room_name, c.achievement, c.grade, c.issued_on, \
         c.hijri_year, c.hijri_month, c.hijri_day, c.status, c.issued_by, ib.name AS issued_by_name, \
         c.revoked_at, rb.serial AS replaced_by_serial, c.created_at, c.seen_at, \
         c.released_at, c.released_by, rl.name AS released_by_name \
         FROM certificates c \
         JOIN users u ON u.id = c.student_id \
         LEFT JOIN certificate_templates t ON t.id = c.template_id \
         LEFT JOIN users ib ON ib.id = c.issued_by \
         LEFT JOIN users rl ON rl.id = c.released_by \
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
            "released_at": self.released_at,
            "released_by": self.released_by,
            "released_by_name": self.released_by_name,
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
    /// Queue the `certificate_issued` e-mail (default true). AF-047: only with `release`.
    #[serde(default = "yes")]
    pub send_email: bool,
    /// AF-047: hand the certificates over at once (needs `certificates_release`); default
    /// false: they are held until «التسليم».
    #[serde(default)]
    pub release: bool,
}

/// The halaqah a certificate is issued in, with its teacher's names.
#[derive(Debug, Clone)]
pub(crate) struct RoomInfo {
    pub id: Uuid,
    pub name: String,
    pub teacher_full_name: String,
    pub teacher_name: String,
    /// AF-049 phase B3 (A5): `rooms.halaqah_type` (`hifz` is the column's default).
    pub halaqah_type: String,
    /// AF-049 phase B3 (A5): the مقرر of a course series; `None` in a free halaqah.
    pub course: Option<CourseInfo>,
}

/// AF-049 phase B3 (A5): the مقرر of a course series, as a certificate prints it.
#[derive(Debug, Clone)]
pub(crate) struct CourseInfo {
    /// `course_name`: «مقرر سورة الملك» for a derived name, else the stored name (D5).
    pub title: String,
    /// The سورة, `None` for a مقرر made by name only.
    pub surah: Option<i16>,
    /// `academic_year`: the year's name.
    pub academic_year: String,
}

impl RoomInfo {
    /// AF-049 phase B3 (A5): the الإنجاز used when none is typed, in a course series of a
    /// مقرر with a سورة: «حفظ سورة الملك» in a حفظ series, «مقرر سورة الملك» otherwise and
    /// for an attendance certificate (its wording reads «قد حضرت …»). `None` elsewhere.
    pub fn achievement_prefill(&self, kind: Option<Kind>) -> Option<String> {
        let surah = self.course.as_ref()?.surah?;
        let memorise = self.halaqah_type == "hifz" && kind != Some(Kind::Attendance);
        Some(crate::courses::surah::achievement_prefill(surah, memorise))
    }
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
    #[allow(clippy::type_complexity)]
    let (name, teacher_full_name, teacher_name, halaqah_type, course_name, surah, academic_year): (
        String,
        String,
        String,
        String,
        Option<String>,
        Option<i16>,
        Option<String>,
    ) = sqlx::query_as(&format!(
        "SELECT r.name, {full}, tu.name, r.halaqah_type::text, c.name_ar, c.surah, c.academic_year \
         FROM rooms r JOIN users tu ON tu.id = r.teacher_id LEFT JOIN courses c ON c.id = r.course_id \
         WHERE r.id = $1"
    ))
    .bind(room_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(not_found)?;
    let course = match (course_name, academic_year) {
        (Some(n), Some(year)) => Some(CourseInfo {
            title: crate::courses::surah::course_title(&n, surah),
            surah,
            academic_year: year,
        }),
        _ => None,
    };
    Ok(RoomInfo {
        id: room_id,
        name,
        teacher_full_name,
        teacher_name,
        halaqah_type,
        course,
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
            // AF-049 phase B3 (A5): the مقرر's fields need a halaqah as the room's do.
            if needs(Requirement::Room) || needs(Requirement::Course) {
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

    // Texts: the defaults, then each student's override. AF-049 phase B3 (A5): with no
    // achievement typed, a course series of a مقرر with a سورة gets its pre-fill.
    let default_achievement = text_field(
        state,
        body.achievement.as_deref(),
        MAX_ACHIEVEMENT_CHARS,
        "achievement",
    )?
    .or_else(|| {
        room.as_ref()
            .and_then(|r| r.achievement_prefill(Some(kind)))
    });
    let default_grade = text_field(state, body.grade.as_deref(), MAX_GRADE_CHARS, "grade")?;

    // Students: who they are, and that each may receive this certificate from this issuer.
    let ids: Vec<Uuid> = students.iter().map(|s| s.id).collect();
    let full = sql_full_name("u.");
    let has = sql_has_parts("u.");
    let rows: Vec<(Uuid, String, String, String, bool)> = sqlx::query_as(&format!(
        "SELECT u.id, {full}, u.name, u.role::text, {has} \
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
                .and_then(|r| Role::parse(&r.3))
                .is_some_and(authz::receives_certificates);
            !student || !approved.contains(id)
        })
        .collect();
    if !unknown.is_empty() {
        return Err(students_error(StatusCode::NOT_FOUND, "not_found", &unknown));
    }
    let pending: Vec<Uuid> = ids.iter().copied().filter(|id| !by_id[id].4).collect();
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
    if kind == Kind::Attendance {
        if let Some(r) = &room {
            check_attendance_share(state, r.id, &ids).await?;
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

/// The attendance of one student in a course series (D36): confirmed حلقات
/// only, present and late attended, excused absences and «لم تُعقد» left
/// out; `required` is the مقرر's share.
pub(crate) struct AttendanceShare {
    pub attended: u32,
    pub counted: u32,
    pub required: i16,
}

impl AttendanceShare {
    pub fn eligible(&self) -> bool {
        crate::attendance::rules::meets_share(self.attended, self.counted, self.required)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "attended": self.attended,
            "counted": self.counted,
            "percent": crate::attendance::rules::percent(self.attended, self.counted),
            "required": self.required,
            "eligible": self.eligible(),
        })
    }
}

/// The attendance shares of `students` in the series `room_id`, or `None`
/// for a room outside a مقرر (AF-018's attendance kind stays a label there).
pub(crate) async fn attendance_shares(
    state: &AppState,
    room_id: Uuid,
    students: &[Uuid],
) -> ApiResult<Option<Vec<(Uuid, AttendanceShare)>>> {
    let Some(facts) = crate::courses::series_of_room(&state.db, room_id).await? else {
        return Ok(None);
    };
    let Some(course) = facts.course else { return Ok(None) };
    let mut out = Vec::with_capacity(students.len());
    for id in students {
        let statuses = crate::attendance::confirmed_statuses(&state.db, room_id, *id).await?;
        let (attended, counted) = crate::attendance::rules::share(&statuses);
        out.push((*id, AttendanceShare { attended, counted, required: course.attendance_certificate_percent }));
    }
    Ok(Some(out))
}

/// D36: an attendance certificate for a course series is refused while any
/// of its حلقات is open (`409 attendance_open {sessions}`) and for a student
/// below the مقرر's share (`409 attendance_below_required {students}`).
async fn check_attendance_share(state: &AppState, room_id: Uuid, students: &[Uuid]) -> ApiResult<()> {
    let Some(shares) = attendance_shares(state, room_id, students).await? else {
        return Ok(());
    };
    let open = crate::attendance::open_sessions_of_room(&state.db, room_id, Utc::now()).await?;
    if !open.is_empty() {
        let list: Vec<Value> = open
            .iter()
            .map(|(id, n, title, at)| json!({ "id": id, "sequence_no": n, "title": title, "scheduled_at": at }))
            .collect();
        return Err(CodedError::new(StatusCode::CONFLICT, "attendance_open").with("sessions", Value::Array(list)));
    }
    let below: Vec<Value> = shares
        .iter()
        .filter(|(_, s)| !s.eligible())
        .map(|(id, s)| {
            let mut v = s.to_json();
            v["id"] = json!(id);
            v
        })
        .collect();
    if !below.is_empty() {
        return Err(CodedError::new(StatusCode::CONFLICT, "attendance_below_required").with("students", Value::Array(below)));
    }
    Ok(())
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
        // AF-049 phase B3 (A5): a free halaqah leaves the مقرر's fields unset (empty).
        if let Some(course) = &room.course {
            v.set("course_name", course.title.clone());
            if let Some(s) = course.surah {
                v.set("course_surah", crate::courses::surah::course_name_ar(s));
            }
            v.set("academic_year", course.academic_year.clone());
        }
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

/// One certificate row to insert (issuing and re-issuing). `values` are completed with the
/// serial and the verification address of the serial drawn.
pub(crate) struct NewCertificate<'a> {
    pub template_id: Option<Uuid>,
    pub template_name: &'a str,
    pub student_id: Uuid,
    pub room_id: Option<Uuid>,
    pub issued_by: Uuid,
    pub kind: &'a str,
    pub printed_name: &'a str,
    pub achievement: Option<&'a str>,
    pub grade: Option<&'a str>,
    pub issued_on: NaiveDate,
    pub hijri: (i32, i32, i32),
    pub doc: &'a CertificateDoc,
    pub doc_json: &'a Value,
    pub values: Values,
    /// AF-047: its hand-over state.
    pub release: NewRelease,
}

/// AF-047: the hand-over state of a new certificate.
#[derive(Debug, Clone, Copy)]
pub(crate) enum NewRelease {
    /// Held until «التسليم» (the default).
    Held,
    /// Handed over now (the database's `now()`) by this user.
    Now(Uuid),
    /// A re-issue keeps the old certificate's state (plan 3.6).
    Copy(Option<DateTime<Utc>>, Option<Uuid>),
}

/// Inserts one certificate with a fresh serial (another serial is drawn on the rare clash)
/// and its image references. Returns its id and stored serial.
pub(crate) async fn insert_new(
    conn: &mut PgConnection,
    state: &AppState,
    n: &NewCertificate<'_>,
) -> ApiResult<(Uuid, String)> {
    for _ in 0..8 {
        let stored = serial::generate();
        let shown = serial::display(&stored);
        let mut values = n.values.clone();
        values.set("serial", shown.clone());
        values.set("verify_url", format!("{}/c/{shown}", public_host(state)));
        let snapshot = json!({
            "doc": n.doc_json,
            "values": values,
            "template_name": n.template_name,
        });
        let (release_now, released_at, released_by) = match n.release {
            NewRelease::Held => (false, None, None),
            NewRelease::Now(by) => (true, None, Some(by)),
            NewRelease::Copy(at, by) => (false, at, by),
        };
        let id: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO certificates (serial, template_id, student_id, room_id, issued_by, kind, printed_name, \
             achievement, grade, issued_on, hijri_year, hijri_month, hijri_day, snapshot, released_at, released_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, \
             CASE WHEN $15 THEN now() ELSE $16 END, $17) \
             ON CONFLICT (serial) DO NOTHING RETURNING id",
        )
        .bind(&stored)
        .bind(n.template_id)
        .bind(n.student_id)
        .bind(n.room_id)
        .bind(n.issued_by)
        .bind(n.kind)
        .bind(n.printed_name)
        .bind(n.achievement)
        .bind(n.grade)
        .bind(n.issued_on)
        .bind(n.hijri.0)
        .bind(n.hijri.1)
        .bind(n.hijri.2)
        .bind(&snapshot)
        .bind(release_now)
        .bind(released_at)
        .bind(released_by)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(id) = id {
            for asset in n.doc.asset_ids() {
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

/// Queues the `certificate_issued` e-mail for one student in the issuing transaction (one per
/// certificate). It follows her "other e-mails" switch (AF-013). AF-047: answers whether one
/// was queued (not when mail is off or she switched these e-mails off).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn queue_email(
    conn: &mut PgConnection,
    state: &AppState,
    kind: Kind,
    student: Uuid,
    short_name: &str,
    email: &str,
    locale: &str,
    achievement: Option<&str>,
) -> ApiResult<bool> {
    let mut vars = crate::notifications::TemplateVars::new()
        .with("name", short_name)
        .with("kind_label", kind.label(locale))
        .with(
            "app_url",
            format!(
                "{}/certificates",
                state.config.app_base_url.trim_end_matches('/')
            ),
        );
    if let Some(a) = achievement {
        vars = vars.with("achievement", a);
    }
    let id = crate::notifications::enqueue_in_tx_returning_id(
        conn,
        &state.config,
        "certificate_issued",
        locale,
        email,
        Some(student),
        vars,
        None,
    )
    .await?;
    Ok(id.is_some())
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
/// AF-047: held unless `release: true` (which needs `certificates_release`, else `403` and
/// nothing issued); `send_email` acts only with `release`, within the 40-mail rule
/// ([`super::release::check_email_room`]).
pub async fn issue_certificates(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Json(body): Json<IssueBody>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    require(&user, Permission::CertificatesIssue)?;
    if body.release {
        require(&user, Permission::CertificatesRelease)?;
    }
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
    let send_email = body.release && body.send_email;
    let mut tx = state.db.begin().await?;
    if send_email {
        super::release::check_email_room(&mut tx, &state, plan.students.len()).await?;
    }
    let release = if body.release { NewRelease::Now(user.id) } else { NewRelease::Held };
    let mut created = Vec::with_capacity(plan.students.len());
    for s in &plan.students {
        let n = NewCertificate {
            template_id: Some(plan.template.id),
            template_name: &plan.template.name,
            student_id: s.id,
            room_id: plan.room.as_ref().map(|r| r.id),
            issued_by: user.id,
            kind: plan.kind.key(),
            printed_name: &s.full_name,
            achievement: s.achievement.as_deref(),
            grade: s.grade.as_deref(),
            issued_on: plan.issued_on,
            hijri: (plan.hijri.y, plan.hijri.m as i32, plan.hijri.d as i32),
            doc: &plan.doc,
            doc_json: &doc_json,
            values: certificate_values(&state, &plan, s, PREVIEW_SERIAL),
            release,
        };
        let (id, _) = insert_new(&mut tx, &state, &n).await?;
        created.push(id);
    }
    // AF-047: a held certificate gets no e-mail and no notice; one handed over now gets both,
    // as a later hand-over would.
    if body.release {
        super::release::hand_over(&mut tx, &state, &created, send_email).await?;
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
/// `name_parts_pending` and her `existing` certificates from this template. AF-049 phase B3
/// (A5): each also carries `achievement_default`, the الإنجاز issuing writes when none is typed
/// (the pre-fill of a course series of a مقرر with a سورة, for this template's kind), else null.
pub async fn issue_candidates(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Query(q): Query<CandidatesQuery>,
) -> ApiResult<Json<Value>> {
    require(&user, Permission::CertificatesIssue)?;
    let mut kind: Option<Kind> = None;
    if let Some(tid) = q.template_id {
        let t = load_template(&state.db, tid).await?;
        check_template_open(&user, &t)?;
        kind = Kind::parse(&t.kind);
    }
    let full = sql_full_name("u.");
    let has = sql_has_parts("u.");
    // AF-049 phase B3 (A5): the الإنجاز issuing writes when none is typed.
    let mut achievement_default: Option<String> = None;
    let rows: Vec<(Uuid, String, String, String, bool)> = match q.room_id {
        Some(room_id) => {
            let room = issuing_room(&state, &user, room_id).await?;
            achievement_default = room.achievement_prefill(kind);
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
    // AF-024 phase D (D36): an attendance template in a course series shows
    // each student's share and the open حلقات.
    let mut attendance: Option<Vec<(Uuid, AttendanceShare)>> = None;
    let mut open_sessions: Option<Vec<Value>> = None;
    if let (Some(tid), Some(room_id)) = (q.template_id, q.room_id) {
        let t = load_template(&state.db, tid).await?;
        if Kind::parse(&t.kind) == Some(Kind::Attendance) {
            attendance = attendance_shares(&state, room_id, &ids).await?;
            if attendance.is_some() {
                let open = crate::attendance::open_sessions_of_room(&state.db, room_id, Utc::now()).await?;
                open_sessions = Some(
                    open.iter()
                        .map(|(id, n, title, at)| json!({ "id": id, "sequence_no": n, "title": title, "scheduled_at": at }))
                        .collect(),
                );
            }
        }
    }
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
                "achievement_default": achievement_default,
            });
            if show_email {
                v["email"] = json!(email);
            }
            if let Some(share) = attendance.as_ref().and_then(|a| a.iter().find(|(sid, _)| *sid == id)) {
                v["attendance"] = share.1.to_json();
                if let Some(open) = &open_sessions {
                    v["attendance"]["open_sessions"] = json!(open.len());
                    // AF-024 phase E: which ones, so the issue screen links
                    // to their sheets (as the `attendance_open` refusal does).
                    v["attendance"]["open_list"] = Value::Array(open.clone());
                }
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
    /// AF-047: `true` handed over, `false` held (in force and not handed over yet).
    pub released: Option<String>,
    /// AF-047: the مقرر of the certificate's halaqah (`rooms.course_id`).
    pub course_id: Option<Uuid>,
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
    if let Some(course) = q.course_id {
        qb.push(" AND c.room_id IN (SELECT cr.id FROM rooms cr WHERE cr.course_id = ")
            .push_bind(course)
            .push(")");
    }
    match q.released.as_deref().filter(|s| !s.is_empty()) {
        None => {}
        Some("true") => {
            qb.push(" AND c.released_at IS NOT NULL AND c.released_at <= now()");
        }
        // Held: in force and not handed over yet (what a hand-over would take), so a revoked or
        // replaced certificate that was never handed over is not counted as waiting.
        Some("false") => {
            qb.push(" AND c.status = 'issued' AND (c.released_at IS NULL OR c.released_at > now())");
        }
        Some(_) => return Err(bad_request("invalid_released").with("field", "released")),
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
/// scope. Filters: `room_id`, `student_id`, `template_id`, `status`, `q` (name or serial);
/// AF-047 `released` (`true`/`false`) and `course_id`. For a holder of `certificates_release`
/// the answer also carries `certificate_emails_waiting` and `certificate_email_limit` (the
/// hand-over dialog's e-mail rule).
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
    let mut answer = json!({
        "items": rows.iter().map(CertRow::to_json).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "per_page": per_page,
    });
    if user.can(Permission::CertificatesRelease) {
        answer["certificate_emails_waiting"] = json!(super::release::emails_waiting(&state.db).await?);
        answer["certificate_email_limit"] = json!(super::release::CERTIFICATE_EMAIL_LIMIT);
    }
    Ok(Json(answer))
}

/// `GET /api/certificates/mine`: `{items, unseen_count}`: her certificates in force (revoked
/// and replaced ones are not listed), newest first. Reading does not mark them seen. AF-047:
/// only those handed over to her; a held one is not there at all.
pub async fn my_certificates(
    State(state): State<AppState>,
    user: AuthenticatedUser,
) -> ApiResult<Json<Value>> {
    let rows: Vec<CertRow> = sqlx::query_as(&format!(
        "{} WHERE c.student_id = $1 AND {} ORDER BY c.created_at DESC",
        cert_select(),
        authz::CERTIFICATE_VISIBLE_SQL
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
/// AF-047: only those handed over, so a held one keeps its «جديدة» badge for when it comes.
pub async fn mark_mine_seen(
    State(state): State<AppState>,
    user: AuthenticatedUser,
) -> ApiResult<Json<Value>> {
    let n = sqlx::query(&format!(
        "UPDATE certificates c SET seen_at = now() WHERE c.student_id = $1 AND c.seen_at IS NULL AND {}",
        authz::CERTIFICATE_VISIBLE_SQL
    ))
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

// ---------------------------------------------------------------------------------------------
// Revoke and re-issue (plan section 6)
// ---------------------------------------------------------------------------------------------

/// Longest revocation reason.
pub const MAX_REASON_CHARS: usize = 500;

#[derive(Deserialize)]
pub struct RevokeBody {
    #[serde(default)]
    pub reason: Option<String>,
}

fn not_issued() -> CodedError {
    CodedError::new(StatusCode::CONFLICT, "certificate_not_issued")
}

async fn answer_for(state: &AppState, id: Uuid) -> ApiResult<Value> {
    let mut conn = state.db.acquire().await?;
    let rows = load_certs(&mut conn, &[id]).await?;
    rows.first()
        .map(CertRow::to_json)
        .ok_or_else(CodedError::server)
}

/// `POST /api/certificates/{id}/revoke` `{reason}`: the admin any certificate, another issuer
/// only one she issued (`403` when she sees it but did not issue it, `404` when she does not
/// see it). AF-047: a supervisor also a certificate of her scope while it is held (once it is
/// handed over in the meantime, `403`). The reason is required and kept (never shown
/// publicly). Not reversible: a revoked or replaced certificate answers `409
/// certificate_not_issued`.
pub async fn revoke_certificate(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
    raw: axum::body::Bytes,
) -> ApiResult<Json<Value>> {
    require(&user, Permission::CertificatesIssue)?;
    let stored = super::files::load_visible(&state, &user, id).await?;
    let ground = super::files::check_manage(&state, &user, &stored).await?;
    let held_only = ground == authz::ManageGround::Held;
    // Parsed after the permission checks, so a refusal does not depend on the body.
    let body: RevokeBody = if raw.iter().all(u8::is_ascii_whitespace) {
        RevokeBody { reason: None }
    } else {
        serde_json::from_slice(&raw).map_err(|_| bad_request("invalid_body"))?
    };
    let reason = super::clean_line(body.reason.as_deref(), MAX_REASON_CHARS)
        .map_err(|_| {
            bad_request("certificate_field_too_long")
                .with("field", "reason")
                .with("max", MAX_REASON_CHARS)
        })?
        .ok_or_else(|| bad_request("certificate_revoke_reason_required"))?;
    let done = sqlx::query(
        "UPDATE certificates SET status = 'revoked', revoked_at = now(), revoked_by = $2, revoke_reason = $3 \
         WHERE id = $1 AND status = 'issued' AND (NOT $4 OR released_at IS NULL)",
    )
    .bind(id)
    .bind(user.id)
    .bind(&reason)
    .bind(held_only)
    .execute(&state.db)
    .await?
    .rows_affected();
    if done == 0 {
        if held_only {
            // Handed over since she looked: her right was only while it was held.
            let status: Option<String> = sqlx::query_scalar("SELECT status FROM certificates WHERE id = $1")
                .bind(id)
                .fetch_optional(&state.db)
                .await?;
            if status.as_deref() == Some("issued") {
                return Err(forbidden());
            }
        }
        return Err(not_issued());
    }
    Ok(Json(answer_for(&state, id).await?))
}

/// The fields of the certificate being re-issued that the new one copies.
#[derive(sqlx::FromRow)]
struct ReissuedRow {
    template_id: Option<Uuid>,
    room_id: Option<Uuid>,
    kind: String,
    achievement: Option<String>,
    grade: Option<String>,
    issued_on: NaiveDate,
    hijri_year: i32,
    hijri_month: i32,
    hijri_day: i32,
    released_at: Option<DateTime<Utc>>,
    released_by: Option<Uuid>,
    /// `released_at` is set and not in the future.
    released: bool,
}

#[derive(Deserialize)]
pub struct ReissueBody {
    /// Queue the `certificate_issued` e-mail for the new certificate (default true).
    #[serde(default = "yes")]
    pub send_email: bool,
}

/// `POST /api/certificates/{id}/reissue` (optional body `{send_email}`): a new certificate
/// with a new serial, the same snapshot (document, texts, dates, halaqah) and the student's
/// current four-part name; the old one becomes `replaced` and points to it. Same permission
/// rule as revoking. Answers `201` with the new certificate. AF-047 (plan 3.6): the new one
/// keeps the hand-over state (a held one stays held, a handed-over one stays visible), and
/// `send_email` acts only when it is handed over.
pub async fn reissue_certificate(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
    raw: axum::body::Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    require(&user, Permission::CertificatesIssue)?;
    let stored = super::files::load_visible(&state, &user, id).await?;
    let ground = super::files::check_manage(&state, &user, &stored).await?;
    let body: ReissueBody = if raw.iter().all(u8::is_ascii_whitespace) {
        ReissueBody { send_email: true }
    } else {
        serde_json::from_slice(&raw).map_err(|_| bad_request("invalid_body"))?
    };
    if stored.status != "issued" {
        return Err(not_issued());
    }
    let full = sql_full_name("u.");
    let has = sql_has_parts("u.");
    let (full_name, short_name, email, locale, has_parts): (String, String, String, String, bool) =
        sqlx::query_as(&format!(
            "SELECT {full}, u.name, u.email, u.preferred_language, {has} FROM users u WHERE u.id = $1"
        ))
        .bind(stored.student_id)
        .fetch_one(&state.db)
        .await?;
    if !has_parts {
        return Err(students_error(
            StatusCode::CONFLICT,
            "certificate_name_incomplete",
            &[stored.student_id],
        ));
    }
    let (doc, mut values, _) = super::files::snapshot_parts(&state, &stored)?;
    values.set("student_full_name", full_name.clone());
    values.set("student_short_name", short_name.clone());
    let template_name = stored.snapshot["template_name"]
        .as_str()
        .unwrap_or("")
        .to_string();

    let mut tx = state.db.begin().await?;
    // The old row, locked: it must still be in force.
    let old: Option<ReissuedRow> = sqlx::query_as(
        "SELECT template_id, room_id, kind, achievement, grade, issued_on, hijri_year, hijri_month, \
         hijri_day, released_at, released_by, (released_at IS NOT NULL AND released_at <= now()) AS released \
         FROM certificates WHERE id = $1 AND status = 'issued' FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(old) = old else {
        return Err(not_issued());
    };
    // AF-047: a right that rests on the certificate being held ends once it is handed over.
    if ground == authz::ManageGround::Held && old.released_at.is_some() {
        return Err(forbidden());
    }
    let kind = Kind::parse(&old.kind).ok_or_else(CodedError::server)?;
    let achievement = old.achievement;
    let doc_json = stored.snapshot["doc"].clone();
    let n = NewCertificate {
        template_id: old.template_id,
        template_name: &template_name,
        student_id: stored.student_id,
        room_id: old.room_id,
        issued_by: user.id,
        kind: kind.key(),
        printed_name: &full_name,
        achievement: achievement.as_deref(),
        grade: old.grade.as_deref(),
        issued_on: old.issued_on,
        hijri: (old.hijri_year, old.hijri_month, old.hijri_day),
        doc: &doc,
        doc_json: &doc_json,
        values,
        release: NewRelease::Copy(old.released_at, old.released_by),
    };
    let (new_id, _) = insert_new(&mut tx, &state, &n).await?;
    sqlx::query("UPDATE certificates SET status = 'replaced', replaced_by = $2 WHERE id = $1")
        .bind(id)
        .bind(new_id)
        .execute(&mut *tx)
        .await?;
    if body.send_email && old.released {
        queue_email(
            &mut tx,
            &state,
            kind,
            stored.student_id,
            &short_name,
            &email,
            &locale,
            achievement.as_deref(),
        )
        .await?;
    }
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(answer_for(&state, new_id).await?)))
}
