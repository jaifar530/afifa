// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-019 phase 2: `GET /api/admin/role-settings` and
//! `PUT /api/admin/role-settings {key, enabled}` (admins only; AF-031: the
//! list is read with `users_manage`, a change needs `app_settings`). The only way
//! to read or change the role switches; they live in `app_settings` as
//! `role.<key>`, and the AF-020 settings endpoint never touches them. Each
//! real change writes one `setting_changed` audit row in the same
//! transaction.

use axum::{extract::State, http::StatusCode, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::api::coded_error::CodedError;
use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::AppState;
use crate::app_settings::{role_settings, role_settings_updated_at, set_bool};
use crate::audit;
use crate::authz::{self, Permission, RoleSwitch};

#[derive(Serialize)]
pub struct RoleSwitchState {
    pub key: &'static str,
    pub enabled: bool,
    pub default: bool,
    /// The role it narrows: `teacher`, or `supervisor` (phase 5; gates
    /// nothing yet).
    pub applies_to: &'static str,
    /// Last change; `null` while it has never been changed.
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
pub struct RoleSettingsResponse {
    pub switches: Vec<RoleSwitchState>,
}

#[derive(Deserialize)]
pub struct RoleSettingUpdate {
    pub key: String,
    pub enabled: bool,
}

/// Changing a switch is a platform setting (`AppSettings`, the super admin).
fn require_admin(auth: &AuthenticatedUser) -> Result<(), CodedError> {
    Ok(authz::require(auth.actor(), Permission::AppSettings)?)
}

/// AF-031 (plan 3.4, P6): reading the switches is for whoever manages users
/// (`users_manage`: platform staff too), so support can explain a refusal.
fn require_reader(auth: &AuthenticatedUser) -> Result<(), CodedError> {
    Ok(authz::require(auth.actor(), Permission::UsersManage)?)
}

async fn load(state: &AppState) -> Result<RoleSettingsResponse, CodedError> {
    let settings = role_settings(&state.db).await?;
    let changed = role_settings_updated_at(&state.db).await?;
    let switches = RoleSwitch::ALL
        .into_iter()
        .map(|sw| RoleSwitchState {
            key: sw.key(),
            enabled: settings.get(sw),
            default: sw.default_value(),
            applies_to: sw.applies_to(),
            updated_at: changed
                .iter()
                .find(|(k, _)| *k == sw.storage_key())
                .map(|(_, at)| *at),
        })
        .collect();
    Ok(RoleSettingsResponse { switches })
}

pub async fn get_role_settings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<RoleSettingsResponse>, CodedError> {
    require_reader(&auth)?;
    load(&state).await.map(Json)
}

/// Turns one switch on or off; answers with all of them. The same value
/// again is not a change (no write, no audit row). Unknown key: `400
/// unknown_key`.
pub async fn put_role_setting(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<RoleSettingUpdate>,
) -> Result<Json<RoleSettingsResponse>, CodedError> {
    require_admin(&auth)?;
    let switch = RoleSwitch::parse(req.key.trim())
        .ok_or(CodedError::new(StatusCode::BAD_REQUEST, "unknown_key"))?;
    let storage_key = switch.storage_key();

    let mut tx = state.db.begin().await?;
    // Serialises concurrent changes of the same switch, so `from` is exact.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(&storage_key)
        .execute(&mut *tx)
        .await?;
    let before = role_settings(&mut *tx).await?.get(switch);
    if before != req.enabled {
        set_bool(&mut *tx, &storage_key, req.enabled, auth.id).await?;
        audit::record(
            &mut tx,
            audit::Who::from(&auth),
            audit::Action::SettingChanged,
            audit::Target::setting(&storage_key),
            serde_json::json!({ "key": switch.key(), "from": before, "to": req.enabled }),
            audit::known_ip(ip),
        )
        .await?;
    }
    tx.commit().await?;
    load(&state).await.map(Json)
}
