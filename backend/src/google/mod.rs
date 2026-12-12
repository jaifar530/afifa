// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-009 Phases 2 and 3: Google Calendar sync and the Google Meet venue.
//!
//! - [`config`]: settings (`GOOGLE_*`), loaded into `AppConfig::google`.
//! - [`crypto`], [`oauth`], [`calendar`], [`rrule`], [`events`]: building blocks.
//! - [`sync`]: outbox job builders (used by the HTTP handlers) and the worker.
//! - [`handlers`]: `/api/google/*`, room venue, `join-meet`, admin card.
//!
//! Everything is merged into the main router with one call to [`routes`] and
//! started with one call to [`spawn_background`].

pub mod calendar;
pub mod config;
pub mod crypto;
pub mod events;
pub mod handlers;
pub mod limiter;
pub mod oauth;
pub mod rrule;
pub mod sync;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::routing::{get, post, put};
use axum::Router;

use crate::api::AppState;

pub use calendar::SendUpdates;
pub use config::{GoogleConfig, PublicGoogleFeatures};

/// Shared HTTP client for Google calls (20 s timeout).
pub fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// All AF-009 routes.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/google/calendar/connect", post(handlers::connect_calendar))
        .route("/api/google/calendar/status", get(handlers::calendar_status))
        .route("/api/google/calendar", axum::routing::delete(handlers::disconnect_calendar))
        .route("/api/rooms/{id}/venue", put(handlers::set_room_venue))
        .route("/api/sessions/{id}/venue", put(handlers::set_session_venue))
        .route("/api/sessions/{id}/join-meet", post(handlers::join_meet))
        .route("/api/admin/google", get(handlers::admin_google))
        .route("/api/admin/google/jobs/{id}/retry", post(handlers::admin_retry_job))
}

/// Start the calendar worker (when the calendar is configured) and the Meet
/// idle job (always; it only touches sessions whose venue is Google Meet).
pub fn spawn_background(state: AppState) {
    let cfg = state.config.google.clone();
    if cfg.calendar_ready() {
        let worker = Arc::new(sync::CalendarSync::new(
            state.db.clone(),
            cfg,
            &state.config.public_base_url,
        ));
        sync::spawn_worker(worker);
    } else if cfg.calendar_enabled {
        tracing::warn!(
            "GOOGLE_CALENDAR_ENABLED is on but GOOGLE_CLIENT_ID, GOOGLE_CLIENT_SECRET or GOOGLE_TOKEN_KEY is missing; calendar sync stays off"
        );
    }

    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            handlers::complete_stale_meet_sessions(&state).await;
        }
    });
}
