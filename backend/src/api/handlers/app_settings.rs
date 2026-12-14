// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-020: `GET/PUT /api/admin/settings` (admins only): the male registration
//! switch, and (AF-026) the support contact: on/off, WhatsApp number, e-mail.
//! AF-026: `GET /api/support-contact` (public) returns only the support contact.

use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::api::extractors::AuthenticatedUser;
use crate::api::handlers::auth::StatusError;
use crate::api::AppState;
use crate::app_settings::{male_registration_open, set_bool, set_string, support_contact};
use crate::profile_policy::MALE_REGISTRATION_OPEN_KEY;
use crate::support_contact::{
    normalize_email, normalize_whatsapp, PublicSupportContact, SUPPORT_EMAIL_KEY, SUPPORT_ENABLED_KEY,
    SUPPORT_WHATSAPP_KEY,
};

#[derive(Serialize)]
pub struct AdminSettings {
    pub male_registration_open: bool,
    /// AF-026: show the support button and contact values to visitors.
    pub support_enabled: bool,
    /// AF-026: digits with the country code (`wa.me` format); empty when not set.
    pub support_whatsapp: String,
    /// AF-026: empty when not set.
    pub support_email: String,
}

#[derive(Deserialize)]
pub struct AdminSettingsUpdate {
    #[serde(default)]
    pub male_registration_open: Option<bool>,
    #[serde(default)]
    pub support_enabled: Option<bool>,
    /// An empty string clears the number.
    #[serde(default)]
    pub support_whatsapp: Option<String>,
    /// An empty string clears the address.
    #[serde(default)]
    pub support_email: Option<String>,
}

fn require_admin(auth: &AuthenticatedUser) -> Result<(), StatusError> {
    if auth.role != "admin" {
        return Err(StatusCode::FORBIDDEN.into());
    }
    Ok(())
}

fn server_error<E>(_: E) -> StatusError {
    StatusError::from(StatusCode::INTERNAL_SERVER_ERROR)
}

async fn load(state: &AppState) -> Result<AdminSettings, StatusError> {
    let open = male_registration_open(&state.db).await.map_err(server_error)?;
    let (support_enabled, whatsapp, email) = support_contact(&state.db).await.map_err(server_error)?;
    Ok(AdminSettings {
        male_registration_open: open,
        support_enabled,
        support_whatsapp: whatsapp.unwrap_or_default(),
        support_email: email.unwrap_or_default(),
    })
}

pub async fn get_settings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<AdminSettings>, StatusError> {
    require_admin(&auth)?;
    load(&state).await.map(Json)
}

/// Changes the settings that are present in the body; answers with all of them.
/// The number and address are checked first, so a refused value changes nothing:
/// `400 {"error": "invalid_whatsapp" | "invalid_email"}`.
pub async fn put_settings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<AdminSettingsUpdate>,
) -> Result<Json<AdminSettings>, StatusError> {
    require_admin(&auth)?;
    let whatsapp = match req.support_whatsapp.as_deref() {
        Some(v) => Some(normalize_whatsapp(v).map_err(|code| StatusError::new(StatusCode::BAD_REQUEST, code))?),
        None => None,
    };
    let email = match req.support_email.as_deref() {
        Some(v) => Some(normalize_email(v).map_err(|code| StatusError::new(StatusCode::BAD_REQUEST, code))?),
        None => None,
    };

    let mut tx = state.db.begin().await.map_err(server_error)?;
    if let Some(open) = req.male_registration_open {
        set_bool(&mut *tx, MALE_REGISTRATION_OPEN_KEY, open, auth.id).await.map_err(server_error)?;
        tracing::info!(admin = %auth.id, open, "male_registration_open changed");
    }
    if let Some(enabled) = req.support_enabled {
        set_bool(&mut *tx, SUPPORT_ENABLED_KEY, enabled, auth.id).await.map_err(server_error)?;
    }
    if let Some(v) = &whatsapp {
        set_string(&mut *tx, SUPPORT_WHATSAPP_KEY, v.as_deref(), auth.id).await.map_err(server_error)?;
    }
    if let Some(v) = &email {
        set_string(&mut *tx, SUPPORT_EMAIL_KEY, v.as_deref(), auth.id).await.map_err(server_error)?;
    }
    tx.commit().await.map_err(server_error)?;
    if req.support_enabled.is_some() || whatsapp.is_some() || email.is_some() {
        tracing::info!(admin = %auth.id, "support contact changed");
    }
    load(&state).await.map(Json)
}

/// AF-026: the support contact for visitors, nothing else. Empty (both `null`)
/// while the switch is off or when the settings cannot be read.
pub async fn public_support_contact(State(state): State<AppState>) -> Json<PublicSupportContact> {
    let (enabled, whatsapp, email) = support_contact(&state.db).await.unwrap_or((false, None, None));
    Json(PublicSupportContact::from_settings(enabled, whatsapp, email))
}
