// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019: the one place that decides who may do what.
//!
//! RULE FOR THIS MODULE: no `_ =>` arm on [`Role`]. Every `match` on a role
//! lists each role by name, so that adding a role stops the build at every
//! decision that has to be made for it (the supervisor did, in phase 4).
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

pub mod certificates;
pub mod refusal;
pub mod scope;

pub use scope::{
    check_annotate, check_enroll_student, check_record_for, check_record_view, check_record_write, check_room,
    hidden_or_forbidden, may_record_for, may_write_record, observes, push_graded_scope, push_record_scope,
    push_room_list_scope, push_room_scope, push_teacher_in_scope, record_scope_param,
    record_scope_sql, require_member, require_room, room_create_teacher, room_relation, student_relation,
    students_in_scope_sql, students_of_teachers_sql, supervises, supervisor_scope_sql,
    teacher_relation, EnrollmentStatus, LiveRole, RoomAccess, RoomRelation, StudentRelation,
};
pub use refusal::{Denial, Refused, PERMISSION_DISABLED, PERMISSION_DISABLED_MESSAGE};
pub use certificates::{
    is_released, issuer_needs_room, issues_from_template, manages_certificate, push_certificate_scope,
    push_template_scope, receives_certificates, releases_certificate, sees_certificate, CertificateFacts,
    ManageGround, CERTIFICATE_RECIPIENT_ROLES_SQL, CERTIFICATE_VISIBLE_SQL,
};

use uuid::Uuid;

/// An account's role (`users.role`). Parsed from the database on every
/// request; an unknown value answers 401. The role in the JWT is never used
/// for a decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// مدير النظام (AF-031: the super admin). Every permission but those an
    /// admin never needs ([`allows`]); admins come only from the server
    /// commands (`create-admin`, `promote-admin`).
    Admin,
    /// مشرفة المنصة (AF-031): runs the platform's daily operations. Every
    /// permission of the admin except five ([`allows`]); no switch narrows
    /// her; her scope is the admin's (room relation `Admin`).
    PlatformStaff,
    /// مشرفة الأميرات (phase 4): sees the teachers the admin assigned to her
    /// (`teacher_supervision`) and everything of theirs; may teach halaqat of
    /// her own, where she acts as a teacher (study D3).
    Supervisor,
    Teacher,
    Student,
}

impl Role {
    /// Every role, in a fixed order (tests, the permission list).
    pub const ALL: [Role; 5] = [
        Role::Admin,
        Role::PlatformStaff,
        Role::Supervisor,
        Role::Teacher,
        Role::Student,
    ];

    /// The database value (`user_role`), or None for anything else.
    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "admin" => Some(Role::Admin),
            "platform_staff" => Some(Role::PlatformStaff),
            "supervisor" => Some(Role::Supervisor),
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
            Role::PlatformStaff => "platform_staff",
            Role::Supervisor => "supervisor",
            Role::Teacher => "teacher",
            Role::Student => "student",
        }
    }
}

/// Who is acting: the user id, the role read from the database, and the
/// switches in force for that role (read once per request, see
/// [`RoleSettings::for_role`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actor {
    pub id: Uuid,
    pub role: Role,
    pub settings: RoleSettings,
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
    /// AF-035 (plan 5.1, build notes 1.3): connect one's own Google account
    /// with the Meet permission, so Afifa makes Meet rooms in it. Held by
    /// exactly the roles that hold [`Permission::CalendarConnect`].
    MeetConnect,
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
    /// The supervision screens: her teachers and their figures (study 9.2,
    /// `/api/supervision/*`); all teachers for the admin.
    SupervisionView,
    /// Phase 5 (study 6.2 "Does"): organise her teachers' halaqat: create one
    /// for a teacher of hers, edit, archive, enrolments, invitations,
    /// sessions and schedules. Behind `supervisor_manage`; the admin
    /// organises every halaqah.
    SupervisionManage,
    /// Phase 5: move a student's enrolment to another halaqah (study 9.2).
    /// The admin; a supervisor within her scope, behind `supervisor_manage`.
    EnrollmentMove,
    /// AF-018: certificate templates, their images, fonts and previews
    /// (`/admin/certificates`). The admin only.
    CertificateTemplates,
    /// AF-018: issue certificates, list those issued by her or in her scope,
    /// revoke and re-issue her own. The admin; a teacher in her halaqat from
    /// templates opened to teachers; a supervisor in her scope from any
    /// published template. Which halaqah: the room relation
    /// ([`scope::RoomRelation::check_role`]). AF-047: a supervisor behind
    /// `supervisor_issue_certificates` (on), a teacher behind
    /// `teacher_issue_certificates` (off); the admin and platform staff always.
    CertificatesIssue,
    /// AF-018: list and act on every certificate. The admin only.
    CertificatesAll,
    /// AF-047 (plan 3.2): hand a certificate over to its student
    /// («التسليم»): before that she does not see it at all. The admin and
    /// platform staff any; a supervisor, behind `supervisor_issue_certificates`,
    /// what she issued and the certificates of her scope's halaqat (her
    /// أميرات' too); never a teacher (her مشرفة or the platform team hands
    /// over what she prepares); never a student.
    CertificatesRelease,
    /// AF-024: mark a student's university e-mail verified by hand (a code
    /// cannot reach her; study D18). The admin only.
    UniversityEmailVerifyManual,
    /// AF-024: create, edit, publish, archive a مقرر, its breaks, the launch
    /// e-mail and the date change. The admin only.
    CoursesManage,
    /// AF-024: add, edit, confirm and delete a series (course room) of one's
    /// own. Room-scoped: a teacher on her own series, until the مقرر's
    /// registration opens (the date rule is in `courses`); a supervisor on
    /// her own at any time and, organising, on her teachers'.
    SeriesManage,
    /// AF-024 (C2, D24, D25): add or change a series for an أميرة after
    /// registration opened. The admin (anyone, any time); a supervisor in
    /// her scope behind `supervisor_manage`. Never the أميرة herself.
    SeriesAddForTeacher,
    /// AF-024 (D13): change a series' capacity. The admin; a supervisor in
    /// her scope behind `supervisor_manage`. Never the أميرة.
    SeriesCapacityEdit,
    /// AF-024: places of حضوري series. The admin any institution; a
    /// supervisor the institutions of her أميرات (checked by the handler).
    PlacesManage,
    /// AF-024 (R6, D7): the titles of a series' حلقات. Room-scoped: the
    /// أميرة on her own, her supervisor (organising), the admin.
    SessionTitles,
    /// AF-024 (R5, D5): change the place of one حلقة or of all future ones.
    /// Room-scoped; a teacher behind `teacher_change_place`.
    SeriesPlaceChange,
    /// AF-024 phase D (D34): take, confirm, correct attendance and close a
    /// حلقة as «لم تُعقد» in place of the أميرة, on her teachers' حلقات,
    /// without the أميرة's 7-day window. The admin; a supervisor behind
    /// `supervisor_edit_attendance` (on by default). The أميرة uses
    /// [`Permission::AttendanceEdit`] on her own.
    AttendanceSupervise,
    /// AF-024 phase E (R8, D9, D11): ask to move or cancel one future حلقة
    /// of her own series. The أميرة, and a supervisor on a series she
    /// teaches (the room relation must be `Owner`). Never the admin: she
    /// decides.
    ChangeRequestCreate,
    /// AF-024 phase E (R8, D10): ask to move a whole series to another
    /// weekday and time. As [`Permission::ChangeRequestCreate`], behind
    /// `teacher_change_series_time` (off by default).
    ChangeRequestSeries,
    /// AF-024 phase E (D9, owner question 5): approve or reject a change
    /// request. The admin (any, always); a supervisor on her أميرات' series,
    /// behind `supervisor_manage` (fix pass 2, finding 4: off, the admins
    /// decide; she still sees the list); never on her own request (the
    /// handler refuses the `Owner` relation).
    ChangeRequestDecide,
    /// AF-007: start and stop a session's recording, download, keep and
    /// delete its files (own halaqat for a teacher). Watching is for every
    /// member of the halaqah ([`scope::RoomAccess::is_member`]).
    RecordingsManage,
    /// AF-031: invite, change the role of, edit and delete مشرفات المنصة.
    /// The super admin only: staff never enlarge or shrink their own rank.
    StaffManage,
    /// AF-031: delete an account that has a history (enrolments,
    /// recitations, attendance, certificates, حلقات, supervision; see
    /// `users::has_history`). Without it only an account with no history is
    /// deleted (`409 user_has_history`).
    UsersDeleteAny,
    /// AF-031: the daily-operations part of `/admin/settings`: read the
    /// page, the support contact, institutions and their e-mail domains.
    /// The two platform-wide switches stay behind [`Permission::AppSettings`].
    OperationsSettings,
}

impl Permission {
    pub const ALL: [Permission; 52] = [
        Permission::ScopeAll,
        Permission::UsersManage,
        Permission::AdminDashboard,
        Permission::AppSettings,
        Permission::GoogleAdmin,
        Permission::WebsiteListing,
        Permission::CalendarConnect,
        Permission::MeetConnect,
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
        Permission::SupervisionView,
        Permission::SupervisionManage,
        Permission::EnrollmentMove,
        Permission::CertificateTemplates,
        Permission::CertificatesIssue,
        Permission::CertificatesAll,
        Permission::CertificatesRelease,
        Permission::UniversityEmailVerifyManual,
        Permission::CoursesManage,
        Permission::SeriesManage,
        Permission::SeriesAddForTeacher,
        Permission::SeriesCapacityEdit,
        Permission::PlacesManage,
        Permission::SessionTitles,
        Permission::SeriesPlaceChange,
        Permission::AttendanceSupervise,
        Permission::ChangeRequestCreate,
        Permission::ChangeRequestSeries,
        Permission::ChangeRequestDecide,
        Permission::RecordingsManage,
        Permission::StaffManage,
        Permission::UsersDeleteAny,
        Permission::OperationsSettings,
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
            Permission::MeetConnect => "meet_connect",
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
            Permission::SupervisionView => "supervision_view",
            Permission::SupervisionManage => "supervision_manage",
            Permission::EnrollmentMove => "enrollment_move",
            Permission::CertificateTemplates => "certificate_templates",
            Permission::CertificatesIssue => "certificates_issue",
            Permission::CertificatesAll => "certificates_all",
            Permission::CertificatesRelease => "certificates_release",
            Permission::UniversityEmailVerifyManual => "university_email_verify_manual",
            Permission::CoursesManage => "courses_manage",
            Permission::SeriesManage => "series_manage",
            Permission::SeriesAddForTeacher => "series_add_for_teacher",
            Permission::SeriesCapacityEdit => "series_capacity_edit",
            Permission::PlacesManage => "places_manage",
            Permission::SessionTitles => "session_titles",
            Permission::SeriesPlaceChange => "series_place_change",
            Permission::AttendanceSupervise => "attendance_supervise",
            Permission::ChangeRequestCreate => "change_request_create",
            Permission::ChangeRequestSeries => "change_request_series",
            Permission::ChangeRequestDecide => "change_request_decide",
            Permission::RecordingsManage => "recordings_manage",
            Permission::StaffManage => "staff_manage",
            Permission::UsersDeleteAny => "users_delete_any",
            Permission::OperationsSettings => "operations_settings",
        }
    }

    /// True for permissions that a teacher (or a supervisor) holds only on
    /// her own halaqat; the room relation decides (see [`scope::check_room`]).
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
                | Permission::SeriesManage
                | Permission::SessionTitles
                | Permission::SeriesPlaceChange
                | Permission::RecordingsManage
        )
    }

    /// What the website asks per halaqah (phase 5): the room and session
    /// answers list the ones the caller holds on that halaqah
    /// (`capabilities`, see [`scope::RoomAccess::capabilities`]).
    pub const ROOM_CAPABILITIES: [Permission; 15] = [
        Permission::RoomEdit,
        Permission::RoomMakePublic,
        Permission::RoomArchive,
        Permission::EnrollmentsView,
        Permission::EnrollmentsManage,
        Permission::EnrollDirect,
        Permission::EnrollmentMove,
        Permission::Invite,
        Permission::SessionsManage,
        Permission::SessionInstant,
        Permission::AttendanceEdit,
        Permission::SessionRun,
        Permission::RecordsWrite,
        Permission::LiveObserve,
        Permission::RecordingsManage,
    ];
}

/// One of the admin's on/off switches (study 5.1). Teacher self-sign-up is
/// not a switch (AF-022). Stored in `app_settings` as `role.<key>` with a
/// JSON boolean; a missing row means the default (on).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoleSwitch {
    TeacherCreateRooms,
    TeacherPublicRooms,
    TeacherInviteStudents,
    TeacherManageEnrollments,
    TeacherManageSessions,
    TeacherArchiveRooms,
    /// Phase 5: a supervisor organises her teachers' halaqat
    /// ([`Permission::SupervisionManage`]). Off: she only views and listens
    /// (study 5.1); listening is not behind it.
    SupervisorManage,
    /// AF-024 (R8, D10): the أميرة may ask to move a whole series
    /// ([`Permission::ChangeRequestSeries`]). Off by default.
    TeacherChangeSeriesTime,
    /// AF-024 (R5, D5): the أميرة changes the place of one حلقة or of all
    /// future ones without approval ([`Permission::SeriesPlaceChange`]).
    TeacherChangePlace,
    /// AF-024 phase D (D34): a supervisor takes and corrects the attendance
    /// of her teachers' حلقات ([`Permission::AttendanceSupervise`]). On by
    /// default; not part of `supervisor_manage` (it is not organising).
    SupervisorEditAttendance,
    /// AF-047 (plan 3.1): a supervisor issues and hands over certificates
    /// ([`Permission::CertificatesIssue`], [`Permission::CertificatesRelease`])
    /// on her own halaqat and her teachers'. On by default.
    SupervisorIssueCertificates,
    /// AF-047 (plan 3.1): a teacher prepares certificates in her own halaqat,
    /// from templates opened to teachers ([`Permission::CertificatesIssue`]);
    /// she never hands over. Off by default. Unlike the older teacher
    /// switches it does not bind a supervisor on the halaqat she teaches.
    TeacherIssueCertificates,
}

impl RoleSwitch {
    /// Every switch, in the order of the admin screen.
    pub const ALL: [RoleSwitch; 12] = [
        RoleSwitch::TeacherCreateRooms,
        RoleSwitch::TeacherPublicRooms,
        RoleSwitch::TeacherInviteStudents,
        RoleSwitch::TeacherManageEnrollments,
        RoleSwitch::TeacherManageSessions,
        RoleSwitch::TeacherArchiveRooms,
        RoleSwitch::SupervisorManage,
        RoleSwitch::TeacherChangeSeriesTime,
        RoleSwitch::TeacherChangePlace,
        RoleSwitch::SupervisorEditAttendance,
        RoleSwitch::SupervisorIssueCertificates,
        RoleSwitch::TeacherIssueCertificates,
    ];

    /// The key in the API (`PUT /api/admin/role-settings {key, enabled}`).
    pub fn key(self) -> &'static str {
        match self {
            RoleSwitch::TeacherCreateRooms => "teacher_create_rooms",
            RoleSwitch::TeacherPublicRooms => "teacher_public_rooms",
            RoleSwitch::TeacherInviteStudents => "teacher_invite_students",
            RoleSwitch::TeacherManageEnrollments => "teacher_manage_enrollments",
            RoleSwitch::TeacherManageSessions => "teacher_manage_sessions",
            RoleSwitch::TeacherArchiveRooms => "teacher_archive_rooms",
            RoleSwitch::SupervisorManage => "supervisor_manage",
            RoleSwitch::TeacherChangeSeriesTime => "teacher_change_series_time",
            RoleSwitch::TeacherChangePlace => "teacher_change_place",
            RoleSwitch::SupervisorEditAttendance => "supervisor_edit_attendance",
            RoleSwitch::SupervisorIssueCertificates => "supervisor_issue_certificates",
            RoleSwitch::TeacherIssueCertificates => "teacher_issue_certificates",
        }
    }

    /// The key in `app_settings`.
    pub fn storage_key(self) -> String {
        format!("{}{}", RoleSwitch::STORAGE_PREFIX, self.key())
    }

    /// `app_settings` keys of the switches start with this.
    pub const STORAGE_PREFIX: &'static str = "role.";

    pub fn parse(key: &str) -> Option<RoleSwitch> {
        RoleSwitch::ALL.into_iter().find(|s| s.key() == key)
    }

    /// AF-019's switches are on by default (the behaviour before them);
    /// AF-024's `teacher_change_series_time` is off (study 4.2). AF-047: the
    /// owner's default, supervisors issue and teachers do not.
    pub fn default_value(self) -> bool {
        match self {
            RoleSwitch::TeacherCreateRooms
            | RoleSwitch::TeacherPublicRooms
            | RoleSwitch::TeacherInviteStudents
            | RoleSwitch::TeacherManageEnrollments
            | RoleSwitch::TeacherManageSessions
            | RoleSwitch::TeacherArchiveRooms
            | RoleSwitch::SupervisorManage
            | RoleSwitch::TeacherChangePlace
            | RoleSwitch::SupervisorEditAttendance
            | RoleSwitch::SupervisorIssueCertificates => true,
            RoleSwitch::TeacherChangeSeriesTime | RoleSwitch::TeacherIssueCertificates => false,
        }
    }

    /// The role whose rights the switch narrows (`"teacher"`, or
    /// `"supervisor"` for `supervisor_manage`). The teacher switches also bind
    /// a supervisor on the halaqat she teaches herself; on her teachers'
    /// halaqat only `supervisor_manage` binds her.
    pub fn applies_to(self) -> &'static str {
        match self {
            RoleSwitch::TeacherCreateRooms
            | RoleSwitch::TeacherPublicRooms
            | RoleSwitch::TeacherInviteStudents
            | RoleSwitch::TeacherManageEnrollments
            | RoleSwitch::TeacherManageSessions
            | RoleSwitch::TeacherArchiveRooms
            | RoleSwitch::TeacherChangeSeriesTime
            | RoleSwitch::TeacherChangePlace
            | RoleSwitch::TeacherIssueCertificates => "teacher",
            RoleSwitch::SupervisorManage
            | RoleSwitch::SupervisorEditAttendance
            | RoleSwitch::SupervisorIssueCertificates => "supervisor",
        }
    }
}

/// The switches in force. Read from `app_settings` once per request for the
/// roles they narrow ([`RoleSettings::for_role`]); no cache across requests,
/// so a change applies to the very next call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoleSettings {
    pub teacher_create_rooms: bool,
    pub teacher_public_rooms: bool,
    pub teacher_invite_students: bool,
    pub teacher_manage_enrollments: bool,
    pub teacher_manage_sessions: bool,
    pub teacher_archive_rooms: bool,
    pub supervisor_manage: bool,
    pub teacher_change_series_time: bool,
    pub teacher_change_place: bool,
    pub supervisor_edit_attendance: bool,
    /// AF-047: supervisors issue and hand over certificates (default on).
    pub supervisor_issue_certificates: bool,
    /// AF-047: teachers prepare certificates (default off).
    pub teacher_issue_certificates: bool,
}

/// The defaults ([`RoleSwitch::default_value`]): what a fresh installation has.
impl Default for RoleSettings {
    fn default() -> Self {
        RoleSettings::DEFAULTS
    }
}

impl RoleSettings {
    /// Every switch on (the defaults). A refusal that this would allow is a
    /// switch's doing: `permission_disabled`.
    pub const ALL_ON: RoleSettings = RoleSettings {
        teacher_create_rooms: true,
        teacher_public_rooms: true,
        teacher_invite_students: true,
        teacher_manage_enrollments: true,
        teacher_manage_sessions: true,
        teacher_archive_rooms: true,
        supervisor_manage: true,
        teacher_change_series_time: true,
        teacher_change_place: true,
        supervisor_edit_attendance: true,
        supervisor_issue_certificates: true,
        teacher_issue_certificates: true,
    };

    /// Every switch at its default ([`RoleSwitch::default_value`]).
    pub const DEFAULTS: RoleSettings = RoleSettings {
        teacher_change_series_time: false,
        teacher_issue_certificates: false,
        ..RoleSettings::ALL_ON
    };

    pub fn get(&self, switch: RoleSwitch) -> bool {
        match switch {
            RoleSwitch::TeacherCreateRooms => self.teacher_create_rooms,
            RoleSwitch::TeacherPublicRooms => self.teacher_public_rooms,
            RoleSwitch::TeacherInviteStudents => self.teacher_invite_students,
            RoleSwitch::TeacherManageEnrollments => self.teacher_manage_enrollments,
            RoleSwitch::TeacherManageSessions => self.teacher_manage_sessions,
            RoleSwitch::TeacherArchiveRooms => self.teacher_archive_rooms,
            RoleSwitch::SupervisorManage => self.supervisor_manage,
            RoleSwitch::TeacherChangeSeriesTime => self.teacher_change_series_time,
            RoleSwitch::TeacherChangePlace => self.teacher_change_place,
            RoleSwitch::SupervisorEditAttendance => self.supervisor_edit_attendance,
            RoleSwitch::SupervisorIssueCertificates => self.supervisor_issue_certificates,
            RoleSwitch::TeacherIssueCertificates => self.teacher_issue_certificates,
        }
    }

    pub fn set(&mut self, switch: RoleSwitch, on: bool) {
        let field = match switch {
            RoleSwitch::TeacherCreateRooms => &mut self.teacher_create_rooms,
            RoleSwitch::TeacherPublicRooms => &mut self.teacher_public_rooms,
            RoleSwitch::TeacherInviteStudents => &mut self.teacher_invite_students,
            RoleSwitch::TeacherManageEnrollments => &mut self.teacher_manage_enrollments,
            RoleSwitch::TeacherManageSessions => &mut self.teacher_manage_sessions,
            RoleSwitch::TeacherArchiveRooms => &mut self.teacher_archive_rooms,
            RoleSwitch::SupervisorManage => &mut self.supervisor_manage,
            RoleSwitch::TeacherChangeSeriesTime => &mut self.teacher_change_series_time,
            RoleSwitch::TeacherChangePlace => &mut self.teacher_change_place,
            RoleSwitch::SupervisorEditAttendance => &mut self.supervisor_edit_attendance,
            RoleSwitch::SupervisorIssueCertificates => &mut self.supervisor_issue_certificates,
            RoleSwitch::TeacherIssueCertificates => &mut self.teacher_issue_certificates,
        };
        *field = on;
    }

    /// Reads every switch from `app_settings` (one query).
    pub async fn load<'e, E>(db: E) -> Result<RoleSettings, sqlx::Error>
    where
        E: sqlx::PgExecutor<'e>,
    {
        crate::app_settings::role_settings(db).await
    }

    /// The switches that can change what `role` may do, read from the
    /// database; the defaults for a role no switch narrows (its permissions do
    /// not depend on them, see the `switches_only_narrow_the_teacher` test).
    pub async fn for_role<'e, E>(db: E, role: Role) -> Result<RoleSettings, sqlx::Error>
    where
        E: sqlx::PgExecutor<'e>,
    {
        match role {
            Role::Teacher | Role::Supervisor => RoleSettings::load(db).await,
            // AF-031: no switch narrows platform staff (plan 3.2).
            Role::Admin | Role::PlatformStaff | Role::Student => Ok(RoleSettings::ALL_ON),
        }
    }
}

/// May this role do this at all? For room-scoped permissions a teacher's or a
/// supervisor's `true` means "on her own halaqat"; ask the room relation for
/// a given one ([`RoomRelation::check`]: in phase 4 a supervisor only sees
/// her teachers' halaqat).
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
            | Permission::MeetConnect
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
            | Permission::RecordsWrite
            | Permission::SupervisionView
            | Permission::SupervisionManage
            | Permission::EnrollmentMove
            | Permission::CertificateTemplates
            | Permission::CertificatesIssue
            | Permission::CertificatesAll
            // AF-047: no switch narrows the admin.
            | Permission::CertificatesRelease
            | Permission::UniversityEmailVerifyManual
            | Permission::CoursesManage
            | Permission::SeriesManage
            | Permission::SeriesAddForTeacher
            | Permission::SeriesCapacityEdit
            | Permission::PlacesManage
            | Permission::SessionTitles
            | Permission::SeriesPlaceChange
            | Permission::AttendanceSupervise
            | Permission::ChangeRequestDecide
            | Permission::RecordingsManage
            // AF-031: the super admin manages platform staff, deletes any
            // account and holds the operations settings.
            | Permission::StaffManage
            | Permission::UsersDeleteAny
            | Permission::OperationsSettings => true,
            // An admin is not enrolled, and a session without a halaqah
            // needs one: she picks the halaqah (400 room_required). AF-024
            // phase E: she decides change requests; she does not ask.
            Permission::RoomJoin
            | Permission::SessionAutoRoom
            | Permission::ChangeRequestCreate
            | Permission::ChangeRequestSeries => false,
        },
        // AF-031 (plan 3.2): the admin's daily operations, every permission
        // listed by name (no shortcut through the admin arm), so a permission
        // added later needs a decision here. No switch binds her.
        Role::PlatformStaff => match p {
            Permission::ScopeAll
            | Permission::UsersManage
            | Permission::AdminDashboard
            | Permission::WebsiteListing
            | Permission::CalendarConnect
            | Permission::MeetConnect
            | Permission::RoomCreate
            | Permission::RoomAssignTeacher
            | Permission::RoomEdit
            | Permission::RoomMakePublic
            | Permission::RoomArchive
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
            | Permission::RecordsWrite
            | Permission::SupervisionView
            | Permission::SupervisionManage
            | Permission::EnrollmentMove
            | Permission::CertificateTemplates
            | Permission::CertificatesIssue
            | Permission::CertificatesAll
            // AF-047: staff issue and hand over; no switch narrows them.
            | Permission::CertificatesRelease
            | Permission::UniversityEmailVerifyManual
            | Permission::CoursesManage
            | Permission::SeriesManage
            | Permission::SeriesAddForTeacher
            | Permission::SeriesCapacityEdit
            | Permission::PlacesManage
            | Permission::SessionTitles
            | Permission::SeriesPlaceChange
            | Permission::AttendanceSupervise
            | Permission::ChangeRequestDecide
            | Permission::RecordingsManage
            | Permission::OperationsSettings => true,
            // The super admin's five (plan 3.2): platform-wide switches and
            // recording usage, the Google card, deleting a حلقة for good,
            // platform staff themselves, deleting an account with history.
            Permission::AppSettings
            | Permission::GoogleAdmin
            | Permission::RoomPurge
            | Permission::StaffManage
            | Permission::UsersDeleteAny => false,
            // As the admin: not enrolled, picks the halaqah, decides
            // change requests rather than asking.
            Permission::RoomJoin
            | Permission::SessionAutoRoom
            | Permission::ChangeRequestCreate
            | Permission::ChangeRequestSeries => false,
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
            | Permission::MeetConnect
            | Permission::RoomEdit
            | Permission::EnrollmentsView
            | Permission::StudentsList
            | Permission::SessionInstant
            | Permission::AttendanceEdit
            | Permission::SessionRun
            | Permission::RecordsWrite
            // AF-007: recording her own sessions (only while recording is
            // switched on: `RECORDING_ENABLED`).
            | Permission::RecordingsManage => true,
            // AF-018: in her own halaqat, from templates an admin opened to
            // teachers (`teachers_can_issue`; checked by the handler). AF-047:
            // only while the admin gave issuing to teachers (off by default);
            // she never hands over: her مشرفة or the platform team does.
            Permission::CertificatesIssue => s.teacher_issue_certificates,
            Permission::CertificatesRelease => false,
            // AF-024: her own series (until registration opens: `courses`)
            // and their titles; the place behind `teacher_change_place`.
            Permission::SeriesManage | Permission::SessionTitles => true,
            Permission::SeriesPlaceChange => s.teacher_change_place,
            // AF-024 phase E: she asks; the whole series behind its switch.
            Permission::ChangeRequestCreate => true,
            Permission::ChangeRequestSeries => s.teacher_change_series_time,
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
            | Permission::LiveObserve
            | Permission::SupervisionView
            | Permission::SupervisionManage
            | Permission::EnrollmentMove
            | Permission::CertificateTemplates
            | Permission::CertificatesAll
            | Permission::UniversityEmailVerifyManual
            | Permission::CoursesManage
            | Permission::SeriesAddForTeacher
            | Permission::SeriesCapacityEdit
            | Permission::PlacesManage
            | Permission::AttendanceSupervise
            | Permission::ChangeRequestDecide
            | Permission::StaffManage
            | Permission::UsersDeleteAny
            | Permission::OperationsSettings => false,
        },
        // Phase 4 (study D3): on the halaqat she teaches herself she has the
        // teacher's rights, under the teacher switches; she also sees her
        // teachers (`SupervisionView`). Phase 5: she organises her teachers'
        // halaqat (`SupervisionManage`), adds a student of her scope directly
        // and moves students, behind `supervisor_manage`; which halaqah is
        // decided by the room relation (`scope::RoomRelation::check_role`).
        // Listening as an observer is not behind the switch (study 5.1).
        Role::Supervisor => match p {
            Permission::RoomCreate => s.teacher_create_rooms,
            Permission::RoomMakePublic => s.teacher_public_rooms,
            Permission::RoomArchive => s.teacher_archive_rooms,
            Permission::EnrollmentsManage => s.teacher_manage_enrollments,
            Permission::Invite => s.teacher_invite_students,
            Permission::SessionsManage => s.teacher_manage_sessions,
            Permission::SessionAutoRoom => s.teacher_create_rooms && s.teacher_manage_sessions,
            Permission::SupervisionManage | Permission::EnrollDirect | Permission::EnrollmentMove => {
                s.supervisor_manage
            }
            // Listening to her teachers' sessions (the room relation decides
            // which); not behind the switch (study 5.1).
            Permission::LiveObserve => true,
            Permission::CalendarConnect
            | Permission::MeetConnect
            | Permission::RoomEdit
            | Permission::EnrollmentsView
            | Permission::StudentsList
            | Permission::SessionInstant
            | Permission::AttendanceEdit
            | Permission::SessionRun
            | Permission::RecordsWrite
            | Permission::SupervisionView
            // AF-007: on the halaqat she teaches herself; never on her
            // teachers' (`scope::supervisor_right`: she watches those).
            | Permission::RecordingsManage => true,
            // AF-018 (study 12.1): in her scope, from any published template;
            // not behind `supervisor_manage` (it is not organising). AF-047:
            // issuing and handing over behind their own switch (on by
            // default), on her own halaqat as on her teachers' (the teacher
            // switch never binds her).
            Permission::CertificatesIssue | Permission::CertificatesRelease => s.supervisor_issue_certificates,
            // AF-024: her own series like a teacher (at any time, D25); on
            // her teachers' series the room relation asks
            // `supervisor_manage`. Adding for an أميرة and the capacity are
            // organising (C2, D13). Places: not organising a halaqah (owner
            // question 12), so not behind the switch.
            Permission::SeriesManage | Permission::SessionTitles | Permission::PlacesManage => true,
            Permission::SeriesPlaceChange => s.teacher_change_place,
            Permission::SeriesAddForTeacher | Permission::SeriesCapacityEdit => s.supervisor_manage,
            // AF-024 phase D (D34): attendance of her teachers' حلقات.
            Permission::AttendanceSupervise => s.supervisor_edit_attendance,
            // AF-024 phase E: on a series she teaches she asks like an
            // أميرة (the teacher switch binds her there); she decides her
            // أميرات' requests (the room relation decides which).
            Permission::ChangeRequestCreate => true,
            Permission::ChangeRequestSeries => s.teacher_change_series_time,
            Permission::ChangeRequestDecide => true,
            Permission::ScopeAll
            | Permission::UsersManage
            | Permission::AdminDashboard
            | Permission::AppSettings
            | Permission::GoogleAdmin
            | Permission::WebsiteListing
            | Permission::RoomAssignTeacher
            | Permission::RoomPurge
            | Permission::RoomJoin
            | Permission::InstanceLinks
            | Permission::ShareLinksAll
            | Permission::CertificateTemplates
            | Permission::CertificatesAll
            | Permission::UniversityEmailVerifyManual
            | Permission::CoursesManage
            | Permission::StaffManage
            | Permission::UsersDeleteAny
            | Permission::OperationsSettings => false,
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

/// `403` unless the role [`allows`] the permission (with the actor's
/// switches). For a permission a switch can turn off, use [`check`] so the
/// refusal says `permission_disabled`.
pub fn require(actor: Actor, p: Permission) -> Result<(), axum::http::StatusCode> {
    check(actor, p).map_err(|_| axum::http::StatusCode::FORBIDDEN)
}

/// May the actor's role do `p` with the switches in force? When not,
/// [`Denial::Disabled`] if only a switch refuses it (the role would be
/// allowed with every switch on), [`Denial::Forbidden`] otherwise.
pub fn check(actor: Actor, p: Permission) -> Result<(), Denial> {
    check_role(actor.role, p, &actor.settings)
}

/// [`check`] for a role and switches.
pub fn check_role(role: Role, p: Permission, s: &RoleSettings) -> Result<(), Denial> {
    if allows(role, p, s) {
        Ok(())
    } else if allows(role, p, &RoleSettings::ALL_ON) {
        Err(Denial::Disabled)
    } else {
        Err(Denial::Forbidden)
    }
}

/// End-user profile rules apply to this role: the four-part name (AF-017),
/// Oman only and women only (AF-020). Admins are exempt; platform staff are
/// not (AF-031 P15: women staff in Oman, a profile step like a مشرفة). The
/// e-mail of a Google-linked account is managed by Google whatever the role
/// (AF-031 plan 3.3; `auth::update_profile`).
pub fn profile_rules_apply(role: Role) -> bool {
    match role {
        Role::Admin => false,
        Role::PlatformStaff | Role::Supervisor | Role::Teacher | Role::Student => true,
    }
}

/// The role teaches halaqat (study 6.4 "teaching roles", decision D3: a
/// supervisor may teach): qiraat taught on the profile, the session guide
/// e-mail, the admin's teacher picker. SQL uses [`TEACHING_ROLES_SQL`].
///
/// AF-065 phase 1 (owner, 2026-12-22): a مشرفة المنصة may also be the
/// teacher of her own حلقات. She keeps her one role and her relation `Admin`
/// to every halaqah (all her staff powers); in a halaqah she teaches, the
/// live room makes her its teacher ([`scope::RoomAccess::live_media_role`]).
/// The super admin stays out: the owner's account does not teach.
pub fn is_teaching_role(role: Role) -> bool {
    match role {
        Role::Teacher | Role::Supervisor | Role::PlatformStaff => true,
        Role::Admin | Role::Student => false,
    }
}

/// The role may be a مشرفة of أميرات: the one a أميرة is assigned to
/// (`teacher_supervision.supervisor_id`).
///
/// AF-065 phase 2 (owner, 2026-12-22): a مشرفة المنصة too, for the أميرات
/// assigned to her. It adds no right (she is `Admin` to every halaqah
/// already): it makes the assigned أميرات hers to follow, and their notices
/// come to her. The super admin stays out of the daily work. SQL uses
/// [`SUPERVISING_ROLES_SQL`].
pub fn is_supervising_role(role: Role) -> bool {
    match role {
        Role::Supervisor | Role::PlatformStaff => true,
        Role::Admin | Role::Teacher | Role::Student => false,
    }
}

/// AF-042: the role's rank on the help videos ladder. A user sees every
/// published video whose audience rank is at or below hers (`public` 0,
/// `student` 1, `teacher` 2, `supervisor` 3, `staff` 4); platform staff and
/// the super admin see all four series.
pub fn help_video_rank(role: Role) -> i32 {
    match role {
        Role::Student => 1,
        Role::Teacher => 2,
        Role::Supervisor => 3,
        Role::PlatformStaff | Role::Admin => 4,
    }
}

/// AF-066: whose help-video marks «من شاهدت ماذا» lists (the catalogue
/// admin): every role that teaches, supervises or runs the platform. What a
/// طالبة watched is never shown to anyone. SQL uses
/// [`HELP_WATCHER_ROLES_SQL`].
pub fn help_watcher_role(role: Role) -> bool {
    match role {
        Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Teacher => true,
        Role::Student => false,
    }
}

/// `users.role` values of [`help_watcher_role`], for SQL: `role IN
/// {HELP_WATCHER_ROLES_SQL}` (tested against it).
pub const HELP_WATCHER_ROLES_SQL: &str = "('teacher', 'supervisor', 'platform_staff', 'admin')";

/// AF-024 (study D18): the role proves a university e-mail at sign-up.
/// Students only; staff (also staff invited by the admin) are never asked.
pub fn university_email_applies(role: Role) -> bool {
    match role {
        Role::Student => true,
        Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Teacher => false,
    }
}

/// `users.role` values that teach, for SQL: `role IN {TEACHING_ROLES_SQL}`
/// (tested against [`is_teaching_role`]).
pub const TEACHING_ROLES_SQL: &str = "('teacher', 'supervisor', 'platform_staff')";

/// `users.role` values that may supervise أميرات, for SQL: `role IN
/// {SUPERVISING_ROLES_SQL}` (tested against [`is_supervising_role`]).
pub const SUPERVISING_ROLES_SQL: &str = "('supervisor', 'platform_staff')";

/// AF-065 phase 2 (SQL on `users`, no alias): she is the teacher of an active
/// halaqah now. The work she does, not her role.
pub(crate) const TEACHES_SQL: &str =
    "EXISTS (SELECT 1 FROM rooms tr WHERE tr.teacher_id = users.id AND tr.is_active)";

/// AF-065 phase 2 (SQL on `users`, no alias): أميرات are assigned to her now.
pub(crate) const SUPERVISES_SQL: &str =
    "EXISTS (SELECT 1 FROM teacher_supervision tsv WHERE tsv.supervisor_id = users.id)";

/// AF-031 (plan 3.4, P11): the operational notices of "the admins" (the
/// daily sign-ups digest, change requests and attendance notices with no
/// مشرفة الأميرات) go to super admins and platform staff alike: staff are the
/// ones who act. Each can switch them off in her notification settings.
pub fn receives_admin_notices(role: Role) -> bool {
    match role {
        Role::Admin | Role::PlatformStaff => true,
        Role::Supervisor | Role::Teacher | Role::Student => false,
    }
}

/// `users.role` values of [`receives_admin_notices`], for SQL:
/// `role IN {ADMIN_ROLES_SQL}` (tested against the function).
pub const ADMIN_ROLES_SQL: &str = "('admin', 'platform_staff')";

/// `403` code of the rank rule ([`may_manage_account`]).
pub const ACCOUNT_LOCKED: &str = "account_locked";

/// `403` code when inviting, creating or changing a role to or from
/// `platform_staff` without [`Permission::StaffManage`].
pub const STAFF_MANAGE_REQUIRED: &str = "staff_manage_required";

/// AF-031 (plan 3.3): may an actor of role `actor` write the account of
/// someone whose role is `target` (edit, e-mail, reset, delete, change the
/// role)? An admin every role below her, never another admin: admin accounts
/// are locked for everyone in the API (P17; the server commands change
/// them). Platform staff the three roles below them. Nobody else. Reading is
/// not restricted by this rule.
pub fn may_manage_account(actor: Role, target: Role) -> bool {
    match actor {
        Role::Admin => match target {
            Role::PlatformStaff | Role::Supervisor | Role::Teacher | Role::Student => true,
            Role::Admin => false,
        },
        Role::PlatformStaff => match target {
            Role::Supervisor | Role::Teacher | Role::Student => true,
            Role::Admin | Role::PlatformStaff => false,
        },
        Role::Supervisor | Role::Teacher | Role::Student => false,
    }
}

/// AF-031 (plan 3.5): may an account of this role be linked to a Google
/// account found only by its e-mail address? Never an admin (AF-012): owning
/// an address equal to an admin's gives nothing. An admin already linked by
/// a server command signs in by her Google subject.
pub fn google_link_by_email(role: Role) -> bool {
    match role {
        Role::Admin => false,
        Role::PlatformStaff | Role::Supervisor | Role::Teacher | Role::Student => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The full (role, permission) table with the default switches.
    #[test]
    #[rustfmt::skip]
    fn allows_table_with_default_switches() {
        use Permission::*;
        // (permission, admin, platform staff, supervisor, teacher, student).
        // The supervisor's room-scoped cells are "on her own halaqat" (the
        // room relation decides); on her teachers' halaqat the relation gives
        // her `SupervisionManage`'s actions (phase 5). AF-031: platform staff
        // have the admin's column minus five (plan 3.2).
        let table: [(Permission, bool, bool, bool, bool, bool); 52] = [
            (ScopeAll, true, true, false, false, false),
            (UsersManage, true, true, false, false, false),
            (AdminDashboard, true, true, false, false, false),
            (AppSettings, true, false, false, false, false),
            (GoogleAdmin, true, false, false, false, false),
            (WebsiteListing, true, true, false, false, false),
            (CalendarConnect, true, true, true, true, false),
            // AF-035: exactly the holders of CalendarConnect.
            (MeetConnect, true, true, true, true, false),
            (RoomCreate, true, true, true, true, false),
            (RoomAssignTeacher, true, true, false, false, false),
            (RoomEdit, true, true, true, true, false),
            (RoomMakePublic, true, true, true, true, false),
            (RoomArchive, true, true, true, true, false),
            (RoomPurge, true, false, false, false, false),
            (EnrollmentsView, true, true, true, true, false),
            (EnrollmentsManage, true, true, true, true, false),
            (EnrollDirect, true, true, true, false, false),
            (RoomJoin, false, false, false, false, true),
            (StudentsList, true, true, true, true, false),
            (Invite, true, true, true, true, false),
            (InstanceLinks, true, true, false, false, false),
            (ShareLinksAll, true, true, false, false, false),
            (SessionsManage, true, true, true, true, false),
            (SessionInstant, true, true, true, true, false),
            (SessionAutoRoom, false, false, true, true, false),
            (AttendanceEdit, true, true, true, true, false),
            (SessionRun, true, true, true, true, false),
            (LiveObserve, true, true, true, false, false),
            (RecordsWrite, true, true, true, true, false),
            (SupervisionView, true, true, true, false, false),
            (SupervisionManage, true, true, true, false, false),
            (EnrollmentMove, true, true, true, false, false),
            // AF-018.
            (CertificateTemplates, true, true, false, false, false),
            // AF-047: the teacher's issuing switch is off by default; the
            // supervisor's is on; she alone among them hands over.
            (CertificatesIssue, true, true, true, false, false),
            (CertificatesAll, true, true, false, false, false),
            (CertificatesRelease, true, true, true, false, false),
            // AF-024.
            (UniversityEmailVerifyManual, true, true, false, false, false),
            (CoursesManage, true, true, false, false, false),
            (SeriesManage, true, true, true, true, false),
            (SeriesAddForTeacher, true, true, true, false, false),
            (SeriesCapacityEdit, true, true, true, false, false),
            (PlacesManage, true, true, true, false, false),
            (SessionTitles, true, true, true, true, false),
            (SeriesPlaceChange, true, true, true, true, false),
            // AF-024 phase D (D34): attendance in place of her أميرات.
            (AttendanceSupervise, true, true, true, false, false),
            // AF-024 phase E: the series kind is off by default (its switch).
            (ChangeRequestCreate, false, false, true, true, false),
            (ChangeRequestSeries, false, false, false, false, false),
            (ChangeRequestDecide, true, true, true, false, false),
            // AF-007.
            (RecordingsManage, true, true, true, true, false),
            // AF-031.
            (StaffManage, true, false, false, false, false),
            (UsersDeleteAny, true, false, false, false, false),
            (OperationsSettings, true, true, false, false, false),
        ];
        let s = RoleSettings::default();
        // Every permission is in the table exactly once.
        for p in Permission::ALL {
            assert_eq!(table.iter().filter(|row| row.0 == p).count(), 1, "{p:?}");
        }
        for (p, admin, staff, supervisor, teacher, student) in table {
            assert_eq!(allows(Role::Admin, p, &s), admin, "admin {p:?}");
            assert_eq!(allows(Role::PlatformStaff, p, &s), staff, "platform staff {p:?}");
            assert_eq!(allows(Role::Supervisor, p, &s), supervisor, "supervisor {p:?}");
            assert_eq!(allows(Role::Teacher, p, &s), teacher, "teacher {p:?}");
            assert_eq!(allows(Role::Student, p, &s), student, "student {p:?}");
        }
        // Plan 3.2: 50 permissions, the admin holds 46, platform staff 41;
        // AF-035 adds MeetConnect to both, AF-047 CertificatesRelease.
        assert_eq!(Permission::ALL.len(), 52);
        assert_eq!(permission_names(Role::Admin, &RoleSettings::ALL_ON).len(), 48);
        assert_eq!(permission_names(Role::PlatformStaff, &RoleSettings::ALL_ON).len(), 43);
    }

    /// AF-031 (plan 6.1): platform staff hold a subset of the admin's
    /// permissions, and the admin's surplus is exactly the five of plan 3.2.
    #[test]
    fn platform_staff_is_the_admin_minus_five() {
        for s in [RoleSettings::ALL_ON, RoleSettings::DEFAULTS] {
            let mut missing: Vec<Permission> = Vec::new();
            for p in Permission::ALL {
                if allows(Role::PlatformStaff, p, &s) {
                    assert!(allows(Role::Admin, p, &s), "staff hold {p:?}, the admin does not");
                } else if allows(Role::Admin, p, &s) {
                    missing.push(p);
                }
            }
            assert_eq!(
                missing,
                vec![
                    Permission::AppSettings,
                    Permission::GoogleAdmin,
                    Permission::RoomPurge,
                    Permission::StaffManage,
                    Permission::UsersDeleteAny,
                ]
            );
        }
    }

    /// AF-031: no switch, alone or all together, changes what platform
    /// staff may do; their settings are the admin's (`ALL_ON`).
    #[test]
    fn switches_never_change_platform_staff() {
        let mut all_off = RoleSettings::ALL_ON;
        for sw in RoleSwitch::ALL {
            all_off.set(sw, false);
        }
        let mut cases = vec![RoleSettings::DEFAULTS, all_off];
        for sw in RoleSwitch::ALL {
            let mut s = RoleSettings::ALL_ON;
            s.set(sw, false);
            cases.push(s);
        }
        for s in cases {
            for p in Permission::ALL {
                assert_eq!(
                    allows(Role::PlatformStaff, p, &s),
                    allows(Role::PlatformStaff, p, &RoleSettings::ALL_ON),
                    "{p:?} {s:?}"
                );
            }
        }
    }

    /// AF-031 (plan 3.3, 6.1): the rank rule as a full 5 × 5 table.
    #[test]
    #[rustfmt::skip]
    fn may_manage_account_table() {
        use Role::*;
        // (actor, [target admin, platform staff, supervisor, teacher, student])
        let table: [(Role, [bool; 5]); 5] = [
            (Admin,         [false, true,  true,  true,  true]),
            (PlatformStaff, [false, false, true,  true,  true]),
            (Supervisor,    [false, false, false, false, false]),
            (Teacher,       [false, false, false, false, false]),
            (Student,       [false, false, false, false, false]),
        ];
        assert_eq!(table.map(|r| r.0), Role::ALL);
        for (actor, row) in table {
            for (target, want) in Role::ALL.into_iter().zip(row) {
                assert_eq!(may_manage_account(actor, target), want, "{actor:?} -> {target:?}");
            }
        }
        // Whoever manages accounts holds `users_manage`; whoever manages
        // platform staff holds `staff_manage`.
        for actor in Role::ALL {
            let any = Role::ALL.into_iter().any(|t| may_manage_account(actor, t));
            assert_eq!(any, allows(actor, Permission::UsersManage, &RoleSettings::ALL_ON), "{actor:?}");
            assert_eq!(
                may_manage_account(actor, PlatformStaff),
                allows(actor, Permission::StaffManage, &RoleSettings::ALL_ON),
                "{actor:?}"
            );
        }
    }

    /// AF-031: "the admins" of the operational notices, in Rust and in SQL.
    #[test]
    fn admin_notice_roles() {
        for r in Role::ALL {
            assert_eq!(
                ADMIN_ROLES_SQL.contains(&format!("'{}'", r.key())),
                receives_admin_notices(r),
                "{r:?}"
            );
        }
        assert!(receives_admin_notices(Role::PlatformStaff));
    }

    /// AF-031 (plan 3.5): only the admin is never linked by e-mail.
    #[test]
    fn google_link_by_email_except_admins() {
        for r in Role::ALL {
            assert_eq!(google_link_by_email(r), r != Role::Admin, "{r:?}");
        }
    }

    /// Each switch turns off exactly its cells: the teacher switches for the
    /// teacher and for the supervisor on her own halaqat; `supervisor_manage`
    /// the supervisor's organising (phase 5) and nothing of the teacher's.
    /// AF-047: each certificate switch narrows its own role only (per-role
    /// lists). The admin, platform staff and the student are never affected.
    #[test]
    fn switches_only_narrow_the_teacher() {
        use Permission::*;
        type Off = fn(&mut RoleSettings);
        // (name, turn it off, teacher cells lost, supervisor cells lost)
        let cases: [(&str, Off, &[Permission], &[Permission]); 12] = [
            (
                "teacher_create_rooms",
                |s| s.teacher_create_rooms = false,
                &[RoomCreate, SessionAutoRoom],
                &[RoomCreate, SessionAutoRoom],
            ),
            (
                "teacher_public_rooms",
                |s| s.teacher_public_rooms = false,
                &[RoomMakePublic],
                &[RoomMakePublic],
            ),
            (
                "teacher_invite_students",
                |s| s.teacher_invite_students = false,
                &[Invite],
                &[Invite],
            ),
            (
                "teacher_manage_enrollments",
                |s| s.teacher_manage_enrollments = false,
                &[EnrollmentsManage],
                &[EnrollmentsManage],
            ),
            (
                "teacher_manage_sessions",
                |s| s.teacher_manage_sessions = false,
                &[SessionsManage, SessionAutoRoom],
                &[SessionsManage, SessionAutoRoom],
            ),
            (
                "teacher_archive_rooms",
                |s| s.teacher_archive_rooms = false,
                &[RoomArchive],
                &[RoomArchive],
            ),
            (
                "supervisor_manage",
                |s| s.supervisor_manage = false,
                &[],
                &[
                    SupervisionManage,
                    EnrollDirect,
                    EnrollmentMove,
                    SeriesAddForTeacher,
                    SeriesCapacityEdit,
                ],
            ),
            // AF-024 phase E: the series-wide request.
            (
                "teacher_change_series_time",
                |s| s.teacher_change_series_time = false,
                &[ChangeRequestSeries],
                &[ChangeRequestSeries],
            ),
            (
                "teacher_change_place",
                |s| s.teacher_change_place = false,
                &[SeriesPlaceChange],
                &[SeriesPlaceChange],
            ),
            (
                "supervisor_edit_attendance",
                |s| s.supervisor_edit_attendance = false,
                &[],
                &[AttendanceSupervise],
            ),
            // AF-047: the supervisor's issuing and hand-over; the teacher's
            // issuing (it does not bind a supervisor on her own halaqat).
            (
                "supervisor_issue_certificates",
                |s| s.supervisor_issue_certificates = false,
                &[],
                &[CertificatesIssue, CertificatesRelease],
            ),
            (
                "teacher_issue_certificates",
                |s| s.teacher_issue_certificates = false,
                &[CertificatesIssue],
                &[],
            ),
        ];
        // Every switch has its case.
        for sw in RoleSwitch::ALL {
            assert_eq!(cases.iter().filter(|c| c.0 == sw.key()).count(), 1, "{sw:?}");
        }
        let on = RoleSettings::ALL_ON;
        for (name, off, teacher_lost, supervisor_lost) in cases {
            let mut s = on;
            off(&mut s);
            for p in Permission::ALL {
                let want_teacher = allows(Role::Teacher, p, &on) && !teacher_lost.contains(&p);
                assert_eq!(
                    allows(Role::Teacher, p, &s),
                    want_teacher,
                    "{name} teacher {p:?}"
                );
                let want_supervisor = allows(Role::Supervisor, p, &on) && !supervisor_lost.contains(&p);
                assert_eq!(
                    allows(Role::Supervisor, p, &s),
                    want_supervisor,
                    "{name} supervisor {p:?}"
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
                assert_eq!(
                    allows(Role::PlatformStaff, p, &s),
                    allows(Role::PlatformStaff, p, &on),
                    "{name} platform staff {p:?}"
                );
            }
        }
    }

    /// Each switch has its own field, key and storage key; parse round-trips.
    #[test]
    fn switches_round_trip() {
        let mut keys: Vec<&str> = RoleSwitch::ALL.iter().map(|s| s.key()).collect();
        for sw in RoleSwitch::ALL {
            assert_eq!(RoleSwitch::parse(sw.key()), Some(sw));
            assert_eq!(sw.storage_key(), format!("role.{}", sw.key()));
            assert_eq!(RoleSettings::DEFAULTS.get(sw), sw.default_value(), "{sw:?}");
            assert_eq!(RoleSettings::default().get(sw), sw.default_value(), "{sw:?}");
            assert!(RoleSettings::ALL_ON.get(sw));
            let mut s = RoleSettings::ALL_ON;
            s.set(sw, false);
            for other in RoleSwitch::ALL {
                assert_eq!(s.get(other), other != sw, "{sw:?} {other:?}");
            }
        }
        // AF-024: the series-time switch is off by default; AF-047 the
        // teacher's certificate switch.
        let off: Vec<RoleSwitch> = RoleSwitch::ALL.into_iter().filter(|s| !s.default_value()).collect();
        assert_eq!(off, vec![RoleSwitch::TeacherChangeSeriesTime, RoleSwitch::TeacherIssueCertificates]);
        assert_eq!(RoleSwitch::parse("teacher_self_signup"), None);
        assert_eq!(RoleSwitch::parse("role.teacher_create_rooms"), None);
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), RoleSwitch::ALL.len());
    }

    /// A refusal caused by a switch is `Disabled`; one the role never has is
    /// `Forbidden`; the admin is never refused by a switch.
    #[test]
    fn check_tells_a_switch_from_the_role() {
        let mut off = RoleSettings::ALL_ON;
        off.teacher_create_rooms = false;
        let teacher = Actor { id: Uuid::from_u128(7), role: Role::Teacher, settings: off };
        assert_eq!(check(teacher, Permission::RoomCreate), Err(Denial::Disabled));
        assert_eq!(check(teacher, Permission::UsersManage), Err(Denial::Forbidden));
        assert_eq!(check(teacher, Permission::RoomEdit), Ok(()));
        let admin = Actor { role: Role::Admin, ..teacher };
        assert_eq!(check(admin, Permission::RoomCreate), Ok(()));
        let student = Actor { role: Role::Student, ..teacher };
        assert_eq!(check(student, Permission::RoomCreate), Err(Denial::Forbidden));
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
        assert_eq!(Role::parse("supervisor"), Some(Role::Supervisor));
        assert_eq!(Role::parse("platform_staff"), Some(Role::PlatformStaff));
        assert_eq!(Role::parse("platformstaff"), None);
        assert_eq!(Role::parse("Admin"), None);
        assert_eq!(Role::parse("Supervisor"), None);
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
        assert!(admin.contains(&"supervision_view"));
        // AF-031: the admin's list without the five (plan 3.2).
        let staff = permission_names(Role::PlatformStaff, &s);
        let five = ["app_settings", "google_admin", "room_purge", "staff_manage", "users_delete_any"];
        let want: Vec<&str> = admin.iter().copied().filter(|n| !five.contains(n)).collect();
        assert_eq!(staff, want);
        assert!(staff.contains(&"operations_settings"));
        // The supervisor: the teacher's list, the supervision screens and
        // (phase 5) organising her teachers' halaqat.
        let mut supervisor = permission_names(Role::Supervisor, &s);
        let mut want = teacher.clone();
        want.extend([
            "supervision_view",
            "supervision_manage",
            "enroll_direct",
            "enrollment_move",
            "live_observe",
            // AF-024.
            "series_add_for_teacher",
            "series_capacity_edit",
            "places_manage",
            // AF-024 phase D.
            "attendance_supervise",
            // AF-024 phase E.
            "change_request_decide",
            // AF-047: issuing is hers by default (not the teacher's), with
            // the hand-over.
            "certificates_issue",
            "certificates_release",
        ]);
        supervisor.sort();
        want.sort();
        assert_eq!(supervisor, want);
        // `supervisor_manage` off: back to the teacher's list, the view, and
        // listening (not behind the switch).
        let mut off = s;
        off.supervisor_manage = false;
        let mut supervisor = permission_names(Role::Supervisor, &off);
        let mut want = teacher.clone();
        want.extend([
            "supervision_view",
            "live_observe",
            "places_manage",
            "attendance_supervise",
            "change_request_decide",
            "certificates_issue",
            "certificates_release",
        ]);
        supervisor.sort();
        want.sort();
        assert_eq!(supervisor, want);
        // AF-047: the teacher's list has no certificate right by default;
        // with her switch on, issuing only.
        assert!(!teacher.contains(&"certificates_issue"));
        let mut on = s;
        on.teacher_issue_certificates = true;
        let teacher_on = permission_names(Role::Teacher, &on);
        assert!(teacher_on.contains(&"certificates_issue") && !teacher_on.contains(&"certificates_release"));
    }

    #[test]
    fn help_watcher_roles() {
        for r in Role::ALL {
            assert_eq!(
                HELP_WATCHER_ROLES_SQL.contains(&format!("'{}'", r.key())),
                help_watcher_role(r),
                "{r:?}"
            );
        }
        assert!(!help_watcher_role(Role::Student));
    }

    #[test]
    fn teaching_roles() {
        for r in Role::ALL {
            assert_eq!(
                TEACHING_ROLES_SQL.contains(&format!("'{}'", r.key())),
                is_teaching_role(r),
                "{r:?}"
            );
        }
        // AF-065 phase 1: platform staff teach their own حلقات; the super
        // admin and students never teach.
        let teaching: Vec<Role> = Role::ALL.into_iter().filter(|r| is_teaching_role(*r)).collect();
        assert_eq!(teaching, vec![Role::PlatformStaff, Role::Supervisor, Role::Teacher]);
        assert!(profile_rules_apply(Role::Supervisor));
        // AF-031 (P15): platform staff follow the profile rules; the admin
        // alone is exempt.
        for r in Role::ALL {
            assert_eq!(profile_rules_apply(r), r != Role::Admin, "{r:?}");
        }
    }

    /// AF-065 phase 2: who a أميرة may be assigned to.
    #[test]
    fn supervising_roles() {
        for r in Role::ALL {
            assert_eq!(
                SUPERVISING_ROLES_SQL.contains(&format!("'{}'", r.key())),
                is_supervising_role(r),
                "{r:?}"
            );
            // Whoever supervises reads the supervision pages, and is never
            // supervised herself (only an أميرة is assigned).
            if is_supervising_role(r) {
                assert!(allows(r, Permission::SupervisionView, &RoleSettings::default()), "{r:?}");
            }
        }
        let supervising: Vec<Role> = Role::ALL.into_iter().filter(|r| is_supervising_role(*r)).collect();
        assert_eq!(supervising, vec![Role::PlatformStaff, Role::Supervisor]);
    }

    #[test]
    fn only_students_prove_a_university_email() {
        for r in Role::ALL {
            assert_eq!(university_email_applies(r), r == Role::Student, "{r:?}");
        }
    }

    #[test]
    fn room_scoped_permissions_are_held_by_teachers() {
        let s = RoleSettings::default();
        for p in Permission::ALL.into_iter().filter(|p| p.is_room_scoped()) {
            assert!(allows(Role::Teacher, p, &s), "{p:?}");
            assert!(allows(Role::Supervisor, p, &s), "{p:?}");
            assert!(allows(Role::Admin, p, &s), "{p:?}");
            assert!(allows(Role::PlatformStaff, p, &s), "{p:?}");
            assert!(!allows(Role::Student, p, &s), "{p:?}");
        }
    }
}
