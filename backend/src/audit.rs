// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-019 phase 2: the audit log (`audit_log`, migration 041; study 9.3).
//!
//! One row per audited change, written by [`record`] **in the same
//! transaction as the change**, so a change that rolls back leaves no row and
//! a row never describes a change that did not happen. Nothing in the
//! application updates or deletes a row (a test greps the source for it); the
//! admin reads them through `GET /api/admin/audit-log` ([`list`]).
//!
//! Sign-ins, grades and ordinary teaching actions are not audited (the
//! product-events table counts those). Phase 4 adds the supervisor
//! assignments; the supervisor's own actions come in phase 5.

use std::net::IpAddr;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::api::extractors::AuthenticatedUser;
use crate::authz::Role;

/// The audited actions. The stored text is [`Action::as_str`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// `{from, to, dropped_enrollments}`
    RoleChanged,
    /// `{role, email_sent}`
    StaffInvited,
    /// `{key, from, to}`: a role switch or an application setting.
    SettingChanged,
    /// `{role}`
    UserDeleted,
    /// `{from, to}`
    UserEmailChanged,
    /// `{name, teacher_id}`
    RoomPurged,
    /// `{}`; the actor is the `create-admin` command.
    AdminCreated,
    /// AF-019 phase 4, a teacher gets a supervisor: `{from: null, to}`.
    SupervisorAssigned,
    /// A teacher moves to another supervisor: `{from, to}`.
    SupervisorChanged,
    /// A teacher is left without a supervisor: `{from, to: null}`.
    SupervisorUnassigned,
    /// AF-019 phase 5, a student's enrolment moved to another halaqah (admin
    /// or supervisor): `{student_id, from_room_id, to_room_id}`.
    EnrollmentMoved,
    /// AF-024: the admin marked a student's university e-mail verified by
    /// hand: `{email, manual: true}`.
    UniversityEmailVerified,
    /// AF-024 phase D (D34): a student's status changed on a sheet that was
    /// already taken: `{session_id, student_id, from, to}`.
    AttendanceChanged,
    /// AF-024 phase D: a taken sheet closed as «لم تُعقد», or a closed one
    /// taken after all: `{session_id, from, to}` (the reason, or null).
    AttendanceNotHeldChanged,
    /// AF-024 phase E (D9, D10): a change request approved: `{request_id,
    /// scope, kind, from, to, applied_count, note}` (target: the حلقة, or the
    /// series for a series-wide request).
    ChangeRequestApproved,
    /// A change request rejected: `{request_id, scope, kind, note}`.
    ChangeRequestRejected,
    /// AF-024 phase E (D1): next year's مقرر cloned from this one:
    /// `{source_id, drafts, skipped}` (target: the new course).
    CourseCloned,
    /// A finished مقرر archived (read-only for everyone): `{}`.
    CourseArchived,
    /// The admin's exception: an archived مقرر unarchived: `{}`.
    CourseUnarchived,
    /// AF-024 fix pass 1 (finding 6): a student removed from a course series
    /// (admin or مشرفة): `{student_id, room_id}`.
    EnrollmentRemoved,
    /// AF-024 fix pass 1 (finding 4): the admin changed a user's institution:
    /// `{from, to}` (codes), target type `user`. AF-031 (B4): also an
    /// institution itself created, changed or deleted, target type
    /// `institution` (label: its code): `{op, code, from?, to?}`.
    InstitutionChanged,
    /// AF-030: the mode of a series or a حلقة, or its pasted Meet link,
    /// changed: `{scope: "room" | "session", from, to, link_changed}` (venue
    /// values; the link itself is never written).
    VenueChanged,
    /// AF-030: the admin replaced a series' join code («رابط جديد»):
    /// `{from, to}` (display form; a code is not a secret).
    JoinCodeRegenerated,
    /// AF-030 (plan 4.3): the mode in effect of a حلقة in progress changed
    /// (the switch): `{from, to, apply_to_series}` (mode values; never the
    /// Meet link).
    SessionVenueSwitched,
    /// AF-039: a forgotten حلقة (past its scheduled end, still `in_progress`)
    /// completed when its أميرة started another: `{reason: "next_started",
    /// new_session_id, connected, scheduled_at, duration_minutes}`.
    SessionAutoCompleted,
    /// AF-035 (plan 5.4) «بدأت تلقائيًا»: a scheduled حلقة in a Meet room
    /// made by Afifa started by the server because its أميرة's Google account
    /// was seen in the running meeting: `{reason: "teacher_in_meet",
    /// teacher_id, matched_by: "owner" | "identity", meet_open}`. The actor
    /// is the server (`system`).
    SessionAutoStarted,
    /// AF-042: a help video created, changed or deleted, or the catalogue
    /// imported: `{op, code?, from?, to?}` (`op` = created, updated, deleted,
    /// imported; the video ID itself is never written, only `has_video`).
    /// Target type `help_video` (label: its code, or `import`).
    HelpVideoChanged,
    /// AF-046 (build notes 1.6): an أميرة's pending series approved by the
    /// admin, مشرفة المنصة or her مشرفة: `{course_id, teacher_id, note}`
    /// (target: the series).
    SeriesApproved,
    /// The same, returned to her for changes: `{course_id, teacher_id, note}`.
    SeriesReturned,
    /// `courses.series_approval` turned off: every pending or returned series
    /// approved at once: `{count}` (target: the setting).
    SeriesApprovedAll,
    /// AF-046: every course of an academic year copied into another:
    /// `{source_year_id, weeks, courses, drafts}` (target: the new year).
    AcademicYearCopied,
    /// AF-046: a year's courses moved into another year and the year deleted:
    /// `{from_id, from_name, courses}` (target: the year kept).
    AcademicYearMerged,
    /// AF-049: the سورة of a مقرر changed on its edit: `{surah: {from, to},
    /// name_ar: {from, to}, series_renamed}` (D8: a derived name and the
    /// default-named series follow). The clone's row carries `surah: {from,
    /// to}` too.
    CourseSurahChanged,
}

impl Action {
    pub const ALL: [Action; 33] = [
        Action::RoleChanged,
        Action::StaffInvited,
        Action::SettingChanged,
        Action::UserDeleted,
        Action::UserEmailChanged,
        Action::RoomPurged,
        Action::AdminCreated,
        Action::SupervisorAssigned,
        Action::SupervisorChanged,
        Action::SupervisorUnassigned,
        Action::EnrollmentMoved,
        Action::UniversityEmailVerified,
        Action::AttendanceChanged,
        Action::AttendanceNotHeldChanged,
        Action::ChangeRequestApproved,
        Action::ChangeRequestRejected,
        Action::CourseCloned,
        Action::CourseArchived,
        Action::CourseUnarchived,
        Action::EnrollmentRemoved,
        Action::InstitutionChanged,
        Action::VenueChanged,
        Action::JoinCodeRegenerated,
        Action::SessionVenueSwitched,
        Action::SessionAutoCompleted,
        Action::SessionAutoStarted,
        Action::HelpVideoChanged,
        Action::SeriesApproved,
        Action::SeriesReturned,
        Action::SeriesApprovedAll,
        Action::AcademicYearCopied,
        Action::AcademicYearMerged,
        Action::CourseSurahChanged,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Action::RoleChanged => "role_changed",
            Action::StaffInvited => "staff_invited",
            Action::SettingChanged => "setting_changed",
            Action::UserDeleted => "user_deleted",
            Action::UserEmailChanged => "user_email_changed",
            Action::RoomPurged => "room_purged",
            Action::AdminCreated => "admin_created",
            Action::SupervisorAssigned => "supervisor_assigned",
            Action::SupervisorChanged => "supervisor_changed",
            Action::SupervisorUnassigned => "supervisor_unassigned",
            Action::EnrollmentMoved => "enrollment_moved",
            Action::UniversityEmailVerified => "university_email_verified",
            Action::AttendanceChanged => "attendance_changed",
            Action::AttendanceNotHeldChanged => "attendance_not_held_changed",
            Action::ChangeRequestApproved => "change_request_approved",
            Action::ChangeRequestRejected => "change_request_rejected",
            Action::CourseCloned => "course_cloned",
            Action::CourseArchived => "course_archived",
            Action::CourseUnarchived => "course_unarchived",
            Action::EnrollmentRemoved => "enrollment_removed",
            Action::InstitutionChanged => "institution_changed",
            Action::VenueChanged => "venue_changed",
            Action::JoinCodeRegenerated => "join_code_regenerated",
            Action::SessionVenueSwitched => "session_venue_switched",
            Action::SessionAutoCompleted => "session_auto_completed",
            Action::SessionAutoStarted => "session_auto_started",
            Action::HelpVideoChanged => "help_video_changed",
            Action::SeriesApproved => "series_approved",
            Action::SeriesReturned => "series_returned",
            Action::SeriesApprovedAll => "series_approved_all",
            Action::AcademicYearCopied => "academic_year_copied",
            Action::AcademicYearMerged => "academic_year_merged",
            Action::CourseSurahChanged => "course_surah_changed",
        }
    }

    pub fn parse(s: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.as_str() == s)
    }
}

/// Who made the change.
#[derive(Clone, Copy, Debug)]
pub enum Who<'a> {
    /// A signed-in user (an admin, AF-031 platform staff, or for some
    /// actions a مشرفة الأميرات).
    User {
        id: Uuid,
        email: &'a str,
        role: Role,
    },
    /// The server commands (`create-admin`, AF-031 `promote-admin` and
    /// `demote-admin`): no account, stored as e-mail and role `cli`.
    Cli,
    /// AF-039: the server itself (AF-035's automatic start): no account,
    /// stored as e-mail and role `system`.
    System,
}

impl<'a> From<&'a AuthenticatedUser> for Who<'a> {
    fn from(auth: &'a AuthenticatedUser) -> Self {
        Who::User {
            id: auth.id,
            email: &auth.email,
            role: auth.role,
        }
    }
}

/// What was changed. `label` is the e-mail or name at the time.
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    pub kind: &'static str,
    pub id: Option<Uuid>,
    pub label: Option<&'a str>,
}

impl<'a> Target<'a> {
    pub fn user(id: Uuid, email: &'a str) -> Self {
        Target {
            kind: "user",
            id: Some(id),
            label: Some(email),
        }
    }

    pub fn room(id: Uuid, name: &'a str) -> Self {
        Target {
            kind: "room",
            id: Some(id),
            label: Some(name),
        }
    }

    /// AF-024 phase D: a حلقة (`label`: its series and number).
    pub fn session(id: Uuid, label: &'a str) -> Self {
        Target {
            kind: "session",
            id: Some(id),
            label: Some(label),
        }
    }

    /// AF-024 phase E: a مقرر (`label`: its Arabic name).
    pub fn course(id: Uuid, name: &'a str) -> Self {
        Target {
            kind: "course",
            id: Some(id),
            label: Some(name),
        }
    }

    /// AF-031: an institution (no uuid; `code` is its code).
    pub fn institution(code: &'a str) -> Self {
        Target {
            kind: "institution",
            id: None,
            label: Some(code),
        }
    }

    /// AF-042: a help video (`label`: its code; no id once deleted, or for
    /// an import).
    pub fn help_video(id: Option<Uuid>, label: &'a str) -> Self {
        Target {
            kind: "help_video",
            id,
            label: Some(label),
        }
    }

    /// AF-046: an academic year (`label`: its name).
    pub fn academic_year(id: Uuid, name: &'a str) -> Self {
        Target {
            kind: "academic_year",
            id: Some(id),
            label: Some(name),
        }
    }

    /// A setting has no id; `key` is the stored key (`role.…` for a switch).
    pub fn setting(key: &'a str) -> Self {
        Target {
            kind: "setting",
            id: None,
            label: Some(key),
        }
    }
}

/// The client address for the `ip` column: `None` when unknown (the
/// `client_ip` helper answers `0.0.0.0` then).
pub fn known_ip(ip: IpAddr) -> Option<IpAddr> {
    if ip.is_unspecified() {
        None
    } else {
        Some(ip)
    }
}

/// Writes one row. Call it on the transaction that makes the change, after
/// the change itself, so both commit or neither does.
pub async fn record(
    conn: &mut PgConnection,
    who: Who<'_>,
    action: Action,
    target: Target<'_>,
    details: Value,
    ip: Option<IpAddr>,
) -> Result<(), sqlx::Error> {
    let (actor_id, actor_email, actor_role) = match who {
        Who::User { id, email, role } => (Some(id), email, role.key()),
        Who::Cli => (None, "cli", "cli"),
        Who::System => (None, "system", "system"),
    };
    sqlx::query(
        "INSERT INTO audit_log (actor_id, actor_email, actor_role, action, target_type, target_id, \
         target_label, details, ip) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::text::inet)",
    )
    .bind(actor_id)
    .bind(actor_email)
    .bind(actor_role)
    .bind(action.as_str())
    .bind(target.kind)
    .bind(target.id)
    .bind(target.label)
    .bind(&details)
    .bind(ip.map(|i| i.to_string()))
    .execute(&mut *conn)
    .await?;
    tracing::info!(
        target: "audit",
        action = action.as_str(),
        actor_id = ?actor_id,
        actor_email,
        target_type = target.kind,
        target_id = ?target.id,
        %details,
        "audited change"
    );
    Ok(())
}

/// One row as the admin reads it.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Entry {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub actor_id: Option<Uuid>,
    pub actor_email: String,
    pub actor_role: String,
    /// The actor's current name, when the account still exists.
    pub actor_name: Option<String>,
    pub action: String,
    pub target_type: Option<String>,
    pub target_id: Option<Uuid>,
    pub target_label: Option<String>,
    pub details: Value,
    pub ip: Option<String>,
}

/// Filters of `GET /api/admin/audit-log`.
#[derive(Debug, Default, Clone, Copy)]
pub struct Filter {
    pub action: Option<Action>,
    pub target_id: Option<Uuid>,
    pub actor_id: Option<Uuid>,
}

pub const PER_PAGE: i64 = 50;

fn push_filter<'a>(qb: &mut QueryBuilder<'a, Postgres>, f: Filter) {
    qb.push(" WHERE 1=1");
    if let Some(a) = f.action {
        qb.push(" AND a.action = ");
        qb.push_bind(a.as_str());
    }
    if let Some(t) = f.target_id {
        qb.push(" AND a.target_id = ");
        qb.push_bind(t);
    }
    if let Some(u) = f.actor_id {
        qb.push(" AND a.actor_id = ");
        qb.push_bind(u);
    }
}

/// One page (from 1), newest first, and the total number of matching rows.
pub async fn list(db: &PgPool, f: Filter, page: i64) -> Result<(Vec<Entry>, i64), sqlx::Error> {
    let page = page.max(1);
    let mut count = QueryBuilder::new("SELECT COUNT(*)::bigint FROM audit_log a");
    push_filter(&mut count, f);
    let total: i64 = count.build_query_scalar().fetch_one(db).await?;

    let mut qb = QueryBuilder::new(
        "SELECT a.id, a.at, a.actor_id, a.actor_email, a.actor_role, u.name AS actor_name, a.action, \
         a.target_type, a.target_id, a.target_label, a.details, host(a.ip) AS ip \
         FROM audit_log a LEFT JOIN users u ON u.id = a.actor_id",
    );
    push_filter(&mut qb, f);
    qb.push(" ORDER BY a.at DESC, a.id DESC LIMIT ");
    qb.push_bind(PER_PAGE);
    qb.push(" OFFSET ");
    qb.push_bind((page - 1).saturating_mul(PER_PAGE));
    let items = qb.build_query_as::<Entry>().fetch_all(db).await?;
    Ok((items, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_round_trip_and_are_unique() {
        let mut names: Vec<&str> = Action::ALL.iter().map(|a| a.as_str()).collect();
        for a in Action::ALL {
            assert_eq!(Action::parse(a.as_str()), Some(a));
        }
        assert_eq!(Action::parse("role_deleted"), None);
        names.sort();
        names.dedup();
        assert_eq!(names.len(), Action::ALL.len());
    }

    #[test]
    fn unknown_address_is_not_stored() {
        assert_eq!(known_ip(IpAddr::from([0, 0, 0, 0])), None);
        assert_eq!(
            known_ip(IpAddr::from([10, 1, 2, 3])),
            Some(IpAddr::from([10, 1, 2, 3]))
        );
    }
}
