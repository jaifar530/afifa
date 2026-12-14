// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-007 background jobs.
//!
//! - Reconcile (every 20 s): asks LiveKit about every unfinished recording and
//!   writes its status; fails rows whose recorder never started or was lost;
//!   stops recordings longer than `RECORDING_MAX_MINUTES`. No webhook.
//! - Retention (hourly): deletes the file and then the row of every finished
//!   recording older than `RECORDING_RETENTION_DAYS` that is not kept.

use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::AppState;
use crate::storage::RecordingStore;

use super::{apply_snapshot, mark_failed, mark_ready, stop_row, RecordingRow, RecordingStatus};
use super::{SELECT_ROW, UNFINISHED_SQL};

pub const RECONCILE_EVERY: Duration = Duration::from_secs(20);
pub const RETENTION_EVERY: Duration = Duration::from_secs(3600);

/// A row may wait this long for its egress before it counts as lost.
pub const START_GRACE: chrono::Duration = chrono::Duration::minutes(2);

/// What one reconcile pass did (for logs and tests).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReconcileReport {
    pub checked: usize,
    pub failed_never_started: usize,
    pub lost: usize,
    pub stopped_too_long: usize,
    pub errors: usize,
}

fn older_than(at: DateTime<Utc>, age: chrono::Duration, now: DateTime<Utc>) -> bool {
    now - at > age
}

/// One pass over the unfinished recordings.
pub async fn reconcile_once(state: &AppState) -> Result<ReconcileReport, sqlx::Error> {
    let rows: Vec<RecordingRow> = sqlx::query_as(&format!(
        "{SELECT_ROW} WHERE r.status IN {UNFINISHED_SQL} ORDER BY r.started_at"
    ))
    .fetch_all(&state.db)
    .await?;
    let mut report = ReconcileReport::default();
    let max_age = chrono::Duration::minutes(i64::from(state.config.recording.max_minutes));
    let store = state.recording.store.as_deref();
    for row in rows {
        report.checked += 1;
        let now = Utc::now();
        let Some(egress_id) = row.egress_id.clone() else {
            if older_than(row.started_at, START_GRACE, now) {
                mark_failed(&state.db, row.id, "the recorder did not start").await?;
                report.failed_never_started += 1;
            }
            continue;
        };
        match state.recording.recorder.get(&egress_id).await {
            Ok(Some(snap)) => {
                apply_snapshot(&state.db, store, row.id, &snap).await?;
                let running = matches!(
                    snap.status,
                    Some(RecordingStatus::Starting) | Some(RecordingStatus::Active)
                );
                if running && older_than(row.started_at, max_age, now) {
                    tracing::info!(recording_id = %row.id, "recording reached RECORDING_MAX_MINUTES: stopping");
                    match stop_row(state, &row).await {
                        Ok(()) => report.stopped_too_long += 1,
                        Err(e) => {
                            report.errors += 1;
                            tracing::warn!(recording_id = %row.id, error = %e, "could not stop a long recording");
                        }
                    }
                }
            }
            Ok(None) => {
                // LiveKit no longer knows the egress (Redis restarted or the
                // record expired). The file decides: present means ready,
                // absent means failed. Young rows get time to appear.
                if older_than(row.started_at, START_GRACE, now) {
                    settle_lost(&state.db, store, &row).await?;
                    report.lost += 1;
                }
            }
            Err(e) => {
                report.errors += 1;
                tracing::warn!(recording_id = %row.id, error = %e, "could not read the recording's status");
            }
        }
    }
    Ok(report)
}

/// An unfinished row whose egress LiveKit has forgotten.
async fn settle_lost(
    db: &PgPool,
    store: Option<&dyn RecordingStore>,
    row: &RecordingRow,
) -> Result<(), sqlx::Error> {
    let size = match store {
        Some(store) => match store.head(&row.object_key).await {
            Ok(size) => size,
            Err(e) => {
                // Try again on the next pass.
                tracing::warn!(recording_id = %row.id, error = %e, "size check failed");
                return Ok(());
            }
        },
        None => None,
    };
    match size {
        Some(n) if n > 0 => {
            tracing::warn!(recording_id = %row.id, "recorder lost; the file is there: marking ready");
            mark_ready(db, row.id, i64::try_from(n).unwrap_or(i64::MAX), None, None).await
        }
        _ => {
            tracing::warn!(recording_id = %row.id, "recorder lost and no file: marking failed");
            mark_failed(db, row.id, "the recorder lost the recording").await
        }
    }
}

/// What one retention pass did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RetentionReport {
    pub deleted: usize,
    /// Rows kept because their file could not be deleted (tried again later).
    pub retry_later: usize,
}

/// Deletes finished recordings older than `retention_days` that are not kept:
/// the file first, then the row. A `ready` row whose file cannot be deleted
/// stays for the next run; a `failed` row goes in any case (it may have no file).
pub async fn run_retention(
    db: &PgPool,
    store: &dyn RecordingStore,
    retention_days: u32,
) -> Result<RetentionReport, sqlx::Error> {
    let rows: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, status, object_key FROM session_recordings \
         WHERE status IN ('ready', 'failed') AND keep = false \
           AND created_at < NOW() - make_interval(days => $1) \
         ORDER BY created_at",
    )
    .bind(i32::try_from(retention_days).unwrap_or(i32::MAX))
    .fetch_all(db)
    .await?;
    let mut report = RetentionReport::default();
    for (id, status, key) in rows {
        let removed = store.delete(&key).await;
        if let Err(e) = &removed {
            if status == "ready" {
                tracing::warn!(recording_id = %id, error = %e, "retention: file not deleted, keeping the row for the next run");
                report.retry_later += 1;
                continue;
            }
        }
        // `keep` may have been switched on since the select.
        let done = sqlx::query("DELETE FROM session_recordings WHERE id = $1 AND keep = false")
            .bind(id)
            .execute(db)
            .await?;
        if done.rows_affected() > 0 {
            report.deleted += 1;
        }
    }
    if report.deleted > 0 || report.retry_later > 0 {
        tracing::info!(deleted = report.deleted, retry_later = report.retry_later, "recording retention");
    }
    Ok(report)
}

/// Starts both loops. Called only when recording is available.
pub fn spawn(state: AppState) {
    let reconcile_state = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(RECONCILE_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match reconcile_once(&reconcile_state).await {
                Ok(r) if r.lost + r.failed_never_started + r.stopped_too_long > 0 => {
                    tracing::info!(?r, "recording reconcile");
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "recording reconcile failed"),
            }
        }
    });

    tokio::spawn(async move {
        let Some(store) = state.recording.store.clone() else { return };
        match store.check_bucket().await {
            Ok(()) => tracing::info!("recordings bucket reachable"),
            Err(e) => tracing::warn!(error = %e, "recordings bucket check failed"),
        }
        let mut tick = tokio::time::interval(RETENTION_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let days = state.config.recording.retention_days;
            if let Err(e) = run_retention(&state.db, store.as_ref(), days).await {
                tracing::warn!(error = %e, "recording retention failed");
            }
        }
    });
}
