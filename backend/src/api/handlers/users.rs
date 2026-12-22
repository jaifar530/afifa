// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use crate::api::demographics::{validate_demographics, DemographicsInput};
use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::types::{Paginated, UserAdminDetail, UserPublic, UserStatsResponse};
use crate::api::user_response::load_user_admin_detail;
use crate::api::coded_error::CodedError;
use crate::api::AppState;
use crate::audit;
use crate::auth::password;
use crate::api::handlers::auth::StatusError;
use crate::api::handlers::supervision;
use crate::authz::{self, Permission, Role};
use crate::display_name::validate_display_name;
use crate::name_parts::{validate_parts, NamePartsInput};
use crate::api::user_response::save_name_parts;
use crate::notifications::{enqueue, render, TemplateVars};

#[derive(Deserialize)]
pub struct ListUsersQuery {
    pub role: Option<String>,
    pub search: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    /// Whitelisted: name | email | role | gender | country_code | created_at
    pub sort: Option<String>,
    /// asc | desc (default depends on sort; created_at defaults to desc)
    pub order: Option<String>,
}

fn push_user_filters<'a>(qb: &mut QueryBuilder<'a, Postgres>, params: &'a ListUsersQuery) {
    if let Some(role) = params.role.as_deref().and_then(|r| Role::parse(r.trim())) {
        qb.push(" AND role::text = ");
        qb.push_bind(role.key());
    }

    if let Some(s) = &params.search {
        let t = s.trim();
        if !t.is_empty() {
            let pattern = format!("%{}%", t);
            qb.push(" AND (name ILIKE ");
            qb.push_bind(pattern.clone());
            qb.push(" OR email ILIKE ");
            qb.push_bind(pattern.clone());
            // AF-017: the four name parts, also as one full name.
            qb.push(" OR ");
            qb.push(crate::name_parts::sql_full_name(""));
            qb.push(" ILIKE ");
            qb.push_bind(pattern);
            qb.push(")");
        }
    }
}

/// Columns of [`UserPublic`], with the AF-017 name parts and `full_name`.
pub(crate) fn user_public_columns() -> String {
    format!(
        "id, name, email, role::text AS role, created_at, gender, country_code, \
         first_name, second_name, third_name, tribe_name, {} AS full_name, \
         (last_seen_at IS NULL) AS never_signed_in, \
         {teaches} AS teaches, {supervises} AS supervises",
        crate::name_parts::sql_full_name(""),
        teaches = authz::TEACHES_SQL,
        supervises = authz::SUPERVISES_SQL,
    )
}

/// Safe ORDER BY clause from whitelist (never interpolate raw user input into identifiers).
fn users_order_by(sort: Option<&str>, order: Option<&str>) -> &'static str {
    let col = match sort.map(str::trim).unwrap_or("created_at") {
        "name" => "name",
        "email" => "email",
        "role" => "role",
        "gender" => "gender",
        "country_code" => "country_code",
        _ => "created_at",
    };
    let default_desc = col == "created_at";
    let desc = match order.map(|o| o.trim().to_ascii_lowercase()).as_deref() {
        Some("asc") => false,
        Some("desc") => true,
        _ => default_desc,
    };
    match (col, desc) {
        ("name", false) => " ORDER BY name ASC NULLS LAST, id ASC",
        ("name", true) => " ORDER BY name DESC NULLS LAST, id DESC",
        ("email", false) => " ORDER BY email ASC NULLS LAST, id ASC",
        ("email", true) => " ORDER BY email DESC NULLS LAST, id DESC",
        ("role", false) => " ORDER BY role ASC, id ASC",
        ("role", true) => " ORDER BY role DESC, id DESC",
        ("gender", false) => " ORDER BY gender ASC NULLS LAST, id ASC",
        ("gender", true) => " ORDER BY gender DESC NULLS LAST, id DESC",
        ("country_code", false) => " ORDER BY country_code ASC NULLS LAST, id ASC",
        ("country_code", true) => " ORDER BY country_code DESC NULLS LAST, id DESC",
        ("created_at", false) => " ORDER BY created_at ASC, id ASC",
        _ => " ORDER BY created_at DESC, id DESC",
    }
}

#[derive(Deserialize)]
pub struct CreateUserRequest {
    pub name: String,
    pub email: String,
    /// AF-019: optional. Teachers and students sign in with Google; an
    /// account made by the admin without a password is linked by the first
    /// Google sign-in with the same (Google-verified) e-mail.
    #[serde(default)]
    pub password: Option<String>,
    pub role: String,
    #[serde(default)]
    pub gender: Option<String>,
    #[serde(default)]
    pub birth_year: Option<i16>,
    #[serde(default)]
    pub country_code: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateUserRequest {
    pub name: Option<String>,
    pub email: Option<String>,
    /// AF-019 phase 2: no longer changes the role. The current role is
    /// accepted and ignored (forms send the whole user); another one answers
    /// `400 use_role_endpoint` (`PUT /api/admin/users/{id}/role`).
    pub role: Option<String>,
    #[serde(default)]
    pub gender: Option<String>,
    #[serde(default)]
    pub birth_year: Option<i16>,
    #[serde(default)]
    pub country_code: Option<String>,
    /// AF-017: the four name parts, all required when present. They set the
    /// derived short `name`; a `name` sent with them is ignored.
    #[serde(default)]
    pub name_parts: Option<NamePartsInput>,
}

/// `PUT /api/admin/users/{id}/role` (AF-019 phase 2; supervisors phase 4).
#[derive(Deserialize)]
pub struct ChangeRoleRequest {
    /// `student`, `teacher` or `supervisor` (`admin` never: `403
    /// admin_role_locked`).
    pub role: String,
    /// When a student with enrolments becomes staff, her pending and
    /// approved enrolments are removed only if this is true (otherwise `409
    /// has_enrollments`). One account has one role.
    #[serde(default)]
    pub drop_enrollments: bool,
    /// One who still has teachers assigned moves to a role that does not
    /// supervise only with this (they move to that مشرفة الأميرات or مشرفة
    /// المنصة) or `unassign` (otherwise `409
    /// supervisor_has_teachers` with `count`).
    #[serde(default)]
    pub reassign_to: Option<Uuid>,
    /// Her teachers are left without a supervisor.
    #[serde(default)]
    pub unassign: bool,
}

/// Users and their e-mails are the admin's (`UsersManage`).
fn require_users_manage(auth: &AuthenticatedUser) -> Result<(), StatusCode> {
    authz::require(auth.actor(), Permission::UsersManage)
}

/// A role named in a request: `400` unless it is one this build knows.
fn parse_role(role: &str) -> Result<Role, StatusCode> {
    Role::parse(role).ok_or(StatusCode::BAD_REQUEST)
}

/// AF-031 (plan 3.3), the rank rule: `403 account_locked` unless the actor
/// may write an account of this role ([`authz::may_manage_account`]): an
/// admin account for nobody, a platform-staff account for the super admin
/// only. A role this build does not know is locked as well. Every endpoint
/// that writes, e-mails or resets another account asks it right after
/// finding the account, before any other check of the request.
pub(crate) fn require_rank(auth: &AuthenticatedUser, target: Option<Role>) -> Result<(), CodedError> {
    if target.is_some_and(|t| authz::may_manage_account(auth.role, t)) {
        Ok(())
    } else {
        Err(CodedError::new(StatusCode::FORBIDDEN, authz::ACCOUNT_LOCKED))
    }
}

/// The role of account `id` (`None` for a value this build does not know);
/// `404` when there is no such account.
pub(crate) async fn account_role<'e, E>(db: E, id: Uuid) -> Result<Option<Role>, CodedError>
where
    E: sqlx::PgExecutor<'e>,
{
    let role: Option<String> = sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await?;
    role.map(|r| Role::parse(&r)).ok_or(CodedError::from(StatusCode::NOT_FOUND))
}

/// AF-031 (B2): inviting, creating or changing a role to or from
/// `platform_staff` needs `staff_manage` (`403 staff_manage_required`).
fn require_staff_manage(auth: &AuthenticatedUser) -> Result<(), CodedError> {
    if auth.can(Permission::StaffManage) {
        Ok(())
    } else {
        Err(CodedError::new(StatusCode::FORBIDDEN, authz::STAFF_MANAGE_REQUIRED))
    }
}

/// AF-031 (plan 3.4): the account has a teaching or learning record, so
/// deleting it (which cascades through the foreign keys to `users` and cannot
/// be undone) needs `users_delete_any`. One `EXISTS` per table that holds
/// such a record about her or done by her: حلقات she teaches, enrolments of
/// any status, recitations (as student or grader), attendance rows (as
/// student or the one who marked them), sheets she confirmed, certificates
/// (received, issued or revoked), supervision rows (either side), seat
/// changes, change requests (asked or decided), drawings on a live board
/// (`session_strokes`, whose key has no `ON DELETE`: deleting her would
/// fail), recordings she started, annotations she resolved. Bookkeeping is
/// left out: sign-in tokens, notifications and their log, preferences,
/// in-app notices, reminder claims, product events, the audit log, Google
/// links and jobs, invitation links, course invitations, university e-mail
/// codes, and who last changed a setting, a place, an institution, a
/// template or a course.
pub(crate) const HISTORY_SQL: &str = "(EXISTS (SELECT 1 FROM rooms WHERE teacher_id = $1) \
     OR EXISTS (SELECT 1 FROM enrollments WHERE student_id = $1) \
     OR EXISTS (SELECT 1 FROM recitations WHERE student_id = $1 OR teacher_id = $1) \
     OR EXISTS (SELECT 1 FROM session_attendance WHERE student_id = $1 OR marked_by = $1) \
     OR EXISTS (SELECT 1 FROM sessions WHERE attendance_confirmed_by = $1) \
     OR EXISTS (SELECT 1 FROM certificates WHERE student_id = $1 OR issued_by = $1 OR revoked_by = $1 OR released_by = $1) \
     OR EXISTS (SELECT 1 FROM teacher_supervision WHERE teacher_id = $1 OR supervisor_id = $1) \
     OR EXISTS (SELECT 1 FROM seat_changes WHERE student_id = $1) \
     OR EXISTS (SELECT 1 FROM session_change_requests WHERE requested_by = $1 OR decided_by = $1) \
     OR EXISTS (SELECT 1 FROM session_strokes WHERE created_by = $1) \
     OR EXISTS (SELECT 1 FROM session_recordings WHERE started_by = $1) \
     OR EXISTS (SELECT 1 FROM error_annotations WHERE resolved_by = $1))";

/// [`HISTORY_SQL`] for one account.
pub(crate) async fn has_history<'e, E>(db: E, id: Uuid) -> Result<bool, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query_scalar(&format!("SELECT {HISTORY_SQL}"))
        .bind(id)
        .fetch_one(db)
        .await
}

pub async fn stats(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<UserStatsResponse>, StatusCode> {
    require_users_manage(&auth)?;

    let total: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM users")
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let students: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM users WHERE role = 'student'::user_role",
    )
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let teachers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM users WHERE role = 'teacher'::user_role",
    )
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let admins: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM users WHERE role = 'admin'::user_role",
    )
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // AF-019 phase 4 (study 6.4): supervisors are their own number.
    let supervisors: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM users WHERE role = 'supervisor'::user_role",
    )
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // AF-031 (B2): platform staff too, next to `admins`.
    let platform_staff: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM users WHERE role = 'platform_staff'::user_role",
    )
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(UserStatsResponse {
        total,
        students,
        teachers,
        supervisors,
        admins,
        platform_staff,
    }))
}

pub async fn list_users(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(params): Query<ListUsersQuery>,
) -> Result<Json<Paginated<UserPublic>>, StatusCode> {
    require_users_manage(&auth)?;

    let limit = params.limit.unwrap_or(50).clamp(1, 100);
    let offset = params.offset.unwrap_or(0).max(0);

    let mut qb_count = QueryBuilder::new("SELECT COUNT(*)::bigint FROM users WHERE 1=1");
    push_user_filters(&mut qb_count, &params);
    let total: i64 = qb_count
        .build_query_scalar()
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut qb = QueryBuilder::new(format!("SELECT {} FROM users WHERE 1=1", user_public_columns()));
    push_user_filters(&mut qb, &params);
    qb.push(users_order_by(params.sort.as_deref(), params.order.as_deref()));
    qb.push(" LIMIT ");
    qb.push_bind(limit);
    qb.push(" OFFSET ");
    qb.push_bind(offset);

    let users = qb
        .build_query_as::<UserPublic>()
        .fetch_all(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(Paginated {
        items: users,
        total,
        limit,
        offset,
    }))
}

pub async fn get_user(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<UserAdminDetail>, StatusCode> {
    require_users_manage(&auth)?;

    load_user_admin_detail(&state.db, id)
        .await
        .map(Json)
        .map_err(|e| match e {
            sqlx::Error::RowNotFound => StatusCode::NOT_FOUND,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        })
}

pub async fn create_user(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<CreateUserRequest>,
) -> Result<Json<UserPublic>, CodedError> {
    require_users_manage(&auth)?;

    let role = parse_role(&req.role)?;
    // Admins are created only with the server commands (AF-012, AF-031).
    // AF-031: a مشرفة المنصة only by whoever manages them (`staff_manage`).
    match role {
        Role::Admin => return Err(StatusCode::FORBIDDEN.into()),
        Role::PlatformStaff => require_staff_manage(&auth)?,
        Role::Supervisor | Role::Teacher | Role::Student => {}
    }
    let email = req.email.trim().to_lowercase();
    if email.is_empty() || req.name.trim().is_empty() {
        return Err(StatusCode::BAD_REQUEST.into());
    }

    let demo = validate_demographics(&DemographicsInput {
        gender: req.gender.clone(),
        birth_year: req.birth_year,
        country_code: req.country_code.clone(),
    })?;

    let hash = match req.password.as_deref().filter(|p| !p.is_empty()) {
        Some(pw) => Some(password::hash_password(pw).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?),
        None => None,
    };
    let id = Uuid::new_v4();

    let mut tx = state.db.begin().await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    sqlx::query(
        "INSERT INTO users (id, name, email, password_hash, role, gender, birth_year, country_code, country) \
         VALUES ($1, $2, $3, $4, $5::user_role, $6, $7, $8, $8)",
    )
    .bind(id)
    .bind(req.name.trim())
    .bind(&email)
    .bind(&hash)
    .bind(role.key())
    .bind(&demo.gender)
    .bind(demo.birth_year)
    .bind(&demo.country_code)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        if let Some(db) = e.as_database_error() {
            if db.code().as_deref() == Some("23505") {
                return StatusCode::CONFLICT;
            }
        }
        tracing::error!(error = ?e, "create_user insert failed");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    // AF-019 phase 2: adding a teacher here is adding staff, as the
    // invitation (`POST /api/admin/staff`) is; it is audited the same way
    // (no e-mail is sent from this form).
    match role {
        Role::Teacher | Role::Supervisor | Role::PlatformStaff => audit::record(
            &mut tx,
            audit::Who::from(&auth),
            audit::Action::StaffInvited,
            audit::Target::user(id, &email),
            serde_json::json!({ "role": role.key(), "email_sent": false }),
            audit::known_ip(ip),
        )
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        Role::Admin | Role::Student => {}
    }
    tx.commit().await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let user = sqlx::query_as::<_, UserPublic>(
        &format!("SELECT {USER_PUBLIC_COLUMNS} FROM users WHERE id = $1", USER_PUBLIC_COLUMNS = user_public_columns()),
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(user))
}

/// The refusals of a role change that depend only on who asks and the two
/// roles, in this order: `own_role`, `admin_role_locked` (to or from
/// `admin`), `staff_manage_required` (to or from `platform_staff`),
/// `account_locked` (the rank rule on the target's current role).
fn role_change_refusal(actor: authz::Actor, from: Role, to: Role, target: Uuid) -> Option<CodedError> {
    if target == actor.id {
        return Some(CodedError::new(StatusCode::FORBIDDEN, "own_role"));
    }
    if from == Role::Admin || to == Role::Admin {
        return Some(CodedError::new(StatusCode::FORBIDDEN, "admin_role_locked"));
    }
    if (from == Role::PlatformStaff || to == Role::PlatformStaff)
        && !authz::allows(actor.role, Permission::StaffManage, &actor.settings)
    {
        return Some(CodedError::new(StatusCode::FORBIDDEN, authz::STAFF_MANAGE_REQUIRED));
    }
    if !authz::may_manage_account(actor.role, from) {
        return Some(CodedError::new(StatusCode::FORBIDDEN, authz::ACCOUNT_LOCKED));
    }
    None
}

/// What an accepted role change does.
#[derive(Debug, PartialEq, Eq)]
enum RoleChangePlan {
    /// The role asked for is the current one: nothing to write.
    Unchanged,
    /// Change it; remove her pending and approved enrolments first if true;
    /// what happens to the teachers of a supervisor who stops being one.
    Change {
        drop_enrollments: bool,
        teachers: TeachersPlan,
    },
}

/// The teachers of one who stops supervising (AF-019 phase 4).
#[derive(Debug, PartialEq, Eq)]
enum TeachersPlan {
    /// She has no teachers, or her new role keeps them.
    Nothing,
    /// Her `count` teachers move to this supervisor.
    Reassign { to: Uuid, count: i64 },
    /// Her `count` teachers are left without a supervisor.
    Unassign { count: i64 },
}

/// AF-019 (S10, phase 2): every guard on a role change, in one place. Only
/// `PUT /api/admin/users/{id}/role` changes roles. Runs inside the change's
/// transaction, with the target's row locked.
///
/// - nobody changes her own role (`403 own_role`);
/// - an admin's role is never changed through the API, and nobody becomes an
///   admin (`403 admin_role_locked`): admins come from and go through the
///   server commands (`create-admin`, AF-031 `promote-admin` and
///   `demote-admin`), so the last admin cannot be demoted by mistake;
/// - AF-031: to or from `platform_staff` only with `staff_manage` (`403
///   staff_manage_required`), and the target's current role must be one the
///   actor may manage (the rank rule, `403 account_locked`);
/// - a teacher (or a supervisor who teaches) who still has halaqat does not
///   become a student (`409 teacher_has_rooms`: the admin moves or removes
///   them first); teacher → supervisor keeps her halaqat;
/// - one who still has teachers assigned to her takes a role that does not
///   supervise ([`authz::is_supervising_role`]) only with `reassign_to`
///   (another مشرفة الأميرات or مشرفة المنصة) or `unassign` (`409
///   supervisor_has_teachers` with `count`; `400 invalid_reassign`). AF-065
///   phase 2: between مشرفة الأميرات and مشرفة المنصة she keeps them unless
///   one of the two options is given;
/// - a student with pending or approved enrolments becomes staff only
///   with `drop_enrollments: true` (`409 has_enrollments`).
#[allow(clippy::too_many_arguments)]
async fn check_role_change(
    conn: &mut sqlx::PgConnection,
    actor: authz::Actor,
    from: Role,
    to: Role,
    target: Uuid,
    drop_enrollments: bool,
    reassign_to: Option<Uuid>,
    unassign: bool,
) -> Result<RoleChangePlan, CodedError> {
    if let Some(refused) = role_change_refusal(actor, from, to, target) {
        return Err(refused);
    }
    if from == to {
        return Ok(RoleChangePlan::Unchanged);
    }
    if authz::is_teaching_role(from) && !authz::is_teaching_role(to) {
        let rooms: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM rooms WHERE teacher_id = $1")
            .bind(target)
            .fetch_one(&mut *conn)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if rooms > 0 {
            return Err(CodedError::new(StatusCode::CONFLICT, "teacher_has_rooms"));
        }
    }
    let mut teachers = TeachersPlan::Nothing;
    let keeps_teachers = authz::is_supervising_role(to) && reassign_to.is_none() && !unassign;
    if authz::is_supervising_role(from) && !keeps_teachers {
        // Her teachers' rows are locked with her own (the target row is
        // already locked by the caller).
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM (SELECT 1 FROM teacher_supervision WHERE supervisor_id = $1 FOR UPDATE) t",
        )
        .bind(target)
        .fetch_one(&mut *conn)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if count > 0 {
            teachers = match (reassign_to, unassign) {
                (Some(to_sup), _) => {
                    let role: Option<String> = sqlx::query_scalar(
                        "SELECT role::text FROM users WHERE id = $1 FOR UPDATE",
                    )
                    .bind(to_sup)
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    let supervises =
                        role.as_deref().and_then(Role::parse).is_some_and(authz::is_supervising_role);
                    if to_sup == target || !supervises {
                        return Err(CodedError::new(StatusCode::BAD_REQUEST, "invalid_reassign"));
                    }
                    TeachersPlan::Reassign { to: to_sup, count }
                }
                (None, true) => TeachersPlan::Unassign { count },
                (None, false) => {
                    return Err(CodedError::new(StatusCode::CONFLICT, "supervisor_has_teachers")
                        .with("count", count));
                }
            };
        }
    }
    let mut dropping = false;
    if from == Role::Student {
        let enrolments: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM enrollments WHERE student_id = $1 AND status IN ('pending', 'approved')",
        )
        .bind(target)
        .fetch_one(&mut *conn)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if enrolments > 0 {
            if !drop_enrollments {
                return Err(CodedError::new(StatusCode::CONFLICT, "has_enrollments"));
            }
            dropping = true;
        }
    }
    Ok(RoleChangePlan::Change {
        drop_enrollments: dropping,
        teachers,
    })
}

/// `PUT /api/admin/users/{id}/role {role, drop_enrollments?}` (AF-019 phase
/// 2, admin only): the one endpoint that changes a role, with the guards of
/// [`check_role_change`] and one `role_changed` audit row per change. The
/// same role again is not a change (`200`, nothing written).
pub async fn change_role(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<Uuid>,
    Json(req): Json<ChangeRoleRequest>,
) -> Result<Json<UserPublic>, CodedError> {
    require_users_manage(&auth)?;
    if id == auth.id {
        return Err(CodedError::new(StatusCode::FORBIDDEN, "own_role"));
    }
    let to = Role::parse(req.role.trim())
        .ok_or(CodedError::new(StatusCode::BAD_REQUEST, "invalid_role"))?;

    let mut tx = state.db.begin().await?;
    let target: Option<(String, String)> =
        sqlx::query_as("SELECT email, role::text FROM users WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let (target_email, current) = target.ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    let from = Role::parse(&current).ok_or(CodedError::server())?;
    let plan = check_role_change(
        &mut tx,
        auth.actor(),
        from,
        to,
        id,
        req.drop_enrollments,
        req.reassign_to,
        req.unassign,
    )
    .await?;
    let changed = matches!(plan, RoleChangePlan::Change { .. });
    if let RoleChangePlan::Change {
        drop_enrollments,
        teachers,
    } = plan
    {
        // AF-019 phase 4: a teacher who becomes anything else leaves her own
        // supervision row (a supervisor is not supervised, a student has no
        // supervisor); one `supervisor_unassigned` row.
        if from == Role::Teacher {
            supervision::remove_teacher(&mut tx, &auth, ip, id, &target_email).await?;
        }
        // A supervisor who stops being one: her teachers move or are left
        // unassigned, one audit row per teacher.
        match teachers {
            TeachersPlan::Nothing => {}
            TeachersPlan::Reassign { to: to_sup, .. } => {
                supervision::move_all(&mut tx, &auth, ip, id, Some(to_sup)).await?;
            }
            TeachersPlan::Unassign { .. } => {
                supervision::move_all(&mut tx, &auth, ip, id, None).await?;
            }
        }
        let mut dropped: u64 = 0;
        if drop_enrollments {
            dropped = sqlx::query(
                "DELETE FROM enrollments WHERE student_id = $1 AND status IN ('pending', 'approved')",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }
        sqlx::query("UPDATE users SET role = $2::user_role WHERE id = $1")
            .bind(id)
            .bind(to.key())
            .execute(&mut *tx)
            .await?;
        let mut details =
            serde_json::json!({ "from": from.key(), "to": to.key(), "dropped_enrollments": dropped });
        match teachers {
            TeachersPlan::Nothing => {}
            TeachersPlan::Reassign { to: to_sup, count } => {
                details["teachers"] = count.into();
                details["reassigned_to"] = to_sup.to_string().into();
            }
            TeachersPlan::Unassign { count } => {
                details["teachers"] = count.into();
                details["unassigned"] = true.into();
            }
        }
        audit::record(
            &mut tx,
            audit::Who::from(&auth),
            audit::Action::RoleChanged,
            audit::Target::user(id, &target_email),
            details,
            audit::known_ip(ip),
        )
        .await?;
    }
    tx.commit().await?;
    // AF-019 phase 4 (T-STALE): REST reads the role on every request; the
    // live sessions she is in are closed, so her next join reads it too.
    // Phase 5: she leaves their LiveKit rooms as well (no listening on an
    // old role), and observers of her sessions are checked again (a teacher
    // who is no longer one is no longer supervised).
    if changed {
        for session_id in state.rooms.disconnect_user(id).await {
            crate::api::ws::signaling::drop_from_media(&state, session_id, id);
        }
        crate::api::ws::signaling::recheck_observers(&state, id).await;
    }

    let user = sqlx::query_as::<_, UserPublic>(&format!(
        "SELECT {} FROM users WHERE id = $1",
        user_public_columns()
    ))
    .bind(id)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(user))
}

pub async fn update_user(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateUserRequest>,
) -> Result<Json<UserPublic>, StatusError> {
    require_users_manage(&auth)?;

    let existing = sqlx::query_as::<_, UserPublic>(
        &format!("SELECT {USER_PUBLIC_COLUMNS} FROM users WHERE id = $1", USER_PUBLIC_COLUMNS = user_public_columns()),
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .ok_or(StatusCode::NOT_FOUND)?;
    // AF-031 (plan 3.3, B6): the rank rule first. An admin account is
    // locked for everyone, also for the admin herself (her own name goes
    // through the profile endpoints): an e-mail change here would unlink a
    // Google account and let a reset link go to the new address. (The
    // answers of this endpoint keep their `{"error"}` shape.)
    if !Role::parse(&existing.role).is_some_and(|target| authz::may_manage_account(auth.role, target)) {
        return Err(StatusError::new(StatusCode::FORBIDDEN, authz::ACCOUNT_LOCKED));
    }

    // Same name rules as sign-up (production checks the name first).
    let checked_name = match req.name.as_deref() {
        Some(n) => Some(
            validate_display_name(n)
                .map_err(|code| StatusError::new(StatusCode::BAD_REQUEST, code))?,
        ),
        None => None,
    };

    let name_parts = match req.name_parts.as_ref() {
        Some(input) => Some(validate_parts(input).map_err(StatusError::name_part)?),
        None => None,
    };

    let has_demo = req.gender.is_some() || req.birth_year.is_some() || req.country_code.is_some();
    if req.name.is_none() && req.email.is_none() && req.role.is_none() && !has_demo && name_parts.is_none() {
        return Err(StatusCode::BAD_REQUEST.into());
    }

    let demo = validate_demographics(&DemographicsInput {
        gender: req.gender.clone(),
        birth_year: req.birth_year,
        country_code: req.country_code.clone(),
    })?;

    let name = checked_name.unwrap_or(existing.name.clone());
    let email = req
        .email
        .map(|e| e.trim().to_lowercase())
        .unwrap_or(existing.email.clone());
    // AF-019 phase 2: roles change only through the role endpoint. The
    // current role is accepted (forms send the whole user) and ignored.
    if let Some(r) = &req.role {
        let current = Role::parse(&existing.role);
        let asked = Role::parse(r.trim());
        if current.is_none() || asked != current {
            // Nobody becomes an admin through the API (AF-012): the same
            // answer as before phase 2.
            if asked == Some(Role::Admin) {
                return Err(StatusCode::FORBIDDEN.into());
            }
            return Err(StatusError::new(StatusCode::BAD_REQUEST, "use_role_endpoint"));
        }
    }

    if name.is_empty() || email.is_empty() {
        return Err(StatusCode::BAD_REQUEST.into());
    }

    let email_changes = email != existing.email.trim().to_lowercase();
    if email_changes {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM users WHERE lower(trim(email)) = $1 AND id <> $2)",
        )
        .bind(&email)
        .bind(id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if exists {
            return Err(StatusCode::CONFLICT.into());
        }
    }

    // A new e-mail is not verified, and the Google link goes (AF-012): the
    // next Google sign-in must match the new address on an unlinked account.
    let mut tx = state.db.begin().await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    // AF-017: a user with the four name parts keeps the derived short name.
    sqlx::query(&format!(
        "UPDATE users SET name = {name}, email = $2, \
         gender = COALESCE($3, gender), \
         birth_year = COALESCE($4, birth_year), \
         country_code = COALESCE($5, country_code), \
         country = COALESCE($5, country), \
         email_verified_at = CASE WHEN lower(trim(email)) = $2 THEN email_verified_at ELSE NULL END, \
         google_sub = CASE WHEN lower(trim(email)) = $2 THEN google_sub ELSE NULL END \
         WHERE id = $6",
        name = crate::name_parts::sql_derived_name("$1")
    ))
    .bind(&name)
    .bind(&email)
    .bind(&demo.gender)
    .bind(demo.birth_year)
    .bind(&demo.country_code)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if email_changes {
        crate::auth::invalidate_verification_tokens(&mut *tx, id)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(parts) = &name_parts {
        save_name_parts(&mut *tx, id, parts)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    // AF-019 phase 2: audit rows in the same transaction.
    if email_changes {
        audit::record(
            &mut tx,
            audit::Who::from(&auth),
            audit::Action::UserEmailChanged,
            audit::Target::user(id, &email),
            serde_json::json!({ "from": existing.email, "to": email }),
            audit::known_ip(ip),
        )
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    tx.commit().await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let updated = sqlx::query_as::<_, UserPublic>(
        &format!("SELECT {USER_PUBLIC_COLUMNS} FROM users WHERE id = $1", USER_PUBLIC_COLUMNS = user_public_columns()),
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(updated))
}

/// AF-062: the query of `DELETE /api/users/{id}`, what becomes of the rooms
/// of a أميرة who still has some ([`crate::teacher_handover`]). Neither
/// given: `409 teacher_has_rooms` (with `rooms`); both: `400
/// room_options_conflict`. Ignored for an account with no rooms.
#[derive(Debug, Default, Deserialize)]
pub struct DeleteUserQuery {
    /// Move every room of hers to this teaching account.
    #[serde(default)]
    pub move_rooms_to: Option<Uuid>,
    /// Delete her rooms with her (only rooms with no record; `room_purge`).
    #[serde(default)]
    pub delete_rooms: Option<bool>,
}

/// A refusal of `DELETE /api/users/{id}`: `{code, error, message}` (the
/// message, in Arabic, speaks to the admin; the website shows its own text
/// by code).
fn delete_refusal(status: StatusCode, code: &'static str, message: &str) -> CodedError {
    CodedError::new(status, code).with("message", message)
}

/// `DELETE /api/users/{id}[?move_rooms_to=<id>|?delete_rooms=true]`. The
/// rank rule and, for an account with a record, `users_delete_any` as
/// before (AF-031). AF-062: a أميرة with rooms is deleted only with one of
/// the two room options, in this one transaction; her record is judged
/// after her rooms moved or went (a room's record goes with the room).
pub async fn delete_user(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<Uuid>,
    Query(q): Query<DeleteUserQuery>,
) -> Result<StatusCode, CodedError> {
    use crate::teacher_handover as handover;

    if require_users_manage(&auth).is_err() {
        return Err(delete_refusal(StatusCode::FORBIDDEN, "no_permission", "غير مصرح"));
    }
    if id == auth.id {
        return Err(delete_refusal(
            StatusCode::BAD_REQUEST,
            "delete_self_account",
            "لا يمكنكِ حذف حسابكِ",
        ));
    }
    let delete_rooms = q.delete_rooms.unwrap_or(false);
    if delete_rooms && q.move_rooms_to.is_some() {
        return Err(delete_refusal(
            StatusCode::BAD_REQUEST,
            handover::CODE_ROOM_OPTIONS_CONFLICT,
            "اختاري نقل الحلقات أو حذفها، لا الاثنين",
        ));
    }
    let not_found = || delete_refusal(StatusCode::NOT_FOUND, "not_found", "غير موجود");
    let locked = || {
        delete_refusal(
            StatusCode::FORBIDDEN,
            authz::ACCOUNT_LOCKED,
            "لا يمكن تعديل هذا الحساب أو حذفه",
        )
    };

    // AF-031 (plan 3.3): the rank rule, as soon as the account is found.
    let target_role: Option<String> = sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let Some(target_role) = target_role else {
        return Err(not_found());
    };
    if require_rank(&auth, Role::parse(&target_role)).is_err() {
        return Err(locked());
    }

    let mut tx = state.db.begin().await?;
    // AF-019 phase 2: the e-mail and role at the time, for the audit row.
    let target: Option<(String, String)> =
        sqlx::query_as("SELECT email, role::text FROM users WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((target_email, target_role)) = target else {
        return Err(not_found());
    };
    // The role may have changed since it was read: the rule again, on the
    // locked row.
    if require_rank(&auth, Role::parse(&target_role)).is_err() {
        return Err(locked());
    }

    // AF-062: her rooms, locked, then moved or deleted (or a refusal).
    let rooms = handover::lock_rooms(&mut tx, id).await?;
    let mut moved: Option<(Uuid, handover::Moved)> = None;
    let mut deleted_rooms: Vec<handover::DeletedRoom> = Vec::new();
    if !rooms.is_empty() {
        if q.move_rooms_to.is_none() && !delete_rooms {
            return Err(delete_refusal(
                StatusCode::CONFLICT,
                handover::CODE_TEACHER_HAS_ROOMS,
                "لهذه الأميرة حلقات: انقليها إلى أميرة أخرى أو احذفيها مع الحساب",
            )
            .with("rooms", rooms.len()));
        }
        let facts = handover::rooms_of(&mut tx, id).await?;
        if facts.iter().any(|r| r.live) {
            return Err(delete_refusal(
                StatusCode::CONFLICT,
                handover::CODE_TEACHER_SESSION_LIVE,
                "إحدى حلقات هذه الأميرة جارية الآن؛ احذفي الحساب بعد انتهائها",
            ));
        }
        if let Some(to) = q.move_rooms_to {
            handover::lock_move_target(&mut tx, id, to).await.map_err(|e| {
                e.with("message", "اختاري أميرة أخرى (أو مشرفة الأميرات أو مشرفة المنصة) لنقل الحلقات إليها")
            })?;
            handover::check_hours(&mut tx, &rooms, to).await?;
            moved = Some((to, handover::move_rooms(&mut tx, id, to).await?));
        } else {
            if !auth.can(Permission::RoomPurge) {
                return Err(delete_refusal(
                    StatusCode::FORBIDDEN,
                    handover::CODE_DELETE_ROOMS_FORBIDDEN,
                    "حذف الحلقات مع الحساب لمدير النظام وحده؛ انقليها إلى أميرة أخرى",
                ));
            }
            let blockers = handover::delete_blockers(&facts);
            if !blockers.is_empty() {
                return Err(delete_refusal(
                    StatusCode::CONFLICT,
                    handover::CODE_ROOMS_HAVE_HISTORY,
                    "لحلقات هذه الأميرة سجل (حلقات عُقدت أو تلاوات أو حضور أو شهادات)، فلا تُحذف؛ انقليها إلى أميرة أخرى",
                )
                .with("reasons", blockers));
            }
            deleted_rooms = handover::delete_rooms(&mut tx, &rooms).await?;
        }
    }

    // AF-031 (plan 3.4, P4): an account with a teaching or learning record
    // is deleted only by whoever holds `users_delete_any` (the super admin);
    // mistaken and duplicate sign-ups have none. AF-062: judged once her
    // rooms are gone from her (moved, or deleted with no record).
    if !auth.can(Permission::UsersDeleteAny) && has_history(&mut *tx, id).await? {
        return Err(delete_refusal(
            StatusCode::CONFLICT,
            "user_has_history",
            "لهذا الحساب سجل في المنصة، ولا يحذفه إلا مدير النظام",
        ));
    }
    // Drawings of hers still on a board (outside moved rooms) have no
    // `ON DELETE` and would make the delete fail.
    sqlx::query("DELETE FROM session_strokes WHERE created_by = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    // AF-009: revoke a Google Calendar grant and drop the user from guest lists.
    crate::google::sync::queue_revocation_for_user(&mut tx, id).await?;
    crate::google::sync::enqueue_user_rooms_attendees_sync(&mut *tx, id, crate::google::SendUpdates::All)
        .await?;
    // AF-065 phase 2: the assignments go with the account (`ON DELETE
    // CASCADE`), so each one is ended here first, with its audit row: hers as
    // a أميرة, and those of the أميرات she follows (left with no مشرفة).
    supervision::remove_teacher(&mut tx, &auth, ip, id, &target_email).await?;
    let teachers_unassigned = supervision::move_all(&mut tx, &auth, ip, id, None).await?;
    // AF-062: the moved rooms' events are made again in the new أميرة's
    // calendar (a no-op without her Google connection).
    if let Some((_, m)) = &moved {
        for (room, _) in &m.rooms {
            crate::google::sync::enqueue_room_sync(&mut *tx, *room).await?;
        }
    }
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let mut details = serde_json::json!({ "role": target_role });
    if teachers_unassigned > 0 {
        details["teachers_unassigned"] = teachers_unassigned.into();
    }
    if let Some((to, m)) = &moved {
        details["rooms_moved_to"] = to.to_string().into();
        details["rooms_moved"] = serde_json::json!(m
            .rooms
            .iter()
            .map(|(rid, name)| serde_json::json!({ "id": rid, "name": name }))
            .collect::<Vec<_>>());
        details["share_links_moved"] = m.share_links.into();
        details["strokes_moved"] = m.strokes.into();
        details["meet_links_cleared"] = m.google_link_cleared.len().into();
        details["venues_reverted"] = m.venues_reverted.into();
    }
    if !deleted_rooms.is_empty() {
        details["rooms_deleted"] = serde_json::json!(deleted_rooms);
    }
    audit::record(
        &mut tx,
        audit::Who::from(&auth),
        audit::Action::UserDeleted,
        audit::Target::user(id, &target_email),
        details,
        audit::known_ip(ip),
    )
    .await?;
    tx.commit().await?;

    // After the commit: she leaves any live room she is in; the new أميرة
    // of a series whose Google-made Meet link was cleared gets one made, or
    // is told the series has none (AF-035 B2). Best effort.
    for session_id in state.rooms.disconnect_user(id).await {
        crate::api::ws::signaling::drop_from_media(&state, session_id, id);
    }
    if let Some((_, m)) = moved {
        for room in m.google_link_cleared {
            if let Err(e) = crate::google::meet_life::after_teacher_changed(&state, room, Utc::now()).await {
                tracing::warn!(room = %room, error = %e, "AF-062: Meet link for the new teacher not made");
            }
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

/// AF-062: what the delete dialog shows before a delete
/// (`GET /api/users/{id}/delete-preview`, `users_manage` and the rank rule):
/// her rooms with what each holds, whether deleting them is allowed (and
/// why not), whether the account needs the super admin, and the teaching
/// accounts the rooms can move to (only when she has rooms).
#[derive(Debug, Serialize)]
pub struct DeletePreview {
    pub id: Uuid,
    pub name: String,
    pub role: String,
    pub rooms: Vec<crate::teacher_handover::RoomFacts>,
    pub totals: crate::teacher_handover::RoomFacts,
    /// The actor may delete rooms with the account (`room_purge`).
    pub may_delete_rooms: bool,
    /// Why her rooms may not be deleted (record); empty when they may.
    pub delete_rooms_blockers: Vec<&'static str>,
    /// The account keeps a record of her own once her rooms are gone, and
    /// the actor lacks `users_delete_any`: only the super admin deletes it.
    pub needs_super_admin: bool,
    pub google_connected: bool,
    pub candidates: Vec<crate::teacher_handover::Candidate>,
}

pub async fn delete_preview(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<DeletePreview>, CodedError> {
    use crate::teacher_handover as handover;

    require_users_manage(&auth)?;
    let mut conn = state.db.acquire().await?;
    let row: Option<(String, String)> = sqlx::query_as("SELECT name, role::text FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
    let (name, role) = row.ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    require_rank(&auth, Role::parse(&role))?;
    let rooms = handover::rooms_of(&mut conn, id).await?;
    let needs_super_admin =
        !auth.can(Permission::UsersDeleteAny) && handover::has_history_without_rooms(&mut conn, id).await?;
    let candidates = if rooms.is_empty() {
        Vec::new()
    } else {
        handover::candidates(&mut conn, id).await?
    };
    Ok(Json(DeletePreview {
        id,
        name,
        role,
        totals: handover::totals(&rooms),
        delete_rooms_blockers: handover::delete_blockers(&rooms),
        rooms,
        may_delete_rooms: auth.can(Permission::RoomPurge),
        needs_super_admin,
        google_connected: handover::google_connected(&mut conn, id).await?,
        candidates,
    }))
}

#[derive(Serialize)]
pub struct SendSessionGuideResponse {
    pub queued: bool,
}

pub async fn send_session_guide(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<SendSessionGuideResponse>, CodedError> {
    require_users_manage(&auth)?;

    let target: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT name, email, preferred_language, role::text FROM users WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((name, email, preferred_language, role)) = target else {
        return Err(StatusCode::NOT_FOUND.into());
    };
    // AF-031: the rank rule before anything else.
    require_rank(&auth, Role::parse(&role))?;

    // The session guide is for those who teach (study 6.4).
    if !Role::parse(&role).is_some_and(authz::is_teaching_role) {
        return Err(StatusCode::BAD_REQUEST.into());
    }

    let vars = TemplateVars::new().with("name", name);
    enqueue(
        &state.db,
        &state.config,
        "first_session_guide",
        &preferred_language,
        &email,
        Some(id),
        vars,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %id, "failed to enqueue first_session_guide");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    Ok(Json(SendSessionGuideResponse { queued: true }))
}

#[derive(Serialize)]
pub struct SendProfileReminderResponse {
    pub queued: bool,
}

pub async fn send_profile_reminder(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<SendProfileReminderResponse>, CodedError> {
    require_users_manage(&auth)?;

    let target: Option<(String, String, String, String, bool)> = sqlx::query_as(
        "SELECT name, email, preferred_language, role::text, profile_completion_pending \
         FROM users WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((name, email, preferred_language, role, profile_completion_pending)) = target else {
        return Err(StatusCode::NOT_FOUND.into());
    };

    // AF-031: the rank rule (an admin target was `400` before; it is
    // `403 account_locked` now, like every write on an admin account). The
    // super admin may remind platform staff: their profile rules apply.
    require_rank(&auth, Role::parse(&role))?;

    if !profile_completion_pending {
        return Err(StatusCode::CONFLICT.into());
    }

    let base = state.config.app_base_url.trim_end_matches('/');
    let vars = TemplateVars::new()
        .with("name", name)
        .with("app_url", format!("{base}/profile/complete"));

    enqueue(
        &state.db,
        &state.config,
        "profile_completion_reminder",
        &preferred_language,
        &email,
        Some(id),
        vars,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %id, "failed to enqueue profile_completion_reminder");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    sqlx::query("UPDATE users SET profile_nudge_sent_at = now() WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(SendProfileReminderResponse { queued: true }))
}

const CUSTOM_EMAIL_MAX_SUBJECT: usize = 200;
const CUSTOM_EMAIL_MAX_MESSAGE: usize = 5_000;

#[derive(Deserialize)]
pub struct CustomEmailRequest {
    pub subject: String,
    pub message: String,
    /// Admin UI language for greeting, footer, and layout (ar/en/fr).
    pub locale: Option<String>,
}

#[derive(Serialize)]
pub struct CustomEmailPreviewResponse {
    pub subject: String,
    pub html: String,
    pub text: String,
}

#[derive(Serialize)]
pub struct SendCustomEmailResponse {
    pub queued: bool,
}

struct CustomEmailTarget {
    name: String,
    email: String,
    role: Role,
}

async fn load_custom_email_target(
    db: &sqlx::PgPool,
    auth: &AuthenticatedUser,
    id: Uuid,
) -> Result<CustomEmailTarget, CodedError> {
    let target: Option<(String, String, String)> = sqlx::query_as(
        "SELECT name, email, role::text FROM users WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((name, email, role)) = target else {
        return Err(StatusCode::NOT_FOUND.into());
    };

    // AF-031 (plan 4.3): the rank rule replaces the old `400` for an admin
    // target: nobody e-mails an admin from here, platform staff only the
    // three roles below them, the super admin also platform staff.
    let role = Role::parse(&role);
    require_rank(auth, role)?;
    let role = role.ok_or(CodedError::server())?;

    Ok(CustomEmailTarget {
        name,
        email,
        role,
    })
}

fn normalize_email_locale(locale: &str) -> &str {
    match locale {
        "ar" | "en" | "fr" => locale,
        _ => "ar",
    }
}

async fn resolve_sender_locale(
    db: &sqlx::PgPool,
    sender_id: Uuid,
    requested: Option<&str>,
) -> Result<String, StatusCode> {
    if let Some(locale) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(normalize_email_locale(locale).to_string());
    }

    let locale: Option<String> = sqlx::query_scalar(
        "SELECT preferred_language FROM users WHERE id = $1",
    )
    .bind(sender_id)
    .fetch_optional(db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(normalize_email_locale(&locale.unwrap_or_else(|| "ar".to_string())).to_string())
}

fn validate_custom_email(body: &CustomEmailRequest) -> Result<(String, String), StatusCode> {
    let subject = body.subject.trim();
    let message = body.message.trim();

    if subject.is_empty() || message.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    if subject.chars().count() > CUSTOM_EMAIL_MAX_SUBJECT
        || message.chars().count() > CUSTOM_EMAIL_MAX_MESSAGE
    {
        return Err(StatusCode::BAD_REQUEST);
    }

    Ok((subject.to_string(), message.to_string()))
}

fn custom_email_vars(name: &str, subject: &str, message: &str) -> TemplateVars {
    TemplateVars::new()
        .with("name", name)
        .with("subject", subject)
        .with("message", message)
}

fn custom_message_template(role: Role) -> &'static str {
    match role {
        Role::Student => "student_custom_message",
        // A supervisor gets the teacher wording (study 6.4).
        Role::Supervisor | Role::Teacher | Role::Admin | Role::PlatformStaff => "teacher_custom_message",
    }
}

pub async fn preview_custom_email(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(body): Json<CustomEmailRequest>,
) -> Result<Json<CustomEmailPreviewResponse>, CodedError> {
    require_users_manage(&auth)?;

    let target = load_custom_email_target(&state.db, &auth, id).await?;
    let (subject, message) = validate_custom_email(&body)?;
    let locale = resolve_sender_locale(&state.db, auth.id, body.locale.as_deref()).await?;
    let vars = custom_email_vars(&target.name, &subject, &message);
    let rendered = render(
        custom_message_template(target.role),
        &locale,
        &vars,
    );

    Ok(Json(CustomEmailPreviewResponse {
        subject: rendered.subject,
        html: rendered.html,
        text: rendered.text,
    }))
}

pub async fn send_custom_email(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(body): Json<CustomEmailRequest>,
) -> Result<Json<SendCustomEmailResponse>, CodedError> {
    require_users_manage(&auth)?;

    let target = load_custom_email_target(&state.db, &auth, id).await?;
    let (subject, message) = validate_custom_email(&body)?;
    let locale = resolve_sender_locale(&state.db, auth.id, body.locale.as_deref()).await?;
    let vars = custom_email_vars(&target.name, &subject, &message);
    let template_key = custom_message_template(target.role);

    enqueue(
        &state.db,
        &state.config,
        template_key,
        &locale,
        &target.email,
        Some(id),
        vars,
    )
    .await
    .map_err(|e| {
        tracing::error!(
            error = %e,
            user_id = %id,
            template_key = %template_key,
            "failed to enqueue custom message"
        );
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    Ok(Json(SendCustomEmailResponse { queued: true }))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct NotificationLogItem {
    pub id: Uuid,
    pub template_key: String,
    pub locale: String,
    pub subject: String,
    pub status: String,
    pub retry_count: i32,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub sent_at: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
pub struct UserNotificationsResponse {
    pub items: Vec<NotificationLogItem>,
}

#[derive(Deserialize)]
pub struct ListUserNotificationsQuery {
    pub limit: Option<i64>,
}

#[derive(Serialize)]
pub struct ResendNotificationResponse {
    pub queued: bool,
}

pub async fn list_user_notifications(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(user_id): Path<Uuid>,
    Query(query): Query<ListUserNotificationsQuery>,
) -> Result<Json<UserNotificationsResponse>, StatusCode> {
    require_users_manage(&auth)?;

    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id = $1)")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if !exists {
        return Err(StatusCode::NOT_FOUND);
    }

    let limit = query.limit.unwrap_or(50).clamp(1, 100);

    let items = sqlx::query_as::<_, NotificationLogItem>(
        "SELECT id, template_key, locale, subject, status, retry_count, last_error, created_at, sent_at \
         FROM notifications \
         WHERE recipient_user_id = $1 \
         ORDER BY COALESCE(sent_at, created_at) DESC \
         LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(UserNotificationsResponse { items }))
}

pub async fn resend_user_notification(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path((user_id, notification_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ResendNotificationResponse>, CodedError> {
    require_users_manage(&auth)?;

    // AF-031: `404` for no such account, then the rank rule, before the
    // mail check, so the refusal is the same with mail on or off.
    let role = account_role(&state.db, user_id).await?;
    require_rank(&auth, role)?;

    if !state.config.notifications_enabled {
        return Err(StatusCode::SERVICE_UNAVAILABLE.into());
    }

    let status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM notifications WHERE id = $1 AND recipient_user_id = $2",
    )
    .bind(notification_id)
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some(status) = status else {
        return Err(StatusCode::NOT_FOUND.into());
    };

    if status == "sending" {
        return Err(StatusCode::CONFLICT.into());
    }

    let result = sqlx::query(
        "UPDATE notifications \
         SET status = 'queued', scheduled_at = NOW(), retry_count = 0, last_error = NULL, held_at = NULL \
         WHERE id = $1 AND recipient_user_id = $2 AND status IN ('sent', 'failed', 'queued', 'dropped')",
    )
    .bind(notification_id)
    .bind(user_id)
    .execute(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if result.rows_affected() == 0 {
        return Err(StatusCode::CONFLICT.into());
    }

    Ok(Json(ResendNotificationResponse { queued: true }))
}
