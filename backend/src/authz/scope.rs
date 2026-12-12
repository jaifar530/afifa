// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019: scope. What the actor is to one halaqah or one student, and the SQL
//! that limits list queries to what she may see.
//!
//! RULE: no `_ =>` arm on `Role` here either (see `authz/mod.rs`).
//!
//! "Students of a teacher" exists once, as [`students_of_teachers_sql`]:
//! approved enrolments in halaqat of those teachers. Groups of students (later)
//! change that function and [`push_room_scope`], nothing else.

use axum::http::StatusCode;
use sqlx::{PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use super::{allows, check, check_role, Actor, Denial, Permission, Role, RoleSettings};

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
    /// A teacher's own halaqah (`rooms.teacher_id`).
    Owner,
    /// A student with an enrolment row in it.
    Student(EnrollmentStatus),
    /// A student without an enrolment, in a public halaqah.
    PublicVisitor,
    /// Nothing: another teacher's halaqah, or a private one the student is not in.
    None,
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
    /// Listens only (today the admin): no seat, no controls, no hand.
    Observer,
    /// An approved student.
    Student,
}

impl RoomAccess {
    /// The pure half of [`room_relation`], for handlers that already read the
    /// halaqah's row.
    pub fn new(
        actor: Actor,
        teacher_id: Uuid,
        is_public: bool,
        is_active: bool,
        own_enrollment: Option<EnrollmentStatus>,
    ) -> RoomAccess {
        let relation = match actor.role {
            Role::Admin => RoomRelation::Admin,
            Role::Teacher => {
                if actor.id == teacher_id {
                    RoomRelation::Owner
                } else {
                    RoomRelation::None
                }
            }
            Role::Student => match own_enrollment {
                Some(status) => RoomRelation::Student(status),
                None if is_public => RoomRelation::PublicVisitor,
                None => RoomRelation::None,
            },
        };
        RoomAccess {
            relation,
            role: actor.role,
            teacher_id,
            is_public,
            is_active,
            own_enrollment,
            settings: actor.settings,
        }
    }

    /// May the actor do `p` on this halaqah? The role must allow it, and she
    /// must be the admin or the halaqah's teacher.
    pub fn may(&self, p: Permission) -> bool {
        self.check(p).is_ok()
    }

    /// [`Self::may`] with the reason: [`Denial::Forbidden`] when she is not
    /// the admin or the halaqah's teacher (whatever the switches), else what
    /// [`check`] says for the role and the switches.
    pub fn check(&self, p: Permission) -> Result<(), Denial> {
        if !matches!(self.relation, RoomRelation::Admin | RoomRelation::Owner) {
            return Err(Denial::Forbidden);
        }
        check_role(self.role, p, &self.settings)
    }

    /// Sees the halaqah's sessions, schedules and drawings: the admin, the
    /// teacher, an approved student.
    pub fn is_member(&self) -> bool {
        matches!(
            self.relation,
            RoomRelation::Admin
                | RoomRelation::Owner
                | RoomRelation::Student(EnrollmentStatus::Approved)
        )
    }

    /// `GET /api/rooms/{id}`: another teacher's halaqah is 404 (phase 0, S2);
    /// a student needs an active halaqah that is public or where she has a
    /// pending or approved enrolment (403 otherwise).
    pub fn check_view(&self) -> Result<(), StatusCode> {
        match self.relation {
            RoomRelation::Admin | RoomRelation::Owner => Ok(()),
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
                Role::Teacher | Role::Admin => Err(StatusCode::NOT_FOUND),
            },
        }
    }

    /// The invitation token goes to those who may invite with it (not to a
    /// teacher whose `teacher_invite_students` switch is off) and to approved
    /// students (it is also the live room code).
    pub fn sees_share_token(&self) -> bool {
        match self.relation {
            RoomRelation::Admin | RoomRelation::Owner => self.may(Permission::Invite),
            RoomRelation::Student(status) => status == EnrollmentStatus::Approved,
            RoomRelation::PublicVisitor | RoomRelation::None => false,
        }
    }

    /// Joining the live-session WebSocket: the admin observes (unless the
    /// halaqah is her own), the halaqah's teacher teaches, an approved student
    /// is a student. `None` answers 403.
    pub fn live_ws_role(&self, actor: Actor) -> Option<LiveRole> {
        let s = actor.settings;
        if allows(actor.role, Permission::LiveObserve, &s) && actor.id != self.teacher_id {
            Some(LiveRole::Observer)
        } else if actor.id == self.teacher_id {
            Some(LiveRole::Teacher)
        } else if self.own_enrollment == Some(EnrollmentStatus::Approved)
            && allows(actor.role, Permission::RoomJoin, &s)
        {
            Some(LiveRole::Student)
        } else {
            None
        }
    }

    /// LiveKit media grants and the Meet join, as before phase 1: the admin
    /// always listens (also in her own instant halaqah), the halaqah's teacher
    /// teaches, and any account with an approved enrolment gets the student
    /// grant. Differs from [`Self::live_ws_role`] only in cases the API no
    /// longer creates (an admin's own halaqah; a teacher with an enrolment).
    pub fn live_media_role(&self, actor: Actor) -> Option<LiveRole> {
        if allows(actor.role, Permission::LiveObserve, &actor.settings) {
            Some(LiveRole::Observer)
        } else if actor.id == self.teacher_id {
            Some(LiveRole::Teacher)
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
    let row: Option<(Uuid, bool, bool, Option<String>)> = sqlx::query_as(
        "SELECT r.teacher_id, r.is_public, r.is_active, \
         (SELECT e.status FROM enrollments e WHERE e.room_id = r.id AND e.student_id = $2 LIMIT 1) \
         FROM rooms r WHERE r.id = $1",
    )
    .bind(room_id)
    .bind(actor.id)
    .fetch_optional(db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(row.map(|(teacher_id, is_public, is_active, status)| {
        let own = status.as_deref().and_then(EnrollmentStatus::parse);
        RoomAccess::new(actor, teacher_id, is_public, is_active, own)
    }))
}

/// `404` when the halaqah does not exist, `403` unless the actor
/// [`RoomAccess::may`] do `p` on it.
pub async fn require_room(
    db: &PgPool,
    actor: Actor,
    room_id: Uuid,
    p: Permission,
) -> Result<RoomAccess, StatusCode> {
    let access = room_relation(db, actor, room_id)
        .await?
        .ok_or(StatusCode::NOT_FOUND)?;
    if access.may(p) {
        Ok(access)
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

/// [`RoomAccess::may`] for a handler that already read the halaqah's
/// teacher (inside its own transaction or query).
pub fn may_manage_room(actor: Actor, p: Permission, room_teacher_id: Uuid) -> bool {
    check_room(actor, p, room_teacher_id).is_ok()
}

/// [`may_manage_room`] with the reason: [`Denial::Forbidden`] unless she is
/// the admin or the halaqah's teacher (the switches are not revealed to
/// anyone else), then [`check`]: [`Denial::Disabled`] when only a switch
/// refuses.
pub fn check_room(actor: Actor, p: Permission, room_teacher_id: Uuid) -> Result<(), Denial> {
    let related = match actor.role {
        Role::Admin => true,
        Role::Teacher => actor.id == room_teacher_id,
        Role::Student => false,
    };
    if !related {
        return Err(Denial::Forbidden);
    }
    check(actor, p)
}

/// [`RoomAccess::is_member`] by id. A halaqah that does not exist: the admin
/// passes (her list is simply empty), everyone else does not; as before.
pub async fn is_room_member(db: &PgPool, actor: Actor, room_id: Uuid) -> Result<bool, StatusCode> {
    Ok(match room_relation(db, actor, room_id).await? {
        Some(access) => access.is_member(),
        None => match actor.role {
            Role::Admin => true,
            Role::Teacher | Role::Student => false,
        },
    })
}

/// Limits a query on halaqat (alias `room_alias`, or a table joined to it) to
/// those the actor belongs to: all for the admin, her own for a teacher, the
/// approved ones for a student. Sessions and their figures use it.
pub fn push_room_scope(qb: &mut QueryBuilder<'_, Postgres>, actor: Actor, room_alias: &str) {
    match actor.role {
        Role::Admin => {}
        Role::Teacher => {
            qb.push(format!(" AND {room_alias}.teacher_id = "));
            qb.push_bind(actor.id);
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
        Role::Admin => {}
        Role::Teacher => {
            qb.push(format!(" AND {room_alias}.teacher_id = "));
            qb.push_bind(actor.id);
        }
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
/// admin, the records she graded for a teacher, her own for a student.
/// Narrower than [`push_record_scope`] for a teacher, as before phase 1.
pub fn push_graded_scope(qb: &mut QueryBuilder<'_, Postgres>, actor: Actor, rec_alias: &str) {
    match actor.role {
        Role::Admin => {}
        Role::Teacher => {
            qb.push(format!(" AND {rec_alias}.teacher_id = "));
            qb.push_bind(actor.id);
        }
        Role::Student => {
            qb.push(format!(" AND {rec_alias}.student_id = "));
            qb.push_bind(actor.id);
        }
    }
}

/// A student's records seen by someone allowed to see that student (phase 0,
/// S4): a teacher sees the records of her own halaqat and the records without
/// a halaqah that she graded, never those of another teacher's halaqah.
pub fn push_record_scope(qb: &mut QueryBuilder<'_, Postgres>, actor: Actor, rec_alias: &str) {
    match record_scope_teacher(actor) {
        None => {}
        Some(teacher) => {
            qb.push(format!(
                " AND ({rec_alias}.room_id IN (SELECT id FROM rooms WHERE teacher_id = "
            ));
            qb.push_bind(teacher);
            qb.push(format!(
                ") OR ({rec_alias}.room_id IS NULL AND {rec_alias}.teacher_id = "
            ));
            qb.push_bind(teacher);
            qb.push("))");
        }
    }
}

/// One record as the feeds see it ([`push_graded_scope`]): the admin, the
/// teacher who graded it, the student it belongs to.
pub fn sees_graded_record(actor: Actor, student_id: Option<Uuid>, grader_id: Option<Uuid>) -> bool {
    match actor.role {
        Role::Admin => true,
        Role::Teacher => grader_id == Some(actor.id),
        Role::Student => student_id == Some(actor.id),
    }
}

/// Edit or delete a record, step its plan, delete its annotations: the admin,
/// or the teacher who graded it.
pub fn may_write_record(actor: Actor, grader_id: Option<Uuid>) -> bool {
    allows(actor.role, Permission::RecordsWrite, &actor.settings) && match actor.role {
        Role::Admin => true,
        Role::Teacher => grader_id == Some(actor.id),
        Role::Student => false,
    }
}

/// The teacher whose halaqat bound [`push_record_scope`], or None when
/// nothing is narrowed (the admin; the student herself, already checked by
/// [`student_relation`]). Bind it where [`record_scope_sql`] is used.
pub fn record_scope_teacher(actor: Actor) -> Option<Uuid> {
    match actor.role {
        Role::Teacher => Some(actor.id),
        Role::Admin | Role::Student => None,
    }
}

/// [`push_record_scope`] for plain SQL: `param` is the placeholder bound to
/// [`record_scope_teacher`] (NULL: no narrowing), `prefix` the table alias
/// with its dot, or "".
pub fn record_scope_sql(prefix: &str, param: &str) -> String {
    format!(
        "({param}::uuid IS NULL OR {prefix}room_id IN (SELECT id FROM rooms WHERE teacher_id = {param}) \
         OR ({prefix}room_id IS NULL AND {prefix}teacher_id = {param}))"
    )
}

/// "Student `student_col` is a student of a teacher in `teachers`": an
/// approved enrolment in one of their halaqat. `teachers` is an SQL list
/// (a placeholder, or a subquery returning teacher ids).
pub fn students_of_teachers_sql(student_col: &str, teachers: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
         WHERE e.student_id = {student_col} AND e.status = 'approved' AND r.teacher_id IN ({teachers}))"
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
    None,
}

impl StudentRelation {
    /// May see the student's records and progress (narrowed by
    /// [`push_record_scope`]).
    pub fn sees_records(self) -> bool {
        match self {
            StudentRelation::Admin | StudentRelation::Myself | StudentRelation::HerTeacher => true,
            StudentRelation::None => false,
        }
    }
}

pub async fn student_relation(
    db: &PgPool,
    actor: Actor,
    student_id: Uuid,
) -> Result<StudentRelation, StatusCode> {
    match actor.role {
        Role::Admin => Ok(StudentRelation::Admin),
        Role::Student => Ok(if actor.id == student_id {
            StudentRelation::Myself
        } else {
            StudentRelation::None
        }),
        Role::Teacher => {
            let ok: bool =
                sqlx::query_scalar(&format!("SELECT {}", students_of_teachers_sql("$1", "$2")))
                    .bind(student_id)
                    .bind(actor.id)
                    .fetch_one(db)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            Ok(if ok {
                StudentRelation::HerTeacher
            } else {
                StudentRelation::None
            })
        }
    }
}

/// May the actor record a recitation for this student (phase 0, S3)? The
/// admin anywhere; a teacher in her own halaqah for a student approved in it,
/// or without a halaqah for one of her own students.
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
        Role::Admin => Ok(true),
        Role::Student => Ok(false),
        Role::Teacher => {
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

    #[test]
    fn relation_by_role() {
        let a = RoomAccess::new(actor(Role::Admin), OTHER, false, true, None);
        assert_eq!(a.relation, RoomRelation::Admin);
        let t = RoomAccess::new(actor(Role::Teacher), OWNER, false, true, None);
        assert_eq!(t.relation, RoomRelation::Owner);
        let t = RoomAccess::new(
            actor(Role::Teacher),
            OTHER,
            true,
            true,
            Some(EnrollmentStatus::Approved),
        );
        assert_eq!(
            t.relation,
            RoomRelation::None,
            "a teacher is never a student of a halaqah"
        );
        let s = RoomAccess::new(
            actor(Role::Student),
            OTHER,
            false,
            true,
            Some(EnrollmentStatus::Pending),
        );
        assert_eq!(s.relation, RoomRelation::Student(EnrollmentStatus::Pending));
        let s = RoomAccess::new(actor(Role::Student), OTHER, true, true, None);
        assert_eq!(s.relation, RoomRelation::PublicVisitor);
        let s = RoomAccess::new(actor(Role::Student), OTHER, false, true, None);
        assert_eq!(s.relation, RoomRelation::None);
    }

    /// `ScopeAll` (what the website sees) is exactly the `Admin` relation.
    #[test]
    fn scope_all_is_the_admin_relation() {
        for role in Role::ALL {
            let access = RoomAccess::new(actor(role), OTHER, false, true, None);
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
            RoomAccess::new(actor(role), teacher, public, active, own).check_view()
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
    }

    #[test]
    fn manage_needs_role_and_relation() {
        for p in Permission::ALL {
            let admin = RoomAccess::new(actor(Role::Admin), OTHER, false, true, None);
            assert_eq!(
                admin.may(p),
                allows(Role::Admin, p, &RoleSettings::default()),
                "{p:?}"
            );
            let own = RoomAccess::new(actor(Role::Teacher), OWNER, false, true, None);
            assert_eq!(
                own.may(p),
                allows(Role::Teacher, p, &RoleSettings::default()),
                "{p:?}"
            );
            let other = RoomAccess::new(actor(Role::Teacher), OTHER, false, true, None);
            assert!(!other.may(p), "{p:?}");
            let student = RoomAccess::new(
                actor(Role::Student),
                OTHER,
                true,
                true,
                Some(EnrollmentStatus::Approved),
            );
            assert!(!student.may(p), "{p:?}");
            assert_eq!(
                may_manage_room(actor(Role::Teacher), p, OWNER),
                own.may(p),
                "{p:?}"
            );
            assert!(!may_manage_room(actor(Role::Teacher), p, OTHER), "{p:?}");
            assert!(!may_manage_room(actor(Role::Student), p, OWNER), "{p:?}");
        }
    }

    /// A switch refuses the halaqah's own teacher with `Disabled`; anyone
    /// else keeps `Forbidden`; the token follows `teacher_invite_students`.
    #[test]
    fn switch_refusals_only_for_the_owner() {
        let mut off = RoleSettings::ALL_ON;
        off.teacher_invite_students = false;
        let t = Actor { settings: off, ..actor(Role::Teacher) };
        assert_eq!(check_room(t, Permission::Invite, OWNER), Err(Denial::Disabled));
        assert_eq!(check_room(t, Permission::Invite, OTHER), Err(Denial::Forbidden));
        assert_eq!(check_room(t, Permission::RoomEdit, OWNER), Ok(()));
        assert!(!may_manage_room(t, Permission::Invite, OWNER));
        let own = RoomAccess::new(t, OWNER, false, true, None);
        assert_eq!(own.check(Permission::Invite), Err(Denial::Disabled));
        assert!(!own.sees_share_token());
        let on = RoomAccess::new(actor(Role::Teacher), OWNER, false, true, None);
        assert!(on.sees_share_token());
        let a = Actor { settings: off, ..actor(Role::Admin) };
        assert_eq!(check_room(a, Permission::Invite, OTHER), Ok(()));
        assert!(RoomAccess::new(a, OTHER, false, true, None).sees_share_token());
    }

    #[test]
    fn live_roles() {
        use EnrollmentStatus::*;
        let ws = |role, teacher, own| {
            RoomAccess::new(actor(role), teacher, false, true, own).live_ws_role(actor(role))
        };
        let media = |role, teacher, own| {
            RoomAccess::new(actor(role), teacher, false, true, own).live_media_role(actor(role))
        };
        assert_eq!(ws(Role::Admin, OTHER, None), Some(LiveRole::Observer));
        assert_eq!(ws(Role::Admin, OWNER, None), Some(LiveRole::Teacher));
        assert_eq!(ws(Role::Teacher, OWNER, None), Some(LiveRole::Teacher));
        assert_eq!(ws(Role::Teacher, OTHER, Some(Approved)), None);
        assert_eq!(
            ws(Role::Student, OTHER, Some(Approved)),
            Some(LiveRole::Student)
        );
        assert_eq!(ws(Role::Student, OTHER, Some(Pending)), None);
        assert_eq!(media(Role::Admin, OWNER, None), Some(LiveRole::Observer));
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
        assert_eq!(record_scope_teacher(actor(Role::Student)), None);
    }
}
