// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 (plan 5.7): the lifetime count of users who granted Afifa a Google
//! permission (`google_grants`, one row per user for ever), the notices to
//! the super admins at 50 and 80, and the guard at 80.
//!
//! Google's limit for an app it has not verified is 100 users for the whole
//! life of the project; a place never comes back. While `google_verified` is
//! off, a user without a row cannot take a new place once the count reaches
//! 80 (or 99 with `google_cap_guard_lifted`). A user who already has a row is
//! never refused. With `google_verified` on, nothing is guarded or announced
//! (rows are still written, as a record).

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

/// Google's limit of users for an unverified app.
pub const CAP: i64 = 100;
/// The first notice to the super admins.
pub const WARN_AT: i64 = 50;
/// The second notice, and the guard.
pub const GUARD_AT: i64 = 80;
/// With the guard lifted, new grants stop at this count (one place kept).
pub const LIFTED_MAX: i64 = 99;

/// The count block of the admin card (`GET /api/admin/google`).
#[derive(Debug, Clone, Serialize)]
pub struct GrantsCard {
    pub count: i64,
    pub cap: i64,
    pub warn_at: i64,
    pub guard_at: i64,
    pub guard_lifted: bool,
}

impl GrantsCard {
    pub fn new(count: i64, guard_lifted: bool) -> Self {
        Self {
            count,
            cap: CAP,
            warn_at: WARN_AT,
            guard_at: GUARD_AT,
            guard_lifted,
        }
    }
}

/// Is the guard closed for a new user at this count?
pub fn guard_blocks(count: i64, lifted: bool, verified: bool) -> bool {
    if verified {
        return false;
    }
    if lifted {
        count >= LIFTED_MAX
    } else {
        count >= GUARD_AT
    }
}

pub async fn count<'e, E>(db: E) -> Result<i64, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query_scalar("SELECT COUNT(*)::bigint FROM google_grants")
        .fetch_one(db)
        .await
}

pub async fn has_grant<'e, E>(db: E, user_id: Uuid) -> Result<bool, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM google_grants WHERE user_id = $1)")
        .bind(user_id)
        .fetch_one(db)
        .await
}

/// Would a connection of this user be refused by the guard now?
pub async fn blocked_for<'e, E>(
    db: E,
    user_id: Uuid,
    lifted: bool,
    verified: bool,
) -> Result<bool, sqlx::Error>
where
    E: sqlx::PgExecutor<'e> + Copy,
{
    if verified || has_grant(db, user_id).await? {
        return Ok(false);
    }
    Ok(guard_blocks(count(db).await?, lifted, verified))
}

/// What [`take_place`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The user already had a row: nothing counted.
    Kept,
    /// A new row; the count after it.
    Taken(i64),
    /// The guard refused a new user; nothing written.
    Refused,
}

/// Inside the connect transaction: takes the user's place (one row for
/// ever) unless the guard refuses it, and sends the notices of the
/// thresholds reached. Serialised by one advisory lock, so two first
/// grants at once cannot both pass the guard at 79.
pub async fn take_place(
    conn: &mut PgConnection,
    user_id: Uuid,
    scope: &str,
    lifted: bool,
    verified: bool,
    now: DateTime<Utc>,
) -> Result<Place, sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('google_grants'))")
        .execute(&mut *conn)
        .await?;
    if has_grant(&mut *conn, user_id).await? {
        return Ok(Place::Kept);
    }
    let before = count(&mut *conn).await?;
    if guard_blocks(before, lifted, verified) {
        return Ok(Place::Refused);
    }
    sqlx::query(
        "INSERT INTO google_grants (user_id, first_granted_at, first_scope) VALUES ($1, $2, $3)",
    )
    .bind(user_id)
    .bind(now)
    .bind(scope)
    .execute(&mut *conn)
    .await?;
    let after = before + 1;
    if !verified {
        notify_thresholds(conn, after, now).await?;
    }
    Ok(Place::Taken(after))
}

/// The in-app notice to every super admin for each threshold reached, once
/// per threshold and admin (dedupe key).
async fn notify_thresholds(
    conn: &mut PgConnection,
    count: i64,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let thresholds: Vec<i64> = [WARN_AT, GUARD_AT]
        .into_iter()
        .filter(|t| count >= *t)
        .collect();
    if thresholds.is_empty() {
        return Ok(());
    }
    let admins: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE role::text = 'admin'")
        .fetch_all(&mut *conn)
        .await?;
    for threshold in thresholds {
        let key = format!("google_grants_{threshold}");
        for admin in &admins {
            crate::in_app::notify(
                conn,
                *admin,
                crate::in_app::KIND_GOOGLE_GRANTS,
                json!({ "count": count, "threshold": threshold, "cap": CAP, "guard": threshold == GUARD_AT }),
                Some(&key),
                now,
            )
            .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_at_80_lifted_to_99_and_off_when_verified() {
        assert!(!guard_blocks(79, false, false));
        assert!(guard_blocks(80, false, false));
        assert!(!guard_blocks(80, true, false));
        assert!(!guard_blocks(98, true, false));
        assert!(guard_blocks(99, true, false));
        assert!(!guard_blocks(99, true, true));
        assert!(!guard_blocks(150, false, true));
    }
}
