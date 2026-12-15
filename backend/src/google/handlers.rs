// SPDX-License-Identifier: AGPL-3.0-or-later
//! HTTP handlers for AF-009. The only Google call made inside a request is the
//! one-time code exchange in [`connect_calendar`] (the code expires in minutes
//! and the answer decides what the user sees); every Calendar write goes
//! through the outbox in [`super::sync`].

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use super::oauth;
use super::sync::{self, VENUE_LIVEKIT, VENUE_MEET};
use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::AppState;
use crate::authz::{self, Permission};

type ApiResult<T> = Result<T, (StatusCode, Json<Value>)>;

/// Error body. `error` is the AF-009 contract; `code` matches the rest of the API.
fn err(status: StatusCode, code: &str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "error": code, "code": code })))
}

fn server_error<E: std::fmt::Display>(e: E) -> (StatusCode, Json<Value>) {
    tracing::error!(error = %e, "google handler failed");
    err(StatusCode::INTERNAL_SERVER_ERROR, "server_error")
}

/// AF-019: `403 forbidden` unless the role has the permission
/// (`CalendarConnect`: teachers and admins, not students (D2); `GoogleAdmin`).
fn require(auth: &AuthenticatedUser, p: Permission) -> ApiResult<()> {
    if auth.can(p) {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "forbidden"))
    }
}

// ───────────────────────── connect / status / disconnect ─────────────────────────

#[derive(Deserialize)]
pub struct ConnectRequest {
    pub code: String,
}

#[derive(Serialize, sqlx::FromRow)]
struct CredentialStatusRow {
    status: String,
    google_email: Option<String>,
    scopes: String,
    connected_at: DateTime<Utc>,
    last_refresh_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    paused_until: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
pub struct CalendarStatusResponse {
    /// Calendar sync is configured and switched on.
    pub enabled: bool,
    /// Google Meet can be chosen as a venue (AF-030: the admin switch
    /// `meet_delivery_enabled`; the calendar is not needed).
    pub meet_enabled: bool,
    pub connected: bool,
    /// `active` | `error` (reconnect needed); null when not connected.
    pub status: Option<String>,
    pub google_email: Option<String>,
    pub connected_at: Option<DateTime<Utc>>,
    pub last_sync_at: Option<DateTime<Utc>>,
    /// `invalid_grant`, `quota_exceeded`, `unauthorized`, `token_key_mismatch` ...
    pub last_error: Option<String>,
    /// Set for an hour after Google's calendar usage limit was hit.
    pub paused_until: Option<DateTime<Utc>>,
    pub pending_jobs: i64,
    pub failed_jobs: i64,
}

async fn status_for(state: &AppState, user_id: Uuid) -> ApiResult<CalendarStatusResponse> {
    let cfg = &state.config.google;
    let row: Option<CredentialStatusRow> = sqlx::query_as(
        "SELECT status, google_email, scopes, connected_at, last_refresh_at, last_error, paused_until \
         FROM google_credentials WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(server_error)?;
    let (pending, failed, last_sync): (i64, i64, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT COUNT(*) FILTER (WHERE status IN ('queued', 'running'))::bigint, \
                COUNT(*) FILTER (WHERE status = 'failed' AND created_at > now() - interval '7 days')::bigint, \
                MAX(finished_at) FILTER (WHERE status = 'done') \
         FROM calendar_sync_jobs WHERE organizer_id = $1",
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .map_err(server_error)?;
    // AF-035: a connection granted for Google Meet only is not a calendar one.
    let connected = row
        .as_ref()
        .map(|r| r.status != "revoked" && oauth::scope_contains_calendar(Some(&r.scopes)))
        .unwrap_or(false);
    Ok(CalendarStatusResponse {
        enabled: cfg.calendar_ready(),
        // AF-030: Meet no longer needs the calendar; the admin switch decides.
        meet_enabled: crate::join_link::meet_delivery_enabled(&state.db).await.map_err(server_error)?,
        connected,
        status: row.as_ref().map(|r| r.status.clone()),
        google_email: row.as_ref().and_then(|r| r.google_email.clone()),
        connected_at: row.as_ref().map(|r| r.connected_at),
        last_sync_at: last_sync.or(row.as_ref().and_then(|r| r.last_refresh_at)),
        last_error: row.as_ref().and_then(|r| r.last_error.clone()),
        paused_until: row.as_ref().and_then(|r| r.paused_until).filter(|p| *p > Utc::now()),
        pending_jobs: pending,
        failed_jobs: failed,
    })
}

/// `GET /api/google/calendar/status`
pub async fn calendar_status(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> ApiResult<Json<CalendarStatusResponse>> {
    require(&auth, Permission::CalendarConnect)?;
    Ok(Json(status_for(&state, auth.id).await?))
}

/// `POST /api/google/calendar/connect` with `{"code": "<one-time code>"}`.
/// Needs `X-Requested-With: XmlHttpRequest` (Google's code-model CSRF guard).
/// AF-035: the calendar form of `POST /api/google/connect`
/// ([`super::connection::perform_connect`]), with AF-009's answer and codes;
/// `calendar_sync_mode` decides who is offered it (`403 not_offered`).
pub async fn connect_calendar(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    headers: HeaderMap,
    Json(req): Json<ConnectRequest>,
) -> ApiResult<Json<CalendarStatusResponse>> {
    require(&auth, Permission::CalendarConnect)?;
    super::connection::perform_connect(
        &state,
        &auth,
        &headers,
        &req.code,
        super::connection::Purpose::Calendar,
        None,
        super::connection::Form::LegacyCalendar,
    )
    .await?;
    Ok(Json(status_for(&state, auth.id).await?))
}

/// `DELETE /api/google/calendar`: revoke (through the worker) and delete.
/// Existing events stay in Google; nothing is synced any more. The teacher's
/// Google Meet rooms go back to the Afifa audio room
/// ([`sync::revert_meet_venues`]).
pub async fn disconnect_calendar(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> ApiResult<StatusCode> {
    require(&auth, Permission::CalendarConnect)?;
    // AF-035: Google revokes for the whole app, so this is `DELETE /api/google`.
    super::connection::perform_disconnect(&state, auth.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────── venue (AF-030: delivery mode and pasted Meet link) ─────────────────────────

/// `absent` → `None` (keep), `null` → `Some(None)` (clear), a value →
/// `Some(Some(v))`.
fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// The Meet link of a body: `None` keep, `Some(None)` clear (null or ""),
/// `Some(Some(canonical))`, or `400 invalid_meet_link`.
fn link_change(raw: Option<Option<String>>) -> ApiResult<Option<Option<String>>> {
    match raw {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(v)) if v.trim().is_empty() => Ok(Some(None)),
        Some(Some(v)) => crate::join_link::meet_link::normalize(&v)
            .map(|l| Some(Some(l)))
            .map_err(|_| err(StatusCode::BAD_REQUEST, "invalid_meet_link")),
    }
}

/// A refusal of the room relation as an error body.
fn relation_refusal(status: StatusCode) -> (StatusCode, Json<Value>) {
    match status {
        StatusCode::NOT_FOUND => err(StatusCode::NOT_FOUND, "not_found"),
        StatusCode::INTERNAL_SERVER_ERROR => err(StatusCode::INTERNAL_SERVER_ERROR, "server_error"),
        _ => err(StatusCode::FORBIDDEN, "forbidden"),
    }
}

fn refused(refused: authz::Refused) -> (StatusCode, Json<Value>) {
    match refused {
        authz::Refused::Disabled => (StatusCode::FORBIDDEN, Json(authz::refusal::disabled_body())),
        authz::Refused::Status(s) => relation_refusal(s),
    }
}

/// Reads the venue of a halaqah: whoever may edit it (`RoomEdit`) or listens
/// to it (the admin, her مشرفة in scope even with `supervisor_manage` off).
async fn require_venue_reader(state: &AppState, auth: &AuthenticatedUser, room_id: Uuid, p: Permission) -> ApiResult<()> {
    let access = authz::room_relation(&state.db, auth.actor(), room_id)
        .await
        .map_err(relation_refusal)?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "not_found"))?;
    if access.may(p) || access.may(Permission::LiveObserve) {
        Ok(())
    } else {
        Err(relation_refusal(access.refusal()))
    }
}

#[derive(Deserialize)]
pub struct VenueRequest {
    pub venue: String,
    /// Absent: keep; null or "": clear; else the pasted link or text.
    #[serde(default, deserialize_with = "double_option")]
    pub meet_link: Option<Option<String>>,
}

/// `GET`/`PUT /api/rooms/{id}/venue` answer (contract 2.3).
#[derive(Serialize)]
pub struct VenueResponse {
    pub room_id: Uuid,
    /// The series' chosen mode (stored), `livekit` | `google_meet`.
    pub venue: String,
    pub delivery_mode: String,
    /// The pasted link (staff only: this answer and the join endpoint).
    pub meet_link: Option<String>,
    pub meet_delivery_enabled: bool,
    /// AF-035: where the link came from, `pasted` | `google`; null without a link.
    pub meet_link_source: Option<String>,
    /// AF-035 (staff only, as this whole answer): the series' Meet room made
    /// by Afifa, if one is not retired.
    pub meet_space: Option<super::meet_space::SpaceView>,
    /// AF-035 (after W1): «تنشئه عفيفة» would be accepted for the series'
    /// أميرة now ([`super::meet_space::create_offered`]).
    pub meet_create_offered: bool,
}

async fn room_venue_answer(state: &AppState, room_id: Uuid) -> ApiResult<VenueResponse> {
    let row: Option<(String, String, Option<String>, String, Uuid)> = sqlx::query_as(
        "SELECT venue, delivery_mode, NULLIF(btrim(meet_link), ''), meet_link_source, teacher_id FROM rooms WHERE id = $1",
    )
    .bind(room_id)
    .fetch_optional(&state.db)
    .await
    .map_err(server_error)?;
    let (venue, delivery_mode, meet_link, source, teacher_id) =
        row.ok_or_else(|| err(StatusCode::NOT_FOUND, "not_found"))?;
    let meet_create_offered = super::meet_space::create_offered(state, teacher_id)
        .await
        .map_err(server_error)?;
    let enabled = crate::join_link::meet_delivery_enabled(&state.db)
        .await
        .map_err(server_error)?;
    let meet_space = super::meet_space::current_view(&state.db, room_id, None)
        .await
        .map_err(server_error)?;
    Ok(VenueResponse {
        room_id,
        venue,
        delivery_mode,
        meet_link_source: meet_link.as_ref().map(|_| source),
        meet_link,
        meet_delivery_enabled: enabled,
        meet_space,
        meet_create_offered,
    })
}

/// `GET /api/rooms/{id}/venue` (D3): the series' mode and its pasted link,
/// for whoever may edit the halaqah or listens to it.
pub async fn get_room_venue(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> ApiResult<Json<VenueResponse>> {
    require_venue_reader(&state, &auth, room_id, Permission::RoomEdit).await?;
    Ok(Json(room_venue_answer(&state, room_id).await?))
}

/// Refusals shared by the room and the session: Meet needs an online
/// series, the admin switch, and a link.
async fn check_meet_allowed(state: &AppState, delivery_mode: &str, has_link: bool) -> ApiResult<()> {
    // AF-024 (B9): a حضوري series has no Meet.
    if delivery_mode == crate::courses::DELIVERY_IN_PERSON {
        return Err(err(StatusCode::CONFLICT, crate::courses::CODE_IN_PERSON));
    }
    if !crate::join_link::meet_delivery_enabled(&state.db).await.map_err(server_error)? {
        return Err(err(StatusCode::CONFLICT, "meet_delivery_disabled"));
    }
    if !has_link {
        return Err(err(StatusCode::BAD_REQUEST, "meet_link_required"));
    }
    Ok(())
}

/// AF-030: a change of the series' mode or link is for its coming حلقات. A
/// حلقة of the series in progress that follows the series (no override of its
/// own) keeps the mode it is held in: when its mode in effect would change,
/// the series' old venue is pinned as its override (and, when it was on Meet
/// without a link of its own, the series' old link becomes its own). Moving the
/// running حلقة is the switch of `PUT /api/sessions/{id}/venue` (plan 4.3),
/// which tells the room and closes it; a series change would do neither.
/// `except`: the حلقة the session request itself changes.
/// AF-035: when the kept link is the series' Google-made one (`old_source`),
/// the حلقة takes it with its source, and the series' Meet room moves to the
/// حلقة (it stays managed for that حلقة instead of being retired under it).
#[allow(clippy::too_many_arguments)]
async fn pin_running_sessions(
    conn: &mut sqlx::PgConnection,
    room_id: Uuid,
    except: Option<Uuid>,
    old_venue: &str,
    old_link: Option<&str>,
    old_source: &str,
    new_venue: &str,
    new_link: Option<&str>,
    enabled: bool,
) -> Result<u64, sqlx::Error> {
    let running: Vec<(Uuid, Option<String>)> = sqlx::query_as(
        "SELECT id, NULLIF(btrim(meet_link), '') FROM sessions          WHERE room_id = $1 AND status::text = 'in_progress' AND venue IS NULL AND id IS DISTINCT FROM $2",
    )
    .bind(room_id)
    .bind(except)
    .fetch_all(&mut *conn)
    .await?;
    let mut pinned = 0;
    for (id, own) in running {
        let before = super::effective_venue(Some(old_venue), own.is_some() || old_link.is_some(), enabled);
        let after = super::effective_venue(Some(new_venue), own.is_some() || new_link.is_some(), enabled);
        if before == after {
            continue;
        }
        let takes_series_link = before == VENUE_MEET && own.is_none();
        let keep_link = if takes_series_link {
            old_link
        } else {
            own.as_deref()
        };
        sqlx::query("UPDATE sessions SET venue = $2, meet_link = $3 WHERE id = $1")
            .bind(id)
            .bind(old_venue)
            .bind(keep_link)
            .execute(&mut *conn)
            .await?;
        if takes_series_link && old_link.is_some() {
            sqlx::query("UPDATE sessions SET meet_link_source = $2 WHERE id = $1")
                .bind(id)
                .bind(old_source)
                .execute(&mut *conn)
                .await?;
            if old_source == super::meet_space::SOURCE_GOOGLE {
                sqlx::query(
                    "UPDATE meet_spaces SET session_id = $2 WHERE room_id = $1 AND session_id IS NULL AND state = 'active' \
                     AND NOT EXISTS (SELECT 1 FROM meet_spaces m2 WHERE m2.session_id = $2 AND m2.state = 'active')",
                )
                .bind(room_id)
                .bind(id)
                .execute(&mut *conn)
                .await?;
            }
        }
        tracing::info!(session_id = %id, "series mode changed while a حلقة runs: its mode is kept");
        pinned += 1;
    }
    Ok(pinned)
}

/// `PUT /api/rooms/{id}/venue` with `{"venue": "livekit" | "google_meet",
/// "meet_link"?: "…" | null}`. AF-030: Meet needs a valid pasted link (in the
/// body or stored) and the admin switch; the calendar is no longer needed.
pub async fn set_room_venue(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(room_id): Path<Uuid>,
    Json(req): Json<VenueRequest>,
) -> ApiResult<Json<VenueResponse>> {
    let venue = req.venue.trim();
    if venue != VENUE_LIVEKIT && venue != VENUE_MEET {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_venue"));
    }
    let row: Option<(Uuid, String, String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT teacher_id, name, delivery_mode, venue, NULLIF(btrim(meet_link), ''), meet_link_source \
         FROM rooms WHERE id = $1",
    )
    .bind(room_id)
    .fetch_optional(&state.db)
    .await
    .map_err(server_error)?;
    let Some((teacher_id, room_name, delivery_mode, old_venue, old_link, old_source)) = row else {
        return Err(err(StatusCode::NOT_FOUND, "not_found"));
    };
    // 403 (no teacher switch refuses an edit), 404 outside a supervisor's
    // scope, `permission_disabled` for a supervisor on her teacher's halaqah
    // with `supervisor_manage` off (phase 5).
    authz::check_room(&state.db, auth.actor(), Permission::RoomEdit, teacher_id)
        .await
        .map_err(refused)?;
    let link = link_change(req.meet_link)?;
    let new_link: Option<String> = match &link {
        Some(l) => l.clone(),
        None => old_link.clone(),
    };
    if venue == VENUE_MEET {
        check_meet_allowed(&state, &delivery_mode, new_link.is_some()).await?;
    }
    let link_changed = new_link != old_link;
    let enabled = crate::join_link::meet_delivery_enabled(&state.db).await.map_err(server_error)?;
    let mut tx = state.db.begin().await.map_err(server_error)?;
    pin_running_sessions(
        &mut tx,
        room_id,
        None,
        &old_venue,
        old_link.as_deref(),
        &old_source,
        venue,
        new_link.as_deref(),
        enabled,
    )
    .await
    .map_err(server_error)?;
    sqlx::query("UPDATE rooms SET venue = $2 WHERE id = $1")
        .bind(room_id)
        .bind(venue)
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
    let mut retired = Vec::new();
    if link_changed {
        // AF-035: a pasted (or cleared) link over a Google-made one retires
        // that room; the source is `pasted` from now on.
        sqlx::query(
            "UPDATE rooms SET meet_link = $2, meet_link_set_by = $3, meet_link_set_at = now(), \
             meet_link_source = 'pasted' WHERE id = $1",
        )
        .bind(room_id)
        .bind(&new_link)
        .bind(auth.id)
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
        retired = super::meet_space::retire_target(&mut tx, room_id, None)
            .await
            .map_err(server_error)?;
    }
    if link_changed || old_venue != venue {
        crate::audit::record(
            &mut tx,
            crate::audit::Who::from(&auth),
            crate::audit::Action::VenueChanged,
            crate::audit::Target::room(room_id, &room_name),
            json!({ "scope": "room", "from": old_venue, "to": venue, "link_changed": link_changed }),
            crate::audit::known_ip(ip),
        )
        .await
        .map_err(server_error)?;
    }
    sync::enqueue_room_sync(&mut *tx, room_id).await.map_err(server_error)?;
    tx.commit().await.map_err(server_error)?;
    super::meet_space::close_all(&state, &retired).await;
    Ok(Json(room_venue_answer(&state, room_id).await?))
}

#[derive(Deserialize)]
pub struct SessionVenueRequest {
    /// Absent: keep; `null`: follow the series; `livekit` | `google_meet`.
    #[serde(default, deserialize_with = "double_option")]
    pub venue: Option<Option<String>>,
    /// The حلقة's own link. Absent: keep; null or "": clear.
    #[serde(default, deserialize_with = "double_option")]
    pub meet_link: Option<Option<String>>,
    /// Also for the coming حلقات: the choice (and a link given) becomes the
    /// series' (needs `RoomEdit` too).
    #[serde(default)]
    pub apply_to_series: bool,
}

/// `GET`/`PUT /api/sessions/{id}/venue` answer (contract 2.3).
#[derive(Serialize)]
pub struct SessionVenueResponse {
    pub session_id: Uuid,
    pub status: String,
    /// The override stored on the حلقة (null = the series' mode).
    pub venue_override: Option<String>,
    /// The mode in effect now (AF-030 rule: Meet needs a link and the switch).
    pub venue: String,
    /// The حلقة's own pasted link.
    pub meet_link: Option<String>,
    /// The series' pasted link.
    pub room_meet_link: Option<String>,
    pub venue_changed_at: Option<DateTime<Utc>>,
    pub join_code: String,
    /// `PUT` only: the effective mode of a حلقة in progress changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switched: Option<bool>,
    /// AF-035: the source of the link in effect (the حلقة's own, else the
    /// series'), `pasted` | `google`; null without a link.
    pub meet_link_source: Option<String>,
    /// AF-035 (staff only, as this whole answer): the Meet room made by Afifa
    /// behind the link in effect, if one is not retired.
    pub meet_space: Option<super::meet_space::SpaceView>,
    /// AF-035 (after W1): «تنشئه عفيفة» would be accepted for the series'
    /// أميرة now ([`super::meet_space::create_offered`]).
    pub meet_create_offered: bool,
    /// `PUT` only (AF-035 fix pass 1, review 1): a switch of a running حلقة
    /// to a Meet room made by Afifa opened it, as the start answers say:
    /// `ok` | `failed` | `unmanaged`; null otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meet_open: Option<Option<&'static str>>,
}

#[derive(sqlx::FromRow)]
struct SessionVenueRow {
    room_id: Uuid,
    teacher_id: Uuid,
    room_name: String,
    status: String,
    session_venue: Option<String>,
    room_venue: String,
    delivery_mode: String,
    session_link: Option<String>,
    room_link: Option<String>,
    venue_changed_at: Option<DateTime<Utc>>,
    join_code: String,
    session_source: Option<String>,
    room_source: String,
}

async fn session_venue_row(db: &sqlx::PgPool, session_id: Uuid) -> ApiResult<Option<SessionVenueRow>> {
    sqlx::query_as(
        "SELECT s.room_id, r.teacher_id, r.name AS room_name, s.status::text AS status, s.venue AS session_venue, \
                r.venue AS room_venue, r.delivery_mode, NULLIF(btrim(s.meet_link), '') AS session_link, \
                NULLIF(btrim(r.meet_link), '') AS room_link, s.venue_changed_at, r.join_code, \
                s.meet_link_source AS session_source, r.meet_link_source AS room_source \
         FROM sessions s JOIN rooms r ON r.id = s.room_id WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_optional(db)
    .await
    .map_err(server_error)
}

impl SessionVenueRow {
    fn effective(&self, enabled: bool) -> &'static str {
        let venue = self.session_venue.as_deref().unwrap_or(self.room_venue.as_str());
        super::effective_venue(Some(venue), self.session_link.is_some() || self.room_link.is_some(), enabled)
    }

    /// The source of the link in effect (an own link without a source is a
    /// pasted one: AF-030 stored no source).
    fn link_source(&self) -> Option<String> {
        if self.session_link.is_some() {
            Some(
                self.session_source
                    .clone()
                    .unwrap_or_else(|| super::meet_space::SOURCE_PASTED.to_string()),
            )
        } else if self.room_link.is_some() {
            Some(self.room_source.clone())
        } else {
            None
        }
    }

    fn answer(
        self,
        session_id: Uuid,
        enabled: bool,
        switched: Option<bool>,
        meet_space: Option<super::meet_space::SpaceView>,
        meet_create_offered: bool,
    ) -> SessionVenueResponse {
        let meet_link_source = self.link_source();
        SessionVenueResponse {
            meet_link_source,
            meet_space,
            meet_create_offered,
            session_id,
            venue: self.effective(enabled).to_string(),
            status: self.status,
            venue_override: self.session_venue,
            meet_link: self.session_link,
            room_meet_link: self.room_link,
            venue_changed_at: self.venue_changed_at,
            join_code: crate::join_link::display(&self.join_code),
            switched,
            meet_open: None,
        }
    }
}

/// AF-035: the Meet room behind the link in effect of a حلقة.
async fn session_space_view(
    state: &AppState,
    row: &SessionVenueRow,
    session_id: Uuid,
) -> ApiResult<Option<super::meet_space::SpaceView>> {
    let own = row.session_link.is_some().then_some(session_id);
    if own.is_none() && row.room_link.is_none() {
        return Ok(None);
    }
    super::meet_space::current_view(&state.db, row.room_id, own)
        .await
        .map_err(server_error)
}

/// `GET /api/sessions/{id}/venue` (D3): the حلقة's override, its mode in
/// effect and both pasted links, for whoever manages its sessions or listens.
pub async fn get_session_venue(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(session_id): Path<Uuid>,
) -> ApiResult<Json<SessionVenueResponse>> {
    let row = session_venue_row(&state.db, session_id)
        .await?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "not_found"))?;
    require_venue_reader(&state, &auth, row.room_id, Permission::SessionsManage).await?;
    let enabled = crate::join_link::meet_delivery_enabled(&state.db).await.map_err(server_error)?;
    let space = session_space_view(&state, &row, session_id).await?;
    let offered = super::meet_space::create_offered(&state, row.teacher_id).await.map_err(server_error)?;
    Ok(Json(row.answer(session_id, enabled, None, space, offered)))
}

/// `PUT /api/sessions/{id}/venue`: the حلقة's own mode (D11) and link.
/// `apply_to_series` makes the choice the series' as well. A change of the
/// mode in effect while the حلقة is in progress is a switch (plan 4.3):
/// `venue_changed_at/by` are set, an audit row `session_venue_switched` is
/// written, `switched` is true, and [`crate::join_link::switch::after_switch`]
/// tells the room (and towards Meet stops the recording and closes the Afifa
/// room after the grace).
pub async fn set_session_venue(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(session_id): Path<Uuid>,
    Json(req): Json<SessionVenueRequest>,
) -> ApiResult<Json<SessionVenueResponse>> {
    let venue_change: Option<Option<String>> = match req.venue {
        None => None,
        Some(v) => {
            let v = v.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
            if let Some(v) = v.as_deref() {
                if v != VENUE_LIVEKIT && v != VENUE_MEET {
                    return Err(err(StatusCode::BAD_REQUEST, "invalid_venue"));
                }
            }
            Some(v)
        }
    };
    let row = session_venue_row(&state.db, session_id)
        .await?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "not_found"))?;
    // AF-019 phase 2: `permission_disabled` when her switch is off.
    authz::check_room(&state.db, auth.actor(), Permission::SessionsManage, row.teacher_id)
        .await
        .map_err(refused)?;
    let to_series = req.apply_to_series && matches!(venue_change, Some(Some(_)));
    if to_series {
        authz::check_room(&state.db, auth.actor(), Permission::RoomEdit, row.teacher_id)
            .await
            .map_err(refused)?;
    }
    if row.status == "completed" {
        return Err(err(StatusCode::BAD_REQUEST, "session_completed"));
    }
    let link = link_change(req.meet_link)?;
    let enabled = crate::join_link::meet_delivery_enabled(&state.db).await.map_err(server_error)?;

    // What is stored after this request.
    let (new_session_venue, new_room_venue, new_session_link, new_room_link) = if to_series {
        let v = venue_change.clone().flatten();
        // The series takes the choice and the حلقة follows it (its override
        // and own link are cleared). The series' link: the one given, else
        // its own, else the حلقة's own link (promoted), so the coming weeks
        // never end up on Meet without a link.
        let r_link = match &link {
            Some(l) => l.clone(),
            None => row.room_link.clone().or_else(|| row.session_link.clone()),
        };
        (None, v.unwrap_or_else(|| row.room_venue.clone()), None, r_link)
    } else {
        let s_venue = match &venue_change {
            Some(v) => v.clone(),
            None => row.session_venue.clone(),
        };
        let s_link = match &link {
            Some(l) => l.clone(),
            None => row.session_link.clone(),
        };
        (s_venue, row.room_venue.clone(), s_link, row.room_link.clone())
    };
    let chosen = new_session_venue.as_deref().unwrap_or(new_room_venue.as_str());
    let chose_meet = matches!(venue_change, Some(Some(ref v)) if v == VENUE_MEET);
    if chose_meet && chosen == VENUE_MEET {
        check_meet_allowed(&state, &row.delivery_mode, new_session_link.is_some() || new_room_link.is_some()).await?;
    }
    let before = row.effective(enabled);
    let after = super::effective_venue(
        Some(chosen),
        new_session_link.is_some() || new_room_link.is_some(),
        enabled,
    );
    let switched = row.status == "in_progress" && before != after;

    let mut tx = state.db.begin().await.map_err(server_error)?;
    sqlx::query("UPDATE sessions SET venue = $2, meet_link = $3 WHERE id = $1")
        .bind(session_id)
        .bind(&new_session_venue)
        .bind(&new_session_link)
        .execute(&mut *tx)
        .await
        .map_err(server_error)?;
    // AF-035: a pasted or cleared link of the حلقة's own retires the room
    // Afifa made for it, and the source follows the link. When the حلقة's
    // Google-made link becomes the series' (`apply_to_series` promotes it),
    // its room moves with it instead.
    let promoted_google = to_series
        && row.room_link.is_none()
        && new_room_link.is_some()
        && new_room_link == row.session_link
        && row.session_source.as_deref() == Some(super::meet_space::SOURCE_GOOGLE);
    let mut retired = Vec::new();
    if new_session_link != row.session_link {
        sqlx::query("UPDATE sessions SET meet_link_source = $2 WHERE id = $1")
            .bind(session_id)
            .bind(
                new_session_link
                    .as_ref()
                    .map(|_| super::meet_space::SOURCE_PASTED),
            )
            .execute(&mut *tx)
            .await
            .map_err(server_error)?;
        if promoted_google {
            sqlx::query(
                "UPDATE meet_spaces SET session_id = NULL WHERE room_id = $1 AND session_id = $2 AND state = 'active'",
            )
            .bind(row.room_id)
            .bind(session_id)
            .execute(&mut *tx)
            .await
            .map_err(server_error)?;
        } else {
            retired.extend(
                super::meet_space::retire_target(&mut tx, row.room_id, Some(session_id))
                    .await
                    .map_err(server_error)?,
            );
        }
    }
    let who = crate::audit::Who::from(&auth);
    let label = format!("{} / {}", row.room_name, session_id);
    if switched {
        sqlx::query("UPDATE sessions SET venue_changed_at = now(), venue_changed_by = $2 WHERE id = $1")
            .bind(session_id)
            .bind(auth.id)
            .execute(&mut *tx)
            .await
            .map_err(server_error)?;
        // Plan 4.3: the switch itself, by whom; mode values only (never the
        // Meet link).
        crate::audit::record(
            &mut tx,
            who,
            crate::audit::Action::SessionVenueSwitched,
            crate::audit::Target::session(session_id, &label),
            json!({ "from": before, "to": after, "apply_to_series": to_series }),
            crate::audit::known_ip(ip),
        )
        .await
        .map_err(server_error)?;
    }
    let session_link_changed = new_session_link != row.session_link;
    if new_session_venue != row.session_venue || session_link_changed {
        crate::audit::record(
            &mut tx,
            who,
            crate::audit::Action::VenueChanged,
            crate::audit::Target::session(session_id, &label),
            json!({ "scope": "session", "from": row.session_venue, "to": new_session_venue,
                    "link_changed": session_link_changed }),
            crate::audit::known_ip(ip),
        )
        .await
        .map_err(server_error)?;
    }
    if to_series {
        let room_link_changed = new_room_link != row.room_link;
        pin_running_sessions(
            &mut tx,
            row.room_id,
            Some(session_id),
            &row.room_venue,
            row.room_link.as_deref(),
            &row.room_source,
            &new_room_venue,
            new_room_link.as_deref(),
            enabled,
        )
        .await
        .map_err(server_error)?;
        sqlx::query("UPDATE rooms SET venue = $2 WHERE id = $1")
            .bind(row.room_id)
            .bind(&new_room_venue)
            .execute(&mut *tx)
            .await
            .map_err(server_error)?;
        if room_link_changed {
            // AF-035: the series takes a pasted link (or the حلقة's own,
            // promoted, with its source): its Google-made room, if any, is
            // retired.
            let source = if promoted_google {
                super::meet_space::SOURCE_GOOGLE
            } else {
                super::meet_space::SOURCE_PASTED
            };
            sqlx::query(
                "UPDATE rooms SET meet_link = $2, meet_link_set_by = $3, meet_link_set_at = now(), \
                 meet_link_source = $4 WHERE id = $1",
            )
            .bind(row.room_id)
            .bind(&new_room_link)
            .bind(auth.id)
            .bind(source)
            .execute(&mut *tx)
            .await
            .map_err(server_error)?;
            if !promoted_google {
                retired.extend(
                    super::meet_space::retire_target(&mut tx, row.room_id, None)
                        .await
                        .map_err(server_error)?,
                );
            }
        }
        if new_room_venue != row.room_venue || room_link_changed {
            crate::audit::record(
                &mut tx,
                who,
                crate::audit::Action::VenueChanged,
                crate::audit::Target::room(row.room_id, &row.room_name),
                json!({ "scope": "room", "from": row.room_venue, "to": new_room_venue,
                        "link_changed": room_link_changed }),
                crate::audit::known_ip(ip),
            )
            .await
            .map_err(server_error)?;
        }
    }
    sync::enqueue_room_sync(&mut *tx, row.room_id).await.map_err(server_error)?;
    tx.commit().await.map_err(server_error)?;
    super::meet_space::close_all(&state, &retired).await;

    let row = session_venue_row(&state.db, session_id)
        .await?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "not_found"))?;
    let mut meet_open = None;
    if switched {
        // Plan 4.3: tell the room, and towards Meet open a Google-made room
        // (AF-035 fix pass 1), stop the recording and close the Afifa room
        // after the grace (D8).
        let to = if after == VENUE_MEET {
            crate::join_link::Mode::GoogleMeet
        } else {
            crate::join_link::Mode::Livekit
        };
        meet_open =
            crate::join_link::switch::after_switch(&state, session_id, to, &row.join_code, row.venue_changed_at).await;
    }
    let space = session_space_view(&state, &row, session_id).await?;
    let offered = super::meet_space::create_offered(&state, row.teacher_id).await.map_err(server_error)?;
    let mut answer = row.answer(session_id, enabled, Some(switched), space, offered);
    answer.meet_open = Some(meet_open);
    Ok(Json(answer))
}

// ───────────────────────── join window, Meet start, attendance ─────────────────────────

/// Minutes before the start when joining opens. Same as the teacher's
/// "start session" button in the frontend (`canStartScheduledSession`).
pub const JOIN_OPENS_BEFORE_MIN: i64 = 15;
/// Minutes after the scheduled end when joining closes (D10).
pub const JOIN_CLOSES_AFTER_END_MIN: i64 = 30;

/// May a user open the Meet link now? Cancelled and completed sessions never;
/// a session in progress always; otherwise from 15 min before the start until
/// 30 min after the scheduled end.
pub fn join_window_open(now: DateTime<Utc>, scheduled_at: DateTime<Utc>, duration_minutes: i32, status: &str) -> bool {
    match status {
        "cancelled" | "completed" => false,
        "in_progress" => true,
        _ => {
            let opens = scheduled_at - Duration::minutes(JOIN_OPENS_BEFORE_MIN);
            let closes = scheduled_at
                + Duration::minutes(duration_minutes.max(0) as i64 + JOIN_CLOSES_AFTER_END_MIN);
            now >= opens && now <= closes
        }
    }
}

/// The teacher opening Meet starts the حلقة in Afifa (as `join-meet` did),
/// unless another of her sessions is still in progress. True when it started.
pub async fn start_meet_session<'e, E>(
    db: E,
    session_id: Uuid,
    teacher_id: Uuid,
) -> Result<bool, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let started = sqlx::query(
        "UPDATE sessions SET status = 'in_progress'::session_status \
         WHERE id = $1 AND status::text = 'scheduled' \
           AND NOT EXISTS (SELECT 1 FROM sessions s2 JOIN rooms r2 ON r2.id = s2.room_id \
                           WHERE r2.teacher_id = $2 AND s2.status::text = 'in_progress' AND s2.id <> $1)",
    )
    .bind(session_id)
    .bind(teacher_id)
    .execute(db)
    .await?
    .rows_affected();
    Ok(started > 0)
}

/// AF-030 (plan 6.1): a student's opening of the link on a Meet حلقة inside
/// its window. `join_clicks + 1`; the first one sets `attended`, `joined_at`
/// and the source `meet_click`; later ones never move `joined_at` and never
/// replace a source already there (`livekit`, a teacher's). The triggers of
/// migration 077 decide what a decided or confirmed sheet keeps.
pub async fn record_meet_opening<'e, E>(
    db: E,
    session_id: Uuid,
    student_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended, joined_at, join_clicks, attendance_source) \
         VALUES ($1, $2, true, $3, 1, 'meet_click') \
         ON CONFLICT (session_id, student_id) DO UPDATE SET \
           attended = CASE WHEN session_attendance.joined_at IS NULL THEN true ELSE session_attendance.attended END, \
           joined_at = COALESCE(session_attendance.joined_at, EXCLUDED.joined_at), \
           join_clicks = session_attendance.join_clicks + 1, \
           attendance_source = COALESCE(session_attendance.attendance_source, 'meet_click')",
    )
    .bind(session_id)
    .bind(student_id)
    .bind(now)
    .execute(db)
    .await?;
    Ok(())
}

/// AF-030 (plan 6.1): a student's opening of the link on an Afifa-room
/// حلقة inside its window: `join_clicks + 1` only (her arrival is written
/// when she really enters the room).
pub async fn record_room_opening<'e, E>(db: E, session_id: Uuid, student_id: Uuid) -> Result<(), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended, join_clicks) VALUES ($1, $2, false, 1) \
         ON CONFLICT (session_id, student_id) DO UPDATE SET join_clicks = session_attendance.join_clicks + 1",
    )
    .bind(session_id)
    .bind(student_id)
    .execute(db)
    .await?;
    Ok(())
}

/// `POST /api/sessions/{id}/join-meet`: removed by AF-030 (plan 7.2 row 14,
/// contract 2.5). Answers `410 {"error": "gone", "code": "gone"}` for one
/// release, for pages still open; joining is `POST /api/join/{code}`, which
/// records the opening and hands out the Meet address.
pub async fn join_meet(Path(_session_id): Path<Uuid>) -> (StatusCode, Json<Value>) {
    err(StatusCode::GONE, "gone")
}

/// AF-030 (plan 3.2, D7): the SQL condition (on `sessions s`) of a stuck
/// حلقة: `in_progress`, its scheduled end plus 30 minutes (`$1`) passed at
/// `$2`, and its room not held in the server's memory (`$3`).
const STUCK_WHERE: &str = "s.status::text = 'in_progress'      AND s.scheduled_at + make_interval(mins => GREATEST(s.duration_minutes, 0) + $1) < $2      AND NOT (s.id = ANY($3))";

/// Completes the stuck حلقات (all, or those of `only` that are still stuck),
/// then closes them like any end (`on_session_ended`). Returns their ids.
async fn complete_stuck(state: &AppState, now: DateTime<Utc>, only: Option<Vec<Uuid>>) -> Vec<Uuid> {
    let live: Vec<Uuid> = state.rooms.session_ids().await;
    let ids: Vec<Uuid> = match sqlx::query_scalar(&format!(
        "UPDATE sessions s SET status = 'completed'::session_status          WHERE {STUCK_WHERE} AND ($4::uuid[] IS NULL OR s.id = ANY($4)) RETURNING s.id"
    ))
    .bind(JOIN_CLOSES_AFTER_END_MIN as i32)
    .bind(now)
    .bind(&live)
    .bind(only)
    .fetch_all(&state.db)
    .await
    {
        Ok(ids) => ids,
        Err(e) => {
            tracing::warn!(error = %e, "stale session completion failed");
            return Vec::new();
        }
    };
    for sid in &ids {
        tracing::info!(session_id = %sid, "session auto-completed 30 minutes after its end (no live room)");
        // AF-039: the one end path (no summaries for this job, as before).
        crate::session_life::on_completed(state, *sid, crate::session_life::EndKind::Stale).await;
    }
    ids
}

/// AF-030 (plan 3.2, D7): a حلقة left `in_progress` must not capture the
/// join link. Completes, at once, every `in_progress` حلقة in either mode whose
/// scheduled end plus 30 minutes has passed at `now` and whose room is not
/// held in the server's memory (a حلقة running over time with its room in
/// memory is left to the idle job). Returns the completed ids. The job uses
/// [`StuckJob`], which waits one more run.
pub async fn complete_stale_sessions(state: &AppState, now: DateTime<Utc>) -> Vec<Uuid> {
    complete_stuck(state, now, None).await
}

/// The stuck-حلقة job between its runs (every minute). A حلقة is completed
/// only when it was already stuck on the previous run: a حلقة started late
/// (after its end plus 30 minutes) is stuck from the start, until the
/// أميرة's WebSocket puts its room in memory; this gives her a minute or two
/// to arrive (B1's known risk).
#[derive(Debug, Default)]
pub struct StuckJob {
    seen: std::collections::HashSet<Uuid>,
}

impl StuckJob {
    /// One run at `now`. Returns the completed ids.
    pub async fn run(&mut self, state: &AppState, now: DateTime<Utc>) -> Vec<Uuid> {
        let live: Vec<Uuid> = state.rooms.session_ids().await;
        let candidates: Vec<Uuid> = match sqlx::query_scalar(&format!("SELECT s.id FROM sessions s WHERE {STUCK_WHERE}"))
            .bind(JOIN_CLOSES_AFTER_END_MIN as i32)
            .bind(now)
            .bind(&live)
            .fetch_all(&state.db)
            .await
        {
            Ok(ids) => ids,
            Err(e) => {
                tracing::warn!(error = %e, "stale session lookup failed");
                return Vec::new();
            }
        };
        let due: Vec<Uuid> = candidates.iter().copied().filter(|id| self.seen.contains(id)).collect();
        let done = if due.is_empty() {
            Vec::new()
        } else {
            complete_stuck(state, now, Some(due)).await
        };
        self.seen = candidates.into_iter().filter(|id| !done.contains(id)).collect();
        done
    }
}

// ───────────────────────── admin ─────────────────────────

#[derive(Serialize, sqlx::FromRow)]
pub struct FailedJob {
    pub id: Uuid,
    pub kind: String,
    pub organizer_id: Uuid,
    pub organizer_name: Option<String>,
    pub attempts: i32,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
pub struct AdminGoogleResponse {
    pub sign_in_enabled: bool,
    pub calendar_enabled: bool,
    pub meet_enabled: bool,
    /// Names of settings that are missing while `GOOGLE_CALENDAR_ENABLED` is on (never values).
    pub missing_settings: Vec<&'static str>,
    pub queue_length: i64,
    pub failed_jobs: i64,
    pub recent_failed: Vec<FailedJob>,
    pub connected_teachers: i64,
    pub credentials_in_error: i64,
    pub paused_teachers: i64,
    /// Users who ever granted the calendar scope (Google's unverified-app cap is 100).
    pub lifetime_grants: i64,
    pub last_quota_exceeded_at: Option<DateTime<Utc>>,
    /// AF-035: the Meet API can be used (client ID, secret and key present).
    pub meet_api_ready: bool,
    /// AF-035: users holding a working connection with the Meet permission.
    pub meet_connected: i64,
    /// AF-035 (plan 5.7): users who ever granted any Google permission, of
    /// Google's 100, with the thresholds.
    pub grants: super::grants::GrantsCard,
    /// AF-035: the test accounts of `meet_auto_mode` / `calendar_sync_mode`.
    pub testers: Vec<TesterRow>,
    /// AF-035 (plan 6): events Google gave a Meet conference that Afifa cleared.
    pub calendar_meet_cleared: i64,
    /// AF-035: Meet rooms made by Afifa, by state.
    pub meet_spaces: super::meet_space::SpaceCounts,
}

/// AF-035: one test account on the admin card.
#[derive(Serialize, sqlx::FromRow)]
pub struct TesterRow {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub role: String,
}

async fn tester_rows(db: &sqlx::PgPool) -> Result<Vec<TesterRow>, sqlx::Error> {
    let ids = super::settings::testers(db).await?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_as(
        "SELECT u.id, u.name, u.email, u.role::text AS role FROM unnest($1::uuid[]) WITH ORDINALITY AS t(id, n) \
         JOIN users u ON u.id = t.id ORDER BY t.n",
    )
    .bind(&ids)
    .fetch_all(db)
    .await
}

/// `GET /api/admin/google`
pub async fn admin_google(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> ApiResult<Json<AdminGoogleResponse>> {
    require(&auth, Permission::GoogleAdmin)?;
    let cfg = &state.config.google;
    let mut missing = Vec::new();
    if cfg.calendar_enabled {
        if cfg.client_id.is_none() {
            missing.push("GOOGLE_CLIENT_ID");
        }
        if cfg.client_secret.is_none() {
            missing.push("GOOGLE_CLIENT_SECRET");
        }
        if cfg.token_key.is_none() {
            missing.push("GOOGLE_TOKEN_KEY");
        }
    }
    let (queue_length, failed_jobs): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*) FILTER (WHERE status IN ('queued', 'running'))::bigint, \
                COUNT(*) FILTER (WHERE status = 'failed')::bigint FROM calendar_sync_jobs",
    )
    .fetch_one(&state.db)
    .await
    .map_err(server_error)?;
    // AF-035: `connected_teachers` counts calendar connections; Meet ones
    // are `meet_connected` (one credential may carry both).
    let (connected, in_error, paused, last_quota, meet_connected): (i64, i64, i64, Option<DateTime<Utc>>, i64) =
        sqlx::query_as(
            "SELECT COUNT(*) FILTER (WHERE status = 'active' AND (' ' || scopes || ' ') LIKE '% ' || $1 || ' %')::bigint, \
                    COUNT(*) FILTER (WHERE status = 'error')::bigint, \
                    COUNT(*) FILTER (WHERE paused_until > now())::bigint, \
                    MAX(last_quota_exceeded_at), \
                    COUNT(*) FILTER (WHERE status = 'active' AND (' ' || scopes || ' ') LIKE '% ' || $2 || ' %')::bigint \
             FROM google_credentials",
        )
        .bind(super::config::CALENDAR_SCOPE)
        .bind(super::config::MEET_SCOPE)
        .fetch_one(&state.db)
        .await
        .map_err(server_error)?;
    let settings = super::settings::load(&state.db)
        .await
        .map_err(server_error)?;
    let grants_count = super::grants::count(&state.db)
        .await
        .map_err(server_error)?;
    let cleared =
        crate::app_settings::get_i64(&state.db, super::settings::CALENDAR_MEET_CLEARED_KEY, 0)
            .await
            .map_err(server_error)?;
    let testers = tester_rows(&state.db).await.map_err(server_error)?;
    let meet_spaces = super::meet_space::counts(&state.db)
        .await
        .map_err(server_error)?;
    let lifetime: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM google_calendar_grants")
        .fetch_one(&state.db)
        .await
        .map_err(server_error)?;
    let recent_failed: Vec<FailedJob> = sqlx::query_as(
        "SELECT j.id, j.kind, j.organizer_id, u.name AS organizer_name, j.attempts, j.last_error, \
                j.created_at, j.finished_at \
         FROM calendar_sync_jobs j LEFT JOIN users u ON u.id = j.organizer_id \
         WHERE j.status = 'failed' ORDER BY j.created_at DESC LIMIT 20",
    )
    .fetch_all(&state.db)
    .await
    .map_err(server_error)?;
    Ok(Json(AdminGoogleResponse {
        sign_in_enabled: state.config.google_client_id.is_some(),
        calendar_enabled: cfg.calendar_ready(),
        // AF-030: the Meet line reads the admin switch `meet_delivery_enabled`.
        meet_enabled: crate::join_link::meet_delivery_enabled(&state.db).await.map_err(server_error)?,
        missing_settings: missing,
        queue_length,
        failed_jobs,
        recent_failed,
        connected_teachers: connected,
        credentials_in_error: in_error,
        paused_teachers: paused,
        lifetime_grants: lifetime,
        last_quota_exceeded_at: last_quota,
        meet_api_ready: cfg.meet_api_ready(),
        meet_connected,
        grants: super::grants::GrantsCard::new(grants_count, settings.google_cap_guard_lifted),
        testers,
        calendar_meet_cleared: cleared,
        meet_spaces,
    }))
}

#[derive(Deserialize)]
pub struct TestersRequest {
    pub user_ids: Vec<Uuid>,
}

/// `PUT /api/admin/google/testers` `{user_ids: [...]}` (the super admin):
/// replaces the list of test accounts used by both switches in the
/// `testers` position. Unknown ids: `400 unknown_user`, nothing written.
/// Answers the list as the admin card shows it.
pub async fn admin_set_testers(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<TestersRequest>,
) -> ApiResult<Json<Value>> {
    require(&auth, Permission::GoogleAdmin)?;
    require(&auth, Permission::AppSettings)?;
    if req.user_ids.len() > 200 {
        return Err(err(StatusCode::BAD_REQUEST, "too_many_testers"));
    }
    let known: i64 =
        sqlx::query_scalar("SELECT COUNT(DISTINCT id)::bigint FROM users WHERE id = ANY($1)")
            .bind(&req.user_ids)
            .fetch_one(&state.db)
            .await
            .map_err(server_error)?;
    let distinct = req
        .user_ids
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len() as i64;
    if known != distinct {
        return Err(err(StatusCode::BAD_REQUEST, "unknown_user"));
    }
    super::settings::set_testers(&state.db, &auth, ip, &req.user_ids)
        .await
        .map_err(server_error)?;
    let testers = tester_rows(&state.db).await.map_err(server_error)?;
    Ok(Json(json!({ "testers": testers })))
}

/// `POST /api/admin/google/jobs/{id}/retry`: put a failed job back in the queue.
pub async fn admin_retry_job(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(job_id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    require(&auth, Permission::GoogleAdmin)?;
    let r = sqlx::query(
        "UPDATE calendar_sync_jobs SET status = 'queued', attempts = 0, run_after = now(), \
         last_error = NULL, finished_at = NULL, locked_at = NULL \
         WHERE id = $1 AND status IN ('failed', 'skipped')",
    )
    .bind(job_id)
    .execute(&state.db)
    .await;
    match r {
        Ok(done) if done.rows_affected() == 1 => Ok(Json(json!({ "id": job_id, "status": "queued" }))),
        Ok(_) => {
            let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM calendar_sync_jobs WHERE id = $1)")
                .bind(job_id)
                .fetch_one(&state.db)
                .await
                .map_err(server_error)?;
            if exists {
                Err(err(StatusCode::CONFLICT, "job_not_failed"))
            } else {
                Err(err(StatusCode::NOT_FOUND, "not_found"))
            }
        }
        // The same target is already queued: nothing to do.
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23505") => {
            Ok(Json(json!({ "id": job_id, "status": "already_queued" })))
        }
        Err(e) => Err(server_error(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2027, 1, 4, h, m, 0).unwrap()
    }

    #[test]
    fn join_window_opens_15_minutes_before_and_closes_30_after_end() {
        let start = at(15, 0);
        assert!(!join_window_open(at(14, 44), start, 60, "scheduled"));
        assert!(join_window_open(at(14, 45), start, 60, "scheduled"));
        assert!(join_window_open(at(15, 59), start, 60, "scheduled"));
        assert!(join_window_open(at(16, 30), start, 60, "scheduled"));
        assert!(!join_window_open(at(16, 31), start, 60, "scheduled"));
    }

    #[test]
    fn join_window_follows_status() {
        let start = at(15, 0);
        assert!(join_window_open(at(10, 0), start, 60, "in_progress"));
        assert!(!join_window_open(at(15, 10), start, 60, "cancelled"));
        assert!(!join_window_open(at(15, 10), start, 60, "completed"));
    }
}
