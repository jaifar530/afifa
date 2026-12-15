// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use anyhow::Result;
use axum::Router;
use chrono::Utc;
use tracing_subscriber::EnvFilter;

use crate::api::ws::signaling::on_session_ended;
use crate::api::AppState;
use crate::config::AppConfig;
use crate::db::create_pool;
use crate::media::LivekitClient;
use crate::notifications::{build_provider, spawn_onboarding_emails, spawn_scheduler, spawn_worker};
use crate::rooms::RoomManager;
use crate::services::storage::StorageService;

/// Initialize tracing (filter: `maqraa=debug`). Idempotent per process.
pub fn init_tracing() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::from_default_env().add_directive("maqraa=debug".parse()?),
        )
        .init();
    Ok(())
}

/// Run embedded migrations. Single `sqlx::migrate!("./migrations")` site for
/// the whole workspace — core's bin and the cloud bin both go through here.
pub async fn run_migrations(pool: &sqlx::PgPool) -> Result<()> {
    sqlx::migrate!("./migrations").run(pool).await?;
    Ok(())
}

/// AF-024 fix pass 1 (finding 15): the versions of the migrations built into
/// this binary that the database has not applied (successfully). `run-jobs`
/// refuses to run while any is pending; it never migrates.
pub async fn pending_migrations<'e, E>(db: E) -> Result<Vec<i64>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let applied: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success")
        .fetch_all(db)
        .await?;
    Ok(sqlx::migrate!("./migrations")
        .iter()
        .map(|m| m.version)
        .filter(|v| !applied.contains(v))
        .collect())
}

/// AF-024 fix pass 1 (finding 15): the variable that lets `run-jobs --now`
/// move the clock (local stack only).
pub const ALLOW_CLOCK_VAR: &str = "AFIFA_ALLOW_CLOCK";

/// The clock of `run-jobs`: the real time without `--now`; `--now` (RFC 3339)
/// only when `allow` (the value of [`ALLOW_CLOCK_VAR`]) is `yes`, because jobs
/// on a moved clock queue real e-mail and stamp claims in the future.
pub fn run_jobs_clock(
    raw: Option<&str>,
    allow: Option<&str>,
    real_now: chrono::DateTime<chrono::Utc>,
) -> std::result::Result<chrono::DateTime<chrono::Utc>, String> {
    let Some(raw) = raw else { return Ok(real_now) };
    if allow.map(str::trim) != Some("yes") {
        return Err(format!(
            "--now is refused: jobs on a moved clock send real e-mail and stamp their claims in the future. \
             Set {ALLOW_CLOCK_VAR}=yes only on a local stack."
        ));
    }
    chrono::DateTime::parse_from_rfc3339(raw.trim())
        .map(|t| t.with_timezone(&chrono::Utc))
        .map_err(|e| format!("--now must be RFC 3339 (e.g. 2030-01-06T20:00:00+04:00): {e}"))
}

/// Build a fully-wired AppState: recordings dir, pool, migrations, storage,
/// RoomManager, LiveKit client. Returns the state with the default
/// (community) entitlements provider — callers may override via
/// `AppState::with_entitlements(...)` before serving.
pub async fn build_app_state(config: AppConfig) -> Result<AppState> {
    std::fs::create_dir_all(&config.recordings_path)?;

    let db_pool = create_pool(&config.database_url).await?;

    run_migrations(&db_pool).await?;

    let storage = StorageService::new(&config.recordings_path);

    let rooms = std::sync::Arc::new(RoomManager::new());
    let livekit = std::sync::Arc::new(
        LivekitClient::new(config.livekit.clone())
            .expect("failed to initialize LiveKit client"),
    );
    tracing::info!("LiveKit client initialized: {}", livekit.ws_url());
    Ok(AppState::new(
        db_pool,
        storage,
        config,
        rooms,
        livekit,
    ))
}

/// Spawn all long-running background tasks: notifications worker + scheduler
/// (when enabled, else the same warn), QF content-token pre-warm, idle-session
/// auto-complete (60s, via on_session_ended).
/// Reads everything it needs from `state` (and `state.config`).
pub fn spawn_background_tasks(state: AppState) -> Result<()> {
    // AF-024 phase D: the scheduler always runs, because the in-app list
    // (title reminders, attendance) does not depend on e-mail; its e-mail
    // jobs are skipped while notifications are off.
    spawn_scheduler(state.db.clone(), state.config.clone());
    if state.config.notifications_enabled {
        let provider = build_provider(&state.config)?;
        spawn_worker(state.db.clone(), provider, state.config.clone());
        spawn_onboarding_emails(state.clone());
    } else {
        if !state.config.resend_api_key.is_empty() {
            tracing::warn!(
                "NOTIFICATIONS_ENABLED=false but RESEND_API_KEY is set — no emails will be sent until enabled"
            );
        }
        tracing::info!("notifications disabled (NOTIFICATIONS_ENABLED=false)");
    }

    let warm = state.content_api.clone();
    tokio::spawn(async move {
        match warm.get_access_token().await {
            Ok(_) => tracing::info!("QF content token pre-warmed"),
            Err(e) => tracing::warn!(
                error = %e,
                "QF content token pre-warm failed (will retry on first use)"
            ),
        }
    });

    crate::google::spawn_background(state.clone());
    // AF-035 (plan 5.9): the attendance reading from Google Meet.
    crate::attendance::meet::spawn(state.clone());

    // AF-030 review L8: Meet حلقات in progress keep no LiveKit room after a
    // restart (the delayed close of a switch does not survive one).
    let l8 = state.clone();
    tokio::spawn(async move {
        crate::join_link::switch::close_meet_livekit_rooms_at_start(&l8).await;
    });

    // AF-007: recording status (from LiveKit) and retention, only when on.
    if crate::recording::available(&state) {
        crate::recording::jobs::spawn(state.clone());
        tracing::info!(
            mode = state.config.recording.mode.as_str(),
            "session recording available"
        );
    } else if state.config.recording.enabled {
        tracing::warn!("RECORDING_ENABLED=true but the S3 settings are incomplete or invalid: recording is off");
    }

    crate::login_limiter::spawn_pruning(
        state.login_limiter.clone(),
        state.registration_limiter.clone(),
    );
    crate::certificates::runtime::spawn_pruning(state.certificates.clone());
    // AF-030: expired entries of the join-link limit.
    let join_limiter = state.join_limiter.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(crate::login_limiter::PRUNE_INTERVAL);
        loop {
            interval.tick().await;
            join_limiter.prune_at(std::time::Instant::now());
        }
    });

    let idle_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(60));
        loop {
            interval.tick().await;
            let cutoff = Utc::now() - chrono::Duration::minutes(10);
            let ids = idle_state.rooms.inactive_empty_sessions(cutoff).await;
            for sid in ids {
                tracing::info!(session_id = %sid, "Session auto-completed due to inactivity");
                let r = sqlx::query(
                    "UPDATE sessions SET status = 'completed'::session_status \
                     WHERE id = $1 AND status::text = 'in_progress'",
                )
                .bind(sid)
                .execute(&idle_state.db)
                .await;
                if let Err(e) = r {
                    tracing::warn!(error = %e, "failed to mark session completed (idle)");
                    continue;
                }
                on_session_ended(&idle_state, sid).await;
            }
        }
    });
    Ok(())
}

/// Bind and serve the composed router. Caller passes the final Router (core
/// passes build_router(state); cloud passes build_router(state).merge(...)).
pub async fn serve(app: Router, host: &str, port: u16) -> Result<()> {
    let addr = format!("{host}:{port}");
    tracing::info!(
        "Al-Maqraa listening on {} (set HOST=127.0.0.1 to block LAN; default 0.0.0.0 accepts all interfaces)",
        addr
    );
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    // Connect info gives handlers the TCP peer address (used for the sign-up
    // limit when no valid X-Real-IP header is present).
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod run_jobs_tests {
    use super::*;

    #[test]
    fn f15_moved_clock_needs_the_variable() {
        let real = chrono::Utc::now();
        assert_eq!(run_jobs_clock(None, None, real), Ok(real));
        assert_eq!(run_jobs_clock(None, Some("no"), real), Ok(real));
        for allow in [None, Some(""), Some("no"), Some("true"), Some("YES ")] {
            let r = run_jobs_clock(Some("2030-01-06T20:00:00+04:00"), allow, real);
            assert!(r.is_err(), "{allow:?}");
            assert!(r.unwrap_err().contains(ALLOW_CLOCK_VAR));
        }
        let moved = run_jobs_clock(Some(" 2030-01-06T20:00:00+04:00 "), Some("yes"), real).unwrap();
        assert_eq!(moved.to_rfc3339(), "2030-01-06T16:00:00+00:00");
        assert!(run_jobs_clock(Some("tomorrow"), Some("yes"), real).is_err());
    }

    /// Needs `TEST_DATABASE_URL`: nothing pending on a migrated database; a
    /// missing row is reported (in a transaction that is rolled back).
    #[tokio::test]
    async fn f15_pending_migrations_are_reported() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else { return };
        let pool = sqlx::PgPool::connect(&url).await.unwrap();
        run_migrations(&pool).await.unwrap();
        assert_eq!(pending_migrations(&pool).await.unwrap(), Vec::<i64>::new());
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("DELETE FROM _sqlx_migrations WHERE version = 79").execute(&mut *tx).await.unwrap();
        assert_eq!(pending_migrations(&mut *tx).await.unwrap(), vec![79]);
        tx.rollback().await.unwrap();
    }
}
