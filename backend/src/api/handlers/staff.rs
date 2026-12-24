// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-019 phase 2: `POST /api/admin/staff` (admin only), the staff
//! invitation of study 9.1. AF-031: also by platform staff (`users_manage`);
//! the role `platform_staff` only with `staff_manage` (`403
//! staff_manage_required`), never with a `supervisor_id` (`400
//! invalid_supervisor`).
//!
//! Creates the account by e-mail with no password; the first Google sign-in
//! with that (Google-verified) address links it, as for any account the
//! admin creates (`google_sign_in_decision`). `teacher` or `supervisor`
//! (phase 4); `admin` is refused (`403 admin_role_locked`: admins come from
//! the `create-admin` command). A teacher may be given her supervisor
//! (`supervisor_id`, which must be a supervisor: `400 invalid_supervisor`);
//! the assignment is written with its own `supervisor_assigned` row. An
//! address that already has an account answers `409 email_exists` with that
//! account's `id` and `role`, so the screen can offer a role change instead.
//!
//! The `staff_invite` e-mail (security class: always sent) is queued only when
//! mail is configured; the answer says whether it was (`email_sent`) and
//! gives the sign-in link so the admin can share it herself. One
//! `staff_invited` audit row, in the same transaction as the account.
//!
//! The e-mail counts against the invitation caps (`invite_quota`): the
//! admin's own 40 a day and the platform's 60. Over either one the answer is
//! `429 invite_quota` / `429 invite_quota_site` and nothing is created or
//! sent. With mail not configured nothing counts.

use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::handlers::auth::StatusError;
use crate::api::types::UserPublic;
use crate::api::user_response::save_name_parts;
use crate::api::AppState;
use crate::audit;
use crate::authz::{self, Permission, Role};
use crate::display_name::validate_display_name;
use crate::name_parts::{validate_parts, NamePartsInput};
use crate::notifications::{enqueue_in_tx, TemplateVars};

#[derive(Deserialize)]
pub struct StaffInviteRequest {
    pub email: String,
    /// The short name shown until she gives her four-part name (AF-017) at
    /// her first sign-in.
    pub name: String,
    /// Optional: the four parts, if the admin knows them (AF-017 rules).
    #[serde(default)]
    pub name_parts: Option<NamePartsInput>,
    pub role: String,
    /// AF-019 phase 4: a teacher's supervisor (not for a supervisor).
    #[serde(default)]
    pub supervisor_id: Option<Uuid>,
    /// Language of the e-mail: `ar` (default), `en` or `fr`.
    #[serde(default)]
    pub locale: Option<String>,
}

#[derive(Serialize)]
pub struct StaffInviteResponse {
    pub user: UserPublic,
    /// The invitation e-mail was queued (mail is configured).
    pub email_sent: bool,
    /// Where she signs in with Google; the admin can send it herself.
    pub sign_in_url: String,
}

/// One `@`, something before it, a dotted domain after it, no spaces.
fn plausible_email(email: &str) -> bool {
    let mut parts = email.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !email.chars().any(char::is_whitespace)
}

fn email_locale(requested: Option<&str>) -> &'static str {
    match requested.map(str::trim) {
        Some("en") => "en",
        Some("fr") => "fr",
        _ => "ar",
    }
}

/// The staff role asked for: `teacher`, `supervisor` or (AF-031)
/// `platform_staff`, which the handler checks against `staff_manage`.
fn staff_role(requested: &str) -> Result<Role, CodedError> {
    match Role::parse(requested.trim()) {
        Some(Role::Admin) => Err(CodedError::new(StatusCode::FORBIDDEN, "admin_role_locked")),
        Some(r @ (Role::Teacher | Role::Supervisor | Role::PlatformStaff)) => Ok(r),
        Some(Role::Student) | None => Err(CodedError::new(StatusCode::BAD_REQUEST, "invalid_role")),
    }
}

/// `409 email_exists` with the existing account's id and role.
async fn email_exists(
    conn: &mut sqlx::PgConnection,
    email: &str,
) -> Result<Option<CodedError>, sqlx::Error> {
    let existing: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, role::text FROM users WHERE lower(trim(email)) = $1")
            .bind(email)
            .fetch_optional(conn)
            .await?;
    Ok(existing.map(|(id, role)| {
        CodedError::new(StatusCode::CONFLICT, "email_exists")
            .with("id", id.to_string())
            .with("role", role)
    }))
}

pub fn sign_in_url(state: &AppState) -> String {
    format!("{}/login", state.config.app_base_url.trim_end_matches('/'))
}

pub async fn invite_staff(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<StaffInviteRequest>,
) -> Result<(StatusCode, Json<StaffInviteResponse>), CodedError> {
    authz::require(auth.actor(), Permission::UsersManage)?;
    let role = staff_role(&req.role)?;
    // AF-031 (P2): only the super admin adds a مشرفة المنصة.
    if role == Role::PlatformStaff && !auth.can(Permission::StaffManage) {
        return Err(CodedError::new(StatusCode::FORBIDDEN, authz::STAFF_MANAGE_REQUIRED));
    }
    let email = req.email.trim().to_lowercase();
    if !plausible_email(&email) {
        return Err(CodedError::new(StatusCode::BAD_REQUEST, "invalid_email"));
    }
    let name = validate_display_name(&req.name)
        .map_err(|code| CodedError::new(StatusCode::BAD_REQUEST, code))?;
    let parts = match req.name_parts.as_ref() {
        Some(input) => {
            Some(validate_parts(input).map_err(|e| CodedError::from(StatusError::name_part(e)))?)
        }
        None => None,
    };
    let locale = email_locale(req.locale.as_deref());
    let link = sign_in_url(&state);
    let mail_on = state.config.notifications_enabled;

    let mut tx = state.db.begin().await?;
    if let Some(conflict) = email_exists(&mut tx, &email).await? {
        return Err(conflict);
    }
    // AF-019 phase 4: only a teacher has a supervisor, and it must be one who
    // may supervise (AF-065 phase 2: a مشرفة المنصة too; her row locked until
    // the assignment is written).
    if let Some(sup) = req.supervisor_id {
        let is_supervisor = match role {
            Role::Teacher => {
                crate::api::handlers::supervision::lock_role(&mut tx, sup)
                    .await?
                    .is_some_and(authz::is_supervising_role)
            }
            Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Student => false,
        };
        if !is_supervisor {
            return Err(CodedError::new(StatusCode::BAD_REQUEST, "invalid_supervisor"));
        }
    }
    // AF-019 e-mail addendum: the invitation e-mail counts against the caps,
    // checked before anything is created or sent. After the address check,
    // so an existing account still gets `409 email_exists` (a role change
    // sends no e-mail).
    if let Some(cap) =
        crate::invite_quota::check(&state.db, &state.invite_mail, mail_on, auth.id, 1).await?
    {
        return Err(CodedError::new(StatusCode::TOO_MANY_REQUESTS, cap.code())
            .with("message", cap.message()));
    }
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO users (id, name, email, password_hash, role) VALUES ($1, $2, $3, NULL, $4::user_role)",
    )
    .bind(id)
    .bind(&name)
    .bind(&email)
    .bind(role.key())
    .execute(&mut *tx)
    .await;
    if let Err(e) = inserted {
        // Another request took the address in the meantime.
        if e.as_database_error().and_then(|d| d.code()).as_deref() == Some("23505") {
            drop(tx);
            let mut conn = state.db.acquire().await?;
            return Err(email_exists(&mut conn, &email)
                .await?
                .unwrap_or(CodedError::new(StatusCode::CONFLICT, "email_exists")));
        }
        return Err(e.into());
    }
    if let Some(parts) = &parts {
        save_name_parts(&mut *tx, id, parts).await?;
    }
    if mail_on {
        // The e-mail names the role (`staff_role`: teacher, supervisor or,
        // AF-031, platform_staff).
        let vars = TemplateVars::new()
            .with("app_url", &link)
            .with("staff_role", role.key());
        enqueue_in_tx(
            &mut tx,
            &state.config,
            "staff_invite",
            locale,
            &email,
            Some(id),
            vars,
        )
        .await?;
    }
    audit::record(
        &mut tx,
        audit::Who::from(&auth),
        audit::Action::StaffInvited,
        audit::Target::user(id, &email),
        serde_json::json!({
            "role": role.key(),
            "email_sent": mail_on,
            "supervisor_id": req.supervisor_id.map(|u| u.to_string()),
        }),
        audit::known_ip(ip),
    )
    .await?;
    if let Some(sup) = req.supervisor_id {
        crate::api::handlers::supervision::assign_new(&mut tx, &auth, ip, id, &email, sup).await?;
    }
    tx.commit().await?;
    if mail_on {
        // The admin's own count is read back from the audit row; this is the
        // platform-wide one.
        state.invite_mail.record_sent();
    }

    let user = sqlx::query_as::<_, UserPublic>(&format!(
        "SELECT {} FROM users WHERE id = $1",
        crate::api::handlers::users::user_public_columns()
    ))
    .bind(id)
    .fetch_one(&state.db)
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(StaffInviteResponse {
            user,
            email_sent: mail_on,
            sign_in_url: link,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails() {
        assert!(plausible_email("a@b.om"));
        assert!(!plausible_email("a@b"));
        assert!(!plausible_email("@b.om"));
        assert!(!plausible_email("a@@b.om"));
        assert!(!plausible_email("a b@c.om"));
        assert!(!plausible_email("a@.om"));
    }

    #[test]
    fn roles() {
        assert_eq!(staff_role("teacher").unwrap(), Role::Teacher);
        assert_eq!(staff_role("supervisor").unwrap(), Role::Supervisor);
        assert_eq!(staff_role("platform_staff").unwrap(), Role::PlatformStaff);
        assert_eq!(staff_role("admin").unwrap_err().code, "admin_role_locked");
        assert_eq!(staff_role("student").unwrap_err().code, "invalid_role");
        assert_eq!(staff_role("owner").unwrap_err().code, "invalid_role");
    }
}
