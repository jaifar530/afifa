// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-018: who may issue, see and act on certificates (the contract's scope rules, which add
//! the AF-019 supervisor to plan section 6).
//!
//! RULE: no `_ =>` arm on `Role` here either (see `authz/mod.rs`).
//!
//! - **Admin:** any published template, any student, any halaqah; revoke and re-issue any.
//!   AF-031: platform staff the same (they hold the admin's certificate permissions).
//! - **Teacher:** published templates with `teachers_can_issue`; students approved in a halaqah
//!   she teaches (`room_id` required); revoke and re-issue what she issued.
//! - **Supervisor:** any published template; students approved in her own halaqat or her
//!   teachers' (`room_id` required); revoke and re-issue what she issued; out of her scope 404.
//! - **Student:** her own certificates, read only; AF-047: only once handed over.
//!
//! AF-047 (plan 3.1, 3.2): issuing follows two role switches (supervisors on, teachers off), and
//! a certificate is visible to its student only after «التسليم» ([`Permission::CertificatesRelease`]:
//! the admin and platform staff any; a supervisor what she issued and her scope's; never a
//! teacher). A supervisor may also refuse (revoke or re-issue) a certificate of her scope while
//! it is held, such as one an أميرة of hers prepared.
//!
//! Which halaqah is in scope is the room relation's answer for
//! [`Permission::CertificatesIssue`] ([`super::scope::RoomRelation::check_role`]).

use chrono::{DateTime, Utc};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use super::{allows, push_teacher_in_scope, Actor, Denial, Permission, Role};

/// May this role issue from a published template with this `teachers_can_issue`?
pub fn issues_from_template(role: Role, teachers_can_issue: bool) -> bool {
    match role {
        Role::Admin | Role::PlatformStaff | Role::Supervisor => true,
        Role::Teacher => teachers_can_issue,
        Role::Student => false,
    }
}

/// Certificates are issued to students only (plan section 6, "To whom").
pub fn receives_certificates(role: Role) -> bool {
    match role {
        Role::Student => true,
        Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Teacher => false,
    }
}

/// `users.role` values that receive certificates, for SQL: `role::text IN {…}` (the issue
/// candidates search). Matches [`receives_certificates`] (tested).
pub const CERTIFICATE_RECIPIENT_ROLES_SQL: &str = "('student')";

/// An issuer other than the admin names the halaqah (`room_id` is required).
pub fn issuer_needs_room(role: Role) -> bool {
    match role {
        Role::Admin | Role::PlatformStaff => false,
        Role::Supervisor | Role::Teacher | Role::Student => true,
    }
}

/// Limits a template list (alias `t`) to what the actor may see: every template for the one
/// who manages them, the published templates she may issue from for the others.
pub fn push_template_scope(qb: &mut QueryBuilder<'_, Postgres>, actor: Actor, alias: &str) {
    if allows(
        actor.role,
        Permission::CertificateTemplates,
        &actor.settings,
    ) {
        return;
    }
    match actor.role {
        Role::Admin | Role::PlatformStaff | Role::Supervisor => {
            qb.push(format!(" AND {alias}.status = 'published'"));
        }
        Role::Teacher => {
            qb.push(format!(
                " AND {alias}.status = 'published' AND {alias}.teachers_can_issue"
            ));
        }
        Role::Student => {
            qb.push(" AND FALSE");
        }
    }
}

/// Limits a certificate list (alias `c`) to what the actor may list: all for the admin;
/// for a teacher or a supervisor the ones she issued and those of halaqat in her scope;
/// nothing for a student (her own are `GET /certificates/mine`).
pub fn push_certificate_scope(qb: &mut QueryBuilder<'_, Postgres>, actor: Actor, alias: &str) {
    if allows(actor.role, Permission::CertificatesAll, &actor.settings) {
        return;
    }
    match actor.role {
        Role::Teacher | Role::Supervisor | Role::Admin | Role::PlatformStaff => {
            qb.push(format!(" AND ({alias}.issued_by = "));
            qb.push_bind(actor.id);
            qb.push(format!(
                " OR {alias}.room_id IN (SELECT sr.id FROM rooms sr WHERE "
            ));
            push_teacher_in_scope(qb, actor, "sr.teacher_id");
            qb.push("))");
        }
        Role::Student => {
            qb.push(" AND FALSE");
        }
    }
}

/// AF-047: "handed over", in SQL, for a certificate row aliased `c`. The one place the rule is
/// written: `status = 'issued' AND released_at IS NOT NULL AND released_at <= now()`.
pub const CERTIFICATE_VISIBLE_SQL: &str =
    "(c.status = 'issued' AND c.released_at IS NOT NULL AND c.released_at <= now())";

/// AF-047: `released_at` is set and not in the future (the Rust side of
/// [`CERTIFICATE_VISIBLE_SQL`]; the status is checked apart).
pub fn is_released(released_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    released_at.is_some_and(|at| at <= now)
}

/// The facts about one certificate that decide who may see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CertificateFacts {
    pub student_id: Uuid,
    pub issued_by: Option<Uuid>,
    /// Its halaqah is one the actor may issue in (room relation, `CertificatesIssue`).
    pub room_in_scope: bool,
    /// AF-047: handed over to the student ([`is_released`]).
    pub released: bool,
}

/// Downloads and reads: the student herself once it is handed over (AF-047), the admin, the
/// issuer, and staff whose scope holds the certificate's halaqah.
pub fn sees_certificate(actor: Actor, f: CertificateFacts) -> bool {
    if (actor.id == f.student_id && f.released)
        || allows(actor.role, Permission::CertificatesAll, &actor.settings)
    {
        return true;
    }
    allows(actor.role, Permission::CertificatesIssue, &actor.settings)
        && (f.issued_by == Some(actor.id) || f.room_in_scope)
}

/// AF-047 (plan 3.2): may the actor hand this certificate over? A holder of `CertificatesAll`
/// any; a holder of `CertificatesRelease` one she issued or one of her scope's halaqat (so a
/// supervisor hands over what her أميرات prepared). 404 when she does not see it, 403 when she
/// sees it but may not hand it over.
pub fn releases_certificate(actor: Actor, f: CertificateFacts) -> Result<(), Denial> {
    if !sees_certificate(actor, f) {
        return Err(Denial::Hidden);
    }
    if allows(actor.role, Permission::CertificatesAll, &actor.settings) {
        return Ok(());
    }
    if allows(actor.role, Permission::CertificatesRelease, &actor.settings)
        && (f.issued_by == Some(actor.id) || f.room_in_scope)
    {
        return Ok(());
    }
    Err(Denial::Forbidden)
}

/// On what a right to revoke or re-issue rests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManageGround {
    /// Every certificate (`CertificatesAll`).
    Any,
    /// She issued it.
    Issuer,
    /// AF-047: a held certificate of her scope (`CertificatesRelease`): valid only while it is
    /// still held, so the change must re-check that in the same statement.
    Held,
}

/// Revoke and re-issue: the admin any; another issuer only what she issued (403 when she sees
/// it but did not issue it); 404 when she does not see it at all. AF-047: a holder of
/// `CertificatesRelease` whose scope holds the halaqah also any certificate not handed over yet
/// ([`ManageGround::Held`]).
pub fn manages_certificate(actor: Actor, f: CertificateFacts) -> Result<ManageGround, Denial> {
    if !sees_certificate(actor, f) {
        return Err(Denial::Hidden);
    }
    if allows(actor.role, Permission::CertificatesAll, &actor.settings) {
        return Ok(ManageGround::Any);
    }
    if allows(actor.role, Permission::CertificatesIssue, &actor.settings)
        && f.issued_by == Some(actor.id)
    {
        return Ok(ManageGround::Issuer);
    }
    if allows(actor.role, Permission::CertificatesRelease, &actor.settings)
        && f.room_in_scope
        && !f.released
    {
        return Ok(ManageGround::Held);
    }
    Err(Denial::Forbidden)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authz::RoleSettings;

    fn actor(role: Role, id: u128) -> Actor {
        Actor {
            id: Uuid::from_u128(id),
            role,
            settings: RoleSettings::ALL_ON,
        }
    }

    #[test]
    fn templates_open_to_each_role() {
        assert!(issues_from_template(Role::Admin, false));
        assert!(issues_from_template(Role::Supervisor, false));
        assert!(!issues_from_template(Role::Teacher, false));
        assert!(issues_from_template(Role::Teacher, true));
        assert!(!issues_from_template(Role::Student, true));
        assert!(!issuer_needs_room(Role::Admin));
        // AF-031: platform staff issue as the admin does.
        assert!(issues_from_template(Role::PlatformStaff, false));
        assert!(!issuer_needs_room(Role::PlatformStaff));
        assert!(receives_certificates(Role::Student));
        for r in [Role::Admin, Role::Supervisor, Role::Teacher] {
            assert!(!receives_certificates(r));
        }
        for r in Role::ALL {
            assert_eq!(
                CERTIFICATE_RECIPIENT_ROLES_SQL.contains(&format!("'{}'", r.key())),
                receives_certificates(r),
                "{r:?}"
            );
        }
        assert!(issuer_needs_room(Role::Teacher) && issuer_needs_room(Role::Supervisor));
    }

    #[test]
    fn list_scopes() {
        let sql = |a: Actor, f: fn(&mut QueryBuilder<'_, Postgres>, Actor, &str)| {
            let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("");
            f(&mut qb, a, "t");
            qb.sql().to_string()
        };
        assert_eq!(sql(actor(Role::Admin, 1), push_template_scope), "");
        assert_eq!(
            sql(actor(Role::Supervisor, 1), push_template_scope),
            " AND t.status = 'published'"
        );
        assert_eq!(
            sql(actor(Role::Teacher, 1), push_template_scope),
            " AND t.status = 'published' AND t.teachers_can_issue"
        );
        assert_eq!(
            sql(actor(Role::Student, 1), push_template_scope),
            " AND FALSE"
        );
        assert_eq!(sql(actor(Role::Admin, 1), push_certificate_scope), "");
        assert_eq!(
            sql(actor(Role::Teacher, 1), push_certificate_scope),
            " AND (t.issued_by = $1 OR t.room_id IN (SELECT sr.id FROM rooms sr WHERE sr.teacher_id = $2))"
        );
        let sup = sql(actor(Role::Supervisor, 1), push_certificate_scope);
        assert!(sup.contains("ts.teacher_id = sr.teacher_id"), "{sup}");
        assert_eq!(
            sql(actor(Role::Student, 1), push_certificate_scope),
            " AND FALSE"
        );
    }

    #[test]
    fn who_sees_and_manages_a_certificate() {
        let student = actor(Role::Student, 10);
        let other_student = actor(Role::Student, 11);
        let issuer = actor(Role::Teacher, 20);
        let room_teacher = actor(Role::Teacher, 21);
        let other_teacher = actor(Role::Teacher, 22);
        let supervisor = actor(Role::Supervisor, 30);
        let admin = actor(Role::Admin, 40);
        let facts = |room_in_scope| CertificateFacts {
            student_id: student.id,
            issued_by: Some(issuer.id),
            room_in_scope,
            released: true,
        };
        assert!(sees_certificate(student, facts(false)));
        assert_eq!(
            manages_certificate(student, facts(false)),
            Err(Denial::Forbidden)
        );
        assert!(!sees_certificate(other_student, facts(false)));
        assert_eq!(
            manages_certificate(other_student, facts(false)),
            Err(Denial::Hidden)
        );
        assert_eq!(manages_certificate(issuer, facts(false)), Ok(ManageGround::Issuer));
        // The halaqah's teacher (or her supervisor) sees it but did not issue it.
        assert!(sees_certificate(room_teacher, facts(true)));
        assert_eq!(
            manages_certificate(room_teacher, facts(true)),
            Err(Denial::Forbidden)
        );
        assert_eq!(
            manages_certificate(supervisor, facts(true)),
            Err(Denial::Forbidden)
        );
        assert_eq!(
            manages_certificate(supervisor, facts(false)),
            Err(Denial::Hidden)
        );
        assert_eq!(
            manages_certificate(other_teacher, facts(false)),
            Err(Denial::Hidden)
        );
        assert_eq!(manages_certificate(admin, facts(false)), Ok(ManageGround::Any));
    }

    /// AF-047: the student sees only a handed-over certificate; who hands over; the
    /// supervisor's refusal of a held certificate of her scope.
    #[test]
    fn hand_over_rules() {
        let student = actor(Role::Student, 10);
        let teacher = actor(Role::Teacher, 20);
        let supervisor = actor(Role::Supervisor, 30);
        let other_supervisor = actor(Role::Supervisor, 31);
        let admin = actor(Role::Admin, 40);
        let staff = actor(Role::PlatformStaff, 41);
        // Prepared by the teacher, in a halaqah of the supervisor's scope.
        let f = |room_in_scope, released| CertificateFacts {
            student_id: student.id,
            issued_by: Some(teacher.id),
            room_in_scope,
            released,
        };
        // The student: nothing while held, then hers.
        assert!(!sees_certificate(student, f(false, false)));
        assert_eq!(releases_certificate(student, f(false, false)), Err(Denial::Hidden));
        assert!(sees_certificate(student, f(false, true)));
        // The teacher prepares but never hands over.
        assert!(sees_certificate(teacher, f(true, false)));
        assert_eq!(releases_certificate(teacher, f(true, false)), Err(Denial::Forbidden));
        assert_eq!(manages_certificate(teacher, f(true, false)), Ok(ManageGround::Issuer));
        // Her supervisor hands over and may refuse while it is held, not after.
        assert_eq!(releases_certificate(supervisor, f(true, false)), Ok(()));
        assert_eq!(manages_certificate(supervisor, f(true, false)), Ok(ManageGround::Held));
        assert_eq!(manages_certificate(supervisor, f(true, true)), Err(Denial::Forbidden));
        // Another supervisor does not see it.
        assert_eq!(releases_certificate(other_supervisor, f(false, false)), Err(Denial::Hidden));
        assert_eq!(manages_certificate(other_supervisor, f(false, false)), Err(Denial::Hidden));
        // The platform team: everything.
        for a in [admin, staff] {
            assert_eq!(releases_certificate(a, f(false, false)), Ok(()));
            assert_eq!(manages_certificate(a, f(false, true)), Ok(ManageGround::Any));
        }
        // The supervisor's switch off: she sees nothing (the handlers answer
        // `permission_disabled` before asking this).
        let mut off = RoleSettings::ALL_ON;
        off.supervisor_issue_certificates = false;
        let sup_off = Actor { settings: off, ..supervisor };
        assert!(!sees_certificate(sup_off, f(true, false)));
        assert_eq!(releases_certificate(sup_off, f(true, false)), Err(Denial::Hidden));
        // `released_at` in the future is not handed over yet (date-ready rule).
        let now = Utc::now();
        assert!(is_released(Some(now), now));
        assert!(!is_released(Some(now + chrono::Duration::minutes(1)), now));
        assert!(!is_released(None, now));
        assert!(CERTIFICATE_VISIBLE_SQL.contains("c.released_at <= now()"));
    }
}
