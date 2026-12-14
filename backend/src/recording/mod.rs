// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-007 / AF-008: recording live sessions into the S3 bucket.
//!
//! - [`access`]: who may see and manage recordings (one function).
//! - [`egress`]: the recorder (LiveKit Egress, room composite).
//! - [`jobs`]: the reconcile loop (status from LiveKit, every 20 s) and the
//!   retention loop (hourly).
//!
//! A recording is a row in `session_recordings` plus one object in the bucket.
//! Status: `starting` → `active` → `ending` → `ready`, or `failed`.

pub mod access;
pub mod egress;
pub mod jobs;

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Datelike, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::AppState;
use crate::config::{RecordingConfig, RecordingMode};
use crate::media::LivekitClient;
use crate::storage::{RecordingStore, S3Store};

pub use access::{access_for, recording_access, RecordingAccess, SessionForRecording};
pub use egress::{EgressSnapshot, LivekitRecorder, Recorder, RecorderError, StartRequest};

/// Status of a recording (`session_recordings.status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecordingStatus {
    Starting,
    Active,
    Ending,
    Ready,
    Failed,
}

/// SQL list of the unfinished statuses, for `status IN (...)`.
pub const UNFINISHED_SQL: &str = "('starting', 'active', 'ending')";

impl RecordingStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Active => "active",
            Self::Ending => "ending",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "starting" => Self::Starting,
            "active" => Self::Active,
            "ending" => Self::Ending,
            "ready" => Self::Ready,
            "failed" => Self::Failed,
            _ => return None,
        })
    }

    pub fn is_unfinished(self) -> bool {
        matches!(self, Self::Starting | Self::Active | Self::Ending)
    }
}

/// The recorder and the bucket, held in `AppState`. Tests replace them with
/// fakes (`state.recording.recorder = ...`).
#[derive(Clone)]
pub struct RecordingDeps {
    pub recorder: Arc<dyn Recorder>,
    /// `None` when the S3 settings are incomplete or invalid.
    pub store: Option<Arc<dyn RecordingStore>>,
}

impl RecordingDeps {
    pub fn from_config(cfg: &RecordingConfig, livekit: Arc<LivekitClient>) -> Self {
        let store = match S3Store::from_config(&cfg.s3) {
            Ok(Some(s)) => Some(Arc::new(s) as Arc<dyn RecordingStore>),
            Ok(None) => None,
            Err(e) => {
                tracing::error!(error = %e, "recording bucket settings are invalid; recordings are off");
                None
            }
        };
        Self {
            recorder: Arc::new(LivekitRecorder::new(livekit)),
            store,
        }
    }
}

/// Recording can be started: the switch is on and the bucket is usable.
pub fn available(state: &AppState) -> bool {
    state.config.recording.available() && state.recording.store.is_some()
}

fn extension(mode: RecordingMode) -> &'static str {
    match mode {
        RecordingMode::Video => "mp4",
        RecordingMode::Audio => "ogg",
    }
}

/// `recordings/<yyyy>/<mm>/<session_id>/<recording_id>.mp4` (`.ogg` for audio).
pub fn object_key(
    started_at: DateTime<Utc>,
    session_id: Uuid,
    recording_id: Uuid,
    mode: RecordingMode,
) -> String {
    format!(
        "recordings/{:04}/{:02}/{session_id}/{recording_id}.{}",
        started_at.year(),
        started_at.month(),
        extension(mode)
    )
}

/// File name offered for a download: `afifa-<yyyy-mm-dd>-<id8>.mp4`.
pub fn download_name(started_at: DateTime<Utc>, recording_id: Uuid, mode: &str) -> String {
    let ext = extension(RecordingMode::parse(mode));
    let short: String = recording_id.simple().to_string().chars().take(8).collect();
    format!("afifa-{}-{short}.{ext}", started_at.format("%Y-%m-%d"))
}

/// Bytes a running recording has probably written after `elapsed_secs`
/// (video bitrate + 64 kbps audio, or audio alone).
pub fn running_estimate_bytes(elapsed_secs: i64, mode: RecordingMode, video_kbps: u32) -> i64 {
    let kbps: i64 = match mode {
        RecordingMode::Video => i64::from(video_kbps) + 64,
        RecordingMode::Audio => 64,
    };
    elapsed_secs.max(0).saturating_mul(kbps * 1000 / 8)
}

/// Is a new recording refused for lack of space?
pub fn storage_full(used_bytes: i64, limit_bytes: i64) -> bool {
    used_bytes >= limit_bytes
}

/// Date after which the retention job deletes a recording; `None` when kept.
pub fn delete_after(created_at: DateTime<Utc>, keep: bool, retention_days: u32) -> Option<DateTime<Utc>> {
    if keep {
        None
    } else {
        Some(created_at + chrono::Duration::days(i64::from(retention_days)))
    }
}

/// One `session_recordings` row with the starter's name.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RecordingRow {
    pub id: Uuid,
    pub session_id: Uuid,
    pub room_id: Uuid,
    pub started_by: Option<Uuid>,
    pub egress_id: Option<String>,
    pub mode: String,
    pub status: String,
    pub object_key: String,
    pub bytes: i64,
    pub duration_ms: Option<i64>,
    pub keep: bool,
    pub error: Option<String>,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub started_by_name: Option<String>,
}

pub const SELECT_ROW: &str = "SELECT r.id, r.session_id, r.room_id, r.started_by, r.egress_id, \
     r.mode, r.status, r.object_key, r.bytes, r.duration_ms, r.keep, r.error, r.started_at, \
     r.ended_at, r.created_at, u.name AS started_by_name \
     FROM session_recordings r LEFT JOIN users u ON u.id = r.started_by";

impl RecordingRow {
    pub fn status(&self) -> Option<RecordingStatus> {
        RecordingStatus::parse(&self.status)
    }

    pub fn is_unfinished(&self) -> bool {
        self.status().is_some_and(RecordingStatus::is_unfinished)
    }
}

pub async fn load_row(db: &PgPool, id: Uuid) -> Result<Option<RecordingRow>, sqlx::Error> {
    sqlx::query_as::<_, RecordingRow>(&format!("{SELECT_ROW} WHERE r.id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await
}

pub async fn unfinished_for_session(
    db: &PgPool,
    session_id: Uuid,
) -> Result<Option<RecordingRow>, sqlx::Error> {
    sqlx::query_as::<_, RecordingRow>(&format!(
        "{SELECT_ROW} WHERE r.session_id = $1 AND r.status IN {UNFINISHED_SQL} \
         ORDER BY r.started_at DESC LIMIT 1"
    ))
    .bind(session_id)
    .fetch_optional(db)
    .await
}

/// What a client sees of a recording.
#[derive(Debug, Clone, Serialize)]
pub struct RecordingView {
    pub id: Uuid,
    pub status: String,
    pub mode: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub duration_ms: Option<i64>,
    pub bytes: i64,
    pub keep: bool,
    /// When the retention job deletes it; `null` when kept.
    pub delete_after: Option<DateTime<Utc>>,
    pub started_by_name: Option<String>,
    pub can_manage: bool,
}

impl RecordingView {
    pub fn from_row(row: &RecordingRow, access: RecordingAccess, retention_days: u32) -> Self {
        Self {
            id: row.id,
            status: row.status.clone(),
            mode: row.mode.clone(),
            started_at: row.started_at,
            ended_at: row.ended_at,
            duration_ms: row.duration_ms,
            bytes: row.bytes,
            keep: row.keep,
            delete_after: delete_after(row.created_at, row.keep, retention_days),
            started_by_name: row.started_by_name.clone(),
            can_manage: access.can_manage(),
        }
    }
}

/// Storage use, as the limit check counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Usage {
    /// Finished recordings plus an estimate for the running ones.
    pub used_bytes: i64,
    pub limit_bytes: i64,
    /// Every recording row.
    pub count: i64,
    /// Unfinished recordings.
    pub running: i64,
}

pub async fn usage<'e, E>(executor: E, cfg: &RecordingConfig) -> Result<Usage, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    // One statement: works on a pool and inside the start transaction.
    let rows: Vec<(String, String, i64, i64)> = sqlx::query_as(
        "SELECT status, mode, bytes, \
                GREATEST(EXTRACT(EPOCH FROM (NOW() - started_at)), 0)::bigint \
         FROM session_recordings",
    )
    .fetch_all(executor)
    .await?;
    let mut used = 0i64;
    let mut running = 0i64;
    for (status, mode, bytes, elapsed) in &rows {
        let unfinished = RecordingStatus::parse(status).is_some_and(RecordingStatus::is_unfinished);
        if unfinished {
            running += 1;
            used = used.saturating_add(running_estimate_bytes(
                *elapsed,
                RecordingMode::parse(mode),
                cfg.video_kbps,
            ));
        } else {
            used = used.saturating_add(*bytes);
        }
    }
    Ok(Usage {
        used_bytes: used,
        limit_bytes: cfg.limit_bytes(),
        count: rows.len() as i64,
        running,
    })
}

/// Why a recording could not start. Each maps to one API error code.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("recording is disabled")]
    Disabled,
    #[error("session is not live")]
    NotLive,
    #[error("session is already being recorded")]
    AlreadyRecording,
    #[error("the previous recording is still being saved")]
    PreviousStillSaving,
    #[error("too many recordings at once")]
    TooMany,
    #[error("recording storage is full")]
    StorageFull,
    #[error("recorder unavailable: {0}")]
    RecorderUnavailable(String),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
}

/// Key for `pg_advisory_xact_lock`: serialises the limit checks of starts.
const START_LOCK_KEY: i64 = 0x00af_0070_0000_0001;

fn is_unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.code().as_deref() == Some("23505"))
}

/// A teacher who stops and starts again within seconds finds the stopped row
/// still `ending` (the reconcile loop runs every 20 s). Ask LiveKit about it
/// now, so a finished file no longer blocks the new start. Best effort.
async fn settle_ending(state: &AppState, session_id: Uuid) {
    let row = match unfinished_for_session(&state.db, session_id).await {
        Ok(Some(row)) if row.status == "ending" => row,
        Ok(_) => return,
        Err(e) => {
            tracing::warn!(session_id = %session_id, error = %e, "could not read the previous recording");
            return;
        }
    };
    let Some(egress_id) = row.egress_id.as_deref() else { return };
    match state.recording.recorder.get(egress_id).await {
        Ok(Some(snap)) => {
            if let Err(e) = apply_snapshot(&state.db, state.recording.store.as_deref(), row.id, &snap).await {
                tracing::warn!(recording_id = %row.id, error = %e, "could not settle the previous recording");
            }
        }
        Ok(None) => {}
        Err(e) => tracing::warn!(recording_id = %row.id, error = %e, "could not ask about the previous recording"),
    }
}

/// Starts recording a live session. The row is written first (it claims the
/// session's one slot and counts towards the limits), then Egress is asked.
/// When Egress refuses, the row is removed again: nothing was recorded.
pub async fn start(
    state: &AppState,
    session: &SessionForRecording,
    started_by: Uuid,
) -> Result<RecordingRow, StartError> {
    if !available(state) {
        return Err(StartError::Disabled);
    }
    if session.status != "in_progress" {
        return Err(StartError::NotLive);
    }
    settle_ending(state, session.session_id).await;
    let cfg = &state.config.recording;
    let id = Uuid::new_v4();
    let now = Utc::now();
    let key = object_key(now, session.session_id, id, cfg.mode);

    let mut tx = state.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(START_LOCK_KEY)
        .execute(&mut *tx)
        .await?;
    let unfinished: Option<String> = sqlx::query_scalar(&format!(
        "SELECT status FROM session_recordings \
         WHERE session_id = $1 AND status IN {UNFINISHED_SQL} LIMIT 1"
    ))
    .bind(session.session_id)
    .fetch_optional(&mut *tx)
    .await?;
    match unfinished.as_deref() {
        None => {}
        Some("ending") => return Err(StartError::PreviousStillSaving),
        Some(_) => return Err(StartError::AlreadyRecording),
    }
    let use_now = usage(&mut *tx, cfg).await?;
    if use_now.running >= i64::from(cfg.max_concurrent) {
        return Err(StartError::TooMany);
    }
    if storage_full(use_now.used_bytes, use_now.limit_bytes) {
        return Err(StartError::StorageFull);
    }
    let inserted = sqlx::query(
        "INSERT INTO session_recordings \
           (id, session_id, room_id, started_by, mode, status, object_key, started_at, created_at) \
         VALUES ($1, $2, $3, $4, $5, 'starting', $6, $7, $7)",
    )
    .bind(id)
    .bind(session.session_id)
    .bind(session.room_id)
    .bind(started_by)
    .bind(cfg.mode.as_str())
    .bind(&key)
    .bind(now)
    .execute(&mut *tx)
    .await;
    match inserted {
        Ok(_) => {}
        Err(e) if is_unique_violation(&e) => return Err(StartError::AlreadyRecording),
        Err(e) => return Err(e.into()),
    }
    tx.commit().await?;

    let req = StartRequest {
        room_name: LivekitClient::room_name_for_session(session.session_id),
        object_key: key,
        mode: cfg.mode,
        video_kbps: cfg.video_kbps,
        s3: cfg.s3.clone(),
    };
    match state.recording.recorder.start(&req).await {
        Ok(snap) => {
            sqlx::query("UPDATE session_recordings SET egress_id = $2 WHERE id = $1")
                .bind(id)
                .bind(&snap.egress_id)
                .execute(&state.db)
                .await?;
            tracing::info!(
                recording_id = %id,
                session_id = %session.session_id,
                egress_id = %snap.egress_id,
                "recording started"
            );
            apply_snapshot(&state.db, state.recording.store.as_deref(), id, &snap).await?;
        }
        Err(e) => {
            tracing::warn!(
                recording_id = %id,
                session_id = %session.session_id,
                error = %e,
                "recorder refused to start"
            );
            sqlx::query("DELETE FROM session_recordings WHERE id = $1 AND egress_id IS NULL")
                .bind(id)
                .execute(&state.db)
                .await?;
            return Err(StartError::RecorderUnavailable(e.to_string()));
        }
    }
    load_row(&state.db, id).await?.ok_or(StartError::Db(sqlx::Error::RowNotFound))
}

#[derive(Debug, thiserror::Error)]
pub enum StopError {
    #[error("the session is not being recorded")]
    NotRecording,
    #[error("recorder unavailable: {0}")]
    RecorderUnavailable(String),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
}

/// Stops the session's unfinished recording. The final status (`ready` with
/// size and length, or `failed`) arrives through the reconcile loop.
pub async fn stop(state: &AppState, session_id: Uuid) -> Result<RecordingRow, StopError> {
    let row = unfinished_for_session(&state.db, session_id)
        .await?
        .ok_or(StopError::NotRecording)?;
    stop_row(state, &row).await?;
    Ok(load_row(&state.db, row.id).await?.unwrap_or(row))
}

/// Asks Egress to stop one recording and records the answer.
pub async fn stop_row(state: &AppState, row: &RecordingRow) -> Result<(), StopError> {
    let Some(egress_id) = row.egress_id.as_deref() else {
        mark_failed(&state.db, row.id, "stopped before the recorder started").await?;
        return Ok(());
    };
    match state.recording.recorder.stop(egress_id).await {
        Ok(snap) => {
            // Egress usually answers "ending"; never go back to active.
            set_status_forward(&state.db, row.id, RecordingStatus::Ending).await?;
            apply_snapshot(&state.db, state.recording.store.as_deref(), row.id, &snap).await?;
        }
        Err(RecorderError::NotFound) | Err(RecorderError::AlreadyFinished(_)) => {
            // Already over: the reconcile loop reads the final state.
            set_status_forward(&state.db, row.id, RecordingStatus::Ending).await?;
        }
        Err(e) => return Err(StopError::RecorderUnavailable(e.to_string())),
    }
    tracing::info!(recording_id = %row.id, egress_id, "recording stop requested");
    Ok(())
}

/// Moves an unfinished row forward (starting → active → ending), never back.
async fn set_status_forward(db: &PgPool, id: Uuid, to: RecordingStatus) -> Result<(), sqlx::Error> {
    let allowed_from: &[&str] = match to {
        RecordingStatus::Active => &["starting"],
        RecordingStatus::Ending => &["starting", "active"],
        _ => &[],
    };
    if allowed_from.is_empty() {
        return Ok(());
    }
    sqlx::query("UPDATE session_recordings SET status = $2 WHERE id = $1 AND status = ANY($3)")
        .bind(id)
        .bind(to.as_str())
        .bind(allowed_from)
        .execute(db)
        .await?;
    Ok(())
}

async fn mark_failed(db: &PgPool, id: Uuid, error: &str) -> Result<(), sqlx::Error> {
    sqlx::query(&format!(
        "UPDATE session_recordings SET status = 'failed', error = $2, \
         ended_at = COALESCE(ended_at, NOW()) WHERE id = $1 AND status IN {UNFINISHED_SQL}"
    ))
    .bind(id)
    .bind(error)
    .execute(db)
    .await?;
    Ok(())
}

async fn mark_ready(
    db: &PgPool,
    id: Uuid,
    bytes: i64,
    duration_ms: Option<i64>,
    ended_at: Option<DateTime<Utc>>,
) -> Result<(), sqlx::Error> {
    sqlx::query(&format!(
        "UPDATE session_recordings SET status = 'ready', bytes = $2, duration_ms = $3, \
         ended_at = COALESCE($4, ended_at, NOW()), error = NULL \
         WHERE id = $1 AND status IN {UNFINISHED_SQL}"
    ))
    .bind(id)
    .bind(bytes)
    .bind(duration_ms)
    .bind(ended_at)
    .execute(db)
    .await?;
    Ok(())
}

/// Writes what LiveKit reported about an unfinished recording. For a finished
/// file whose size Egress did not report, the bucket is asked (HEAD).
pub async fn apply_snapshot(
    db: &PgPool,
    store: Option<&dyn RecordingStore>,
    id: Uuid,
    snap: &EgressSnapshot,
) -> Result<(), sqlx::Error> {
    match snap.status {
        None => Ok(()),
        Some(RecordingStatus::Ready) => {
            let mut bytes = snap.size_bytes;
            if bytes == 0 {
                if let Some(store) = store {
                    let key: Option<String> =
                        sqlx::query_scalar("SELECT object_key FROM session_recordings WHERE id = $1")
                            .bind(id)
                            .fetch_optional(db)
                            .await?;
                    if let Some(key) = key {
                        match store.head(&key).await {
                            Ok(Some(n)) => bytes = i64::try_from(n).unwrap_or(i64::MAX),
                            Ok(None) => {}
                            Err(e) => tracing::warn!(recording_id = %id, error = %e, "size check failed"),
                        }
                    }
                }
            }
            mark_ready(db, id, bytes, snap.duration_ms, snap.ended_at).await
        }
        Some(RecordingStatus::Failed) => {
            let error = if snap.error.trim().is_empty() {
                "the recorder reported a failure"
            } else {
                snap.error.trim()
            };
            tracing::warn!(recording_id = %id, error, "recording failed");
            mark_failed(db, id, error).await
        }
        Some(s) => set_status_forward(db, id, s).await,
    }
}

/// Time a session end waits for the recorder before giving up.
const SESSION_END_STOP_TIMEOUT: Duration = Duration::from_secs(20);

/// When a session ends: stop its running recording. Best effort, logged; no
/// LiveKit call when nothing is being recorded.
pub async fn stop_for_session(state: &AppState, session_id: Uuid) {
    let row = match unfinished_for_session(&state.db, session_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(%session_id, error = %e, "could not look up the session's recording");
            return;
        }
    };
    match tokio::time::timeout(SESSION_END_STOP_TIMEOUT, stop_row(state, &row)).await {
        Ok(Ok(())) => tracing::info!(%session_id, recording_id = %row.id, "recording stopped: session ended"),
        Ok(Err(e)) => tracing::warn!(%session_id, recording_id = %row.id, error = %e, "could not stop the recording at session end"),
        Err(_) => tracing::warn!(%session_id, recording_id = %row.id, "stopping the recording at session end timed out"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn object_keys_follow_the_layout() {
        let at = Utc.with_ymd_and_hms(2026, 3, 9, 10, 0, 0).unwrap();
        let s = Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
        let r = Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap();
        assert_eq!(
            object_key(at, s, r, RecordingMode::Video),
            "recordings/2026/03/11111111-1111-1111-1111-111111111111/22222222-2222-2222-2222-222222222222.mp4"
        );
        assert!(object_key(at, s, r, RecordingMode::Audio).ends_with(".ogg"));
        assert_eq!(download_name(at, r, "video"), "afifa-2026-03-09-22222222.mp4");
        assert_eq!(download_name(at, r, "audio"), "afifa-2026-03-09-22222222.ogg");
    }

    #[test]
    fn limits_arithmetic() {
        // One hour of video at 1000 kbps + 64 kbps audio: about 479 MB.
        assert_eq!(running_estimate_bytes(3600, RecordingMode::Video, 1000), 3600 * 133_000);
        assert_eq!(running_estimate_bytes(3600, RecordingMode::Audio, 1000), 3600 * 8_000);
        assert_eq!(running_estimate_bytes(-5, RecordingMode::Video, 1000), 0);
        let limit = 40 * 1024 * 1024 * 1024_i64;
        assert!(!storage_full(limit - 1, limit));
        assert!(storage_full(limit, limit), "at the limit counts as full");
        assert!(storage_full(limit + 1, limit));
        assert!(storage_full(0, 0), "a zero limit refuses every recording");
    }

    #[test]
    fn delete_date_is_creation_plus_retention_unless_kept() {
        let at = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        assert_eq!(
            delete_after(at, false, 90),
            Some(Utc.with_ymd_and_hms(2026, 4, 1, 0, 0, 0).unwrap())
        );
        assert_eq!(delete_after(at, true, 90), None);
    }

    #[test]
    fn status_names_round_trip() {
        for s in [
            RecordingStatus::Starting,
            RecordingStatus::Active,
            RecordingStatus::Ending,
            RecordingStatus::Ready,
            RecordingStatus::Failed,
        ] {
            assert_eq!(RecordingStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(RecordingStatus::parse("other"), None);
        assert!(RecordingStatus::Ending.is_unfinished());
        assert!(!RecordingStatus::Ready.is_unfinished());
        assert!(!RecordingStatus::Failed.is_unfinished());
    }
}
