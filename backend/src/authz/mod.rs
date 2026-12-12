// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019: the one place that decides who may do what.
//!
//! RULE FOR THIS MODULE: no `_ =>` arm on [`Role`]. Every `match` on a role
//! lists each role by name, so that adding a role (the supervisor, phase 4)
//! stops the build at every decision that has to be made for it.
//!
//! Three questions, as in the study (`plans/AF-019-rbac-supervisor.md` 6.3):
//! 1. May this role do this at all? [`allows`]: a pure function of the role,
//!    the [`Permission`] and the [`RoleSettings`] switches. Unit-tested as a
//!    table below.
//! 2. What is the actor to this halaqah? [`scope::room_relation`] (one query)
//!    and [`scope::require_room`].
//! 3. Which rows may the actor list? [`scope::push_room_scope`] and friends,
//!    appended to list queries.
//!
//! Handlers never compare role names. They ask `allows` (through
//! [`crate::api::extractors::AuthenticatedUser::can`]), the room relation or a
//! scope. Role names in SQL are listed in study 6.4; [`TEACHING_ROLES_SQL`]
//! is the shared one.

pub mod scope;

pub use scope::{
    is_room_member, may_manage_room, may_record_for, may_write_record, push_graded_scope,
    push_record_scope, push_room_list_scope, push_room_scope, record_scope_sql,
    record_scope_teacher, require_room, room_relation, sees_graded_record, student_relation,
    students_of_teachers_sql, EnrollmentStatus, LiveRole, RoomAccess, RoomRelation,
    StudentRelation,
};

use uuid::Uuid;

/// An account's role (`users.role`). Parsed from the database on every
/// request; an unknown value answers 401. The role in the JWT is never used
/// for a decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Admin,
    Teacher,
    Student,
}

impl Role {
    /// Every role, in a fixed order (tests, the permission list).
    pub const ALL: [Role; 3] = [Role::Admin, Role::Teacher, Role::Student];

    /// The database value (`user_role`), or None for anything else.
    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "admin" => Some(Role::Admin),
            "teacher" => Some(Role::Teacher),
            "student" => Some(Role::Student),
            _ => None,
        }
    }

    /// The stable key stored in the database and sent in API answers, JWT
    /// claims and product events. Never compare it: match on the enum.
    pub fn key(self) -> &'static str {
        match self {
            Role::Admin => "admin",
            Role::Teacher => "teacher",
            Role::Student => "student",
        }
    }
}

/// Who is acting: the user id and the role read from the database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actor {
    pub id: Uuid,
    pub role: Role,
}

/// One per row of the study's matrix (5.2) that exists today, plus the few
/// role-level rules the handlers already had. The snake_case name is what
/// `GET /api/auth/me` lists in `permissions`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Permission {
    /// Every halaqah, its students and its records are in her scope (the
    /// room relation is `Admin`). The website tells "any halaqah" from "her
    /// own" with it.
    ScopeAll,
    /// Users: list, view, create, edit, delete, e-mail, notifications.
    UsersManage,
    /// Admin dashboard and funnel.
    AdminDashboard,
    /// Platform settings (`/api/admin/settings`).
    AppSettings,
    /// Google card and job retry.
    GoogleAdmin,
    /// Put a halaqah on the public website.
    WebsiteListing,
    /// Connect one's own Google Calendar.
    CalendarConnect,
    /// Create a halaqah.
    RoomCreate,
    /// Create a halaqah for a chosen teacher; the teacher picker.
    RoomAssignTeacher,
    /// Edit a halaqah's settings (own halaqat for a teacher).
    RoomEdit,
    /// Make a halaqah public (own halaqat for a teacher).
    RoomMakePublic,
    /// Archive and restore a halaqah (own halaqat for a teacher).
    RoomArchive,
    /// Delete an archived halaqah for good.
    RoomPurge,
    /// See a halaqah's enrolled and pending students (own halaqat).
    EnrollmentsView,
    /// Approve, reject, remove students (own halaqat).
    EnrollmentsManage,
    /// Add an existing student directly; the picker of students not yet in a halaqah.
    EnrollDirect,
    /// Join a halaqah as a student (request, invitation link).
    RoomJoin,
    /// `GET /api/students`: everyone for the admin, her own students for a teacher.
    StudentsList,
    /// Invitation links and e-mails (own halaqat for a teacher).
    Invite,
    /// Platform-wide invitation links (`instance`).
    InstanceLinks,
    /// Revoke anyone's invitation link.
    ShareLinksAll,
    /// Create, edit, delete sessions and schedules (own halaqat).
    SessionsManage,
    /// Start an instant session.
    SessionInstant,
    /// Create a session without a halaqah: her own private halaqah is made for it.
    SessionAutoRoom,
    /// Correct attendance afterwards (own halaqat).
    AttendanceEdit,
    /// Run a live session as the halaqah's teacher (reciter, page, grades).
    SessionRun,
    /// Listen to a live session as an observer.
    LiveObserve,
    /// Create, edit, delete recitations and annotations; plan steps.
    RecordsWrite,
}

impl Permission {
    pub const ALL: [Permission; 28] = [
        Permission::ScopeAll,
        Permission::UsersManage,
        Permission::AdminDashboard,
        Permission::AppSettings,
        Permission::GoogleAdmin,
        Permission::WebsiteListing,
        Permission::CalendarConnect,
        Permission::RoomCreate,
        Permission::RoomAssignTeacher,
        Permission::RoomEdit,
        Permission::RoomMakePublic,
        Permission::RoomArchive,
        Permission::RoomPurge,
        Permission::EnrollmentsView,
        Permission::EnrollmentsManage,
        Permission::EnrollDirect,
        Permission::RoomJoin,
        Permission::StudentsList,
        Permission::Invite,
        Permission::InstanceLinks,
        Permission::ShareLinksAll,
        Permission::SessionsManage,
        Permission::SessionInstant,
        Permission::SessionAutoRoom,
        Permission::AttendanceEdit,
        Permission::SessionRun,
        Permission::LiveObserve,
        Permission::RecordsWrite,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Permission::ScopeAll => "scope_all",
            Permission::UsersManage => "users_manage",
            Permission::AdminDashboard => "admin_dashboard",
            Permission::AppSettings => "app_settings",
            Permission::GoogleAdmin => "google_admin",
            Permission::WebsiteListing => "website_listing",
            Permission::CalendarConnect => "calendar_connect",
            Permission::RoomCreate => "room_create",
            Permission::RoomAssignTeacher => "room_assign_teacher",
            Permission::RoomEdit => "room_edit",
            Permission::RoomMakePublic => "room_make_public",
            Permission::RoomArchive => "room_archive",
            Permission::RoomPurge => "room_purge",
            Permission::EnrollmentsView => "enrollments_view",
            Permission::EnrollmentsManage => "enrollments_manage",
            Permission::EnrollDirect => "enroll_direct",
            Permission::RoomJoin => "room_join",
            Permission::StudentsList => "students_list",
            Permission::Invite => "invite",
            Permission::InstanceLinks => "instance_links",
            Permission::ShareLinksAll => "share_links_all",
            Permission::SessionsManage => "sessions_manage",
            Permission::SessionInstant => "session_instant",
            Permission::SessionAutoRoom => "session_auto_room",
            Permission::AttendanceEdit => "attendance_edit",
            Permission::SessionRun => "session_run",
            Permission::LiveObserve => "live_observe",
            Permission::RecordsWrite => "records_write",
        }
    }

    /// True for permissions that a teacher holds only on her own halaqat; the
    /// room relation decides (see [`scope::may_manage_room`]).
    pub fn is_room_scoped(self) -> bool {
        matches!(
            self,
            Permission::RoomEdit
                | Permission::RoomMakePublic
                | Permission::RoomArchive
                | Permission::EnrollmentsView
                | Permission::EnrollmentsManage
                | Permission::Invite
                | Permission::SessionsManage
                | Permission::AttendanceEdit
                | Permission::SessionRun
        )
    }
}

/// The admin's on/off switches for the teacher role (study 5.1). Phase 2
/// stores them in `role_settings`; until then every switch is on, which is
/// today's behaviour. Teacher self-sign-up is not a switch (AF-022).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoleSettings {
    pub teacher_create_rooms: bool,
    pub teacher_public_rooms: bool,
    pub teacher_invite_students: bool,
    pub teacher_manage_enrollments: bool,
    pub teacher_manage_sessions: bool,
    pub teacher_archive_rooms: bool,
}

impl Default for RoleSettings {
    fn default() -> Self {
        RoleSettings {
            teacher_create_rooms: true,
            teacher_public_rooms: true,
            teacher_invite_students: true,
            teacher_manage_enrollments: true,
            teacher_manage_sessions: true,
            teacher_archive_rooms: true,
        }
    }
}

impl RoleSettings {
    /// The switches in force. Phase 2 reads them from the database.
    pub fn current() -> RoleSettings {
        RoleSettings::default()
    }
}

/// May this role do this at all? For room-scoped permissions a teacher's
/// `true` means "on her own halaqat"; ask the room relation for a given one.
pub fn allows(role: Role, p: Permission, s: &RoleSettings) -> bool {
    match role {
        Role::Admin => match p {
            Permission::ScopeAll
            | Permission::UsersManage
            | Permission::AdminDashboard
            | Permission::AppSettings
            | Permission::GoogleAdmin
            | Permission::WebsiteListing
            | Permission::CalendarConnect
            | Permission::RoomCreate
            | Permission::RoomAssignTeacher
            | Permission::RoomEdit
            | Permission::RoomMakePublic
            | Permission::RoomArchive
            | Permission::RoomPurge
            | Permission::EnrollmentsView
            | Permission::EnrollmentsManage
            | Permission::EnrollDirect
            | Permission::StudentsList
            | Permission::Invite
            | Permission::InstanceLinks
            | Permission::ShareLinksAll
            | Permission::SessionsManage
            | Permission::SessionInstant
            | Permission::AttendanceEdit
            | Permission::SessionRun
            | Permission::LiveObserve
            | Permission::RecordsWrite => true,
            // An admin is not enrolled, and a session without a halaqah
            // needs one: she picks the halaqah (400 room_required).
            Permission::RoomJoin | Permission::SessionAutoRoom => false,
        },
        Role::Teacher => match p {
            Permission::RoomCreate => s.teacher_create_rooms,
            Permission::RoomMakePublic => s.teacher_public_rooms,
            Permission::RoomArchive => s.teacher_archive_rooms,
            Permission::EnrollmentsManage => s.teacher_manage_enrollments,
            Permission::Invite => s.teacher_invite_students,
            Permission::SessionsManage => s.teacher_manage_sessions,
            // Creates a halaqah and a session.
            Permission::SessionAutoRoom => s.teacher_create_rooms && s.teacher_manage_sessions,
            Permission::CalendarConnect
            | Permission::RoomEdit
            | Permission::EnrollmentsView
            | Permission::StudentsList
            | Permission::SessionInstant
            | Permission::AttendanceEdit
            | Permission::SessionRun
            | Permission::RecordsWrite => true,
            Permission::ScopeAll
            | Permission::UsersManage
            | Permission::AdminDashboard
            | Permission::AppSettings
            | Permission::GoogleAdmin
            | Permission::WebsiteListing
            | Permission::RoomAssignTeacher
            | Permission::RoomPurge
            | Permission::EnrollDirect
            | Permission::RoomJoin
            | Permission::InstanceLinks
            | Permission::ShareLinksAll
            | Permission::LiveObserve => false,
        },
        Role::Student => matches!(p, Permission::RoomJoin),
    }
}

/// The names of the permissions this role has now (`GET /api/auth/me`).
pub fn permission_names(role: Role, s: &RoleSettings) -> Vec<&'static str> {
    Permission::ALL
        .iter()
        .filter(|p| allows(role, **p, s))
        .map(|p| p.name())
        .collect()
}

/// `403` unless the role [`allows`] the permission (with today's switches).
pub fn require(actor: Actor, p: Permission) -> Result<(), axum::http::StatusCode> {
    if allows(actor.role, p, &RoleSettings::current()) {
        Ok(())
    } else {
        Err(axum::http::StatusCode::FORBIDDEN)
    }
}

/// End-user profile rules apply to this role: the four-part name (AF-017),
/// Oman only and women only (AF-020), and an e-mail managed by Google for a
/// linked account. Admins are exempt.
pub fn profile_rules_apply(role: Role) -> bool {
    match role {
        Role::Admin => false,
        Role::Teacher | Role::Student => true,
    }
}

/// The role teaches halaqat (study 6.4 "teaching roles"): qiraat taught on
/// the profile, the session guide e-mail. SQL uses [`TEACHING_ROLES_SQL`].
pub fn is_teaching_role(role: Role) -> bool {
    match role {
        Role::Teacher => true,
        Role::Admin | Role::Student => false,
    }
}

/// `users.role` values that teach, for SQL: `role IN {TEACHING_ROLES_SQL}`.
/// Phase 4 adds `'supervisor'` here (study 6.4).
pub const TEACHING_ROLES_SQL: &str = "('teacher')";

#[cfg(test)]
mod tests {
    use super::*;

    /// The full (role, permission) table with every switch on (today).
    #[test]
    fn allows_table_with_default_switches() {
        use Permission::*;
        // (permission, admin, teacher, student)
        let table: [(Permission, bool, bool, bool); 28] = [
            (ScopeAll, true, false, false),
            (UsersManage, true, false, false),
            (AdminDashboard, true, false, false),
            (AppSettings, true, false, false),
            (GoogleAdmin, true, false, false),
            (WebsiteListing, true, false, false),
            (CalendarConnect, true, true, false),
            (RoomCreate, true, true, false),
            (RoomAssignTeacher, true, false, false),
            (RoomEdit, true, true, false),
            (RoomMakePublic, true, true, false),
            (RoomArchive, true, true, false),
            (RoomPurge, true, false, false),
            (EnrollmentsView, true, true, false),
            (EnrollmentsManage, true, true, false),
            (EnrollDirect, true, false, false),
            (RoomJoin, false, false, true),
            (StudentsList, true, true, false),
            (Invite, true, true, false),
            (InstanceLinks, true, false, false),
            (ShareLinksAll, true, false, false),
            (SessionsManage, true, true, false),
            (SessionInstant, true, true, false),
            (SessionAutoRoom, false, true, false),
            (AttendanceEdit, true, true, false),
            (SessionRun, true, true, false),
            (LiveObserve, true, false, false),
            (RecordsWrite, true, true, false),
        ];
        let s = RoleSettings::default();
        // Every permission is in the table exactly once.
        for p in Permission::ALL {
            assert_eq!(table.iter().filter(|row| row.0 == p).count(), 1, "{p:?}");
        }
        for (p, admin, teacher, student) in table {
            assert_eq!(allows(Role::Admin, p, &s), admin, "admin {p:?}");
            assert_eq!(allows(Role::Teacher, p, &s), teacher, "teacher {p:?}");
            assert_eq!(allows(Role::Student, p, &s), student, "student {p:?}");
        }
    }

    /// Each switch turns off exactly its teacher cells; the admin and the
    /// student are never affected.
    #[test]
    fn switches_only_narrow_the_teacher() {
        use Permission::*;
        type Off = fn(&mut RoleSettings);
        let cases: [(&str, Off, &[Permission]); 6] = [
            (
                "teacher_create_rooms",
                |s| s.teacher_create_rooms = false,
                &[RoomCreate, SessionAutoRoom],
            ),
            (
                "teacher_public_rooms",
                |s| s.teacher_public_rooms = false,
                &[RoomMakePublic],
            ),
            (
                "teacher_invite_students",
                |s| s.teacher_invite_students = false,
                &[Invite],
            ),
            (
                "teacher_manage_enrollments",
                |s| s.teacher_manage_enrollments = false,
                &[EnrollmentsManage],
            ),
            (
                "teacher_manage_sessions",
                |s| s.teacher_manage_sessions = false,
                &[SessionsManage, SessionAutoRoom],
            ),
            (
                "teacher_archive_rooms",
                |s| s.teacher_archive_rooms = false,
                &[RoomArchive],
            ),
        ];
        let on = RoleSettings::default();
        for (name, off, affected) in cases {
            let mut s = on;
            off(&mut s);
            for p in Permission::ALL {
                let want_teacher = allows(Role::Teacher, p, &on) && !affected.contains(&p);
                assert_eq!(
                    allows(Role::Teacher, p, &s),
                    want_teacher,
                    "{name} teacher {p:?}"
                );
                assert_eq!(
                    allows(Role::Admin, p, &s),
                    allows(Role::Admin, p, &on),
                    "{name} admin {p:?}"
                );
                assert_eq!(
                    allows(Role::Student, p, &s),
                    allows(Role::Student, p, &on),
                    "{name} student {p:?}"
                );
            }
        }
    }

    #[test]
    fn names_are_unique_snake_case() {
        let mut names: Vec<&str> = Permission::ALL.iter().map(|p| p.name()).collect();
        for n in &names {
            assert!(n.chars().all(|c| c.is_ascii_lowercase() || c == '_'), "{n}");
        }
        names.sort();
        names.dedup();
        assert_eq!(names.len(), Permission::ALL.len());
    }

    #[test]
    fn role_keys_round_trip_and_match_config() {
        for r in Role::ALL {
            assert_eq!(Role::parse(r.key()), Some(r));
        }
        assert_eq!(Role::parse("supervisor"), None);
        assert_eq!(Role::parse("Admin"), None);
        let keys: Vec<&str> = Role::ALL.iter().map(|r| r.key()).collect();
        assert_eq!(keys, crate::config::USER_ROLES.to_vec());
    }

    #[test]
    fn permission_names_per_role() {
        let s = RoleSettings::default();
        assert_eq!(permission_names(Role::Student, &s), vec!["room_join"]);
        let teacher = permission_names(Role::Teacher, &s);
        assert!(teacher.contains(&"room_create") && !teacher.contains(&"users_manage"));
        let admin = permission_names(Role::Admin, &s);
        assert!(admin.contains(&"users_manage") && !admin.contains(&"room_join"));
    }

    #[test]
    fn room_scoped_permissions_are_held_by_teachers() {
        let s = RoleSettings::default();
        for p in Permission::ALL.into_iter().filter(|p| p.is_room_scoped()) {
            assert!(allows(Role::Teacher, p, &s), "{p:?}");
            assert!(allows(Role::Admin, p, &s), "{p:?}");
            assert!(!allows(Role::Student, p, &s), "{p:?}");
        }
    }
}
