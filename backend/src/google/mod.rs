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

pub use calendar::{valid_meet_url, SendUpdates};
pub use config::{GoogleConfig, PublicGoogleFeatures};

/// The venue a session is reported with (AF-009): its override, else the
/// room's venue. A Google Meet session that has no Meet link while Meet is
/// off (`GOOGLE_MEET_ENABLED` false or the calendar not ready) counts as the
/// Afifa audio room: no worker will ever create its link, and students would
/// otherwise wait for one forever.
pub fn effective_venue(venue: Option<&str>, meet_url: Option<&str>, meet_ready: bool) -> &'static str {
    let has_link = meet_url.is_some_and(|u| !u.trim().is_empty());
    if venue == Some(sync::VENUE_MEET) && (has_link || meet_ready) {
        sync::VENUE_MEET
    } else {
        sync::VENUE_LIVEKIT
    }
}

/// Applies [`effective_venue`] to a session payload. The Meet link is offered
/// only for sessions whose venue is Meet: a room switched back to the audio
/// room keeps its old links in the table but no longer shows them.
pub fn apply_session_venue(session: &mut crate::api::types::SessionPublic, meet_ready: bool) {
    let venue = effective_venue(session.venue.as_deref(), session.meet_url.as_deref(), meet_ready);
    session.venue = Some(venue.to_string());
    if venue != sync::VENUE_MEET {
        session.meet_url = None;
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meet_session_without_a_link_falls_back_to_the_audio_room_while_meet_is_off() {
        let link = Some("https://meet.google.com/abc-defg-hij");
        // Meet on: a Meet session stays Meet, with or without its link yet.
        assert_eq!(effective_venue(Some("google_meet"), None, true), "google_meet");
        assert_eq!(effective_venue(Some("google_meet"), link, true), "google_meet");
        // Meet off: only a session that already has its link stays Meet.
        assert_eq!(effective_venue(Some("google_meet"), None, false), "livekit");
        assert_eq!(effective_venue(Some("google_meet"), Some("  "), false), "livekit");
        assert_eq!(effective_venue(Some("google_meet"), link, false), "google_meet");
        // Audio-room sessions never become Meet.
        assert_eq!(effective_venue(Some("livekit"), link, true), "livekit");
        assert_eq!(effective_venue(None, None, true), "livekit");
    }
}
