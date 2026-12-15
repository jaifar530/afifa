// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 (plan 5.7, build notes 1.2): the super admin's Google switches,
//! kept in `app_settings` with code defaults (no rows needed).
//!
//! They are read and changed through `GET/PUT /api/admin/settings` (one
//! flattened block, [`GoogleSettings`] and [`GoogleSettingsUpdate`]); the list
//! of test accounts has its own call (`PUT /api/admin/google/testers`). Every
//! real change writes one `setting_changed` audit row `{key, from, to}`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::api::extractors::AuthenticatedUser;
use crate::app_settings;
use crate::audit;

pub const MEET_AUTO_MODE_KEY: &str = "meet_auto_mode";
pub const CALENDAR_SYNC_MODE_KEY: &str = "calendar_sync_mode";
pub const GOOGLE_TESTERS_KEY: &str = "google_testers";
pub const GOOGLE_VERIFIED_KEY: &str = "google_verified";
pub const GOOGLE_CAP_GUARD_LIFTED_KEY: &str = "google_cap_guard_lifted";
pub const MEET_REST_ACCESS_KEY: &str = "meet_rest_access";
pub const MEET_ATTENDANCE_ENABLED_KEY: &str = "meet_attendance_enabled";
pub const MEET_ATTENDANCE_AUTO_CLOSE_HOURS_KEY: &str = "meet_attendance_auto_close_hours";
pub const MEET_SELF_CONFIRM_ABSENT_KEY: &str = "meet_self_confirm_absent";
/// The calendar worker's count of events Google gave a Meet conference that
/// Afifa then cleared (plan 6, step 2). A counter, not a switch.
pub const CALENDAR_MEET_CLEARED_KEY: &str = "calendar_meet_cleared";

/// The three positions of `meet_auto_mode` and `calendar_sync_mode`.
pub const MODES: [&str; 3] = ["off", "testers", "on"];
pub const MODE_OFF: &str = "off";
pub const MODE_TESTERS: &str = "testers";
pub const MODE_ON: &str = "on";
pub const MEET_AUTO_MODE_DEFAULT: &str = MODE_OFF;
/// D3: Calendar shows only to the test accounts until the owner widens it
/// (the `.env` `GOOGLE_CALENDAR_ENABLED` stays the master switch).
pub const CALENDAR_SYNC_MODE_DEFAULT: &str = MODE_TESTERS;

/// D1: the room's state between حلقات. `none`: never closed.
pub const REST_ACCESS: [&str; 3] = ["TRUSTED", "RESTRICTED", "none"];
pub const REST_ACCESS_NONE: &str = "none";
pub const MEET_REST_ACCESS_DEFAULT: &str = "TRUSTED";

pub const MEET_ATTENDANCE_ENABLED_DEFAULT: bool = true;
pub const AUTO_CLOSE_HOURS_DEFAULT: i64 = 48;
pub const AUTO_CLOSE_HOURS_MAX: i64 = 720;
pub const MEET_SELF_CONFIRM_ABSENT_DEFAULT: bool = true;

/// The refusal of a value out of range (build notes 1.2).
pub const INVALID_SETTING: &str = "invalid_setting";

/// AF-035's settings as `GET /api/admin/settings` returns them (flattened
/// into its answer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GoogleSettings {
    pub meet_auto_mode: String,
    pub calendar_sync_mode: String,
    pub google_verified: bool,
    pub google_cap_guard_lifted: bool,
    pub meet_rest_access: String,
    pub meet_attendance_enabled: bool,
    pub meet_attendance_auto_close_hours: i64,
    pub meet_self_confirm_absent: bool,
}

impl Default for GoogleSettings {
    fn default() -> Self {
        Self {
            meet_auto_mode: MEET_AUTO_MODE_DEFAULT.into(),
            calendar_sync_mode: CALENDAR_SYNC_MODE_DEFAULT.into(),
            google_verified: false,
            google_cap_guard_lifted: false,
            meet_rest_access: MEET_REST_ACCESS_DEFAULT.into(),
            meet_attendance_enabled: MEET_ATTENDANCE_ENABLED_DEFAULT,
            meet_attendance_auto_close_hours: AUTO_CLOSE_HOURS_DEFAULT,
            meet_self_confirm_absent: MEET_SELF_CONFIRM_ABSENT_DEFAULT,
        }
    }
}

impl GoogleSettings {
    /// The access type a room rests in between حلقات; `None` for `none`.
    pub fn rest_access(&self) -> Option<&str> {
        (self.meet_rest_access != REST_ACCESS_NONE).then_some(self.meet_rest_access.as_str())
    }
}

/// The part of `PUT /api/admin/settings` that is AF-035's (flattened into its
/// body). Every field is a platform-wide switch: the super admin only.
#[derive(Debug, Default, Deserialize)]
pub struct GoogleSettingsUpdate {
    #[serde(default)]
    pub meet_auto_mode: Option<String>,
    #[serde(default)]
    pub calendar_sync_mode: Option<String>,
    #[serde(default)]
    pub google_verified: Option<bool>,
    #[serde(default)]
    pub google_cap_guard_lifted: Option<bool>,
    #[serde(default)]
    pub meet_rest_access: Option<String>,
    #[serde(default)]
    pub meet_attendance_enabled: Option<bool>,
    #[serde(default)]
    pub meet_attendance_auto_close_hours: Option<i64>,
    #[serde(default)]
    pub meet_self_confirm_absent: Option<bool>,
}

impl GoogleSettingsUpdate {
    /// Does the body change any of these settings?
    pub fn touches(&self) -> bool {
        self.meet_auto_mode.is_some()
            || self.calendar_sync_mode.is_some()
            || self.google_verified.is_some()
            || self.google_cap_guard_lifted.is_some()
            || self.meet_rest_access.is_some()
            || self.meet_attendance_enabled.is_some()
            || self.meet_attendance_auto_close_hours.is_some()
            || self.meet_self_confirm_absent.is_some()
    }

    /// Every value in range, before anything is written: `Err(invalid_setting)`.
    pub fn validate(&self) -> Result<(), &'static str> {
        let in_list = |v: &Option<String>, list: &[&str]| {
            v.as_deref().map(|v| list.contains(&v)).unwrap_or(true)
        };
        if !in_list(&self.meet_auto_mode, &MODES)
            || !in_list(&self.calendar_sync_mode, &MODES)
            || !in_list(&self.meet_rest_access, &REST_ACCESS)
        {
            return Err(INVALID_SETTING);
        }
        if let Some(h) = self.meet_attendance_auto_close_hours {
            if !(0..=AUTO_CLOSE_HOURS_MAX).contains(&h) {
                return Err(INVALID_SETTING);
            }
        }
        Ok(())
    }

    /// The `(key, new value)` pairs the body sets.
    fn changes(&self) -> Vec<(&'static str, Value)> {
        let mut out: Vec<(&'static str, Value)> = Vec::new();
        if let Some(v) = &self.meet_auto_mode {
            out.push((MEET_AUTO_MODE_KEY, json!(v)));
        }
        if let Some(v) = &self.calendar_sync_mode {
            out.push((CALENDAR_SYNC_MODE_KEY, json!(v)));
        }
        if let Some(v) = self.google_verified {
            out.push((GOOGLE_VERIFIED_KEY, json!(v)));
        }
        if let Some(v) = self.google_cap_guard_lifted {
            out.push((GOOGLE_CAP_GUARD_LIFTED_KEY, json!(v)));
        }
        if let Some(v) = &self.meet_rest_access {
            out.push((MEET_REST_ACCESS_KEY, json!(v)));
        }
        if let Some(v) = self.meet_attendance_enabled {
            out.push((MEET_ATTENDANCE_ENABLED_KEY, json!(v)));
        }
        if let Some(v) = self.meet_attendance_auto_close_hours {
            out.push((MEET_ATTENDANCE_AUTO_CLOSE_HOURS_KEY, json!(v)));
        }
        if let Some(v) = self.meet_self_confirm_absent {
            out.push((MEET_SELF_CONFIRM_ABSENT_KEY, json!(v)));
        }
        out
    }
}

const ALL_KEYS: [&str; 8] = [
    MEET_AUTO_MODE_KEY,
    CALENDAR_SYNC_MODE_KEY,
    GOOGLE_VERIFIED_KEY,
    GOOGLE_CAP_GUARD_LIFTED_KEY,
    MEET_REST_ACCESS_KEY,
    MEET_ATTENDANCE_ENABLED_KEY,
    MEET_ATTENDANCE_AUTO_CLOSE_HOURS_KEY,
    MEET_SELF_CONFIRM_ABSENT_KEY,
];

fn pick(list: &[&'static str], v: Option<&Value>, default: &'static str) -> String {
    v.and_then(Value::as_str)
        .and_then(|s| list.iter().find(|a| **a == s))
        .copied()
        .unwrap_or(default)
        .to_string()
}

/// All of AF-035's settings in one query; a missing or malformed row is its
/// default.
pub async fn load<'e, E>(db: E) -> Result<GoogleSettings, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let rows: Vec<(String, Value)> =
        sqlx::query_as("SELECT key, value FROM app_settings WHERE key = ANY($1)")
            .bind(ALL_KEYS)
            .fetch_all(db)
            .await?;
    let get = |k: &str| rows.iter().find(|(key, _)| key == k).map(|(_, v)| v);
    let d = GoogleSettings::default();
    let hours = get(MEET_ATTENDANCE_AUTO_CLOSE_HOURS_KEY)
        .and_then(Value::as_i64)
        .filter(|h| (0..=AUTO_CLOSE_HOURS_MAX).contains(h))
        .unwrap_or(d.meet_attendance_auto_close_hours);
    Ok(GoogleSettings {
        meet_auto_mode: pick(&MODES, get(MEET_AUTO_MODE_KEY), MEET_AUTO_MODE_DEFAULT),
        calendar_sync_mode: pick(
            &MODES,
            get(CALENDAR_SYNC_MODE_KEY),
            CALENDAR_SYNC_MODE_DEFAULT,
        ),
        google_verified: get(GOOGLE_VERIFIED_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(d.google_verified),
        google_cap_guard_lifted: get(GOOGLE_CAP_GUARD_LIFTED_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(d.google_cap_guard_lifted),
        meet_rest_access: pick(
            &REST_ACCESS,
            get(MEET_REST_ACCESS_KEY),
            MEET_REST_ACCESS_DEFAULT,
        ),
        meet_attendance_enabled: get(MEET_ATTENDANCE_ENABLED_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(d.meet_attendance_enabled),
        meet_attendance_auto_close_hours: hours,
        meet_self_confirm_absent: get(MEET_SELF_CONFIRM_ABSENT_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(d.meet_self_confirm_absent),
    })
}

/// The test accounts (`google_testers`, a JSON array of user ids).
pub async fn testers<'e, E>(db: E) -> Result<Vec<Uuid>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let value: Option<Value> = sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
        .bind(GOOGLE_TESTERS_KEY)
        .fetch_optional(db)
        .await?;
    Ok(parse_testers(value.as_ref()))
}

fn parse_testers(value: Option<&Value>) -> Vec<Uuid> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str().and_then(|s| Uuid::parse_str(s).ok()))
                .collect()
        })
        .unwrap_or_default()
}

/// Does a switch in this position let this user in?
pub fn mode_allows(mode: &str, user: Uuid, testers: &[Uuid]) -> bool {
    match mode {
        MODE_ON => true,
        MODE_TESTERS => testers.contains(&user),
        _ => false,
    }
}

/// Writes the settings the body sets (validated first by the caller), one
/// `setting_changed` row per real change, in one transaction serialised by
/// one advisory lock so `from` is exact.
pub async fn apply(
    db: &sqlx::PgPool,
    auth: &AuthenticatedUser,
    ip: std::net::IpAddr,
    update: &GoogleSettingsUpdate,
) -> Result<(), sqlx::Error> {
    let changes = update.changes();
    if changes.is_empty() {
        return Ok(());
    }
    let mut tx = db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('google_settings'))")
        .execute(&mut *tx)
        .await?;
    let before = load(&mut *tx).await?;
    let before = serde_json::to_value(&before).unwrap_or(Value::Null);
    for (key, value) in changes {
        let from = before.get(key).cloned().unwrap_or(Value::Null);
        if from == value {
            continue;
        }
        app_settings::set_json(&mut *tx, key, value.clone(), Some(auth.id)).await?;
        audit::record(
            &mut tx,
            audit::Who::from(auth),
            audit::Action::SettingChanged,
            audit::Target::setting(key),
            json!({ "key": key, "from": from, "to": value }),
            audit::known_ip(ip),
        )
        .await?;
    }
    tx.commit().await
}

/// `PUT /api/admin/google/testers`: replaces the list (ids deduplicated, in
/// the given order). Unknown ids are refused by the caller first. One
/// `setting_changed` row when the set of ids really changes.
pub async fn set_testers(
    db: &sqlx::PgPool,
    auth: &AuthenticatedUser,
    ip: std::net::IpAddr,
    ids: &[Uuid],
) -> Result<(), sqlx::Error> {
    let mut seen = BTreeSet::new();
    let ids: Vec<Uuid> = ids.iter().copied().filter(|id| seen.insert(*id)).collect();
    let mut tx = db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('google_settings'))")
        .execute(&mut *tx)
        .await?;
    let before = testers(&mut *tx).await?;
    let same = before.len() == ids.len() && before.iter().all(|id| ids.contains(id));
    let value = json!(ids.iter().map(Uuid::to_string).collect::<Vec<_>>());
    app_settings::set_json(&mut *tx, GOOGLE_TESTERS_KEY, value.clone(), Some(auth.id)).await?;
    if !same {
        audit::record(
            &mut tx,
            audit::Who::from(auth),
            audit::Action::SettingChanged,
            audit::Target::setting(GOOGLE_TESTERS_KEY),
            json!({
                "key": GOOGLE_TESTERS_KEY,
                "from": before.iter().map(Uuid::to_string).collect::<Vec<_>>(),
                "to": value,
            }),
            audit::known_ip(ip),
        )
        .await?;
    }
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_build_notes() {
        let d = GoogleSettings::default();
        assert_eq!(d.meet_auto_mode, "off");
        assert_eq!(d.calendar_sync_mode, "testers");
        assert!(!d.google_verified);
        assert!(!d.google_cap_guard_lifted);
        assert_eq!(d.meet_rest_access, "TRUSTED");
        assert!(d.meet_attendance_enabled);
        assert_eq!(d.meet_attendance_auto_close_hours, 48);
        assert!(d.meet_self_confirm_absent);
        assert_eq!(d.rest_access(), Some("TRUSTED"));
        let none = GoogleSettings {
            meet_rest_access: "none".into(),
            ..d
        };
        assert_eq!(none.rest_access(), None);
    }

    #[test]
    fn validation_refuses_values_out_of_range() {
        let ok = GoogleSettingsUpdate {
            meet_auto_mode: Some("testers".into()),
            calendar_sync_mode: Some("on".into()),
            meet_rest_access: Some("RESTRICTED".into()),
            meet_attendance_auto_close_hours: Some(720),
            ..Default::default()
        };
        assert!(ok.touches());
        assert_eq!(ok.validate(), Ok(()));
        for bad in [
            GoogleSettingsUpdate {
                meet_auto_mode: Some("everyone".into()),
                ..Default::default()
            },
            GoogleSettingsUpdate {
                calendar_sync_mode: Some("ON".into()),
                ..Default::default()
            },
            GoogleSettingsUpdate {
                meet_rest_access: Some("OPEN".into()),
                ..Default::default()
            },
            GoogleSettingsUpdate {
                meet_attendance_auto_close_hours: Some(721),
                ..Default::default()
            },
            GoogleSettingsUpdate {
                meet_attendance_auto_close_hours: Some(-1),
                ..Default::default()
            },
        ] {
            assert_eq!(bad.validate(), Err(INVALID_SETTING), "{bad:?}");
        }
        assert!(!GoogleSettingsUpdate::default().touches());
        let zero = GoogleSettingsUpdate {
            meet_attendance_auto_close_hours: Some(0),
            ..Default::default()
        };
        assert_eq!(zero.validate(), Ok(()), "0 = never");
    }

    #[test]
    fn modes_let_in_the_right_people() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        assert!(!mode_allows("off", a, &[a]));
        assert!(mode_allows("testers", a, &[a]));
        assert!(!mode_allows("testers", b, &[a]));
        assert!(mode_allows("on", b, &[]));
    }

    #[test]
    fn testers_parse_skips_garbage() {
        let a = Uuid::new_v4();
        let v = json!([a.to_string(), "not-a-uuid", 5]);
        assert_eq!(parse_testers(Some(&v)), vec![a]);
        assert!(parse_testers(Some(&json!("x"))).is_empty());
        assert!(parse_testers(None).is_empty());
    }
}
