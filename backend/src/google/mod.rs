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
pub mod connection;
pub mod crypto;
pub mod events;
pub mod grants;
pub mod handlers;
pub mod limiter;
pub mod meet;
pub mod meet_life;
pub mod meet_space;
pub mod oauth;
pub mod rrule;
pub mod settings;
pub mod sync;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::routing::{get, post};
use axum::Router;

use crate::api::AppState;

pub use calendar::{valid_meet_url, SendUpdates};
pub use config::{GoogleConfig, PublicGoogleFeatures};

/// The venue a session is reported with: its override, else the room's
/// venue, and Google Meet only while Meet is in effect (AF-030, plan 5.3,
/// [`crate::join_link::meet_in_effect`]): a pasted Meet link exists (the
/// حلقة's or the series') and the admin switch `meet_delivery_enabled` is on.
/// Mode Meet without a link is the Afifa room.
pub fn effective_venue(venue: Option<&str>, has_meet_link: bool, delivery_enabled: bool) -> &'static str {
    if crate::join_link::meet_in_effect(venue, has_meet_link, delivery_enabled) {
        sync::VENUE_MEET
    } else {
        sync::VENUE_LIVEKIT
    }
}

/// Applies [`effective_venue`] to a session payload. AF-030 (plan 6.4,
/// contract 2.5): `meet_url` is always null; the raw Meet address leaves the
/// server only in the answer of `POST /api/join/{code}` (and to staff in the
/// venue answers). `has_meet_link` tells whether one exists.
pub fn apply_session_venue(session: &mut crate::api::types::SessionPublic, delivery_enabled: bool) {
    let venue = effective_venue(session.venue.as_deref(), session.has_meet_link, delivery_enabled);
    session.venue = Some(venue.to_string());
    session.meet_url = None;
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

/// AF-030: the stuck-حلقة job first runs this long after the backend starts.
pub const STUCK_JOB_FIRST_RUN_AFTER: Duration = Duration::from_secs(5 * 60);

/// All AF-009 routes.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/google/calendar/connect", post(handlers::connect_calendar))
        .route("/api/google/calendar/status", get(handlers::calendar_status))
        .route("/api/google/calendar", axum::routing::delete(handlers::disconnect_calendar))
        .route(
            "/api/rooms/{id}/venue",
            get(handlers::get_room_venue).put(handlers::set_room_venue),
        )
        .route(
            "/api/sessions/{id}/venue",
            get(handlers::get_session_venue).put(handlers::set_session_venue),
        )
        .route("/api/sessions/{id}/join-meet", post(handlers::join_meet))
        .route("/api/admin/google", get(handlers::admin_google))
        .route("/api/admin/google/jobs/{id}/retry", post(handlers::admin_retry_job))
        // AF-035 (build notes 1.4).
        .route("/api/google/status", get(connection::google_status))
        .route("/api/google/connect", post(connection::connect))
        .route("/api/google", axum::routing::delete(connection::disconnect))
        .route(
            "/api/admin/google/testers",
            axum::routing::put(handlers::admin_set_testers),
        )
        .route(
            "/api/rooms/{id}/meet-space",
            post(meet_space::create_room_space),
        )
        .route(
            "/api/sessions/{id}/meet-space",
            post(meet_space::create_session_space),
        )
}

/// Start the calendar worker (when the calendar is configured) and the
/// stuck-حلقة job (always; AF-030: any `in_progress` حلقة 30 minutes past its
/// end whose room is not in memory, in either mode, found stuck on two
/// consecutive runs: [`handlers::StuckJob`]).
pub fn spawn_background(state: AppState) {
    let cfg = state.config.google.clone();
    if cfg.calendar_ready() {
        let worker = Arc::new(sync::CalendarSync::new(
            state.db.clone(),
            cfg,
            &state.config.public_base_url,
        ));
        sync::spawn_worker(worker);
    } else {
        if cfg.calendar_enabled {
            tracing::warn!(
                "GOOGLE_CALENDAR_ENABLED is on but GOOGLE_CLIENT_ID, GOOGLE_CLIENT_SECRET or GOOGLE_TOKEN_KEY is missing; calendar sync stays off"
            );
        }
        // AF-035: without the calendar worker, tokens queued by a disconnect
        // (Meet-only connections) are still revoked at Google.
        if cfg.meet_api_ready() {
            let db = state.db.clone();
            let cfg = cfg.clone();
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(60));
                loop {
                    interval.tick().await;
                    if let Err(e) = sync::process_revocations(&db, &cfg, http_client(), None).await
                    {
                        tracing::warn!(error = %e, "Google token revocation pass failed");
                    }
                }
            });
        }
    }

    // AF-035 phase B2: the life of Afifa's Meet rooms (open retry, the check
    // before each حلقة, the automatic start); nothing without the Meet API.
    meet_life::spawn(state.clone());

    tokio::spawn(async move {
        // AF-030: the first run waits until clients had time to reconnect
        // after a restart (the server's memory of live rooms starts empty, and
        // a حلقة running over time must not be completed in that gap).
        let first = tokio::time::Instant::now() + STUCK_JOB_FIRST_RUN_AFTER;
        let mut interval = tokio::time::interval_at(first, Duration::from_secs(60));
        // AF-030 phase B2: a حلقة is completed on its second stuck run.
        let mut job = handlers::StuckJob::default();
        loop {
            interval.tick().await;
            job.run(&state, chrono::Utc::now()).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meet_needs_a_pasted_link_and_the_switch() {
        // AF-030: Meet with a pasted link and the switch on.
        assert_eq!(effective_venue(Some("google_meet"), true, true), "google_meet");
        // Mode Meet without a link: the Afifa room.
        assert_eq!(effective_venue(Some("google_meet"), false, true), "livekit");
        // The admin switch off: the Afifa room.
        assert_eq!(effective_venue(Some("google_meet"), true, false), "livekit");
        // Afifa-room sessions never become Meet.
        assert_eq!(effective_venue(Some("livekit"), true, true), "livekit");
        assert_eq!(effective_venue(None, false, true), "livekit");
    }
}
