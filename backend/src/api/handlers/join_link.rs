// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-030: the join link of a series (`/j/<code>`; plan 3, 6.1, 9; build
//! notes, contract 2.1 and 2.2).
//!
//! - `POST /api/join/{code}` (signed in): resolves the حلقة the link means
//!   now ([`crate::join_link::resolver`]), writes one row of
//!   `join_link_hits`, records the student's opening as attendance when due,
//!   and answers where to go. `{"start": true}` lets the series' أميرة start
//!   a scheduled Meet حلقة (D1). 20 calls a minute per user.
//! - `GET /api/join/{code}/status`: the same answer, read only (no row, no
//!   attendance, never the Meet address). The waiting screens poll it.
//! - `GET /api/rooms/{id}/join-link` (staff and approved students) and
//!   `POST /api/rooms/{id}/join-link/regenerate` (the admin).
//!
//! Refusals carry nothing but their code, so codes cannot be used to look
//! series up: 403 `not_enrolled` (no seat, a pending or rejected request,
//! another أميرة, a مشرفة out of scope), 404 `unknown_link`, 429
//! `rate_limited`.

use std::collections::HashSet;
use std::time::Instant;

use axum::{
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::AppState;
use crate::authz::{self, Actor, LiveRole, Permission};
use crate::join_link::resolver::{self, Pick, Slot};
use crate::join_link::{self, Mode};

/// `POST /api/join/{code}` calls allowed per user in a minute.
pub const POSTS_PER_MINUTE: usize = 20;

/// How far back the sessions of a series are read: today's (in any zone)
/// and every later one; a حلقة in progress is read whatever its date.
const LOOKBACK_HOURS: i64 = 48;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/join/{code}", post(join))
        .route("/api/join/{code}/status", get(join_status))
        .route("/api/rooms/{id}/join-link", get(get_join_link))
        .route(
            "/api/rooms/{id}/join-link/regenerate",
            post(regenerate_join_link),
        )
}

/// A bare refusal: `{"error": code, "code": code}` and nothing else.
fn bare(status: StatusCode, code: &'static str) -> Response {
    (status, Json(json!({ "error": code, "code": code }))).into_response()
}

/// Why the link gave nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// 404 `unknown_link`: not a code, or no series has it (any more).
    UnknownLink,
    /// 403 `not_enrolled`: the series exists but the user has no right to it.
    NotEnrolled,
    /// 500.
    Server,
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        match self {
            Refusal::UnknownLink => bare(StatusCode::NOT_FOUND, "unknown_link"),
            Refusal::NotEnrolled => bare(StatusCode::FORBIDDEN, "not_enrolled"),
            Refusal::Server => bare(StatusCode::INTERNAL_SERVER_ERROR, "server_error"),
        }
    }
}

fn server<E: std::fmt::Display>(e: E) -> Refusal {
    tracing::error!(error = %e, "join link failed");
    Refusal::Server
}

/// The picked حلقة in the answer.
#[derive(Debug, Clone, Serialize)]
pub struct JoinSession {
    pub id: Uuid,
    pub title: Option<String>,
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: i32,
    pub status: String,
    /// The series' IANA zone.
    pub timezone: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct JoinNext {
    pub id: Uuid,
    pub scheduled_at: DateTime<Utc>,
    pub timezone: String,
}

/// The answer of `POST /api/join/{code}` and of its status call (contract 2.1).
#[derive(Debug, Clone, Serialize)]
pub struct JoinAnswer {
    /// `enter` | `wait_start` | `not_open` | `ended` | `cancelled` | `none` | `in_person`.
    pub state: &'static str,
    /// The mode in effect for the picked حلقة; null for `none`.
    pub mode: Option<&'static str>,
    /// `student` | `teacher` | `observer`.
    pub relation: &'static str,
    pub series_title: String,
    pub session: Option<JoinSession>,
    /// `not_open`: 15 minutes before the start.
    pub opens_at: Option<DateTime<Utc>>,
    /// `ended` and `cancelled`: the next scheduled حلقة.
    pub next: Option<JoinNext>,
    /// `in_person`: where.
    pub place_name: Option<String>,
    /// The Meet address: only in `POST`, only for `enter` on Meet (and for
    /// the أميرة once she asked to start).
    pub url: Option<String>,
    /// The أميرة, a scheduled Meet حلقة in its window: the page offers
    /// «ابدئي الحلقة وانتقلي إلى Google Meet».
    pub needs_start: bool,
    /// She asked to start (`{"start": true}`) and the حلقة did not start
    /// (review L3): `session_already_in_progress` (another of her حلقات is
    /// still running; the Meet address is still given so the class can go
    /// on) or `permission_disabled` (her switch to run حلقات is off).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_refused: Option<&'static str>,
    /// AF-039: her start completed a forgotten حلقة of hers (past its
    /// scheduled end): `{id, title, scheduled_at}`; null otherwise.
    pub ended_previous: Option<crate::session_life::EndedPrevious>,
    /// AF-035: her start opened the حلقة's Meet room made by Afifa: `ok` |
    /// `failed` | `unmanaged`; null otherwise (no start, or not such a room).
    pub meet_open: Option<&'static str>,
    /// AF-035 (plan 5.8 point 6): a student on a Meet حلقة whose link in
    /// effect Afifa made in Google: the e-mail of her Afifa account, the one
    /// to use in Google (`join.sameAccount`); the Meet address she is given
    /// carries it as Google's `authuser` hint. Absent for a pasted link
    /// (fix pass 1, review 4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub same_account_email: Option<String>,
    /// Staff only (`teacher`, `observer`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_id: Option<Uuid>,
    /// Staff only: may change the mode (`RoomEdit` or `SessionsManage`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_manage: Option<bool>,
}

#[derive(Deserialize, Default)]
struct JoinBody {
    #[serde(default)]
    start: bool,
}

#[derive(sqlx::FromRow)]
struct RoomRow {
    id: Uuid,
    name: String,
    timezone: String,
    delivery_mode: String,
    venue: String,
    meet_link: Option<String>,
    /// `pasted` | `google` (AF-035).
    meet_link_source: Option<String>,
    is_active: bool,
    place_name: Option<String>,
}

#[derive(sqlx::FromRow)]
struct SessionRow {
    id: Uuid,
    title: Option<String>,
    scheduled_at: DateTime<Utc>,
    duration_minutes: i32,
    status: String,
    venue: Option<String>,
    meet_link: Option<String>,
    /// `pasted` | `google` | null (AF-035).
    meet_link_source: Option<String>,
    place_name: Option<String>,
}

impl SessionRow {
    fn slot(&self) -> Slot {
        Slot {
            id: self.id,
            scheduled_at: self.scheduled_at,
            duration_minutes: self.duration_minutes,
            status: resolver::Status::parse(&self.status),
        }
    }
}

fn relation_key(role: Option<LiveRole>) -> &'static str {
    match role {
        Some(LiveRole::Teacher) => "teacher",
        Some(LiveRole::Observer) => "observer",
        Some(LiveRole::Student) => "student",
        None => "none",
    }
}

/// The state of the answer from the rule that picked the حلقة and its mode.
fn state_of(pick: Pick, mode: Option<Mode>) -> &'static str {
    match (pick, mode) {
        (Pick::Nothing, _) => "none",
        (Pick::Ended, _) => "ended",
        (Pick::Cancelled, _) => "cancelled",
        (Pick::InProgress | Pick::InWindow | Pick::NotOpen, Some(Mode::InPerson)) => "in_person",
        (Pick::NotOpen, _) => "not_open",
        (Pick::InProgress, _) => "enter",
        (Pick::InWindow, Some(Mode::GoogleMeet)) => "enter",
        (Pick::InWindow, Some(Mode::Livekit) | None) => "wait_start",
    }
}

#[allow(clippy::too_many_arguments)]
async fn log_hit<'e, E>(
    db: E,
    room_id: Uuid,
    session_id: Option<Uuid>,
    user_id: Uuid,
    relation: &str,
    mode: Option<&str>,
    outcome: &str,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query(
        "INSERT INTO join_link_hits (room_id, session_id, user_id, relation, mode, outcome, hit_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(room_id)
    .bind(session_id)
    .bind(user_id)
    .bind(relation)
    .bind(mode)
    .bind(outcome)
    .bind(now)
    .execute(db)
    .await?;
    Ok(())
}

/// Opens the link of `raw_code` for `actor` at `now`. `write`: the `POST`
/// (log row, attendance, `start`, the Meet address); otherwise the read-only
/// status. The HTTP handlers pass the real clock; tests move it.
#[allow(clippy::too_many_arguments)]
pub async fn open_link(
    state: &AppState,
    actor: Actor,
    actor_role_key: &str,
    raw_code: &str,
    write: bool,
    start: bool,
    now: DateTime<Utc>,
) -> Result<JoinAnswer, Refusal> {
    let code = join_link::normalize_code(raw_code).ok_or(Refusal::UnknownLink)?;
    let room: Option<RoomRow> = sqlx::query_as(
        "SELECT r.id, r.name, r.timezone, r.delivery_mode, r.venue, NULLIF(btrim(r.meet_link), '') AS meet_link, \
                r.meet_link_source, r.is_active, (SELECT p.name_ar FROM places p WHERE p.id = r.place_id) AS place_name \
         FROM rooms r WHERE r.join_code = $1",
    )
    .bind(&code)
    .fetch_optional(&state.db)
    .await
    .map_err(server)?;
    let room = room.ok_or(Refusal::UnknownLink)?;

    // Who she is to this series: the أميرة (also an admin teaching her own
    // halaqah), an observer (the admin, a مشرفة in scope), a student with an
    // approved seat; anyone else gets the stranger's answer (also a مشرفة
    // out of scope: no 404 that would tell the series exists).
    let access = authz::room_relation(&state.db, actor, room.id)
        .await
        .map_err(|_| Refusal::Server)?
        .ok_or(Refusal::UnknownLink)?;
    let role = access.live_ws_role(actor);
    let relation = relation_key(role);
    let Some(role) = role else {
        if write {
            log_hit(
                &state.db,
                room.id,
                None,
                actor.id,
                relation,
                None,
                "not_enrolled",
                now,
            )
            .await
            .map_err(server)?;
        }
        return Err(Refusal::NotEnrolled);
    };

    let sessions: Vec<SessionRow> = sqlx::query_as(
        "SELECT s.id, s.title, s.scheduled_at, s.duration_minutes, s.status::text AS status, s.venue, \
                NULLIF(btrim(s.meet_link), '') AS meet_link, s.meet_link_source, \
                (SELECT p.name_ar FROM places p WHERE p.id = s.place_id) AS place_name \
         FROM sessions s \
         WHERE s.room_id = $1 AND (s.status::text = 'in_progress' OR s.scheduled_at >= $2)",
    )
    .bind(room.id)
    .bind(now - Duration::hours(LOOKBACK_HOURS))
    .fetch_all(&state.db)
    .await
    .map_err(server)?;
    let tz = crate::timezone::parse_tz(&room.timezone);
    let live: HashSet<Uuid> = state.rooms.session_ids().await.into_iter().collect();
    let slots: Vec<Slot> = sessions.iter().map(SessionRow::slot).collect();
    // An archived series has nothing to join.
    let resolution = if room.is_active {
        resolver::resolve(&slots, now, tz, &live)
    } else {
        resolver::Resolution {
            pick: Pick::Nothing,
            session: None,
            next: None,
        }
    };
    let picked: Option<&SessionRow> = resolution
        .session
        .and_then(|slot| sessions.iter().find(|s| s.id == slot.id));

    let delivery_enabled = join_link::meet_delivery_enabled(&state.db)
        .await
        .map_err(server)?;
    let mode: Option<Mode> = picked.map(|s| {
        let venue = s.venue.as_deref().unwrap_or(room.venue.as_str());
        let has_link = s.meet_link.is_some() || room.meet_link.is_some();
        join_link::mode_in_effect(
            Some(room.delivery_mode.as_str()),
            Some(venue),
            has_link,
            delivery_enabled,
        )
    });
    // AF-035 (plan 5.8 point 2): in a Meet room Afifa still manages, a
    // student waits on Afifa's page until the أميرة starts (the room is
    // closed until then). A pasted link and a room Afifa no longer manages
    // keep AF-030's answer; the أميرة and observers keep theirs (D1 of W1).
    let managed_wait = match picked {
        Some(s)
            if role == LiveRole::Student
                && resolution.pick == Pick::InWindow
                && mode == Some(Mode::GoogleMeet) =>
        {
            crate::google::meet_life::is_managed(&state.db, s.id)
                .await
                .map_err(server)?
        }
        _ => false,
    };
    let answer_state = if managed_wait {
        "wait_start"
    } else {
        state_of(resolution.pick, mode)
    };
    let mut status = picked.map(|s| s.status.clone());
    // AF-035 (plan 5.8 point 6): the student's own account, on Meet answers
    // whose link in effect Afifa made in Google (managed or not). Fix pass
    // 1 (review 4): AF-030's pasted links are answered exactly as before,
    // without the line and without Google's `authuser` hint, until live
    // test T9 decides on the hint.
    let google_made = picked.is_some_and(|s| {
        let source = match s.meet_link {
            Some(_) => s.meet_link_source.as_deref(),
            None if room.meet_link.is_some() => room.meet_link_source.as_deref(),
            None => None,
        };
        source == Some(crate::google::meet_space::SOURCE_GOOGLE)
    });
    let same_account_email: Option<String> =
        if role == LiveRole::Student && mode == Some(Mode::GoogleMeet) && google_made {
            sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
                .bind(actor.id)
                .fetch_optional(&state.db)
                .await
                .map_err(server)?
        } else {
            None
        };

    let is_meet_enter = answer_state == "enter" && mode == Some(Mode::GoogleMeet);
    let scheduled = status.as_deref() == Some("scheduled");
    let teacher_meet_scheduled = role == LiveRole::Teacher && is_meet_enter && scheduled;
    let start_now = write && start && teacher_meet_scheduled && access.may(Permission::SessionRun);
    let needs_start = teacher_meet_scheduled && !start_now;
    let mut start_refused =
        (write && start && teacher_meet_scheduled && !start_now).then_some("permission_disabled");
    let url = if write && is_meet_enter && !needs_start {
        picked
            .and_then(|s| s.meet_link.as_deref().or(room.meet_link.as_deref()))
            .and_then(|l| join_link::meet_link::normalize(l).ok())
            .map(|l| match same_account_email.as_deref() {
                Some(email) => with_account_hint(&l, email),
                None => l,
            })
    } else {
        None
    };

    let mut started = false;
    let mut auto_ended: Vec<crate::session_life::AutoEnded> = Vec::new();
    if write {
        let mut tx = state.db.begin().await.map_err(server)?;
        if start_now {
            if let Some(s) = picked {
                // AF-039: the start takes the أميرة's lock (as the session
                // PUT does) and completes her forgotten حلقات first; one
                // still inside its time refuses the start as before.
                crate::session_life::lock_teacher(&mut tx, access.teacher_id)
                    .await
                    .map_err(server)?;
                let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
                    .bind(actor.id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(server)?;
                let who = crate::audit::Who::User {
                    id: actor.id,
                    email: &email,
                    role: actor.role,
                };
                let check = crate::session_life::clear_for_start(
                    &mut tx,
                    &state.rooms,
                    access.teacher_id,
                    s.id,
                    who,
                    now,
                )
                .await
                .map_err(server)?;
                started = match check {
                    crate::session_life::StartCheck::Busy { .. } => false,
                    crate::session_life::StartCheck::Clear { ended } => {
                        auto_ended = ended;
                        crate::google::handlers::start_meet_session(&mut *tx, s.id, access.teacher_id)
                            .await
                            .map_err(server)?
                    }
                };
                if started {
                    // AF-035: every start writes its moment.
                    crate::session_life::mark_started(&mut tx, s.id, now)
                        .await
                        .map_err(server)?;
                }
                if started {
                    status = Some("in_progress".to_string());
                } else {
                    start_refused = Some("session_already_in_progress");
                }
            }
        }
        // Attendance (plan 6.1): a student with an approved seat, inside the
        // window (`enter`, `wait_start`), never for حضوري or staff.
        if role == LiveRole::Student && matches!(answer_state, "enter" | "wait_start") {
            if let Some(s) = picked {
                match mode {
                    Some(Mode::GoogleMeet) => {
                        crate::google::handlers::record_meet_opening(&mut *tx, s.id, actor.id, now)
                            .await
                            .map_err(server)?
                    }
                    Some(Mode::Livekit) => {
                        crate::google::handlers::record_room_opening(&mut *tx, s.id, actor.id)
                            .await
                            .map_err(server)?
                    }
                    Some(Mode::InPerson) | None => {}
                }
            }
        }
        log_hit(
            &mut *tx,
            room.id,
            picked.map(|s| s.id),
            actor.id,
            relation,
            mode.map(Mode::key),
            answer_state,
            now,
        )
        .await
        .map_err(server)?;
        tx.commit().await.map_err(server)?;
    }
    crate::session_life::after_auto_completed(state, &auto_ended).await;
    // AF-035: her start opens the Meet room Afifa made (students waiting on
    // Afifa's page are let through by the start itself).
    let meet_open = match picked {
        Some(s) if started => crate::session_life::after_start(state, s.id, now).await,
        _ => None,
    };
    if started {
        crate::services::product_events::track(
            &state.db,
            "session_started",
            Some(actor.id),
            Some(actor_role_key),
            json!({ "session_id": picked.map(|s| s.id), "room_id": room.id, "venue": join_link::VENUE_MEET, "via": "join_link" }),
        )
        .await;
    }

    let staff = matches!(role, LiveRole::Teacher | LiveRole::Observer);
    Ok(JoinAnswer {
        state: answer_state,
        mode: mode.map(Mode::key),
        relation,
        series_title: room.name.clone(),
        session: picked.map(|s| JoinSession {
            id: s.id,
            title: s.title.clone(),
            scheduled_at: s.scheduled_at,
            duration_minutes: s.duration_minutes,
            status: status.clone().unwrap_or_else(|| s.status.clone()),
            timezone: room.timezone.clone(),
        }),
        opens_at: (answer_state == "not_open")
            .then(|| resolution.session.map(|s| s.opens_at()))
            .flatten(),
        next: if matches!(answer_state, "ended" | "cancelled") {
            resolution.next.map(|n| JoinNext {
                id: n.id,
                scheduled_at: n.scheduled_at,
                timezone: room.timezone.clone(),
            })
        } else {
            None
        },
        place_name: if answer_state == "in_person" {
            picked
                .and_then(|s| s.place_name.clone())
                .or(room.place_name.clone())
        } else {
            None
        },
        url,
        needs_start,
        start_refused,
        ended_previous: crate::session_life::ended_previous(&auto_ended),
        meet_open,
        same_account_email,
        room_id: staff.then_some(room.id),
        can_manage: staff
            .then(|| access.may(Permission::RoomEdit) || access.may(Permission::SessionsManage)),
    })
}

/// AF-035 (plan 5.8 point 6): Google's account hint on a Meet address:
/// `authuser=<e-mail>`, URL-encoded, after `?` or `&` as the address needs.
pub fn with_account_hint(url: &str, email: &str) -> String {
    match reqwest::Url::parse(url) {
        Ok(mut u) => {
            u.query_pairs_mut().append_pair("authuser", email);
            u.to_string()
        }
        Err(_) => url.to_string(),
    }
}

/// `POST /api/join/{code}`, body `{}` or `{"start": true}` (optional).
pub async fn join(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(code): Path<String>,
    body: Bytes,
) -> Response {
    let key = auth.id.to_string();
    let now_i = Instant::now();
    if state.join_limiter.blocked_at(&key, now_i) {
        return bare(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    }
    state.join_limiter.record_at(&key, now_i);
    let body: JoinBody = if body.iter().all(u8::is_ascii_whitespace) {
        JoinBody::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(b) => b,
            Err(_) => return bare(StatusCode::BAD_REQUEST, "invalid_body"),
        }
    };
    match open_link(
        &state,
        auth.actor(),
        auth.role.key(),
        &code,
        true,
        body.start,
        Utc::now(),
    )
    .await
    {
        Ok(answer) => Json(answer).into_response(),
        Err(r) => r.into_response(),
    }
}

/// `GET /api/join/{code}/status`: read only.
pub async fn join_status(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(code): Path<String>,
) -> Response {
    match open_link(
        &state,
        auth.actor(),
        auth.role.key(),
        &code,
        false,
        false,
        Utc::now(),
    )
    .await
    {
        Ok(answer) => Json(answer).into_response(),
        Err(r) => r.into_response(),
    }
}

/// `GET /api/rooms/{id}/join-link` and the regenerate answer.
#[derive(Debug, Serialize)]
pub struct JoinLinkAnswer {
    /// Stored form, `k7m2p9xd`.
    pub code: String,
    /// `k7m2-p9xd`.
    pub display: String,
    pub url: String,
}

fn link_answer(state: &AppState, code: &str) -> JoinLinkAnswer {
    JoinLinkAnswer {
        code: code.to_string(),
        display: join_link::display(code),
        url: join_link::url(&state.config.public_base_url, code),
    }
}

fn refused_status(status: StatusCode) -> Response {
    match status {
        StatusCode::NOT_FOUND => bare(StatusCode::NOT_FOUND, "not_found"),
        StatusCode::INTERNAL_SERVER_ERROR => {
            bare(StatusCode::INTERNAL_SERVER_ERROR, "server_error")
        }
        _ => bare(StatusCode::FORBIDDEN, "forbidden"),
    }
}

/// `GET /api/rooms/{id}/join-link`: the series' staff and its approved
/// students (404 for a مشرفة out of scope, 403 for the others).
pub async fn get_join_link(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Response {
    let access = match authz::room_relation(&state.db, auth.actor(), room_id).await {
        Ok(Some(a)) => a,
        Ok(None) => return bare(StatusCode::NOT_FOUND, "not_found"),
        Err(s) => return refused_status(s),
    };
    if !access.sees_join_code() {
        return refused_status(access.refusal());
    }
    let code: Option<String> = match sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(c) => c,
        Err(e) => return server(e).into_response(),
    };
    match code {
        Some(code) => Json(link_answer(&state, &code)).into_response(),
        None => bare(StatusCode::NOT_FOUND, "not_found"),
    }
}

/// `POST /api/rooms/{id}/join-link/regenerate` (the admin, D: only she
/// replaces a code; `ShareLinksAll`, the right to revoke anyone's link): a new
/// code, an audit row, and the calendar re-synced (the event carries the link).
pub async fn regenerate_join_link(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(room_id): Path<Uuid>,
) -> Response {
    if authz::require(auth.actor(), Permission::ShareLinksAll).is_err() {
        return bare(StatusCode::FORBIDDEN, "forbidden");
    }
    let result: Result<Option<String>, sqlx::Error> = async {
        let mut tx = state.db.begin().await?;
        let old: Option<(String, String)> =
            sqlx::query_as("SELECT join_code, name FROM rooms WHERE id = $1 FOR UPDATE")
                .bind(room_id)
                .fetch_optional(&mut *tx)
                .await?;
        let Some((old_code, name)) = old else {
            return Ok(None);
        };
        // A collision with another series is drawn again (31^8 codes).
        let mut new_code = None;
        for _ in 0..5 {
            let candidate: String = sqlx::query_scalar("SELECT afifa_new_join_code()")
                .fetch_one(&mut *tx)
                .await?;
            let taken: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM rooms WHERE join_code = $1)")
                    .bind(&candidate)
                    .fetch_one(&mut *tx)
                    .await?;
            if !taken {
                new_code = Some(candidate);
                break;
            }
        }
        let new_code = new_code.ok_or_else(|| sqlx::Error::Protocol("no free join code".into()))?;
        sqlx::query("UPDATE rooms SET join_code = $2 WHERE id = $1")
            .bind(room_id)
            .bind(&new_code)
            .execute(&mut *tx)
            .await?;
        crate::audit::record(
            &mut tx,
            crate::audit::Who::from(&auth),
            crate::audit::Action::JoinCodeRegenerated,
            crate::audit::Target::room(room_id, &name),
            json!({ "from": join_link::display(&old_code), "to": join_link::display(&new_code) }),
            crate::audit::known_ip(ip),
        )
        .await?;
        crate::google::sync::enqueue_room_sync(&mut *tx, room_id).await?;
        tx.commit().await?;
        Ok(Some(new_code))
    }
    .await;
    match result {
        Ok(Some(code)) => Json(link_answer(&state, &code)).into_response(),
        Ok(None) => bare(StatusCode::NOT_FOUND, "not_found"),
        Err(e) => server(e).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_follow_the_rule_and_the_mode() {
        use Mode::*;
        assert_eq!(state_of(Pick::Nothing, None), "none");
        assert_eq!(state_of(Pick::InProgress, Some(Livekit)), "enter");
        assert_eq!(state_of(Pick::InProgress, Some(GoogleMeet)), "enter");
        // In the window, not started: the Afifa room waits, Meet enters.
        assert_eq!(state_of(Pick::InWindow, Some(Livekit)), "wait_start");
        assert_eq!(state_of(Pick::InWindow, Some(GoogleMeet)), "enter");
        assert_eq!(state_of(Pick::NotOpen, Some(GoogleMeet)), "not_open");
        assert_eq!(state_of(Pick::Ended, Some(Livekit)), "ended");
        assert_eq!(state_of(Pick::Cancelled, Some(GoogleMeet)), "cancelled");
        // حضوري: the place, whenever a حلقة is current or coming.
        assert_eq!(state_of(Pick::InWindow, Some(InPerson)), "in_person");
        assert_eq!(state_of(Pick::NotOpen, Some(InPerson)), "in_person");
        assert_eq!(state_of(Pick::InProgress, Some(InPerson)), "in_person");
        assert_eq!(state_of(Pick::Ended, Some(InPerson)), "ended");
        assert_eq!(state_of(Pick::Cancelled, Some(InPerson)), "cancelled");
    }

    #[test]
    fn the_account_hint_is_encoded_and_joined_as_the_address_needs() {
        assert_eq!(
            with_account_hint("https://meet.google.com/abc-defg-hij", "huda+1@example.com"),
            "https://meet.google.com/abc-defg-hij?authuser=huda%2B1%40example.com"
        );
        assert_eq!(
            with_account_hint("https://meet.google.com/abc-defg-hij?hs=1", "a@b.om"),
            "https://meet.google.com/abc-defg-hij?hs=1&authuser=a%40b.om"
        );
        assert_eq!(with_account_hint("not a url", "a@b.om"), "not a url");
    }

    #[test]
    fn relation_keys() {
        assert_eq!(relation_key(Some(LiveRole::Teacher)), "teacher");
        assert_eq!(relation_key(Some(LiveRole::Observer)), "observer");
        assert_eq!(relation_key(Some(LiveRole::Student)), "student");
        assert_eq!(relation_key(None), "none");
    }
}
