// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-020: `GET/PUT /api/admin/settings` (admins only). For now one switch:
//! `male_registration_open`. The typed structs below are the whole contract:
//! the AF-019 role switches (`role.*` keys) are neither returned nor
//! accepted here; they have their own endpoint (`/api/admin/role-settings`).

use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::handlers::auth::StatusError;
use crate::api::AppState;
use crate::app_settings::{male_registration_open, set_bool};
use crate::audit;
use crate::profile_policy::MALE_REGISTRATION_OPEN_KEY;

#[derive(Serialize)]
pub struct AdminSettings {
    pub male_registration_open: bool,
}

#[derive(Deserialize)]
pub struct AdminSettingsUpdate {
    #[serde(default)]
    pub male_registration_open: Option<bool>,
}

fn require_admin(auth: &AuthenticatedUser) -> Result<(), StatusError> {
    Ok(crate::authz::require(auth.actor(), crate::authz::Permission::AppSettings)?)
}

async fn load(state: &AppState) -> Result<AdminSettings, StatusError> {
    let open = male_registration_open(&state.db)
        .await
        .map_err(|_| StatusError::from(StatusCode::INTERNAL_SERVER_ERROR))?;
    Ok(AdminSettings { male_registration_open: open })
}

pub async fn get_settings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<AdminSettings>, StatusError> {
    require_admin(&auth)?;
    load(&state).await.map(Json)
}

/// Changes the settings that are present in the body; answers with all of them.
/// A real change writes one `setting_changed` audit row (AF-019 phase 2).
pub async fn put_settings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<AdminSettingsUpdate>,
) -> Result<Json<AdminSettings>, StatusError> {
    require_admin(&auth)?;
    if let Some(open) = req.male_registration_open {
        let server_error = |_| StatusError::from(StatusCode::INTERNAL_SERVER_ERROR);
        let mut tx = state.db.begin().await.map_err(server_error)?;
        // Serialises concurrent changes of the key, so `from` is exact.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(MALE_REGISTRATION_OPEN_KEY)
            .execute(&mut *tx)
            .await
            .map_err(server_error)?;
        let before = male_registration_open(&mut *tx).await.map_err(server_error)?;
        if before != open {
            set_bool(&mut *tx, MALE_REGISTRATION_OPEN_KEY, open, auth.id)
                .await
                .map_err(server_error)?;
            audit::record(
                &mut tx,
                audit::Who::from(&auth),
                audit::Action::SettingChanged,
                audit::Target::setting(MALE_REGISTRATION_OPEN_KEY),
                serde_json::json!({ "key": MALE_REGISTRATION_OPEN_KEY, "from": before, "to": open }),
                audit::known_ip(ip),
            )
            .await
            .map_err(server_error)?;
        }
        tx.commit().await.map_err(server_error)?;
    }
    load(&state).await.map(Json)
}
