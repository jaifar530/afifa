// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-024 phase A: the university e-mail check at sign-up (study R12, D17-D19,
//! migration 070).
//!
//! A student proves that she belongs to her institution (the AF-020/AF-023
//! profile choice) by typing an address on one of its domains and entering the
//! 6-digit code mailed to it. Rules (D17): a code is valid 10 minutes and once;
//! 5 wrong attempts kill it; a new code only 60 s after the previous one; at
//! most 5 codes per student per Asia/Muscat day; the domain must equal one of
//! her institution's domains (case-insensitive, exact, no sub-domains); one
//! verified address belongs to one account.
//!
//! Fix pass 1: addresses are compared in their canonical form, the local part
//! without a `+tag`, lowercased (finding 13; stored as typed); at most 3
//! codes a day go to one address across all accounts (finding 2); the 60 s
//! rule and the daily limit are checked before "this address is taken", and
//! a refused `email_taken` counts toward the daily limit as a row that is
//! never a valid code (finding 7).
//!
//! Who must pass it (D18) is a state, not an event: [`required`] is true for a
//! student while the switch `university_email_check` is on, her institution has
//! at least one domain and she is not verified. Staff never are. So a student
//! from before the switch, or before her institution got domains, gets the step
//! at her next sign-in. Subscribing to a halaqah is refused while it is
//! pending ([`ensure_cleared`]).
//!
//! Only a keyed hash of a code is stored (HMAC-SHA256 under a key derived from
//! the server secret), so a copy of the database does not give the codes away.
//! Every function takes `now`, so tests can move the clock (build note B5).

use std::net::IpAddr;

use axum::http::StatusCode;
use chrono::{DateTime, Duration, Utc};
use rand::Rng;
use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::authz::Role;
use crate::config::AppConfig;

/// `app_settings` key of the global switch (on by default, build note B1).
pub const SETTING_KEY: &str = "university_email_check";
pub const SETTING_DEFAULT: bool = true;

pub const CODE_DIGITS: usize = 6;
pub const CODE_TTL_MINUTES: i64 = 10;
pub const MAX_ATTEMPTS: i32 = 5;
pub const RESEND_AFTER_SECONDS: i64 = 60;
pub const MAX_CODES_PER_DAY: i64 = 5;
/// Fix pass 1 (finding 2): codes sent to one (canonical) address per
/// Asia/Muscat day, whoever asks.
pub const MAX_CODES_PER_ADDRESS_PER_DAY: i64 = 3;
/// `code_hash` of a row that records a refused `email_taken` request: never
/// a valid code (a real hash is 64 hex digits).
const REFUSED_TAKEN: &str = "refused:email_taken";
/// Domains an institution may list.
pub const MAX_DOMAINS: usize = 10;
pub const EMAIL_MAX_CHARS: usize = 254;
/// The OTP e-mail (security class: always sent, never held by the budget).
pub const TEMPLATE_KEY: &str = "university_email_code";

/// Admin API error codes for the domain list (`{"error": code}`).
pub const ERR_INVALID_DOMAIN: &str = "invalid_domain";
pub const ERR_TOO_MANY_DOMAINS: &str = "too_many_domains";

/// Key label of the code hash: a new label makes every stored hash unusable.
const KEY_LABEL: &[u8] = b"afifa-university-email-code-v1";

/// Why a request is refused. Each has its own code (shown in Arabic on the website).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The caller does not have to pass the check (staff, switch off,
    /// institution without domains, already verified).
    NotRequired,
    InvalidEmail,
    /// The address is not on one of her institution's domains.
    WrongDomain,
    /// Another account already verified this address.
    EmailTaken,
    /// A new code only 60 s after the previous one.
    ResendTooSoon { retry_after: i64 },
    /// Five codes already today (Asia/Muscat day).
    DailyCodeLimit,
    /// No code was asked for.
    NoCode,
    /// Not six digits.
    InvalidCode,
    CodeExpired,
    CodeWrong { attempts_left: i32 },
    /// The code was already used.
    CodeUsed,
    /// Five wrong attempts: the code is dead, ask for a new one.
    TooManyAttempts,
    /// Admin manual verification of an account that is already verified.
    AlreadyVerified,
    /// Admin manual verification of a staff account.
    NotStudent,
    /// Subscribing while the check is pending.
    Required,
    UserNotFound,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::NotRequired => "not_required",
            Refusal::InvalidEmail => "invalid_email",
            Refusal::WrongDomain => "wrong_domain",
            Refusal::EmailTaken => "email_taken",
            Refusal::ResendTooSoon { .. } => "resend_too_soon",
            Refusal::DailyCodeLimit => "daily_code_limit",
            Refusal::NoCode => "no_code",
            Refusal::InvalidCode => "invalid_code",
            Refusal::CodeExpired => "code_expired",
            Refusal::CodeWrong { .. } => "code_wrong",
            Refusal::CodeUsed => "code_used",
            Refusal::TooManyAttempts => "too_many_attempts",
            Refusal::AlreadyVerified => "already_verified",
            Refusal::NotStudent => "not_student",
            Refusal::Required => "university_email_required",
            Refusal::UserNotFound => "not_found",
        }
    }

    pub fn status(self) -> StatusCode {
        match self {
            Refusal::InvalidEmail
            | Refusal::WrongDomain
            | Refusal::NoCode
            | Refusal::InvalidCode
            | Refusal::CodeExpired
            | Refusal::CodeWrong { .. }
            | Refusal::CodeUsed
            | Refusal::NotStudent => StatusCode::BAD_REQUEST,
            Refusal::NotRequired | Refusal::EmailTaken | Refusal::AlreadyVerified => StatusCode::CONFLICT,
            Refusal::ResendTooSoon { .. } | Refusal::DailyCodeLimit | Refusal::TooManyAttempts => {
                StatusCode::TOO_MANY_REQUESTS
            }
            Refusal::Required => StatusCode::FORBIDDEN,
            Refusal::UserNotFound => StatusCode::NOT_FOUND,
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Refused(Refusal),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        Error::Db(e)
    }
}

impl From<Refusal> for Error {
    fn from(r: Refusal) -> Self {
        Error::Refused(r)
    }
}

// ---------------------------------------------------------------------------
// Pure rules
// ---------------------------------------------------------------------------

/// Must this account pass the check now? (D18.)
pub fn required(role: Option<Role>, check_on: bool, institution_has_domains: bool, verified: bool) -> bool {
    role.is_some_and(crate::authz::university_email_applies) && check_on && institution_has_domains && !verified
}

/// A domain an admin enters: trimmed and lowercased; letters, digits and
/// hyphens in at least two dot-separated labels; no `@`, no wildcard, no IP.
pub fn validate_domain(raw: &str) -> Result<String, &'static str> {
    let domain = raw.trim().to_ascii_lowercase();
    if domain.is_empty() || domain.len() > 253 {
        return Err(ERR_INVALID_DOMAIN);
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return Err(ERR_INVALID_DOMAIN);
    }
    for label in &labels {
        let ok = (1..=63).contains(&label.len())
            && label.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !label.starts_with('-')
            && !label.ends_with('-');
        if !ok {
            return Err(ERR_INVALID_DOMAIN);
        }
    }
    // The last label names a top-level domain: never all digits (no IP address).
    if labels.last().is_some_and(|tld| tld.chars().all(|c| c.is_ascii_digit())) {
        return Err(ERR_INVALID_DOMAIN);
    }
    Ok(domain)
}

/// An institution's domain list: each one valid, duplicates removed (first
/// kept), at most [`MAX_DOMAINS`].
pub fn validate_domains<S: AsRef<str>>(raw: &[S]) -> Result<Vec<String>, &'static str> {
    let mut out: Vec<String> = Vec::new();
    for item in raw {
        let domain = validate_domain(item.as_ref())?;
        if !out.contains(&domain) {
            out.push(domain);
        }
    }
    if out.len() > MAX_DOMAINS {
        return Err(ERR_TOO_MANY_DOMAINS);
    }
    Ok(out)
}

/// The typed university address, trimmed and lowercased: one `@`, a local
/// part, and a valid domain.
pub fn normalize_email(raw: &str) -> Result<String, Refusal> {
    let email = raw.trim().to_lowercase();
    if email.is_empty() || email.chars().count() > EMAIL_MAX_CHARS {
        return Err(Refusal::InvalidEmail);
    }
    if email.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Refusal::InvalidEmail);
    }
    let Some((local, domain)) = email.split_once('@') else {
        return Err(Refusal::InvalidEmail);
    };
    if local.is_empty() || domain.contains('@') || validate_domain(domain).is_err() {
        return Err(Refusal::InvalidEmail);
    }
    // Fix pass 1 (finding 13): something must stay before a `+tag`.
    if local.split('+').next().unwrap_or("").is_empty() {
        return Err(Refusal::InvalidEmail);
    }
    Ok(email)
}

/// Fix pass 1 (finding 13): the address used for uniqueness and the
/// per-address limit: the local part without a `+tag`, lowercased (one
/// mailbox, many `+` aliases). Same rule as the SQL `afifa_canonical_email`
/// of migration 070.
pub fn canonical_email(email: &str) -> String {
    let email = email.trim().to_lowercase();
    match email.split_once('@') {
        Some((local, domain)) => format!("{}@{domain}", local.split('+').next().unwrap_or("")),
        None => email,
    }
}

/// The part after `@` (empty when there is none).
pub fn email_domain(email: &str) -> &str {
    email.rsplit_once('@').map(|(_, d)| d).unwrap_or("")
}

/// Exact, case-insensitive match of the address's domain against the list:
/// `student.utas.edu.om` does not match `utas.edu.om`.
pub fn domain_allowed(email: &str, domains: &[String]) -> bool {
    let domain = email_domain(email.trim());
    !domain.is_empty() && domains.iter().any(|d| d.trim().eq_ignore_ascii_case(domain))
}

/// A code as typed: spaces and dashes ignored, Arabic-Indic digits accepted;
/// `None` unless exactly six digits.
pub fn normalize_code(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(CODE_DIGITS);
    for c in raw.chars() {
        let digit = match c {
            '0'..='9' => c,
            '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
            '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
            ' ' | '-' | '\u{00A0}' => continue,
            _ => return None,
        };
        out.push(digit);
    }
    (out.len() == CODE_DIGITS).then_some(out)
}

/// A new random code: six digits, leading zeros kept.
pub fn new_code() -> String {
    format!("{:06}", rand::thread_rng().gen_range(0..1_000_000u32))
}

/// Keyed hash of a code, bound to its row: hex of
/// `HMAC(HMAC(secret, KEY_LABEL), "<row id>:<code>")`.
pub fn code_hash(secret: &str, code_id: Uuid, code: &str) -> String {
    use crate::notifications::preferences::hmac_sha256;
    let key = hmac_sha256(secret.as_bytes(), KEY_LABEL);
    let mac = hmac_sha256(&key, format!("{code_id}:{code}").as_bytes());
    mac.iter().map(|b| format!("{b:02x}")).collect()
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

// ---------------------------------------------------------------------------
// State in the database
// ---------------------------------------------------------------------------

/// What the rules need to know about one account.
#[derive(Debug, Clone)]
pub struct Facts {
    pub role: Option<Role>,
    pub sign_in_email: String,
    pub preferred_language: String,
    pub university_code: Option<String>,
    pub institution_name_ar: Option<String>,
    pub institution_name_en: Option<String>,
    pub domains: Vec<String>,
    pub email: Option<String>,
    pub verified_at: Option<DateTime<Utc>>,
    pub verified_by: Option<Uuid>,
    pub check_on: bool,
}

impl Facts {
    pub fn required(&self) -> bool {
        required(self.role, self.check_on, !self.domains.is_empty(), self.verified_at.is_some())
    }

    /// AF-024 walk fix: a student with no institution while the check is on.
    /// She cannot join a course series until she chooses one (the check
    /// depends on it).
    pub fn institution_missing(&self) -> bool {
        self.role.is_some_and(crate::authz::university_email_applies)
            && self.check_on
            && self.university_code.as_deref().is_none_or(|c| c.trim().is_empty())
    }
}

#[derive(sqlx::FromRow)]
struct FactsRow {
    role: String,
    sign_in_email: String,
    preferred_language: String,
    university_code: Option<String>,
    name_ar: Option<String>,
    name_en: Option<String>,
    domains: Vec<String>,
    university_email: Option<String>,
    verified_at: Option<DateTime<Utc>>,
    verified_by: Option<Uuid>,
    check_value: Option<serde_json::Value>,
}

/// One query; `lock` takes the user row (`FOR UPDATE`), which serialises the
/// code requests and checks of one student.
pub async fn load_facts(conn: &mut PgConnection, user_id: Uuid, lock: bool) -> Result<Option<Facts>, sqlx::Error> {
    let sql = format!(
        "SELECT u.role::text AS role, u.email AS sign_in_email, u.preferred_language, u.university_code, \
         i.name_ar, i.name_en, COALESCE(i.email_domains, '{{}}'::text[]) AS domains, \
         u.university_email, u.university_email_verified_at AS verified_at, \
         u.university_email_verified_by AS verified_by, \
         (SELECT s.value FROM app_settings s WHERE s.key = $2) AS check_value \
         FROM users u LEFT JOIN institutions i ON i.code = u.university_code \
         WHERE u.id = $1{}",
        if lock { " FOR UPDATE OF u" } else { "" }
    );
    let row = sqlx::query_as::<_, FactsRow>(&sql)
        .bind(user_id)
        .bind(SETTING_KEY)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(row.map(|r| Facts {
        role: Role::parse(&r.role),
        sign_in_email: r.sign_in_email,
        preferred_language: r.preferred_language,
        university_code: r.university_code,
        institution_name_ar: r.name_ar,
        institution_name_en: r.name_en,
        domains: r.domains,
        email: r.university_email,
        verified_at: r.verified_at,
        verified_by: r.verified_by,
        check_on: r.check_value.and_then(|v| v.as_bool()).unwrap_or(SETTING_DEFAULT),
    }))
}

/// [`load_facts`] on a pooled connection, without a lock.
pub async fn facts(db: &PgPool, user_id: Uuid) -> Result<Option<Facts>, sqlx::Error> {
    let mut conn = db.acquire().await?;
    load_facts(&mut conn, user_id, false).await
}

/// Is the global switch on?
pub async fn check_enabled<'e, E>(db: E) -> Result<bool, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    crate::app_settings::get_bool(db, SETTING_KEY, SETTING_DEFAULT).await
}

/// The one gate later phases call before a student takes a seat:
/// `Refusal::Required` while her check is pending.
pub async fn ensure_cleared(db: &PgPool, user_id: Uuid) -> Result<(), Error> {
    match facts(db, user_id).await? {
        Some(f) if f.required() => Err(Refusal::Required.into()),
        Some(_) => Ok(()),
        None => Err(Refusal::UserNotFound.into()),
    }
}

#[derive(sqlx::FromRow)]
struct CodeRow {
    id: Uuid,
    email: String,
    code_hash: String,
    expires_at: DateTime<Utc>,
    attempts: i32,
    consumed_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

/// Her latest code row. `with_refused`: also the rows of refused
/// `email_taken` requests (for the 60 s rule); without it, only real codes
/// (what she types a code against, what the step shows as pending).
async fn latest_code(conn: &mut PgConnection, user_id: Uuid, with_refused: bool) -> Result<Option<CodeRow>, sqlx::Error> {
    sqlx::query_as::<_, CodeRow>(
        "SELECT id, email, code_hash, expires_at, attempts, consumed_at, created_at \
         FROM university_email_codes WHERE user_id = $1 AND ($2 OR code_hash <> $3) \
         ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(user_id)
    .bind(with_refused)
    .bind(REFUSED_TAKEN)
    .fetch_optional(&mut *conn)
    .await
}

/// Codes sent to this (canonical) address on the Asia/Muscat day of `now`,
/// by any account (refused rows send nothing and do not count).
async fn codes_to_address_on_day(conn: &mut PgConnection, email: &str, now: DateTime<Utc>) -> Result<i64, sqlx::Error> {
    let (start, end) = crate::timezone::muscat_day_bounds(now);
    sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM university_email_codes \
         WHERE afifa_canonical_email(email) = afifa_canonical_email($1) AND code_hash <> $2 \
         AND created_at >= $3 AND created_at < $4",
    )
    .bind(email)
    .bind(REFUSED_TAKEN)
    .bind(start)
    .bind(end)
    .fetch_one(&mut *conn)
    .await
}

/// Codes sent to this student on the Asia/Muscat day of `now`.
async fn codes_on_day(conn: &mut PgConnection, user_id: Uuid, now: DateTime<Utc>) -> Result<i64, sqlx::Error> {
    let (start, end) = crate::timezone::muscat_day_bounds(now);
    sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM university_email_codes \
         WHERE user_id = $1 AND created_at >= $2 AND created_at < $3",
    )
    .bind(user_id)
    .bind(start)
    .bind(end)
    .fetch_one(&mut *conn)
    .await
}

/// Has another account verified this address (canonical form)?
async fn taken_by_other(conn: &mut PgConnection, user_id: Uuid, email: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM users WHERE id <> $1 AND university_email IS NOT NULL \
         AND university_email_verified_at IS NOT NULL \
         AND afifa_canonical_email(university_email) = afifa_canonical_email($2))",
    )
    .bind(user_id)
    .bind(email)
    .fetch_one(&mut *conn)
    .await
}

fn is_unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(db) if db.code().as_deref() == Some("23505"))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct InstitutionRef {
    pub code: String,
    pub name_ar: Option<String>,
    pub name_en: Option<String>,
}

/// The code waiting to be entered.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PendingCode {
    pub email: String,
    pub expires_at: DateTime<Utc>,
    pub attempts_left: i32,
}

/// `GET /api/me/university-email`: everything the sign-up step shows.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub required: bool,
    pub check_enabled: bool,
    /// The role is asked at all (students).
    pub applies: bool,
    pub institution: Option<InstitutionRef>,
    /// Her institution's domains (the hint under the address field).
    pub domains: Vec<String>,
    /// The verified address, or the one a code was last sent to.
    pub email: Option<String>,
    pub verified: bool,
    pub verified_at: Option<DateTime<Utc>>,
    /// Confirmed by hand by an admin (not with a code).
    pub verified_by_admin: bool,
    pub pending: Option<PendingCode>,
    /// When a new code may be asked for; `None`: now.
    pub resend_at: Option<DateTime<Utc>>,
    pub codes_left_today: i64,
    pub code_ttl_minutes: i64,
    pub resend_after_seconds: i64,
}

/// The step's state for one account.
pub async fn status(db: &PgPool, user_id: Uuid, now: DateTime<Utc>) -> Result<Status, Error> {
    let mut conn = db.acquire().await?;
    let facts = load_facts(&mut conn, user_id, false).await?.ok_or(Refusal::UserNotFound)?;
    let latest = latest_code(&mut conn, user_id, false).await?;
    let last_any = latest_code(&mut conn, user_id, true).await?;
    let today = codes_on_day(&mut conn, user_id, now).await?;
    let pending = latest.as_ref().and_then(|c| {
        (c.consumed_at.is_none() && c.expires_at > now && c.attempts < MAX_ATTEMPTS).then(|| PendingCode {
            email: c.email.clone(),
            expires_at: c.expires_at,
            attempts_left: MAX_ATTEMPTS - c.attempts,
        })
    });
    let resend_at = last_any
        .as_ref()
        .map(|c| c.created_at + Duration::seconds(RESEND_AFTER_SECONDS))
        .filter(|t| *t > now);
    // Fix pass 1 (finding 2): her own limit, and no more than her latest
    // address still takes today (three codes per address across accounts).
    let mut codes_left_today = (MAX_CODES_PER_DAY - today).max(0);
    if let Some(c) = latest.as_ref() {
        let to_address = codes_to_address_on_day(&mut conn, &c.email, now).await?;
        codes_left_today = codes_left_today.min((MAX_CODES_PER_ADDRESS_PER_DAY - to_address).max(0));
    }
    Ok(Status {
        required: facts.required(),
        check_enabled: facts.check_on,
        applies: facts.role.is_some_and(crate::authz::university_email_applies),
        institution: facts.university_code.clone().map(|code| InstitutionRef {
            code,
            name_ar: facts.institution_name_ar.clone(),
            name_en: facts.institution_name_en.clone(),
        }),
        domains: facts.domains.clone(),
        email: facts.email.clone(),
        verified: facts.verified_at.is_some(),
        verified_at: facts.verified_at,
        verified_by_admin: facts.verified_by.is_some(),
        pending,
        resend_at,
        codes_left_today,
        code_ttl_minutes: CODE_TTL_MINUTES,
        resend_after_seconds: RESEND_AFTER_SECONDS,
    })
}

/// Sends a new code to `raw_email` (queued as the security e-mail
/// [`TEMPLATE_KEY`] to the university address, in the same transaction as the
/// code row). The previous code stops working.
pub async fn request_code(
    db: &PgPool,
    config: &AppConfig,
    user_id: Uuid,
    raw_email: &str,
    now: DateTime<Utc>,
) -> Result<Status, Error> {
    let mut tx = db.begin().await?;
    let facts = load_facts(&mut tx, user_id, true).await?.ok_or(Refusal::UserNotFound)?;
    if !facts.required() {
        return Err(Refusal::NotRequired.into());
    }
    let email = normalize_email(raw_email)?;
    if !domain_allowed(&email, &facts.domains) {
        return Err(Refusal::WrongDomain.into());
    }
    // Fix pass 1 (finding 7): the limits first, so "taken" costs a try.
    if codes_on_day(&mut tx, user_id, now).await? >= MAX_CODES_PER_DAY {
        return Err(Refusal::DailyCodeLimit.into());
    }
    if let Some(last) = latest_code(&mut tx, user_id, true).await? {
        let ready = last.created_at + Duration::seconds(RESEND_AFTER_SECONDS);
        if now < ready {
            let wait = (ready - now).num_milliseconds();
            let retry_after = (wait + 999) / 1000;
            return Err(Refusal::ResendTooSoon { retry_after: retry_after.max(1) }.into());
        }
    }
    if taken_by_other(&mut tx, user_id, &email).await? {
        // A row that is never a valid code: it counts for the day and the
        // 60 s rule; her pending code (if any) keeps working.
        sqlx::query(
            "INSERT INTO university_email_codes (id, user_id, email, code_hash, expires_at, attempts, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $5)",
        )
        .bind(Uuid::new_v4())
        .bind(user_id)
        .bind(&email)
        .bind(REFUSED_TAKEN)
        .bind(now)
        .bind(MAX_ATTEMPTS)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Err(Refusal::EmailTaken.into());
    }
    // Fix pass 1 (finding 2): at most 3 codes a day to one address, across
    // all accounts. The advisory lock serialises requests for one address
    // (the user-row lock above serialises one account only).
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("university_email_address:{}", canonical_email(&email)))
        .execute(&mut *tx)
        .await?;
    if codes_to_address_on_day(&mut tx, &email, now).await? >= MAX_CODES_PER_ADDRESS_PER_DAY {
        return Err(Refusal::DailyCodeLimit.into());
    }

    // A new code replaces the earlier ones.
    sqlx::query(
        "UPDATE university_email_codes SET expires_at = $2 \
         WHERE user_id = $1 AND consumed_at IS NULL AND expires_at > $2",
    )
    .bind(user_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    let id = Uuid::new_v4();
    let code = new_code();
    sqlx::query(
        "INSERT INTO university_email_codes (id, user_id, email, code_hash, expires_at, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(user_id)
    .bind(&email)
    .bind(code_hash(&config.jwt_secret, id, &code))
    .bind(now + Duration::minutes(CODE_TTL_MINUTES))
    .bind(now)
    .execute(&mut *tx)
    .await?;

    // The address waits unverified (the admin sees it on the user page).
    sqlx::query("UPDATE users SET university_email = $2 WHERE id = $1")
        .bind(user_id)
        .bind(&email)
        .execute(&mut *tx)
        .await?;

    if !config.notifications_enabled {
        tracing::warn!(user_id = %user_id, "university e-mail code made but e-mail is off (NOTIFICATIONS_ENABLED)");
    }
    // No name in this mail: the address was typed by the account holder and
    // is not verified yet (it may be someone else's).
    let vars = crate::notifications::TemplateVars::new().with("code", code.as_str());
    crate::notifications::enqueue_in_tx(
        &mut tx,
        config,
        TEMPLATE_KEY,
        &facts.preferred_language,
        &email,
        Some(user_id),
        vars,
    )
    .await?;
    tx.commit().await?;
    tracing::info!(user_id = %user_id, "university e-mail code sent");
    status(db, user_id, now).await
}

/// Checks a typed code against the latest one. A wrong code counts an attempt
/// (kept even though the call fails); the fifth wrong one kills the code. The
/// right one marks the address verified and the code used.
pub async fn verify_code(
    db: &PgPool,
    config: &AppConfig,
    user_id: Uuid,
    raw_code: &str,
    now: DateTime<Utc>,
) -> Result<(), Error> {
    let mut tx = db.begin().await?;
    let facts = load_facts(&mut tx, user_id, true).await?.ok_or(Refusal::UserNotFound)?;
    if !facts.required() {
        return Err(Refusal::NotRequired.into());
    }
    let code = normalize_code(raw_code).ok_or(Refusal::InvalidCode)?;
    let row = latest_code(&mut tx, user_id, false).await?.ok_or(Refusal::NoCode)?;
    if row.consumed_at.is_some() {
        return Err(Refusal::CodeUsed.into());
    }
    if row.attempts >= MAX_ATTEMPTS {
        return Err(Refusal::TooManyAttempts.into());
    }
    if row.expires_at <= now {
        return Err(Refusal::CodeExpired.into());
    }
    if !constant_time_eq(&code_hash(&config.jwt_secret, row.id, &code), &row.code_hash) {
        let attempts = row.attempts + 1;
        sqlx::query("UPDATE university_email_codes SET attempts = $2 WHERE id = $1")
            .bind(row.id)
            .bind(attempts)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Err(if attempts >= MAX_ATTEMPTS {
            Refusal::TooManyAttempts
        } else {
            Refusal::CodeWrong { attempts_left: MAX_ATTEMPTS - attempts }
        }
        .into());
    }
    // Her institution (or its domains) may have changed since the code was sent.
    if !domain_allowed(&row.email, &facts.domains) {
        return Err(Refusal::WrongDomain.into());
    }
    if taken_by_other(&mut tx, user_id, &row.email).await? {
        return Err(Refusal::EmailTaken.into());
    }
    sqlx::query("UPDATE university_email_codes SET consumed_at = $2 WHERE id = $1")
        .bind(row.id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    let res = sqlx::query(
        "UPDATE users SET university_email = $2, university_email_verified_at = $3, \
         university_email_verified_by = NULL WHERE id = $1",
    )
    .bind(user_id)
    .bind(&row.email)
    .bind(now)
    .execute(&mut *tx)
    .await;
    match res {
        Ok(_) => {}
        // Another account verified the same address a moment ago.
        Err(e) if is_unique_violation(&e) => return Err(Refusal::EmailTaken.into()),
        Err(e) => return Err(e.into()),
    }
    tx.commit().await?;
    tracing::info!(user_id = %user_id, "university e-mail verified with a code");
    Ok(())
}

/// The admin marks a student verified by hand (a code cannot reach her).
/// `raw_email`: the address to record; absent, the one she typed (if any).
/// Writes a `university_email_verified` audit row in the same transaction.
pub async fn verify_manually(
    db: &PgPool,
    who: crate::audit::Who<'_>,
    admin_id: Uuid,
    user_id: Uuid,
    raw_email: Option<&str>,
    ip: Option<IpAddr>,
    now: DateTime<Utc>,
) -> Result<(), Error> {
    let mut tx = db.begin().await?;
    let facts = load_facts(&mut tx, user_id, true).await?.ok_or(Refusal::UserNotFound)?;
    if !facts.role.is_some_and(crate::authz::university_email_applies) {
        return Err(Refusal::NotStudent.into());
    }
    if facts.verified_at.is_some() {
        return Err(Refusal::AlreadyVerified.into());
    }
    let email = match raw_email.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(normalize_email(raw)?),
        None => facts.email.clone(),
    };
    if let Some(e) = email.as_deref() {
        if taken_by_other(&mut tx, user_id, e).await? {
            return Err(Refusal::EmailTaken.into());
        }
    }
    let res = sqlx::query(
        "UPDATE users SET university_email = $2, university_email_verified_at = $3, \
         university_email_verified_by = $4 WHERE id = $1",
    )
    .bind(user_id)
    .bind(email.as_deref())
    .bind(now)
    .bind(admin_id)
    .execute(&mut *tx)
    .await;
    match res {
        Ok(_) => {}
        Err(e) if is_unique_violation(&e) => return Err(Refusal::EmailTaken.into()),
        Err(e) => return Err(e.into()),
    }
    crate::audit::record(
        &mut tx,
        who,
        crate::audit::Action::UniversityEmailVerified,
        crate::audit::Target::user(user_id, &facts.sign_in_email),
        serde_json::json!({ "email": email, "manual": true }),
        ip,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_pending_student_is_required() {
        use Role::*;
        assert!(required(Some(Student), true, true, false));
        // Staff never.
        for r in [Admin, Supervisor, Teacher] {
            assert!(!required(Some(r), true, true, false), "{r:?}");
        }
        assert!(!required(None, true, true, false));
        // Switch off, no domains, verified.
        assert!(!required(Some(Student), false, true, false));
        assert!(!required(Some(Student), true, false, false));
        assert!(!required(Some(Student), true, true, true));
    }

    #[test]
    fn domains_are_lowercase_names_without_at_or_wildcards() {
        assert_eq!(validate_domain(" UTAS.edu.OM "), Ok("utas.edu.om".to_string()));
        assert_eq!(validate_domain("chs-ibra.moh.gov.om"), Ok("chs-ibra.moh.gov.om".to_string()));
        for bad in [
            "", "om", "@utas.edu.om", "student@utas.edu.om", "*.utas.edu.om", "utas..edu.om", ".utas.edu.om",
            "utas.edu.om.", "-utas.edu.om", "utas-.edu.om", "utas edu.om", "utas_edu.om", "10.0.0.1", "جامعة.om",
        ] {
            assert_eq!(validate_domain(bad), Err(ERR_INVALID_DOMAIN), "{bad:?}");
        }
        assert_eq!(
            validate_domains(&["a.om", "A.om", "b.om"]),
            Ok(vec!["a.om".to_string(), "b.om".to_string()])
        );
        let many: Vec<String> = (0..11).map(|i| format!("d{i}.om")).collect();
        assert_eq!(validate_domains(&many), Err(ERR_TOO_MANY_DOMAINS));
        assert_eq!(validate_domains::<&str>(&[]), Ok(vec![]));
    }

    #[test]
    fn domain_match_is_exact_and_case_insensitive() {
        let domains = vec!["utas.edu.om".to_string()];
        assert!(domain_allowed("s1@utas.edu.om", &domains));
        assert!(domain_allowed("S1@UTAS.edu.om", &domains));
        assert!(!domain_allowed("s1@student.utas.edu.om", &domains), "sub-domain");
        assert!(!domain_allowed("s1@utas.edu.om.evil.com", &domains));
        assert!(!domain_allowed("s1@xutas.edu.om", &domains));
        assert!(!domain_allowed("s1@utas.edu.om", &[]));
        assert!(!domain_allowed("utas.edu.om", &domains));
    }

    #[test]
    fn f13_canonical_address_drops_the_plus_tag() {
        assert_eq!(canonical_email("Sara+1@UTAS.edu.om"), "sara@utas.edu.om");
        assert_eq!(canonical_email("sara+a+b@utas.edu.om"), "sara@utas.edu.om");
        assert_eq!(canonical_email("sara@utas.edu.om"), "sara@utas.edu.om");
        assert_eq!(normalize_email("s+tag@utas.edu.om"), Ok("s+tag@utas.edu.om".to_string()), "stored as typed");
        assert_eq!(normalize_email("+tag@utas.edu.om"), Err(Refusal::InvalidEmail));
    }

    #[test]
    fn email_is_trimmed_lowercased_and_checked() {
        assert_eq!(normalize_email("  Sara@UTAS.edu.om "), Ok("sara@utas.edu.om".to_string()));
        for bad in ["", "sara", "@utas.edu.om", "sara@", "sa ra@utas.edu.om", "a@b@utas.edu.om", "sara@utas"] {
            assert_eq!(normalize_email(bad), Err(Refusal::InvalidEmail), "{bad:?}");
        }
    }

    #[test]
    fn codes_are_six_digits_and_arabic_digits_are_accepted() {
        for _ in 0..200 {
            let c = new_code();
            assert_eq!(c.len(), 6);
            assert!(c.chars().all(|d| d.is_ascii_digit()));
        }
        assert_eq!(normalize_code(" 012 345 "), Some("012345".to_string()));
        assert_eq!(normalize_code("٠١٢٣٤٥"), Some("012345".to_string()));
        assert_eq!(normalize_code("۰۱۲۳۴۵"), Some("012345".to_string()));
        assert_eq!(normalize_code("12345"), None);
        assert_eq!(normalize_code("1234567"), None);
        assert_eq!(normalize_code("12a456"), None);
    }

    #[test]
    fn hash_is_keyed_and_bound_to_the_row() {
        let id = Uuid::from_u128(1);
        let h = code_hash("secret-a", id, "123456");
        assert_eq!(h.len(), 64);
        assert!(!h.contains("123456"));
        assert_eq!(h, code_hash("secret-a", id, "123456"));
        assert_ne!(h, code_hash("secret-b", id, "123456"), "another secret");
        assert_ne!(h, code_hash("secret-a", Uuid::from_u128(2), "123456"), "another row");
        assert_ne!(h, code_hash("secret-a", id, "123457"));
        // A plain SHA-256 of the code is not what is stored.
        use sha2::{Digest, Sha256};
        let plain: String = Sha256::digest(b"123456").iter().map(|b| format!("{b:02x}")).collect();
        assert_ne!(h, plain);
    }

    #[test]
    fn refusal_codes_are_distinct() {
        let all = [
            Refusal::NotRequired,
            Refusal::InvalidEmail,
            Refusal::WrongDomain,
            Refusal::EmailTaken,
            Refusal::ResendTooSoon { retry_after: 1 },
            Refusal::DailyCodeLimit,
            Refusal::NoCode,
            Refusal::InvalidCode,
            Refusal::CodeExpired,
            Refusal::CodeWrong { attempts_left: 1 },
            Refusal::CodeUsed,
            Refusal::TooManyAttempts,
            Refusal::AlreadyVerified,
            Refusal::NotStudent,
            Refusal::Required,
            Refusal::UserNotFound,
        ];
        let mut codes: Vec<&str> = all.iter().map(|r| r.code()).collect();
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
    }
}
