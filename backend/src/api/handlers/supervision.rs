// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019 phase 4: supervision (study 6.1, 6.2, 9.2).
//!
//! **Assignment** (admin only, `UsersManage`): `GET /api/admin/supervision`
//! (each supervisor with her teachers, and the teachers with none) and
//! `PUT /api/admin/supervision/{teacher_id}` `{supervisor_id | null}`. Role
//! integrity is kept here, in the transaction of the write, with both user
//! rows locked: the left side must be a `teacher` (`400 not_a_teacher`), the
//! right side a `supervisor` (`400 not_a_supervisor`). Each change writes one
//! audit row: `supervisor_assigned`, `supervisor_changed` or
//! `supervisor_unassigned`, with `{from, to}`. The role endpoint and the staff
//! invitation use the same helpers.

use std::net::IpAddr;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::AppState;
use crate::audit;
use crate::authz::{self, Permission, Role};

// ------------------------------------------------------------------ writes

/// A supervisor as other answers name her.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SupervisorRef {
    pub id: Uuid,
    pub name: String,
}

/// The teacher's supervisor, if any.
pub async fn supervisor_of<'e, E>(
    db: E,
    teacher_id: Uuid,
) -> Result<Option<SupervisorRef>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT u.id, u.name FROM teacher_supervision ts INNER JOIN users u ON u.id = ts.supervisor_id \
         WHERE ts.teacher_id = $1",
    )
    .bind(teacher_id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(id, name)| SupervisorRef { id, name }))
}

fn change_action(from: Option<Uuid>, to: Option<Uuid>) -> Option<audit::Action> {
    match (from, to) {
        (None, None) => None,
        (Some(a), Some(b)) if a == b => None,
        (None, Some(_)) => Some(audit::Action::SupervisorAssigned),
        (Some(_), Some(_)) => Some(audit::Action::SupervisorChanged),
        (Some(_), None) => Some(audit::Action::SupervisorUnassigned),
    }
}

/// Writes the teacher's assignment `from` → `to` and its audit row. Nothing
/// when they are the same. The caller has checked and locked both users.
async fn write_assignment(
    conn: &mut PgConnection,
    auth: &AuthenticatedUser,
    ip: IpAddr,
    teacher_id: Uuid,
    teacher_label: &str,
    from: Option<Uuid>,
    to: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let Some(action) = change_action(from, to) else {
        return Ok(());
    };
    match to {
        Some(sup) => {
            sqlx::query(
                "INSERT INTO teacher_supervision (teacher_id, supervisor_id, assigned_by, assigned_at) \
                 VALUES ($1, $2, $3, now()) \
                 ON CONFLICT (teacher_id) DO UPDATE SET supervisor_id = EXCLUDED.supervisor_id, \
                 assigned_by = EXCLUDED.assigned_by, assigned_at = EXCLUDED.assigned_at",
            )
            .bind(teacher_id)
            .bind(sup)
            .bind(auth.id)
            .execute(&mut *conn)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM teacher_supervision WHERE teacher_id = $1")
                .bind(teacher_id)
                .execute(&mut *conn)
                .await?;
        }
    }
    audit::record(
        conn,
        audit::Who::from(auth),
        action,
        audit::Target::user(teacher_id, teacher_label),
        serde_json::json!({
            "from": from.map(|u| u.to_string()),
            "to": to.map(|u| u.to_string()),
        }),
        audit::known_ip(ip),
    )
    .await
}

/// A new teacher with her supervisor (staff invitation).
pub(crate) async fn assign_new(
    conn: &mut PgConnection,
    auth: &AuthenticatedUser,
    ip: IpAddr,
    teacher_id: Uuid,
    teacher_label: &str,
    supervisor_id: Uuid,
) -> Result<(), sqlx::Error> {
    write_assignment(
        conn,
        auth,
        ip,
        teacher_id,
        teacher_label,
        None,
        Some(supervisor_id),
    )
    .await
}

/// A teacher stops being one (role change): her own row goes, with a
/// `supervisor_unassigned` row when she had a supervisor.
pub(crate) async fn remove_teacher(
    conn: &mut PgConnection,
    auth: &AuthenticatedUser,
    ip: IpAddr,
    teacher_id: Uuid,
    teacher_label: &str,
) -> Result<(), sqlx::Error> {
    let from: Option<Uuid> = sqlx::query_scalar(
        "SELECT supervisor_id FROM teacher_supervision WHERE teacher_id = $1 FOR UPDATE",
    )
    .bind(teacher_id)
    .fetch_optional(&mut *conn)
    .await?;
    write_assignment(conn, auth, ip, teacher_id, teacher_label, from, None).await
}

/// A supervisor stops being one (role change): each of her teachers moves to
/// `to`, or is left without a supervisor; one audit row per teacher.
pub(crate) async fn move_all(
    conn: &mut PgConnection,
    auth: &AuthenticatedUser,
    ip: IpAddr,
    supervisor_id: Uuid,
    to: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let teachers: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT ts.teacher_id, u.email FROM teacher_supervision ts INNER JOIN users u ON u.id = ts.teacher_id \
         WHERE ts.supervisor_id = $1 ORDER BY u.name, ts.teacher_id FOR UPDATE OF ts",
    )
    .bind(supervisor_id)
    .fetch_all(&mut *conn)
    .await?;
    for (teacher_id, email) in teachers {
        write_assignment(conn, auth, ip, teacher_id, &email, Some(supervisor_id), to).await?;
    }
    Ok(())
}

/// The role of a user, with her row locked; None when there is no such user
/// or the role is unknown to this build.
pub(crate) async fn lock_role(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<Role>, sqlx::Error> {
    let role: Option<String> =
        sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(conn)
            .await?;
    Ok(role.as_deref().and_then(Role::parse))
}

// ------------------------------------------------------- admin: assignment

/// `{supervisor_id: uuid | null}`; the key is required (`null` unassigns).
#[derive(Deserialize)]
pub struct AssignRequest {
    #[serde(deserialize_with = "nullable_uuid")]
    pub supervisor_id: Option<Uuid>,
}

fn nullable_uuid<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Uuid>, D::Error> {
    Option::<Uuid>::deserialize(d)
}

#[derive(Serialize)]
pub struct AssignResponse {
    pub teacher_id: Uuid,
    pub supervisor: Option<SupervisorRef>,
}

/// `PUT /api/admin/supervision/{teacher_id}`: assign, move or unassign.
pub async fn assign(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(teacher_id): Path<Uuid>,
    Json(req): Json<AssignRequest>,
) -> Result<Json<AssignResponse>, CodedError> {
    authz::require(auth.actor(), Permission::UsersManage)?;
    let mut tx = state.db.begin().await?;
    let teacher: Option<(String, String)> =
        sqlx::query_as("SELECT role::text, email FROM users WHERE id = $1 FOR UPDATE")
            .bind(teacher_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (role, email) = teacher.ok_or(CodedError::new(StatusCode::NOT_FOUND, "not_found"))?;
    match Role::parse(&role) {
        Some(Role::Teacher) => {}
        Some(Role::Admin | Role::Supervisor | Role::Student) | None => {
            return Err(CodedError::new(StatusCode::BAD_REQUEST, "not_a_teacher"));
        }
    }
    if let Some(sup) = req.supervisor_id {
        match lock_role(&mut tx, sup).await? {
            Some(Role::Supervisor) => {}
            Some(Role::Admin | Role::Teacher | Role::Student) | None => {
                return Err(CodedError::new(StatusCode::BAD_REQUEST, "not_a_supervisor"));
            }
        }
    }
    let from: Option<Uuid> = sqlx::query_scalar(
        "SELECT supervisor_id FROM teacher_supervision WHERE teacher_id = $1 FOR UPDATE",
    )
    .bind(teacher_id)
    .fetch_optional(&mut *tx)
    .await?;
    write_assignment(
        &mut tx,
        &auth,
        ip,
        teacher_id,
        &email,
        from,
        req.supervisor_id,
    )
    .await?;
    tx.commit().await?;
    let supervisor = supervisor_of(&state.db, teacher_id).await?;
    Ok(Json(AssignResponse {
        teacher_id,
        supervisor,
    }))
}

/// A teacher on the admin's board.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct BoardTeacher {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub rooms_count: i64,
    pub students_count: i64,
    pub never_signed_in: bool,
    #[serde(skip)]
    pub supervisor_id: Option<Uuid>,
}

#[derive(Serialize)]
pub struct BoardSupervisor {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub never_signed_in: bool,
    pub teachers: Vec<BoardTeacher>,
}

#[derive(Serialize)]
pub struct BoardResponse {
    pub supervisors: Vec<BoardSupervisor>,
    /// Teachers with no supervisor («بلا مشرفة»).
    pub unassigned: Vec<BoardTeacher>,
}

/// `GET /api/admin/supervision`.
pub async fn board(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<BoardResponse>, CodedError> {
    authz::require(auth.actor(), Permission::UsersManage)?;
    let supervisors: Vec<(Uuid, String, String, bool)> = sqlx::query_as(
        "SELECT id, name, email, (last_seen_at IS NULL) FROM users \
         WHERE role = 'supervisor'::user_role ORDER BY name, id",
    )
    .fetch_all(&state.db)
    .await?;
    let teachers: Vec<BoardTeacher> = sqlx::query_as(
        "SELECT u.id, u.name, u.email, \
         (SELECT COUNT(*)::bigint FROM rooms r WHERE r.teacher_id = u.id AND r.is_active) AS rooms_count, \
         (SELECT COUNT(DISTINCT e.student_id)::bigint FROM enrollments e INNER JOIN rooms r ON r.id = e.room_id \
          WHERE r.teacher_id = u.id AND r.is_active AND e.status = 'approved') AS students_count, \
         (u.last_seen_at IS NULL) AS never_signed_in, \
         ts.supervisor_id \
         FROM users u LEFT JOIN teacher_supervision ts ON ts.teacher_id = u.id \
         WHERE u.role = 'teacher'::user_role ORDER BY u.name, u.id",
    )
    .fetch_all(&state.db)
    .await?;
    let mut by_supervisor: std::collections::HashMap<Uuid, Vec<BoardTeacher>> = Default::default();
    let mut unassigned = Vec::new();
    for t in teachers {
        match t.supervisor_id {
            Some(sup) => by_supervisor.entry(sup).or_default().push(t),
            None => unassigned.push(t),
        }
    }
    let supervisors = supervisors
        .into_iter()
        .map(|(id, name, email, never_signed_in)| BoardSupervisor {
            id,
            name,
            email,
            never_signed_in,
            teachers: by_supervisor.remove(&id).unwrap_or_default(),
        })
        .collect();
    Ok(Json(BoardResponse {
        supervisors,
        unassigned,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        assert_eq!(change_action(None, None), None);
        assert_eq!(change_action(Some(a), Some(a)), None);
        assert_eq!(
            change_action(None, Some(a)),
            Some(audit::Action::SupervisorAssigned)
        );
        assert_eq!(
            change_action(Some(a), Some(b)),
            Some(audit::Action::SupervisorChanged)
        );
        assert_eq!(
            change_action(Some(a), None),
            Some(audit::Action::SupervisorUnassigned)
        );
    }

    #[test]
    fn assign_body_needs_the_key() {
        assert!(serde_json::from_str::<AssignRequest>("{}").is_err());
        let r: AssignRequest = serde_json::from_str(r#"{"supervisor_id": null}"#).unwrap();
        assert_eq!(r.supervisor_id, None);
        let id = Uuid::from_u128(5);
        let r: AssignRequest =
            serde_json::from_str(&format!(r#"{{"supervisor_id": "{id}"}}"#)).unwrap();
        assert_eq!(r.supervisor_id, Some(id));
    }
}
