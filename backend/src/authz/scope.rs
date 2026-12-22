// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019: scope. What the actor is to one halaqah or one student, and the SQL
//! that limits list queries to what she may see.
//!
//! RULE: no `_ =>` arm on `Role` here either (see `authz/mod.rs`).
//!
//! "Students of a teacher" exists once, as [`students_of_teachers_sql`]:
//! approved enrolments in halaqat of those teachers. Groups of students (later)
//! change that function and [`push_room_scope`], nothing else.
//!
//! The supervisor's scope (phase 4, study 6.3) is one SQL fragment,
//! [`supervisor_scope_sql`]: "teacher `$T` is the actor herself, or a teacher
//! the admin assigned to her". It is read from `teacher_supervision` on every
//! request (no cache), so moving a teacher to another supervisor takes effect
//! on the next call. Out of her scope is 404 for one object
//! ([`Denial::Hidden`]) and an empty list for lists.

use axum::http::StatusCode;
use sqlx::{PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use super::{allows, check, check_role, Actor, Denial, Permission, Refused, Role, RoleSettings};

/// `enrollments.status` (CHECK: pending, approved, rejected).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnrollmentStatus {
    Pending,
    Approved,
    Rejected,
}

impl EnrollmentStatus {
    pub fn parse(s: &str) -> Option<EnrollmentStatus> {
        match s {
            "pending" => Some(EnrollmentStatus::Pending),
            "approved" => Some(EnrollmentStatus::Approved),
            "rejected" => Some(EnrollmentStatus::Rejected),
            _ => None,
        }
    }
}

/// What the actor is to one halaqah.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomRelation {
    /// Every halaqah.
    Admin,
    /// Her own halaqah (`rooms.teacher_id`): a teacher's, or a supervisor's
    /// who teaches it (study D3).
    Owner,
    /// A halaqah of a teacher the admin assigned to this supervisor.
    Supervisor,
    /// A student with an enrolment row in it.
    Student(EnrollmentStatus),
    /// A student without an enrolment, in a public halaqah.
    PublicVisitor,
    /// Nothing: another teacher's halaqah, outside a supervisor's scope, or a
    /// private one the student is not in.
    None,
}

/// What a supervisor may do on a halaqah of a teacher assigned to her
/// (study 5.2, Supervisor column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SupervisorRight {
    /// She sees it (and, phase 5, listens): not behind any switch.
    View,
    /// She organises it (phase 5): behind `supervisor_manage` only, never
    /// the teacher switches (those narrow the teacher).
    Manage,
    /// Never on a halaqah she does not teach: grading, records, attendance,
    /// starting or running a session, deleting it for good, choosing its
    /// teacher, and every permission not tied to a halaqah.
    No,
}

/// Every permission is decided here by name (no wildcard), so a new one must
/// be placed in one of the three rows.
fn supervisor_right(p: Permission) -> SupervisorRight {
    match p {
        // AF-018: issuing a certificate to a student of her teacher's halaqah
        // (study 12.1) is not organising, so it is not behind the switch.
        // AF-047: nor is handing one over; both follow her own certificate
        // switch (`allows` reads it).
        Permission::EnrollmentsView
        | Permission::LiveObserve
        | Permission::CertificatesIssue
        | Permission::CertificatesRelease => SupervisorRight::View,
        // AF-024 phase D (D34): taking and correcting her teachers'
        // attendance is behind its own switch (`allows` reads it), not
        // behind `supervisor_manage`.
        Permission::AttendanceSupervise => SupervisorRight::View,
        Permission::RoomCreate
        | Permission::RoomEdit
        | Permission::RoomMakePublic
        | Permission::RoomArchive
        | Permission::EnrollmentsManage
        | Permission::EnrollDirect
        | Permission::EnrollmentMove
        | Permission::Invite
        | Permission::SessionsManage
        | Permission::SupervisionManage
        // AF-024: organising her teachers' series: adding one for an أميرة
        // (C2), its slot, capacity (D13), titles and place.
        | Permission::SeriesManage
        | Permission::SeriesAddForTeacher
        | Permission::SeriesCapacityEdit
        | Permission::SessionTitles
        | Permission::SeriesPlaceChange
        // AF-024 fix pass 2 (finding 4): deciding her أميرات' change
        // requests changes their timetable, which organising covers: behind
        // `supervisor_manage` (off: the admins decide).
        | Permission::ChangeRequestDecide => SupervisorRight::Manage,
        Permission::ScopeAll
        | Permission::UsersManage
        | Permission::AdminDashboard
        | Permission::AppSettings
        | Permission::GoogleAdmin
        | Permission::WebsiteListing
        | Permission::CalendarConnect
        | Permission::MeetConnect
        | Permission::RoomAssignTeacher
        | Permission::RoomPurge
        | Permission::RoomJoin
        | Permission::StudentsList
        | Permission::InstanceLinks
        | Permission::ShareLinksAll
        | Permission::SessionInstant
        | Permission::SessionAutoRoom
        | Permission::AttendanceEdit
        | Permission::SessionRun
        | Permission::RecordsWrite
        | Permission::SupervisionView
        | Permission::CertificateTemplates
        | Permission::CertificatesAll
        | Permission::UniversityEmailVerifyManual
        // AF-024: not tied to a halaqah (the handler checks the institution).
        | Permission::CoursesManage
        | Permission::PlacesManage
        // AF-024 phase E: she asks only on a series she teaches (`Owner`).
        | Permission::ChangeRequestCreate
        | Permission::ChangeRequestSeries
        // AF-007: recording is running a session, which she never does on
        // her teachers' halaqat; she watches their recordings as a member.
        | Permission::RecordingsManage
        // AF-031: accounts and operations settings, not tied to a halaqah.
        | Permission::StaffManage
        | Permission::UsersDeleteAny
        | Permission::OperationsSettings => SupervisorRight::No,
    }
}

/// Out of scope: a supervisor gets [`Denial::Hidden`] (404, study 6.3); the
/// other roles keep the [`Denial::Forbidden`] they had in phase 1.
pub fn hidden_or_forbidden(role: Role) -> Denial {
    match role {
        Role::Supervisor => Denial::Hidden,
        Role::Admin | Role::PlatformStaff | Role::Teacher | Role::Student => Denial::Forbidden,
    }
}

impl RoomRelation {
    /// May someone with this relation (and this role and these switches) do
    /// `p` on the halaqah? The admin and the halaqah's own teacher as the
    /// role and the switches allow (the teacher never observes her own
    /// halaqah: she teaches it); a supervisor on her teacher's halaqah what
    /// [`supervisor_right`] gives her: viewing and listening always,
    /// organising while `supervisor_manage` is on (`permission_disabled`
    /// otherwise); nobody else. Out of scope is [`hidden_or_forbidden`].
    pub fn check_role(self, role: Role, settings: &RoleSettings, p: Permission) -> Result<(), Denial> {
        match self {
            RoomRelation::Admin => check_role(role, p, settings),
            RoomRelation::Owner => match p {
                Permission::LiveObserve => Err(Denial::Forbidden),
                _ => check_role(role, p, settings),
            },
            RoomRelation::Supervisor => match supervisor_right(p) {
                SupervisorRight::View => check_role(role, p, settings),
                SupervisorRight::Manage => check_role(role, Permission::SupervisionManage, settings),
                SupervisorRight::No => Err(Denial::Forbidden),
            },
            RoomRelation::Student(_) | RoomRelation::PublicVisitor => Err(Denial::Forbidden),
            RoomRelation::None => Err(hidden_or_forbidden(role)),
        }
    }

    /// [`Self::check_role`] for the actor.
    pub fn check(self, actor: Actor, p: Permission) -> Result<(), Denial> {
        self.check_role(actor.role, &actor.settings, p)
    }

    /// Sees the halaqah's sessions, schedules, drawings, enrolments and
    /// records: everyone but the outsiders (and a student whose request is
    /// not approved).
    pub fn sees_inside(self) -> bool {
        matches!(
            self,
            RoomRelation::Admin
                | RoomRelation::Owner
                | RoomRelation::Supervisor
                | RoomRelation::Student(EnrollmentStatus::Approved)
        )
    }
}

/// The relation of an actor to a halaqah of teacher `teacher_id`, from the
/// facts about it. Pure; [`room_relation`] and [`teacher_relation`] read the
/// facts.
fn relation_of(
    actor: Actor,
    teacher_id: Uuid,
    supervises: bool,
    is_public: bool,
    own_enrollment: Option<EnrollmentStatus>,
) -> RoomRelation {
    match actor.role {
        // AF-031: platform staff are to every halaqah what the admin is;
        // what they may do there is still asked of their own role
        // (`check_role`), so `room_purge` stays refused to them.
        Role::Admin | Role::PlatformStaff => RoomRelation::Admin,
        Role::Teacher => {
            if actor.id == teacher_id {
                RoomRelation::Owner
            } else {
                RoomRelation::None
            }
        }
        Role::Supervisor => {
            if actor.id == teacher_id {
                RoomRelation::Owner
            } else if supervises {
                RoomRelation::Supervisor
            } else {
                RoomRelation::None
            }
        }
        Role::Student => match own_enrollment {
            Some(status) => RoomRelation::Student(status),
            None if is_public => RoomRelation::PublicVisitor,
            None => RoomRelation::None,
        },
    }
}

/// The relation and the facts about the halaqah it was decided on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomAccess {
    pub relation: RoomRelation,
    pub role: Role,
    pub teacher_id: Uuid,
    pub is_public: bool,
    pub is_active: bool,
    /// The actor's own enrolment row in this halaqah, whatever her role.
    pub own_enrollment: Option<EnrollmentStatus>,
    /// The switches in force for the actor (from [`Actor::settings`]).
    pub settings: RoleSettings,
}

/// Who someone is in a live session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveRole {
    /// The halaqah's teacher: controls, microphone.
    Teacher,
    /// Listens only (the admin; phase 5, a supervisor in her teacher's
    /// session): no seat, no controls, no hand, always in the list.
    Observer,
    /// An approved student.
    Student,
}

impl RoomAccess {
    /// The pure half of [`room_relation`], for handlers that already read the
    /// halaqah's row. `supervises`: the actor is a supervisor and the
    /// halaqah's teacher is assigned to her ([`supervises`]).
    pub fn new(
        actor: Actor,
        teacher_id: Uuid,
        is_public: bool,
        is_active: bool,
        own_enrollment: Option<EnrollmentStatus>,
        supervises: bool,
    ) -> RoomAccess {
        RoomAccess {
            relation: relation_of(actor, teacher_id, supervises, is_public, own_enrollment),
            role: actor.role,
            teacher_id,
            is_public,
            is_active,
            own_enrollment,
            settings: actor.settings,
        }
    }

    /// May the actor do `p` on this halaqah? See [`RoomRelation::check_role`].
    pub fn may(&self, p: Permission) -> bool {
        self.check(p).is_ok()
    }

    /// [`Self::may`] with the reason: [`Denial::Forbidden`] when she has no
    /// right on this halaqah (whatever the switches), [`Denial::Hidden`] when
    /// it is outside a supervisor's scope, else what [`check`] says for the
    /// role and the switches.
    pub fn check(&self, p: Permission) -> Result<(), Denial> {
        self.relation.check_role(self.role, &self.settings, p)
    }

    /// Phase 5: the names of [`Permission::ROOM_CAPABILITIES`] the actor
    /// holds on this halaqah, for the website (`capabilities` on the room
    /// and session answers): the role-level `permissions` list cannot say
    /// "this halaqah yes, that one no".
    pub fn capabilities(&self) -> Vec<&'static str> {
        Permission::ROOM_CAPABILITIES
            .iter()
            .filter(|p| self.may(**p))
            .map(|p| p.name())
            .collect()
    }

    /// Sees the halaqah's sessions, schedules and drawings: the admin, the
    /// teacher, her supervisor, an approved student.
    pub fn is_member(&self) -> bool {
        self.relation.sees_inside()
    }

    /// `Ok` for a member ([`Self::is_member`]), else `404` outside a
    /// supervisor's scope and `403` for everyone else (as before).
    pub fn require_member(&self) -> Result<(), StatusCode> {
        if self.is_member() {
            Ok(())
        } else {
            Err(self.refusal())
        }
    }

    /// The status of a refusal on this halaqah: `404` when it is outside a
    /// supervisor's scope, `403` otherwise (the halaqah is visible, or the
    /// actor is not a supervisor).
    pub fn refusal(&self) -> StatusCode {
        match self.relation {
            RoomRelation::None => hidden_or_forbidden(self.role).status(),
            RoomRelation::Admin
            | RoomRelation::Owner
            | RoomRelation::Supervisor
            | RoomRelation::Student(_)
            | RoomRelation::PublicVisitor => StatusCode::FORBIDDEN,
        }
    }

    /// `GET /api/rooms/{id}`: another teacher's halaqah is 404 (phase 0, S2),
    /// so is a halaqah outside a supervisor's scope; a student needs an
    /// active halaqah that is public or where she has a pending or approved
    /// enrolment (403 otherwise).
    pub fn check_view(&self) -> Result<(), StatusCode> {
        match self.relation {
            RoomRelation::Admin | RoomRelation::Owner | RoomRelation::Supervisor => Ok(()),
            RoomRelation::Student(status) => {
                if !self.is_active {
                    return Err(StatusCode::FORBIDDEN);
                }
                let open = matches!(
                    status,
                    EnrollmentStatus::Pending | EnrollmentStatus::Approved
                );
                if !self.is_public && !open {
                    return Err(StatusCode::FORBIDDEN);
                }
                Ok(())
            }
            RoomRelation::PublicVisitor => {
                if self.is_active {
                    Ok(())
                } else {
                    Err(StatusCode::FORBIDDEN)
                }
            }
            RoomRelation::None => match self.role {
                Role::Student => Err(StatusCode::FORBIDDEN),
                Role::Teacher | Role::Supervisor | Role::Admin | Role::PlatformStaff => Err(StatusCode::NOT_FOUND),
            },
        }
    }

    /// The invitation token goes to those who may invite with it (not to a
    /// teacher whose `teacher_invite_students` switch is off; to a supervisor
    /// on her teacher's halaqah while `supervisor_manage` is on) and to
    /// approved students (it is also the live room code).
    pub fn sees_share_token(&self) -> bool {
        match self.relation {
            RoomRelation::Admin | RoomRelation::Owner | RoomRelation::Supervisor => {
                self.may(Permission::Invite)
            }
            RoomRelation::Student(status) => status == EnrollmentStatus::Approved,
            RoomRelation::PublicVisitor | RoomRelation::None => false,
        }
    }

    /// AF-030 (contract 2.2): the series' join link goes to its staff (the
    /// admin, its teacher, her مشرفة in scope, whatever her switches) and to
    /// its approved students; never to a pending or rejected request, a
    /// visitor of a public halaqah or an outsider.
    pub fn sees_join_code(&self) -> bool {
        match self.relation {
            RoomRelation::Admin | RoomRelation::Owner | RoomRelation::Supervisor => true,
            RoomRelation::Student(status) => status == EnrollmentStatus::Approved,
            RoomRelation::PublicVisitor | RoomRelation::None => false,
        }
    }

    /// Joining the live-session WebSocket: the admin observes (unless the
    /// halaqah is her own), the halaqah's teacher teaches (a supervisor too,
    /// in her own halaqah), a supervisor observes her teacher's session
    /// (phase 5, not behind `supervisor_manage`), an approved student is a
    /// student. `None` is refused with [`Self::refusal`].
    pub fn live_ws_role(&self, actor: Actor) -> Option<LiveRole> {
        let s = actor.settings;
        if actor.id == self.teacher_id {
            Some(LiveRole::Teacher)
        } else if self.may(Permission::LiveObserve) {
            Some(LiveRole::Observer)
        } else if self.own_enrollment == Some(EnrollmentStatus::Approved)
            && allows(actor.role, Permission::RoomJoin, &s)
        {
            Some(LiveRole::Student)
        } else {
            None
        }
    }

    /// LiveKit media grants and the Meet join: the halaqah's teacher teaches,
    /// whoever she is (AF-065 phase 1: a مشرفة المنصة, or the admin, in a
    /// halaqah of her own gets the teacher's microphone and screen, as the
    /// session channel already says); the admin and platform staff listen
    /// everywhere else, a supervisor listens to her teacher's session (phase
    /// 5), and any account with an approved enrolment gets the student grant.
    /// Differs from [`Self::live_ws_role`] only for a teacher with an
    /// enrolment, which the API no longer creates.
    pub fn live_media_role(&self, actor: Actor) -> Option<LiveRole> {
        if actor.id == self.teacher_id {
            Some(LiveRole::Teacher)
        } else if self.relation == RoomRelation::Admin || self.may(Permission::LiveObserve) {
            Some(LiveRole::Observer)
        } else if self.own_enrollment == Some(EnrollmentStatus::Approved) {
            Some(LiveRole::Student)
        } else {
            None
        }
    }
}

/// The actor's relation to one halaqah: one query. `None` when the halaqah
/// does not exist.
pub async fn room_relation(
    db: &PgPool,
    actor: Actor,
    room_id: Uuid,
) -> Result<Option<RoomAccess>, StatusCode> {
    let row: Option<(Uuid, bool, bool, Option<String>, bool)> = sqlx::query_as(&format!(
        "SELECT r.teacher_id, r.is_public, r.is_active, \
         (SELECT e.status FROM enrollments e WHERE e.room_id = r.id AND e.student_id = $2 LIMIT 1), \
         {} \
         FROM rooms r WHERE r.id = $1",
        supervised_by_sql("r.teacher_id", "$2")
    ))
    .bind(room_id)
    .bind(actor.id)
    .fetch_optional(db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(row.map(|(teacher_id, is_public, is_active, status, supervised)| {
        let own = status.as_deref().and_then(EnrollmentStatus::parse);
        let supervises = actor.role == Role::Supervisor && supervised;
        RoomAccess::new(actor, teacher_id, is_public, is_active, own, supervises)
    }))
}

/// `404` when the halaqah does not exist (or is outside a supervisor's
/// scope), `403` unless the actor [`RoomAccess::may`] do `p` on it.
pub async fn require_room(
    db: &PgPool,
    actor: Actor,
    room_id: Uuid,
    p: Permission,
) -> Result<RoomAccess, StatusCode> {
    let access = room_relation(db, actor, room_id)
        .await?
        .ok_or(StatusCode::NOT_FOUND)?;
    access.check(p).map_err(Denial::status)?;
    Ok(access)
}

/// Is teacher `teacher_id` assigned to supervisor `actor`? Always false for
/// the other roles (no query).
pub async fn supervises(db: &PgPool, actor: Actor, teacher_id: Uuid) -> Result<bool, StatusCode> {
    match actor.role {
        Role::Supervisor => sqlx::query_scalar(&format!("SELECT {}", supervised_by_sql("$1", "$2")))
            .bind(teacher_id)
            .bind(actor.id)
            .fetch_one(db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR),
        Role::Admin | Role::PlatformStaff | Role::Teacher | Role::Student => Ok(false),
    }
}

/// The actor's relation to the halaqat of teacher `teacher_id` (no enrolment
/// facts: a student is [`RoomRelation::None`], which refuses everything a
/// teacher-side check asks). A query only for a supervisor.
pub async fn teacher_relation(
    db: &PgPool,
    actor: Actor,
    teacher_id: Uuid,
) -> Result<RoomRelation, StatusCode> {
    let supervised = supervises(db, actor, teacher_id).await?;
    Ok(relation_of(actor, teacher_id, supervised, false, None))
}

/// May the actor do `p` on a halaqah of `room_teacher_id`? The halaqah's
/// teacher and the admin as the role and switches allow; a supervisor on her
/// teacher's halaqah what [`supervisor_right`] gives her. Refusals:
/// `403` (or `permission_disabled` when only a switch refuses), `404` outside
/// a supervisor's scope, `500` on a database error.
pub async fn check_room(
    db: &PgPool,
    actor: Actor,
    p: Permission,
    room_teacher_id: Uuid,
) -> Result<(), Refused> {
    let relation = teacher_relation(db, actor, room_teacher_id).await?;
    relation.check(actor, p)?;
    Ok(())
}

/// `POST /api/rooms` by someone who does not pick among all teachers (not
/// the admin): whose halaqah it creates, and may she? Her own, under the
/// teacher switches (`teacher_create_rooms`, `teacher_public_rooms`); for a
/// supervisor naming a teacher of hers (phase 5), that teacher's, under
/// `supervisor_manage` only (`is_public` included); outside her scope 404.
/// Another teacher's id from a teacher is ignored, as before phase 1.
pub async fn room_create_teacher(
    db: &PgPool,
    actor: Actor,
    requested: Option<Uuid>,
    is_public: bool,
) -> Result<Uuid, Refused> {
    let foreign = requested.filter(|t| *t != actor.id);
    match (actor.role, foreign) {
        (Role::Supervisor, Some(teacher)) => {
            check_room(db, actor, Permission::RoomCreate, teacher).await?;
            if is_public {
                check_room(db, actor, Permission::RoomMakePublic, teacher).await?;
            }
            Ok(teacher)
        }
        (Role::Supervisor, None) | (Role::Admin | Role::PlatformStaff | Role::Teacher | Role::Student, _) => {
            check(actor, Permission::RoomCreate)?;
            if is_public {
                check(actor, Permission::RoomMakePublic)?;
            }
            Ok(actor.id)
        }
    }
}

/// Phase 5: may the actor add this student directly (she already holds
/// `EnrollDirect` on the halaqah)? The admin anyone; a supervisor only a
/// student already in her scope ([`students_in_scope_sql`]), else 404 (she
/// cannot learn that the student exists); nobody else.
pub async fn check_enroll_student(db: &PgPool, actor: Actor, student_id: Uuid) -> Result<(), StatusCode> {
    match actor.role {
        Role::Admin | Role::PlatformStaff => Ok(()),
        Role::Supervisor => {
            if student_relation(db, actor, student_id).await?.sees_records() {
                Ok(())
            } else {
                Err(StatusCode::NOT_FOUND)
            }
        }
        Role::Teacher | Role::Student => Err(StatusCode::FORBIDDEN),
    }
}

/// AF-019 phase 5: does the actor listen to a live session of a halaqah of
/// `teacher_id` as an observer (the admin; a supervisor in her teacher's
/// session)? Share links and the Meet join use it where they asked "is this
/// the admin" before.
pub async fn observes(db: &PgPool, actor: Actor, teacher_id: Uuid) -> Result<bool, StatusCode> {
    let relation = teacher_relation(db, actor, teacher_id).await?;
    Ok(relation == RoomRelation::Admin || relation.check(actor, Permission::LiveObserve).is_ok())
}

/// [`RoomAccess::require_member`] by id. A halaqah that does not exist: the
/// admin passes (her list is simply empty), a supervisor gets 404, everyone
/// else 403; as before.
pub async fn require_member(db: &PgPool, actor: Actor, room_id: Uuid) -> Result<(), StatusCode> {
    match room_relation(db, actor, room_id).await? {
        Some(access) => access.require_member(),
        None => match actor.role {
            Role::Admin | Role::PlatformStaff => Ok(()),
            Role::Supervisor => Err(StatusCode::NOT_FOUND),
            Role::Teacher | Role::Student => Err(StatusCode::FORBIDDEN),
        },
    }
}

/// "Teacher `t_col` is assigned to supervisor `param`".
fn supervised_by_sql(t_col: &str, param: &str) -> String {
    assert_qualified(t_col);
    format!(
        "EXISTS (SELECT 1 FROM teacher_supervision ts WHERE ts.teacher_id = {t_col} AND ts.supervisor_id = {param})"
    )
}

/// The teacher column of a supervisor scope must name its table (or be a
/// placeholder): inside the `EXISTS` an unqualified `teacher_id` binds to
/// `ts.teacher_id`, and the scope turns always true.
fn assert_qualified(t_col: &str) {
    debug_assert!(
        t_col.contains('.') || t_col.starts_with('$'),
        "unqualified teacher column in a supervisor scope: {t_col}"
    );
}

/// Study 6.3: "teacher `t_col` is in the scope of supervisor `param`": the
/// supervisor herself (her own halaqat), or a teacher assigned to her.
pub fn supervisor_scope_sql(t_col: &str, param: &str) -> String {
    format!("({t_col} = {param} OR {})", supervised_by_sql(t_col, param))
}

/// Pushes "teacher `t_col` is in the actor's scope" (no leading `AND`): the
/// admin `TRUE`, a teacher herself, a supervisor [`supervisor_scope_sql`], a
/// student `FALSE` (no teacher is in a student's scope).
pub fn push_teacher_in_scope(qb: &mut QueryBuilder<'_, Postgres>, actor: Actor, t_col: &str) {
    match actor.role {
        Role::Admin | Role::PlatformStaff => {
            qb.push("TRUE");
        }
        Role::Teacher => {
            qb.push(format!("{t_col} = "));
            qb.push_bind(actor.id);
        }
        Role::Supervisor => {
            assert_qualified(t_col);
            qb.push(format!("({t_col} = "));
            qb.push_bind(actor.id);
            qb.push(format!(
                " OR EXISTS (SELECT 1 FROM teacher_supervision ts WHERE ts.teacher_id = {t_col} AND ts.supervisor_id = "
            ));
            qb.push_bind(actor.id);
            qb.push("))");
        }
        Role::Student => {
            qb.push("FALSE");
        }
    }
}

/// Limits a query on halaqat (alias `room_alias`, or a table joined to it) to
/// those the actor belongs to: all for the admin, her own for a teacher, her
/// own and her teachers' for a supervisor, the approved ones for a student.
/// Sessions and their figures use it.
pub fn push_room_scope(qb: &mut QueryBuilder<'_, Postgres>, actor: Actor, room_alias: &str) {
    match actor.role {
        Role::Admin | Role::PlatformStaff => {}
        Role::Teacher => {
            qb.push(format!(" AND {room_alias}.teacher_id = "));
            qb.push_bind(actor.id);
        }
        Role::Supervisor => {
            qb.push(" AND ");
            push_teacher_in_scope(qb, actor, &format!("{room_alias}.teacher_id"));
        }
        Role::Student => {
            qb.push(format!(
                " AND EXISTS (SELECT 1 FROM enrollments e WHERE e.room_id = {room_alias}.id AND e.student_id = "
            ));
            qb.push_bind(actor.id);
            qb.push(" AND e.status = 'approved')");
        }
    }
}

/// The halaqat list: like [`push_room_scope`], but a student also sees
/// public halaqat and those she asked to join, active ones only.
pub fn push_room_list_scope(qb: &mut QueryBuilder<'_, Postgres>, actor: Actor, room_alias: &str) {
    match actor.role {
        Role::Admin | Role::PlatformStaff => {}
        Role::Teacher | Role::Supervisor => push_room_scope(qb, actor, room_alias),
        Role::Student => {
            qb.push(format!(
                " AND ({room_alias}.is_public = true OR EXISTS (SELECT 1 FROM enrollments e \
                 WHERE e.room_id = {room_alias}.id AND e.student_id = "
            ));
            qb.push_bind(actor.id);
            qb.push(" AND e.status IN ('approved', 'pending')))");
            qb.push(format!(" AND {room_alias}.is_active = true"));
        }
    }
}

/// Feeds of records (recitation list, statistics, annotations): all for the
/// admin, the records she graded for a teacher, her own for a student, and
/// for a supervisor the records in her scope ([`push_record_scope`]).
/// Narrower than [`push_record_scope`] for a teacher, as before phase 1.
pub fn push_graded_scope(qb: &mut QueryBuilder<'_, Postgres>, actor: Actor, rec_alias: &str) {
    match actor.role {
        Role::Admin | Role::PlatformStaff => {}
        Role::Teacher => {
            qb.push(format!(" AND {rec_alias}.teacher_id = "));
            qb.push_bind(actor.id);
        }
        Role::Supervisor => push_record_scope(qb, actor, rec_alias),
        Role::Student => {
            qb.push(format!(" AND {rec_alias}.student_id = "));
            qb.push_bind(actor.id);
        }
    }
}

/// A student's records seen by someone allowed to see that student (phase 0,
/// S4; study 5.2): the record's halaqah is in scope, or it has no halaqah and
/// its grader is in scope. For a teacher, her own halaqat and what she graded
/// without one, never another teacher's halaqah; for a supervisor, the same
/// over her own and her teachers' halaqat.
pub fn push_record_scope(qb: &mut QueryBuilder<'_, Postgres>, actor: Actor, rec_alias: &str) {
    match actor.role {
        Role::Admin | Role::PlatformStaff | Role::Student => {}
        Role::Teacher => {
            qb.push(format!(
                " AND ({rec_alias}.room_id IN (SELECT id FROM rooms WHERE teacher_id = "
            ));
            qb.push_bind(actor.id);
            qb.push(format!(
                ") OR ({rec_alias}.room_id IS NULL AND {rec_alias}.teacher_id = "
            ));
            qb.push_bind(actor.id);
            qb.push("))");
        }
        Role::Supervisor => {
            qb.push(format!(
                " AND ({rec_alias}.room_id IN (SELECT sr.id FROM rooms sr WHERE "
            ));
            push_teacher_in_scope(qb, actor, "sr.teacher_id");
            qb.push(format!(") OR ({rec_alias}.room_id IS NULL AND "));
            push_teacher_in_scope(qb, actor, &format!("{rec_alias}.teacher_id"));
            qb.push("))");
        }
    }
}

/// Edit or delete a record, step its plan, delete its annotations: the admin,
/// or the teacher who graded it (a supervisor too, for what she graded in her
/// own halaqah; she never grades in her teachers' halaqat).
pub fn may_write_record(actor: Actor, grader_id: Option<Uuid>) -> bool {
    allows(actor.role, Permission::RecordsWrite, &actor.settings)
        && match actor.role {
            Role::Admin | Role::PlatformStaff => true,
            Role::Teacher | Role::Supervisor => grader_id == Some(actor.id),
            Role::Student => false,
        }
}

/// Is a record in a supervisor's scope? Its halaqah's teacher is, or it has
/// no halaqah and its grader is.
async fn record_in_supervisor_scope(
    db: &PgPool,
    actor: Actor,
    room_id: Option<Uuid>,
    grader_id: Option<Uuid>,
) -> Result<bool, StatusCode> {
    match (room_id, grader_id) {
        (Some(room), _) => sqlx::query_scalar(&format!(
            "SELECT EXISTS (SELECT 1 FROM rooms r WHERE r.id = $1 AND {})",
            supervisor_scope_sql("r.teacher_id", "$2")
        ))
        .bind(room)
        .bind(actor.id)
        .fetch_one(db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR),
        (None, Some(grader)) => Ok(grader == actor.id || supervises(db, actor, grader).await?),
        (None, None) => Ok(false),
    }
}

/// One record, read (`GET /api/recitations/{id}`): the admin; the teacher who
/// graded it; the student it belongs to (403 for anyone else, as before);
/// a supervisor when the record is in her scope (404 otherwise).
pub async fn check_record_view(
    db: &PgPool,
    actor: Actor,
    student_id: Option<Uuid>,
    room_id: Option<Uuid>,
    grader_id: Option<Uuid>,
) -> Result<(), StatusCode> {
    let ok = match actor.role {
        Role::Admin | Role::PlatformStaff => true,
        Role::Teacher => grader_id == Some(actor.id),
        Role::Student => student_id == Some(actor.id),
        Role::Supervisor => {
            if record_in_supervisor_scope(db, actor, room_id, grader_id).await? {
                true
            } else {
                return Err(StatusCode::NOT_FOUND);
            }
        }
    };
    if ok {
        Ok(())
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

/// One record, changed ([`may_write_record`]); a refusal is `403`, or `404`
/// when the record is outside a supervisor's scope.
pub async fn check_record_write(
    db: &PgPool,
    actor: Actor,
    room_id: Option<Uuid>,
    grader_id: Option<Uuid>,
) -> Result<(), StatusCode> {
    if may_write_record(actor, grader_id) {
        return Ok(());
    }
    Err(record_refusal(db, actor, room_id, grader_id).await?)
}

/// `403`, or `404` for a supervisor when the record is outside her scope.
async fn record_refusal(
    db: &PgPool,
    actor: Actor,
    room_id: Option<Uuid>,
    grader_id: Option<Uuid>,
) -> Result<StatusCode, StatusCode> {
    let hidden = match actor.role {
        Role::Supervisor => !record_in_supervisor_scope(db, actor, room_id, grader_id).await?,
        Role::Admin | Role::PlatformStaff | Role::Teacher | Role::Student => false,
    };
    Ok(if hidden {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::FORBIDDEN
    })
}

/// Annotate a record (the caller already holds `RecordsWrite`): its grader or
/// the admin. A record with no grader may be annotated by any teacher, as
/// before (study 2.4, "minor gap"); a supervisor only in her own halaqah,
/// since she never annotates in her teachers' halaqat.
pub async fn check_annotate(
    db: &PgPool,
    actor: Actor,
    room_id: Option<Uuid>,
    grader_id: Option<Uuid>,
) -> Result<(), StatusCode> {
    if grader_id.is_some() {
        return check_record_write(db, actor, room_id, grader_id).await;
    }
    let ok = match actor.role {
        Role::Admin | Role::PlatformStaff | Role::Teacher => true,
        Role::Student => false,
        Role::Supervisor => match room_id {
            Some(room) => room_relation(db, actor, room)
                .await?
                .is_some_and(|a| a.relation == RoomRelation::Owner),
            None => false,
        },
    };
    if ok {
        Ok(())
    } else {
        Err(record_refusal(db, actor, room_id, grader_id).await?)
    }
}

/// The id bound where [`record_scope_sql`] is used: the actor whose scope
/// narrows the records, or None when nothing is narrowed (the admin; the
/// student herself, already checked by [`student_relation`]).
pub fn record_scope_param(actor: Actor) -> Option<Uuid> {
    match actor.role {
        Role::Teacher | Role::Supervisor => Some(actor.id),
        Role::Admin | Role::PlatformStaff | Role::Student => None,
    }
}

/// [`push_record_scope`] for plain SQL: `param` is the placeholder bound to
/// [`record_scope_param`] (NULL: no narrowing), `prefix` the table alias
/// (or table name) with its dot. It may be "" only for the teacher's and
/// the admin's form; the supervisor's needs it (see [`assert_qualified`]).
pub fn record_scope_sql(actor: Actor, prefix: &str, param: &str) -> String {
    match actor.role {
        Role::Admin | Role::PlatformStaff | Role::Teacher | Role::Student => format!(
            "({param}::uuid IS NULL OR {prefix}room_id IN (SELECT id FROM rooms WHERE teacher_id = {param}) \
             OR ({prefix}room_id IS NULL AND {prefix}teacher_id = {param}))"
        ),
        Role::Supervisor => format!(
            "({param}::uuid IS NULL OR {prefix}room_id IN (SELECT sr.id FROM rooms sr WHERE {}) \
             OR ({prefix}room_id IS NULL AND {}))",
            supervisor_scope_sql("sr.teacher_id", param),
            supervisor_scope_sql(&format!("{prefix}teacher_id"), param)
        ),
    }
}

/// "Student `student_col` is a student of a teacher in `teachers`": an
/// approved enrolment in one of their halaqat. `teachers` is an SQL list
/// (a placeholder, or a subquery returning teacher ids).
pub fn students_of_teachers_sql(student_col: &str, teachers: &str) -> String {
    students_where_teacher(student_col, &format!("r.teacher_id IN ({teachers})"))
}

/// "Student `student_col` is in supervisor `param`'s scope": a student of
/// the supervisor herself or of one of her teachers ([`supervisor_scope_sql`]).
pub fn students_in_scope_sql(student_col: &str, param: &str) -> String {
    students_where_teacher(student_col, &supervisor_scope_sql("r.teacher_id", param))
}

/// The one definition of "students of a teacher": approved enrolments in
/// halaqat (`r`) whose teacher matches `teacher_pred`.
fn students_where_teacher(student_col: &str, teacher_pred: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
         WHERE e.student_id = {student_col} AND e.status = 'approved' AND {teacher_pred})"
    )
}

/// What the actor is to one student.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudentRelation {
    Admin,
    /// The student herself.
    Myself,
    /// One of the teacher's students ([`students_of_teachers_sql`]).
    HerTeacher,
    /// A student of the supervisor or of one of her teachers
    /// ([`students_in_scope_sql`]).
    HerSupervisor,
    None,
}

impl StudentRelation {
    /// May see the student's records and progress (narrowed by
    /// [`push_record_scope`]).
    pub fn sees_records(self) -> bool {
        match self {
            StudentRelation::Admin
            | StudentRelation::Myself
            | StudentRelation::HerTeacher
            | StudentRelation::HerSupervisor => true,
            StudentRelation::None => false,
        }
    }

    /// `Ok` when she [`Self::sees_records`]; else `404` for a supervisor and
    /// `403` for the others (as before).
    pub fn require_records(self, role: Role) -> Result<(), StatusCode> {
        if self.sees_records() {
            Ok(())
        } else {
            Err(hidden_or_forbidden(role).status())
        }
    }
}

pub async fn student_relation(
    db: &PgPool,
    actor: Actor,
    student_id: Uuid,
) -> Result<StudentRelation, StatusCode> {
    let in_scope = |sql: String| async move {
        sqlx::query_scalar::<_, bool>(&format!("SELECT {sql}"))
            .bind(student_id)
            .bind(actor.id)
            .fetch_one(db)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
    };
    match actor.role {
        Role::Admin | Role::PlatformStaff => Ok(StudentRelation::Admin),
        Role::Student => Ok(if actor.id == student_id {
            StudentRelation::Myself
        } else {
            StudentRelation::None
        }),
        Role::Teacher => Ok(if in_scope(students_of_teachers_sql("$1", "$2")).await? {
            StudentRelation::HerTeacher
        } else {
            StudentRelation::None
        }),
        Role::Supervisor => Ok(if in_scope(students_in_scope_sql("$1", "$2")).await? {
            StudentRelation::HerSupervisor
        } else {
            StudentRelation::None
        }),
    }
}

/// May the actor record a recitation for this student (phase 0, S3)? The
/// admin anywhere; a teacher (or a supervisor, study D3) in her own halaqah
/// for a student approved in it, or without a halaqah for one of her own
/// students. A supervisor never grades in her teachers' halaqat.
pub async fn may_record_for(
    db: &PgPool,
    actor: Actor,
    student_id: Uuid,
    room_id: Option<Uuid>,
) -> Result<bool, StatusCode> {
    if !allows(actor.role, Permission::RecordsWrite, &actor.settings) {
        return Ok(false);
    }
    match actor.role {
        Role::Admin | Role::PlatformStaff => Ok(true),
        Role::Student => Ok(false),
        Role::Teacher | Role::Supervisor => {
            let her_students = format!("SELECT {}", students_of_teachers_sql("$1", "$2"));
            let q = match room_id {
                Some(rid) => sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM rooms r INNER JOIN enrollments e ON e.room_id = r.id \
                     WHERE r.id = $1 AND r.teacher_id = $2 AND e.student_id = $3 AND e.status = 'approved')",
                )
                .bind(rid)
                .bind(actor.id)
                .bind(student_id),
                None => sqlx::query_scalar(&her_students).bind(student_id).bind(actor.id),
            };
            q.fetch_one(db)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// [`may_record_for`] with the refusal: `403`, or for a supervisor `404` when
/// the halaqah (or, without one, the student) is outside her scope.
pub async fn check_record_for(
    db: &PgPool,
    actor: Actor,
    student_id: Uuid,
    room_id: Option<Uuid>,
) -> Result<(), StatusCode> {
    if may_record_for(db, actor, student_id, room_id).await? {
        return Ok(());
    }
    let hidden = match actor.role {
        Role::Supervisor => match room_id {
            Some(room) => room_relation(db, actor, room)
                .await?
                .is_none_or(|a| a.relation == RoomRelation::None),
            None => !student_relation(db, actor, student_id).await?.sees_records(),
        },
        Role::Admin | Role::PlatformStaff | Role::Teacher | Role::Student => false,
    };
    Err(if hidden {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::FORBIDDEN
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(role: Role) -> Actor {
        Actor {
            id: Uuid::from_u128(1),
            role,
            settings: RoleSettings::ALL_ON,
        }
    }
    const OWNER: Uuid = Uuid::from_u128(1);
    const OTHER: Uuid = Uuid::from_u128(2);

    fn access(role: Role, teacher: Uuid, public: bool, own: Option<EnrollmentStatus>) -> RoomAccess {
        RoomAccess::new(actor(role), teacher, public, true, own, false)
    }

    #[test]
    fn relation_by_role() {
        let a = access(Role::Admin, OTHER, false, None);
        assert_eq!(a.relation, RoomRelation::Admin);
        let t = access(Role::Teacher, OWNER, false, None);
        assert_eq!(t.relation, RoomRelation::Owner);
        let t = access(Role::Teacher, OTHER, true, Some(EnrollmentStatus::Approved));
        assert_eq!(
            t.relation,
            RoomRelation::None,
            "a teacher is never a student of a halaqah"
        );
        // `supervises` means nothing for a teacher.
        let t = RoomAccess::new(actor(Role::Teacher), OTHER, false, true, None, true);
        assert_eq!(t.relation, RoomRelation::None);
        let s = access(Role::Student, OTHER, false, Some(EnrollmentStatus::Pending));
        assert_eq!(s.relation, RoomRelation::Student(EnrollmentStatus::Pending));
        let s = access(Role::Student, OTHER, true, None);
        assert_eq!(s.relation, RoomRelation::PublicVisitor);
        let s = access(Role::Student, OTHER, false, None);
        assert_eq!(s.relation, RoomRelation::None);
        // The supervisor: her own halaqah, her teacher's, anyone else's.
        let sup = access(Role::Supervisor, OWNER, false, None);
        assert_eq!(sup.relation, RoomRelation::Owner);
        let sup = RoomAccess::new(actor(Role::Supervisor), OTHER, false, true, None, true);
        assert_eq!(sup.relation, RoomRelation::Supervisor);
        let sup = access(Role::Supervisor, OTHER, true, Some(EnrollmentStatus::Approved));
        assert_eq!(sup.relation, RoomRelation::None);
    }

    /// AF-031 (plan 3.2): platform staff are to every halaqah what the admin
    /// is (relation `Admin`, member, listener, every student and record in
    /// scope), but the relation asks their own role: `room_purge` is refused
    /// on every halaqah, and the room answer's `capabilities` never carry it.
    #[test]
    fn platform_staff_on_any_halaqah() {
        let staff = actor(Role::PlatformStaff);
        let any = RoomAccess::new(staff, OTHER, false, false, None, false);
        assert_eq!(any.relation, RoomRelation::Admin);
        for p in Permission::ALL {
            assert_eq!(any.may(p), allows(Role::PlatformStaff, p, &RoleSettings::ALL_ON), "{p:?}");
        }
        assert_eq!(any.check(Permission::RoomPurge), Err(Denial::Forbidden));
        assert_eq!(any.check(Permission::AppSettings), Err(Denial::Forbidden));
        let admin = RoomAccess::new(actor(Role::Admin), OTHER, false, false, None, false);
        assert_eq!(admin.check(Permission::RoomPurge), Ok(()));
        assert!(!Permission::ROOM_CAPABILITIES.contains(&Permission::RoomPurge));
        assert_eq!(any.capabilities(), admin.capabilities());
        assert!(any.is_member());
        assert_eq!(any.check_view(), Ok(()));
        assert!(any.sees_share_token());
        assert_eq!(any.live_ws_role(staff), Some(LiveRole::Observer));
        assert_eq!(any.live_media_role(staff), Some(LiveRole::Observer));
        assert!(may_write_record(staff, None));
        assert_eq!(record_scope_param(staff), None);
        assert_eq!(hidden_or_forbidden(Role::PlatformStaff), Denial::Forbidden);
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("");
        push_room_scope(&mut qb, staff, "r");
        push_room_list_scope(&mut qb, staff, "r");
        push_graded_scope(&mut qb, staff, "rec");
        push_record_scope(&mut qb, staff, "rec");
        assert_eq!(qb.sql(), "", "no narrowing, as for the admin");
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("");
        push_teacher_in_scope(&mut qb, staff, "r.teacher_id");
        assert_eq!(qb.sql(), "TRUE");
    }

    /// AF-065 phase 1: a مشرفة المنصة who teaches a halaqah of her own is its
    /// teacher in the live room (session channel and media grants alike),
    /// and keeps her relation `Admin` there, so every staff power stays. On
    /// any other halaqah she listens, as before.
    #[test]
    fn platform_staff_teaches_her_own_halaqah() {
        let staff = actor(Role::PlatformStaff);
        let own = RoomAccess::new(staff, OWNER, false, true, None, false);
        assert_eq!(own.relation, RoomRelation::Admin, "her staff powers stay");
        assert_eq!(own.live_ws_role(staff), Some(LiveRole::Teacher));
        assert_eq!(own.live_media_role(staff), Some(LiveRole::Teacher));
        for p in [
            Permission::AttendanceEdit,
            Permission::RecordsWrite,
            Permission::SessionRun,
            Permission::SessionInstant,
            Permission::CertificatesIssue,
        ] {
            assert_eq!(own.check(p), Ok(()), "{p:?} in her own halaqah");
        }
        let other = RoomAccess::new(staff, OTHER, false, true, None, false);
        assert_eq!(other.live_ws_role(staff), Some(LiveRole::Observer));
        assert_eq!(other.live_media_role(staff), Some(LiveRole::Observer));
        // A public halaqah of another teacher: still a listener.
        let public = RoomAccess::new(staff, OTHER, true, true, None, false);
        assert_eq!(public.live_media_role(staff), Some(LiveRole::Observer));
    }

    /// `ScopeAll` (what the website sees) is exactly the `Admin` relation.
    #[test]
    fn scope_all_is_the_admin_relation() {
        for role in Role::ALL {
            let access = RoomAccess::new(actor(role), OTHER, false, true, None, true);
            assert_eq!(
                allows(role, Permission::ScopeAll, &RoleSettings::default()),
                access.relation == RoomRelation::Admin,
                "{role:?}"
            );
        }
    }

    #[test]
    fn view_rule() {
        use EnrollmentStatus::*;
        let view = |role, teacher, public, active, own| {
            RoomAccess::new(actor(role), teacher, public, active, own, false).check_view()
        };
        assert_eq!(view(Role::Admin, OTHER, false, false, None), Ok(()));
        assert_eq!(view(Role::Teacher, OWNER, false, false, None), Ok(()));
        assert_eq!(
            view(Role::Teacher, OTHER, true, true, None),
            Err(StatusCode::NOT_FOUND)
        );
        assert_eq!(
            view(Role::Student, OTHER, false, true, Some(Approved)),
            Ok(())
        );
        assert_eq!(
            view(Role::Student, OTHER, false, true, Some(Pending)),
            Ok(())
        );
        assert_eq!(
            view(Role::Student, OTHER, false, true, Some(Rejected)),
            Err(StatusCode::FORBIDDEN)
        );
        assert_eq!(
            view(Role::Student, OTHER, true, true, Some(Rejected)),
            Ok(())
        );
        assert_eq!(
            view(Role::Student, OTHER, true, false, Some(Approved)),
            Err(StatusCode::FORBIDDEN)
        );
        assert_eq!(view(Role::Student, OTHER, true, true, None), Ok(()));
        assert_eq!(
            view(Role::Student, OTHER, false, true, None),
            Err(StatusCode::FORBIDDEN)
        );
        // Supervisor: her own and her teachers' halaqat, archived too; 404
        // for anything else, public or not.
        assert_eq!(view(Role::Supervisor, OWNER, false, false, None), Ok(()));
        let sup = RoomAccess::new(actor(Role::Supervisor), OTHER, false, false, None, true);
        assert_eq!(sup.check_view(), Ok(()));
        assert_eq!(
            view(Role::Supervisor, OTHER, true, true, None),
            Err(StatusCode::NOT_FOUND)
        );
    }

    #[test]
    fn manage_needs_role_and_relation() {
        // The actors carry every switch on (`actor`), so the role is asked
        // with the same switches (AF-024 phase E: `change_request_series`
        // is off by default).
        for p in Permission::ALL {
            let admin = access(Role::Admin, OTHER, false, None);
            assert_eq!(
                admin.may(p),
                allows(Role::Admin, p, &RoleSettings::ALL_ON),
                "{p:?}"
            );
            // The halaqah's teacher never observes it: she teaches it.
            let own = access(Role::Teacher, OWNER, false, None);
            assert_eq!(
                own.may(p),
                allows(Role::Teacher, p, &RoleSettings::ALL_ON) && p != Permission::LiveObserve,
                "{p:?}"
            );
            let other = access(Role::Teacher, OTHER, false, None);
            assert!(!other.may(p), "{p:?}");
            let student = access(Role::Student, OTHER, true, Some(EnrollmentStatus::Approved));
            assert!(!student.may(p), "{p:?}");
            // The supervisor on her own halaqah acts as its teacher.
            let sup_own = access(Role::Supervisor, OWNER, false, None);
            assert_eq!(
                sup_own.may(p),
                allows(Role::Supervisor, p, &RoleSettings::ALL_ON) && p != Permission::LiveObserve,
                "{p:?}"
            );
        }
    }

    /// On her teacher's halaqah a supervisor sees (phase 4) and organises
    /// (phase 5, `supervisor_manage`): the organising permissions are allowed
    /// with the switch on and `Disabled` with it off; teaching, grading,
    /// attendance and running a session stay `Forbidden` (403: the halaqah is
    /// visible to her); outside her scope everything is `Hidden` (404).
    #[test]
    fn supervisor_on_her_teachers_halaqat() {
        use Permission::*;
        let manage = [
            RoomCreate,
            RoomEdit,
            RoomMakePublic,
            RoomArchive,
            EnrollmentsManage,
            EnrollDirect,
            EnrollmentMove,
            Invite,
            SessionsManage,
            SupervisionManage,
            // AF-024.
            SeriesManage,
            SeriesAddForTeacher,
            SeriesCapacityEdit,
            SessionTitles,
            SeriesPlaceChange,
            // Fix pass 2 (finding 4): deciding change requests.
            ChangeRequestDecide,
        ];
        let sup = actor(Role::Supervisor);
        let mut off_settings = RoleSettings::ALL_ON;
        off_settings.supervisor_manage = false;
        let sup_off = Actor { settings: off_settings, ..sup };
        // The teacher switches never bind her there.
        let mut teacher_off = RoleSettings::ALL_ON;
        teacher_off.teacher_create_rooms = false;
        teacher_off.teacher_public_rooms = false;
        teacher_off.teacher_invite_students = false;
        teacher_off.teacher_manage_enrollments = false;
        teacher_off.teacher_manage_sessions = false;
        teacher_off.teacher_archive_rooms = false;
        teacher_off.teacher_change_place = false;
        let sup_teacher_off = Actor { settings: teacher_off, ..sup };
        let theirs = RoomAccess::new(sup, OTHER, false, true, None, true);
        let theirs_off = RoomAccess::new(sup_off, OTHER, false, true, None, true);
        let theirs_t_off = RoomAccess::new(sup_teacher_off, OTHER, false, true, None, true);
        let outside = RoomAccess::new(sup, OTHER, true, true, None, false);
        for p in Permission::ALL {
            let (on, off) = if p == EnrollmentsView
                || p == LiveObserve
                || p == CertificatesIssue
                || p == CertificatesRelease
            {
                (Ok(()), Ok(()))
            } else if p == AttendanceSupervise {
                // AF-024 phase D: not behind `supervisor_manage`.
                (Ok(()), Ok(()))
            } else if manage.contains(&p) {
                (Ok(()), Err(Denial::Disabled))
            } else {
                (Err(Denial::Forbidden), Err(Denial::Forbidden))
            };
            assert_eq!(theirs.check(p), on, "{p:?}");
            assert_eq!(theirs_t_off.check(p), on, "teacher switches off: {p:?}");
            assert_eq!(theirs_off.check(p), off, "supervisor_manage off: {p:?}");
            assert_eq!(outside.check(p), Err(Denial::Hidden), "{p:?}");
        }
        // AF-047: her own certificate switch binds her on her teachers'
        // halaqat (and on her own); the teacher's never does.
        let mut cert_off = RoleSettings::ALL_ON;
        cert_off.supervisor_issue_certificates = false;
        let sup_cert_off = Actor { settings: cert_off, ..sup };
        let theirs_cert_off = RoomAccess::new(sup_cert_off, OTHER, false, true, None, true);
        let own_cert_off = RoomAccess::new(sup_cert_off, sup.id, false, true, None, false);
        for p in [CertificatesIssue, CertificatesRelease] {
            assert_eq!(theirs_cert_off.check(p), Err(Denial::Disabled), "{p:?}");
            assert_eq!(own_cert_off.check(p), Err(Denial::Disabled), "own: {p:?}");
        }
        let mut teacher_cert_off = RoleSettings::ALL_ON;
        teacher_cert_off.teacher_issue_certificates = false;
        let sup_t_cert_off = Actor { settings: teacher_cert_off, ..sup };
        let own_t_cert_off = RoomAccess::new(sup_t_cert_off, sup.id, false, true, None, false);
        assert_eq!(own_t_cert_off.check(CertificatesIssue), Ok(()));
        assert_eq!(own_t_cert_off.check(CertificatesRelease), Ok(()));
        assert_eq!(
            theirs.capabilities(),
            vec![
                "room_edit",
                "room_make_public",
                "room_archive",
                "enrollments_view",
                "enrollments_manage",
                "enroll_direct",
                "enrollment_move",
                "invite",
                "sessions_manage",
                "live_observe",
            ]
        );
        assert_eq!(theirs_off.capabilities(), vec!["enrollments_view", "live_observe"]);
        assert!(outside.capabilities().is_empty());
        assert!(theirs.is_member());
        assert!(!outside.is_member());
        assert_eq!(theirs.require_member(), Ok(()));
        assert_eq!(outside.require_member(), Err(StatusCode::NOT_FOUND));
        assert!(theirs.sees_share_token(), "she invites (phase 5)");
        assert!(!theirs_off.sees_share_token(), "not with the switch off");
        assert_eq!(theirs.live_ws_role(sup), Some(LiveRole::Observer));
        assert_eq!(theirs.live_media_role(sup), Some(LiveRole::Observer));
        assert_eq!(theirs_off.live_ws_role(sup_off), Some(LiveRole::Observer), "listening is not behind the switch");
        assert_eq!(outside.live_ws_role(sup), None);
        assert_eq!(outside.live_media_role(sup), None);
        assert_eq!(theirs.refusal(), StatusCode::FORBIDDEN);
        assert_eq!(outside.refusal(), StatusCode::NOT_FOUND);
        // A teacher keeps her 403 outside.
        let t = access(Role::Teacher, OTHER, false, None);
        assert_eq!(t.check(Permission::RoomEdit), Err(Denial::Forbidden));
        assert_eq!(t.require_member(), Err(StatusCode::FORBIDDEN));
        // Her own halaqah: teacher in the live session, token for inviting.
        let own = access(Role::Supervisor, OWNER, false, None);
        assert_eq!(own.live_ws_role(sup), Some(LiveRole::Teacher));
        assert!(own.sees_share_token());
        // AF-024 phase D (D34): attendance of her teachers' حلقات follows
        // `supervisor_edit_attendance`; on her own she uses `AttendanceEdit`.
        let mut att_off = RoleSettings::ALL_ON;
        att_off.supervisor_edit_attendance = false;
        let sup_att_off = Actor { settings: att_off, ..sup };
        let theirs_att_off = RoomAccess::new(sup_att_off, OTHER, false, true, None, true);
        assert_eq!(theirs_att_off.check(AttendanceSupervise), Err(Denial::Disabled));
        assert_eq!(theirs_att_off.check(AttendanceEdit), Err(Denial::Forbidden));
        assert_eq!(own.check(AttendanceEdit), Ok(()));
        assert_eq!(own.check(AttendanceSupervise), Ok(()), "the admin's right on her own: harmless, she owns it");
    }

    /// A switch refuses the halaqah's own teacher with `Disabled`; anyone
    /// else keeps `Forbidden`; the token follows `teacher_invite_students`.
    #[test]
    fn switch_refusals_only_for_the_owner() {
        let mut off = RoleSettings::ALL_ON;
        off.teacher_invite_students = false;
        let t = Actor { settings: off, ..actor(Role::Teacher) };
        let rel = |teacher| relation_of(t, teacher, false, false, None);
        assert_eq!(rel(OWNER).check(t, Permission::Invite), Err(Denial::Disabled));
        assert_eq!(rel(OTHER).check(t, Permission::Invite), Err(Denial::Forbidden));
        assert_eq!(rel(OWNER).check(t, Permission::RoomEdit), Ok(()));
        let own = RoomAccess::new(t, OWNER, false, true, None, false);
        assert_eq!(own.check(Permission::Invite), Err(Denial::Disabled));
        assert!(!own.sees_share_token());
        let on = access(Role::Teacher, OWNER, false, None);
        assert!(on.sees_share_token());
        let a = Actor { settings: off, ..actor(Role::Admin) };
        assert_eq!(relation_of(a, OTHER, false, false, None).check(a, Permission::Invite), Ok(()));
        assert!(RoomAccess::new(a, OTHER, false, true, None, false).sees_share_token());
        // The teacher switches bind a supervisor on her own halaqah.
        let s = Actor { settings: off, ..actor(Role::Supervisor) };
        assert_eq!(relation_of(s, OWNER, false, false, None).check(s, Permission::Invite), Err(Denial::Disabled));
    }

    #[test]
    fn live_roles() {
        use EnrollmentStatus::*;
        let ws = |role, teacher, own| access(role, teacher, false, own).live_ws_role(actor(role));
        let media = |role, teacher, own| access(role, teacher, false, own).live_media_role(actor(role));
        assert_eq!(ws(Role::Admin, OTHER, None), Some(LiveRole::Observer));
        assert_eq!(ws(Role::Admin, OWNER, None), Some(LiveRole::Teacher));
        assert_eq!(ws(Role::Teacher, OWNER, None), Some(LiveRole::Teacher));
        assert_eq!(ws(Role::Teacher, OTHER, Some(Approved)), None);
        assert_eq!(
            ws(Role::Student, OTHER, Some(Approved)),
            Some(LiveRole::Student)
        );
        assert_eq!(ws(Role::Student, OTHER, Some(Pending)), None);
        assert_eq!(ws(Role::Supervisor, OWNER, None), Some(LiveRole::Teacher));
        assert_eq!(ws(Role::Supervisor, OTHER, None), None, "not her teacher");
        // Her teacher's session (phase 5): she listens.
        let sup = actor(Role::Supervisor);
        let theirs = RoomAccess::new(sup, OTHER, false, true, None, true);
        assert_eq!(theirs.live_ws_role(sup), Some(LiveRole::Observer));
        assert_eq!(theirs.live_media_role(sup), Some(LiveRole::Observer));
        // AF-065 phase 1: the halaqah's own teacher teaches in the media
        // room too, the admin included (her own instant halaqah).
        assert_eq!(media(Role::Admin, OWNER, None), Some(LiveRole::Teacher));
        assert_eq!(media(Role::Admin, OTHER, None), Some(LiveRole::Observer));
        assert_eq!(media(Role::Teacher, OWNER, None), Some(LiveRole::Teacher));
        assert_eq!(
            media(Role::Teacher, OTHER, Some(Approved)),
            Some(LiveRole::Student)
        );
        assert_eq!(
            media(Role::Student, OTHER, Some(Approved)),
            Some(LiveRole::Student)
        );
        assert_eq!(media(Role::Student, OTHER, Some(Rejected)), None);
        assert_eq!(media(Role::Supervisor, OWNER, None), Some(LiveRole::Teacher));
        assert_eq!(media(Role::Supervisor, OTHER, None), None, "not her teacher");
    }

    #[test]
    fn scope_sql_shapes() {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("SELECT 1 FROM rooms r WHERE 1=1");
        push_room_scope(&mut qb, actor(Role::Admin), "r");
        assert_eq!(qb.sql(), "SELECT 1 FROM rooms r WHERE 1=1");
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("");
        push_room_scope(&mut qb, actor(Role::Teacher), "r");
        assert_eq!(qb.sql(), " AND r.teacher_id = $1");
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("");
        push_record_scope(&mut qb, actor(Role::Teacher), "rec");
        assert_eq!(
            qb.sql(),
            " AND (rec.room_id IN (SELECT id FROM rooms WHERE teacher_id = $1) OR (rec.room_id IS NULL AND rec.teacher_id = $2))"
        );
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("");
        push_record_scope(&mut qb, actor(Role::Admin), "rec");
        assert_eq!(qb.sql(), "");
        assert_eq!(record_scope_param(actor(Role::Student)), None);
        assert_eq!(record_scope_param(actor(Role::Supervisor)), Some(OWNER));
        // The supervisor: the 6.3 fragment.
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("");
        push_room_scope(&mut qb, actor(Role::Supervisor), "r");
        assert_eq!(
            qb.sql(),
            " AND (r.teacher_id = $1 OR EXISTS (SELECT 1 FROM teacher_supervision ts \
             WHERE ts.teacher_id = r.teacher_id AND ts.supervisor_id = $2))"
        );
        assert_eq!(
            supervisor_scope_sql("r.teacher_id", "$2"),
            "(r.teacher_id = $2 OR EXISTS (SELECT 1 FROM teacher_supervision ts \
             WHERE ts.teacher_id = r.teacher_id AND ts.supervisor_id = $2))"
        );
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("");
        push_graded_scope(&mut qb, actor(Role::Supervisor), "rec");
        assert!(qb.sql().starts_with(" AND (rec.room_id IN (SELECT sr.id FROM rooms sr WHERE (sr.teacher_id = $1"));
        assert!(qb.sql().contains("OR (rec.room_id IS NULL AND (rec.teacher_id = $3"));
        // Plain SQL for the teacher is unchanged.
        assert_eq!(
            record_scope_sql(actor(Role::Teacher), "", "$2"),
            "($2::uuid IS NULL OR room_id IN (SELECT id FROM rooms WHERE teacher_id = $2) \
             OR (room_id IS NULL AND teacher_id = $2))"
        );
        let sql = record_scope_sql(actor(Role::Supervisor), "recitations.", "$2");
        assert!(sql.contains("ts.teacher_id = recitations.teacher_id"), "{sql}");
        assert!(students_in_scope_sql("u.id", "$1").contains("ts.supervisor_id = $1"));
    }

    /// An unqualified `teacher_id` would bind to `ts.teacher_id` inside the
    /// EXISTS and let a supervisor see every record.
    #[test]
    #[should_panic(expected = "unqualified teacher column")]
    fn supervisor_scope_needs_a_qualified_column() {
        let _ = record_scope_sql(actor(Role::Supervisor), "", "$2");
    }
}
