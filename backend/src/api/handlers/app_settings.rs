// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-020: `GET/PUT /api/admin/settings` (admins only). For now one switch:
//! `male_registration_open`.

use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::api::extractors::AuthenticatedUser;
use crate::api::handlers::auth::StatusError;
use crate::api::AppState;
use crate::app_settings::{male_registration_open, set_bool};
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
    if auth.role != "admin" {
        return Err(StatusCode::FORBIDDEN.into());
    }
    Ok(())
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
pub async fn put_settings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<AdminSettingsUpdate>,
) -> Result<Json<AdminSettings>, StatusError> {
    require_admin(&auth)?;
    if let Some(open) = req.male_registration_open {
        set_bool(&state.db, MALE_REGISTRATION_OPEN_KEY, open, auth.id)
            .await
            .map_err(|_| StatusError::from(StatusCode::INTERNAL_SERVER_ERROR))?;
        tracing::info!(admin = %auth.id, open, "male_registration_open changed");
    }
    load(&state).await.map(Json)
}
