// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-031 (plan 3.5, build note B7): the server commands that make and unmake
//! a super admin, next to `create-admin`. Nobody becomes an admin through the
//! API (AF-012), so these run on the server, on the owner's word.
//!
//! - `promote-admin --google-sub <id> [--email <address>]`: the account is
//!   found **by its Google account ID only** (`users.google_sub`, what Google
//!   proved at sign-in), never by an e-mail alone: a typed address can be
//!   mistyped, or belong to whoever registered it first. `--email`, if given,
//!   must equal that account's address (case-insensitive) or the command
//!   refuses. A password-only account has no Google ID, so it cannot be
//!   promoted. The account must teach no حلقات, supervise nobody, be
//!   supervised by nobody and have no enrolment of any status; it must not be
//!   an admin already.
//! - `demote-admin (--google-sub <id> | --email <address>) --to teacher|student`:
//!   the same lookup, or the e-mail alone (demoting is the safe direction, and
//!   the password admin has no Google ID). Refuses to remove the last admin
//!   (the admin rows are locked while it counts them).
//!
//! Each writes one `role_changed` audit row in the same transaction as the
//! change: actor the command line (`Who::Cli`, stored as `cli`, like
//! `create-admin`'s `admin_created`), details `{from, to, command}`. A
//! refusal writes nothing. The messages carry the user id at most, never an
//! e-mail address or a Google ID, so the command's output can be kept.
//!
//! The commands never migrate the database (`main` refuses while migrations
//! are pending, as `run-jobs` does). A changed role applies to the next API
//! request (the role is read on every request); a live session the account is
//! in keeps its old role until she joins again (the server process, not this
//! one, holds the live rooms).

use std::fmt;

use sqlx::PgPool;
use uuid::Uuid;

use crate::audit;
use crate::authz::Role;

/// Why a command refused. The texts name no address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// `promote-admin` without `--google-sub` (an e-mail alone never matches).
    GoogleSubRequired,
    /// `demote-admin` with neither `--google-sub` nor `--email`.
    LookupRequired,
    /// No account has this Google account ID (or, for `demote-admin --email`,
    /// this address).
    NotFound,
    /// `--email` is not the address of the account found by `--google-sub`.
    EmailMismatch,
    /// `promote-admin` on an admin.
    AlreadyAdmin,
    /// `demote-admin` on an account that is not an admin.
    NotAdmin,
    /// `--to` is neither `teacher` nor `student`.
    InvalidTarget,
    /// The account teaches حلقات (rooms).
    TeachesHalaqat,
    /// The account supervises أميرات (`teacher_supervision`).
    Supervises,
    /// The account is an أميرة assigned to a مشرفة الأميرات.
    Supervised,
    /// The account has enrolments (any status).
    HasEnrollments,
    /// `demote-admin` on the only admin.
    LastAdmin,
    /// A role this build does not know.
    UnknownRole,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Refusal::GoogleSubRequired => {
                "--google-sub is required: the account is found by its Google account ID only"
            }
            Refusal::LookupRequired => "give --google-sub, or --email",
            Refusal::NotFound => "no account matches",
            Refusal::EmailMismatch => "--email is not the address of the account with this Google account ID",
            Refusal::AlreadyAdmin => "the account is already an admin",
            Refusal::NotAdmin => "the account is not an admin",
            Refusal::InvalidTarget => "--to must be teacher or student",
            Refusal::TeachesHalaqat => "the account teaches halaqat: move or remove them first",
            Refusal::Supervises => "the account supervises teachers: reassign them first",
            Refusal::Supervised => "the account is assigned to a supervisor: unassign it first",
            Refusal::HasEnrollments => "the account has enrolments: remove them first",
            Refusal::LastAdmin => "this is the last admin: promote another account first",
            Refusal::UnknownRole => "the account has a role this build does not know",
        };
        f.write_str(text)
    }
}

/// A refusal or a database error.
#[derive(Debug)]
pub enum CommandError {
    Refused(Refusal),
    Db(sqlx::Error),
}

impl From<Refusal> for CommandError {
    fn from(r: Refusal) -> Self {
        CommandError::Refused(r)
    }
}

impl From<sqlx::Error> for CommandError {
    fn from(e: sqlx::Error) -> Self {
        CommandError::Db(e)
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommandError::Refused(r) => write!(f, "refused: {r}"),
            CommandError::Db(e) => write!(f, "database error: {e}"),
        }
    }
}

impl std::error::Error for CommandError {}

/// What a command changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleChange {
    pub user_id: Uuid,
    pub from: Role,
    pub to: Role,
}

impl fmt::Display for RoleChange {
    /// The one line the command prints: the user id and the two roles.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "user {} is now {} (was {})", self.user_id, self.to.key(), self.from.key())
    }
}

/// A non-empty, trimmed argument.
fn given(arg: Option<&str>) -> Option<&str> {
    arg.map(str::trim).filter(|s| !s.is_empty())
}

/// The account row a command acts on, locked.
struct Account {
    id: Uuid,
    email: String,
    role: Role,
}

/// Finds the account by Google account ID (`email`, when given, must be its
/// address), or by address alone when `by_email_alone` allows it.
async fn find(
    conn: &mut sqlx::PgConnection,
    google_sub: Option<&str>,
    email: Option<&str>,
    by_email_alone: bool,
) -> Result<Account, CommandError> {
    let email = given(email).map(str::to_lowercase);
    let row: Option<(Uuid, String, String)> = match (given(google_sub), &email) {
        (Some(sub), _) => {
            sqlx::query_as("SELECT id, email, role::text FROM users WHERE google_sub = $1 FOR UPDATE")
                .bind(sub)
                .fetch_optional(&mut *conn)
                .await?
        }
        (None, Some(address)) if by_email_alone => {
            sqlx::query_as("SELECT id, email, role::text FROM users WHERE lower(trim(email)) = $1 FOR UPDATE")
                .bind(address)
                .fetch_optional(&mut *conn)
                .await?
        }
        (None, _) if by_email_alone => return Err(Refusal::LookupRequired.into()),
        (None, _) => return Err(Refusal::GoogleSubRequired.into()),
    };
    let (id, stored_email, role) = row.ok_or(Refusal::NotFound)?;
    if let Some(address) = &email {
        if stored_email.trim().to_lowercase() != *address {
            return Err(Refusal::EmailMismatch.into());
        }
    }
    let role = Role::parse(&role).ok_or(Refusal::UnknownRole)?;
    Ok(Account { id, email: stored_email, role })
}

/// Writes the role and its `role_changed` row.
async fn write_change(
    conn: &mut sqlx::PgConnection,
    account: &Account,
    to: Role,
    command: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET role = $2::user_role WHERE id = $1")
        .bind(account.id)
        .bind(to.key())
        .execute(&mut *conn)
        .await?;
    audit::record(
        conn,
        audit::Who::Cli,
        audit::Action::RoleChanged,
        audit::Target::user(account.id, &account.email),
        serde_json::json!({ "from": account.role.key(), "to": to.key(), "command": command }),
        None,
    )
    .await
}

/// `promote-admin`: see the module documentation.
pub async fn promote_admin(
    pool: &PgPool,
    google_sub: Option<&str>,
    email: Option<&str>,
) -> Result<RoleChange, CommandError> {
    if given(google_sub).is_none() {
        return Err(Refusal::GoogleSubRequired.into());
    }
    let mut tx = pool.begin().await?;
    let account = find(&mut tx, google_sub, email, false).await?;
    match account.role {
        Role::Admin => return Err(Refusal::AlreadyAdmin.into()),
        Role::PlatformStaff | Role::Supervisor | Role::Teacher | Role::Student => {}
    }
    let (rooms, supervises, supervised, enrolments): (bool, bool, bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM rooms WHERE teacher_id = $1), \
         EXISTS (SELECT 1 FROM teacher_supervision WHERE supervisor_id = $1), \
         EXISTS (SELECT 1 FROM teacher_supervision WHERE teacher_id = $1), \
         EXISTS (SELECT 1 FROM enrollments WHERE student_id = $1)",
    )
    .bind(account.id)
    .fetch_one(&mut *tx)
    .await?;
    if rooms {
        return Err(Refusal::TeachesHalaqat.into());
    }
    if supervises {
        return Err(Refusal::Supervises.into());
    }
    if supervised {
        return Err(Refusal::Supervised.into());
    }
    if enrolments {
        return Err(Refusal::HasEnrollments.into());
    }
    write_change(&mut tx, &account, Role::Admin, "promote-admin").await?;
    tx.commit().await?;
    Ok(RoleChange { user_id: account.id, from: account.role, to: Role::Admin })
}

/// `demote-admin`: see the module documentation.
pub async fn demote_admin(
    pool: &PgPool,
    google_sub: Option<&str>,
    email: Option<&str>,
    to: &str,
) -> Result<RoleChange, CommandError> {
    let to = match Role::parse(to.trim()) {
        Some(r @ (Role::Teacher | Role::Student)) => r,
        Some(Role::Admin | Role::PlatformStaff | Role::Supervisor) | None => {
            return Err(Refusal::InvalidTarget.into());
        }
    };
    let mut tx = pool.begin().await?;
    let account = find(&mut tx, google_sub, email, true).await?;
    match account.role {
        Role::Admin => {}
        Role::PlatformStaff | Role::Supervisor | Role::Teacher | Role::Student => {
            return Err(Refusal::NotAdmin.into());
        }
    }
    // Every admin row locked, so two demotions cannot each leave "the other".
    let admins: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE role = 'admin' FOR UPDATE")
        .fetch_all(&mut *tx)
        .await?;
    if admins.len() <= 1 {
        return Err(Refusal::LastAdmin.into());
    }
    write_change(&mut tx, &account, to, "demote-admin").await?;
    tx.commit().await?;
    Ok(RoleChange { user_id: account.id, from: Role::Admin, to })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_name_no_address() {
        for r in [
            Refusal::GoogleSubRequired,
            Refusal::LookupRequired,
            Refusal::NotFound,
            Refusal::EmailMismatch,
            Refusal::AlreadyAdmin,
            Refusal::NotAdmin,
            Refusal::InvalidTarget,
            Refusal::TeachesHalaqat,
            Refusal::Supervises,
            Refusal::Supervised,
            Refusal::HasEnrollments,
            Refusal::LastAdmin,
            Refusal::UnknownRole,
        ] {
            let text = CommandError::Refused(r).to_string();
            assert!(text.starts_with("refused: ") && !text.contains('@'), "{text}");
        }
        let line = RoleChange { user_id: Uuid::nil(), from: Role::Teacher, to: Role::Admin }.to_string();
        assert_eq!(line, "user 00000000-0000-0000-0000-000000000000 is now admin (was teacher)");
    }

    #[test]
    fn arguments_are_trimmed() {
        assert_eq!(given(Some("  ")), None);
        assert_eq!(given(None), None);
        assert_eq!(given(Some(" 123 ")), Some("123"));
    }
}
