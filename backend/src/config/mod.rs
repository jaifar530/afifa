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
    /// AF-042: where the help videos are (`<key>.mp4`, `<key>.vtt`), outside
    /// git; `HELP_VIDEOS_DIR`, default `./help-videos` (`/app/help-videos` in
    /// the image, mounted read-only from the host).
    pub help_videos_dir: String,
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
    /// AF-036 `EMAIL_MONTHLY_BUDGET`: e-mails per Asia/Muscat month (Resend's
    /// free plan: 3,000); default 3000, `0` = no monthly count notice.
    pub email_monthly_budget: u32,
    /// `PASSWORD_REGISTRATION_ENABLED` (default off): sign-up with e-mail and
    /// password. When off, new accounts come only through Google sign-in.
    pub password_registration_enabled: bool,
    /// `PASSWORD_LOGIN_ROLES` (default `admin`): roles that may sign in with a
    /// password; everyone else signs in with Google.
    pub password_login_roles: Vec<String>,
    /// AF-018: `CERTIFICATES_BLOCK_IJAZAH_WORDS`, `CERTIFICATE_RENDER_CONCURRENCY`,
    /// `CERTIFICATE_ASSETS_MAX_TOTAL_MB` (each with a default).
    pub certificates: crate::certificates::CertificateSettings,
    /// AF-007/008: recording of live sessions (`RECORDING_*`) and the S3
    /// bucket that holds the files (`S3_*`).
    pub recording: RecordingConfig,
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
            .field("help_videos_dir", &self.help_videos_dir)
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
            .field("email_monthly_budget", &self.email_monthly_budget)
            .field("password_registration_enabled", &self.password_registration_enabled)
            .field("password_login_roles", &self.password_login_roles)
            .field("certificates", &self.certificates)
            .field("recording", &self.recording)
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
pub const USER_ROLES: [&str; 5] = ["admin", "platform_staff", "supervisor", "teacher", "student"];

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

/// How a session is recorded (`RECORDING_MODE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingMode {
    /// Screen share and every voice, mixed into one MP4 (H.264 + AAC).
    Video,
    /// Every voice only, one OGG (Opus) file. Much cheaper in CPU and disk.
    Audio,
}

impl RecordingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Audio => "audio",
        }
    }

    /// `audio` (any case) gives audio; anything else, or unset, gives video.
    pub fn parse(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("audio") {
            Self::Audio
        } else {
            Self::Video
        }
    }
}

/// Where the recordings bucket is (`S3_*`). Plain S3, path style, SigV4: any
/// S3 server works (Garage, AWS S3, DigitalOcean Spaces, R2, ...).
#[derive(Clone)]
pub struct S3Config {
    /// `S3_ENDPOINT`: the backend's own calls (HEAD, DELETE, bucket check).
    pub endpoint: String,
    /// `RECORDING_EGRESS_S3_ENDPOINT` (default `S3_ENDPOINT`): sent to Egress
    /// with each recording, so Egress uploads there.
    pub egress_endpoint: String,
    /// `S3_PUBLIC_ENDPOINT` (default `S3_ENDPOINT`): base of the signed links
    /// that browsers open.
    pub public_endpoint: String,
    /// `S3_REGION` (default `garage`).
    pub region: String,
    /// `S3_BUCKET` (default `afifa-recordings`).
    pub bucket: String,
    pub access_key_id: String,
    pub secret_access_key: String,
}

impl S3Config {
    /// Every value the backend needs is present (empty counts as missing).
    pub fn is_configured(&self) -> bool {
        [
            &self.endpoint,
            &self.public_endpoint,
            &self.egress_endpoint,
            &self.region,
            &self.bucket,
            &self.access_key_id,
            &self.secret_access_key,
        ]
        .iter()
        .all(|v| !v.trim().is_empty())
    }
}

/// Never prints the keys.
impl std::fmt::Debug for S3Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Config")
            .field("endpoint", &self.endpoint)
            .field("egress_endpoint", &self.egress_endpoint)
            .field("public_endpoint", &self.public_endpoint)
            .field("region", &self.region)
            .field("bucket", &self.bucket)
            .field("access_key_id", &secret_state(&self.access_key_id))
            .field("secret_access_key", &secret_state(&self.secret_access_key))
            .finish()
    }
}

/// AF-007/008 settings. Recording is *available* only when
/// `RECORDING_ENABLED` is on and every S3 value is set.
#[derive(Clone, Debug)]
pub struct RecordingConfig {
    /// `RECORDING_ENABLED` (default off): the master switch.
    pub enabled: bool,
    /// `RECORDING_MODE` (default `video`).
    pub mode: RecordingMode,
    /// `RECORDING_VIDEO_KBPS` (default 1000): video bitrate target.
    pub video_kbps: u32,
    /// `RECORDING_RETENTION_DAYS` (default 90): age limit; "keep" is exempt.
    pub retention_days: u32,
    /// `RECORDING_MAX_TOTAL_GB` (default 40): no new recording at or above it.
    pub max_total_gb: u32,
    /// `RECORDING_MAX_MINUTES` (default 150): a longer recording is stopped.
    pub max_minutes: u32,
    /// `RECORDING_MAX_CONCURRENT` (default 2): for the whole server.
    pub max_concurrent: u32,
    /// `RECORDING_LINK_TTL_SECS` (default 600): lifetime of a signed link.
    pub link_ttl_secs: u32,
    pub s3: S3Config,
}

pub const DEFAULT_RECORDING_VIDEO_KBPS: u32 = 1000;
pub const DEFAULT_RECORDING_RETENTION_DAYS: u32 = 90;
pub const DEFAULT_RECORDING_MAX_TOTAL_GB: u32 = 40;
pub const DEFAULT_RECORDING_MAX_MINUTES: u32 = 150;
pub const DEFAULT_RECORDING_MAX_CONCURRENT: u32 = 2;
pub const DEFAULT_RECORDING_LINK_TTL_SECS: u32 = 600;
pub const DEFAULT_S3_REGION: &str = "garage";
pub const DEFAULT_S3_BUCKET: &str = "afifa-recordings";

impl RecordingConfig {
    pub fn from_env() -> Self {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Builds the settings from any lookup (the environment, or a map in
    /// tests). Empty values count as unset: compose's `${VAR:-}` gives "".
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let get = |name: &str| -> Option<String> {
            lookup(name)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let num = |name: &str, default: u32| -> u32 {
            get(name).and_then(|v| v.parse::<u32>().ok()).unwrap_or(default)
        };
        let endpoint = get("S3_ENDPOINT").unwrap_or_default();
        let endpoint = endpoint.trim_end_matches('/').to_string();
        let or_endpoint = |name: &str| -> String {
            get(name)
                .map(|v| v.trim_end_matches('/').to_string())
                .unwrap_or_else(|| endpoint.clone())
        };
        Self {
            enabled: get("RECORDING_ENABLED").map(|v| parse_flag(&v)).unwrap_or(false),
            mode: RecordingMode::parse(&get("RECORDING_MODE").unwrap_or_default()),
            video_kbps: num("RECORDING_VIDEO_KBPS", DEFAULT_RECORDING_VIDEO_KBPS).max(100),
            retention_days: num("RECORDING_RETENTION_DAYS", DEFAULT_RECORDING_RETENTION_DAYS)
                .max(1),
            max_total_gb: num("RECORDING_MAX_TOTAL_GB", DEFAULT_RECORDING_MAX_TOTAL_GB),
            max_minutes: num("RECORDING_MAX_MINUTES", DEFAULT_RECORDING_MAX_MINUTES).max(1),
            max_concurrent: num("RECORDING_MAX_CONCURRENT", DEFAULT_RECORDING_MAX_CONCURRENT),
            link_ttl_secs: num("RECORDING_LINK_TTL_SECS", DEFAULT_RECORDING_LINK_TTL_SECS)
                .clamp(30, 7 * 24 * 3600),
            s3: S3Config {
                egress_endpoint: or_endpoint("RECORDING_EGRESS_S3_ENDPOINT"),
                public_endpoint: or_endpoint("S3_PUBLIC_ENDPOINT"),
                endpoint: endpoint.clone(),
                region: get("S3_REGION").unwrap_or_else(|| DEFAULT_S3_REGION.into()),
                bucket: get("S3_BUCKET").unwrap_or_else(|| DEFAULT_S3_BUCKET.into()),
                access_key_id: get("S3_ACCESS_KEY_ID").unwrap_or_default(),
                secret_access_key: get("S3_SECRET_ACCESS_KEY").unwrap_or_default(),
            },
        }
    }

    /// The switch is on and the bucket is configured: the record button shows
    /// and the background jobs run.
    pub fn available(&self) -> bool {
        self.enabled && self.s3.is_configured()
    }

    /// `RECORDING_MAX_TOTAL_GB` in bytes.
    pub fn limit_bytes(&self) -> i64 {
        i64::from(self.max_total_gb) * 1024 * 1024 * 1024
    }
}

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
            help_videos_dir: std::env::var("HELP_VIDEOS_DIR")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "./help-videos".into()),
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
            email_monthly_budget: env_u32(
                "EMAIL_MONTHLY_BUDGET",
                crate::notifications::budget::DEFAULT_MONTHLY_BUDGET,
            ),
            password_registration_enabled: env_flag("PASSWORD_REGISTRATION_ENABLED", false),
            password_login_roles: parse_password_login_roles(
                std::env::var("PASSWORD_LOGIN_ROLES").ok().as_deref(),
            ),
            certificates: crate::certificates::CertificateSettings::from_env(),
            recording: RecordingConfig::from_env(),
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
            help_videos_dir: "./data/help-videos-test".into(),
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
            email_monthly_budget: crate::notifications::budget::DEFAULT_MONTHLY_BUDGET,
            password_registration_enabled: false,
            password_login_roles: parse_password_login_roles(None),
            certificates: crate::certificates::CertificateSettings::default(),
            recording: RecordingConfig::from_lookup(|_| None),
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
        assert_eq!(c.password_login_mode(), "staff_only", "AF-031: platform staff is a role too");
        c.password_login_roles =
            parse_password_login_roles(Some("student,teacher,supervisor,platform_staff,admin"));
        assert_eq!(c.password_login_mode(), "all");
        assert!(c.password_login_allowed("platform_staff"));
        // The production default keeps platform staff on Google (plan 3.5).
        assert!(!AppConfig::for_tests().password_login_allowed("platform_staff"));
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
        c.recording.s3.access_key_id = "GK0123456789abcdef01234567".into();
        c.recording.s3.secret_access_key = "s3-secret-123".into();
        let out = format!("{c:?}");
        for secret in [
            "db-password-123",
            "jwt-secret-value-123",
            "re_resend-key-123",
            "turnstile-secret-123",
            "qf-secret-123",
            "livekit-secret-123",
            "google-secret-123",
            "GK0123456789abcdef01234567",
            "s3-secret-123",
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
mod recording_config_tests {
    use super::*;
    use std::collections::HashMap;

    fn from(pairs: &[(&str, &str)]) -> RecordingConfig {
        let map: HashMap<String, String> =
            pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        RecordingConfig::from_lookup(|k| map.get(k).cloned())
    }

    const S3: [(&str, &str); 3] = [
        ("S3_ENDPOINT", "http://garage:3900/"),
        ("S3_ACCESS_KEY_ID", "GKabc"),
        ("S3_SECRET_ACCESS_KEY", "secret"),
    ];

    #[test]
    fn defaults_follow_the_plan() {
        let c = from(&[]);
        assert!(!c.enabled);
        assert!(!c.available());
        assert_eq!(c.mode, RecordingMode::Video);
        assert_eq!(c.video_kbps, 1000);
        assert_eq!(c.retention_days, 90);
        assert_eq!(c.max_total_gb, 40);
        assert_eq!(c.max_minutes, 150);
        assert_eq!(c.max_concurrent, 2);
        assert_eq!(c.link_ttl_secs, 600);
        assert_eq!(c.s3.region, "garage");
        assert_eq!(c.s3.bucket, "afifa-recordings");
        assert!(!c.s3.is_configured());
        assert_eq!(c.limit_bytes(), 40 * 1024 * 1024 * 1024);
    }

    #[test]
    fn available_needs_the_switch_and_every_s3_value() {
        assert!(!from(&S3).available(), "switch off");
        let mut on = S3.to_vec();
        on.push(("RECORDING_ENABLED", "true"));
        let c = from(&on);
        assert!(c.available());
        // Endpoints default to S3_ENDPOINT, without the trailing slash.
        assert_eq!(c.s3.endpoint, "http://garage:3900");
        assert_eq!(c.s3.egress_endpoint, "http://garage:3900");
        assert_eq!(c.s3.public_endpoint, "http://garage:3900");
        // Compose's `${VAR:-}` gives an empty string: that is "not set".
        let mut empty_secret = on.clone();
        empty_secret.retain(|(k, _)| *k != "S3_SECRET_ACCESS_KEY");
        empty_secret.push(("S3_SECRET_ACCESS_KEY", "  "));
        assert!(!from(&empty_secret).available());
        let mut empty_bucket = on.clone();
        empty_bucket.push(("S3_BUCKET", ""));
        assert_eq!(from(&empty_bucket).s3.bucket, "afifa-recordings");
    }

    #[test]
    fn values_and_overrides_are_read() {
        let c = from(&[
            ("RECORDING_ENABLED", "yes"),
            ("RECORDING_MODE", "Audio"),
            ("RECORDING_VIDEO_KBPS", "800"),
            ("RECORDING_RETENTION_DAYS", "30"),
            ("RECORDING_MAX_TOTAL_GB", "5"),
            ("RECORDING_MAX_MINUTES", "60"),
            ("RECORDING_MAX_CONCURRENT", "1"),
            ("RECORDING_LINK_TTL_SECS", "not-a-number"),
            ("S3_ENDPOINT", "http://afifa-garage:3900"),
            ("RECORDING_EGRESS_S3_ENDPOINT", "http://127.0.0.1:3900"),
            ("S3_PUBLIC_ENDPOINT", "https://afifa.example/"),
            ("S3_REGION", "eu-1"),
            ("S3_BUCKET", "b"),
        ]);
        assert!(c.enabled);
        assert_eq!(c.mode, RecordingMode::Audio);
        assert_eq!(
            (c.video_kbps, c.retention_days, c.max_total_gb, c.max_minutes, c.max_concurrent),
            (800, 30, 5, 60, 1)
        );
        assert_eq!(c.link_ttl_secs, 600, "unparsable falls back to the default");
        assert_eq!(c.s3.egress_endpoint, "http://127.0.0.1:3900");
        assert_eq!(c.s3.public_endpoint, "https://afifa.example");
        assert_eq!((c.s3.region.as_str(), c.s3.bucket.as_str()), ("eu-1", "b"));
        assert_eq!(RecordingMode::parse("video"), RecordingMode::Video);
        assert_eq!(RecordingMode::parse("whatever"), RecordingMode::Video);
    }

    #[test]
    fn app_config_for_tests_has_recording_off() {
        let c = AppConfig::for_tests();
        assert!(!c.recording.available());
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
