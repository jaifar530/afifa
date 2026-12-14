// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 (plan 5.2-5.4, build notes 1.4 "Meet rooms made by Afifa"): the
//! Meet rooms Afifa makes in the أميرة's Google account, one per سلسلة (or
//! one for a single حلقة), and their retirement.
//!
//! - `POST /api/rooms/{id}/meet-space` and `POST /api/sessions/{id}/meet-space`
//!   (`{}`): make the room when there is none, replace it when one is active
//!   («رابط جديد»). Always in the account of the series' أميرة, whoever
//!   calls. The address goes into AF-030's `meet_link` columns with
//!   `meet_link_source = 'google'`, so the join link, the mode rule and every
//!   "no raw link" rule of AF-030 apply unchanged.
//! - A pasted link over a Google-made one, archiving or deleting the series
//!   (or archiving its مقرر), and a new أميرة on the series retire the room
//!   (closed best effort with the owner's permission). A disconnect makes her
//!   rooms `unmanaged` (no call to Google).
//!
//! The Google calls are made inside the request (the أميرة waits for the
//! link), behind AF-009's per-user limiter ([`super::meet`]). A room is never
//! left open and untracked: its row is written as soon as Google answers the
//! create call, before it is read back and closed.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use super::config::MEET_SCOPE;
use super::meet::{MeetCredential, MeetError, Space, ACCESS_OPEN, ACCESS_TRUSTED};
use super::oauth;
use super::settings;
use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::AppState;
use crate::authz::{self, Permission};

type ApiResult<T> = Result<T, (StatusCode, Json<Value>)>;

fn err(status: StatusCode, code: &str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "error": code, "code": code })))
}

fn server_error<E: std::fmt::Display>(e: E) -> (StatusCode, Json<Value>) {
    tracing::error!(error = %e, "meet space handler failed");
    err(StatusCode::INTERNAL_SERVER_ERROR, "server_error")
}

fn refused(refused: authz::Refused) -> (StatusCode, Json<Value>) {
    match refused {
        authz::Refused::Disabled => (StatusCode::FORBIDDEN, Json(authz::refusal::disabled_body())),
        authz::Refused::Status(StatusCode::NOT_FOUND) => err(StatusCode::NOT_FOUND, "not_found"),
        authz::Refused::Status(StatusCode::INTERNAL_SERVER_ERROR) => {
            err(StatusCode::INTERNAL_SERVER_ERROR, "server_error")
        }
        authz::Refused::Status(_) => err(StatusCode::FORBIDDEN, "forbidden"),
    }
}

/// `meet_link_source` values.
pub const SOURCE_PASTED: &str = "pasted";
pub const SOURCE_GOOGLE: &str = "google";

/// The notices of the create answer.
pub const NOTICE_NOT_OPEN: &str = "not_open";
pub const NOTICE_NOT_CLOSED: &str = "not_closed";

/// A `meet_spaces` row.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SpaceRow {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub room_id: Uuid,
    pub session_id: Option<Uuid>,
    pub space_name: String,
    pub meeting_uri: String,
    pub access_type: String,
    pub state: String,
    pub created_at: DateTime<Utc>,
    pub checked_at: Option<DateTime<Utc>>,
    pub retired_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub rest_closed: bool,
}

pub(crate) const SPACE_COLS: &str =
    "id, owner_id, room_id, session_id, space_name, meeting_uri, access_type, state, \
     created_at, checked_at, retired_at, last_error, rest_closed";

/// The room in the create answer (staff only).
#[derive(Debug, Serialize)]
pub struct SpaceBrief {
    pub state: String,
    pub access_type: String,
    pub rest_closed: bool,
    pub created_at: DateTime<Utc>,
    pub checked_at: Option<DateTime<Utc>>,
}

/// The room in the venue answers (staff only).
#[derive(Debug, Serialize)]
pub struct SpaceView {
    pub state: String,
    pub access_type: String,
    pub rest_closed: bool,
    pub created_at: DateTime<Utc>,
    pub checked_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

impl From<&SpaceRow> for SpaceView {
    fn from(r: &SpaceRow) -> Self {
        SpaceView {
            state: r.state.clone(),
            access_type: r.access_type.clone(),
            rest_closed: r.rest_closed,
            created_at: r.created_at,
            checked_at: r.checked_at,
            last_error: r.last_error.clone(),
        }
    }
}

/// `POST …/meet-space` answer (contract 1.4).
#[derive(Debug, Serialize)]
pub struct MeetSpaceAnswer {
    pub meet_link_source: &'static str,
    pub has_meet_link: bool,
    /// Only staff of the room can call this, so the address is in it.
    pub meet_link: String,
    pub space: SpaceBrief,
    /// `not_open` | `not_closed` | null.
    pub notice: Option<&'static str>,
}

/// Which link a room is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The سلسلة's link (`rooms.meet_link`).
    Room(Uuid),
    /// One حلقة's own link (`sessions.meet_link`): `(room, session)`.
    Session(Uuid, Uuid),
}

impl Target {
    pub(crate) fn room_id(self) -> Uuid {
        match self {
            Target::Room(r) | Target::Session(r, _) => r,
        }
    }

    pub(crate) fn session_id(self) -> Option<Uuid> {
        match self {
            Target::Room(_) => None,
            Target::Session(_, s) => Some(s),
        }
    }

    pub(crate) fn lock_key(self) -> String {
        match self {
            Target::Room(r) => format!("meet_space:room:{r}"),
            Target::Session(_, s) => format!("meet_space:session:{s}"),
        }
    }

    pub(crate) fn scope(self) -> &'static str {
        match self {
            Target::Room(_) => "room",
            Target::Session(..) => "session",
        }
    }
}

/// One maker of a target's room at a time (a press of «رابط جديد», or the
/// server replacing a lost room), without a transaction held open while
/// Google is asked (AF-035 fix pass 1, review 5): a session-level advisory
/// lock on a connection taken from the pool for the purpose, released by
/// [`TargetLock::release`]. If the holder is dropped without it (an error
/// path, a cancelled request), the lock is released in the background, and
/// when that fails the connection is closed (the server then drops every
/// lock of that session), so a pooled connection never keeps it.
pub(crate) struct TargetLock {
    conn: Option<sqlx::pool::PoolConnection<sqlx::Postgres>>,
    key: String,
}

impl TargetLock {
    /// Waits for the target's lock (a second press waits here).
    pub(crate) async fn acquire(
        db: &sqlx::PgPool,
        target: Target,
    ) -> Result<TargetLock, sqlx::Error> {
        let key = target.lock_key();
        let mut conn = db.acquire().await?;
        sqlx::query("SELECT pg_advisory_lock(hashtext($1))")
            .bind(&key)
            .execute(&mut *conn)
            .await?;
        Ok(TargetLock {
            conn: Some(conn),
            key,
        })
    }

    /// Releases the lock and gives the connection back to the pool.
    pub(crate) async fn release(mut self) {
        if let Some(conn) = self.conn.take() {
            unlock(conn, self.key.clone()).await;
        }
    }
}

async fn unlock(mut conn: sqlx::pool::PoolConnection<sqlx::Postgres>, key: String) {
    let r = sqlx::query("SELECT pg_advisory_unlock(hashtext($1))")
        .bind(&key)
        .execute(&mut *conn)
        .await;
    if let Err(e) = r {
        tracing::warn!(error = %e, "could not release a Meet room lock; its connection is closed");
        // Out of the pool and closed: the server releases the session's locks.
        let _ = conn.detach();
    }
}

impl Drop for TargetLock {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            let key = std::mem::take(&mut self.key);
            match tokio::runtime::Handle::try_current() {
                Ok(rt) => {
                    rt.spawn(unlock(conn, key));
                }
                Err(_) => {
                    let _ = conn.detach();
                }
            }
        }
    }
}

/// The أميرة's Google credential when it carries the Meet permission:
/// `Ok(None)` when she has none (or only the calendar); the status tells a
/// dead one (`error`) from a working one.
pub async fn meet_credential<'e, E>(
    db: E,
    user_id: Uuid,
) -> Result<Option<(MeetCredential, String)>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let row: Option<(Vec<u8>, String, String)> = sqlx::query_as(
        "SELECT refresh_token_enc, status, scopes FROM google_credentials WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    Ok(row
        .filter(|(_, status, scopes)| {
            status != "revoked" && oauth::scope_contains(Some(scopes), MEET_SCOPE)
        })
        .map(|(blob, status, _)| {
            (
                MeetCredential {
                    user_id,
                    refresh_token_enc: blob,
                    background: false,
                },
                status,
            )
        }))
}

/// Google said her permission is dead (`invalid_grant`): the credential is
/// marked so her status and the admin card say «أعيدي الربط».
pub(crate) async fn mark_dead(state: &AppState, user_id: Uuid) {
    let r = sqlx::query(
        "UPDATE google_credentials SET status = 'error', last_error = 'invalid_grant' WHERE user_id = $1 AND status = 'active'",
    )
    .bind(user_id)
    .execute(&state.db)
    .await;
    if let Err(e) = r {
        tracing::warn!(error = %e, "could not mark the Google credential as dead");
    }
    super::meet::forget_token(state, user_id);
}

/// The access a closed room rests in, and the one a retired room is given
/// (TRUSTED when the platform never closes rooms: a retired room is shut
/// anyway).
fn closing_access(rest: Option<&str>) -> String {
    rest.unwrap_or(ACCESS_TRUSTED).to_string()
}

#[derive(sqlx::FromRow)]
struct RoomFacts {
    teacher_id: Uuid,
    name: String,
    delivery_mode: String,
    is_active: bool,
}

/// `POST /api/rooms/{id}/meet-space`
pub async fn create_room_space(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(room_id): Path<Uuid>,
) -> ApiResult<Json<MeetSpaceAnswer>> {
    Ok(Json(
        create_or_replace(&state, &auth, ip, Target::Room(room_id), Utc::now()).await?,
    ))
}

/// `POST /api/sessions/{id}/meet-space`
pub async fn create_session_space(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(session_id): Path<Uuid>,
) -> ApiResult<Json<MeetSpaceAnswer>> {
    let room: Option<Uuid> = sqlx::query_scalar("SELECT room_id FROM sessions WHERE id = $1")
        .bind(session_id)
        .fetch_optional(&state.db)
        .await
        .map_err(server_error)?;
    let room_id = room.ok_or_else(|| err(StatusCode::NOT_FOUND, "not_found"))?;
    Ok(Json(
        create_or_replace(
            &state,
            &auth,
            ip,
            Target::Session(room_id, session_id),
            Utc::now(),
        )
        .await?,
    ))
}

/// Is a حلقة running whose Meet link is this target's? The حلقة itself, or
/// for the series' link a running حلقة without a link of its own.
pub(crate) async fn running_on<'e, E>(db: E, target: Target) -> Result<bool, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    match target {
        Target::Session(_, s) => {
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sessions WHERE id = $1 AND status::text = 'in_progress')")
                .bind(s)
                .fetch_one(db)
                .await
        }
        Target::Room(r) => {
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM sessions WHERE room_id = $1 AND status::text = 'in_progress' \
                 AND NULLIF(btrim(meet_link), '') IS NULL)",
            )
            .bind(r)
            .fetch_one(db)
            .await
        }
    }
}

pub(crate) async fn active_space<'e, E>(db: E, target: Target) -> Result<Option<SpaceRow>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query_as(&format!(
        "SELECT {SPACE_COLS} FROM meet_spaces WHERE room_id = $1 AND session_id IS NOT DISTINCT FROM $2 \
         AND state = 'active'"
    ))
    .bind(target.room_id())
    .bind(target.session_id())
    .fetch_optional(db)
    .await
}

fn brief(row: &SpaceRow) -> SpaceBrief {
    SpaceBrief {
        state: row.state.clone(),
        access_type: row.access_type.clone(),
        rest_closed: row.rest_closed,
        created_at: row.created_at,
        checked_at: row.checked_at,
    }
}

/// Create (or replace) the room of a target (plan 5.4 rows "made" and
/// «رابط جديد»). Refusals come before any call to Google.
pub async fn create_or_replace(
    state: &AppState,
    auth: &AuthenticatedUser,
    ip: std::net::IpAddr,
    target: Target,
    now: DateTime<Utc>,
) -> ApiResult<MeetSpaceAnswer> {
    let room: Option<RoomFacts> = sqlx::query_as(
        "SELECT teacher_id, name, delivery_mode, is_active FROM rooms WHERE id = $1",
    )
    .bind(target.room_id())
    .fetch_optional(&state.db)
    .await
    .map_err(server_error)?;
    let room = room.ok_or_else(|| err(StatusCode::NOT_FOUND, "not_found"))?;
    let permission = match target {
        Target::Room(_) => Permission::RoomEdit,
        Target::Session(..) => Permission::SessionsManage,
    };
    authz::check_room(&state.db, auth.actor(), permission, room.teacher_id)
        .await
        .map_err(refused)?;
    if let Target::Session(_, s) = target {
        let status: String = sqlx::query_scalar("SELECT status::text FROM sessions WHERE id = $1")
            .bind(s)
            .fetch_one(&state.db)
            .await
            .map_err(server_error)?;
        if status == "completed" || status == "cancelled" {
            return Err(err(StatusCode::BAD_REQUEST, "session_completed"));
        }
    }
    if !room.is_active {
        return Err(err(StatusCode::CONFLICT, "room_archived"));
    }
    if room.delivery_mode == crate::courses::DELIVERY_IN_PERSON {
        return Err(err(StatusCode::CONFLICT, crate::courses::CODE_IN_PERSON));
    }
    if !crate::join_link::meet_delivery_enabled(&state.db)
        .await
        .map_err(server_error)?
    {
        return Err(err(StatusCode::CONFLICT, "meet_delivery_disabled"));
    }
    let settings = settings::load(&state.db).await.map_err(server_error)?;
    // The switch and the configuration, for the room's أميرة (not the caller).
    if !super::connection::meet_switch_allows(state, room.teacher_id, &settings)
        .await
        .map_err(server_error)?
    {
        return Err(err(StatusCode::CONFLICT, "meet_auto_off"));
    }
    let (cred, cred_status) = meet_credential(&state.db, room.teacher_id)
        .await
        .map_err(server_error)?
        .ok_or_else(|| err(StatusCode::CONFLICT, "teacher_not_connected"))?;
    if cred_status != "active" {
        return Err(err(StatusCode::CONFLICT, "google_reconnect_needed"));
    }

    // One at a time per target: a second press waits here, and when the room
    // it finds was made after it was pressed, it answers with that room
    // instead of making a third (two presses at once leave one active room).
    // Fix pass 1 (review 5): a session-level lock, no transaction held open
    // while Google is asked.
    let lock = TargetLock::acquire(&state.db, target)
        .await
        .map_err(server_error)?;
    let made = create_locked(state, auth, ip, target, now, &room, &settings, &cred).await;
    lock.release().await;
    let (answer, old, running) = made?;

    // 5. The old room: closed (best effort); during a running حلقة its
    //    meeting is ended too, so the people in it come back through the
    //    Afifa link to the new room.
    if let Some(old) = old {
        close_retired(state, &old, &settings, running).await;
    }
    Ok(answer)
}

/// [`create_or_replace`] under the target's lock: the answer, the room it
/// retired (closed after the lock is released) and whether a حلقة runs on
/// the target.
#[allow(clippy::too_many_arguments)]
async fn create_locked(
    state: &AppState,
    auth: &AuthenticatedUser,
    ip: std::net::IpAddr,
    target: Target,
    now: DateTime<Utc>,
    room: &RoomFacts,
    settings: &settings::GoogleSettings,
    cred: &MeetCredential,
) -> ApiResult<(MeetSpaceAnswer, Option<Retired>, bool)> {
    let current = active_space(&state.db, target)
        .await
        .map_err(server_error)?;
    if let Some(cur) = current.as_ref().filter(|c| c.created_at >= now) {
        let answer = MeetSpaceAnswer {
            meet_link_source: SOURCE_GOOGLE,
            has_meet_link: true,
            meet_link: cur.meeting_uri.clone(),
            space: brief(cur),
            notice: None,
        };
        return Ok((answer, None, false));
    }
    let running = running_on(&state.db, target).await.map_err(server_error)?;

    // 1. Make it, open (the call the owner's trial proved).
    let made = match state.meet.create_space(cred, ACCESS_OPEN).await {
        Ok(s) => s,
        Err(e) => return Err(google_refusal(state, room.teacher_id, e).await),
    };
    let link = made
        .meeting_uri
        .as_deref()
        .and_then(|u| crate::join_link::meet_link::normalize(u).ok());
    let Some(link) = link else {
        tracing::warn!(space = %made.name, "Google answered a room without a usable address; closed and dropped");
        let _ = state
            .meet
            .patch_access(cred, &made.name, ACCESS_TRUSTED)
            .await;
        return Err(err(StatusCode::BAD_GATEWAY, "google_error"));
    };
    let mut access = made.access_type().unwrap_or("UNKNOWN").to_string();

    // 2. Write it at once: the old room (if any) retired, the new one active,
    //    the link and its source on the series or the حلقة.
    let old = write_new_space(
        state,
        NewSpaceBy {
            who: crate::audit::Who::from(auth),
            set_by: Some(auth.id),
            ip: crate::audit::known_ip(ip),
            reason: None,
        },
        target,
        &room.name,
        room.teacher_id,
        &made,
        &link,
        &access,
    )
    .await
    .map_err(server_error)?;

    // 3. Read it back.
    if let Ok(read) = state.meet.get_space(cred, &made.name).await {
        if let Some(a) = read.access_type() {
            access = a.to_string();
        }
    }
    let mut notice = (access != ACCESS_OPEN).then_some(NOTICE_NOT_OPEN);

    // 4. Close it until her حلقة starts, unless a حلقة is running on it now
    //    (then it stays open) or the platform never closes rooms.
    let mut rest_closed = true;
    let mut last_error: Option<String> = None;
    if !running {
        match settings.rest_access() {
            None => rest_closed = false,
            Some(rest) => match state.meet.patch_access(cred, &made.name, rest).await {
                Ok(s) => {
                    access = s.access_type().unwrap_or(rest).to_string();
                    if access != rest {
                        rest_closed = false;
                    }
                }
                Err(e) => {
                    tracing::warn!(space = %made.name, error = %e, "Google refused to close a new Meet room");
                    rest_closed = false;
                    last_error = Some(e.code().to_string());
                }
            },
        }
        if !rest_closed && settings.rest_access().is_some() && notice.is_none() {
            notice = Some(NOTICE_NOT_CLOSED);
        }
    }
    let row: SpaceRow = sqlx::query_as(&format!(
        "UPDATE meet_spaces SET access_type = $2, rest_closed = $3, last_error = $4, checked_at = $5 \
         WHERE space_name = $1 RETURNING {SPACE_COLS}"
    ))
    .bind(&made.name)
    .bind(&access)
    .bind(rest_closed)
    .bind(&last_error)
    .bind(Utc::now())
    .fetch_one(&state.db)
    .await
    .map_err(server_error)?;
    let answer = MeetSpaceAnswer {
        meet_link_source: SOURCE_GOOGLE,
        has_meet_link: true,
        meet_link: link,
        space: brief(&row),
        notice,
    };
    Ok((answer, old, running))
}

/// A Google failure of the create call as the answer, before anything is
/// stored.
async fn google_refusal(
    state: &AppState,
    teacher_id: Uuid,
    e: MeetError,
) -> (StatusCode, Json<Value>) {
    match e {
        MeetError::DeadCredential => {
            mark_dead(state, teacher_id).await;
            err(StatusCode::CONFLICT, "google_reconnect_needed")
        }
        MeetError::RateLimited | MeetError::Unavailable(_) => {
            tracing::warn!(error = %e, "Google Meet unavailable for a new room");
            err(StatusCode::BAD_GATEWAY, "google_unavailable")
        }
        other => {
            tracing::warn!(error = %other, "Google Meet refused a new room");
            err(StatusCode::BAD_GATEWAY, "google_error")
        }
    }
}

/// A room retired here, to be closed at Google after the commit.
#[derive(Debug, Clone)]
pub struct Retired {
    pub space_name: String,
    pub owner_id: Uuid,
}

/// The write of a new room: retires the active one of the target, inserts
/// the new one, puts its address on the series or the حلقة with the source
/// `google`, and writes the audit row (never the address). Returns the room
/// it retired.
/// Who writes a new room ([`write_new_space`]): a press (the user, her IP)
/// or the server (AF-035 B2: a lost room replaced, `reason: "lost"`).
pub(crate) struct NewSpaceBy<'a> {
    pub who: crate::audit::Who<'a>,
    /// `rooms.meet_link_set_by` (None for the server).
    pub set_by: Option<Uuid>,
    pub ip: Option<std::net::IpAddr>,
    /// Written in the audit details as `reason` when set.
    pub reason: Option<&'static str>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn write_new_space(
    state: &AppState,
    by: NewSpaceBy<'_>,
    target: Target,
    room_name: &str,
    owner_id: Uuid,
    made: &Space,
    link: &str,
    access: &str,
) -> Result<Option<Retired>, sqlx::Error> {
    // The moment of the write (not of the request): a press that waited for
    // this one sees a room made after it was pressed.
    let now = Utc::now();
    let mut tx = state.db.begin().await?;
    // Fix pass 1 (review 8): the target's `lost` rooms are retired too (the
    // new room replaces them), so the admin card counts only rooms that
    // still need attention. Only the active one is closed at Google.
    let retired: Vec<(String, Uuid, String)> = sqlx::query_as(
        "WITH r AS (SELECT id, state AS before FROM meet_spaces \
           WHERE room_id = $1 AND session_id IS NOT DISTINCT FROM $2 AND state IN ('active', 'lost') \
           FOR UPDATE) \
         UPDATE meet_spaces m SET state = 'retired', retired_at = $3 FROM r WHERE m.id = r.id \
         RETURNING m.space_name, m.owner_id, r.before",
    )
    .bind(target.room_id())
    .bind(target.session_id())
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;
    let old = retired
        .into_iter()
        .find(|(_, _, before)| before == "active")
        .map(|(space_name, owner_id, _)| (space_name, owner_id));
    sqlx::query(
        "INSERT INTO meet_spaces (owner_id, room_id, session_id, space_name, meeting_uri, access_type, state, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, 'active', $7)",
    )
    .bind(owner_id)
    .bind(target.room_id())
    .bind(target.session_id())
    .bind(&made.name)
    .bind(link)
    .bind(access)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let label;
    let audit_target = match target {
        Target::Room(r) => {
            sqlx::query(
                "UPDATE rooms SET meet_link = $2, meet_link_source = 'google', meet_link_set_by = $3, \
                 meet_link_set_at = now() WHERE id = $1",
            )
            .bind(r)
            .bind(link)
            .bind(by.set_by)
            .execute(&mut *tx)
            .await?;
            crate::audit::Target::room(r, room_name)
        }
        Target::Session(_, s) => {
            sqlx::query(
                "UPDATE sessions SET meet_link = $2, meet_link_source = 'google' WHERE id = $1",
            )
            .bind(s)
            .bind(link)
            .execute(&mut *tx)
            .await?;
            label = format!("{room_name} / {s}");
            crate::audit::Target::session(s, &label)
        }
    };
    let mut details = json!({ "scope": target.scope(), "link_changed": true, "link_source": SOURCE_GOOGLE,
                              "replaced": old.is_some() });
    if let Some(reason) = by.reason {
        details["reason"] = json!(reason);
        details["replaced"] = json!(true);
    }
    crate::audit::record(
        &mut tx,
        by.who,
        crate::audit::Action::VenueChanged,
        audit_target,
        details,
        by.ip,
    )
    .await?;
    tx.commit().await?;
    Ok(old.map(|(space_name, owner_id)| Retired {
        space_name,
        owner_id,
    }))
}

/// Closes a retired room at Google with its owner's permission (best
/// effort: a failure is logged and noted on the row). With `end_meeting`,
/// the meeting running in it is ended too (plan 5.4 «رابط جديد» during a
/// حلقة; whether that removes the people in it is test T6).
pub async fn close_retired(
    state: &AppState,
    old: &Retired,
    settings: &settings::GoogleSettings,
    end_meeting: bool,
) {
    let cred = match meet_credential(&state.db, old.owner_id).await {
        Ok(Some((cred, status))) if status == "active" => cred,
        Ok(_) => {
            tracing::info!(space = %old.space_name, "retired Meet room not closed: its owner is not connected");
            return;
        }
        Err(e) => {
            tracing::warn!(error = %e, "could not read the owner's Google credential");
            return;
        }
    };
    let access = closing_access(settings.rest_access());
    let mut error: Option<&'static str> = None;
    match state
        .meet
        .patch_access(&cred, &old.space_name, &access)
        .await
    {
        Ok(s) => {
            let reported = s.access_type().unwrap_or(&access).to_string();
            let _ = sqlx::query(
                "UPDATE meet_spaces SET access_type = $2, checked_at = now() WHERE space_name = $1",
            )
            .bind(&old.space_name)
            .bind(reported)
            .execute(&state.db)
            .await;
        }
        Err(MeetError::DeadCredential) => {
            mark_dead(state, old.owner_id).await;
            error = Some("invalid_grant");
        }
        Err(e) => {
            tracing::warn!(space = %old.space_name, error = %e, "could not close a retired Meet room");
            error = Some(e.code());
        }
    }
    if end_meeting && error != Some("invalid_grant") {
        if let Err(e) = state
            .meet
            .end_active_conference(&cred, &old.space_name)
            .await
        {
            tracing::info!(space = %old.space_name, error = %e, "ending the old room's meeting failed (best effort)");
        }
    }
    if let Some(code) = error {
        let _ = sqlx::query("UPDATE meet_spaces SET last_error = $2 WHERE space_name = $1")
            .bind(&old.space_name)
            .bind(code)
            .execute(&state.db)
            .await;
    }
}

/// Closes rooms retired by a transaction that has committed, best effort.
pub async fn close_all(state: &AppState, rooms: &[Retired]) {
    if rooms.is_empty() {
        return;
    }
    let settings = match settings::load(&state.db).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(error = %e, "could not read the Meet settings; retired rooms not closed");
            return;
        }
    };
    for r in rooms {
        close_retired(state, r, &settings, false).await;
    }
}

/// Retires the active room of a series (`session = None`) or of one حلقة
/// inside the caller's transaction (a pasted link replaces it). Returns it
/// for [`close_all`] after the commit.
pub async fn retire_target(
    conn: &mut PgConnection,
    room_id: Uuid,
    session_id: Option<Uuid>,
) -> Result<Vec<Retired>, sqlx::Error> {
    let rows: Vec<(String, Uuid)> = sqlx::query_as(
        "UPDATE meet_spaces SET state = 'retired', retired_at = now() \
         WHERE room_id = $1 AND session_id IS NOT DISTINCT FROM $2 AND state = 'active' \
         RETURNING space_name, owner_id",
    )
    .bind(room_id)
    .bind(session_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(space_name, owner_id)| Retired {
            space_name,
            owner_id,
        })
        .collect())
}

/// Retires every room of a series that is not retired yet (the series is
/// archived, its مقرر archived). The active ones are returned for
/// [`close_all`]; `lost` and `unmanaged` ones cannot be reached anyway.
pub async fn retire_room(
    conn: &mut PgConnection,
    room_id: Uuid,
) -> Result<Vec<Retired>, sqlx::Error> {
    let rows: Vec<(String, Uuid, String)> = sqlx::query_as(
        "WITH r AS (SELECT id, state AS before FROM meet_spaces WHERE room_id = $1 AND state <> 'retired' FOR UPDATE) \
         UPDATE meet_spaces m SET state = 'retired', retired_at = now() FROM r WHERE m.id = r.id \
         RETURNING m.space_name, m.owner_id, r.before",
    )
    .bind(room_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|(_, _, before)| before == "active")
        .map(|(space_name, owner_id, _)| Retired {
            space_name,
            owner_id,
        })
        .collect())
}

/// The active rooms of a series about to be deleted (the rows go with it):
/// read before the delete, closed after the commit.
pub async fn active_of_room(
    conn: &mut PgConnection,
    room_id: Uuid,
) -> Result<Vec<Retired>, sqlx::Error> {
    let rows: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT space_name, owner_id FROM meet_spaces WHERE room_id = $1 AND state = 'active'",
    )
    .bind(room_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(space_name, owner_id)| Retired {
            space_name,
            owner_id,
        })
        .collect())
}

/// [`retire_room`] for every series of a مقرر (the مقرر is archived).
pub async fn retire_course(
    conn: &mut PgConnection,
    course_id: Uuid,
) -> Result<Vec<Retired>, sqlx::Error> {
    let rooms: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT m.room_id FROM meet_spaces m JOIN rooms r ON r.id = m.room_id \
         WHERE r.course_id = $1 AND m.state <> 'retired'",
    )
    .bind(course_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut out = Vec::new();
    for room in rooms {
        out.extend(retire_room(conn, room).await?);
    }
    Ok(out)
}

/// A disconnect: every active room of hers becomes `unmanaged` (no checks,
/// no opening, no attendance; treated as a pasted link). No call to Google:
/// they are closed at rest (plan 5.4).
pub async fn unmanage_owner(conn: &mut PgConnection, owner_id: Uuid) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(
        "UPDATE meet_spaces SET state = 'unmanaged' WHERE owner_id = $1 AND state = 'active'",
    )
    .bind(owner_id)
    .execute(&mut *conn)
    .await?
    .rows_affected())
}

/// The series gets another أميرة (plan 5.4): the old أميرة's rooms of the
/// series are retired and closed with her permission (best effort), and the
/// Google-made links are cleared; then (AF-035 B2,
/// [`super::meet_life::after_teacher_changed`]) a room is made in the new
/// أميرة's account when she can have one, else the series is "Meet without a
/// link", which AF-030 holds in the Afifa room; she is told either way. No
/// route changes a series' أميرة today; this is the hook for the one that
/// will.
pub async fn on_teacher_changed(
    state: &AppState,
    room_id: Uuid,
    old_teacher: Uuid,
) -> Result<usize, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let rows: Vec<(String, Uuid)> = sqlx::query_as(
        "UPDATE meet_spaces SET state = 'retired', retired_at = now() \
         WHERE room_id = $1 AND owner_id = $2 AND state <> 'retired' RETURNING space_name, owner_id",
    )
    .bind(room_id)
    .bind(old_teacher)
    .fetch_all(&mut *tx)
    .await?;
    let had_google_link = sqlx::query(
        "UPDATE rooms SET meet_link = NULL, meet_link_source = 'pasted', meet_link_set_by = NULL, \
         meet_link_set_at = now() WHERE id = $1 AND meet_link_source = 'google'",
    )
    .bind(room_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    sqlx::query(
        "UPDATE sessions SET meet_link = NULL, meet_link_source = NULL \
         WHERE room_id = $1 AND meet_link_source = 'google' AND status::text IN ('scheduled', 'in_progress')",
    )
    .bind(room_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let retired: Vec<Retired> = rows
        .into_iter()
        .map(|(space_name, owner_id)| Retired {
            space_name,
            owner_id,
        })
        .collect();
    close_all(state, &retired).await;
    // AF-035 B2: make the new أميرة's room when she can have one, and tell her.
    if had_google_link || !retired.is_empty() {
        super::meet_life::after_teacher_changed(state, room_id, Utc::now()).await?;
    }
    Ok(retired.len())
}

/// `meet_create_offered` of the venue answers (build notes 1.4, added after
/// W1): would `POST …/meet-space` be accepted for this أميرة now? The Meet
/// API configuration is present, `meet_auto_mode` lets her (`on`, or
/// `testers` and she is listed), and her stored credential holds the Meet
/// permission and is not dead. (The series' own refusals, archived or
/// حضوري, are the picker's business.)
pub async fn create_offered(state: &AppState, teacher_id: Uuid) -> Result<bool, sqlx::Error> {
    if !state.config.google.meet_api_ready() {
        return Ok(false);
    }
    let settings = settings::load(&state.db).await?;
    if !super::connection::meet_switch_allows(state, teacher_id, &settings).await? {
        return Ok(false);
    }
    Ok(matches!(
        meet_credential(&state.db, teacher_id).await?,
        Some((_, status)) if status == "active"
    ))
}

/// The room shown with a venue answer: the newest one of the target that
/// is not retired.
pub async fn current_view<'e, E>(
    db: E,
    room_id: Uuid,
    session_id: Option<Uuid>,
) -> Result<Option<SpaceView>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let row: Option<SpaceRow> = sqlx::query_as(&format!(
        "SELECT {SPACE_COLS} FROM meet_spaces WHERE room_id = $1 AND session_id IS NOT DISTINCT FROM $2 \
         AND state <> 'retired' ORDER BY created_at DESC LIMIT 1"
    ))
    .bind(room_id)
    .bind(session_id)
    .fetch_optional(db)
    .await?;
    Ok(row.as_ref().map(SpaceView::from))
}

/// The admin card's counts of rooms by state.
#[derive(Debug, Default, Serialize)]
pub struct SpaceCounts {
    pub active: i64,
    pub lost: i64,
    pub unmanaged: i64,
}

pub async fn counts<'e, E>(db: E) -> Result<SpaceCounts, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let (active, lost, unmanaged): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*) FILTER (WHERE state = 'active')::bigint, COUNT(*) FILTER (WHERE state = 'lost')::bigint, \
                COUNT(*) FILTER (WHERE state = 'unmanaged')::bigint FROM meet_spaces",
    )
    .fetch_one(db)
    .await?;
    Ok(SpaceCounts {
        active,
        lost,
        unmanaged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_retired_room_is_closed_even_when_rooms_never_rest_closed() {
        assert_eq!(closing_access(Some("RESTRICTED")), "RESTRICTED");
        assert_eq!(closing_access(None), "TRUSTED");
    }

    #[test]
    fn targets_lock_and_scope_separately() {
        let r = Uuid::new_v4();
        let s = Uuid::new_v4();
        assert_ne!(Target::Room(r).lock_key(), Target::Session(r, s).lock_key());
        assert_eq!(Target::Session(r, s).room_id(), r);
        assert_eq!(Target::Room(r).session_id(), None);
        assert_eq!(Target::Session(r, s).scope(), "session");
    }
}
