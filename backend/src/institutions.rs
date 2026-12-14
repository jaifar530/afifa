// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-023: universities, colleges and schools an admin manages (`institutions`
//! table, migration 047). `users.university_code` holds an institution code.
//!
//! Codes are made here (`inst_` + 8 hex) and never change. At least one
//! institution always stays enabled: disabling or deleting the last enabled one
//! is refused by one conditional statement, run under a transaction-scoped
//! advisory lock so two admins cannot each remove "the other" enabled one.

use chrono::{DateTime, Utc};
use rand::Rng;
use serde::Serialize;
use uuid::Uuid;

pub const KINDS: &[&str] = &["university", "college", "school"];

pub const NAME_MIN_CHARS: usize = 2;
pub const NAME_MAX_CHARS: usize = 120;

/// Error codes answered by the admin API (`{"error": code}`).
pub const ERR_INVALID_NAME: &str = "invalid_name";
pub const ERR_INVALID_KIND: &str = "invalid_kind";
pub const ERR_DUPLICATE: &str = "duplicate_institution";
pub const ERR_IN_USE: &str = "institution_in_use";
pub const ERR_LAST_ENABLED: &str = "last_enabled_institution";

/// Serialises the writes that could leave no institution enabled.
const WRITE_LOCK_KEY: i64 = 0x4146_3032_3301;

/// AF-031 (B4): who writes an institution, for the `institution_changed`
/// audit row each write leaves in its own transaction (target type
/// `institution`, label the code). More people than the super admin can now
/// change them (platform staff hold `operations_settings`).
#[derive(Clone, Copy, Debug)]
pub struct Audited<'a> {
    pub who: crate::audit::Who<'a>,
    pub ip: Option<std::net::IpAddr>,
}

impl Audited<'_> {
    async fn record(
        &self,
        conn: &mut sqlx::PgConnection,
        code: &str,
        details: serde_json::Value,
    ) -> Result<(), sqlx::Error> {
        crate::audit::record(
            conn,
            self.who,
            crate::audit::Action::InstitutionChanged,
            crate::audit::Target::institution(code),
            details,
            self.ip,
        )
        .await
    }
}

/// The fields of an institution an audit row shows.
fn audit_view(i: &AdminInstitution) -> serde_json::Value {
    serde_json::json!({
        "name_ar": i.name_ar,
        "name_en": i.name_en,
        "kind": i.kind,
        "enabled": i.enabled,
        "email_domains": i.email_domains,
    })
}

/// What the public list and the profile form see.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, PartialEq, Eq)]
pub struct Institution {
    pub code: String,
    pub name_ar: String,
    pub name_en: Option<String>,
    pub kind: String,
    pub enabled: bool,
}

/// A row of the admin list: the institution and how many users store it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct AdminInstitution {
    pub code: String,
    pub name_ar: String,
    pub name_en: Option<String>,
    pub kind: String,
    pub enabled: bool,
    /// AF-024: student-mail domains (lowercase); empty = no university e-mail step.
    pub email_domains: Vec<String>,
    pub users_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A validated new institution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewInstitution {
    pub name_ar: String,
    pub name_en: Option<String>,
    pub kind: String,
    pub enabled: bool,
    /// AF-024: validated with [`crate::university_email::validate_domains`].
    pub email_domains: Vec<String>,
}

/// A validated change: only the fields that are `Some` change.
/// `name_en: Some(None)` clears the English name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstitutionPatch {
    pub name_ar: Option<String>,
    pub name_en: Option<Option<String>>,
    pub kind: Option<String>,
    pub enabled: Option<bool>,
    /// AF-024: the whole domain list (validated); `Some(vec![])` clears it.
    pub email_domains: Option<Vec<String>>,
}

#[derive(Debug)]
pub enum InstitutionError {
    NotFound,
    /// `409` with this code.
    Conflict(&'static str),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for InstitutionError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

/// The Arabic name, trimmed: 2 to 120 characters.
pub fn validate_name_ar(raw: &str) -> Result<String, &'static str> {
    let name = raw.trim();
    let len = name.chars().count();
    if (NAME_MIN_CHARS..=NAME_MAX_CHARS).contains(&len) {
        Ok(name.to_string())
    } else {
        Err(ERR_INVALID_NAME)
    }
}

/// The English name, trimmed: optional (absent or empty → none), at most 120 characters.
pub fn validate_name_en(raw: Option<&str>) -> Result<Option<String>, &'static str> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(name) if name.chars().count() <= NAME_MAX_CHARS => Ok(Some(name.to_string())),
        Some(_) => Err(ERR_INVALID_NAME),
    }
}

pub fn validate_kind(raw: &str) -> Result<String, &'static str> {
    let kind = raw.trim();
    if KINDS.contains(&kind) {
        Ok(kind.to_string())
    } else {
        Err(ERR_INVALID_KIND)
    }
}

/// A new server-made code: `inst_` + 8 random lowercase hex digits.
pub fn new_code() -> String {
    format!("inst_{:08x}", rand::thread_rng().gen::<u32>())
}

const ORDER: &str = "ORDER BY CASE kind WHEN 'university' THEN 0 WHEN 'college' THEN 1 ELSE 2 END, name_ar, code";

const ADMIN_COLUMNS: &str = "i.code, i.name_ar, i.name_en, i.kind, i.enabled, i.email_domains, \
     (SELECT COUNT(*) FROM users u WHERE u.university_code = i.code) AS users_count, \
     i.created_at, i.updated_at";

/// The enabled institutions, plus `include` even when disabled (a user's own
/// stored value), ordered university, college, school, then Arabic name.
pub async fn list_public<'e, E>(db: E, include: Option<&str>) -> Result<Vec<Institution>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let sql = format!(
        "SELECT code, name_ar, name_en, kind, enabled FROM institutions \
         WHERE enabled OR code = $1 {ORDER}"
    );
    sqlx::query_as::<_, Institution>(&sql).bind(include).fetch_all(db).await
}

/// The codes a profile may choose.
pub async fn enabled_codes<'e, E>(db: E) -> Result<Vec<String>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query_scalar("SELECT code FROM institutions WHERE enabled ORDER BY code")
        .fetch_all(db)
        .await
}

/// Every institution with its users count (admin list).
pub async fn list_admin<'e, E>(db: E) -> Result<Vec<AdminInstitution>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let sql = format!("SELECT {ADMIN_COLUMNS} FROM institutions i {ORDER}");
    sqlx::query_as::<_, AdminInstitution>(&sql).fetch_all(db).await
}

pub async fn get_admin<'e, E>(db: E, code: &str) -> Result<Option<AdminInstitution>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let sql = format!("SELECT {ADMIN_COLUMNS} FROM institutions i WHERE i.code = $1");
    sqlx::query_as::<_, AdminInstitution>(&sql).bind(code).fetch_optional(db).await
}

fn unique_violation(err: &sqlx::Error) -> Option<String> {
    match err {
        sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => {
            Some(db.constraint().unwrap_or_default().to_string())
        }
        _ => None,
    }
}

/// Adds an institution with a new code. Same Arabic name → `duplicate_institution`.
/// AF-031: one `institution_changed` row `{op: "created", code, to}` with it.
pub async fn create(
    db: &sqlx::PgPool,
    input: &NewInstitution,
    by: Uuid,
    audited: Audited<'_>,
) -> Result<AdminInstitution, InstitutionError> {
    // A code clash is very unlikely (2^32 codes); try a few times.
    for _ in 0..5 {
        let code = new_code();
        let mut tx = db.begin().await?;
        let res = sqlx::query(
            "INSERT INTO institutions (code, name_ar, name_en, kind, enabled, updated_by, email_domains) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(&code)
        .bind(&input.name_ar)
        .bind(&input.name_en)
        .bind(&input.kind)
        .bind(input.enabled)
        .bind(by)
        .bind(&input.email_domains)
        .execute(&mut *tx)
        .await;
        match res {
            Ok(_) => {
                let row = get_admin(&mut *tx, &code).await?.ok_or(InstitutionError::NotFound)?;
                audited
                    .record(&mut tx, &code, serde_json::json!({ "op": "created", "code": code, "to": audit_view(&row) }))
                    .await?;
                tx.commit().await?;
                return Ok(row);
            }
            Err(e) => match unique_violation(&e) {
                Some(c) if c == "institutions_pkey" => continue,
                Some(_) => return Err(InstitutionError::Conflict(ERR_DUPLICATE)),
                None => return Err(e.into()),
            },
        }
    }
    Err(InstitutionError::Db(sqlx::Error::Protocol("no free institution code".into())))
}

async fn lock_writes(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(WRITE_LOCK_KEY)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Changes the fields present in `patch`. Disabling the last enabled
/// institution → `last_enabled_institution`; same Arabic name as another →
/// `duplicate_institution`; unknown code → not found.
/// AF-031: one `institution_changed` row `{op: "updated", code, from, to}`.
pub async fn update(
    db: &sqlx::PgPool,
    code: &str,
    patch: &InstitutionPatch,
    by: Uuid,
    audited: Audited<'_>,
) -> Result<AdminInstitution, InstitutionError> {
    let mut tx = db.begin().await?;
    lock_writes(&mut tx).await?;
    let before = get_admin(&mut *tx, code).await?;
    let res = sqlx::query_scalar::<_, String>(
        "UPDATE institutions SET \
           name_ar = COALESCE($2, name_ar), \
           name_en = CASE WHEN $3 THEN $4 ELSE name_en END, \
           kind = COALESCE($5, kind), \
           enabled = COALESCE($6, enabled), \
           email_domains = COALESCE($8, email_domains), \
           updated_at = NOW(), updated_by = $7 \
         WHERE code = $1 \
           AND ($6 IS DISTINCT FROM FALSE \
                OR EXISTS (SELECT 1 FROM institutions o WHERE o.enabled AND o.code <> $1)) \
         RETURNING code",
    )
    .bind(code)
    .bind(&patch.name_ar)
    .bind(patch.name_en.is_some())
    .bind(patch.name_en.clone().flatten())
    .bind(&patch.kind)
    .bind(patch.enabled)
    .bind(by)
    .bind(&patch.email_domains)
    .fetch_optional(&mut *tx)
    .await;
    let updated = match res {
        Ok(row) => row,
        Err(e) if unique_violation(&e).is_some() => return Err(InstitutionError::Conflict(ERR_DUPLICATE)),
        Err(e) => return Err(e.into()),
    };
    if updated.is_none() {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM institutions WHERE code = $1)")
            .bind(code)
            .fetch_one(&mut *tx)
            .await?;
        return Err(if exists {
            InstitutionError::Conflict(ERR_LAST_ENABLED)
        } else {
            InstitutionError::NotFound
        });
    }
    let row = get_admin(&mut *tx, code).await?.ok_or(InstitutionError::NotFound)?;
    audited
        .record(
            &mut tx,
            code,
            serde_json::json!({
                "op": "updated",
                "code": code,
                "from": before.as_ref().map(audit_view),
                "to": audit_view(&row),
            }),
        )
        .await?;
    tx.commit().await?;
    Ok(row)
}

/// Deletes an institution no user stores. In use → `institution_in_use`; the
/// last enabled one → `last_enabled_institution`; unknown → not found.
/// AF-031: one `institution_changed` row `{op: "deleted", code, from}`.
pub async fn delete(db: &sqlx::PgPool, code: &str, audited: Audited<'_>) -> Result<(), InstitutionError> {
    let mut tx = db.begin().await?;
    lock_writes(&mut tx).await?;
    let before = get_admin(&mut *tx, code).await?;
    let deleted = sqlx::query(
        "DELETE FROM institutions i WHERE i.code = $1 \
           AND NOT EXISTS (SELECT 1 FROM users u WHERE u.university_code = $1) \
           AND (NOT i.enabled OR EXISTS (SELECT 1 FROM institutions o WHERE o.enabled AND o.code <> $1))",
    )
    .bind(code)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if deleted == 0 {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM institutions WHERE code = $1)")
            .bind(code)
            .fetch_one(&mut *tx)
            .await?;
        if !exists {
            return Err(InstitutionError::NotFound);
        }
        let in_use: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE university_code = $1)")
            .bind(code)
            .fetch_one(&mut *tx)
            .await?;
        return Err(InstitutionError::Conflict(if in_use { ERR_IN_USE } else { ERR_LAST_ENABLED }));
    }
    audited
        .record(
            &mut tx,
            code,
            serde_json::json!({ "op": "deleted", "code": code, "from": before.as_ref().map(audit_view) }),
        )
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_name_is_trimmed_and_2_to_120_characters() {
        assert_eq!(validate_name_ar("  جامعة السلطان قابوس "), Ok("جامعة السلطان قابوس".to_string()));
        assert_eq!(validate_name_ar("كل"), Ok("كل".to_string()));
        assert_eq!(validate_name_ar("ك"), Err(ERR_INVALID_NAME));
        assert_eq!(validate_name_ar("   "), Err(ERR_INVALID_NAME));
        // 120 Arabic letters are 240 bytes: counted as characters.
        assert!(validate_name_ar(&"ج".repeat(120)).is_ok());
        assert_eq!(validate_name_ar(&"ج".repeat(121)), Err(ERR_INVALID_NAME));
    }

    #[test]
    fn english_name_is_optional_and_at_most_120_characters() {
        assert_eq!(validate_name_en(None), Ok(None));
        assert_eq!(validate_name_en(Some("  ")), Ok(None));
        assert_eq!(validate_name_en(Some(" SQU ")), Ok(Some("SQU".to_string())));
        assert!(validate_name_en(Some(&"a".repeat(120))).is_ok());
        assert_eq!(validate_name_en(Some(&"a".repeat(121))), Err(ERR_INVALID_NAME));
    }

    #[test]
    fn kind_is_one_of_three() {
        for k in ["university", "college", "school"] {
            assert_eq!(validate_kind(k), Ok(k.to_string()));
        }
        for k in ["", "University", "institute"] {
            assert_eq!(validate_kind(k), Err(ERR_INVALID_KIND), "{k}");
        }
    }

    #[test]
    fn codes_are_inst_and_8_lowercase_hex() {
        for _ in 0..50 {
            let code = new_code();
            let hex = code.strip_prefix("inst_").expect("prefix");
            assert_eq!(hex.len(), 8, "{code}");
            assert!(hex.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)), "{code}");
        }
    }
}
