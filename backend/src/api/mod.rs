// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

pub mod coded_error;
pub mod demographics;
pub mod extractors;
pub mod handlers;
pub mod profile_constants;
pub mod router;
pub mod types;
pub mod user_response;
pub mod ws;

use crate::config::AppConfig;
use crate::entitlements::{CommunityEntitlements, EntitlementsProvider};
use crate::media::LivekitClient;
use crate::auth::{GoogleTokenVerifier, GoogleVerifier};
use crate::qf::config::QfConfig;
use crate::qf::content::ContentApiClient;
use crate::login_limiter::LoginLimiter;
use crate::registration::{RegistrationLimiter, TURNSTILE_VERIFY_URL};
use crate::rooms::RoomManager;
use crate::services::storage::StorageService;
use sqlx::PgPool;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    /// Used by recording upload handlers (forthcoming).
    #[allow(dead_code)]
    pub storage: StorageService,
    pub config: AppConfig,
    pub content_api: Arc<ContentApiClient>,
    /// Present when `GOOGLE_CLIENT_ID` is configured.
    pub google: Option<Arc<dyn GoogleTokenVerifier>>,
    pub rooms: Arc<RoomManager>,
    pub livekit: Arc<LivekitClient>,
    pub entitlements: Arc<dyn EntitlementsProvider>,
    /// Per-address sign-up limit (`REGISTRATION_MAX_PER_IP_PER_HOUR`).
    pub registration_limiter: Arc<RegistrationLimiter>,
    pub login_limiter: Arc<LoginLimiter>,
    /// AF-019 (S6 and the e-mail addendum): invitation e-mails queued over
    /// the last day, re-sends per sender and the platform-wide count.
    pub invite_mail: Arc<crate::invite_quota::InviteMailLog>,
    /// Shared HTTP client for outbound calls (Turnstile).
    pub http: reqwest::Client,
    /// Cloudflare siteverify endpoint; a field so tests can point it elsewhere.
    pub turnstile_verify_url: String,
    /// AF-018: render pool, image caches and the verification limit.
    pub certificates: Arc<crate::certificates::CertificateRuntime>,
    /// AF-007/008: the recorder (LiveKit Egress) and the recordings bucket.
    /// Fields so tests can put fakes in.
    pub recording: crate::recording::RecordingDeps,
    /// AF-030: `POST /api/join/{code}` calls per user over the last minute
    /// (20 allowed).
    pub join_limiter: Arc<crate::login_limiter::FailureCounter>,
    /// AF-030 (plan 4.3): how long the Afifa room stays open after a switch
    /// to Google Meet ([`crate::join_link::switch::GRACE`]); a field so tests
    /// can shorten it.
    pub venue_switch_grace: std::time::Duration,
    /// AF-035: the Google Meet REST API (the real client against
    /// `GOOGLE_MEET_API_BASE`); a field so tests can put a fake in.
    pub meet: Arc<dyn crate::google::meet::MeetApi>,
    /// AF-035 fix pass 1 (review 3): the Meet attendance reader's progress
    /// kept between runs of a reading cut short.
    pub meet_reading: Arc<crate::attendance::meet::ReadProgress>,
}

impl AppState {
    pub fn new(
        db: PgPool,
        storage: StorageService,
        config: AppConfig,
        rooms: Arc<RoomManager>,
        livekit: Arc<LivekitClient>,
    ) -> Self {
        let qf_config = QfConfig::from_app_config(&config);
        let http = reqwest::Client::new();
        let content_api = Arc::new(ContentApiClient::new(qf_config, http.clone()));
        let registration_limiter = Arc::new(RegistrationLimiter::new(
            config.registration_max_per_ip_per_hour,
        ));
        let google = config
            .google_client_id
            .as_ref()
            .map(|id| Arc::new(GoogleVerifier::new(id.clone())) as Arc<dyn GoogleTokenVerifier>);
        let certificates = Arc::new(crate::certificates::CertificateRuntime::new(
            config.certificates,
        ));
        let recording = crate::recording::RecordingDeps::from_config(&config.recording, livekit.clone());
        let db_for_meet = db.clone();
        let config_for_meet = config.google.clone();
        Self {
            db,
            storage,
            content_api,
            google,
            config,
            rooms,
            livekit,
            entitlements: Arc::new(CommunityEntitlements),
            registration_limiter,
            login_limiter: Arc::new(LoginLimiter::default()),
            invite_mail: Arc::new(crate::invite_quota::InviteMailLog::default()),
            http,
            turnstile_verify_url: TURNSTILE_VERIFY_URL.to_string(),
            certificates,
            recording,
            join_limiter: Arc::new(crate::login_limiter::FailureCounter::new(
                crate::api::handlers::join_link::POSTS_PER_MINUTE,
                std::time::Duration::from_secs(60),
            )),
            venue_switch_grace: crate::join_link::switch::GRACE,
            meet: Arc::new(crate::google::meet::GoogleMeetClient::new(
                db_for_meet,
                config_for_meet,
            )),
            meet_reading: Arc::new(crate::attendance::meet::ReadProgress::default()),
        }
    }

    /// Override the entitlements provider (used by the cloud build to inject a
    /// plan-aware provider). Community core uses the default from `new`.
    pub fn with_entitlements(mut self, provider: Arc<dyn EntitlementsProvider>) -> Self {
        self.entitlements = provider;
        self
    }
}
