// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 (build notes 1.5): an in-process fake Google for the tests: the
//! OAuth token and revoke endpoints and the Meet REST API v2, with spaces,
//! conferences, participants and their sessions kept in memory. Every call is
//! recorded; any call can be told to fail with a status (each error class of
//! `google::meet`). The local stack's twin is `tools/fake-google/fake_google.py`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Router;
use base64::Engine;
use serde_json::{json, Value};

pub const MEET_SCOPE: &str = "https://www.googleapis.com/auth/meetings.space.created";
pub const CAL_SCOPE: &str = "https://www.googleapis.com/auth/calendar.events.owned";

/// One request the fake received.
#[derive(Debug, Clone)]
pub struct FakeCall {
    /// `token`, `refresh`, `revoke`, `create_space`, `get_space`,
    /// `patch_access`, `end_active_conference`, `list_conference_records`,
    /// `list_participants`, `list_participant_sessions`, or `unknown`.
    pub call: String,
    pub method: String,
    pub path: String,
    pub query: String,
    pub body: String,
}

/// A participant for [`FakeGoogleApi::add_conference`].
#[derive(Debug, Clone)]
pub struct FakePerson {
    /// `signed_in` | `anonymous` | `phone`.
    pub kind: &'static str,
    /// The ID after `users/` (signed-in only).
    pub user: Option<String>,
    pub display_name: String,
    /// `(start, end?)` RFC 3339.
    pub sessions: Vec<(String, Option<String>)>,
}

struct Fail {
    status: u16,
    times: i32,
    error: Option<String>,
}

#[derive(Default)]
struct St {
    spaces: BTreeMap<String, Value>,
    active: BTreeMap<String, String>,
    records: BTreeMap<String, Value>,
    record_people: BTreeMap<String, Vec<String>>,
    participants: BTreeMap<String, Value>,
    participant_sessions: BTreeMap<String, Vec<Value>>,
    fail: BTreeMap<String, Fail>,
    calls: Vec<FakeCall>,
    scope: String,
    sub: String,
    email: String,
    open_allowed: bool,
    close_allowed: bool,
    create_delay_ms: u64,
    page_limit: Option<usize>,
    next: u64,
    /// Makes room and record names unique across fakes (the test database is shared).
    prefix: String,
}

#[derive(Clone)]
pub struct FakeGoogleApi {
    pub base: String,
    st: Arc<Mutex<St>>,
}

fn google_error(status: u16) -> Response {
    let name = match status {
        400 => "INVALID_ARGUMENT",
        401 => "UNAUTHENTICATED",
        403 => "PERMISSION_DENIED",
        404 => "NOT_FOUND",
        429 => "RESOURCE_EXHAUSTED",
        503 => "UNAVAILABLE",
        _ => "INTERNAL",
    };
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        axum::Json(json!({"error": {"code": status, "message": name, "status": name}})),
    )
        .into_response()
}

fn ok(v: Value) -> Response {
    (StatusCode::OK, axum::Json(v)).into_response()
}

/// `a=1&b=2` (a form body or a query string) as a map.
fn query_map(q: &str) -> BTreeMap<String, String> {
    reqwest::Url::parse(&format!("http://fake/?{q}"))
        .map(|u| u.query_pairs().into_owned().collect())
        .unwrap_or_default()
}

fn form(body: &str) -> BTreeMap<String, String> {
    query_map(body)
}

fn page(items: Vec<Value>, q: &BTreeMap<String, String>, key: &str, limit: Option<usize>) -> Value {
    let mut size: usize = q
        .get("pageSize")
        .and_then(|s| s.parse().ok())
        .unwrap_or(100);
    if let Some(l) = limit {
        size = size.min(l);
    }
    let size = size.max(1);
    let start: usize = q.get("pageToken").and_then(|s| s.parse().ok()).unwrap_or(0);
    let slice: Vec<Value> = items.iter().skip(start).take(size).cloned().collect();
    let mut out = json!({ key: slice });
    if start + size < items.len() {
        out["nextPageToken"] = json!((start + size).to_string());
    }
    out
}

impl FakeGoogleApi {
    pub async fn start() -> FakeGoogleApi {
        let st = Arc::new(Mutex::new(St {
            scope: format!("openid email {MEET_SCOPE}"),
            sub: "100000000000000000001".into(),
            email: "teacher.google@example.com".into(),
            open_allowed: true,
            close_allowed: true,
            prefix: uuid::Uuid::new_v4().simple().to_string()[..8].to_string(),
            ..Default::default()
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = Router::new().fallback(handle).with_state(st.clone());
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        FakeGoogleApi {
            base: format!("http://{addr}"),
            st,
        }
    }

    /// Points a Google config at this fake.
    pub fn configure(&self, g: &mut maqraa::google::GoogleConfig) {
        g.oauth_token_url = format!("{}/token", self.base);
        g.oauth_revoke_url = format!("{}/revoke", self.base);
        g.meet_api_base = format!("{}/v2", self.base);
        g.calendar_api_base = format!("{}/calendar/v3", self.base);
    }

    /// The scopes the next code exchange answers.
    pub fn set_scope(&self, scope: &str) {
        self.st.lock().unwrap().scope = scope.to_string();
    }

    /// The Google account the next code exchange reports.
    pub fn set_identity(&self, sub: &str, email: &str) {
        let mut st = self.st.lock().unwrap();
        st.sub = sub.into();
        st.email = email.into();
    }

    /// The next `times` calls of `call` fail with `status` (negative: all).
    pub fn fail(&self, call: &str, status: u16, times: i32) {
        self.st.lock().unwrap().fail.insert(
            call.into(),
            Fail {
                status,
                times,
                error: None,
            },
        );
    }

    /// Every refresh answers `400 invalid_grant` (a dead credential).
    pub fn kill_refresh(&self) {
        self.st.lock().unwrap().fail.insert(
            "refresh".into(),
            Fail {
                status: 400,
                times: -1,
                error: Some("invalid_grant".into()),
            },
        );
    }

    pub fn clear_failures(&self) {
        self.st.lock().unwrap().fail.clear();
    }

    /// `false`: a room asked as OPEN comes back TRUSTED.
    pub fn set_open_allowed(&self, v: bool) {
        self.st.lock().unwrap().open_allowed = v;
    }

    /// `false`: a patch to TRUSTED/RESTRICTED is refused (400).
    pub fn set_close_allowed(&self, v: bool) {
        self.st.lock().unwrap().close_allowed = v;
    }

    pub fn set_create_delay(&self, ms: u64) {
        self.st.lock().unwrap().create_delay_ms = ms;
    }

    /// A page holds at most this many items, whatever `pageSize` asks.
    pub fn set_page_limit(&self, n: usize) {
        self.st.lock().unwrap().page_limit = Some(n);
    }

    pub fn calls(&self) -> Vec<FakeCall> {
        self.st.lock().unwrap().calls.clone()
    }

    pub fn calls_of(&self, call: &str) -> Vec<FakeCall> {
        self.calls()
            .into_iter()
            .filter(|c| c.call == call)
            .collect()
    }

    pub fn count(&self, call: &str) -> usize {
        self.calls_of(call).len()
    }

    pub fn space(&self, name: &str) -> Option<Value> {
        self.st.lock().unwrap().spaces.get(name).cloned()
    }

    pub fn spaces(&self) -> Vec<Value> {
        self.st.lock().unwrap().spaces.values().cloned().collect()
    }

    /// AF-035 B2: the room's access changed in Meet itself (no call recorded).
    pub fn set_access(&self, name: &str, access: &str) {
        if let Some(v) = self.st.lock().unwrap().spaces.get_mut(name) {
            v["config"]["accessType"] = json!(access);
        }
    }

    /// AF-035 B2: Google gives the room another address.
    pub fn set_meeting_uri(&self, name: &str, uri: &str) {
        if let Some(v) = self.st.lock().unwrap().spaces.get_mut(name) {
            v["meetingUri"] = json!(uri);
        }
    }

    /// AF-035 B2: the room no longer exists at Google (404 from then on).
    pub fn delete_space(&self, name: &str) {
        let mut st = self.st.lock().unwrap();
        st.spaces.remove(name);
        st.active.remove(name);
    }

    /// The access type the fake holds for a room.
    pub fn access_of(&self, name: &str) -> Option<String> {
        self.space(name)
            .and_then(|v| v["config"]["accessType"].as_str().map(str::to_string))
    }

    /// AF-035 B3: the `expireTime` Google reports for a meeting record
    /// (`add_conference` sets it to the start time).
    pub fn set_record_expire(&self, record: &str, expire: &str) {
        if let Some(r) = self.st.lock().unwrap().records.get_mut(record) {
            r["expireTime"] = json!(expire);
        }
    }

    /// A meeting in a room (running when `end` is None).
    pub fn add_conference(
        &self,
        space: &str,
        start: &str,
        end: Option<&str>,
        people: &[FakePerson],
    ) -> String {
        let mut st = self.st.lock().unwrap();
        st.next += 1;
        let record = format!("conferenceRecords/{}r{}", st.prefix, st.next);
        let mut rec =
            json!({"name": record, "startTime": start, "expireTime": start, "space": space});
        match end {
            Some(e) => rec["endTime"] = json!(e),
            None => {
                st.active.insert(space.to_string(), record.clone());
            }
        }
        let mut names = Vec::new();
        for (i, p) in people.iter().enumerate() {
            let pname = format!("{record}/participants/p{}", i + 1);
            let mut v = json!({"name": pname});
            match p.kind {
                "signed_in" => {
                    v["signedinUser"] = json!({
                        "user": format!("users/{}", p.user.clone().unwrap_or_default()),
                        "displayName": p.display_name,
                    })
                }
                "phone" => v["phoneUser"] = json!({"displayName": p.display_name}),
                _ => v["anonymousUser"] = json!({"displayName": p.display_name}),
            }
            let sessions: Vec<Value> = p
                .sessions
                .iter()
                .enumerate()
                .map(|(j, (s, e))| {
                    let mut sv = json!({"name": format!("{pname}/participantSessions/s{}", j + 1), "startTime": s});
                    if let Some(e) = e {
                        sv["endTime"] = json!(e);
                    }
                    sv
                })
                .collect();
            if let Some(first) = p.sessions.iter().map(|(s, _)| s.clone()).min() {
                v["earliestStartTime"] = json!(first);
            }
            if p.sessions.iter().all(|(_, e)| e.is_some()) {
                if let Some(last) = p.sessions.iter().filter_map(|(_, e)| e.clone()).max() {
                    v["latestEndTime"] = json!(last);
                }
            }
            st.participants.insert(pname.clone(), v);
            st.participant_sessions.insert(pname.clone(), sessions);
            names.push(pname);
        }
        st.records.insert(record.clone(), rec);
        st.record_people.insert(record.clone(), names);
        record
    }
}

fn space_out(st: &St, name: &str) -> Option<Value> {
    let mut v = st.spaces.get(name)?.clone();
    if let Some(rec) = st.active.get(name) {
        v["activeConference"] = json!({"conferenceRecord": rec});
    }
    Some(v)
}

fn letters(n: u64, len: usize) -> String {
    let mut x = n.wrapping_mul(2_654_435_761).wrapping_add(97);
    (0..len)
        .map(|_| {
            let c = (b'a' + (x % 26) as u8) as char;
            x /= 26;
            x = x.wrapping_add(7_919);
            c
        })
        .collect()
}

async fn handle(
    State(st): State<Arc<Mutex<St>>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri.path().to_string();
    let query = uri.query().unwrap_or_default().to_string();
    let body = String::from_utf8_lossy(&body).into_owned();
    let call = classify(&method, &path, &body);
    {
        let mut s = st.lock().unwrap();
        s.calls.push(FakeCall {
            call: call.to_string(),
            method: method.to_string(),
            path: path.clone(),
            query: query.clone(),
            body: body.clone(),
        });
        let mut fail_now = None;
        if let Some(f) = s.fail.get_mut(call) {
            fail_now = Some((f.status, f.error.clone()));
            if f.times > 0 {
                f.times -= 1;
                if f.times == 0 {
                    s.fail.remove(call);
                }
            }
        }
        if let Some((status, error)) = fail_now {
            if matches!(call, "token" | "refresh" | "revoke") {
                let code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST);
                return (
                    code,
                    axum::Json(json!({"error": error.unwrap_or_else(|| "server_error".into())})),
                )
                    .into_response();
            }
            return google_error(status);
        }
    }
    if path.starts_with("/v2/") {
        let auth = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        if !auth.starts_with("Bearer ") || auth.len() <= 7 {
            return google_error(401);
        }
    }
    if call == "create_space" {
        let delay = st.lock().unwrap().create_delay_ms;
        if delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
    }
    let mut s = st.lock().unwrap();
    let q = query_map(&query);
    match call {
        "token" => {
            let claims = json!({"sub": s.sub, "email": s.email}).to_string();
            let id_token = format!(
                "x.{}.y",
                base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims)
            );
            s.next += 1;
            ok(json!({
                "access_token": format!("ya29.fake{}", s.next),
                "expires_in": 3599,
                "refresh_token": format!("1//fake-refresh-{}", s.next),
                "scope": s.scope,
                "token_type": "Bearer",
                "id_token": id_token,
            }))
        }
        "refresh" => {
            s.next += 1;
            ok(
                json!({"access_token": format!("ya29.fresh{}", s.next), "expires_in": 3599, "token_type": "Bearer"}),
            )
        }
        "revoke" => ok(json!({})),
        "create_space" => {
            let asked: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let wanted = asked
                .pointer("/config/accessType")
                .and_then(Value::as_str)
                .unwrap_or("TRUSTED");
            let access = if wanted == "OPEN" && !s.open_allowed {
                "TRUSTED"
            } else {
                wanted
            };
            s.next += 1;
            let n = s.next;
            let code = format!(
                "{}-{}-{}",
                letters(n, 3),
                letters(n + 1000, 4),
                letters(n + 2000, 3)
            );
            let name = format!("spaces/{}s{n}", s.prefix);
            let v = json!({
                "name": name,
                "meetingUri": format!("https://meet.google.com/{code}"),
                "meetingCode": code,
                "config": {"accessType": access, "entryPointAccess": "ALL", "moderation": "OFF"},
            });
            s.spaces.insert(name, v.clone());
            ok(v)
        }
        "get_space" => {
            let name = path.trim_start_matches("/v2/").to_string();
            match space_out(&s, &name) {
                Some(v) => ok(v),
                None => google_error(404),
            }
        }
        "patch_access" => {
            let name = path.trim_start_matches("/v2/").to_string();
            let asked: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let access = asked
                .pointer("/config/accessType")
                .and_then(Value::as_str)
                .unwrap_or("");
            if q.get("updateMask").map(String::as_str) != Some("config.accessType")
                || access.is_empty()
            {
                return google_error(400);
            }
            if access != "OPEN" && !s.close_allowed {
                return google_error(400);
            }
            let access = if access == "OPEN" && !s.open_allowed {
                "TRUSTED"
            } else {
                access
            }
            .to_string();
            match s.spaces.get_mut(&name) {
                Some(v) => {
                    v["config"]["accessType"] = json!(access);
                }
                None => return google_error(404),
            }
            ok(space_out(&s, &name).unwrap())
        }
        "end_active_conference" => {
            let name = path
                .trim_start_matches("/v2/")
                .trim_end_matches(":endActiveConference")
                .to_string();
            if !s.spaces.contains_key(&name) {
                return google_error(404);
            }
            if let Some(rec) = s.active.remove(&name) {
                if let Some(r) = s.records.get_mut(&rec) {
                    r["endTime"] = json!("2026-12-14T18:00:00Z");
                }
            }
            ok(json!({}))
        }
        "list_conference_records" => {
            let filter = q.get("filter").cloned().unwrap_or_default();
            let mut space = None;
            let mut before = None;
            for clause in filter.split(" AND ") {
                let clause = clause.trim();
                if let Some(v) = clause.strip_prefix("space.name = ") {
                    space = Some(v.trim_matches('"').to_string());
                } else if let Some(v) = clause.strip_prefix("start_time <= ") {
                    before = chrono::DateTime::parse_from_rfc3339(v.trim_matches('"')).ok();
                }
            }
            let mut items: Vec<Value> = s
                .records
                .values()
                .filter(|r| space.as_deref().map(|sp| r["space"] == sp).unwrap_or(true))
                .filter(|r| {
                    let start = r["startTime"]
                        .as_str()
                        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok());
                    match (before, start) {
                        (Some(b), Some(st)) => st <= b,
                        _ => true,
                    }
                })
                .cloned()
                .collect();
            items.sort_by(|a, b| b["startTime"].as_str().cmp(&a["startTime"].as_str()));
            ok(page(items, &q, "conferenceRecords", s.page_limit))
        }
        "list_participants" => {
            let record = path
                .trim_start_matches("/v2/")
                .trim_end_matches("/participants")
                .to_string();
            let Some(names) = s.record_people.get(&record) else {
                return google_error(404);
            };
            let items: Vec<Value> = names
                .iter()
                .filter_map(|n| s.participants.get(n).cloned())
                .collect();
            ok(page(items, &q, "participants", s.page_limit))
        }
        "list_participant_sessions" => {
            let p = path
                .trim_start_matches("/v2/")
                .trim_end_matches("/participantSessions")
                .to_string();
            let Some(items) = s.participant_sessions.get(&p).cloned() else {
                return google_error(404);
            };
            ok(page(items, &q, "participantSessions", s.page_limit))
        }
        _ => google_error(404),
    }
}

fn classify(method: &Method, path: &str, body: &str) -> &'static str {
    match (method.as_str(), path) {
        ("POST", "/token") => {
            if form(body).get("grant_type").map(String::as_str) == Some("refresh_token") {
                "refresh"
            } else {
                "token"
            }
        }
        ("POST", "/revoke") => "revoke",
        ("POST", "/v2/spaces") => "create_space",
        ("POST", p) if p.starts_with("/v2/spaces/") && p.ends_with(":endActiveConference") => {
            "end_active_conference"
        }
        ("GET", p) if p.starts_with("/v2/spaces/") => "get_space",
        ("PATCH", p) if p.starts_with("/v2/spaces/") => "patch_access",
        ("GET", "/v2/conferenceRecords") => "list_conference_records",
        ("GET", p)
            if p.starts_with("/v2/conferenceRecords/") && p.ends_with("/participantSessions") =>
        {
            "list_participant_sessions"
        }
        ("GET", p) if p.starts_with("/v2/conferenceRecords/") && p.ends_with("/participants") => {
            "list_participants"
        }
        _ => "unknown",
    }
}
