// SPDX-License-Identifier: AGPL-3.0-or-later
//! Calendar outbox: job builders (called from HTTP handlers inside their DB
//! transaction) and the worker that brings each teacher's Google Calendar in
//! line with Afifa (plan 4.5).
//!
//! Jobs name a target, not a change: "sync room R", "sync R's guest lists",
//! "backfill teacher T", "delete these events". The worker rebuilds the wanted
//! Google state from the database and only calls Google where it differs (a
//! hash of the fields we send is kept per event), so retries and duplicates are
//! harmless.
//!
//! Units (one Google event each):
//! - `session:<id>`: a standalone session, or a series row that does not fit
//!   its series (moved, other venue). Single event.
//! - `group:<recurrence_group_id>`: rows from one "repeat weekly" request.
//!   Recurring event `RRULE:FREQ=WEEKLY;BYDAY=..;UNTIL=..`.
//! - `sched:<room>:<start_minutes>:<duration>`: rows generated from a room's
//!   weekly schedules with the same time and length, merged into one series so a
//!   regular halaqah has one Meet link (plan D4).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, Datelike, Duration, Utc};
use rand::Rng;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgExecutor, PgPool};
use uuid::Uuid;

use super::calendar::{meet_state, ApiError, ApiErrorKind, CalendarClient, MeetState, SendUpdates};
use super::config::GoogleConfig;
use super::crypto;
use super::events::{
    attendees_hash, attendees_json, event_body, event_description, event_location, event_summary,
    event_time, hash_parts, DescriptionInput, EventSpec,
};
use super::limiter::RateLimiter;
use super::oauth::{self, OAuthError};
use super::rrule;
use crate::timezone::parse_tz;

/// A job is given up after this many failed attempts (plan 2.2).
pub const MAX_ATTEMPTS: i32 = 8;
/// Longest backoff between two attempts.
pub const MAX_BACKOFF_SECS: i64 = 64;
/// Pause after `403 quotaExceeded`.
pub const QUOTA_PAUSE_MINUTES: i64 = 60;
/// How often a pending Meet link is re-read before it counts as failed.
const MAX_MEET_POLLS: i32 = 10;
const JOBS_PER_TICK: usize = 50;
/// Rows older than this are ignored by the worker.
const HISTORY_DAYS: i64 = 400;
/// Finished jobs (done, skipped) and leftover token revocations are deleted
/// after this many days.
pub const PRUNE_AFTER_DAYS: i32 = 30;
/// The worker prunes at most this often.
const PRUNE_EVERY: StdDuration = StdDuration::from_secs(3600);

pub const VENUE_LIVEKIT: &str = "livekit";
pub const VENUE_MEET: &str = "google_meet";

// ─────────────────────────────── job builders ───────────────────────────────

/// Queue a full sync of one room's events. Coalesced: at most one queued job
/// per room. No-op unless the room's teacher has an active Google connection.
pub async fn enqueue_room_sync<'e, E: PgExecutor<'e>>(ex: E, room_id: Uuid) -> Result<(), sqlx::Error> {
    enqueue_room_sync_after(ex, room_id, 2).await
}

async fn enqueue_room_sync_after<'e, E: PgExecutor<'e>>(
    ex: E,
    room_id: Uuid,
    delay_secs: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO calendar_sync_jobs (kind, organizer_id, payload, dedupe_key, run_after) \
         SELECT 'room_sync', r.teacher_id, jsonb_build_object('room_id', r.id), \
                'room_sync:' || r.teacher_id::text || ':' || r.id::text, \
                now() + make_interval(secs => $2::double precision) \
         FROM rooms r \
         JOIN google_credentials c ON c.user_id = r.teacher_id AND c.status = 'active' \
         WHERE r.id = $1 \
         ON CONFLICT (dedupe_key) WHERE status = 'queued' AND dedupe_key IS NOT NULL DO NOTHING",
    )
    .bind(room_id)
    .bind(delay_secs as f64)
    .execute(ex)
    .await?;
    Ok(())
}

/// Queue a guest-list sync for every Google event of a room (coalesced per room
/// and `send_updates`). `send_updates` only stays for compatibility (it is
/// part of the payload and the dedupe key): the worker decides per guest.
/// Guests removed because they turned calendar invites off are removed with
/// `sendUpdates=none`, every other addition or removal with `all` (AF-013,
/// see `CalendarSync::drop_opted_out_guests`).
pub async fn enqueue_room_attendees_sync<'e, E: PgExecutor<'e>>(
    ex: E,
    room_id: Uuid,
    send_updates: SendUpdates,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO calendar_sync_jobs (kind, organizer_id, payload, dedupe_key, run_after) \
         SELECT 'attendees', r.teacher_id, \
                jsonb_build_object('room_id', r.id, 'send_updates', $2::text), \
                'attendees:' || r.teacher_id::text || ':' || r.id::text || ':' || $2::text, \
                now() + interval '5 seconds' \
         FROM rooms r \
         JOIN google_credentials c ON c.user_id = r.teacher_id AND c.status = 'active' \
         WHERE r.id = $1 \
         ON CONFLICT (dedupe_key) WHERE status = 'queued' AND dedupe_key IS NOT NULL DO NOTHING",
    )
    .bind(room_id)
    .bind(send_updates.as_str())
    .execute(ex)
    .await?;
    Ok(())
}

/// [`enqueue_room_attendees_sync`] for every room where `user_id` is an
/// approved student (account deletion; AF-013 preference changes).
pub async fn enqueue_user_rooms_attendees_sync<'e, E: PgExecutor<'e>>(
    ex: E,
    user_id: Uuid,
    send_updates: SendUpdates,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO calendar_sync_jobs (kind, organizer_id, payload, dedupe_key, run_after) \
         SELECT 'attendees', r.teacher_id, \
                jsonb_build_object('room_id', r.id, 'send_updates', $2::text), \
                'attendees:' || r.teacher_id::text || ':' || r.id::text || ':' || $2::text, \
                now() + interval '5 seconds' \
         FROM enrollments e \
         JOIN rooms r ON r.id = e.room_id \
         JOIN google_credentials c ON c.user_id = r.teacher_id AND c.status = 'active' \
         WHERE e.student_id = $1 AND e.status = 'approved' \
         ON CONFLICT (dedupe_key) WHERE status = 'queued' AND dedupe_key IS NOT NULL DO NOTHING",
    )
    .bind(user_id)
    .bind(send_updates.as_str())
    .execute(ex)
    .await?;
    Ok(())
}

/// Queue a sync of all the teacher's active rooms (after connecting).
pub async fn enqueue_backfill<'e, E: PgExecutor<'e>>(ex: E, user_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO calendar_sync_jobs (kind, organizer_id, payload, dedupe_key, run_after) \
         SELECT 'backfill', c.user_id, '{}'::jsonb, 'backfill:' || c.user_id::text, now() \
         FROM google_credentials c WHERE c.user_id = $1 AND c.status = 'active' \
         ON CONFLICT (dedupe_key) WHERE status = 'queued' AND dedupe_key IS NOT NULL DO NOTHING",
    )
    .bind(user_id)
    .execute(ex)
    .await?;
    Ok(())
}

/// Queue the deletion of every Google event of a room. The event ids travel in
/// the payload because the room (and its links) is about to be deleted.
pub async fn enqueue_room_release<'e, E: PgExecutor<'e>>(ex: E, room_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO calendar_sync_jobs (kind, organizer_id, payload) \
         SELECT 'room_release', l.organizer_id, \
                jsonb_build_object('room_id', $1::uuid, 'event_ids', jsonb_agg(l.google_event_id), \
                                   'event_ends', jsonb_agg(l.series_until)) \
         FROM google_event_links l \
         JOIN google_credentials c ON c.user_id = l.organizer_id AND c.status = 'active' \
         WHERE l.room_id = $1 \
         GROUP BY l.organizer_id",
    )
    .bind(room_id)
    .execute(ex)
    .await?;
    Ok(())
}

/// The teacher's Google connection is gone (disconnected, or its credential
/// failed): their Google Meet rooms go back to the Afifa audio room, and Meet
/// overrides on sessions that have not started follow the room again (NULL).
/// Without a connection no Meet link can be created, so these sessions would
/// otherwise wait for a link forever. A session in progress in Meet right now
/// keeps Meet (pinned as an override). Existing `meet_url` values stay in the
/// table; the API stops offering them once the session's venue is the audio
/// room. Returns the number of rooms switched.
pub async fn revert_meet_venues(conn: &mut PgConnection, teacher_id: Uuid) -> Result<u64, sqlx::Error> {
    // AF-030: a series or حلقة with a pasted Meet link does not depend on the
    // calendar and keeps its mode; only the calendar-made Meet goes back.
    sqlx::query(
        "UPDATE sessions s SET venue = 'google_meet' FROM rooms r \
         WHERE r.id = s.room_id AND r.teacher_id = $1 AND r.venue = 'google_meet' \
           AND NULLIF(btrim(r.meet_link), '') IS NULL \
           AND s.venue IS NULL AND s.status::text = 'in_progress'",
    )
    .bind(teacher_id)
    .execute(&mut *conn)
    .await?;
    let rooms = sqlx::query(
        "UPDATE rooms SET venue = 'livekit' WHERE teacher_id = $1 AND venue = 'google_meet' \
         AND NULLIF(btrim(meet_link), '') IS NULL",
    )
    .bind(teacher_id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    sqlx::query(
        "UPDATE sessions s SET venue = NULL FROM rooms r \
         WHERE r.id = s.room_id AND r.teacher_id = $1 \
           AND s.venue = 'google_meet' AND s.status::text = 'scheduled' \
           AND NULLIF(btrim(s.meet_link), '') IS NULL AND NULLIF(btrim(r.meet_link), '') IS NULL",
    )
    .bind(teacher_id)
    .execute(&mut *conn)
    .await?;
    if rooms > 0 {
        tracing::info!(teacher = %teacher_id, rooms, "Google connection gone: Meet rooms switched back to the audio room");
    }
    Ok(rooms)
}

/// Disconnect: move the encrypted refresh token to the revocation queue,
/// delete the credential and drop the user's queued jobs. Google is called
/// later by the worker, never inside the request. Meet rooms go back to the
/// audio room ([`revert_meet_venues`]).
pub async fn queue_revocation_for_user(conn: &mut PgConnection, user_id: Uuid) -> Result<bool, sqlx::Error> {
    let moved = sqlx::query(
        "INSERT INTO google_token_revocations (user_id, refresh_token_enc, key_version) \
         SELECT user_id, refresh_token_enc, key_version FROM google_credentials WHERE user_id = $1",
    )
    .bind(user_id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    sqlx::query("DELETE FROM google_credentials WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "UPDATE calendar_sync_jobs SET status = 'skipped', last_error = 'disconnected', finished_at = now() \
         WHERE organizer_id = $1 AND status = 'queued'",
    )
    .bind(user_id)
    .execute(&mut *conn)
    .await?;
    revert_meet_venues(conn, user_id).await?;
    Ok(moved > 0)
}

/// The guest list of every event of a room: approved students with an email,
/// never the teacher. All events are built from this one function.
pub async fn guest_emails_for_room<'e, E: PgExecutor<'e>>(
    ex: E,
    room_id: Uuid,
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    // AF-013: filters users who turned off calendar invites
    sqlx::query_as::<_, (Uuid, String)>(
        "SELECT u.id, lower(trim(u.email)) AS email \
         FROM enrollments e \
         JOIN users u ON u.id = e.student_id \
         JOIN rooms r ON r.id = e.room_id \
         WHERE e.room_id = $1 AND e.status = 'approved' \
           AND u.id <> r.teacher_id AND trim(u.email) <> '' \
           AND NOT EXISTS (SELECT 1 FROM notification_preferences np \
                           WHERE np.user_id = u.id AND np.calendar_invites = FALSE) \
         ORDER BY lower(trim(u.email))",
    )
    .bind(room_id)
    .fetch_all(ex)
    .await
}

// ─────────────────────────────── worker ───────────────────────────────

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RunStats {
    pub processed: usize,
    pub done: usize,
    pub retried: usize,
    pub failed: usize,
    pub skipped: usize,
    pub paused: usize,
    pub revoked: usize,
}

#[derive(sqlx::FromRow, Debug, Clone)]
struct JobRow {
    id: Uuid,
    kind: String,
    organizer_id: Uuid,
    payload: Value,
    attempts: i32,
}

#[derive(sqlx::FromRow, Debug, Clone)]
struct CredRow {
    refresh_token_enc: Vec<u8>,
    status: String,
    scopes: String,
}

#[derive(Debug)]
enum JobOutcome {
    Done,
    Skipped(String),
    Retry {
        delay: StdDuration,
        error: String,
        count: bool,
    },
    Failed(String),
    Paused(String),
}

#[derive(Debug, thiserror::Error)]
enum SyncError {
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error(transparent)]
    OAuth(#[from] OAuthError),
    #[error("local rate limit")]
    LocalRate(StdDuration),
    #[error("token cannot be decrypted")]
    Crypto,
    #[error(transparent)]
    Db(#[from] sqlx::Error),
    #[error("{0}")]
    Permanent(String),
}

/// Truncated exponential backoff: 2^n s + up to 1 s jitter, at most 64 s.
pub fn backoff_delay(attempt: i32) -> StdDuration {
    let exp = 2_i64.saturating_pow(attempt.clamp(0, 10) as u32).min(MAX_BACKOFF_SECS);
    let jitter_ms: u64 = rand::thread_rng().gen_range(0..1000);
    StdDuration::from_millis((exp as u64) * 1000 + jitter_ms).min(StdDuration::from_secs(MAX_BACKOFF_SECS as u64))
}

pub struct CalendarSync {
    db: PgPool,
    cfg: Arc<GoogleConfig>,
    http: reqwest::Client,
    base_url: String,
    tokens: Mutex<HashMap<Uuid, (String, Instant)>>,
    limiter: Mutex<RateLimiter>,
    last_prune: Mutex<Option<Instant>>,
}

impl CalendarSync {
    /// `base_url`: public site address used in event descriptions.
    pub fn new(db: PgPool, cfg: GoogleConfig, base_url: &str) -> Self {
        let limiter = RateLimiter::new(cfg.rpm_per_user, cfg.rpm_total);
        Self {
            db,
            cfg: Arc::new(cfg),
            http: super::http_client().clone(),
            base_url: base_url.trim_end_matches('/').to_string(),
            tokens: Mutex::new(HashMap::new()),
            limiter: Mutex::new(limiter),
            last_prune: Mutex::new(None),
        }
    }

    /// One worker pass: prune old rows (at most once an hour), recover stuck
    /// jobs, revoke tokens, process due jobs.
    pub async fn run_once(&self) -> Result<RunStats, sqlx::Error> {
        let mut stats = RunStats::default();
        self.maybe_prune(Instant::now()).await;
        self.recover_stuck().await?;
        stats.revoked = self.process_revocations().await?;
        for _ in 0..JOBS_PER_TICK {
            let Some(job) = self.claim_next().await? else {
                break;
            };
            stats.processed += 1;
            let outcome = self.process_job(&job).await;
            self.finish(&job, outcome, &mut stats).await?;
        }
        Ok(stats)
    }

    /// [`Self::prune_history`] unless it ran less than an hour ago. A failure
    /// is logged and retried on the next hour.
    async fn maybe_prune(&self, now: Instant) {
        {
            let mut last = self.last_prune.lock().expect("prune clock");
            if last.is_some_and(|t| now.saturating_duration_since(t) < PRUNE_EVERY) {
                return;
            }
            *last = Some(now);
        }
        match self.prune_history().await {
            Ok((jobs, revocations)) if jobs + revocations > 0 => {
                tracing::info!(jobs, revocations, "pruned old calendar sync rows");
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "pruning old calendar sync rows failed"),
        }
    }

    /// Deletes jobs that finished (`done`, `skipped`) more than
    /// [`PRUNE_AFTER_DAYS`] days ago, and token revocations queued that long
    /// ago. A revocation row is deleted as soon as it is done or given up, so
    /// only one the worker never got through is left to remove. Failed jobs
    /// stay for the admin card. Returns the rows deleted (jobs, revocations).
    pub async fn prune_history(&self) -> Result<(u64, u64), sqlx::Error> {
        let jobs = sqlx::query(
            "DELETE FROM calendar_sync_jobs WHERE status IN ('done', 'skipped') \
             AND COALESCE(finished_at, created_at) < now() - make_interval(days => $1)",
        )
        .bind(PRUNE_AFTER_DAYS)
        .execute(&self.db)
        .await?
        .rows_affected();
        let revocations = sqlx::query(
            "DELETE FROM google_token_revocations WHERE created_at < now() - make_interval(days => $1)",
        )
        .bind(PRUNE_AFTER_DAYS)
        .execute(&self.db)
        .await?
        .rows_affected();
        Ok((jobs, revocations))
    }

    async fn recover_stuck(&self) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE calendar_sync_jobs j SET status = 'queued', locked_at = NULL \
             WHERE j.status = 'running' AND j.locked_at < now() - interval '10 minutes' \
               AND NOT EXISTS (SELECT 1 FROM calendar_sync_jobs q \
                               WHERE q.status = 'queued' AND q.dedupe_key = j.dedupe_key)",
        )
        .execute(&self.db)
        .await?;
        sqlx::query(
            "UPDATE calendar_sync_jobs SET status = 'skipped', last_error = 'superseded', finished_at = now() \
             WHERE status = 'running' AND locked_at < now() - interval '10 minutes'",
        )
        .execute(&self.db)
        .await?;
        Ok(())
    }

    /// Oldest due job of a teacher who has nothing running and is not paused.
    async fn claim_next(&self) -> Result<Option<JobRow>, sqlx::Error> {
        sqlx::query_as::<_, JobRow>(
            "UPDATE calendar_sync_jobs SET status = 'running', locked_at = now() \
             WHERE id = ( \
               SELECT j.id FROM calendar_sync_jobs j \
               WHERE j.status = 'queued' AND j.run_after <= now() \
                 AND NOT EXISTS (SELECT 1 FROM calendar_sync_jobs r \
                                 WHERE r.organizer_id = j.organizer_id AND r.status = 'running') \
                 AND NOT EXISTS (SELECT 1 FROM google_credentials c \
                                 WHERE c.user_id = j.organizer_id AND c.paused_until > now()) \
               ORDER BY j.created_at \
               FOR UPDATE SKIP LOCKED \
               LIMIT 1) \
             RETURNING id, kind, organizer_id, payload, attempts",
        )
        .fetch_optional(&self.db)
        .await
    }

    async fn finish(&self, job: &JobRow, outcome: JobOutcome, stats: &mut RunStats) -> Result<(), sqlx::Error> {
        match outcome {
            JobOutcome::Done => {
                stats.done += 1;
                sqlx::query(
                    "UPDATE calendar_sync_jobs SET status = 'done', last_error = NULL, \
                     finished_at = now(), locked_at = NULL WHERE id = $1",
                )
                .bind(job.id)
                .execute(&self.db)
                .await?;
            }
            JobOutcome::Skipped(reason) => {
                stats.skipped += 1;
                sqlx::query(
                    "UPDATE calendar_sync_jobs SET status = 'skipped', last_error = $2, \
                     finished_at = now(), locked_at = NULL WHERE id = $1",
                )
                .bind(job.id)
                .bind(reason)
                .execute(&self.db)
                .await?;
            }
            JobOutcome::Failed(error) => {
                stats.failed += 1;
                tracing::warn!(job_id = %job.id, kind = %job.kind, error = %error, "calendar sync job failed");
                sqlx::query(
                    "UPDATE calendar_sync_jobs SET status = 'failed', attempts = attempts + 1, \
                     last_error = $2, finished_at = now(), locked_at = NULL WHERE id = $1",
                )
                .bind(job.id)
                .bind(error)
                .execute(&self.db)
                .await?;
            }
            JobOutcome::Retry { delay, error, count } => {
                stats.retried += 1;
                self.requeue(job, delay, &error, count).await?;
            }
            JobOutcome::Paused(error) => {
                stats.paused += 1;
                self.requeue(
                    job,
                    StdDuration::from_secs((QUOTA_PAUSE_MINUTES * 60) as u64),
                    &error,
                    false,
                )
                .await?;
            }
        }
        Ok(())
    }

    async fn requeue(&self, job: &JobRow, delay: StdDuration, error: &str, count: bool) -> Result<(), sqlx::Error> {
        let r = sqlx::query(
            "UPDATE calendar_sync_jobs SET status = 'queued', locked_at = NULL, \
             attempts = attempts + $2, last_error = $3, \
             run_after = now() + make_interval(secs => $4::double precision) WHERE id = $1",
        )
        .bind(job.id)
        .bind(if count { 1 } else { 0 })
        .bind(error)
        .bind(delay.as_secs_f64())
        .execute(&self.db)
        .await;
        match r {
            Ok(_) => Ok(()),
            // A newer queued job for the same target exists; it does the same work.
            Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23505") => {
                sqlx::query(
                    "UPDATE calendar_sync_jobs SET status = 'skipped', last_error = 'superseded', \
                     finished_at = now(), locked_at = NULL WHERE id = $1",
                )
                .bind(job.id)
                .execute(&self.db)
                .await?;
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    async fn process_job(&self, job: &JobRow) -> JobOutcome {
        let cred: Option<CredRow> = match sqlx::query_as(
            "SELECT refresh_token_enc, status, scopes FROM google_credentials WHERE user_id = $1",
        )
        .bind(job.organizer_id)
        .fetch_optional(&self.db)
        .await
        {
            Ok(c) => c,
            Err(e) => return self.outcome_for(job, SyncError::Db(e)).await,
        };
        let Some(cred) = cred.filter(|c| c.status == "active") else {
            return JobOutcome::Skipped("credential_inactive".into());
        };
        // AF-035: a credential granted for Google Meet only has no calendar
        // to write to; its jobs are skipped and the credential stays as it is.
        if !oauth::scope_contains_calendar(Some(&cred.scopes)) {
            return JobOutcome::Skipped("calendar_scope_missing".into());
        }
        if self.cfg.token_key.is_none() {
            return JobOutcome::Retry {
                delay: StdDuration::from_secs(300),
                error: "token_key_missing".into(),
                count: false,
            };
        }

        let mut ctx = Ctx {
            sync: self,
            organizer: job.organizer_id,
            refresh_token_enc: cred.refresh_token_enc,
            meet_followup: BTreeSet::new(),
        };

        let room_id = job
            .payload
            .get("room_id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok());

        let result: Result<(), SyncError> = match job.kind.as_str() {
            "room_sync" => match room_id {
                Some(r) => self.reconcile_room(&mut ctx, r, Mode::Full).await,
                None => Err(SyncError::Permanent("room_id missing".into())),
            },
            // The payload's `send_updates` is ignored: who gets an e-mail is
            // decided per guest from the stored guest list (AF-013).
            "attendees" => match room_id {
                Some(r) => self.reconcile_room(&mut ctx, r, Mode::AttendeesOnly).await,
                None => Err(SyncError::Permanent("room_id missing".into())),
            },
            "backfill" => self.backfill(&mut ctx).await,
            "room_release" => self.release_events(&mut ctx, &job.payload).await,
            other => Err(SyncError::Permanent(format!("unknown job kind {other}"))),
        };

        match result {
            Ok(()) => {
                for room in std::mem::take(&mut ctx.meet_followup) {
                    if let Err(e) =
                        enqueue_room_sync_after(&self.db, room, self.cfg.meet_poll_delay_secs).await
                    {
                        tracing::warn!(error = %e, "could not queue the Meet link follow-up");
                    }
                }
                JobOutcome::Done
            }
            Err(e) => self.outcome_for(job, e).await,
        }
    }

    async fn outcome_for(&self, job: &JobRow, err: SyncError) -> JobOutcome {
        let next_attempt = job.attempts + 1;
        let retry = |error: String| {
            if next_attempt >= MAX_ATTEMPTS {
                JobOutcome::Failed(error)
            } else {
                JobOutcome::Retry {
                    delay: backoff_delay(next_attempt),
                    error,
                    count: true,
                }
            }
        };
        match err {
            SyncError::LocalRate(wait) => JobOutcome::Retry {
                delay: wait.max(StdDuration::from_millis(500)),
                error: "local_rate_limit".into(),
                count: false,
            },
            SyncError::Api(api) => match api.kind {
                ApiErrorKind::RateLimited | ApiErrorKind::Server | ApiErrorKind::Network => {
                    retry(format!("{:?}", api.kind))
                }
                ApiErrorKind::QuotaExceeded => {
                    let _ = sqlx::query(
                        "UPDATE google_credentials SET paused_until = now() + make_interval(mins => $2), \
                         last_quota_exceeded_at = now(), last_error = 'quota_exceeded' WHERE user_id = $1",
                    )
                    .bind(job.organizer_id)
                    .bind(QUOTA_PAUSE_MINUTES as i32)
                    .execute(&self.db)
                    .await;
                    tracing::warn!(organizer = %job.organizer_id, "Google Calendar usage limit hit; teacher paused for 1 h");
                    JobOutcome::Paused("quota_exceeded".into())
                }
                ApiErrorKind::Unauthorized => {
                    self.mark_credential_error(job.organizer_id, "unauthorized").await;
                    JobOutcome::Failed("unauthorized".into())
                }
                kind => JobOutcome::Failed(format!(
                    "{kind:?} {}",
                    api.reason.unwrap_or_default()
                )),
            },
            SyncError::OAuth(OAuthError::InvalidGrant) => {
                self.mark_credential_error(job.organizer_id, "invalid_grant").await;
                JobOutcome::Failed("invalid_grant".into())
            }
            SyncError::OAuth(OAuthError::Rejected(code)) => JobOutcome::Failed(format!("oauth_{code}")),
            SyncError::OAuth(OAuthError::Transient(_)) => retry("oauth_unavailable".into()),
            SyncError::Crypto => {
                self.mark_credential_error(job.organizer_id, "token_key_mismatch").await;
                JobOutcome::Failed("token_key_mismatch".into())
            }
            SyncError::Db(e) => retry(format!("db: {e}")),
            SyncError::Permanent(msg) => JobOutcome::Failed(msg),
        }
    }

    /// The credential no longer works: mark it, and send the teacher's Meet
    /// rooms back to the audio room ([`revert_meet_venues`]), in one transaction.
    async fn mark_credential_error(&self, user_id: Uuid, code: &str) {
        self.tokens.lock().expect("token cache").remove(&user_id);
        let r: Result<(), sqlx::Error> = async {
            let mut tx = self.db.begin().await?;
            sqlx::query("UPDATE google_credentials SET status = 'error', last_error = $2 WHERE user_id = $1")
                .bind(user_id)
                .bind(code)
                .execute(&mut *tx)
                .await?;
            revert_meet_venues(&mut tx, user_id).await?;
            tx.commit().await
        }
        .await;
        if let Err(e) = r {
            tracing::error!(error = %e, "could not mark the Google credential as failed");
        }
    }

    async fn process_revocations(&self) -> Result<usize, sqlx::Error> {
        process_revocations(&self.db, &self.cfg, &self.http, None).await
    }

    // ─────────────── reconcile ───────────────

    async fn backfill(&self, ctx: &mut Ctx<'_>) -> Result<(), SyncError> {
        let rooms: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM rooms WHERE teacher_id = $1 AND is_active = true ORDER BY created_at",
        )
        .bind(ctx.organizer)
        .fetch_all(&self.db)
        .await?;
        for room in rooms {
            self.reconcile_room(ctx, room, Mode::Full).await?;
        }
        Ok(())
    }

    async fn release_events(&self, ctx: &mut Ctx<'_>, payload: &Value) -> Result<(), SyncError> {
        let ids: Vec<String> = payload
            .get("event_ids")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        let ends: Vec<Option<DateTime<Utc>>> = payload
            .get("event_ends")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .map(|x| x.as_str().and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&Utc)))
                    .collect()
            })
            .unwrap_or_default();
        let now = Utc::now();
        for (i, id) in ids.iter().enumerate() {
            // Events that are fully in the past stay in the calendars as history.
            let past = ends.get(i).copied().flatten().map(|end| end < now).unwrap_or(false);
            if !past {
                ctx.delete(id).await?;
            }
            sqlx::query("DELETE FROM google_event_links WHERE organizer_id = $1 AND google_event_id = $2")
                .bind(ctx.organizer)
                .bind(id)
                .execute(&self.db)
                .await?;
        }
        Ok(())
    }

    async fn reconcile_room(&self, ctx: &mut Ctx<'_>, room_id: Uuid, mode: Mode) -> Result<(), SyncError> {
        let room: Option<RoomRow> = sqlx::query_as(
            "SELECT r.id, r.name, r.teacher_id, r.timezone, r.venue, r.is_active, u.name AS teacher_name, \
                    r.join_code, r.delivery_mode, \
                    (SELECT p.name_ar FROM places p WHERE p.id = r.place_id) AS place_name \
             FROM rooms r JOIN users u ON u.id = r.teacher_id WHERE r.id = $1",
        )
        .bind(room_id)
        .fetch_optional(&self.db)
        .await?;
        let links: Vec<LinkRow> = sqlx::query_as(&format!(
            "SELECT {LINK_COLS} FROM google_event_links WHERE organizer_id = $1 AND room_id = $2 \
             ORDER BY created_at"
        ))
        .bind(ctx.organizer)
        .bind(room_id)
        .fetch_all(&self.db)
        .await?;

        let Some(room) = room else {
            return Ok(());
        };
        let now = Utc::now();
        if room.teacher_id != ctx.organizer {
            // The halaqah has another teacher now: remove this organiser's future events.
            for link in &links {
                if link.series_until.map(|u| u >= now).unwrap_or(true) {
                    self.delete_linked_event(ctx, link).await?;
                }
                self.delete_link(link.id).await?;
            }
            return Ok(());
        }

        let attendees: Vec<String> = guest_emails_for_room(&self.db, room_id)
            .await?
            .into_iter()
            .map(|(_, email)| email)
            .collect();
        let att_hash = attendees_hash(&attendees);

        if mode == Mode::AttendeesOnly {
            for link in &links {
                if link.series_until.map(|u| u < now).unwrap_or(false) {
                    continue;
                }
                if link.attendees_hash.as_deref() == Some(att_hash.as_str()) {
                    continue;
                }
                let mut link = link.clone();
                match self.write_guests(ctx, &mut link, &attendees).await {
                    Ok(()) => {}
                    // Gone in Google: the next full sync recreates it.
                    Err(SyncError::Api(e)) if e.kind == ApiErrorKind::NotFound => {
                        self.delete_link(link.id).await?;
                        enqueue_room_sync(&self.db, room_id).await?;
                    }
                    Err(e) => return Err(e),
                }
            }
            return Ok(());
        }

        let rows: Vec<SessionRow> = sqlx::query_as(
            "SELECT s.id, s.title, s.scheduled_at, s.duration_minutes, s.status::text AS status, \
                    s.recurrence_group_id, s.recurrence_rule, s.schedule_id, \
                    sc.start_time_minutes AS sched_start, sc.duration_minutes AS sched_duration, \
                    s.venue, s.meet_url, \
                    (SELECT p.name_ar FROM places p JOIN rooms r ON r.id = s.room_id \
                      WHERE p.id = COALESCE(s.place_id, r.place_id)) AS place_name \
             FROM sessions s LEFT JOIN schedules sc ON sc.id = s.schedule_id \
             WHERE s.room_id = $1 AND s.scheduled_at > now() - make_interval(days => $2) \
             ORDER BY s.scheduled_at",
        )
        .bind(room_id)
        .bind(HISTORY_DAYS as i32)
        .fetch_all(&self.db)
        .await?;

        let mut units: BTreeMap<String, Vec<SessionRow>> = BTreeMap::new();
        for row in rows {
            units.entry(unit_key(room.id, &row)).or_default().push(row);
        }
        let link_by_key: HashMap<String, LinkRow> =
            links.iter().map(|l| (l.unit_key.clone(), l.clone())).collect();

        let env = RoomEnv {
            room: &room,
            attendees: &attendees,
            att_hash: &att_hash,
            now,
        };

        let mut series_keys: BTreeSet<String> = BTreeSet::new();
        for (key, unit_rows) in &units {
            if is_series_key(key) && unit_rows.iter().any(|r| is_live(r, now, room.is_active)) {
                series_keys.insert(key.clone());
            }
        }
        for link in &links {
            match &link.parent_key {
                Some(p) => {
                    series_keys.insert(p.clone());
                }
                None if is_series_key(&link.unit_key) => {
                    series_keys.insert(link.unit_key.clone());
                }
                None => {}
            }
        }
        let empty: Vec<SessionRow> = Vec::new();
        for key in &series_keys {
            let unit_rows = units.get(key).unwrap_or(&empty);
            let detached: Vec<LinkRow> = links
                .iter()
                .filter(|l| l.parent_key.as_deref() == Some(key.as_str()))
                .cloned()
                .collect();
            self.reconcile_series(ctx, &env, key, unit_rows, link_by_key.get(key), &detached)
                .await?;
        }

        let mut single_keys: BTreeSet<String> = BTreeSet::new();
        for (key, unit_rows) in &units {
            if key.starts_with("session:") && unit_rows.iter().any(|r| is_live(r, now, room.is_active)) {
                single_keys.insert(key.clone());
            }
        }
        for link in &links {
            if link.parent_key.is_none() && link.unit_key.starts_with("session:") {
                single_keys.insert(link.unit_key.clone());
            }
        }
        for key in &single_keys {
            let row = units.get(key).and_then(|v| v.first());
            self.reconcile_single(ctx, &env, key, row, link_by_key.get(key).cloned(), None)
                .await?;
        }
        Ok(())
    }

    /// Venue used when syncing. AF-030 (plan 5.2, 7.2 rows 11-12): always
    /// the Afifa room. The calendar never asks Google for a Meet link
    /// (`conferenceData`) any more, an event that still has one from AF-009
    /// is patched without it (and `sessions.meet_url` is blanked), and the
    /// description and location carry the join link whatever the mode, so a
    /// switch changes nothing in the calendar.
    fn sync_venue(&self, _room: &RoomRow, _row_venue: Option<&str>, _link_venue: Option<&str>) -> &'static str {
        VENUE_LIVEKIT
    }

    /// AF-030: the series' join link (calendar events carry it).
    fn join_link(&self, room: &RoomRow) -> String {
        crate::join_link::url(&self.base_url, &room.join_code)
    }

    async fn delete_link(&self, id: Uuid) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM google_event_links WHERE id = $1")
            .bind(id)
            .execute(&self.db)
            .await?;
        Ok(())
    }

    async fn set_meet_url(&self, session_ids: &[Uuid], url: Option<&str>) -> Result<(), sqlx::Error> {
        if session_ids.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "UPDATE sessions SET meet_url = $2 WHERE id = ANY($1) AND meet_url IS DISTINCT FROM $2",
        )
        .bind(session_ids)
        .bind(url)
        .execute(&self.db)
        .await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn insert_link(
        &self,
        ctx: &Ctx<'_>,
        room_id: Uuid,
        key: &str,
        parent: Option<&str>,
        session_id: Option<Uuid>,
        group_id: Option<Uuid>,
        event_id: &str,
        start: DateTime<Utc>,
        until: DateTime<Utc>,
        venue: &str,
    ) -> Result<LinkRow, sqlx::Error> {
        sqlx::query_as::<_, LinkRow>(&format!(
            "INSERT INTO google_event_links \
               (organizer_id, room_id, unit_key, parent_key, session_id, recurrence_group_id, \
                google_event_id, series_start, series_until, venue) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
             ON CONFLICT (organizer_id, unit_key) DO UPDATE SET google_event_id = EXCLUDED.google_event_id, \
               series_start = EXCLUDED.series_start, series_until = EXCLUDED.series_until, \
               parent_key = EXCLUDED.parent_key, content_hash = NULL, attendees_hash = NULL, \
               attendee_emails = NULL \
             RETURNING {LINK_COLS}"
        ))
        .bind(ctx.organizer)
        .bind(room_id)
        .bind(key)
        .bind(parent)
        .bind(session_id)
        .bind(group_id)
        .bind(event_id)
        .bind(start)
        .bind(until)
        .bind(venue)
        .fetch_one(&self.db)
        .await
    }

    /// Store the Meet state read from an event resource on the link.
    async fn store_meet(&self, link: &mut LinkRow, venue: &str, event: &Value) -> Result<(), sqlx::Error> {
        if venue != VENUE_MEET {
            link.meet_url = None;
            link.meet_status = None;
            link.meet_polls = 0;
        } else {
            match meet_state(event) {
                MeetState::Success(url) => {
                    link.meet_url = Some(url);
                    link.meet_status = Some("success".into());
                }
                MeetState::Pending => link.meet_status = Some("pending".into()),
                MeetState::Failure => link.meet_status = Some("failure".into()),
                MeetState::None => {
                    if link.meet_url.is_none() {
                        link.meet_status = Some("pending".into());
                    }
                }
            }
        }
        link.venue = venue.to_string();
        sqlx::query(
            "UPDATE google_event_links SET venue = $2, meet_url = $3, meet_status = $4, meet_polls = $5, \
             etag = COALESCE($6, etag), synced_at = now() WHERE id = $1",
        )
        .bind(link.id)
        .bind(&link.venue)
        .bind(&link.meet_url)
        .bind(&link.meet_status)
        .bind(link.meet_polls)
        .bind(event.get("etag").and_then(|e| e.as_str()))
        .execute(&self.db)
        .await?;
        Ok(())
    }

    /// After a successful write: the content and the guest list Google has now.
    async fn save_hashes(
        &self,
        link: &mut LinkRow,
        content: &str,
        attendees_hash: &str,
        guests: &[String],
    ) -> Result<(), sqlx::Error> {
        link.content_hash = Some(content.to_string());
        link.attendees_hash = Some(attendees_hash.to_string());
        link.attendee_emails = Some(guests.to_vec());
        sqlx::query(
            "UPDATE google_event_links SET content_hash = $2, attendees_hash = $3, attendee_emails = $4, \
             synced_at = now() WHERE id = $1",
        )
        .bind(link.id)
        .bind(content)
        .bind(attendees_hash)
        .bind(guests)
        .execute(&self.db)
        .await?;
        Ok(())
    }

    /// Records the guest list Google has for this event now (and its hash).
    async fn save_guests(&self, link: &mut LinkRow, guests: &[String]) -> Result<(), sqlx::Error> {
        let hash = attendees_hash(guests);
        sqlx::query(
            "UPDATE google_event_links SET attendees_hash = $2, attendee_emails = $3, synced_at = now() WHERE id = $1",
        )
        .bind(link.id)
        .bind(&hash)
        .bind(guests)
        .execute(&self.db)
        .await?;
        link.attendees_hash = Some(hash);
        link.attendee_emails = Some(guests.to_vec());
        Ok(())
    }

    /// The addresses among `emails` whose users turned calendar invites off (AF-013).
    async fn opted_out_among(&self, emails: &[String]) -> Result<HashSet<String>, sqlx::Error> {
        if emails.is_empty() {
            return Ok(HashSet::new());
        }
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT lower(trim(u.email)) FROM users u \
             JOIN notification_preferences np ON np.user_id = u.id \
             WHERE np.calendar_invites = FALSE AND lower(trim(u.email)) = ANY($1)",
        )
        .bind(emails)
        .fetch_all(&self.db)
        .await?;
        Ok(rows.into_iter().collect())
    }

    /// AF-013, first step of every change to an event's guest list: guests who
    /// leave it because they turned calendar invites off are removed on their
    /// own with `sendUpdates=none`, so Google sends them no cancellation. Every
    /// other addition or removal then goes out with `sendUpdates=all` (a new
    /// student gets Google's invitation, a removed one its cancellation),
    /// whichever job happens to run first. Needs the guest list last written
    /// to Google (`attendee_emails`); without it nothing is done here.
    async fn drop_opted_out_guests(
        &self,
        ctx: &mut Ctx<'_>,
        link: &mut LinkRow,
        wanted: &[String],
    ) -> Result<(), SyncError> {
        let Some(previous) = link.attendee_emails.clone() else {
            return Ok(());
        };
        let wanted: HashSet<&str> = wanted.iter().map(String::as_str).collect();
        let removed: Vec<String> = previous.iter().filter(|e| !wanted.contains(e.as_str())).cloned().collect();
        let opted_out = self.opted_out_among(&removed).await?;
        if opted_out.is_empty() {
            return Ok(());
        }
        let keep: Vec<String> = previous.into_iter().filter(|e| !opted_out.contains(e)).collect();
        ctx.patch_with(
            &link.google_event_id,
            &json!({ "attendees": attendees_json(&keep) }),
            false,
            SendUpdates::None,
        )
        .await?;
        self.save_guests(link, &keep).await?;
        Ok(())
    }

    /// Brings one event's guest list to `wanted`: opted-out guests leave
    /// silently, then the rest of the change goes out with `sendUpdates=all`.
    async fn write_guests(
        &self,
        ctx: &mut Ctx<'_>,
        link: &mut LinkRow,
        wanted: &[String],
    ) -> Result<(), SyncError> {
        self.drop_opted_out_guests(ctx, link, wanted).await?;
        if guests_match(link, wanted) {
            return Ok(());
        }
        ctx.patch(&link.google_event_id, &json!({ "attendees": attendees_json(wanted) }), false)
            .await?;
        self.save_guests(link, wanted).await?;
        Ok(())
    }

    /// Deletes a linked event. Guests who turned calendar invites off are
    /// removed silently first, so only the others get Google's cancellation.
    /// An event that is already gone counts as deleted.
    async fn delete_linked_event(&self, ctx: &mut Ctx<'_>, link: &LinkRow) -> Result<(), SyncError> {
        let mut link = link.clone();
        match self.drop_opted_out_guests(ctx, &mut link, &[]).await {
            Ok(()) => {}
            Err(SyncError::Api(e)) if e.kind == ApiErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        }
        ctx.delete(&link.google_event_id).await
    }

    /// Re-read a pending Meet link. Returns true when the link became known.
    async fn poll_meet(&self, ctx: &mut Ctx<'_>, link: &mut LinkRow, room_id: Uuid) -> Result<bool, SyncError> {
        if link.meet_status.as_deref() != Some("pending") {
            return Ok(false);
        }
        let event = match ctx.get(&link.google_event_id).await {
            Ok(e) => e,
            Err(SyncError::Api(e)) if e.kind == ApiErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        link.meet_polls += 1;
        let venue = link.venue.clone();
        self.store_meet(link, &venue, &event).await?;
        if link.meet_status.as_deref() == Some("pending") {
            if link.meet_polls >= MAX_MEET_POLLS {
                link.meet_status = Some("failure".into());
                sqlx::query("UPDATE google_event_links SET meet_status = 'failure' WHERE id = $1")
                    .bind(link.id)
                    .execute(&self.db)
                    .await?;
            } else {
                ctx.meet_followup.insert(room_id);
            }
            return Ok(false);
        }
        Ok(link.meet_url.is_some())
    }

    /// One single event (standalone session or a row detached from its series).
    async fn reconcile_single(
        &self,
        ctx: &mut Ctx<'_>,
        env: &RoomEnv<'_>,
        key: &str,
        row: Option<&SessionRow>,
        link: Option<LinkRow>,
        parent: Option<&str>,
    ) -> Result<(), SyncError> {
        let room = env.room;
        let now = env.now;
        let live = row.map(|r| is_live(r, now, room.is_active)).unwrap_or(false);
        if !live {
            if let Some(link) = link {
                let gone = row.map(|r| r.status == "cancelled").unwrap_or(true) || !room.is_active;
                if gone {
                    let future = link.series_until.map(|u| u > now).unwrap_or(true);
                    if future {
                        self.delete_linked_event(ctx, &link).await?;
                    }
                    self.delete_link(link.id).await?;
                }
            }
            return Ok(());
        }
        let row = row.expect("live implies a row");
        let mut link = link;
        let venue = self.sync_venue(room, row.venue.as_deref(), link.as_ref().map(|l| l.venue.as_str()));
        let join_link = self.join_link(room);
        let place = room.in_person().then_some(row.place_name.as_deref()).flatten();
        let start = row.scheduled_at;
        let end = row.end();

        for _round in 0..4 {
            let body = event_body(&EventSpec {
                summary: event_summary(&room.name, row.title.as_deref()),
                description: event_description(&DescriptionInput {
                    join_link: &join_link,
                    place_name: place,
                    teacher_name: &room.teacher_name,
                }),
                location: event_location(&join_link, place),
                start,
                end,
                tz: &room.timezone,
                recurrence: None,
                private: private_props(key, room.id, Some(row.id)),
            });
            // AF-030: the mode is not part of the event any more.
            let content_hash = hash_parts(&[&body.to_string()]);

            let Some(current) = link.as_mut() else {
                // Idempotent insert: an earlier attempt may have created it already.
                let (event, adopted) = match ctx.find(key).await? {
                    Some(ev) => (ev, true),
                    None => {
                        let mut b = body.clone();
                        b["attendees"] = attendees_json(env.attendees);
                        // AF-030: never a conference (no Google Meet button).
                        (ctx.insert(&b, false).await?, false)
                    }
                };
                let event_id = event_id_of(&event)?;
                let mut new_link = self
                    .insert_link(ctx, room.id, key, parent, Some(row.id), None, &event_id, start, end, venue)
                    .await?;
                if adopted {
                    // Found from an earlier attempt: keep its Meet link and note
                    // its guests; the content hash stays empty so the next round
                    // patches everything else.
                    self.store_meet(&mut new_link, event_venue(&event), &event).await?;
                    self.save_guests(&mut new_link, &event_attendee_emails(&event)).await?;
                } else {
                    self.store_meet(&mut new_link, venue, &event).await?;
                    self.save_hashes(&mut new_link, &content_hash, env.att_hash, env.attendees).await?;
                }
                link = Some(new_link);
                // Next round: patch an adopted event, or read a pending Meet link.
                continue;
            };

            if current.parent_key.as_deref() != parent || current.series_start != Some(start) || current.series_until != Some(end) {
                sqlx::query(
                    "UPDATE google_event_links SET parent_key = $2, series_start = $3, series_until = $4, session_id = $5 WHERE id = $1",
                )
                .bind(current.id)
                .bind(parent)
                .bind(start)
                .bind(end)
                .bind(row.id)
                .execute(&self.db)
                .await?;
                current.parent_key = parent.map(str::to_string);
                current.series_start = Some(start);
                current.series_until = Some(end);
            }

            // AF-030: an event with AF-009's conference loses it.
            let needs_conf_remove = venue == VENUE_LIVEKIT && current.venue == VENUE_MEET;
            let content_changed = current.content_hash.as_deref() != Some(content_hash.as_str());
            let guests_changed = current.attendees_hash.as_deref() != Some(env.att_hash);
            if content_changed || guests_changed || needs_conf_remove {
                let mut b = body.clone();
                b["attendees"] = attendees_json(env.attendees);
                let conf = needs_conf_remove;
                if needs_conf_remove {
                    b["conferenceData"] = Value::Null;
                }
                // AF-013: opted-out guests leave silently first; the full patch
                // (all) follows only when something else is left to change.
                let mut result: Result<Option<Value>, SyncError> = Ok(None);
                if guests_changed {
                    if let Err(e) = self.drop_opted_out_guests(ctx, current, env.attendees).await {
                        result = Err(e);
                    }
                }
                if result.is_ok() && (content_changed || needs_conf_remove || !guests_match(current, env.attendees)) {
                    result = ctx.patch(&current.google_event_id, &b, conf).await.map(Some);
                }
                match result {
                    Ok(Some(event)) => {
                        self.store_meet(current, venue, &event).await?;
                        self.save_hashes(current, &content_hash, env.att_hash, env.attendees).await?;
                    }
                    Ok(None) => {
                        self.save_hashes(current, &content_hash, env.att_hash, env.attendees).await?;
                    }
                    Err(SyncError::Api(e)) if e.kind == ApiErrorKind::NotFound => {
                        // Deleted in Google (or another account): create it again.
                        self.delete_link(current.id).await?;
                        link = None;
                        continue;
                    }
                    Err(e) => return Err(e),
                }
            }

            if venue == VENUE_MEET && self.poll_meet(ctx, current, room.id).await? {
                // The link is known now: put it into the description.
                continue;
            }
            break;
        }

        let url = link
            .as_ref()
            .filter(|l| venue == VENUE_MEET && l.venue == VENUE_MEET)
            .and_then(|l| l.meet_url.clone());
        if row.meet_url != url {
            self.set_meet_url(&[row.id], url.as_deref()).await?;
        }
        Ok(())
    }

    /// One recurring event and its instances; rows that do not fit become
    /// single events with `parent_key` = this unit.
    async fn reconcile_series(
        &self,
        ctx: &mut Ctx<'_>,
        env: &RoomEnv<'_>,
        key: &str,
        rows: &[SessionRow],
        link: Option<&LinkRow>,
        detached_links: &[LinkRow],
    ) -> Result<(), SyncError> {
        let room = env.room;
        let now = env.now;
        let series_venue = self.sync_venue(room, None, link.map(|l| l.venue.as_str()));
        let row_venue = |r: &SessionRow| -> &'static str {
            match r.venue.as_deref() {
                None => series_venue,
                Some(v) => self.sync_venue(room, Some(v), Some(series_venue)),
            }
        };

        // Original start of every row (kept from the first time the worker saw it).
        let mut map: BTreeMap<Uuid, DateTime<Utc>> =
            link.map(|l| parse_instance_map(&l.instance_map)).unwrap_or_default();
        let ids: HashSet<Uuid> = rows.iter().map(|r| r.id).collect();
        map.retain(|id, _| ids.contains(id));
        for r in rows {
            map.entry(r.id).or_insert(r.scheduled_at);
        }
        let map = map;
        let original = |r: &SessionRow| map.get(&r.id).copied().unwrap_or(r.scheduled_at);

        let series_start: Option<DateTime<Utc>> = match link.and_then(|l| l.series_start) {
            Some(s) => Some(s),
            None => rows
                .iter()
                .filter(|r| {
                    is_live(r, now, room.is_active) && r.status == "scheduled" && row_venue(r) == series_venue
                })
                .map(|r| r.scheduled_at)
                .min(),
        };
        let members: Vec<&SessionRow> = match series_start {
            Some(start) => rows
                .iter()
                .filter(|r| original(r) >= start && row_venue(r) == series_venue)
                .collect(),
            None => Vec::new(),
        };
        let active: Vec<&SessionRow> = members.iter().copied().filter(|r| r.status != "cancelled").collect();

        let mut series_link: Option<LinkRow> = link.cloned();
        let mut matched: HashSet<Uuid> = HashSet::new();

        if active.is_empty() || series_start.is_none() || !room.is_active {
            // No series wanted any more.
            if let Some(l) = series_link.take() {
                if l.series_until.map(|u| u >= now).unwrap_or(true) {
                    self.delete_linked_event(ctx, &l).await?;
                }
                self.delete_link(l.id).await?;
            }
        } else {
            let start = series_start.expect("checked above");
            let until = active.iter().map(|r| original(r)).max().unwrap_or(start);
            let duration = mode_of(active.iter().map(|r| r.duration_minutes)).unwrap_or(60);
            let title = mode_of(active.iter().map(|r| r.title.clone().unwrap_or_default())).unwrap_or_default();
            let title_opt = if title.trim().is_empty() { None } else { Some(title.as_str()) };
            let tz = parse_tz(&room.timezone);
            let group_days = if key.starts_with("group:") {
                rows.iter()
                    .find_map(|r| r.recurrence_rule.as_deref())
                    .and_then(rrule::parse_weekly_rule)
            } else {
                None
            };
            let days: Vec<u8> = group_days.unwrap_or_else(|| {
                let mut d: Vec<u8> = active
                    .iter()
                    .map(|r| original(r).with_timezone(&tz).weekday().num_days_from_monday() as u8)
                    .collect();
                d.sort_unstable();
                d.dedup();
                d
            });
            let Some(rule) = rrule::build_weekly_rrule(&days, until) else {
                return Err(SyncError::Permanent(format!("no weekdays for {key}")));
            };
            let join_link = self.join_link(room);
            let place = room.in_person().then_some(room.place_name.as_deref()).flatten();
            let rows_state: String = rows
                .iter()
                .map(|r| {
                    format!(
                        "{}|{}|{}|{}|{}|{}|{}",
                        r.id,
                        original(r).timestamp(),
                        r.scheduled_at.timestamp(),
                        r.duration_minutes,
                        r.status,
                        r.title.clone().unwrap_or_default(),
                        row_venue(r)
                    )
                })
                .collect::<Vec<_>>()
                .join(";");
            let group_id = rows.iter().find_map(|r| r.recurrence_group_id);

            let mut rounds = 0;
            loop {
                rounds += 1;
                let body = event_body(&EventSpec {
                    summary: event_summary(&room.name, title_opt),
                    description: event_description(&DescriptionInput {
                        join_link: &join_link,
                        place_name: place,
                        teacher_name: &room.teacher_name,
                    }),
                    location: event_location(&join_link, place),
                    start,
                    end: start + Duration::minutes(duration as i64),
                    tz: &room.timezone,
                    recurrence: Some(rule.clone()),
                    private: private_props(key, room.id, None),
                });
                // AF-030: the mode is not part of the event any more.
                let content_hash = hash_parts(&[&body.to_string(), &rows_state]);

                if let Some(l) = series_link.as_ref() {
                    let unchanged = l.content_hash.as_deref() == Some(content_hash.as_str())
                        && l.attendees_hash.as_deref() == Some(env.att_hash)
                        && l.meet_status.as_deref() != Some("pending")
                        && !(series_venue == VENUE_MEET && l.venue != VENUE_MEET);
                    if unchanged {
                        // Same state as the last successful sync, detached rows included.
                        return Ok(());
                    }
                }

                let mut content_changed = true;
                if series_link.is_none() {
                    let (event, adopted) = match ctx.find(key).await? {
                        Some(ev) => (ev, true),
                        None => {
                            let mut b = body.clone();
                            b["attendees"] = attendees_json(env.attendees);
                            // AF-030: never a conference (no Google Meet button).
                            (ctx.insert(&b, false).await?, false)
                        }
                    };
                    let event_id = event_id_of(&event)?;
                    let mut new_link = self
                        .insert_link(ctx, room.id, key, None, None, group_id, &event_id, start, until, series_venue)
                        .await?;
                    if adopted {
                        // Found from an earlier attempt: keep its Meet link and note
                        // its guests, patch everything else.
                        self.store_meet(&mut new_link, event_venue(&event), &event).await?;
                        self.save_guests(&mut new_link, &event_attendee_emails(&event)).await?;
                        series_link = Some(new_link);
                        if rounds < 3 {
                            continue;
                        }
                    } else {
                        self.store_meet(&mut new_link, series_venue, &event).await?;
                        self.save_guests(&mut new_link, env.attendees).await?;
                        series_link = Some(new_link);
                    }
                } else {
                    let mut gone = false;
                    {
                        let current = series_link.as_mut().expect("checked above");
                        content_changed = current.content_hash.as_deref() != Some(content_hash.as_str());
                        let guests_changed = current.attendees_hash.as_deref() != Some(env.att_hash);
                        // AF-030: an event with AF-009's conference loses it.
                        let needs_conf_remove = series_venue == VENUE_LIVEKIT && current.venue == VENUE_MEET;
                        if content_changed || guests_changed || needs_conf_remove {
                            let mut b = body.clone();
                            b["attendees"] = attendees_json(env.attendees);
                            let conf = needs_conf_remove;
                            if needs_conf_remove {
                                b["conferenceData"] = Value::Null;
                            }
                            // AF-013: opted-out guests leave silently first.
                            let mut result: Result<Option<Value>, SyncError> = Ok(None);
                            if guests_changed {
                                if let Err(e) = self.drop_opted_out_guests(ctx, current, env.attendees).await {
                                    result = Err(e);
                                }
                            }
                            if result.is_ok()
                                && (content_changed || needs_conf_remove || !guests_match(current, env.attendees))
                            {
                                result = ctx.patch(&current.google_event_id, &b, conf).await.map(Some);
                            }
                            match result {
                                Ok(Some(event)) => {
                                    self.store_meet(current, series_venue, &event).await?;
                                    self.save_guests(current, env.attendees).await?;
                                }
                                Ok(None) => {}
                                Err(SyncError::Api(e)) if e.kind == ApiErrorKind::NotFound => gone = true,
                                Err(e) => return Err(e),
                            }
                        }
                        if !gone && current.series_until != Some(until) {
                            sqlx::query("UPDATE google_event_links SET series_until = $2 WHERE id = $1")
                                .bind(current.id)
                                .bind(until)
                                .execute(&self.db)
                                .await?;
                            current.series_until = Some(until);
                        }
                    }
                    if gone {
                        // Deleted in Google: start over with a fresh series on the next job.
                        if let Some(l) = series_link.take() {
                            self.delete_link(l.id).await?;
                        }
                        enqueue_room_sync(&self.db, room.id).await?;
                        return Ok(());
                    }
                }

                let current = series_link.as_mut().expect("series link exists here");
                if series_venue == VENUE_MEET && self.poll_meet(ctx, current, room.id).await? && rounds < 3 {
                    // The link is known now: send the description with it first.
                    current.content_hash = None;
                    continue;
                }

                if content_changed {
                    let originals: HashMap<Uuid, i64> = map.iter().map(|(k, v)| (*k, v.timestamp())).collect();
                    matched = self.reconcile_instances(ctx, env, current, &members, &originals).await?;
                } else {
                    // Only the guest list changed: instances and detached rows stay as they were.
                    matched = members
                        .iter()
                        .filter(|r| !detached_links.iter().any(|l| l.session_id == Some(r.id)))
                        .map(|r| r.id)
                        .collect();
                }
                self.save_hashes(current, &content_hash, env.att_hash, env.attendees).await?;
                sqlx::query("UPDATE google_event_links SET instance_map = $2 WHERE id = $1")
                    .bind(current.id)
                    .bind(instance_map_json(&map))
                    .execute(&self.db)
                    .await?;
                break;
            }
        }

        // Meet link of the series onto its matched rows.
        let series_url = series_link
            .as_ref()
            .filter(|l| series_venue == VENUE_MEET && l.venue == VENUE_MEET)
            .and_then(|l| l.meet_url.clone());
        let matched_ids: Vec<Uuid> = rows.iter().filter(|r| matched.contains(&r.id)).map(|r| r.id).collect();
        self.set_meet_url(&matched_ids, series_url.as_deref()).await?;

        // Rows that do not fit the series: single events.
        let mut detached_now: HashSet<Uuid> = HashSet::new();
        for r in rows {
            if matched.contains(&r.id) || !is_live(r, now, room.is_active) {
                continue;
            }
            detached_now.insert(r.id);
            let single_key = format!("session:{}", r.id);
            let existing = detached_links.iter().find(|l| l.unit_key == single_key).cloned();
            self.reconcile_single(ctx, env, &single_key, Some(r), existing, Some(key)).await?;
        }
        for l in detached_links {
            if l.session_id.map(|id| detached_now.contains(&id)).unwrap_or(false) {
                continue;
            }
            let row = l.session_id.and_then(|id| rows.iter().find(|r| r.id == id));
            let attached = row.map(|r| matched.contains(&r.id)).unwrap_or(false);
            let gone = row.map(|r| r.status == "cancelled").unwrap_or(true);
            if attached || gone || !room.is_active {
                // Back in the series, cancelled or deleted: drop the single event.
                if l.series_until.map(|u| u > now).unwrap_or(true) {
                    self.delete_linked_event(ctx, l).await?;
                }
                self.delete_link(l.id).await?;
            }
        }
        Ok(())
    }

    /// Bring instances in line with rows: move or rename changed rows, cancel
    /// rows that are cancelled and occurrences that have no row. Returns the ids
    /// of rows that matched an instance.
    async fn reconcile_instances(
        &self,
        ctx: &mut Ctx<'_>,
        env: &RoomEnv<'_>,
        link: &LinkRow,
        members: &[&SessionRow],
        originals: &HashMap<Uuid, i64>,
    ) -> Result<HashSet<Uuid>, SyncError> {
        let room = env.room;
        let instances = ctx.instances(&link.google_event_id, env.now).await?;
        let mut by_original: HashMap<i64, &Value> = HashMap::new();
        for inst in &instances {
            if let Some(t) = instance_time(inst, "originalStartTime") {
                by_original.insert(t.timestamp(), inst);
            }
        }
        let mut matched: HashSet<Uuid> = HashSet::new();
        let mut used: HashSet<i64> = HashSet::new();
        for r in members {
            let Some(orig) = originals.get(&r.id).copied() else {
                continue;
            };
            let Some(inst) = by_original.get(&orig) else {
                continue;
            };
            used.insert(orig);
            matched.insert(r.id);
            let inst_id = inst.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string();
            let inst_cancelled = inst.get("status").and_then(|s| s.as_str()) == Some("cancelled");
            match r.status.as_str() {
                "cancelled" => {
                    if !inst_cancelled {
                        ctx.patch(&inst_id, &json!({"status": "cancelled"}), false).await?;
                    }
                }
                "scheduled" => {
                    let want_summary = event_summary(&room.name, r.title.as_deref());
                    let same_start = instance_time(inst, "start").map(|t| t.timestamp()) == Some(r.scheduled_at.timestamp());
                    let same_end = instance_time(inst, "end").map(|t| t.timestamp()) == Some(r.end().timestamp());
                    let same_summary = inst.get("summary").and_then(|s| s.as_str()) == Some(want_summary.as_str());
                    if inst_cancelled || !same_start || !same_end || !same_summary {
                        let body = json!({
                            "start": event_time(r.scheduled_at, &room.timezone),
                            "end": event_time(r.end(), &room.timezone),
                            "summary": want_summary,
                            "status": "confirmed",
                        });
                        ctx.patch(&inst_id, &body, false).await?;
                    }
                }
                _ => {}
            }
        }
        for (orig, inst) in &by_original {
            if used.contains(orig) || inst.get("status").and_then(|s| s.as_str()) == Some("cancelled") {
                continue;
            }
            let inst_id = inst.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string();
            ctx.patch(&inst_id, &json!({"status": "cancelled"}), false).await?;
        }
        Ok(matched)
    }
}

/// Revokes at Google the refresh tokens queued by a disconnect (all due ones,
/// or only `only_user`'s). Shared by the calendar worker and, AF-035, by the
/// disconnect itself and the revocation loop that runs when Calendar is off
/// but the Meet API is configured ([`super::spawn_background`]): Meet-only
/// credentials are revoked without the calendar worker.
pub async fn process_revocations(
    db: &PgPool,
    cfg: &GoogleConfig,
    http: &reqwest::Client,
    only_user: Option<Uuid>,
) -> Result<usize, sqlx::Error> {
    let Some(key) = cfg.token_key else {
        return Ok(0);
    };
    let rows: Vec<(Uuid, Option<Uuid>, Vec<u8>, i32)> = sqlx::query_as(
        "SELECT id, user_id, refresh_token_enc, attempts FROM google_token_revocations \
         WHERE run_after <= now() AND ($1::uuid IS NULL OR user_id = $1) ORDER BY created_at LIMIT 20",
    )
    .bind(only_user)
    .fetch_all(db)
    .await?;
    let mut revoked = 0;
    for (id, owner, blob, attempts) in rows {
        // The token was encrypted for its owner (associated data).
        let decrypted = match owner {
            Some(owner) => crypto::decrypt_str(&key, owner, &blob),
            None => Err(crypto::CryptoError::Decrypt),
        };
        let token = match decrypted {
            Ok(t) => t,
            Err(_) => {
                tracing::warn!(revocation = %id, "cannot decrypt a token queued for revocation; dropped");
                sqlx::query("DELETE FROM google_token_revocations WHERE id = $1")
                    .bind(id)
                    .execute(db)
                    .await?;
                continue;
            }
        };
        match oauth::revoke_token(http, cfg, &token).await {
            Ok(()) | Err(OAuthError::InvalidGrant) | Err(OAuthError::Rejected(_)) => {
                sqlx::query("DELETE FROM google_token_revocations WHERE id = $1")
                    .bind(id)
                    .execute(db)
                    .await?;
                revoked += 1;
            }
            Err(OAuthError::Transient(e)) => {
                if attempts + 1 >= MAX_ATTEMPTS {
                    tracing::warn!(revocation = %id, error = %e, "token revocation gave up");
                    sqlx::query("DELETE FROM google_token_revocations WHERE id = $1")
                        .bind(id)
                        .execute(db)
                        .await?;
                } else {
                    sqlx::query(
                        "UPDATE google_token_revocations SET attempts = attempts + 1, last_error = $2, \
                         run_after = now() + make_interval(secs => $3::double precision) WHERE id = $1",
                    )
                    .bind(id)
                    .bind(e)
                    .bind(backoff_delay(attempts + 1).as_secs_f64())
                    .execute(db)
                    .await?;
                }
            }
        }
    }
    Ok(revoked)
}

/// Spawn the 10-second worker loop.
pub fn spawn_worker(sync: Arc<CalendarSync>) {
    tracing::info!("Google Calendar sync worker started (poll interval 10s)");
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(StdDuration::from_secs(10));
        loop {
            interval.tick().await;
            if let Err(e) = sync.run_once().await {
                tracing::error!(error = %e, "calendar sync pass failed");
            }
        }
    });
}

// ─────────────────────────────── helpers ───────────────────────────────

const LINK_COLS: &str = "id, unit_key, parent_key, session_id, google_event_id, series_start, series_until, \
     instance_map, venue, meet_url, meet_status, meet_polls, content_hash, attendees_hash, attendee_emails";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Full,
    AttendeesOnly,
}

#[derive(sqlx::FromRow, Debug, Clone)]
struct RoomRow {
    id: Uuid,
    name: String,
    teacher_id: Uuid,
    timezone: String,
    is_active: bool,
    teacher_name: String,
    /// AF-030: the events carry the join link (and a حضوري series' place).
    join_code: String,
    delivery_mode: String,
    place_name: Option<String>,
}

impl RoomRow {
    fn in_person(&self) -> bool {
        self.delivery_mode == crate::courses::DELIVERY_IN_PERSON
    }
}

struct RoomEnv<'a> {
    room: &'a RoomRow,
    attendees: &'a [String],
    att_hash: &'a str,
    now: DateTime<Utc>,
}

#[derive(sqlx::FromRow, Debug, Clone)]
struct SessionRow {
    id: Uuid,
    title: Option<String>,
    scheduled_at: DateTime<Utc>,
    duration_minutes: i32,
    status: String,
    recurrence_group_id: Option<Uuid>,
    recurrence_rule: Option<String>,
    #[allow(dead_code)]
    schedule_id: Option<Uuid>,
    sched_start: Option<i16>,
    sched_duration: Option<i32>,
    venue: Option<String>,
    meet_url: Option<String>,
    /// AF-030: where a حلقة of a حضوري series is held (its own place, else
    /// the series').
    #[sqlx(default)]
    place_name: Option<String>,
}

impl SessionRow {
    fn end(&self) -> DateTime<Utc> {
        self.scheduled_at + Duration::minutes(self.duration_minutes.max(1) as i64)
    }
}

#[derive(sqlx::FromRow, Debug, Clone)]
struct LinkRow {
    id: Uuid,
    unit_key: String,
    parent_key: Option<String>,
    session_id: Option<Uuid>,
    google_event_id: String,
    series_start: Option<DateTime<Utc>>,
    series_until: Option<DateTime<Utc>>,
    instance_map: Value,
    venue: String,
    meet_url: Option<String>,
    meet_status: Option<String>,
    meet_polls: i32,
    content_hash: Option<String>,
    attendees_hash: Option<String>,
    /// Guest list last written to Google (lower-case addresses), so the next
    /// write knows who is added and who is removed (AF-013).
    attendee_emails: Option<Vec<String>>,
}

/// True when the guest list last written to Google is `wanted` (as a set).
/// Without a stored list (rows written before it was kept), the hash decides.
fn guests_match(link: &LinkRow, wanted: &[String]) -> bool {
    match &link.attendee_emails {
        Some(list) => {
            let have: BTreeSet<&str> = list.iter().map(String::as_str).collect();
            let want: BTreeSet<&str> = wanted.iter().map(String::as_str).collect();
            have == want
        }
        None => link.attendees_hash.as_deref() == Some(attendees_hash(wanted).as_str()),
    }
}

/// Guest addresses of an event resource, lower-case and sorted.
fn event_attendee_emails(event: &Value) -> Vec<String> {
    let mut out: Vec<String> = event
        .get("attendees")
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get("email").and_then(|e| e.as_str()))
                .map(|e| e.trim().to_lowercase())
                .filter(|e| !e.is_empty())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out.dedup();
    out
}

fn unit_key(room_id: Uuid, row: &SessionRow) -> String {
    if let Some(g) = row.recurrence_group_id {
        return format!("group:{g}");
    }
    if let (Some(start), Some(dur)) = (row.sched_start, row.sched_duration) {
        return format!("sched:{room_id}:{start}:{dur}");
    }
    format!("session:{}", row.id)
}

fn is_series_key(key: &str) -> bool {
    key.starts_with("group:") || key.starts_with("sched:")
}

/// A row Google should show as upcoming: not finished, not cancelled.
fn is_live(row: &SessionRow, now: DateTime<Utc>, room_active: bool) -> bool {
    room_active && matches!(row.status.as_str(), "scheduled" | "in_progress") && row.end() > now
}

fn private_props(key: &str, room_id: Uuid, session_id: Option<Uuid>) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    m.insert("afifa_unit".to_string(), key.to_string());
    m.insert("afifa_room".to_string(), room_id.to_string());
    if let Some(s) = session_id {
        m.insert("afifa_session".to_string(), s.to_string());
    }
    m
}

fn event_id_of(event: &Value) -> Result<String, SyncError> {
    event
        .get("id")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| SyncError::Permanent("event without id".into()))
}

fn event_venue(event: &Value) -> &'static str {
    if event.get("conferenceData").is_some() {
        VENUE_MEET
    } else {
        VENUE_LIVEKIT
    }
}

fn parse_instance_map(v: &Value) -> BTreeMap<Uuid, DateTime<Utc>> {
    let mut out = BTreeMap::new();
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            if let (Ok(id), Some(ts)) = (Uuid::parse_str(k), val.as_str()) {
                if let Ok(dt) = DateTime::parse_from_rfc3339(ts) {
                    out.insert(id, dt.with_timezone(&Utc));
                }
            }
        }
    }
    out
}

fn instance_map_json(map: &BTreeMap<Uuid, DateTime<Utc>>) -> Value {
    let obj: serde_json::Map<String, Value> = map
        .iter()
        .map(|(k, v)| (k.to_string(), Value::String(v.to_rfc3339())))
        .collect();
    Value::Object(obj)
}

fn instance_time(inst: &Value, field: &str) -> Option<DateTime<Utc>> {
    inst.get(field)
        .and_then(|t| t.get("dateTime"))
        .and_then(|d| d.as_str())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
}

/// Most frequent value; ties go to the first seen.
fn mode_of<T: Eq + std::hash::Hash + Clone>(items: impl Iterator<Item = T>) -> Option<T> {
    let mut counts: Vec<(T, usize)> = Vec::new();
    for it in items {
        match counts.iter_mut().find(|(v, _)| *v == it) {
            Some((_, c)) => *c += 1,
            None => counts.push((it, 1)),
        }
    }
    let mut best: Option<(T, usize)> = None;
    for (v, c) in counts {
        if best.as_ref().map(|(_, bc)| c > *bc).unwrap_or(true) {
            best = Some((v, c));
        }
    }
    best.map(|(v, _)| v)
}

/// Per-job state: credentials, cached token, rate limiting.
struct Ctx<'a> {
    sync: &'a CalendarSync,
    organizer: Uuid,
    refresh_token_enc: Vec<u8>,
    meet_followup: BTreeSet<Uuid>,
}

/// A Calendar call. Writes carry their own `sendUpdates`: Google e-mails the
/// guests on `all`, nobody on `none` (AF-013 removals).
enum Op<'b> {
    Insert(&'b Value, bool),
    Patch(&'b str, &'b Value, bool, SendUpdates),
    Delete(&'b str),
    Get(&'b str),
    Instances(&'b str, DateTime<Utc>),
    Find(&'b str),
}

enum OpOut {
    Event(Value),
    Unit,
    List(Vec<Value>),
    Maybe(Option<Value>),
}

impl<'a> Ctx<'a> {
    async fn token(&mut self) -> Result<String, SyncError> {
        if let Some((tok, exp)) = self.sync.tokens.lock().expect("token cache").get(&self.organizer) {
            if *exp > Instant::now() + StdDuration::from_secs(60) {
                return Ok(tok.clone());
            }
        }
        let key = self.sync.cfg.token_key.ok_or(SyncError::Crypto)?;
        let refresh = crypto::decrypt_str(&key, self.organizer, &self.refresh_token_enc).map_err(|_| SyncError::Crypto)?;
        let res = oauth::refresh_access_token(&self.sync.http, &self.sync.cfg, &refresh).await?;
        let ttl = res.expires_in.clamp(60, 3600) as u64;
        self.sync.tokens.lock().expect("token cache").insert(
            self.organizer,
            (res.access_token.clone(), Instant::now() + StdDuration::from_secs(ttl)),
        );
        // Google may rotate the refresh token.
        if let Some(new_refresh) = res.refresh_token.as_deref().filter(|t| *t != refresh) {
            if let Ok(blob) = crypto::encrypt_str(&key, self.organizer, new_refresh) {
                sqlx::query("UPDATE google_credentials SET refresh_token_enc = $2 WHERE user_id = $1")
                    .bind(self.organizer)
                    .bind(&blob)
                    .execute(&self.sync.db)
                    .await?;
                self.refresh_token_enc = blob;
            }
        }
        sqlx::query("UPDATE google_credentials SET last_refresh_at = now() WHERE user_id = $1")
            .bind(self.organizer)
            .execute(&self.sync.db)
            .await?;
        Ok(res.access_token)
    }

    fn take_rate(&self) -> Result<(), SyncError> {
        self.sync
            .limiter
            .lock()
            .expect("limiter")
            .try_take(self.organizer, Instant::now())
            .map_err(SyncError::LocalRate)
    }

    async fn exec(&mut self, op: Op<'_>) -> Result<OpOut, SyncError> {
        for attempt in 0..2 {
            self.take_rate()?;
            let token = self.token().await?;
            let client = CalendarClient::new(&self.sync.http, &self.sync.cfg.calendar_api_base, &token);
            let r = match &op {
                Op::Insert(body, conf) => client.insert_event(body, SendUpdates::All, *conf).await.map(OpOut::Event),
                Op::Patch(id, body, conf, su) => client.patch_event(id, body, *su, *conf).await.map(OpOut::Event),
                Op::Delete(id) => client.delete_event(id, SendUpdates::All).await.map(|_| OpOut::Unit),
                Op::Get(id) => client.get_event(id).await.map(OpOut::Event),
                Op::Instances(id, min) => client.list_instances(id, *min).await.map(OpOut::List),
                Op::Find(key) => client.find_by_private_property("afifa_unit", key).await.map(OpOut::Maybe),
            };
            match r {
                Err(e) if e.kind == ApiErrorKind::Unauthorized && attempt == 0 => {
                    self.sync.tokens.lock().expect("token cache").remove(&self.organizer);
                    continue;
                }
                Err(e) => return Err(SyncError::Api(e)),
                Ok(v) => return Ok(v),
            }
        }
        Err(SyncError::Api(ApiError {
            kind: ApiErrorKind::Unauthorized,
            status: Some(401),
            reason: None,
        }))
    }

    async fn insert(&mut self, body: &Value, conference: bool) -> Result<Value, SyncError> {
        match self.exec(Op::Insert(body, conference)).await? {
            OpOut::Event(v) => self.without_conference(v, body).await,
            _ => unreachable!(),
        }
    }

    /// AF-035 (plan 6, step 2): every answer to an insert or a patch is
    /// checked; an event Google gave a Meet conference (`hangoutLink` or
    /// `conferenceData`) gets one clearing patch (`conferenceData: null`,
    /// version 1, no e-mail to the guests), a log line and one more on the
    /// admin card's counter. The answer of the clearing patch is not checked
    /// again: exactly one patch per answer. A patch that is itself the
    /// clearing (AF-030's) is not checked either.
    async fn without_conference(&mut self, event: Value, sent: &Value) -> Result<Value, SyncError> {
        let clearing = sent
            .get("conferenceData")
            .map(Value::is_null)
            .unwrap_or(false);
        if clearing || !super::calendar::has_conference(&event) {
            return Ok(event);
        }
        let Some(id) = event.get("id").and_then(Value::as_str).map(str::to_string) else {
            return Ok(event);
        };
        tracing::warn!(event = %id, organizer = %self.organizer, "Google added a Meet conference to an Afifa event; clearing it");
        let body = serde_json::json!({ "conferenceData": null });
        let cleared = match self
            .exec(Op::Patch(&id, &body, true, SendUpdates::None))
            .await?
        {
            OpOut::Event(v) => v,
            _ => unreachable!(),
        };
        if let Err(e) = crate::app_settings::increment_i64(
            &self.sync.db,
            super::settings::CALENDAR_MEET_CLEARED_KEY,
            1,
        )
        .await
        {
            tracing::warn!(error = %e, "could not count a cleared Meet conference");
        }
        Ok(cleared)
    }

    /// Patch with `sendUpdates=all`: guests hear about the change.
    async fn patch(&mut self, id: &str, body: &Value, conference: bool) -> Result<Value, SyncError> {
        self.patch_with(id, body, conference, SendUpdates::All).await
    }

    async fn patch_with(
        &mut self,
        id: &str,
        body: &Value,
        conference: bool,
        send_updates: SendUpdates,
    ) -> Result<Value, SyncError> {
        match self.exec(Op::Patch(id, body, conference, send_updates)).await? {
            OpOut::Event(v) => self.without_conference(v, body).await,
            _ => unreachable!(),
        }
    }

    /// Delete an event; an event that is already gone counts as deleted.
    async fn delete(&mut self, id: &str) -> Result<(), SyncError> {
        match self.exec(Op::Delete(id)).await {
            Ok(_) => Ok(()),
            Err(SyncError::Api(e)) if e.kind == ApiErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }

    async fn get(&mut self, id: &str) -> Result<Value, SyncError> {
        match self.exec(Op::Get(id)).await? {
            OpOut::Event(v) => Ok(v),
            _ => unreachable!(),
        }
    }

    async fn instances(&mut self, id: &str, min: DateTime<Utc>) -> Result<Vec<Value>, SyncError> {
        match self.exec(Op::Instances(id, min)).await? {
            OpOut::List(v) => Ok(v),
            _ => unreachable!(),
        }
    }

    async fn find(&mut self, key: &str) -> Result<Option<Value>, SyncError> {
        match self.exec(Op::Find(key)).await? {
            OpOut::Maybe(v) => Ok(v),
            _ => unreachable!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_is_capped() {
        let d1 = backoff_delay(1);
        assert!(d1 >= StdDuration::from_secs(2) && d1 < StdDuration::from_secs(3), "{d1:?}");
        let d3 = backoff_delay(3);
        assert!(d3 >= StdDuration::from_secs(8) && d3 < StdDuration::from_secs(9), "{d3:?}");
        for n in 6..12 {
            assert!(backoff_delay(n) <= StdDuration::from_secs(64));
        }
    }

    #[test]
    fn mode_prefers_most_frequent_then_first() {
        assert_eq!(mode_of([60, 45, 60, 45, 45].into_iter()), Some(45));
        assert_eq!(mode_of([30, 60].into_iter()), Some(30));
        assert_eq!(mode_of(std::iter::empty::<i32>()), None);
    }

    fn row(status: &str, group: Option<Uuid>, sched: Option<(i16, i32)>) -> SessionRow {
        SessionRow {
            id: Uuid::new_v4(),
            title: None,
            scheduled_at: Utc::now() + Duration::hours(2),
            duration_minutes: 60,
            status: status.into(),
            recurrence_group_id: group,
            recurrence_rule: None,
            schedule_id: None,
            sched_start: sched.map(|s| s.0),
            sched_duration: sched.map(|s| s.1),
            venue: None,
            meet_url: None,
            place_name: None,
        }
    }

    #[test]
    fn unit_keys() {
        let room = Uuid::new_v4();
        let g = Uuid::new_v4();
        assert_eq!(unit_key(room, &row("scheduled", Some(g), None)), format!("group:{g}"));
        assert_eq!(
            unit_key(room, &row("scheduled", None, Some((1140, 60)))),
            format!("sched:{room}:1140:60")
        );
        let single = row("scheduled", None, None);
        assert_eq!(unit_key(room, &single), format!("session:{}", single.id));
    }

    #[test]
    fn liveness() {
        let now = Utc::now();
        assert!(is_live(&row("scheduled", None, None), now, true));
        assert!(!is_live(&row("scheduled", None, None), now, false));
        assert!(!is_live(&row("cancelled", None, None), now, true));
        let mut past = row("scheduled", None, None);
        past.scheduled_at = now - Duration::hours(3);
        assert!(!is_live(&past, now, true));
    }

    #[test]
    fn instance_map_round_trip() {
        let mut m = BTreeMap::new();
        let id = Uuid::new_v4();
        let at = DateTime::parse_from_rfc3339("2027-01-04T15:00:00Z").unwrap().with_timezone(&Utc);
        m.insert(id, at);
        assert_eq!(parse_instance_map(&instance_map_json(&m)), m);
    }
}
