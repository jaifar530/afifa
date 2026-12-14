// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 phase B2 (plan 5.4, 5.8; build notes 1.4 "Join link", 1.6): the
//! life of a Meet room Afifa made in an أميرة's Google account, around each
//! حلقة held in it.
//!
//! "Closed" is the platform's rest access (`meet_rest_access`, TRUSTED by
//! default: a visitor must knock and only the room's creator can admit her);
//! "open" is OPEN. With `meet_rest_access = none` a room is never closed
//! after a حلقة; fix pass 1 (review 2): "none" still means "make sure it is
//! OPEN", so a room closed while the setting was TRUSTED (or closed by her in
//! Meet) is opened at the start and by the check.
//!
//! - **Start** ([`open_at_start`], called by `session_life::after_start` for
//!   every start path, and by AF-030's switch of a running حلقة to a
//!   Google-made room, fix pass 1 review 1): the room in effect is patched
//!   OPEN (with `none`, only when it is not stored as OPEN). A failure does
//!   not stop the start: the room's `last_error` becomes [`OPEN_PENDING`]
//!   and [`run_open_retries`] (every 30 s) tries again for 5 minutes after
//!   `sessions.started_at`, so a restart keeps the retry. A dead credential
//!   makes the room `unmanaged` (the link keeps working; she opens it in
//!   Meet). Answer `meet_open`: `ok` | `failed` | `unmanaged` | null.
//! - **End** ([`on_session_completed`], the hook of `session_life::on_completed`:
//!   the page, AF-039's automatic end, the stale-completion job): the room is
//!   patched back to the rest access, unless another running حلقة uses it.
//!   `endActiveConference` is never called here. A حلقة ended early on its
//!   page is marked for B3's attendance reader (`meet_attendance_state =
//!   'pending'`, `meet_attendance_next_at = now`).
//! - **Check** ([`run_prechecks`], every 60 s): once per حلقة, within 30
//!   minutes of its start, `spaces.get`. Alive → `checked_at`; found OPEN at
//!   rest → closed; address changed → copied; not found / no permission →
//!   `lost`, a new room made with the owner's credential, its link copied,
//!   an audit row and an in-app notice to the أميرة; dead credential →
//!   `unmanaged`; rate limited / unavailable → next run.
//! - **Automatic start** ([`run_auto_starts`], every 60 s): a scheduled
//!   حلقة in a managed room, inside its join window, is started as if she had
//!   pressed when her own Google account (the owner's `google_sub`, or an
//!   account marked «هذه أنا» for the series) is inside the running meeting.
//!
//! - **A new أميرة** ([`after_teacher_changed`], called by
//!   `meet_space::on_teacher_changed`): a room in her account when she can
//!   have one, and an in-app notice either way.
//! - **A finished مقرر** ([`retire_finished_courses`], every 60 s): its
//!   series' rooms are retired and closed after its last teaching day.
//!
//! Every job does nothing without the Meet API configuration and calls
//! Google only for rooms in the state that needs it, so with the feature
//! shipped off (no config, no rooms) no job makes a single call.

use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::meet::{MeetCredential, MeetError, ACCESS_OPEN, ACCESS_TRUSTED};
use super::meet_space::{self, SpaceRow, Target, SPACE_COLS};
use super::settings;
use crate::api::AppState;

/// `meet_open` of the start answers.
pub const MEET_OPEN_OK: &str = "ok";
pub const MEET_OPEN_FAILED: &str = "failed";
pub const MEET_OPEN_UNMANAGED: &str = "unmanaged";

/// `meet_spaces.last_error` while the open at the start is being retried.
pub const OPEN_PENDING: &str = "open_pending";
/// `meet_spaces.last_error` once the retries gave up (5 minutes).
pub const OPEN_FAILED: &str = "open_failed";

/// Minutes before the start when the check of a room runs.
pub const PRECHECK_WITHIN_MIN: i64 = 30;
/// The open is retried for this long after the start.
pub const OPEN_RETRY_FOR_MIN: i64 = 5;
/// Every this many seconds ([`spawn`]).
pub const OPEN_RETRY_EVERY_SECS: u64 = 30;

/// SQL, on `sessions s` joined to `rooms r`: the Meet room made by Afifa
/// behind the link in effect of the حلقة (its own Google-made link, else the
/// series' when it has none), as `sp (space_id, space_state)`: any state but
/// `retired`, the active one first.
const SPACE_LATERAL: &str = "JOIN LATERAL (SELECT m.id AS space_id, m.state AS space_state FROM meet_spaces m \
     WHERE m.room_id = s.room_id AND m.state <> 'retired' AND ( \
       (NULLIF(btrim(s.meet_link), '') IS NOT NULL AND s.meet_link_source = 'google' AND m.session_id = s.id) \
       OR (NULLIF(btrim(s.meet_link), '') IS NULL AND NULLIF(btrim(r.meet_link), '') IS NOT NULL \
           AND r.meet_link_source = 'google' AND m.session_id IS NULL)) \
     ORDER BY (m.state = 'active') DESC, m.created_at DESC LIMIT 1) sp ON true";

/// What the jobs read of a حلقة held behind a Google-made link.
#[derive(Debug, Clone, sqlx::FromRow)]
struct Facts {
    session_id: Uuid,
    room_id: Uuid,
    room_name: String,
    teacher_id: Uuid,
    scheduled_at: DateTime<Utc>,
    duration_minutes: i32,
    started_at: Option<DateTime<Utc>>,
    timezone: String,
    /// Online and Meet chosen (the حلقة's mode, else the series'); the link
    /// exists by the join. The admin switch is read apart.
    meet_mode: bool,
    space_id: Uuid,
}

impl Facts {
    fn scheduled_end(&self) -> DateTime<Utc> {
        self.scheduled_at + Duration::minutes(i64::from(self.duration_minutes.max(0)))
    }
}

fn facts_select() -> String {
    format!(
        "SELECT s.id AS session_id, s.room_id, r.name AS room_name, r.teacher_id, s.scheduled_at, \
                s.duration_minutes, s.started_at, r.timezone, \
                (r.delivery_mode <> 'in_person' AND COALESCE(s.venue, r.venue) = 'google_meet') AS meet_mode, \
                sp.space_id \
         FROM sessions s JOIN rooms r ON r.id = s.room_id {SPACE_LATERAL}"
    )
}

async fn facts(db: &PgPool, session_id: Uuid) -> Result<Option<Facts>, sqlx::Error> {
    sqlx::query_as(&format!("{} WHERE s.id = $1", facts_select()))
        .bind(session_id)
        .fetch_optional(db)
        .await
}

async fn load_space(db: &PgPool, id: Uuid) -> Result<SpaceRow, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {SPACE_COLS} FROM meet_spaces WHERE id = $1"
    ))
    .bind(id)
    .fetch_one(db)
    .await
}

/// The Meet room made by Afifa behind the link in effect of a حلقة (any
/// state but retired), or `None` (no link, or a pasted one).
pub async fn space_in_effect(
    db: &PgPool,
    session_id: Uuid,
) -> Result<Option<SpaceRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {SPACE_COLS} FROM meet_spaces WHERE id = \
         (SELECT sp.space_id FROM sessions s JOIN rooms r ON r.id = s.room_id {SPACE_LATERAL} WHERE s.id = $1)"
    ))
    .bind(session_id)
    .fetch_optional(db)
    .await
}

/// Plan 5.8 point 2: the link of this حلقة leads to a room Afifa still
/// manages (`active`), so its students wait for the start on Afifa's page.
pub async fn is_managed(db: &PgPool, session_id: Uuid) -> Result<bool, sqlx::Error> {
    Ok(space_in_effect(db, session_id)
        .await?
        .is_some_and(|s| s.state == "active"))
}

/// Another `in_progress` حلقة (not `except`) is held in this room now.
async fn space_in_use(
    db: &PgPool,
    space_id: Uuid,
    except: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(&format!(
        "SELECT EXISTS (SELECT 1 FROM sessions s JOIN rooms r ON r.id = s.room_id {SPACE_LATERAL} \
         WHERE s.status::text = 'in_progress' AND sp.space_id = $1 AND s.id IS DISTINCT FROM $2)"
    ))
    .bind(space_id)
    .bind(except)
    .fetch_one(db)
    .await
}

/// The owner's working credential: `Ok(None)` when she has none with the
/// Meet permission or it is dead.
async fn owner_credential(db: &PgPool, owner: Uuid) -> Result<Option<MeetCredential>, sqlx::Error> {
    Ok(match meet_space::meet_credential(db, owner).await? {
        Some((cred, status)) if status == "active" => Some(cred),
        _ => None,
    })
}

async fn set_state(
    db: &PgPool,
    space_id: Uuid,
    state: &str,
    error: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE meet_spaces SET state = $2, last_error = $3 WHERE id = $1")
        .bind(space_id)
        .bind(state)
        .bind(error)
        .execute(db)
        .await?;
    Ok(())
}

async fn set_error(db: &PgPool, space_id: Uuid, error: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE meet_spaces SET last_error = $2 WHERE id = $1")
        .bind(space_id)
        .bind(error)
        .execute(db)
        .await?;
    Ok(())
}

/// Google's answer to a patch or a read, noted on the row.
async fn note_access(
    db: &PgPool,
    space_id: Uuid,
    access: &str,
    rest_closed: Option<bool>,
    error: Option<&str>,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE meet_spaces SET access_type = $2, rest_closed = COALESCE($3, rest_closed), last_error = $4, \
         checked_at = $5 WHERE id = $1",
    )
    .bind(space_id)
    .bind(access)
    .bind(rest_closed)
    .bind(error)
    .bind(now)
    .execute(db)
    .await?;
    Ok(())
}

/// Her credential is dead: marked so (her status says «أعيدي الربط»), and the
/// room becomes `unmanaged` (treated as a pasted link from now on).
async fn on_dead(state: &AppState, space: &SpaceRow) -> Result<(), sqlx::Error> {
    meet_space::mark_dead(state, space.owner_id).await;
    tracing::info!(space = %space.space_name, "Meet room unmanaged: its owner's Google permission is dead");
    set_state(
        &state.db,
        space.id,
        "unmanaged",
        Some(MeetError::DeadCredential.code()),
    )
    .await
}

/// No working credential at all (none with the Meet permission, or dead).
async fn on_no_credential(state: &AppState, space: &SpaceRow) -> Result<(), sqlx::Error> {
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM google_credentials WHERE user_id = $1")
            .bind(space.owner_id)
            .fetch_optional(&state.db)
            .await?;
    let error = if status.as_deref() == Some("error") {
        MeetError::DeadCredential.code()
    } else {
        "not_connected"
    };
    set_state(&state.db, space.id, "unmanaged", Some(error)).await
}

fn target_of(space: &SpaceRow) -> Target {
    match space.session_id {
        None => Target::Room(space.room_id),
        Some(s) => Target::Session(space.room_id, s),
    }
}

// ───────────────────────── start ─────────────────────────

enum Opened {
    Ok,
    Failed,
    Unmanaged,
}

impl Opened {
    fn key(&self) -> &'static str {
        match self {
            Opened::Ok => MEET_OPEN_OK,
            Opened::Failed => MEET_OPEN_FAILED,
            Opened::Unmanaged => MEET_OPEN_UNMANAGED,
        }
    }
}

/// After a start committed (every start path): the room behind the link in
/// effect is patched OPEN. `None` when the حلقة is not held in a Google-made
/// room (pasted link, the Afifa room, حضوري).
pub async fn open_at_start(
    state: &AppState,
    session_id: Uuid,
    now: DateTime<Utc>,
) -> Option<&'static str> {
    match open_at_start_inner(state, session_id, now).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, %session_id, "Meet open at the start failed (database)");
            None
        }
    }
}

async fn open_at_start_inner(
    state: &AppState,
    session_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<&'static str>, sqlx::Error> {
    let Some(f) = facts(&state.db, session_id).await? else {
        return Ok(None);
    };
    if !f.meet_mode || !crate::join_link::meet_delivery_enabled(&state.db).await? {
        return Ok(None);
    }
    let space = load_space(&state.db, f.space_id).await?;
    if space.state != "active" || !state.config.google.meet_api_ready() {
        return Ok(Some(MEET_OPEN_UNMANAGED));
    }
    let settings = settings::load(&state.db).await?;
    if settings.rest_access().is_none() && space.access_type == ACCESS_OPEN {
        // Never closed after a حلقة and last known OPEN: no call (the check
        // before the حلقة corrects a room she closed in Meet).
        return Ok(Some(MEET_OPEN_OK));
    }
    Ok(Some(
        try_open(state, &f, &space, &settings, now).await?.key(),
    ))
}

async fn try_open(
    state: &AppState,
    f: &Facts,
    space: &SpaceRow,
    settings: &settings::GoogleSettings,
    now: DateTime<Utc>,
) -> Result<Opened, sqlx::Error> {
    let Some(cred) = owner_credential(&state.db, space.owner_id).await? else {
        on_no_credential(state, space).await?;
        return Ok(Opened::Unmanaged);
    };
    match state
        .meet
        .patch_access(&cred, &space.space_name, ACCESS_OPEN)
        .await
    {
        Ok(s) => {
            let access = s.access_type().unwrap_or("UNKNOWN").to_string();
            if access == ACCESS_OPEN {
                note_access(&state.db, space.id, &access, None, None, now).await?;
                Ok(Opened::Ok)
            } else {
                tracing::warn!(space = %space.space_name, %access, "Google did not open the Meet room at the start");
                note_access(&state.db, space.id, &access, None, Some(OPEN_PENDING), now).await?;
                Ok(Opened::Failed)
            }
        }
        Err(MeetError::DeadCredential) => {
            on_dead(state, space).await?;
            Ok(Opened::Unmanaged)
        }
        Err(e @ (MeetError::NotFound | MeetError::NoPermission)) => {
            set_state(&state.db, space.id, "lost", Some(e.code())).await?;
            match replace_lost(state, f, space, true, settings, now).await? {
                true => Ok(Opened::Ok),
                false => Ok(Opened::Failed),
            }
        }
        Err(e) => {
            tracing::warn!(space = %space.space_name, error = %e, "Meet open at the start failed; retrying");
            set_error(&state.db, space.id, Some(OPEN_PENDING)).await?;
            Ok(Opened::Failed)
        }
    }
}

/// The open retry (every 30 s): every room whose open at the start failed,
/// while its حلقة runs and for 5 minutes after `sessions.started_at`; after
/// that the room is marked [`OPEN_FAILED`] and left (she admits students in
/// Meet). A room lost at the start is made again here. Returns the حلقات
/// whose room opened.
pub async fn run_open_retries(state: &AppState, now: DateTime<Utc>) -> Vec<Uuid> {
    match run_open_retries_inner(state, now).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, "Meet open retry pass failed");
            Vec::new()
        }
    }
}

async fn run_open_retries_inner(
    state: &AppState,
    now: DateTime<Utc>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    if !state.config.google.meet_api_ready() {
        return Ok(Vec::new());
    }
    // Rooms still waiting whose حلقة ended, or whose 5 minutes passed.
    let rows: Vec<Facts> = sqlx::query_as(&format!(
        "{} JOIN meet_spaces ms ON ms.id = sp.space_id \
         WHERE s.status::text = 'in_progress' AND ((sp.space_state = 'active' AND ms.last_error = $1) \
               OR sp.space_state = 'lost') \
         ORDER BY s.started_at",
        facts_select()
    ))
    .bind(OPEN_PENDING)
    .fetch_all(&state.db)
    .await?;
    sqlx::query(&format!(
        "UPDATE meet_spaces ms SET last_error = $2 WHERE ms.last_error = $1 AND NOT EXISTS ( \
           SELECT 1 FROM sessions s JOIN rooms r ON r.id = s.room_id {SPACE_LATERAL} \
           WHERE sp.space_id = ms.id AND s.status::text = 'in_progress' AND s.started_at > $3)"
    ))
    .bind(OPEN_PENDING)
    .bind(OPEN_FAILED)
    .bind(now - Duration::minutes(OPEN_RETRY_FOR_MIN))
    .execute(&state.db)
    .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let delivery = crate::join_link::meet_delivery_enabled(&state.db).await?;
    let settings = settings::load(&state.db).await?;
    let mut opened = Vec::new();
    let mut seen = HashSet::new();
    for f in rows {
        let in_time = f
            .started_at
            .is_some_and(|t| now <= t + Duration::minutes(OPEN_RETRY_FOR_MIN));
        if !in_time || !f.meet_mode || !delivery || !seen.insert(f.space_id) {
            continue;
        }
        let space = load_space(&state.db, f.space_id).await?;
        // Fix pass 1 (review 2): with `none` too, a room counts as opened
        // only once Google answered OPEN.
        let ok = if space.state == "lost" {
            replace_lost(state, &f, &space, true, &settings, now).await?
        } else {
            matches!(
                try_open(state, &f, &space, &settings, now).await?,
                Opened::Ok
            )
        };
        if ok {
            tracing::info!(session_id = %f.session_id, "Meet room opened on a retry");
            opened.push(f.session_id);
        }
    }
    Ok(opened)
}

// ───────────────────────── end ─────────────────────────

/// AF-039's end hook: a حلقة was completed (on its page, by a later start of
/// its أميرة, or by the stale-completion job). Its Google-made room goes back
/// to the rest access unless another running حلقة uses it; `endActiveConference`
/// is not called (Google does not say it removes everyone). Ended early on
/// its page: B3's attendance reader is told to read at once.
pub async fn on_session_completed(
    state: &AppState,
    session_id: Uuid,
    kind: crate::session_life::EndKind,
    now: DateTime<Utc>,
) {
    if let Err(e) = on_session_completed_inner(state, session_id, kind, now).await {
        tracing::warn!(error = %e, %session_id, "Meet close at the end failed (database)");
    }
}

async fn on_session_completed_inner(
    state: &AppState,
    session_id: Uuid,
    kind: crate::session_life::EndKind,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let Some(f) = facts(&state.db, session_id).await? else {
        return Ok(());
    };
    let space = load_space(&state.db, f.space_id).await?;
    if space.state != "active" {
        return Ok(());
    }
    let delivery = crate::join_link::meet_delivery_enabled(&state.db).await?;
    let meet = f.meet_mode && delivery;
    let settings = settings::load(&state.db).await?;
    // Coordination with B3 (build notes 1.6): only these two columns.
    if meet
        && settings.meet_attendance_enabled
        && kind == crate::session_life::EndKind::Page
        && now < f.scheduled_end()
    {
        sqlx::query(
            "UPDATE sessions SET meet_attendance_state = 'pending', meet_attendance_next_at = $2 \
             WHERE id = $1 AND meet_attendance_state IS NULL",
        )
        .bind(session_id)
        .bind(now)
        .execute(&state.db)
        .await?;
    }
    let Some(rest) = settings.rest_access() else {
        return Ok(());
    };
    if !state.config.google.meet_api_ready() {
        return Ok(());
    }
    // A room is closed after a حلقة held in it, or when it was left open.
    if !meet && space.access_type == rest {
        return Ok(());
    }
    if space_in_use(&state.db, space.id, Some(session_id)).await? {
        tracing::info!(space = %space.space_name, "Meet room left open at an end: another حلقة runs in it");
        return Ok(());
    }
    let Some(cred) = owner_credential(&state.db, space.owner_id).await? else {
        on_no_credential(state, &space).await?;
        return Ok(());
    };
    match state
        .meet
        .patch_access(&cred, &space.space_name, rest)
        .await
    {
        Ok(s) => {
            let access = s.access_type().unwrap_or(rest).to_string();
            let closed = access == rest;
            note_access(&state.db, space.id, &access, Some(closed), None, now).await?;
        }
        Err(MeetError::DeadCredential) => on_dead(state, &space).await?,
        Err(e @ (MeetError::NotFound | MeetError::NoPermission)) => {
            // Gone: the check before the next حلقة makes a new one.
            set_state(&state.db, space.id, "lost", Some(e.code())).await?;
        }
        Err(e) => {
            // Left open for now; the check before the next حلقة finds it
            // open at rest and closes it.
            tracing::warn!(space = %space.space_name, error = %e, "Meet close at the end failed");
            set_error(&state.db, space.id, Some(e.code())).await?;
        }
    }
    Ok(())
}

// ───────────────────────── check before a حلقة ─────────────────────────

/// The check before each حلقة (every 60 s): see the module. Returns the
/// rooms (space names) it touched at Google.
pub async fn run_prechecks(state: &AppState, now: DateTime<Utc>) -> Vec<String> {
    match run_prechecks_inner(state, now).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, "Meet room check pass failed");
            Vec::new()
        }
    }
}

async fn run_prechecks_inner(
    state: &AppState,
    now: DateTime<Utc>,
) -> Result<Vec<String>, sqlx::Error> {
    if !state.config.google.meet_api_ready() {
        return Ok(Vec::new());
    }
    let rows: Vec<Facts> = sqlx::query_as(&format!(
        "{} WHERE s.status::text = 'scheduled' AND r.is_active AND sp.space_state IN ('active', 'lost') \
           AND s.scheduled_at - make_interval(mins => $2) <= $1 \
           AND s.scheduled_at + make_interval(mins => GREATEST(s.duration_minutes, 0) + $3) >= $1 \
         ORDER BY s.scheduled_at",
        facts_select()
    ))
    .bind(now)
    .bind(PRECHECK_WITHIN_MIN as i32)
    .bind(crate::google::handlers::JOIN_CLOSES_AFTER_END_MIN as i32)
    .fetch_all(&state.db)
    .await?;
    if rows.is_empty() || !crate::join_link::meet_delivery_enabled(&state.db).await? {
        return Ok(Vec::new());
    }
    let settings = settings::load(&state.db).await?;
    let mut touched = Vec::new();
    let mut seen = HashSet::new();
    for f in rows {
        if !f.meet_mode || !seen.insert(f.space_id) {
            continue;
        }
        let space = load_space(&state.db, f.space_id).await?;
        if space.state == "lost" {
            if replace_lost(state, &f, &space, false, &settings, now).await? {
                touched.push(space.space_name.clone());
            }
            continue;
        }
        let due = f.scheduled_at - Duration::minutes(PRECHECK_WITHIN_MIN);
        if space.checked_at.is_some_and(|t| t >= due) {
            continue;
        }
        touched.push(space.space_name.clone());
        check_one(state, &f, &space, &settings, now).await?;
    }
    Ok(touched)
}

async fn check_one(
    state: &AppState,
    f: &Facts,
    space: &SpaceRow,
    settings: &settings::GoogleSettings,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let Some(cred) = owner_credential(&state.db, space.owner_id).await? else {
        on_no_credential(state, space).await?;
        return Ok(());
    };
    match state.meet.get_space(&cred, &space.space_name).await {
        Ok(g) => {
            if let Some(new) = g
                .meeting_uri
                .as_deref()
                .and_then(|u| crate::join_link::meet_link::normalize(u).ok())
                .filter(|u| *u != space.meeting_uri)
            {
                copy_address(&state.db, space, &new).await?;
                tracing::info!(space = %space.space_name, "Meet room address changed at Google; copied");
            }
            let mut access = g.access_type().unwrap_or("UNKNOWN").to_string();
            let mut rest_closed = None;
            let mut error = None;
            if settings.rest_access().is_none() && access != ACCESS_OPEN {
                // Fix pass 1 (review 2): rooms are never closed, so one found
                // closed (made while the setting was TRUSTED, or closed by
                // her in Meet) is opened.
                rest_closed = Some(false);
                match state
                    .meet
                    .patch_access(&cred, &space.space_name, ACCESS_OPEN)
                    .await
                {
                    Ok(s) => access = s.access_type().unwrap_or("UNKNOWN").to_string(),
                    Err(MeetError::DeadCredential) => return on_dead(state, space).await,
                    Err(e) => {
                        tracing::warn!(space = %space.space_name, error = %e, "could not open a Meet room found closed");
                        error = Some(e.code());
                    }
                }
            }
            if let Some(rest) = settings.rest_access() {
                if access == ACCESS_OPEN && !space_in_use(&state.db, space.id, None).await? {
                    // Found open at rest (she changed it in Meet): closed.
                    match state
                        .meet
                        .patch_access(&cred, &space.space_name, rest)
                        .await
                    {
                        Ok(s) => {
                            access = s.access_type().unwrap_or(rest).to_string();
                            rest_closed = Some(access == rest);
                        }
                        Err(MeetError::DeadCredential) => return on_dead(state, space).await,
                        Err(e) => {
                            tracing::warn!(space = %space.space_name, error = %e, "could not close a Meet room found open");
                            rest_closed = Some(false);
                            error = Some(e.code());
                        }
                    }
                } else if access == rest {
                    rest_closed = Some(true);
                }
            }
            note_access(&state.db, space.id, &access, rest_closed, error, now).await
        }
        Err(MeetError::DeadCredential) => on_dead(state, space).await,
        Err(e @ (MeetError::NotFound | MeetError::NoPermission)) => {
            tracing::warn!(space = %space.space_name, error = %e, "Meet room lost at Google; making a new one");
            set_state(&state.db, space.id, "lost", Some(e.code())).await?;
            let lost = SpaceRow {
                state: "lost".into(),
                last_error: Some(e.code().into()),
                ..space.clone()
            };
            replace_lost(state, f, &lost, false, settings, now).await?;
            Ok(())
        }
        Err(e) => {
            tracing::info!(space = %space.space_name, error = %e, "Meet room check deferred to the next run");
            set_error(&state.db, space.id, Some(e.code())).await
        }
    }
}

/// Google gives the room another address: the row and the link it feeds.
async fn copy_address(db: &PgPool, space: &SpaceRow, new: &str) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE meet_spaces SET meeting_uri = $2 WHERE id = $1")
        .bind(space.id)
        .bind(new)
        .execute(&mut *tx)
        .await?;
    match space.session_id {
        None => {
            sqlx::query(
                "UPDATE rooms SET meet_link = $2, meet_link_set_at = now() WHERE id = $1 AND meet_link_source = 'google'",
            )
            .bind(space.room_id)
            .bind(new)
            .execute(&mut *tx)
            .await?;
        }
        Some(s) => {
            sqlx::query(
                "UPDATE sessions SET meet_link = $2 WHERE id = $1 AND meet_link_source = 'google'",
            )
            .bind(s)
            .bind(new)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await
}

/// What [`make_as_system`] did.
enum Made {
    /// A new room was made (its permanent name).
    New(String),
    /// Someone made one meanwhile (a press of «رابط جديد»): nothing to do.
    Existing,
    /// Not now (no working credential, Google refused or was slow).
    Not,
}

/// Makes a room for `target` in `owner`'s account as the server (audit
/// `venue_changed` with `reason`, by `system`): the same lock as a press of
/// «رابط جديد» ([`meet_space::TargetLock`], no transaction held while Google
/// is asked: fix pass 1, review 5), created OPEN, written at once (its link
/// on the series or the حلقة), then closed unless a حلقة runs in it
/// (`running`).
#[allow(clippy::too_many_arguments)]
async fn make_as_system(
    state: &AppState,
    target: Target,
    owner: Uuid,
    room_name: &str,
    running: bool,
    reason: &'static str,
    settings: &settings::GoogleSettings,
    now: DateTime<Utc>,
) -> Result<Made, sqlx::Error> {
    let Some(cred) = owner_credential(&state.db, owner).await? else {
        return Ok(Made::Not);
    };
    // The same lock as a press of «رابط جديد»: one new room, never two.
    let lock = meet_space::TargetLock::acquire(&state.db, target).await?;
    let made = make_locked(
        state, target, owner, room_name, running, reason, settings, &cred, now,
    )
    .await;
    lock.release().await;
    made
}

#[allow(clippy::too_many_arguments)]
async fn make_locked(
    state: &AppState,
    target: Target,
    owner: Uuid,
    room_name: &str,
    running: bool,
    reason: &'static str,
    settings: &settings::GoogleSettings,
    cred: &MeetCredential,
    now: DateTime<Utc>,
) -> Result<Made, sqlx::Error> {
    if meet_space::active_space(&state.db, target).await?.is_some() {
        return Ok(Made::Existing);
    }
    let made = match state.meet.create_space(cred, ACCESS_OPEN).await {
        Ok(s) => s,
        Err(MeetError::DeadCredential) => {
            meet_space::mark_dead(state, owner).await;
            return Ok(Made::Not);
        }
        Err(e) => {
            tracing::warn!(error = %e, reason, "could not make a Meet room now; next run");
            return Ok(Made::Not);
        }
    };
    let Some(link) = made
        .meeting_uri
        .as_deref()
        .and_then(|u| crate::join_link::meet_link::normalize(u).ok())
    else {
        let _ = state
            .meet
            .patch_access(cred, &made.name, ACCESS_TRUSTED)
            .await;
        tracing::warn!(space = %made.name, "Google answered a room without a usable address; closed and dropped");
        return Ok(Made::Not);
    };
    let access = made.access_type().unwrap_or("UNKNOWN").to_string();
    meet_space::write_new_space(
        state,
        meet_space::NewSpaceBy {
            who: crate::audit::Who::System,
            set_by: None,
            ip: None,
            reason: Some(reason),
        },
        target,
        room_name,
        owner,
        &made,
        &link,
        &access,
    )
    .await?;
    let mut access = access;
    let mut rest_closed = true;
    let mut error: Option<&str> = None;
    if !running {
        match settings.rest_access() {
            None => rest_closed = false,
            Some(rest) => match state.meet.patch_access(cred, &made.name, rest).await {
                Ok(s) => {
                    access = s.access_type().unwrap_or(rest).to_string();
                    rest_closed = access == rest;
                }
                Err(e) => {
                    rest_closed = false;
                    error = Some(e.code());
                }
            },
        }
    }
    sqlx::query(
        "UPDATE meet_spaces SET access_type = $2, rest_closed = $3, last_error = $4, checked_at = $5 WHERE space_name = $1",
    )
    .bind(&made.name)
    .bind(&access)
    .bind(rest_closed)
    .bind(error)
    .bind(now)
    .execute(&state.db)
    .await?;
    Ok(Made::New(made.name))
}

/// A room Google no longer has (or no longer lets Afifa touch): a new one in
/// the owner's account ([`make_as_system`], `reason: "lost"`) and an in-app
/// notice to the series' أميرة. `false` when it could not be made now (the
/// next run tries again).
async fn replace_lost(
    state: &AppState,
    f: &Facts,
    lost: &SpaceRow,
    running: bool,
    settings: &settings::GoogleSettings,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let target = target_of(lost);
    let made = make_as_system(
        state,
        target,
        lost.owner_id,
        &f.room_name,
        running,
        "lost",
        settings,
        now,
    )
    .await?;
    let name = match made {
        Made::New(name) => name,
        Made::Existing => return Ok(true),
        Made::Not => return Ok(false),
    };
    let reason = lost
        .last_error
        .clone()
        .unwrap_or_else(|| "not_found".into());
    let mut conn = state.db.acquire().await?;
    crate::in_app::notify(
        &mut conn,
        f.teacher_id,
        crate::in_app::KIND_MEET_SPACE_REPLACED,
        json!({
            "room_id": f.room_id,
            "room_name": f.room_name,
            "session_id": f.session_id,
            "scheduled_at": f.scheduled_at,
            "timezone": f.timezone,
            "scope": target.scope(),
            "reason": reason,
            "made": true,
        }),
        Some(&format!("meet_space_replaced:{name}")),
        now,
    )
    .await?;
    tracing::info!(old = %lost.space_name, new = %name, "lost Meet room replaced");
    Ok(true)
}

/// Fix pass 1 (review 7, plan 5.4 "until she reconnects"): after a
/// successful connect with the Meet permission, each `unmanaged` room of
/// hers is asked of Google with the new credential. When Google answers (so
/// the room is in the account she connected), the room is managed again
/// (`active`) and closed to the rest access, unless a حلقة runs in it. A
/// room whose target has another active room, or whose link is no longer
/// the target's, stays as it is. Returns how many came back.
pub async fn after_connect(state: &AppState, owner: Uuid, now: DateTime<Utc>) -> usize {
    match after_connect_inner(state, owner, now).await {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!(error = %e, "Meet rooms after a connect: database error");
            0
        }
    }
}

async fn after_connect_inner(
    state: &AppState,
    owner: Uuid,
    now: DateTime<Utc>,
) -> Result<usize, sqlx::Error> {
    if !state.config.google.meet_api_ready() {
        return Ok(0);
    }
    // Her unmanaged rooms whose link is still the one of their target and
    // whose target has no active room.
    let rooms: Vec<SpaceRow> = sqlx::query_as(&format!(
        "SELECT {cols} FROM meet_spaces m WHERE m.owner_id = $1 AND m.state = 'unmanaged' \
           AND NOT EXISTS (SELECT 1 FROM meet_spaces a WHERE a.room_id = m.room_id \
             AND a.session_id IS NOT DISTINCT FROM m.session_id AND a.state = 'active') \
           AND CASE WHEN m.session_id IS NULL \
             THEN EXISTS (SELECT 1 FROM rooms r WHERE r.id = m.room_id AND r.meet_link_source = 'google' \
                    AND r.meet_link = m.meeting_uri) \
             ELSE EXISTS (SELECT 1 FROM sessions s WHERE s.id = m.session_id AND s.meet_link_source = 'google' \
                    AND s.meet_link = m.meeting_uri) END \
         ORDER BY m.created_at",
        cols = SPACE_COLS
            .split(", ")
            .map(|c| format!("m.{}", c.trim()))
            .collect::<Vec<_>>()
            .join(", "),
    ))
    .bind(owner)
    .fetch_all(&state.db)
    .await?;
    if rooms.is_empty() {
        return Ok(0);
    }
    let Some(cred) = owner_credential(&state.db, owner).await? else {
        return Ok(0);
    };
    let settings = settings::load(&state.db).await?;
    let mut back = 0;
    for space in rooms {
        let g = match state.meet.get_space(&cred, &space.space_name).await {
            Ok(g) => g,
            Err(MeetError::DeadCredential) => {
                meet_space::mark_dead(state, owner).await;
                break;
            }
            Err(e) => {
                tracing::info!(space = %space.space_name, error = %e, "unmanaged Meet room not taken back");
                continue;
            }
        };
        set_state(&state.db, space.id, "active", None).await?;
        back += 1;
        tracing::info!(space = %space.space_name, "Meet room managed again after she reconnected");
        let mut access = g.access_type().unwrap_or("UNKNOWN").to_string();
        let mut rest_closed = Some(false);
        let mut error = None;
        if !space_in_use(&state.db, space.id, None).await? {
            // Closed (or, with `none`, made sure it is OPEN) as at rest.
            let wanted = settings.rest_access().unwrap_or(ACCESS_OPEN);
            if access == wanted {
                rest_closed = Some(settings.rest_access().is_some());
            } else {
                match state
                    .meet
                    .patch_access(&cred, &space.space_name, wanted)
                    .await
                {
                    Ok(s) => {
                        access = s.access_type().unwrap_or(wanted).to_string();
                        rest_closed = Some(settings.rest_access().is_some() && access == wanted);
                    }
                    Err(e) => {
                        tracing::warn!(space = %space.space_name, error = %e, "could not close a Meet room taken back");
                        error = Some(e.code());
                    }
                }
            }
        }
        note_access(&state.db, space.id, &access, rest_closed, error, now).await?;
    }
    Ok(back)
}

/// Plan 5.4, «تغيّرت أميرة السلسلة» (after [`meet_space::on_teacher_changed`]
/// retired the old أميرة's rooms and cleared their links): when the new
/// أميرة could have a room made for her ([`meet_space::create_offered`]),
/// one is made in her account for the series; otherwise the series is "Meet
/// without a link" (AF-030 holds it in the Afifa room). Either way she is
/// told in the app (`meet_space_replaced`, `reason: "teacher_changed"`,
/// `made`). Returns whether a room was made.
pub async fn after_teacher_changed(
    state: &AppState,
    room_id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let row: Option<(Uuid, String, String)> =
        sqlx::query_as("SELECT teacher_id, name, timezone FROM rooms WHERE id = $1")
            .bind(room_id)
            .fetch_optional(&state.db)
            .await?;
    let Some((teacher, room_name, timezone)) = row else {
        return Ok(false);
    };
    let made = if meet_space::create_offered(state, teacher).await? {
        let settings = settings::load(&state.db).await?;
        let running = meet_space::running_on(&state.db, Target::Room(room_id)).await?;
        matches!(
            make_as_system(
                state,
                Target::Room(room_id),
                teacher,
                &room_name,
                running,
                "teacher_changed",
                &settings,
                now,
            )
            .await?,
            Made::New(_) | Made::Existing
        )
    } else {
        false
    };
    let mut conn = state.db.acquire().await?;
    crate::in_app::notify(
        &mut conn,
        teacher,
        crate::in_app::KIND_MEET_SPACE_REPLACED,
        json!({
            "room_id": room_id,
            "room_name": room_name,
            "session_id": null,
            "scheduled_at": null,
            "timezone": timezone,
            "scope": "room",
            "reason": "teacher_changed",
            "made": made,
        }),
        Some(&format!(
            "meet_teacher_changed:{room_id}:{}",
            now.timestamp()
        )),
        now,
    )
    .await?;
    Ok(made)
}

/// Plan 5.4 «ينتهي المقرر»: the rooms of the series of a مقرر whose teaching
/// has ended (midnight after `teaching_ends_on` in its zone) are retired and
/// closed, unless a حلقة of the series still runs. Returns how many rooms
/// were retired. (Archiving, purging and deleting retire at once: B1.)
pub async fn retire_finished_courses(state: &AppState, now: DateTime<Utc>) -> usize {
    match retire_finished_inner(state, now).await {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!(error = %e, "retiring the rooms of finished courses failed");
            0
        }
    }
}

async fn retire_finished_inner(state: &AppState, now: DateTime<Utc>) -> Result<usize, sqlx::Error> {
    if !state.config.google.meet_api_ready() {
        return Ok(0);
    }
    let rooms: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT m.room_id FROM meet_spaces m JOIN rooms r ON r.id = m.room_id \
         JOIN courses c ON c.id = r.course_id \
         WHERE m.state <> 'retired' \
           AND ((c.teaching_ends_on + 1)::timestamp AT TIME ZONE c.timezone) <= $1 \
           AND NOT EXISTS (SELECT 1 FROM sessions s WHERE s.room_id = m.room_id AND s.status::text = 'in_progress')",
    )
    .bind(now)
    .fetch_all(&state.db)
    .await?;
    let mut count = 0;
    for room in rooms {
        let mut tx = state.db.begin().await?;
        let retired = meet_space::retire_room(&mut tx, room).await?;
        tx.commit().await?;
        count += retired.len();
        meet_space::close_all(state, &retired).await;
        tracing::info!(room_id = %room, "Meet rooms of a finished course retired");
    }
    Ok(count)
}

// ───────────────────────── automatic start ─────────────────────────

/// The automatic start (every 60 s, plan 5.4): see the module. Returns the
/// حلقات it started.
pub async fn run_auto_starts(state: &AppState, now: DateTime<Utc>) -> Vec<Uuid> {
    match run_auto_starts_inner(state, now).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, "automatic start pass failed");
            Vec::new()
        }
    }
}

async fn run_auto_starts_inner(
    state: &AppState,
    now: DateTime<Utc>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    if !state.config.google.meet_api_ready() {
        return Ok(Vec::new());
    }
    let rows: Vec<Facts> = sqlx::query_as(&format!(
        "{} WHERE s.status::text = 'scheduled' AND r.is_active AND sp.space_state = 'active' \
           AND s.scheduled_at - make_interval(mins => $2) <= $1 \
           AND s.scheduled_at + make_interval(mins => GREATEST(s.duration_minutes, 0) + $3) >= $1 \
         ORDER BY abs(extract(epoch FROM s.scheduled_at - $1)), s.scheduled_at",
        facts_select()
    ))
    .bind(now)
    .bind(crate::google::handlers::JOIN_OPENS_BEFORE_MIN as i32)
    .bind(crate::google::handlers::JOIN_CLOSES_AFTER_END_MIN as i32)
    .fetch_all(&state.db)
    .await?;
    if rows.is_empty() || !crate::join_link::meet_delivery_enabled(&state.db).await? {
        return Ok(Vec::new());
    }
    let mut started = Vec::new();
    let mut seen = HashSet::new();
    for f in rows {
        // One حلقة per room: the nearest start (the one the join link means).
        if !f.meet_mode || !seen.insert(f.space_id) {
            continue;
        }
        let space = load_space(&state.db, f.space_id).await?;
        let Some(matched_by) = teacher_inside(state, &f, &space).await? else {
            continue;
        };
        let details = json!({
            "reason": "teacher_in_meet",
            "teacher_id": f.teacher_id,
            "matched_by": matched_by,
        });
        if let Some(meet_open) = crate::session_life::start_automatically(
            state,
            f.session_id,
            f.teacher_id,
            details,
            now,
        )
        .await?
        {
            tracing::info!(session_id = %f.session_id, ?meet_open, "حلقة started automatically: her account is in the Meet room");
            started.push(f.session_id);
        }
    }
    Ok(started)
}

/// Is the أميرة inside the room's running meeting? `owner` (the account
/// that owns the room) or `identity` (an account marked «هذه أنا» for the
/// series), or `None`.
async fn teacher_inside(
    state: &AppState,
    f: &Facts,
    space: &SpaceRow,
) -> Result<Option<&'static str>, sqlx::Error> {
    let Some(cred) = owner_credential(&state.db, space.owner_id).await? else {
        return Ok(None);
    };
    let g = match state.meet.get_space(&cred, &space.space_name).await {
        Ok(g) => g,
        Err(MeetError::DeadCredential) => {
            on_dead(state, space).await?;
            return Ok(None);
        }
        Err(e @ (MeetError::NotFound | MeetError::NoPermission)) => {
            // The check makes a new room on its next run.
            set_state(&state.db, space.id, "lost", Some(e.code())).await?;
            return Ok(None);
        }
        Err(_) => return Ok(None),
    };
    let Some(record) = g.running_conference() else {
        return Ok(None);
    };
    let people = match state.meet.list_participants(&cred, record).await {
        Ok(p) => p,
        Err(MeetError::DeadCredential) => {
            on_dead(state, space).await?;
            return Ok(None);
        }
        Err(_) => return Ok(None),
    };
    // Google's "still inside": no `latestEndTime`.
    let inside: HashSet<String> = people
        .iter()
        .filter(|p| p.latest_end_time.is_none())
        .filter_map(|p| p.google_user_id().map(str::to_string))
        .collect();
    if inside.is_empty() {
        return Ok(None);
    }
    let owner_sub: Option<String> = sqlx::query_scalar(
        "SELECT NULLIF(btrim(google_sub), '') FROM google_credentials WHERE user_id = $1",
    )
    .bind(space.owner_id)
    .fetch_optional(&state.db)
    .await?
    .flatten();
    if owner_sub.is_some_and(|s| inside.contains(&s)) {
        return Ok(Some("owner"));
    }
    let mine: Vec<String> = sqlx::query_scalar(
        "SELECT google_user_id FROM meet_identities WHERE room_id = $1 AND user_id = $2 AND known_as = 'teacher'",
    )
    .bind(f.room_id)
    .bind(f.teacher_id)
    .fetch_all(&state.db)
    .await?;
    Ok(mine
        .iter()
        .any(|id| inside.contains(id))
        .then_some("identity"))
}

/// The three loops of this module (with the Meet API configured): the open
/// retry every 30 s, the check and the automatic start every 60 s.
pub fn spawn(state: AppState) {
    if !state.config.google.meet_api_ready() {
        return;
    }
    let st = state.clone();
    tokio::spawn(async move {
        let mut interval =
            tokio::time::interval(std::time::Duration::from_secs(OPEN_RETRY_EVERY_SECS));
        loop {
            interval.tick().await;
            run_open_retries(&st, Utc::now()).await;
        }
    });
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            interval.tick().await;
            let now = Utc::now();
            run_prechecks(&state, now).await;
            run_auto_starts(&state, now).await;
            retire_finished_courses(&state, now).await;
        }
    });
}
