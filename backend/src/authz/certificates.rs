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
//! - **Student:** her own certificates, read only.
//!
//! Which halaqah is in scope is the room relation's answer for
//! [`Permission::CertificatesIssue`] ([`super::scope::RoomRelation::check_role`]).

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

/// The facts about one certificate that decide who may see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CertificateFacts {
    pub student_id: Uuid,
    pub issued_by: Option<Uuid>,
    /// Its halaqah is one the actor may issue in (room relation, `CertificatesIssue`).
    pub room_in_scope: bool,
}

/// Downloads and reads: the student herself, the admin, the issuer, and staff whose scope
/// holds the certificate's halaqah.
pub fn sees_certificate(actor: Actor, f: CertificateFacts) -> bool {
    if actor.id == f.student_id || allows(actor.role, Permission::CertificatesAll, &actor.settings)
    {
        return true;
    }
    allows(actor.role, Permission::CertificatesIssue, &actor.settings)
        && (f.issued_by == Some(actor.id) || f.room_in_scope)
}

/// Revoke and re-issue: the admin any; another issuer only what she issued (403 when she sees
/// it but did not issue it); 404 when she does not see it at all.
pub fn manages_certificate(actor: Actor, f: CertificateFacts) -> Result<(), Denial> {
    if !sees_certificate(actor, f) {
        return Err(Denial::Hidden);
    }
    if allows(actor.role, Permission::CertificatesAll, &actor.settings) {
        return Ok(());
    }
    if allows(actor.role, Permission::CertificatesIssue, &actor.settings)
        && f.issued_by == Some(actor.id)
    {
        return Ok(());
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
        assert_eq!(manages_certificate(issuer, facts(false)), Ok(()));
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
        assert_eq!(manages_certificate(admin, facts(false)), Ok(()));
    }
}
