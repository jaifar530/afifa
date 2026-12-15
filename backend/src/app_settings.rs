// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-020: settings an admin can switch at run time (`app_settings` table,
//! migration 040). A missing row means the default given by the caller.

use serde_json::Value;
use uuid::Uuid;

use crate::profile_policy::MALE_REGISTRATION_OPEN_KEY;

/// A boolean setting; `default` when the row is absent or not a boolean.
pub async fn get_bool<'e, E>(db: E, key: &str, default: bool) -> Result<bool, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let value: Option<Value> = sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
        .bind(key)
        .fetch_optional(db)
        .await?;
    Ok(value.and_then(|v| v.as_bool()).unwrap_or(default))
}

/// Stores a boolean setting (insert or replace), recording who changed it.
pub async fn set_bool<'e, E>(db: E, key: &str, value: bool, updated_by: Uuid) -> Result<(), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query(
        "INSERT INTO app_settings (key, value, updated_at, updated_by) VALUES ($1, $2, NOW(), $3) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW(), \
         updated_by = EXCLUDED.updated_by",
    )
    .bind(key)
    .bind(Value::Bool(value))
    .bind(updated_by)
    .execute(db)
    .await?;
    Ok(())
}

/// AF-026: a text setting; `None` when the row is absent or not a string.
pub async fn get_string<'e, E>(db: E, key: &str) -> Result<Option<String>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let value: Option<Value> = sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
        .bind(key)
        .fetch_optional(db)
        .await?;
    Ok(value.and_then(|v| v.as_str().map(str::to_owned)))
}

/// AF-026: stores a text setting, or removes the row for `None` (back to "not set").
pub async fn set_string<'e, E>(db: E, key: &str, value: Option<&str>, updated_by: Uuid) -> Result<(), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    match value {
        Some(v) => {
            sqlx::query(
                "INSERT INTO app_settings (key, value, updated_at, updated_by) VALUES ($1, $2, NOW(), $3) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW(), \
                 updated_by = EXCLUDED.updated_by",
            )
            .bind(key)
            .bind(Value::String(v.to_owned()))
            .bind(updated_by)
            .execute(db)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM app_settings WHERE key = $1").bind(key).execute(db).await?;
        }
    }
    Ok(())
}

/// AF-035: an integer setting; `default` when the row is absent or not an integer.
pub async fn get_i64<'e, E>(db: E, key: &str, default: i64) -> Result<i64, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let value: Option<Value> = sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
        .bind(key)
        .fetch_optional(db)
        .await?;
    Ok(value.and_then(|v| v.as_i64()).unwrap_or(default))
}

/// AF-035: stores an integer setting (insert or replace).
pub async fn set_i64<'e, E>(
    db: E,
    key: &str,
    value: i64,
    updated_by: Uuid,
) -> Result<(), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    set_json(db, key, Value::from(value), Some(updated_by)).await
}

/// AF-035: a text setting that must be one of `allowed`; `default` when the
/// row is absent, not a string, or not one of them.
pub async fn get_enum<'e, E>(
    db: E,
    key: &str,
    allowed: &[&'static str],
    default: &'static str,
) -> Result<&'static str, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let stored = get_string(db, key).await?;
    Ok(stored
        .and_then(|s| allowed.iter().copied().find(|a| *a == s))
        .unwrap_or(default))
}

/// AF-035: stores any JSON value (insert or replace).
pub async fn set_json<'e, E>(
    db: E,
    key: &str,
    value: Value,
    updated_by: Option<Uuid>,
) -> Result<(), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query(
        "INSERT INTO app_settings (key, value, updated_at, updated_by) VALUES ($1, $2, NOW(), $3) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW(), \
         updated_by = EXCLUDED.updated_by",
    )
    .bind(key)
    .bind(value)
    .bind(updated_by)
    .execute(db)
    .await?;
    Ok(())
}

/// AF-035: adds `by` to an integer counter kept as a setting, atomically;
/// returns the new value (a missing or non-integer value counts as 0).
pub async fn increment_i64<'e, E>(db: E, key: &str, by: i64) -> Result<i64, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let value: Value = sqlx::query_scalar(
        "INSERT INTO app_settings (key, value, updated_at) VALUES ($1, to_jsonb($2::bigint), NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = to_jsonb( \
             (CASE WHEN jsonb_typeof(app_settings.value) = 'number' THEN (app_settings.value #>> '{}')::bigint ELSE 0 END) + $2::bigint), \
           updated_at = NOW() \
         RETURNING value",
    )
    .bind(key)
    .bind(by)
    .fetch_one(db)
    .await?;
    Ok(value.as_i64().unwrap_or(0))
}

/// AF-026: the public support contact (switch, WhatsApp, e-mail), in one query.
pub async fn support_contact<'e, E>(db: E) -> Result<(bool, Option<String>, Option<String>), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    use crate::support_contact::{SUPPORT_EMAIL_KEY, SUPPORT_ENABLED_KEY, SUPPORT_WHATSAPP_KEY};
    let rows: Vec<(String, Value)> = sqlx::query_as("SELECT key, value FROM app_settings WHERE key = ANY($1)")
        .bind([SUPPORT_ENABLED_KEY, SUPPORT_WHATSAPP_KEY, SUPPORT_EMAIL_KEY])
        .fetch_all(db)
        .await?;
    let (mut enabled, mut whatsapp, mut email) = (false, None, None);
    for (key, value) in rows {
        match key.as_str() {
            SUPPORT_ENABLED_KEY => enabled = value.as_bool().unwrap_or(false),
            SUPPORT_WHATSAPP_KEY => whatsapp = value.as_str().map(str::to_owned),
            SUPPORT_EMAIL_KEY => email = value.as_str().map(str::to_owned),
            _ => {}
        }
    }
    Ok((enabled, whatsapp, email))
}

/// May male accounts register? Off by default.
pub async fn male_registration_open<'e, E>(db: E) -> Result<bool, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    get_bool(db, MALE_REGISTRATION_OPEN_KEY, false).await
}

/// The AF-020 gender rule for a self-service write ([`crate::profile_policy::check_gender`]),
/// reading the switch only when `male` is asked for by a non-admin.
/// Outer error: the database; inner error: the refusal code (`male_registration_closed`).
pub async fn check_gender_write<'e, E>(
    db: E,
    new_gender: Option<&str>,
    stored_gender: Option<&str>,
    is_admin: bool,
) -> Result<Result<(), &'static str>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    if new_gender != Some("male") || is_admin || stored_gender == Some("male") {
        return Ok(Ok(()));
    }
    let open = male_registration_open(db).await?;
    Ok(crate::profile_policy::check_gender(new_gender, stored_gender, is_admin, open))
}

/// AF-019 phase 2: every role switch in one query (`role.*` keys). A missing
/// row, or a value that is not a boolean, means the switch's default.
pub async fn role_settings<'e, E>(db: E) -> Result<crate::authz::RoleSettings, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    use crate::authz::{RoleSettings, RoleSwitch};
    let rows: Vec<(String, Value)> =
        sqlx::query_as("SELECT key, value FROM app_settings WHERE starts_with(key, $1)")
            .bind(RoleSwitch::STORAGE_PREFIX)
            .fetch_all(db)
            .await?;
    let mut settings = RoleSettings::ALL_ON;
    for switch in RoleSwitch::ALL {
        let stored = rows
            .iter()
            .find(|(k, _)| *k == switch.storage_key())
            .and_then(|(_, v)| v.as_bool());
        settings.set(switch, stored.unwrap_or(switch.default_value()));
    }
    Ok(settings)
}

/// When each role switch was last changed (`None`: never, it has its default).
pub async fn role_settings_updated_at<'e, E>(
    db: E,
) -> Result<Vec<(String, chrono::DateTime<chrono::Utc>)>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query_as("SELECT key, updated_at FROM app_settings WHERE starts_with(key, $1)")
        .bind(crate::authz::RoleSwitch::STORAGE_PREFIX)
        .fetch_all(db)
        .await
}
