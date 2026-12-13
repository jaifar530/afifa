// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-020: `GET/PUT /api/admin/settings` (admins only). Switches:
//! `male_registration_open` (AF-020, off by default) and
//! `university_email_check` (AF-024, on by default: students prove a
//! university e-mail at sign-up when their institution has domains). The typed
//! structs below are the whole contract: the AF-019 role switches (`role.*`
//! keys) are neither returned nor accepted here; they have their own endpoint
//! (`/api/admin/role-settings`).

use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::handlers::auth::StatusError;
use crate::api::AppState;
use crate::app_settings::{get_bool, male_registration_open, set_bool};
use crate::audit;
use crate::profile_policy::MALE_REGISTRATION_OPEN_KEY;
use crate::university_email;

#[derive(Serialize)]
pub struct AdminSettings {
    pub male_registration_open: bool,
    pub university_email_check: bool,
}

#[derive(Deserialize)]
pub struct AdminSettingsUpdate {
    #[serde(default)]
    pub male_registration_open: Option<bool>,
    #[serde(default)]
    pub university_email_check: Option<bool>,
}

fn require_admin(auth: &AuthenticatedUser) -> Result<(), StatusError> {
    Ok(crate::authz::require(auth.actor(), crate::authz::Permission::AppSettings)?)
}

fn server_error<E>(_: E) -> StatusError {
    StatusError::from(StatusCode::INTERNAL_SERVER_ERROR)
}

async fn load(state: &AppState) -> Result<AdminSettings, StatusError> {
    let open = male_registration_open(&state.db).await.map_err(server_error)?;
    let check = university_email::check_enabled(&state.db).await.map_err(server_error)?;
    Ok(AdminSettings {
        male_registration_open: open,
        university_email_check: check,
    })
}

pub async fn get_settings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<AdminSettings>, StatusError> {
    require_admin(&auth)?;
    load(&state).await.map(Json)
}

/// Stores one boolean switch; a real change writes one `setting_changed`
/// audit row (AF-019 phase 2) in the same transaction.
async fn change_switch(
    state: &AppState,
    auth: &AuthenticatedUser,
    ip: std::net::IpAddr,
    key: &'static str,
    default: bool,
    value: bool,
) -> Result<(), StatusError> {
    let mut tx = state.db.begin().await.map_err(server_error)?;
    // Serialises concurrent changes of the key, so `from` is exact.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(key)
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
    let before = get_bool(&mut *tx, key, default).await.map_err(server_error)?;
    if before != value {
        set_bool(&mut *tx, key, value, auth.id).await.map_err(server_error)?;
        audit::record(
            &mut tx,
            audit::Who::from(auth),
            audit::Action::SettingChanged,
            audit::Target::setting(key),
            serde_json::json!({ "key": key, "from": before, "to": value }),
            audit::known_ip(ip),
        )
        .await
        .map_err(server_error)?;
    }
    tx.commit().await.map_err(server_error)?;
    Ok(())
}

/// Changes the settings that are present in the body; answers with all of them.
pub async fn put_settings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<AdminSettingsUpdate>,
) -> Result<Json<AdminSettings>, StatusError> {
    require_admin(&auth)?;
    if let Some(open) = req.male_registration_open {
        change_switch(&state, &auth, ip, MALE_REGISTRATION_OPEN_KEY, false, open).await?;
    }
    if let Some(check) = req.university_email_check {
        change_switch(
            &state,
            &auth,
            ip,
            university_email::SETTING_KEY,
            university_email::SETTING_DEFAULT,
            check,
        )
        .await?;
    }
    load(&state).await.map(Json)
}
