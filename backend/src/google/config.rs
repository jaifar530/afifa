// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-009 settings for Google Calendar sync and the Google Meet venue.
//!
//! Loaded from the environment by [`GoogleConfig::from_env`]. Missing or invalid
//! values never stop the backend: the calendar features then report themselves
//! as off and their endpoints answer `409 google_calendar_disabled`.

use std::fmt;

use base64::Engine;

/// Google's production endpoints. Tests point these at a mock server.
pub const DEFAULT_OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const DEFAULT_OAUTH_REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
pub const DEFAULT_CALENDAR_API_BASE: &str = "https://www.googleapis.com/calendar/v3";
/// AF-035: the Google Meet REST API (`GOOGLE_MEET_API_BASE`).
pub const DEFAULT_MEET_API_BASE: &str = "https://meet.googleapis.com/v2";

/// The only Calendar scope Afifa asks for (plan D3).
pub const CALENDAR_SCOPE: &str = "https://www.googleapis.com/auth/calendar.events.owned";

/// AF-035 (plan 5.1): the only Meet permission Afifa asks for. It creates a
/// room and reads and changes only the rooms Afifa made.
pub const MEET_SCOPE: &str = "https://www.googleapis.com/auth/meetings.space.created";

/// Current version of `GOOGLE_TOKEN_KEY`, stored next to every encrypted token.
pub const TOKEN_KEY_VERSION: i16 = 1;

#[derive(Clone)]
pub struct GoogleConfig {
    /// Same value as `AppConfig::google_client_id` (`GOOGLE_CLIENT_ID`).
    pub client_id: Option<String>,
    /// `GOOGLE_CLIENT_SECRET`, server only.
    pub client_secret: Option<String>,
    /// `GOOGLE_TOKEN_KEY`: 32 random bytes, base64. `None` when missing or invalid.
    pub token_key: Option<[u8; 32]>,
    /// `GOOGLE_CALENDAR_ENABLED` (default false).
    pub calendar_enabled: bool,
    /// `GOOGLE_MEET_ENABLED` (default false). Needs the calendar too.
    pub meet_enabled: bool,
    /// `GOOGLE_RPM_PER_USER` (default 60): Calendar calls per minute per teacher.
    pub rpm_per_user: u32,
    /// `GOOGLE_RPM_TOTAL` (default 1000): Calendar calls per minute in total.
    pub rpm_total: u32,
    /// `GOOGLE_OAUTH_TOKEN_URL`.
    pub oauth_token_url: String,
    /// `GOOGLE_OAUTH_REVOKE_URL`.
    pub oauth_revoke_url: String,
    /// `GOOGLE_CALENDAR_API_BASE` (no trailing slash).
    pub calendar_api_base: String,
    /// AF-035: `GOOGLE_MEET_API_BASE` (no trailing slash).
    pub meet_api_base: String,
    /// `GOOGLE_OAUTH_REDIRECT_URI` used in the code exchange. GIS popup mode:
    /// `postmessage` (default) or the page origin; live test T1.3 decides.
    pub redirect_uri: String,
    /// Delay before re-reading an event whose Meet link is still being created.
    pub meet_poll_delay_secs: i64,
}

fn env_flag(name: &str) -> bool {
    std::env::var(name)
        .map(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn env_u32(name: &str, default: u32) -> u32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(default)
}

/// Decode a base64 (standard or URL-safe, padded or not) 32-byte key.
pub fn parse_token_key(raw: &str) -> Option<[u8; 32]> {
    let raw = raw.trim();
    let engines = [
        base64::engine::general_purpose::STANDARD,
        base64::engine::general_purpose::STANDARD_NO_PAD,
        base64::engine::general_purpose::URL_SAFE,
        base64::engine::general_purpose::URL_SAFE_NO_PAD,
    ];
    for engine in engines {
        if let Ok(bytes) = engine.decode(raw) {
            if bytes.len() == 32 {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes);
                return Some(key);
            }
        }
    }
    None
}

impl GoogleConfig {
    pub fn from_env() -> Self {
        let token_key = match env_nonempty("GOOGLE_TOKEN_KEY") {
            None => None,
            Some(raw) => {
                let key = parse_token_key(&raw);
                if key.is_none() {
                    tracing::warn!(
                        "GOOGLE_TOKEN_KEY is not 32 bytes of base64; Google Calendar stays off"
                    );
                }
                key
            }
        };
        Self {
            client_id: env_nonempty("GOOGLE_CLIENT_ID"),
            client_secret: env_nonempty("GOOGLE_CLIENT_SECRET"),
            token_key,
            calendar_enabled: env_flag("GOOGLE_CALENDAR_ENABLED"),
            meet_enabled: env_flag("GOOGLE_MEET_ENABLED"),
            rpm_per_user: env_u32("GOOGLE_RPM_PER_USER", 60),
            rpm_total: env_u32("GOOGLE_RPM_TOTAL", 1000),
            oauth_token_url: env_nonempty("GOOGLE_OAUTH_TOKEN_URL")
                .unwrap_or_else(|| DEFAULT_OAUTH_TOKEN_URL.to_string()),
            oauth_revoke_url: env_nonempty("GOOGLE_OAUTH_REVOKE_URL")
                .unwrap_or_else(|| DEFAULT_OAUTH_REVOKE_URL.to_string()),
            calendar_api_base: env_nonempty("GOOGLE_CALENDAR_API_BASE")
                .map(|s| s.trim_end_matches('/').to_string())
                .unwrap_or_else(|| DEFAULT_CALENDAR_API_BASE.to_string()),
            meet_api_base: env_nonempty("GOOGLE_MEET_API_BASE")
                .map(|s| s.trim_end_matches('/').to_string())
                .unwrap_or_else(|| DEFAULT_MEET_API_BASE.to_string()),
            redirect_uri: env_nonempty("GOOGLE_OAUTH_REDIRECT_URI")
                .unwrap_or_else(|| "postmessage".to_string()),
            meet_poll_delay_secs: 5,
        }
    }

    /// A config with everything off (used when nothing is set).
    pub fn disabled() -> Self {
        Self {
            client_id: None,
            client_secret: None,
            token_key: None,
            calendar_enabled: false,
            meet_enabled: false,
            rpm_per_user: 60,
            rpm_total: 1000,
            oauth_token_url: DEFAULT_OAUTH_TOKEN_URL.to_string(),
            oauth_revoke_url: DEFAULT_OAUTH_REVOKE_URL.to_string(),
            calendar_api_base: DEFAULT_CALENDAR_API_BASE.to_string(),
            meet_api_base: DEFAULT_MEET_API_BASE.to_string(),
            redirect_uri: "postmessage".to_string(),
            meet_poll_delay_secs: 5,
        }
    }

    /// Calendar sync can run: switched on and the client ID, secret and key are present.
    pub fn calendar_ready(&self) -> bool {
        self.calendar_enabled
            && self.client_id.is_some()
            && self.client_secret.is_some()
            && self.token_key.is_some()
    }

    /// Meet venue can be chosen: the calendar works and Meet is switched on.
    pub fn meet_ready(&self) -> bool {
        self.calendar_ready() && self.meet_enabled
    }

    /// AF-035 (plan 5.6): Afifa can make Meet rooms through the Meet API: the
    /// client ID, client secret and token key are present. Independent of the
    /// calendar; who may use it is the admin switch `meet_auto_mode`.
    pub fn meet_api_ready(&self) -> bool {
        self.client_id.is_some() && self.client_secret.is_some() && self.token_key.is_some()
    }
}

impl Default for GoogleConfig {
    fn default() -> Self {
        Self::disabled()
    }
}

/// Never print secrets.
impl fmt::Debug for GoogleConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GoogleConfig")
            .field("client_id_set", &self.client_id.is_some())
            .field("client_secret_set", &self.client_secret.is_some())
            .field("token_key_set", &self.token_key.is_some())
            .field("calendar_enabled", &self.calendar_enabled)
            .field("meet_enabled", &self.meet_enabled)
            .field("rpm_per_user", &self.rpm_per_user)
            .field("rpm_total", &self.rpm_total)
            .field("oauth_token_url", &self.oauth_token_url)
            .field("oauth_revoke_url", &self.oauth_revoke_url)
            .field("calendar_api_base", &self.calendar_api_base)
            .field("meet_api_base", &self.meet_api_base)
            .field("redirect_uri", &self.redirect_uri)
            .finish()
    }
}

/// Keys added to `GET /api/config`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PublicGoogleFeatures {
    pub google_calendar_enabled: bool,
    /// AF-030: always false. Calendar-made Meet links are no longer requested
    /// (`GOOGLE_MEET_ENABLED` is not read for delivery); the key stays until
    /// the website no longer reads it. Meet delivery is
    /// `meet_delivery_enabled` (the admin switch).
    pub google_meet_enabled: bool,
}

impl PublicGoogleFeatures {
    pub fn from_config(cfg: &GoogleConfig) -> Self {
        Self {
            google_calendar_enabled: cfg.calendar_ready(),
            google_meet_enabled: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_key_accepts_standard_and_url_safe_base64() {
        let bytes = [7u8; 32];
        let std = base64::engine::general_purpose::STANDARD.encode(bytes);
        let url = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        assert_eq!(parse_token_key(&std), Some(bytes));
        assert_eq!(parse_token_key(&url), Some(bytes));
    }

    #[test]
    fn token_key_rejects_wrong_length_and_garbage() {
        let short = base64::engine::general_purpose::STANDARD.encode([1u8; 16]);
        assert_eq!(parse_token_key(&short), None);
        assert_eq!(parse_token_key("not base64 !!"), None);
    }

    #[test]
    fn ready_flags_need_every_piece() {
        let mut cfg = GoogleConfig::disabled();
        assert!(!cfg.calendar_ready());
        cfg.calendar_enabled = true;
        cfg.client_id = Some("id".into());
        cfg.client_secret = Some("secret".into());
        assert!(!cfg.calendar_ready(), "no key yet");
        cfg.token_key = Some([0u8; 32]);
        assert!(cfg.calendar_ready());
        assert!(!cfg.meet_ready());
        cfg.meet_enabled = true;
        assert!(cfg.meet_ready());
        cfg.calendar_enabled = false;
        assert!(!cfg.meet_ready(), "Meet needs the calendar");
    }

    #[test]
    fn meet_api_needs_the_client_and_the_key_but_not_the_calendar() {
        let mut cfg = GoogleConfig::disabled();
        assert!(!cfg.meet_api_ready());
        cfg.client_id = Some("id".into());
        cfg.client_secret = Some("secret".into());
        assert!(!cfg.meet_api_ready(), "no key yet");
        cfg.token_key = Some([0u8; 32]);
        assert!(cfg.meet_api_ready());
        assert!(!cfg.calendar_ready(), "the calendar stays off");
        assert_eq!(
            GoogleConfig::disabled().meet_api_base,
            DEFAULT_MEET_API_BASE
        );
    }

    #[test]
    fn debug_output_hides_secrets() {
        let mut cfg = GoogleConfig::disabled();
        cfg.client_secret = Some("very-secret-value".into());
        cfg.token_key = Some([9u8; 32]);
        let out = format!("{cfg:?}");
        assert!(!out.contains("very-secret-value"));
        assert!(out.contains("client_secret_set: true"));
    }
}
