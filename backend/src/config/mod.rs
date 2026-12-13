// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use std::path::Path;

use anyhow::Result;

use crate::media::{LivekitConfig, MediaBackend};

fn load_dotenv() {
    let manifest_env = Path::new(env!("CARGO_MANIFEST_DIR")).join(".env");
    if let Err(e) = dotenvy::from_path_override(&manifest_env) {
        tracing::warn!(
            path = %manifest_env.display(),
            error = %e,
            "failed to parse backend/.env — quote values that contain spaces"
        );
        dotenvy::dotenv().ok();
    }
}

/// Settings from the environment. `Debug` is written by hand below so that
/// secrets never reach a log line.
#[derive(Clone)]
pub struct AppConfig {
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub jwt_secret: String,
    pub recordings_path: String,
    pub qf_env: String,
    pub qf_client_id: String,
    pub qf_client_secret: String,
    pub qf_audio_cdn_base_url: String,
    /// Selector for the media backend. Currently only `Livekit` is supported.
    /// Retained for future variants (e.g. a self-hosted mediasoup sidecar).
    #[allow(dead_code)]
    pub media_backend: MediaBackend,
    pub livekit: LivekitConfig,
    pub email_provider: String,
    pub resend_api_key: String,
    pub email_from_email: String,
    pub email_from_name: String,
    pub app_base_url: String,
    /// Public-facing app URL for share links (`{public_base_url}/s/{token}`).
    pub public_base_url: String,
    /// IANA timezone for formatting session times in emails (default Asia/Muscat, AF-024).
    pub app_display_tz: String,
    /// Local hour (0–23 in APP_DISPLAY_TZ) when the daily new-signup digest may send.
    pub digest_send_hour: u32,
    pub notifications_enabled: bool,
    /// Periodic teacher onboarding reminders (setup incomplete / share nudge).
    pub onboarding_emails_enabled: bool,
    /// Google Identity Services client ID for Sign in with Google (optional).
    pub google_client_id: Option<String>,
    /// AF-009 Google Calendar / Meet settings (`GOOGLE_*`).
    pub google: crate::google::GoogleConfig,
    /// `REGISTRATION_ENABLED` (default true). When false, `POST /api/auth/register`
    /// answers `503 registration_closed`.
    pub registration_enabled: bool,
    /// `REGISTRATION_MAX_PER_IP_PER_HOUR` (default 5, the value the production
    /// image uses when the variable is unset). Every register attempt counts.
    pub registration_max_per_ip_per_hour: u32,
    /// `REGISTRATION_GLOBAL_MAX_PER_10_MIN` (default 50): circuit breaker on the
    /// number of accounts created in the last 10 minutes.
    pub registration_global_max_per_10_min: u32,
    /// `TURNSTILE_SECRET_KEY` (optional). When set, register requires a valid
    /// Cloudflare Turnstile token.
    pub turnstile_secret_key: Option<String>,
    /// `WEBSITE_ORIGINS`: comma-separated origins allowed to read the public
    /// halaqat feed (`/api/public/halaqat`) from a browser.
    pub website_origins: Vec<String>,
    /// `RESEND_BASE_URL` (optional): Resend API base URL override.
    pub resend_base_url: Option<String>,
    /// `RESEND_RATE_LIMIT`: maximum Resend API requests per second (default 2).
    pub resend_rate_limit: u32,
    /// AF-024 `EMAIL_DAILY_BUDGET`: e-mails per Asia/Muscat day shared by the
    /// four classes (`notifications::budget`); default 100, `0` = no budget.
    pub email_daily_budget: u32,
    /// `PASSWORD_REGISTRATION_ENABLED` (default off): sign-up with e-mail and
    /// password. When off, new accounts come only through Google sign-in.
    pub password_registration_enabled: bool,
    /// `PASSWORD_LOGIN_ROLES` (default `admin`): roles that may sign in with a
    /// password; everyone else signs in with Google.
    pub password_login_roles: Vec<String>,
    /// AF-018: `CERTIFICATES_BLOCK_IJAZAH_WORDS`, `CERTIFICATE_RENDER_CONCURRENCY`,
    /// `CERTIFICATE_ASSETS_MAX_TOTAL_MB` (each with a default).
    pub certificates: crate::certificates::CertificateSettings,
}

/// `"<set>"` or `"<empty>"`: what `Debug` prints instead of a secret.
fn secret_state(value: &str) -> &'static str {
    if value.is_empty() {
        "<empty>"
    } else {
        "<set>"
    }
}

/// The database URL with its password replaced, for `Debug`.
pub fn mask_database_url(raw: &str) -> String {
    match reqwest::Url::parse(raw) {
        Ok(mut url) => {
            if url.password().is_some() {
                let _ = url.set_password(Some("***"));
            }
            url.to_string()
        }
        // Not a URL (a key=value string, say): print nothing of it.
        Err(_) => secret_state(raw).to_string(),
    }
}

impl std::fmt::Debug for AppConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("database_url", &mask_database_url(&self.database_url))
            .field("jwt_secret", &secret_state(&self.jwt_secret))
            .field("recordings_path", &self.recordings_path)
            .field("qf_env", &self.qf_env)
            .field("qf_client_id", &self.qf_client_id)
            .field("qf_client_secret", &secret_state(&self.qf_client_secret))
            .field("qf_audio_cdn_base_url", &self.qf_audio_cdn_base_url)
            .field("media_backend", &self.media_backend)
            .field("livekit", &self.livekit)
            .field("email_provider", &self.email_provider)
            .field("resend_api_key", &secret_state(&self.resend_api_key))
            .field("email_from_email", &self.email_from_email)
            .field("email_from_name", &self.email_from_name)
            .field("app_base_url", &self.app_base_url)
            .field("public_base_url", &self.public_base_url)
            .field("app_display_tz", &self.app_display_tz)
            .field("digest_send_hour", &self.digest_send_hour)
            .field("notifications_enabled", &self.notifications_enabled)
            .field("onboarding_emails_enabled", &self.onboarding_emails_enabled)
            .field("google_client_id", &self.google_client_id)
            .field("google", &self.google)
            .field("registration_enabled", &self.registration_enabled)
            .field("registration_max_per_ip_per_hour", &self.registration_max_per_ip_per_hour)
            .field("registration_global_max_per_10_min", &self.registration_global_max_per_10_min)
            .field(
                "turnstile_secret_key",
                &secret_state(self.turnstile_secret_key.as_deref().unwrap_or("")),
            )
            .field("website_origins", &self.website_origins)
            .field("resend_base_url", &self.resend_base_url)
            .field("resend_rate_limit", &self.resend_rate_limit)
            .field("email_daily_budget", &self.email_daily_budget)
            .field("password_registration_enabled", &self.password_registration_enabled)
            .field("password_login_roles", &self.password_login_roles)
            .field("certificates", &self.certificates)
            .finish()
    }
}

/// `true`/`yes`/`1` (any case, surrounding spaces ignored) mean on; anything
/// else means off; an unset variable gives `default`. Same rule as the
/// production image uses for `REGISTRATION_ENABLED`.
pub fn env_flag(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(v) => parse_flag(&v),
        Err(_) => default,
    }
}

pub fn parse_flag(value: &str) -> bool {
    matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "yes" | "1")
}

/// Unsigned integer from the environment; unset or unparsable gives `default`.
fn env_u32(name: &str, default: u32) -> u32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(default)
}

/// `WEBSITE_ORIGINS=https://a.example, https://b.example` → two origins.
pub fn parse_website_origins(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Roles a user can have (`users.role`): the keys of `authz::Role::ALL`
/// (a unit test in `authz` keeps them equal).
pub const USER_ROLES: [&str; 4] = ["admin", "supervisor", "teacher", "student"];

/// Password sign-in is for staff only unless `PASSWORD_LOGIN_ROLES` says otherwise.
pub const DEFAULT_PASSWORD_LOGIN_ROLES: &str = "admin";

/// `PASSWORD_LOGIN_ROLES=admin,teacher` → `["admin", "teacher"]`. Unknown roles
/// are dropped; unset, empty or nothing valid gives the default (`admin`).
pub fn parse_password_login_roles(raw: Option<&str>) -> Vec<String> {
    let parse = |s: &str| -> Vec<String> {
        let mut roles: Vec<String> = Vec::new();
        for part in s.split(',') {
            let role = part.trim().to_ascii_lowercase();
            if crate::authz::Role::parse(&role).is_some() && !roles.contains(&role) {
                roles.push(role);
            }
        }
        roles
    };
    let roles = raw.map(parse).unwrap_or_default();
    if roles.is_empty() {
        parse(DEFAULT_PASSWORD_LOGIN_ROLES)
    } else {
        roles
    }
}

pub const DEFAULT_REGISTRATION_MAX_PER_IP_PER_HOUR: u32 = 5;
pub const DEFAULT_REGISTRATION_GLOBAL_MAX_PER_10_MIN: u32 = 50;
pub const DEFAULT_RESEND_RATE_LIMIT: u32 = 2;

impl AppConfig {
    pub fn qf_auth_base_url(&self) -> String {
        if self.qf_env == "production" {
            "https://oauth2.quran.foundation".to_string()
        } else {
            "https://prelive-oauth2.quran.foundation".to_string()
        }
    }

    pub fn qf_api_base_url(&self) -> String {
        if self.qf_env == "production" {
            "https://apis.quran.foundation".to_string()
        } else {
            "https://apis-prelive.quran.foundation".to_string()
        }
    }

    pub fn load() -> Result<Self> {
        load_dotenv();

        Ok(Self {
            host: std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".into()),
            port: std::env::var("PORT").unwrap_or_else(|_| "3000".into()).parse()?,
            database_url: std::env::var("DATABASE_URL")?,
            jwt_secret: std::env::var("JWT_SECRET")?,
            recordings_path: std::env::var("RECORDINGS_PATH")
                .unwrap_or_else(|_| "./data/recordings".into()),
            qf_env: std::env::var("QF_ENV").unwrap_or_else(|_| "prelive".into()),
            qf_client_id: std::env::var("QF_CLIENT_ID").unwrap_or_default(),
            qf_client_secret: std::env::var("QF_CLIENT_SECRET").unwrap_or_default(),
            qf_audio_cdn_base_url: std::env::var("QF_AUDIO_CDN_BASE_URL")
                .unwrap_or_else(|_| "https://audio.qurancdn.com".into()),
            media_backend: std::env::var("APP_MEDIA_BACKEND")
                .unwrap_or_else(|_| "livekit".into())
                .parse()
                .unwrap_or(MediaBackend::Livekit),
            livekit: LivekitConfig {
                url: std::env::var("APP_LIVEKIT_URL")
                    .unwrap_or_else(|_| "ws://localhost:7880".into()),
                http_url: std::env::var("APP_LIVEKIT_HTTP_URL")
                    .unwrap_or_else(|_| "http://localhost:7880".into()),
                api_key: std::env::var("APP_LIVEKIT_API_KEY")
                    .unwrap_or_else(|_| "devkey".into()),
                api_secret: std::env::var("APP_LIVEKIT_API_SECRET")
                    .unwrap_or_else(|_| "secret".into()),
            },
            email_provider: std::env::var("EMAIL_PROVIDER")
                .unwrap_or_else(|_| "resend".into()),
            resend_api_key: std::env::var("RESEND_API_KEY").unwrap_or_default(),
            email_from_email: std::env::var("EMAIL_FROM_EMAIL")
                .unwrap_or_else(|_| "no-reply@maqraa.org".into()),
            email_from_name: std::env::var("EMAIL_FROM_NAME")
                .unwrap_or_else(|_| "عفيفة".into()),
            app_base_url: std::env::var("APP_BASE_URL")
                .unwrap_or_else(|_| "http://localhost:5173".into()),
            public_base_url: std::env::var("PUBLIC_BASE_URL").unwrap_or_else(|_| {
                std::env::var("APP_BASE_URL").unwrap_or_else(|_| "http://localhost:5173".into())
            }),
            app_display_tz: std::env::var("APP_DISPLAY_TZ")
                .unwrap_or_else(|_| crate::timezone::default_timezone().into()),
            digest_send_hour: std::env::var("DIGEST_SEND_HOUR")
                .unwrap_or_else(|_| "6".into())
                .parse()
                .unwrap_or(6)
                .min(23),
            notifications_enabled: std::env::var("NOTIFICATIONS_ENABLED")
                .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes"))
                .unwrap_or(false),
            onboarding_emails_enabled: std::env::var("ONBOARDING_EMAILS_ENABLED")
                .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes"))
                .unwrap_or(true),
            google_client_id: std::env::var("GOOGLE_CLIENT_ID")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            google: crate::google::GoogleConfig::from_env(),
            registration_enabled: env_flag("REGISTRATION_ENABLED", true),
            registration_max_per_ip_per_hour: env_u32(
                "REGISTRATION_MAX_PER_IP_PER_HOUR",
                DEFAULT_REGISTRATION_MAX_PER_IP_PER_HOUR,
            ),
            registration_global_max_per_10_min: env_u32(
                "REGISTRATION_GLOBAL_MAX_PER_10_MIN",
                DEFAULT_REGISTRATION_GLOBAL_MAX_PER_10_MIN,
            ),
            turnstile_secret_key: std::env::var("TURNSTILE_SECRET_KEY")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            website_origins: parse_website_origins(
                &std::env::var("WEBSITE_ORIGINS").unwrap_or_default(),
            ),
            resend_base_url: std::env::var("RESEND_BASE_URL")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            resend_rate_limit: env_u32("RESEND_RATE_LIMIT", DEFAULT_RESEND_RATE_LIMIT).max(1),
            email_daily_budget: env_u32(
                "EMAIL_DAILY_BUDGET",
                crate::notifications::budget::DEFAULT_DAILY_BUDGET,
            ),
            password_registration_enabled: env_flag("PASSWORD_REGISTRATION_ENABLED", false),
            password_login_roles: parse_password_login_roles(
                std::env::var("PASSWORD_LOGIN_ROLES").ok().as_deref(),
            ),
            certificates: crate::certificates::CertificateSettings::from_env(),
        })
    }

    /// May this role sign in (and reset or set a password) with a password?
    pub fn password_login_allowed(&self, role: &str) -> bool {
        self.password_login_roles.iter().any(|r| r == role)
    }

    /// `/api/config` value: `"all"` when every role may use a password,
    /// otherwise `"staff_only"`.
    pub fn password_login_mode(&self) -> &'static str {
        if USER_ROLES.iter().all(|r| self.password_login_allowed(r)) {
            "all"
        } else {
            "staff_only"
        }
    }

    /// Config for unit tests: no environment, no `.env`, production defaults.
    #[doc(hidden)]
    pub fn for_tests() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 0,
            database_url: "postgres://localhost/unused".into(),
            jwt_secret: "test-secret-test-secret-test-secret-test-secret".into(),
            recordings_path: "./data/recordings".into(),
            qf_env: "prelive".into(),
            qf_client_id: String::new(),
            qf_client_secret: String::new(),
            qf_audio_cdn_base_url: "https://audio.qurancdn.com".into(),
            media_backend: MediaBackend::Livekit,
            livekit: LivekitConfig {
                url: "ws://localhost:7880".into(),
                http_url: "http://localhost:7880".into(),
                api_key: "devkey".into(),
                api_secret: "secret".into(),
            },
            email_provider: "resend".into(),
            resend_api_key: String::new(),
            email_from_email: "no-reply@example.com".into(),
            email_from_name: "عفيفة".into(),
            app_base_url: "http://localhost:5173".into(),
            public_base_url: "http://localhost:5173".into(),
            app_display_tz: "Asia/Muscat".into(),
            digest_send_hour: 6,
            notifications_enabled: false,
            onboarding_emails_enabled: false,
            google_client_id: None,
            google: crate::google::GoogleConfig::disabled(),
            registration_enabled: true,
            registration_max_per_ip_per_hour: DEFAULT_REGISTRATION_MAX_PER_IP_PER_HOUR,
            registration_global_max_per_10_min: DEFAULT_REGISTRATION_GLOBAL_MAX_PER_10_MIN,
            turnstile_secret_key: None,
            website_origins: Vec::new(),
            resend_base_url: None,
            resend_rate_limit: DEFAULT_RESEND_RATE_LIMIT,
            email_daily_budget: crate::notifications::budget::DEFAULT_DAILY_BUDGET,
            password_registration_enabled: false,
            password_login_roles: parse_password_login_roles(None),
            certificates: crate::certificates::CertificateSettings::default(),
        }
    }
}

#[cfg(test)]
mod registration_config_tests {
    use super::*;

    #[test]
    fn flag_parsing_matches_production() {
        for on in ["true", "TRUE", " yes ", "1", "Yes"] {
            assert!(parse_flag(on), "{on:?} should be on");
        }
        for off in ["false", "0", "no", "off", "", "enabled"] {
            assert!(!parse_flag(off), "{off:?} should be off");
        }
    }

    #[test]
    fn website_origins_are_split_and_trimmed() {
        assert_eq!(
            parse_website_origins(" https://a.example, https://b.example/ ,,"),
            vec!["https://a.example".to_string(), "https://b.example".to_string()]
        );
        assert!(parse_website_origins("").is_empty());
    }

    #[test]
    fn password_login_defaults_to_admin_only() {
        // The code default must stay admin-only: production relies on it and
        // its deployment files do not set PASSWORD_LOGIN_ROLES.
        assert_eq!(DEFAULT_PASSWORD_LOGIN_ROLES, "admin");
        assert_eq!(parse_password_login_roles(None), ["admin"]);
        assert_eq!(parse_password_login_roles(Some("")), ["admin"]);
        assert_eq!(parse_password_login_roles(Some(" , nobody")), ["admin"]);
        let c = AppConfig::for_tests();
        assert!(!c.password_registration_enabled);
        assert!(c.password_login_allowed("admin"));
        assert!(!c.password_login_allowed("teacher"));
        assert!(!c.password_login_allowed("student"));
        assert_eq!(c.password_login_mode(), "staff_only");
    }

    #[test]
    fn password_login_roles_parse() {
        assert_eq!(
            parse_password_login_roles(Some(" Admin, teacher ,student,teacher,x")),
            ["admin", "teacher", "student"]
        );
        let mut c = AppConfig::for_tests();
        c.password_login_roles = parse_password_login_roles(Some("admin,teacher"));
        assert_eq!(c.password_login_mode(), "staff_only");
        // AF-019 phase 4: "all" means every role, the supervisor too.
        c.password_login_roles = parse_password_login_roles(Some("student,teacher,admin"));
        assert_eq!(c.password_login_mode(), "staff_only");
        c.password_login_roles = parse_password_login_roles(Some("student,teacher,supervisor,admin"));
        assert_eq!(c.password_login_mode(), "all");
    }

    #[test]
    fn debug_output_masks_every_secret() {
        let mut c = AppConfig::for_tests();
        c.database_url = "postgres://maqraa:db-password-123@db:5432/maqraa".into();
        c.jwt_secret = "jwt-secret-value-123".into();
        c.resend_api_key = "re_resend-key-123".into();
        c.turnstile_secret_key = Some("turnstile-secret-123".into());
        c.qf_client_secret = "qf-secret-123".into();
        c.livekit.api_secret = "livekit-secret-123".into();
        c.google.client_secret = Some("google-secret-123".into());
        let out = format!("{c:?}");
        for secret in [
            "db-password-123",
            "jwt-secret-value-123",
            "re_resend-key-123",
            "turnstile-secret-123",
            "qf-secret-123",
            "livekit-secret-123",
            "google-secret-123",
        ] {
            assert!(!out.contains(secret), "{secret} printed in {out}");
        }
        assert!(out.contains("postgres://maqraa:***@db:5432/maqraa"), "{out}");
        assert!(out.contains("jwt_secret: \"<set>\""), "{out}");
        assert_eq!(mask_database_url("host=db password=x"), "<set>");
        assert_eq!(mask_database_url("postgres://db/maqraa"), "postgres://db/maqraa");
    }

    #[test]
    fn defaults_match_the_production_image() {
        assert_eq!(DEFAULT_REGISTRATION_MAX_PER_IP_PER_HOUR, 5);
        assert_eq!(DEFAULT_REGISTRATION_GLOBAL_MAX_PER_10_MIN, 50);
        let c = AppConfig::for_tests();
        assert!(c.registration_enabled);
        assert!(c.turnstile_secret_key.is_none());
    }
}

#[cfg(test)]
mod config_tests {
    use std::path::Path;

    #[test]
    #[ignore = "needs a developer backend/.env with NOTIFICATIONS_ENABLED=true"]
    fn dotenv_loads_notifications_enabled() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".env");
        dotenvy::from_path_override(&path)
            .unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()));
        assert_eq!(
            std::env::var("NOTIFICATIONS_ENABLED").unwrap_or_default(),
            "true"
        );
    }
}
