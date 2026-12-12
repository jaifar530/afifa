// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-019 phase 2: `GET /api/admin/audit-log?action=&target_id=&actor_id=&page=`
//! (admin only, newest first, 50 a page). Read only: there is no route that
//! writes, updates or deletes audit rows.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::audit::{self, Action, Entry, Filter};
use crate::authz::{self, Permission};

#[derive(Deserialize)]
pub struct AuditLogQuery {
    pub action: Option<String>,
    pub target_id: Option<Uuid>,
    pub actor_id: Option<Uuid>,
    pub page: Option<i64>,
}

#[derive(Serialize)]
pub struct AuditLogPage {
    pub items: Vec<Entry>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
}

/// The audit log belongs with the accounts it mostly describes
/// (`UsersManage`, admins only).
pub async fn list_audit_log(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<AuditLogQuery>,
) -> Result<Json<AuditLogPage>, CodedError> {
    authz::require(auth.actor(), Permission::UsersManage)?;
    let action = match q.action.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(name) => Some(
            Action::parse(name)
                .ok_or(CodedError::new(StatusCode::BAD_REQUEST, "invalid_action"))?,
        ),
    };
    let page = q.page.unwrap_or(1).max(1);
    let filter = Filter {
        action,
        target_id: q.target_id,
        actor_id: q.actor_id,
    };
    let (items, total) = audit::list(&state.db, filter, page).await?;
    Ok(Json(AuditLogPage {
        items,
        total,
        page,
        per_page: audit::PER_PAGE,
    }))
}
