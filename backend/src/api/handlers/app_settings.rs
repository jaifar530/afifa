// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-020: `GET/PUT /api/admin/settings` (admins only). Switches:
//! `male_registration_open` (AF-020, off by default) and
//! `university_email_check` (AF-024, on by default: students prove a
//! university e-mail at sign-up when their institution has domains); and
//! (AF-026) the support contact: on/off, WhatsApp number, e-mail; (AF-030)
//! `meet_delivery_enabled` (on by default: حلقات may be held on Google Meet
//! through a pasted link). The typed
//! structs below are the whole contract: the AF-019 role switches (`role.*`
//! keys) are neither returned nor accepted here; they have their own endpoint
//! (`/api/admin/role-settings`).
//! AF-026: `GET /api/support-contact` (public) returns only the support contact.
//!
//! AF-031 (plan 4.2, B3, B4): the page and the support contact need
//! `operations_settings` (super admins and platform staff); the three
//! platform-wide switches (with AF-030's `meet_delivery_enabled`, AF-038)
//! need `app_settings` (the super admin). A body that
//! touches a switch without `app_settings` is refused whole (`403
//! app_settings_required`), nothing written, also when its other fields are
//! valid. Each changed support field writes one `setting_changed` audit row
//! (`{key, from, to}`), as the switches do.
//!
//! AF-036 (build notes 1.2, D4): the reminder settings `reminder_a_enabled`,
//! `reminder_a_minutes` (60..1440, default 180), `reminder_b_enabled`,
//! `reminder_b_minutes` (5..60, default 15), super admin only like the other
//! platform switches; a wrong type or a value out of range is `400
//! invalid_setting` (with `field`) and nothing is written. The answer also
//! carries `email_month: {sent, budget}` (read only).
//!
//! AF-039 (AF-030 review L2): a change of `meet_delivery_enabled` runs the
//! live switch protocol on every running حلقة whose mode in effect changes.

use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::api::coded_error::CodedError;
use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::handlers::auth::StatusError;
use crate::api::AppState;
use crate::app_settings::{get_bool, male_registration_open, set_bool, set_string, support_contact};
use crate::audit;
use crate::profile_policy::MALE_REGISTRATION_OPEN_KEY;
use crate::support_contact::{
    normalize_email, normalize_whatsapp, PublicSupportContact, SUPPORT_EMAIL_KEY, SUPPORT_ENABLED_KEY,
    SUPPORT_WHATSAPP_KEY,
};
use crate::university_email;

#[derive(Serialize)]
pub struct AdminSettings {
    pub male_registration_open: bool,
    pub university_email_check: bool,
    /// AF-026: show the support button and contact values to visitors.
    pub support_enabled: bool,
    /// AF-026: digits with the country code (`wa.me` format); empty when not set.
    pub support_whatsapp: String,
    /// AF-026: empty when not set.
    pub support_email: String,
    /// AF-030: حلقات may be held on Google Meet (pasted link). Off: every
    /// حلقة behaves as the Afifa room and the Meet choice is refused.
    pub meet_delivery_enabled: bool,
    // ── AF-036: reminders before each online حلقة (super admin) ──
    /// Stage A on, and how many minutes before (60..1440, default 180).
    pub reminder_a_enabled: bool,
    pub reminder_a_minutes: i64,
    /// Stage B on, and how many minutes before (5..60, default 15).
    pub reminder_b_enabled: bool,
    pub reminder_b_minutes: i64,
    /// Read only: e-mails counted since the 1st of the Muscat month, and
    /// `EMAIL_MONTHLY_BUDGET`.
    pub email_month: EmailMonth,
    /// AF-035 (build notes 1.2): the Google switches, one flattened block.
    #[serde(flatten)]
    pub google: crate::google::settings::GoogleSettings,
}

/// AF-036: `email_month` of `GET /api/admin/settings`.
#[derive(Serialize)]
pub struct EmailMonth {
    pub sent: u32,
    pub budget: u32,
}

#[derive(Deserialize)]
pub struct AdminSettingsUpdate {
    #[serde(default)]
    pub male_registration_open: Option<bool>,
    #[serde(default)]
    pub university_email_check: Option<bool>,
    #[serde(default)]
    pub support_enabled: Option<bool>,
    /// An empty string clears the number.
    #[serde(default)]
    pub support_whatsapp: Option<String>,
    /// An empty string clears the address.
    #[serde(default)]
    pub support_email: Option<String>,
    #[serde(default)]
    pub meet_delivery_enabled: Option<bool>,
    // ── AF-036 (read as JSON values, so a wrong type is `400
    // invalid_setting` like a value out of range) ──
    #[serde(default)]
    pub reminder_a_enabled: Option<serde_json::Value>,
    #[serde(default)]
    pub reminder_a_minutes: Option<serde_json::Value>,
    #[serde(default)]
    pub reminder_b_enabled: Option<serde_json::Value>,
    #[serde(default)]
    pub reminder_b_minutes: Option<serde_json::Value>,
    /// AF-035: the Google switches (super admin), one flattened block.
    #[serde(flatten)]
    pub google: crate::google::settings::GoogleSettingsUpdate,
}

impl AdminSettingsUpdate {
    /// AF-036: the body touches a reminder setting.
    fn touches_reminders(&self) -> bool {
        self.reminder_a_enabled.is_some()
            || self.reminder_a_minutes.is_some()
            || self.reminder_b_enabled.is_some()
            || self.reminder_b_minutes.is_some()
    }
}

/// AF-036: `400 invalid_setting`.
pub const INVALID_SETTING: &str = "invalid_setting";

/// AF-031: the page and the support contact (`operations_settings`).
fn require_operations(auth: &AuthenticatedUser) -> Result<(), CodedError> {
    Ok(crate::authz::require(auth.actor(), crate::authz::Permission::OperationsSettings)?)
}

/// AF-031 (B3): the code of a body that changes a platform-wide switch
/// without `app_settings`.
pub const APP_SETTINGS_REQUIRED: &str = "app_settings_required";

fn server_error<E>(_: E) -> StatusError {
    StatusError::from(StatusCode::INTERNAL_SERVER_ERROR)
}

async fn load(state: &AppState) -> Result<AdminSettings, StatusError> {
    let open = male_registration_open(&state.db).await.map_err(server_error)?;
    let check = university_email::check_enabled(&state.db).await.map_err(server_error)?;
    let (support_enabled, whatsapp, email) = support_contact(&state.db).await.map_err(server_error)?;
    let meet = crate::join_link::meet_delivery_enabled(&state.db).await.map_err(server_error)?;
    let reminders = crate::notifications::reminders::load_settings(&state.db).await.map_err(server_error)?;
    let (month_sent, month_budget) =
        crate::notifications::reminders::month_count(&state.db, &state.config, chrono::Utc::now())
            .await
            .map_err(server_error)?;
    let google = crate::google::settings::load(&state.db).await.map_err(server_error)?;
    Ok(AdminSettings {
        male_registration_open: open,
        university_email_check: check,
        support_enabled,
        support_whatsapp: whatsapp.unwrap_or_default(),
        support_email: email.unwrap_or_default(),
        meet_delivery_enabled: meet,
        reminder_a_enabled: reminders.a_enabled,
        reminder_a_minutes: reminders.a_minutes,
        reminder_b_enabled: reminders.b_enabled,
        reminder_b_minutes: reminders.b_minutes,
        email_month: EmailMonth {
            sent: month_sent,
            budget: month_budget,
        },
        google,
    })
}

pub async fn get_settings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<AdminSettings>, CodedError> {
    require_operations(&auth)?;
    Ok(load(&state).await.map(Json)?)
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

/// AF-030's Meet switch ([`change_switch`] for its key), plus review L2
/// (AF-035 build notes D6): a real change runs the switch protocol on every
/// running حلقة whose mode in effect changes with it (notice, and towards
/// Meet the grace close), in the same transaction as the setting.
async fn change_meet_delivery(
    state: &AppState,
    auth: &AuthenticatedUser,
    ip: std::net::IpAddr,
    on: bool,
) -> Result<(), StatusError> {
    let key = crate::join_link::MEET_DELIVERY_KEY;
    let mut tx = state.db.begin().await.map_err(server_error)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(key)
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
    let before = get_bool(&mut *tx, key, crate::join_link::MEET_DELIVERY_DEFAULT)
        .await
        .map_err(server_error)?;
    let mut moved = Vec::new();
    if before != on {
        set_bool(&mut *tx, key, on, auth.id).await.map_err(server_error)?;
        audit::record(
            &mut tx,
            audit::Who::from(auth),
            audit::Action::SettingChanged,
            audit::Target::setting(key),
            serde_json::json!({ "key": key, "from": before, "to": on }),
            audit::known_ip(ip),
        )
        .await
        .map_err(server_error)?;
        moved = crate::join_link::switch::admin_switch_changed(
            &mut tx,
            audit::Who::from(auth),
            audit::known_ip(ip),
            auth.id,
            on,
        )
        .await
        .map_err(server_error)?;
    }
    tx.commit().await.map_err(server_error)?;
    crate::join_link::switch::after_admin_switch(state, &moved).await;
    Ok(())
}

/// Changes the settings that are present in the body; answers with all of them.
/// The number and address are checked first, so a refused value changes nothing:
/// `400 {"error": "invalid_whatsapp" | "invalid_email"}`.
pub async fn put_settings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<AdminSettingsUpdate>,
) -> Result<Json<AdminSettings>, CodedError> {
    require_operations(&auth)?;
    // AF-031 (B3): checked for the whole body before anything is written.
    // AF-038: AF-030's `meet_delivery_enabled` is a platform-wide switch too
    // (AF-031 plan 2: the Meet switches stay with the super admin).
    let touches_switch = req.male_registration_open.is_some()
        || req.university_email_check.is_some()
        || req.meet_delivery_enabled.is_some()
        || req.touches_reminders()
        // AF-035: every Google setting is a platform-wide switch.
        || req.google.touches();
    if touches_switch && !auth.can(crate::authz::Permission::AppSettings) {
        return Err(CodedError::new(StatusCode::FORBIDDEN, APP_SETTINGS_REQUIRED));
    }
    // AF-035: out-of-range values refuse the whole body before any write.
    req.google
        .validate()
        .map_err(|code| StatusError::new(StatusCode::BAD_REQUEST, code))?;
    let whatsapp = match req.support_whatsapp.as_deref() {
        Some(v) => Some(normalize_whatsapp(v).map_err(|code| StatusError::new(StatusCode::BAD_REQUEST, code))?),
        None => None,
    };
    let email = match req.support_email.as_deref() {
        Some(v) => Some(normalize_email(v).map_err(|code| StatusError::new(StatusCode::BAD_REQUEST, code))?),
        None => None,
    };
    // AF-036: checked before anything is written.
    let reminder_changes = reminder_changes(&req)?;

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
    if let Some(on) = req.meet_delivery_enabled {
        change_meet_delivery(&state, &auth, ip, on).await?;
    }
    if !reminder_changes.is_empty() {
        change_reminders(&state, &auth, ip, &reminder_changes).await?;
    }
    if req.google.touches() {
        crate::google::settings::apply(&state.db, &auth, ip, &req.google)
            .await
            .map_err(server_error)?;
    }
    if req.support_enabled.is_some() || whatsapp.is_some() || email.is_some() {
        change_support_contact(&state, &auth, ip, req.support_enabled, whatsapp, email).await?;
        tracing::info!(admin = %auth.id, "support contact changed");
    }
    Ok(load(&state).await.map(Json)?)
}

/// AF-036: one reminder setting asked for (key, new value).
type ReminderChange = (&'static str, serde_json::Value);

/// AF-036: the reminder settings of the body, checked: switches are
/// booleans, minutes whole numbers in their range (`400 invalid_setting`
/// otherwise; nothing is written).
fn reminder_changes(req: &AdminSettingsUpdate) -> Result<Vec<ReminderChange>, CodedError> {
    use crate::notifications::reminders::{minutes_valid, KEY_A_ENABLED, KEY_A_MINUTES, KEY_B_ENABLED, KEY_B_MINUTES};
    let invalid = |key: &'static str| CodedError::new(StatusCode::BAD_REQUEST, INVALID_SETTING).with("field", key);
    let mut out = Vec::new();
    for (key, value) in [(KEY_A_ENABLED, &req.reminder_a_enabled), (KEY_B_ENABLED, &req.reminder_b_enabled)] {
        if let Some(v) = value {
            let on = v.as_bool().ok_or_else(|| invalid(key))?;
            out.push((key, serde_json::Value::Bool(on)));
        }
    }
    for (key, value) in [(KEY_A_MINUTES, &req.reminder_a_minutes), (KEY_B_MINUTES, &req.reminder_b_minutes)] {
        if let Some(v) = value {
            let n = v.as_i64().filter(|n| minutes_valid(key, *n)).ok_or_else(|| invalid(key))?;
            out.push((key, serde_json::Value::from(n)));
        }
    }
    Ok(out)
}

/// AF-036: writes the reminder settings and one `setting_changed` row
/// (`{key, from, to}`) per value that really changes, in one transaction
/// (one advisory lock for the four keys, so `from` is exact).
async fn change_reminders(
    state: &AppState,
    auth: &AuthenticatedUser,
    ip: std::net::IpAddr,
    changes: &[ReminderChange],
) -> Result<(), StatusError> {
    use crate::notifications::reminders::{self, KEY_A_ENABLED, KEY_A_MINUTES, KEY_B_ENABLED};
    let mut tx = state.db.begin().await.map_err(server_error)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('reminder_settings'))")
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
    let before = reminders::load_settings(&mut *tx).await.map_err(server_error)?;
    for (key, to) in changes {
        let from = match *key {
            KEY_A_ENABLED => serde_json::Value::Bool(before.a_enabled),
            KEY_B_ENABLED => serde_json::Value::Bool(before.b_enabled),
            KEY_A_MINUTES => serde_json::Value::from(before.a_minutes),
            _ => serde_json::Value::from(before.b_minutes),
        };
        if from == *to {
            continue;
        }
        match to {
            serde_json::Value::Bool(on) => set_bool(&mut *tx, key, *on, auth.id).await.map_err(server_error)?,
            n => reminders::set_minutes(&mut *tx, key, n.as_i64().unwrap_or_default(), auth.id)
                .await
                .map_err(server_error)?,
        }
        audit::record(
            &mut tx,
            audit::Who::from(auth),
            audit::Action::SettingChanged,
            audit::Target::setting(key),
            serde_json::json!({ "key": key, "from": from, "to": to }),
            audit::known_ip(ip),
        )
        .await
        .map_err(server_error)?;
    }
    tx.commit().await.map_err(server_error)?;
    Ok(())
}

/// AF-031 (B4): writes the support fields present (`Some`; an inner `None`
/// clears a text) and one `setting_changed` row `{key, from, to}` per field
/// whose value really changes, in one transaction. The three keys are
/// serialised by one advisory lock, so `from` is exact.
async fn change_support_contact(
    state: &AppState,
    auth: &AuthenticatedUser,
    ip: std::net::IpAddr,
    enabled: Option<bool>,
    whatsapp: Option<Option<String>>,
    email: Option<Option<String>>,
) -> Result<(), StatusError> {
    let mut tx = state.db.begin().await.map_err(server_error)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('support_contact'))")
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
    let (was_enabled, was_whatsapp, was_email) = support_contact(&mut *tx).await.map_err(server_error)?;
    let mut changes: Vec<(&'static str, serde_json::Value, serde_json::Value)> = Vec::new();
    if let Some(on) = enabled {
        set_bool(&mut *tx, SUPPORT_ENABLED_KEY, on, auth.id).await.map_err(server_error)?;
        if on != was_enabled {
            changes.push((SUPPORT_ENABLED_KEY, was_enabled.into(), on.into()));
        }
    }
    if let Some(v) = &whatsapp {
        set_string(&mut *tx, SUPPORT_WHATSAPP_KEY, v.as_deref(), auth.id).await.map_err(server_error)?;
        if *v != was_whatsapp {
            changes.push((SUPPORT_WHATSAPP_KEY, was_whatsapp.clone().into(), v.clone().into()));
        }
    }
    if let Some(v) = &email {
        set_string(&mut *tx, SUPPORT_EMAIL_KEY, v.as_deref(), auth.id).await.map_err(server_error)?;
        if *v != was_email {
            changes.push((SUPPORT_EMAIL_KEY, was_email.clone().into(), v.clone().into()));
        }
    }
    for (key, from, to) in changes {
        audit::record(
            &mut tx,
            audit::Who::from(auth),
            audit::Action::SettingChanged,
            audit::Target::setting(key),
            serde_json::json!({ "key": key, "from": from, "to": to }),
            audit::known_ip(ip),
        )
        .await
        .map_err(server_error)?;
    }
    tx.commit().await.map_err(server_error)?;
    Ok(())
}

/// AF-026: the support contact for visitors, nothing else. Empty (both `null`)
/// while the switch is off or when the settings cannot be read.
pub async fn public_support_contact(State(state): State<AppState>) -> Json<PublicSupportContact> {
    let (enabled, whatsapp, email) = support_contact(&state.db).await.unwrap_or((false, None, None));
    Json(PublicSupportContact::from_settings(enabled, whatsapp, email))
}
