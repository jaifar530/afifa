// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase D: attendance (study section 12, owner comment C4).
//!
//! [`rules`] holds the decisions as pure functions; this module reads the
//! facts of a حلقة, builds its sheet (stored statuses next to the proposal),
//! and writes statuses, the confirmation («اعتماد الحضور») and «لم تُعقد»
//! under the edit rules of D34, with an audit row for every change after the
//! sheet was resolved.
//!
//! "Open" (due and not resolved) is decided in SQL by [`open_where`], shared
//! by the reminder jobs, the banners, the lists and the certificate check.

pub mod meet;
pub mod meet_rules;
pub mod rules;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::audit;
use crate::courses::{self, Course};
pub use rules::{CourseRules, Editor, SheetKind, Status};

use axum::http::StatusCode;

/// The SQL condition (on `sessions s`, `rooms r`, `courses c`) of a حلقة
/// whose attendance is open at the instant bound as `param`: a confirmed
/// series of a published, not archived مقرر, not cancelled, past its
/// scheduled end, with students, not resolved (D28: cancelled حلقات and
/// series without students are never due).
pub fn open_where(param: &str) -> String {
    format!("{OPEN_HEAD}{param}{OPEN_TAIL}")
}

/// [`open_where`] split around the instant, for a `QueryBuilder`
/// ([`push_open_where`]).
const OPEN_HEAD: &str = "s.attendance_confirmed_at IS NULL      AND s.status::text <> 'cancelled'      AND r.course_id IS NOT NULL AND r.series_state = 'confirmed' AND r.is_active      AND c.published_at IS NOT NULL AND c.archived_at IS NULL      AND s.scheduled_at + make_interval(mins => s.duration_minutes) <= ";
const OPEN_TAIL: &str = " AND EXISTS (SELECT 1 FROM session_attendance sa0 WHERE sa0.session_id = s.id)";

/// Pushes [`open_where`] with `now` bound (no leading `AND`).
pub fn push_open_where(qb: &mut sqlx::QueryBuilder<'_, sqlx::Postgres>, now: DateTime<Utc>) {
    qb.push(OPEN_HEAD);
    qb.push_bind(now);
    qb.push(OPEN_TAIL);
}

/// The facts of a حلقة the sheet needs.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct SessionFacts {
    pub id: Uuid,
    pub room_id: Uuid,
    pub room_name: String,
    pub teacher_id: Uuid,
    pub teacher_name: String,
    pub title: Option<String>,
    pub sequence_no: Option<i32>,
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: i32,
    pub status: String,
    pub venue: String,
    pub delivery_mode: String,
    /// AF-030: the حلقة or its series has a pasted Meet link.
    pub has_meet_link: bool,
    pub course_id: Option<Uuid>,
    pub series_state: Option<String>,
    pub room_active: bool,
    pub room_timezone: String,
    pub attendance_confirmed_at: Option<DateTime<Utc>>,
    pub attendance_confirmed_by: Option<Uuid>,
    pub confirmed_by_name: Option<String>,
    pub not_held_reason: Option<String>,
    /// AF-030 (plan 4.3): when the mode of this حلقة was last switched while
    /// it ran (`sessions.venue_changed_at`).
    pub venue_changed_at: Option<DateTime<Utc>>,
}

const FACTS_SELECT: &str = "SELECT s.id, s.room_id, r.name AS room_name, r.teacher_id, tu.name AS teacher_name, \
     s.title, s.sequence_no, s.scheduled_at, s.duration_minutes, s.status::text AS status, \
     COALESCE(s.venue, r.venue, 'livekit') AS venue, r.delivery_mode, \
     (COALESCE(NULLIF(btrim(s.meet_link), ''), NULLIF(btrim(r.meet_link), '')) IS NOT NULL) AS has_meet_link, \
     r.course_id, r.series_state, \
     r.is_active AS room_active, r.timezone AS room_timezone, \
     s.attendance_confirmed_at, s.attendance_confirmed_by, cu.name AS confirmed_by_name, s.not_held_reason, \
     s.venue_changed_at \
     FROM sessions s JOIN rooms r ON r.id = s.room_id JOIN users tu ON tu.id = r.teacher_id \
     LEFT JOIN users cu ON cu.id = s.attendance_confirmed_by";

impl SessionFacts {
    /// The kind of حلقة (study 12.2). AF-030: a Meet حلقة counts as one only
    /// while Meet is in effect ([`crate::join_link::meet_in_effect`]: a
    /// pasted link and the admin switch `meet_delivery_enabled`); otherwise
    /// it runs in the live room.
    pub fn kind(&self, meet_delivery_enabled: bool) -> SheetKind {
        if self.delivery_mode == courses::DELIVERY_IN_PERSON {
            SheetKind::InPerson
        } else if crate::join_link::meet_in_effect(Some(self.venue.as_str()), self.has_meet_link, meet_delivery_enabled) {
            SheetKind::Meet
        } else {
            SheetKind::Live
        }
    }

    pub fn resolved(&self) -> bool {
        self.attendance_confirmed_at.is_some()
    }

    pub fn cancelled(&self) -> bool {
        self.status == "cancelled"
    }

    /// «الحلقة N» (or its title), for e-mails, in-app entries and the audit.
    pub fn label(&self) -> String {
        session_label("ar", self.title.as_deref(), self.sequence_no)
    }
}

/// The name of a حلقة: its title, else «الحلقة N» (D7), else «حلقة».
pub fn session_label(locale: &str, title: Option<&str>, sequence_no: Option<i32>) -> String {
    if let Some(t) = title.map(str::trim).filter(|t| !t.is_empty()) {
        return t.to_string();
    }
    match (locale, sequence_no) {
        ("en", Some(n)) => format!("Session {n}"),
        ("fr", Some(n)) => format!("Séance {n}"),
        (_, Some(n)) => format!("الحلقة {n}"),
        ("en", None) => "Session".to_string(),
        ("fr", None) => "Séance".to_string(),
        (_, None) => "حلقة".to_string(),
    }
}

pub async fn load_facts(db: &PgPool, session_id: Uuid) -> Result<Option<SessionFacts>, sqlx::Error> {
    sqlx::query_as::<_, SessionFacts>(&format!("{FACTS_SELECT} WHERE s.id = $1"))
        .bind(session_id)
        .fetch_optional(db)
        .await
}

/// [`load_facts`] with the session row locked, so two writes of one sheet
/// run one after the other.
async fn load_facts_locked(conn: &mut PgConnection, session_id: Uuid) -> Result<Option<SessionFacts>, sqlx::Error> {
    sqlx::query_as::<_, SessionFacts>(&format!("{FACTS_SELECT} WHERE s.id = $1 FOR UPDATE OF s"))
        .bind(session_id)
        .fetch_optional(&mut *conn)
        .await
}

/// The مقرر of the حلقة's series and its values, if any.
pub async fn course_of(db: &PgPool, facts: &SessionFacts) -> Result<Option<Course>, sqlx::Error> {
    match facts.course_id {
        Some(id) => courses::load(db, id).await,
        None => Ok(None),
    }
}

/// D28: reminders, notices and lists follow this حلقة (a confirmed course
/// series that is not archived). Free rooms have the sheet, not the chase.
pub fn tracked(facts: &SessionFacts, course: Option<&Course>) -> bool {
    matches!(course, Some(c) if c.archived_at.is_none() && c.published_at.is_some())
        && facts.series_state.as_deref() == Some(courses::SERIES_CONFIRMED)
        && facts.room_active
}

/// One row of the sheet.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct SheetRow {
    pub student_id: Uuid,
    pub student_name: String,
    pub student_full_name: String,
    pub status: Option<String>,
    #[sqlx(skip)]
    pub proposed: Option<Status>,
    pub attendance_note: Option<String>,
    pub joined_at: Option<DateTime<Utc>>,
    pub left_at: Option<DateTime<Utc>>,
    pub join_clicks: i32,
    pub attendance_source: Option<String>,
    pub marked_by_name: Option<String>,
    pub marked_at: Option<DateTime<Utc>>,
    /// AF-030 (plan 6.2): her openings of the join link for this حلقة that
    /// counted as an arrival (outcome `enter` or `wait_start`) in the mode
    /// the sheet is held in now, and the first of them. On a حلقة switched
    /// to Meet these are her Meet openings, next to her room entry
    /// («دخلت الغرفة 16:01، ثم فتحت رابط Meet 16:25»).
    pub link_openings: i64,
    pub first_link_opening_at: Option<DateTime<Utc>>,
    /// AF-035 (plan 5.9): Google Meet's facts on her row: her stay in seconds,
    /// how her account was tied to her (`google_id` | `remembered` |
    /// `teacher`), her first joining and last leaving.
    pub present_seconds: Option<i32>,
    pub matched_by: Option<String>,
    pub meet_first_joined_at: Option<DateTime<Utc>>,
    pub meet_last_left_at: Option<DateTime<Utc>>,
}

/// SQL (on `session_attendance sa`, `join_link_hits h`, the mode bound as
/// `$2`): the openings of the join link that count on the sheet
/// ([`SheetRow::link_openings`]).
const OPENINGS_WHERE: &str = "h.session_id = sa.session_id AND h.user_id = sa.student_id \
     AND h.outcome IN ('enter', 'wait_start') AND h.mode = $2";

/// The rows of the sheet of `session_id`, held as `kind` (for the openings).
pub async fn load_rows(
    db: &PgPool,
    session_id: Uuid,
    kind: SheetKind,
) -> Result<Vec<SheetRow>, sqlx::Error> {
    sqlx::query_as::<_, SheetRow>(&format!(
        "SELECT sa.student_id, u.name AS student_name, {full} AS student_full_name, sa.status, \
         sa.attendance_note, sa.joined_at, sa.left_at, sa.join_clicks, sa.attendance_source, \
         mu.name AS marked_by_name, sa.marked_at, sa.present_seconds, sa.matched_by, \
         sa.meet_first_joined_at, sa.meet_last_left_at, \
         (SELECT COUNT(*) FROM join_link_hits h WHERE {OPENINGS_WHERE}) AS link_openings, \
         (SELECT MIN(h.hit_at) FROM join_link_hits h WHERE {OPENINGS_WHERE}) AS first_link_opening_at \
         FROM session_attendance sa JOIN users u ON u.id = sa.student_id \
         LEFT JOIN users mu ON mu.id = sa.marked_by \
         WHERE sa.session_id = $1 ORDER BY {full}",
        full = crate::name_parts::sql_full_name("u.")
    ))
    .bind(session_id)
    .bind(kind.join_mode().key())
    .fetch_all(db)
    .await
}

/// SQL (on `sessions s`): when the أميرة's reminder e-mail was **sent**
/// (fix pass 1, finding 1: a claim whose e-mail is still queued, held or was
/// dropped does not count).
pub const REMINDER_SENT_SQL: &str = "(SELECT n.sent_at FROM reminder_claims rc \
     JOIN notifications n ON n.id = rc.notification_id \
     WHERE rc.claim_key = 'attendance_teacher:' || s.id::text AND n.status = 'sent')";

/// SQL (on `sessions s`): when her مشرفة (or the admins) was told: the notice
/// e-mail was sent; or, where no e-mail stands for it (e-mail off, nobody
/// with a verified address), the in-app notice was written.
pub const SUPERVISOR_TOLD_SQL: &str = "COALESCE( \
     (SELECT n.sent_at FROM reminder_claims rc JOIN notifications n ON n.id = rc.notification_id \
        WHERE rc.claim_key = 'attendance_notice:' || s.id::text AND n.status = 'sent'), \
     CASE WHEN NOT EXISTS (SELECT 1 FROM reminder_claims rc2 \
            WHERE rc2.claim_key = 'attendance_notice:' || s.id::text AND rc2.notification_id IS NOT NULL) \
          THEN (SELECT MIN(ia.created_at) FROM in_app_notifications ia WHERE ia.kind = 'attendance_notice' \
                AND ia.dedupe_key = 'attendance_notice:' || s.id::text) END)";

/// When the أميرة's reminder e-mail was sent, and when her مشرفة (or the
/// admin) was told ([`REMINDER_SENT_SQL`], [`SUPERVISOR_TOLD_SQL`]).
pub async fn chase_times(db: &PgPool, session_id: Uuid) -> Result<(Option<DateTime<Utc>>, Option<DateTime<Utc>>), sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {REMINDER_SENT_SQL}, {SUPERVISOR_TOLD_SQL} FROM sessions s WHERE s.id = $1"
    ))
    .bind(session_id)
    .fetch_one(db)
    .await
}

/// The state of a sheet for the website.
pub fn sheet_state(facts: &SessionFacts, due: bool) -> &'static str {
    if facts.cancelled() {
        "cancelled"
    } else if facts.not_held_reason.is_some() {
        "not_held"
    } else if facts.resolved() {
        "confirmed"
    } else if due {
        "open"
    } else {
        "not_due"
    }
}

/// What a write asks.
#[derive(Clone, Debug)]
pub enum Write {
    /// Set statuses (`None` clears one, only before the sheet is resolved),
    /// optionally the old route's notes, and confirm when asked.
    Statuses {
        changes: Vec<(Uuid, Option<Status>)>,
        notes: Option<Vec<(Uuid, Option<String>)>>,
        confirm: bool,
    },
    /// Close as «لم تُعقد» with a reason.
    NotHeld { reason: String },
}

fn refuse(status: StatusCode, code: &'static str) -> CodedError {
    CodedError::new(status, code)
}

pub const MAX_REASON_CHARS: usize = 300;

/// Writes a sheet as `editor` (already decided from the room relation), in
/// one transaction with the session row locked: the D34 window, the
/// confirmation and «لم تُعقد» rules, `marked_by`, an audit row per change
/// after resolution, and, when the sheet becomes resolved, the queued
/// reminder e-mail dropped and the in-app entries of the حلقة marked read.
pub async fn write(
    db: &PgPool,
    who: audit::Who<'_>,
    actor_id: Uuid,
    editor: Editor,
    session_id: Uuid,
    op: Write,
    now: DateTime<Utc>,
) -> Result<(), CodedError> {
    let mut tx = db.begin().await?;
    let facts = load_facts_locked(&mut tx, session_id)
        .await?
        .ok_or_else(|| refuse(StatusCode::NOT_FOUND, "not_found"))?;
    let course = match facts.course_id {
        Some(id) => courses::load(&mut *tx, id).await?,
        None => None,
    };
    let rules = course.as_ref().map(CourseRules::from_course);
    if facts.cancelled() {
        return Err(refuse(StatusCode::CONFLICT, "session_cancelled"));
    }
    // Fix pass 1 (finding 11): outside a مقرر the مشرفة only views, and
    // there is no confirmation or «لم تُعقد» (D28 is a course rule).
    if facts.course_id.is_none() {
        if editor == Editor::Supervisor {
            return Err(refuse(StatusCode::FORBIDDEN, "forbidden"));
        }
        if matches!(op, Write::NotHeld { .. } | Write::Statuses { confirm: true, .. }) {
            return Err(refuse(StatusCode::BAD_REQUEST, crate::courses::registration::CODE_NOT_A_SERIES));
        }
    }
    if let Some(code) = rules::edit_refusal(editor, rules.as_ref(), facts.attendance_confirmed_at, now) {
        let status = if code == rules::CODE_READ_ONLY { StatusCode::CONFLICT } else { StatusCode::FORBIDDEN };
        let mut e = refuse(status, code);
        if code == rules::CODE_WINDOW_CLOSED {
            if let (Some(r), Some(at)) = (rules.as_ref(), facts.attendance_confirmed_at) {
                e = e.with("edit_until", json!(rules::edit_until(r.tz, at, r.edit_days)));
            }
        }
        return Err(e);
    }
    let was_resolved = facts.resolved();
    let label = format!("{} — {}", facts.room_name, facts.label());
    let target = audit::Target::session(facts.id, &label);

    match op {
        Write::Statuses { changes, notes, confirm } => {
            if facts.not_held_reason.is_some() && !confirm && (!changes.is_empty() || notes.is_some()) {
                return Err(refuse(StatusCode::CONFLICT, "attendance_not_held"));
            }
            if confirm && now < facts.scheduled_at {
                return Err(refuse(StatusCode::CONFLICT, "attendance_too_early"));
            }
            if was_resolved && changes.iter().any(|(_, s)| s.is_none()) {
                return Err(refuse(StatusCode::CONFLICT, "attendance_incomplete"));
            }
            let current: Vec<(Uuid, Option<String>)> =
                sqlx::query_as("SELECT student_id, status FROM session_attendance WHERE session_id = $1")
                    .bind(session_id)
                    .fetch_all(&mut *tx)
                    .await?;
            let unknown: Vec<Uuid> = changes
                .iter()
                .map(|(id, _)| *id)
                .chain(notes.iter().flatten().map(|(id, _)| *id))
                .filter(|id| !current.iter().any(|(sid, _)| sid == id))
                .collect();
            if !unknown.is_empty() {
                return Err(refuse(StatusCode::BAD_REQUEST, "attendance_unknown_student").with("students", json!(unknown)));
            }
            for (student_id, status) in &changes {
                let from = current.iter().find(|(id, _)| id == student_id).and_then(|(_, s)| s.clone());
                let to = status.map(|s| s.as_str().to_string());
                if from == to {
                    continue;
                }
                sqlx::query(
                    "UPDATE session_attendance SET status = $3, marked_by = $4, marked_at = $5 \
                     WHERE session_id = $1 AND student_id = $2",
                )
                .bind(session_id)
                .bind(student_id)
                .bind(to.as_deref())
                .bind(actor_id)
                .bind(now)
                .execute(&mut *tx)
                .await?;
                // When the status is cleared, `attended` goes back to undecided.
                if to.is_none() {
                    sqlx::query("UPDATE session_attendance SET attended = false WHERE session_id = $1 AND student_id = $2")
                        .bind(session_id)
                        .bind(student_id)
                        .execute(&mut *tx)
                        .await?;
                }
                if was_resolved {
                    audit::record(
                        &mut tx,
                        who,
                        audit::Action::AttendanceChanged,
                        target,
                        json!({ "session_id": session_id, "student_id": student_id, "from": from, "to": to }),
                        None,
                    )
                    .await?;
                }
            }
            if let Some(notes) = &notes {
                for (student_id, note) in notes {
                    sqlx::query(
                        "UPDATE session_attendance SET attendance_note = $3 WHERE session_id = $1 AND student_id = $2",
                    )
                    .bind(session_id)
                    .bind(student_id)
                    .bind(note.as_deref())
                    .execute(&mut *tx)
                    .await?;
                }
            }
            if confirm {
                let missing: Vec<Uuid> = sqlx::query_scalar(
                    "SELECT student_id FROM session_attendance WHERE session_id = $1 AND status IS NULL",
                )
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await?;
                if !missing.is_empty() {
                    return Err(refuse(StatusCode::CONFLICT, "attendance_incomplete").with("students", json!(missing)));
                }
                if let Some(reason) = &facts.not_held_reason {
                    audit::record(
                        &mut tx,
                        who,
                        audit::Action::AttendanceNotHeldChanged,
                        target,
                        json!({ "session_id": session_id, "from": reason, "to": Value::Null }),
                        None,
                    )
                    .await?;
                }
                // AF-035: undecided participants of a Meet reading become
                // «غير مسجّلة»; the sheet was confirmed by a person.
                meet::on_confirmed_by_person(&mut tx, session_id, actor_id, now).await?;
                // The first confirmation is the fact (D28); corrections keep it.
                sqlx::query(
                    "UPDATE sessions SET attendance_confirmed_at = COALESCE(attendance_confirmed_at, $2), \
                     attendance_confirmed_by = COALESCE(attendance_confirmed_by, $3), not_held_reason = NULL \
                     WHERE id = $1",
                )
                .bind(session_id)
                .bind(now)
                .bind(actor_id)
                .execute(&mut *tx)
                .await?;
            }
        }
        Write::NotHeld { reason } => {
            let reason = reason.trim().to_string();
            if reason.is_empty() {
                return Err(refuse(StatusCode::BAD_REQUEST, "reason_required"));
            }
            if reason.chars().count() > MAX_REASON_CHARS {
                return Err(refuse(StatusCode::BAD_REQUEST, "reason_too_long").with("max", MAX_REASON_CHARS));
            }
            // Fix pass 1 (finding 5): no control or bidi characters.
            if crate::text_policy::check(&reason).is_err() {
                return Err(refuse(StatusCode::BAD_REQUEST, crate::text_policy::ERR_INVALID_TEXT));
            }
            if now < facts.scheduled_at {
                return Err(refuse(StatusCode::CONFLICT, "attendance_too_early"));
            }
            if was_resolved && facts.not_held_reason.as_deref() != Some(reason.as_str()) {
                audit::record(
                    &mut tx,
                    who,
                    audit::Action::AttendanceNotHeldChanged,
                    target,
                    json!({ "session_id": session_id, "from": facts.not_held_reason, "to": reason }),
                    None,
                )
                .await?;
            }
            sqlx::query(
                "UPDATE sessions SET attendance_confirmed_at = COALESCE(attendance_confirmed_at, $2), \
                 attendance_confirmed_by = COALESCE(attendance_confirmed_by, $3), not_held_reason = $4 \
                 WHERE id = $1",
            )
            .bind(session_id)
            .bind(now)
            .bind(actor_id)
            .bind(&reason)
            .execute(&mut *tx)
            .await?;
        }
    }

    let resolved_now: bool =
        sqlx::query_scalar("SELECT attendance_confirmed_at IS NOT NULL FROM sessions WHERE id = $1")
            .bind(session_id)
            .fetch_one(&mut *tx)
            .await?;
    if resolved_now && !was_resolved {
        settle_chase(&mut tx, session_id, now).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// "Confirming at any point stops what has not been sent" (D32, D33): the
/// reminder e-mail still waiting in the queue is dropped, and the in-app
/// entries about this حلقة are marked read.
pub(crate) async fn settle_chase(conn: &mut PgConnection, session_id: Uuid, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE notifications SET status = 'dropped', last_error = 'attendance resolved' \
         WHERE status = 'queued' AND id IN ( \
           SELECT notification_id FROM reminder_claims \
           WHERE claim_key = 'attendance_teacher:' || $1::text AND notification_id IS NOT NULL)",
    )
    .bind(session_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE in_app_notifications SET read_at = $2 \
         WHERE read_at IS NULL AND kind IN ('attendance_due', 'attendance_notice', 'meet_attendance_left') \
         AND payload->>'session_id' = $1::text",
    )
    .bind(session_id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// D36: the confirmed statuses of one student in one series, oldest first,
/// left out: «لم تُعقد» and undecided rows.
pub async fn confirmed_statuses(
    db: &PgPool,
    room_id: Uuid,
    student_id: Uuid,
) -> Result<Vec<Status>, sqlx::Error> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT sa.status FROM session_attendance sa JOIN sessions s ON s.id = sa.session_id \
         WHERE s.room_id = $1 AND sa.student_id = $2 AND s.attendance_confirmed_at IS NOT NULL \
         AND s.not_held_reason IS NULL AND s.status::text <> 'cancelled' AND sa.status IS NOT NULL \
         ORDER BY s.scheduled_at",
    )
    .bind(room_id)
    .bind(student_id)
    .fetch_all(db)
    .await?;
    Ok(rows.iter().filter_map(|s| Status::parse(s)).collect())
}

/// The open حلقات of a series (D36: no attendance certificate while any is
/// open): id, number, title, date.
pub async fn open_sessions_of_room(
    db: &PgPool,
    room_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Vec<(Uuid, Option<i32>, Option<String>, DateTime<Utc>)>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT s.id, s.sequence_no, s.title, s.scheduled_at FROM sessions s \
         JOIN rooms r ON r.id = s.room_id JOIN courses c ON c.id = r.course_id \
         WHERE {open} AND r.id = $2 ORDER BY s.scheduled_at",
        open = open_where("$1")
    ))
    .bind(now)
    .bind(room_id)
    .fetch_all(db)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(session_label("ar", Some("  حلقة أنس "), Some(3)), "حلقة أنس");
        assert_eq!(session_label("ar", Some(" "), Some(3)), "الحلقة 3");
        assert_eq!(session_label("en", None, Some(3)), "Session 3");
        assert_eq!(session_label("fr", None, Some(3)), "Séance 3");
        assert_eq!(session_label("ar", None, None), "حلقة");
    }

    #[test]
    fn open_where_names_every_rule() {
        let w = open_where("$1");
        for part in [
            "attendance_confirmed_at IS NULL",
            "<> 'cancelled'",
            "series_state = 'confirmed'",
            "archived_at IS NULL",
            "make_interval(mins => s.duration_minutes) <= $1",
            "session_attendance",
        ] {
            assert!(w.contains(part), "{part}");
        }
    }
}
