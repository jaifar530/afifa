// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-013: per-user notification preferences.
//!
//! Every user can switch off categories of notifications. Default: everything on.
//! A user without a `notification_preferences` row receives everything.
//! Account and security emails (verification, password reset) and personal
//! messages written by an admin are never switchable.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// A switchable category. The `column()` name is a column of `notification_preferences`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// Being a guest on the teacher's Google Calendar events (AF-009).
    CalendarInvites,
    /// Afifa's own invitation and enrollment emails.
    InvitationEmails,
    /// Reminders before a session.
    SessionReminders,
    /// Session cancelled or rescheduled.
    SessionUpdates,
    /// Everything else that is not essential.
    OtherEmails,
}

impl Category {
    pub const ALL: [Category; 5] = [
        Category::CalendarInvites,
        Category::InvitationEmails,
        Category::SessionReminders,
        Category::SessionUpdates,
        Category::OtherEmails,
    ];

    /// Column in `notification_preferences`. Only these fixed names are ever put into SQL.
    pub fn column(self) -> &'static str {
        match self {
            Category::CalendarInvites => "calendar_invites",
            Category::InvitationEmails => "invitation_emails",
            Category::SessionReminders => "session_reminders",
            Category::SessionUpdates => "session_updates",
            Category::OtherEmails => "other_emails",
        }
    }
}

/// What a template key falls under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailClass {
    /// Always sent: account, security, or a personal message from an admin.
    Always,
    Switchable(Category),
}

/// Classify every email template. A test checks that every template in
/// `templates.rs` is listed here, so a new email can't skip the decision.
pub fn classify_template(template_key: &str) -> Option<EmailClass> {
    use Category::*;
    use EmailClass::*;
    Some(match template_key {
        "welcome_verify" | "password_reset" => Always,
        // AF-019 phase 2: how invited staff learn how to sign in.
        "staff_invite" => Always,
        // AF-024: the university e-mail code (security; to the university address).
        "university_email_code" => Always,
        "student_custom_message" | "teacher_custom_message" => Always,
        "halaqah_invite"
        | "enrollment_requested"
        | "enrollment_approved"
        | "enrollment_rejected"
        | "enrollment_removed" => Switchable(InvitationEmails),
        "session_reminder" | "teacher_session_nudge" => Switchable(SessionReminders),
        // AF-024 phase D: title reminders join the reminders category (study
        // 4.4); the attendance reminder and the notice to the مشرفة are the
        // owner's rule (C4), so they cannot be switched off.
        "title_reminder" => Switchable(SessionReminders),
        "attendance_reminder" | "attendance_notice" => Always,
        "session_cancelled" | "session_rescheduled" => Switchable(SessionUpdates),
        // AF-024 phase B: the launch e-mail is work for the أميرة (always
        // sent); a changed place is a change of her students' حلقة.
        "course_launch" => Always,
        // AF-024 phase E: the answer to her own change request (D9) is work
        // for the أميرة, like the launch e-mail.
        "change_request_decided" => Always,
        "place_changed" => Switchable(SessionUpdates),
        // Fix pass 1 (finding 10): her series was re-timed (a session update).
        "series_retimed" => Switchable(SessionUpdates),
        // AF-024 phase C: the confirmation of her seat (or switch) follows the
        // enrolment e-mails, as `enrollment_approved` does.
        "series_subscribed" | "series_switched" => Switchable(InvitationEmails),
        "recitation_feedback"
        | "session_summary"
        | "profile_completion_reminder"
        | "first_session_guide"
        | "setup_incomplete"
        | "share_nudge"
        | "new_signup_digest"
        // AF-018: follows the "other e-mails" switch (plan section 6, decision 13).
        | "certificate_issued" => Switchable(OtherEmails),
        _ => return None,
    })
}

/// The category to check before queueing `template_key`. Unknown keys are treated
/// as "other" (switchable) rather than silently always sent.
pub fn category_for_template(template_key: &str) -> Option<Category> {
    match classify_template(template_key) {
        Some(EmailClass::Always) => None,
        Some(EmailClass::Switchable(c)) => Some(c),
        None => Some(Category::OtherEmails),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct Preferences {
    pub calendar_invites: bool,
    pub invitation_emails: bool,
    pub session_reminders: bool,
    pub session_updates: bool,
    pub other_emails: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            calendar_invites: true,
            invitation_emails: true,
            session_reminders: true,
            session_updates: true,
            other_emails: true,
        }
    }
}

/// Partial update: only the fields that are present change.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PreferencesPatch {
    pub calendar_invites: Option<bool>,
    pub invitation_emails: Option<bool>,
    pub session_reminders: Option<bool>,
    pub session_updates: Option<bool>,
    pub other_emails: Option<bool>,
}

impl Preferences {
    pub fn apply(mut self, patch: &PreferencesPatch) -> Self {
        if let Some(v) = patch.calendar_invites {
            self.calendar_invites = v;
        }
        if let Some(v) = patch.invitation_emails {
            self.invitation_emails = v;
        }
        if let Some(v) = patch.session_reminders {
            self.session_reminders = v;
        }
        if let Some(v) = patch.session_updates {
            self.session_updates = v;
        }
        if let Some(v) = patch.other_emails {
            self.other_emails = v;
        }
        self
    }
}

pub async fn load<'e, E>(executor: E, user_id: Uuid) -> Result<Preferences, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let row: Option<Preferences> = sqlx::query_as(
        "SELECT calendar_invites, invitation_emails, session_reminders, session_updates, other_emails \
         FROM notification_preferences WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(executor)
    .await?;
    Ok(row.unwrap_or_default())
}

pub async fn save<'e, E>(executor: E, user_id: Uuid, prefs: &Preferences) -> Result<(), sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query(
        "INSERT INTO notification_preferences \
         (user_id, calendar_invites, invitation_emails, session_reminders, session_updates, other_emails, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, NOW()) \
         ON CONFLICT (user_id) DO UPDATE SET \
           calendar_invites = EXCLUDED.calendar_invites, \
           invitation_emails = EXCLUDED.invitation_emails, \
           session_reminders = EXCLUDED.session_reminders, \
           session_updates = EXCLUDED.session_updates, \
           other_emails = EXCLUDED.other_emails, \
           updated_at = NOW()",
    )
    .bind(user_id)
    .bind(prefs.calendar_invites)
    .bind(prefs.invitation_emails)
    .bind(prefs.session_reminders)
    .bind(prefs.session_updates)
    .bind(prefs.other_emails)
    .execute(executor)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Unsubscribe token: `v1.<user_id>.<base64url(HMAC-SHA256(k, "afifa-unsub:" + user_id))>`
// where `k = HMAC-SHA256(JWT_SECRET, "afifa-unsub-key-v1")`. It only allows
// reading and changing that user's notification preferences. The key is
// derived for this purpose alone, so a token never doubles as anything signed
// with JWT_SECRET; the version lets every link of one version be revoked at
// once (a new version string, new key) without rotating the session secret.
// ---------------------------------------------------------------------------

const TOKEN_CONTEXT: &str = "afifa-unsub:";
/// Version of the token format and of its derived key.
const TOKEN_VERSION: &str = "v1";
const KEY_LABEL: &[u8] = b"afifa-unsub-key-v1";

pub(crate) fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut k = [0u8; BLOCK];
    if key.len() > BLOCK {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let inner = Sha256::new().chain_update(ipad).chain_update(msg).finalize();
    let outer = Sha256::new().chain_update(opad).chain_update(inner).finalize();
    outer.into()
}

/// The key unsubscribe tokens are signed with, derived from `JWT_SECRET`.
fn token_key(secret: &str) -> [u8; 32] {
    hmac_sha256(secret.as_bytes(), KEY_LABEL)
}

fn signature(secret: &str, user_id: Uuid) -> String {
    use base64::Engine;
    let mac = hmac_sha256(&token_key(secret), format!("{TOKEN_CONTEXT}{user_id}").as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mac)
}

pub fn sign_token(secret: &str, user_id: Uuid) -> String {
    format!("{TOKEN_VERSION}.{user_id}.{}", signature(secret, user_id))
}

/// Returns the user id when the token is valid. Tokens without the current
/// version prefix are refused.
pub fn verify_token(secret: &str, token: &str) -> Option<Uuid> {
    let rest = token.trim().strip_prefix(TOKEN_VERSION)?.strip_prefix('.')?;
    let (id, sig) = rest.split_once('.')?;
    let user_id = Uuid::parse_str(id).ok()?;
    let expected = signature(secret, user_id);
    // Constant-time compare (the length is not secret).
    if expected.len() != sig.len() {
        return None;
    }
    let diff = expected
        .bytes()
        .zip(sig.bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b));
    (diff == 0).then_some(user_id)
}

/// Link to the settings page, carrying a token so it works without signing in.
pub fn settings_url(app_base_url: &str, secret: &str, user_id: Uuid) -> String {
    let base = app_base_url.trim().trim_end_matches('/');
    format!("{base}/settings/notifications?token={}", sign_token(secret, user_id))
}

/// Footer line added to every switchable email.
pub fn footer_copy(locale: &str) -> (&'static str, &'static str) {
    match locale {
        "en" => ("Don't want these emails?", "Change your notification settings"),
        "fr" => ("Vous ne souhaitez plus recevoir ces e-mails ?", "Modifier vos préférences de notification"),
        _ => ("لا تريد هذه الرسائل؟", "غيّر إعدادات الإشعارات"),
    }
}

/// Marker that `templates::email_layout` puts in the HTML footer.
pub const FOOTER_MARKER: &str = "<!--afifa:prefs-->";

/// Put the preferences link into a rendered email (HTML at the marker, text at the end).
/// Without a link, the marker is removed.
pub fn apply_footer(html: &str, text: &str, locale: &str, link: Option<&str>) -> (String, String) {
    match link {
        None => (html.replace(FOOTER_MARKER, ""), text.to_string()),
        Some(url) => {
            let (lead, label) = footer_copy(locale);
            let href = url
                .replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let para = format!(
                "<p style=\"margin:8px 0 0;font-size:12px;line-height:1.5;color:#9CA3AF;text-align:center;\">\
                 {lead} <a href=\"{href}\" style=\"color:#00399E;text-decoration:underline;\">{label}</a></p>"
            );
            let html = html.replace(FOOTER_MARKER, &para);
            let text = format!("{text}\n{lead} {label}: {url}");
            (html, text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Template keys handled by `templates::render` (scanned from its source).
    fn template_keys_in_source() -> Vec<String> {
        let src = include_str!("templates.rs");
        let render_fn = src
            .split("pub fn render(")
            .nth(1)
            .expect("render fn")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        let mut keys = Vec::new();
        for line in render_fn.lines() {
            // Match arms of the top-level `match template_key` are indented 8 spaces.
            if !line.starts_with("        \"") || line.starts_with("         ") {
                continue;
            }
            let arm = line.split("=>").next().unwrap_or("");
            for part in arm.split('|') {
                let k = part.trim().trim_matches('"');
                if !k.is_empty() && k.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
                    keys.push(k.to_string());
                }
            }
        }
        keys
    }

    #[test]
    fn every_template_is_classified() {
        let keys = template_keys_in_source();
        assert!(keys.len() >= 20, "scanner found only {keys:?}");
        for k in &keys {
            assert!(classify_template(k).is_some(), "template `{k}` has no AF-013 category");
        }
    }

    #[test]
    fn security_emails_are_never_switchable() {
        for k in ["welcome_verify", "password_reset", "staff_invite", "university_email_code"] {
            assert_eq!(classify_template(k), Some(EmailClass::Always));
            assert_eq!(category_for_template(k), None);
        }
    }

    #[test]
    fn categories_map_as_designed() {
        assert_eq!(category_for_template("halaqah_invite"), Some(Category::InvitationEmails));
        assert_eq!(category_for_template("session_reminder"), Some(Category::SessionReminders));
        assert_eq!(category_for_template("session_cancelled"), Some(Category::SessionUpdates));
        assert_eq!(category_for_template("share_nudge"), Some(Category::OtherEmails));
        assert_eq!(category_for_template("something_new"), Some(Category::OtherEmails));
        // AF-018.
        assert_eq!(
            classify_template("certificate_issued"),
            Some(EmailClass::Switchable(Category::OtherEmails))
        );
    }

    #[test]
    fn defaults_are_all_on() {
        let p = Preferences::default();
        assert!(p.calendar_invites && p.invitation_emails && p.session_reminders && p.session_updates && p.other_emails);
    }

    #[test]
    fn patch_changes_only_given_fields() {
        let p = Preferences::default().apply(&PreferencesPatch {
            session_reminders: Some(false),
            ..Default::default()
        });
        assert!(!p.session_reminders);
        assert!(p.calendar_invites && p.invitation_emails && p.session_updates && p.other_emails);
    }

    #[test]
    fn hmac_matches_rfc4231_case_2() {
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }

    #[test]
    fn token_round_trip_and_tamper() {
        let id = Uuid::new_v4();
        let t = sign_token("secret-a", id);
        assert!(t.starts_with(&format!("v1.{id}.")), "{t}");
        assert_eq!(verify_token("secret-a", &t), Some(id));
        assert_eq!(verify_token("secret-a", &format!(" {t} ")), Some(id));
        assert_eq!(verify_token("secret-b", &t), None);
        let sig = t.rsplit_once('.').unwrap().1;
        let other = Uuid::new_v4();
        assert_eq!(verify_token("secret-a", &format!("v1.{other}.{sig}")), None);
        assert_eq!(verify_token("secret-a", "garbage"), None);
        assert_eq!(verify_token("secret-a", &format!("{t}x")), None);
        // Another version prefix, or none, is refused.
        assert_eq!(verify_token("secret-a", &format!("v2.{id}.{sig}")), None);
        assert_eq!(verify_token("secret-a", &format!("{id}.{sig}")), None);
    }

    #[test]
    fn token_is_signed_with_a_derived_key_not_the_secret_itself() {
        use base64::Engine;
        let id = Uuid::new_v4();
        let secret = "secret-a";
        let msg = format!("afifa-unsub:{id}");
        // The format before the derived key: HMAC straight with JWT_SECRET.
        let old_sig = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(hmac_sha256(secret.as_bytes(), msg.as_bytes()));
        assert_eq!(verify_token(secret, &format!("{id}.{old_sig}")), None);
        assert_eq!(verify_token(secret, &format!("v1.{id}.{old_sig}")), None);
        // The signature uses HMAC(JWT_SECRET, "afifa-unsub-key-v1") as its key.
        let key = hmac_sha256(secret.as_bytes(), b"afifa-unsub-key-v1");
        let sig = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hmac_sha256(&key, msg.as_bytes()));
        assert_eq!(sign_token(secret, id), format!("v1.{id}.{sig}"));
    }

    #[test]
    fn footer_is_inserted_or_removed() {
        let html = format!("<p>a</p>{FOOTER_MARKER}<p>b</p>");
        let (h, t) = apply_footer(&html, "body", "ar", Some("https://afifa.om/settings/notifications?token=a.b"));
        assert!(h.contains("غيّر إعدادات الإشعارات") && !h.contains(FOOTER_MARKER));
        assert!(t.ends_with("https://afifa.om/settings/notifications?token=a.b"));
        let (h, t) = apply_footer(&html, "body", "ar", None);
        assert_eq!(h, "<p>a</p><p>b</p>");
        assert_eq!(t, "body");
    }
}
