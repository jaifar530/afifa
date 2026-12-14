// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-009 integration tests: HTTP handlers → outbox → worker → a fake Google
//! (wiremock) with a real Postgres.
//!
//! Needs `AFIFA_TEST_DATABASE_URL`, a Postgres URL for a throwaway server; every
//! test creates and drops its own database there. Without it the tests print a
//! note and pass, so plain `cargo test` works everywhere. Local example:
//!
//! ```text
//! # compose project afifa-w2, postgres:16-alpine on 127.0.0.1:54380, subnet 10.213.80.0/24
//! AFIFA_TEST_DATABASE_URL=postgres://afifa_test:afifa_test@127.0.0.1:54380/afifa_test cargo test --test google_calendar
//! ```
//!
//! As a guard against pointing it at a real database, the URL must use port
//! 54380 unless `AFIFA_TEST_DB_ALLOW_ANY=1` is set.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Once};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::Engine;
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDateTime, TimeZone, Utc, Weekday};
use rand::RngCore;
use serde_json::{json, Value};
use sqlx::{Connection, PgConnection, PgPool};
use tower::ServiceExt;
use uuid::Uuid;
use wiremock::matchers::{body_string_contains, method, path, path_regex};
use wiremock::{Mock, MockServer, Respond, ResponseTemplate};

use maqraa::api::router::build_router;
use maqraa::api::AppState;
use maqraa::config::AppConfig;
use maqraa::google::sync::{enqueue_room_attendees_sync, CalendarSync, RunStats};
use maqraa::google::{GoogleConfig, SendUpdates};
use maqraa::media::LivekitClient;
use maqraa::rooms::RoomManager;
use maqraa::services::storage::StorageService;

const REFRESH_TOKEN: &str = "1//test-refresh-token";
const CAL_SCOPE: &str = "https://www.googleapis.com/auth/calendar.events.owned";

// ───────────────────────────── fake Google Calendar ─────────────────────────────

#[derive(Default)]
struct FakeState {
    events: BTreeMap<String, Value>,
    overrides: BTreeMap<String, Value>,
    next_id: u64,
    meet_immediate: bool,
    /// When set, the "created" Meet link has this address (to test that
    /// anything but https://meet.google.com/... is ignored).
    meet_uri: Option<String>,
    /// AF-035: Google adds a Meet conference to every event it creates
    /// (the user's or her admin's "add Meet automatically"), whatever was asked.
    auto_meet: bool,
}

#[derive(Clone, Default)]
struct FakeCalendar {
    state: Arc<Mutex<FakeState>>,
}

fn merge(target: &mut Value, patch: &Value) {
    if let (Some(t), Some(p)) = (target.as_object_mut(), patch.as_object()) {
        for (k, v) in p {
            if v.is_null() {
                t.remove(k);
            } else {
                t.insert(k.clone(), v.clone());
            }
        }
    }
}

fn query(req: &wiremock::Request, name: &str) -> Option<String> {
    req.url
        .query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.to_string())
}

fn meet_success(id: &str, uri: Option<&str>) -> Value {
    let uri = uri.map(str::to_string).unwrap_or_else(|| format!("https://meet.google.com/{id}-test"));
    json!({
        "createRequest": {"status": {"statusCode": "success"}},
        "conferenceSolution": {"key": {"type": "hangoutsMeet"}},
        "entryPoints": [{"entryPointType": "video", "uri": uri}],
    })
}

impl FakeCalendar {
    fn with_conference(&self, event: &mut Value, body: &Value, req: &wiremock::Request) {
        let versioned = query(req, "conferenceDataVersion").as_deref() == Some("1");
        let id = event["id"].as_str().unwrap_or_default().to_string();
        if !versioned {
            return;
        }
        match body.get("conferenceData") {
            Some(Value::Null) => {
                event.as_object_mut().unwrap().remove("conferenceData");
                event.as_object_mut().unwrap().remove("hangoutLink");
            }
            Some(cd) if cd.get("createRequest").is_some() => {
                let (immediate, uri) = {
                    let st = self.state.lock().unwrap();
                    (st.meet_immediate, st.meet_uri.clone())
                };
                event["conferenceData"] = if immediate {
                    meet_success(&id, uri.as_deref())
                } else {
                    json!({"createRequest": {
                        "requestId": cd["createRequest"]["requestId"],
                        "conferenceSolutionKey": {"type": "hangoutsMeet"},
                        "status": {"statusCode": "pending"}}})
                };
            }
            _ => {}
        }
    }

    fn instances(&self, event_id: &str, time_min: Option<DateTime<Utc>>) -> Vec<Value> {
        let st = self.state.lock().unwrap();
        let Some(ev) = st.events.get(event_id) else { return vec![] };
        let Some(rule) = ev["recurrence"][0].as_str() else { return vec![] };
        let start = DateTime::parse_from_rfc3339(ev["start"]["dateTime"].as_str().unwrap()).unwrap();
        let end = DateTime::parse_from_rfc3339(ev["end"]["dateTime"].as_str().unwrap()).unwrap();
        let dur = end - start;
        let tz = ev["start"]["timeZone"].clone();
        let mut days: Vec<Weekday> = Vec::new();
        let mut until: Option<DateTime<Utc>> = None;
        for part in rule.trim_start_matches("RRULE:").split(';') {
            if let Some(v) = part.strip_prefix("BYDAY=") {
                for d in v.split(',') {
                    days.push(match d {
                        "MO" => Weekday::Mon,
                        "TU" => Weekday::Tue,
                        "WE" => Weekday::Wed,
                        "TH" => Weekday::Thu,
                        "FR" => Weekday::Fri,
                        "SA" => Weekday::Sat,
                        _ => Weekday::Sun,
                    });
                }
            }
            if let Some(v) = part.strip_prefix("UNTIL=") {
                until = Some(Utc.from_utc_datetime(&NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%SZ").unwrap()));
            }
        }
        let until = until.unwrap();
        let offset: FixedOffset = *start.offset();
        let mut out = Vec::new();
        let mut day = start.date_naive();
        while day <= until.with_timezone(&offset).date_naive() {
            if days.contains(&day.weekday()) {
                let occ = offset.from_local_datetime(&day.and_time(start.time())).unwrap();
                if occ >= start && occ.with_timezone(&Utc) <= until {
                    let id = format!("{event_id}_{}", occ.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ"));
                    let mut inst = json!({
                        "id": id,
                        "recurringEventId": event_id,
                        "originalStartTime": {"dateTime": occ.to_rfc3339(), "timeZone": tz},
                        "start": {"dateTime": occ.to_rfc3339(), "timeZone": tz},
                        "end": {"dateTime": (occ + dur).to_rfc3339(), "timeZone": tz},
                        "summary": ev["summary"],
                        "status": "confirmed",
                    });
                    if let Some(o) = st.overrides.get(&id) {
                        merge(&mut inst, o);
                    }
                    let inst_end = DateTime::parse_from_rfc3339(inst["end"]["dateTime"].as_str().unwrap())
                        .unwrap()
                        .with_timezone(&Utc);
                    if time_min.map(|m| inst_end > m).unwrap_or(true) {
                        out.push(inst);
                    }
                }
            }
            day = day.succ_opt().unwrap();
        }
        out
    }

    fn event(&self, id: &str) -> Option<Value> {
        self.state.lock().unwrap().events.get(id).cloned()
    }

    fn live_events(&self) -> Vec<Value> {
        self.state
            .lock()
            .unwrap()
            .events
            .values()
            .filter(|e| e["status"] != "cancelled")
            .cloned()
            .collect()
    }

    fn by_unit(&self, unit: &str) -> Option<Value> {
        self.live_events()
            .into_iter()
            .find(|e| e["extendedProperties"]["private"]["afifa_unit"] == unit)
    }

    fn put_raw(&self, id: &str, event: Value) {
        self.state.lock().unwrap().events.insert(id.to_string(), event);
    }
}

impl Respond for FakeCalendar {
    fn respond(&self, req: &wiremock::Request) -> ResponseTemplate {
        let path = req.url.path().to_string();
        let rest = path.trim_start_matches("/calendar/v3/calendars/primary/events");
        let segs: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        let body: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);
        let m = req.method.as_str().to_string();
        match (m.as_str(), segs.as_slice()) {
            ("POST", []) => {
                let id = {
                    let mut st = self.state.lock().unwrap();
                    st.next_id += 1;
                    format!("ev{}", st.next_id)
                };
                let mut ev = body.clone();
                ev["id"] = json!(id);
                ev["status"] = json!("confirmed");
                ev["etag"] = json!(format!("\"{id}-1\""));
                ev.as_object_mut().unwrap().remove("conferenceData");
                self.with_conference(&mut ev, &body, req);
                if self.state.lock().unwrap().auto_meet {
                    ev["hangoutLink"] = json!(format!("https://meet.google.com/{id}-auto"));
                    ev["conferenceData"] =
                        meet_success(&id, Some(&format!("https://meet.google.com/{id}-auto")));
                }
                self.state.lock().unwrap().events.insert(id, ev.clone());
                ResponseTemplate::new(200).set_body_json(ev)
            }
            ("GET", []) => {
                let prop = query(req, "privateExtendedProperty").unwrap_or_default();
                let (k, v) = prop.split_once('=').unwrap_or(("", ""));
                let items: Vec<Value> = self
                    .live_events()
                    .into_iter()
                    .filter(|e| e["extendedProperties"]["private"][k] == v)
                    .collect();
                ResponseTemplate::new(200).set_body_json(json!({ "items": items }))
            }
            ("GET", [id]) => {
                let mut st = self.state.lock().unwrap();
                let uri = st.meet_uri.clone();
                let Some(ev) = st.events.get_mut(*id) else {
                    return ResponseTemplate::new(404).set_body_json(json!({"error": {"code": 404, "message": "Not Found"}}));
                };
                // The Meet link "finishes" being created when the event is read again.
                if ev["conferenceData"]["createRequest"]["status"]["statusCode"] == "pending" {
                    let id = ev["id"].as_str().unwrap().to_string();
                    ev["conferenceData"] = meet_success(&id, uri.as_deref());
                }
                ResponseTemplate::new(200).set_body_json(ev.clone())
            }
            ("GET", [id, "instances"]) => {
                let min = query(req, "timeMin")
                    .and_then(|t| DateTime::parse_from_rfc3339(&t).ok())
                    .map(|d| d.with_timezone(&Utc));
                ResponseTemplate::new(200).set_body_json(json!({ "items": self.instances(id, min) }))
            }
            ("PATCH", [id]) => {
                let base = id.split('_').next().unwrap_or(id).to_string();
                let is_instance = id.contains('_');
                let mut st = self.state.lock().unwrap();
                if is_instance {
                    if !st.events.contains_key(&base) {
                        return ResponseTemplate::new(404).set_body_json(json!({"error": {"code": 404}}));
                    }
                    let entry = st.overrides.entry(id.to_string()).or_insert_with(|| json!({}));
                    merge(entry, &body);
                    let merged = json!({"id": id, "recurringEventId": base}).as_object().cloned().unwrap();
                    let mut out = Value::Object(merged);
                    merge(&mut out, &body);
                    return ResponseTemplate::new(200).set_body_json(out);
                }
                let Some(ev) = st.events.get(*id).cloned() else {
                    return ResponseTemplate::new(404).set_body_json(json!({"error": {"code": 404}}));
                };
                if ev["status"] == "cancelled" {
                    return ResponseTemplate::new(410).set_body_json(json!({"error": {"code": 410, "errors": [{"reason": "deleted"}]}}));
                }
                drop(st);
                let mut ev = ev;
                let mut patch = body.clone();
                if let Some(o) = patch.as_object_mut() {
                    o.remove("conferenceData");
                }
                merge(&mut ev, &patch);
                self.with_conference(&mut ev, &body, req);
                self.state.lock().unwrap().events.insert(id.to_string(), ev.clone());
                ResponseTemplate::new(200).set_body_json(ev)
            }
            ("DELETE", [id]) => {
                let mut st = self.state.lock().unwrap();
                match st.events.get_mut(*id) {
                    Some(ev) if ev["status"] != "cancelled" => {
                        ev["status"] = json!("cancelled");
                        ResponseTemplate::new(204)
                    }
                    Some(_) => ResponseTemplate::new(410).set_body_json(json!({"error": {"code": 410}})),
                    None => ResponseTemplate::new(404).set_body_json(json!({"error": {"code": 404}})),
                }
            }
            _ => ResponseTemplate::new(400).set_body_json(json!({"error": {"code": 400, "message": "unexpected"}})),
        }
    }
}

// ───────────────────────────── harness ─────────────────────────────

struct Harness {
    pool: PgPool,
    app: axum::Router,
    sync: CalendarSync,
    google: MockServer,
    fake: FakeCalendar,
    cfg: AppConfig,
    admin_url: String,
    db_name: String,
}

fn test_db_url() -> Option<String> {
    let url = std::env::var("AFIFA_TEST_DATABASE_URL").ok().filter(|u| !u.trim().is_empty())?;
    let allow_any = std::env::var("AFIFA_TEST_DB_ALLOW_ANY").map(|v| v == "1").unwrap_or(false);
    assert!(
        allow_any || url.contains(":54380/"),
        "AFIFA_TEST_DATABASE_URL must point at the throwaway test server on port 54380"
    );
    Some(url)
}

fn with_db(url: &str, db: &str) -> String {
    let (base, _) = url.rsplit_once('/').expect("database url with a path");
    format!("{base}/{db}")
}

fn random_key() -> [u8; 32] {
    let mut k = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut k);
    k
}

static ENV: Once = Once::new();

fn base_config(db_url: &str) -> AppConfig {
    ENV.call_once(|| {
        if std::env::var("DATABASE_URL").is_err() {
            std::env::set_var("DATABASE_URL", db_url);
        }
        if std::env::var("JWT_SECRET").is_err() {
            std::env::set_var("JWT_SECRET", "test-only-jwt-secret");
        }
    });
    AppConfig::load().expect("config")
}

async fn harness() -> Option<Harness> {
    harness_with(|_| {}).await
}

async fn harness_with(tweak: impl FnOnce(&mut GoogleConfig)) -> Option<Harness> {
    let Some(admin_url) = test_db_url() else {
        eprintln!("note: AFIFA_TEST_DATABASE_URL is not set; skipping this AF-009 integration test");
        return None;
    };
    let db_name = format!("af009_{}", Uuid::new_v4().simple());
    let mut admin = PgConnection::connect(&admin_url).await.expect("connect to test server");
    sqlx::query(&format!("CREATE DATABASE {db_name}"))
        .execute(&mut admin)
        .await
        .expect("create test database");
    admin.close().await.ok();
    let db_url = with_db(&admin_url, &db_name);
    let pool = PgPool::connect(&db_url).await.expect("connect test database");
    maqraa::run_migrations(&pool).await.expect("migrations");
    // AF-035 (D3): Calendar is offered to the test accounts only by default;
    // these tests connect any teacher.
    sqlx::query("INSERT INTO app_settings (key, value) VALUES ('calendar_sync_mode', '\"on\"')")
        .execute(&pool)
        .await
        .expect("calendar_sync_mode on");

    let google = MockServer::start().await;
    let fake = FakeCalendar::default();
    Mock::given(path_regex(r"^/calendar/v3/calendars/primary/events.*$"))
        .respond_with(fake.clone())
        .mount(&google)
        .await;
    let id_token = format!(
        "x.{}.y",
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(r#"{"sub":"g-123","email":"teacher.google@example.com"}"#)
    );
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("grant_type=authorization_code"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "ya29.first",
            "expires_in": 3599,
            "refresh_token": REFRESH_TOKEN,
            "scope": format!("openid {CAL_SCOPE}"),
            "id_token": id_token,
            "token_type": "Bearer",
        })))
        .mount(&google)
        .await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("grant_type=refresh_token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "ya29.refreshed",
            "expires_in": 3599,
            "scope": CAL_SCOPE,
            "token_type": "Bearer",
        })))
        .mount(&google)
        .await;
    Mock::given(method("POST"))
        .and(path("/revoke"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&google)
        .await;

    let mut cfg = base_config(&db_url);
    cfg.database_url = db_url.clone();
    cfg.jwt_secret = "test-only-jwt-secret".into();
    cfg.public_base_url = "https://afifa.test".into();
    cfg.app_base_url = "https://afifa.test".into();
    cfg.notifications_enabled = false;
    cfg.google_client_id = Some("test-client-id".into());
    let mut g = GoogleConfig::disabled();
    g.client_id = Some("test-client-id".into());
    g.client_secret = Some("test-client-secret".into());
    g.token_key = Some(random_key());
    g.calendar_enabled = true;
    g.meet_enabled = true;
    g.oauth_token_url = format!("{}/token", google.uri());
    g.oauth_revoke_url = format!("{}/revoke", google.uri());
    g.calendar_api_base = format!("{}/calendar/v3", google.uri());
    g.meet_poll_delay_secs = 0;
    tweak(&mut g);
    cfg.google = g;

    let livekit = Arc::new(LivekitClient::new(cfg.livekit.clone()).expect("livekit client"));
    let state = AppState::new(
        pool.clone(),
        StorageService::new(std::env::temp_dir().to_str().unwrap()),
        cfg.clone(),
        Arc::new(RoomManager::new()),
        livekit,
    );
    let app = build_router(state);
    let sync = CalendarSync::new(pool.clone(), cfg.google.clone(), &cfg.public_base_url);
    Some(Harness {
        pool,
        app,
        sync,
        google,
        fake,
        cfg,
        admin_url,
        db_name,
    })
}

impl Harness {
    async fn finish(self) {
        let Harness { pool, admin_url, db_name, .. } = self;
        pool.close().await;
        if let Ok(mut admin) = PgConnection::connect(&admin_url).await {
            let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {db_name} WITH (FORCE)"))
                .execute(&mut admin)
                .await;
        }
    }

    async fn user(&self, role: &str, name: &str) -> (Uuid, String) {
        let id = Uuid::new_v4();
        let email = format!("{}.{}@example.com", name.to_lowercase(), &id.simple().to_string()[..6]);
        sqlx::query(&format!(
            "INSERT INTO users (id, name, email, password_hash, role) VALUES ($1, $2, $3, 'x', '{role}'::user_role)"
        ))
        .bind(id)
        .bind(name)
        .bind(&email)
        .execute(&self.pool)
        .await
        .unwrap();
        (id, email)
    }

    fn token(&self, id: Uuid, role: &str) -> String {
        maqraa::auth::jwt::create_token(id, role, &self.cfg.jwt_secret).unwrap()
    }

    async fn room(&self, teacher: Uuid, name: &str) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO rooms (id, name, teacher_id) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(name)
            .bind(teacher)
            .execute(&self.pool)
            .await
            .unwrap();
        id
    }

    /// AF-030: the series' join link, as the events carry it.
    async fn join_link(&self, room: Uuid) -> String {
        let code: String = sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap();
        format!("https://afifa.test/j/{}-{}", &code[..4], &code[4..])
    }

    async fn enroll(&self, room: Uuid, student: Uuid) {
        sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')")
            .bind(room)
            .bind(student)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn call(&self, method: &str, uri: &str, token: Option<&str>, body: Option<Value>) -> (StatusCode, Value) {
        self.call_with(method, uri, token, body, &[]).await
    }

    async fn call_with(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string()))
                .unwrap(),
            None => req.body(Body::empty()).unwrap(),
        };
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, json)
    }

    async fn connect(&self, teacher: Uuid) {
        let tok = self.token(teacher, "teacher");
        let (st, body) = self
            .call_with(
                "POST",
                "/api/google/calendar/connect",
                Some(&tok),
                Some(json!({"code": "4/one-time-code"})),
                &[("x-requested-with", "XmlHttpRequest")],
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{body}");
        assert_eq!(body["connected"], true);
    }

    /// Run the worker until no job is due (debounce delays are skipped).
    async fn drain(&self) -> RunStats {
        let mut total = RunStats::default();
        for _ in 0..12 {
            sqlx::query("UPDATE calendar_sync_jobs SET run_after = now() WHERE status = 'queued'")
                .execute(&self.pool)
                .await
                .unwrap();
            let s = self.sync.run_once().await.expect("worker pass");
            total.processed += s.processed;
            total.done += s.done;
            total.failed += s.failed;
            total.retried += s.retried;
            total.skipped += s.skipped;
            total.paused += s.paused;
            total.revoked += s.revoked;
            if s.processed == 0 && s.revoked == 0 {
                break;
            }
        }
        total
    }

    async fn calendar_requests(&self) -> Vec<wiremock::Request> {
        self.google
            .received_requests()
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.url.path().starts_with("/calendar/"))
            .collect()
    }

    async fn job_states(&self) -> Vec<(String, String, Option<String>)> {
        sqlx::query_as("SELECT kind, status, last_error FROM calendar_sync_jobs ORDER BY created_at")
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }
}

fn next_weekday_at(weekday: Weekday, hour_muscat: u32) -> DateTime<Utc> {
    let muscat = FixedOffset::east_opt(4 * 3600).unwrap();
    let mut d = (Utc::now() + Duration::days(2)).with_timezone(&muscat).date_naive();
    while d.weekday() != weekday {
        d = d.succ_opt().unwrap();
    }
    muscat
        .from_local_datetime(&d.and_hms_opt(hour_muscat, 0, 0).unwrap())
        .unwrap()
        .with_timezone(&Utc)
}

fn sends(req: &wiremock::Request) -> Option<String> {
    query(req, "sendUpdates")
}

// ───────────────────────────── tests ─────────────────────────────

#[tokio::test]
async fn connect_checks_header_role_and_scope_and_stores_an_encrypted_token() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (student, _) = h.user("student", "Student").await;
    let ttok = h.token(teacher, "teacher");

    // Missing X-Requested-With.
    let (st, body) = h
        .call("POST", "/api/google/calendar/connect", Some(&ttok), Some(json!({"code": "c"})))
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "requested_with_required");

    // Students cannot connect in the MVP (D2).
    let stok = h.token(student, "student");
    let (st, _) = h
        .call_with(
            "POST",
            "/api/google/calendar/connect",
            Some(&stok),
            Some(json!({"code": "c"})),
            &[("x-requested-with", "XmlHttpRequest")],
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    h.connect(teacher).await;
    let (blob, sub, email, status): (Vec<u8>, Option<String>, Option<String>, String) = sqlx::query_as(
        "SELECT refresh_token_enc, google_sub, google_email, status FROM google_credentials WHERE user_id = $1",
    )
    .bind(teacher)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(status, "active");
    assert_eq!(sub.as_deref(), Some("g-123"));
    assert_eq!(email.as_deref(), Some("teacher.google@example.com"));
    assert!(!String::from_utf8_lossy(&blob).contains(REFRESH_TOKEN), "token must be encrypted");
    let key = h.cfg.google.token_key.unwrap();
    assert_eq!(maqraa::google::crypto::decrypt_str(&key, teacher, &blob).unwrap(), REFRESH_TOKEN);
    assert!(maqraa::google::crypto::decrypt_str(&key, student, &blob).is_err(), "the blob is bound to its owner");
    let grants: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM google_calendar_grants")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(grants, 1);
    let jobs = h.job_states().await;
    assert_eq!(jobs, vec![("backfill".to_string(), "queued".to_string(), None)]);

    let (st, status) = h.call("GET", "/api/google/calendar/status", Some(&ttok), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(status["connected"], true);
    assert_eq!(status["status"], "active");
    assert_eq!(status["enabled"], true);

    let (st, cfg) = h.call("GET", "/api/config", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cfg["google_calendar_enabled"], true);
    // AF-030: calendar-made Meet links are no longer requested; the key
    // stays false (Meet delivery is `meet_delivery_enabled`).
    assert_eq!(cfg["google_meet_enabled"], false);
    assert_eq!(cfg["meet_delivery_enabled"], true);
    h.finish().await;
}

#[tokio::test]
async fn connect_without_calendar_scope_stores_nothing() {
    let Some(h) = harness().await else { return };
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("grant_type=authorization_code"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "ya29.x", "expires_in": 3599, "refresh_token": "1//r", "scope": "openid email profile",
        })))
        .with_priority(1)
        .mount(&h.google)
        .await;
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let tok = h.token(teacher, "teacher");
    let (st, body) = h
        .call_with(
            "POST",
            "/api/google/calendar/connect",
            Some(&tok),
            Some(json!({"code": "c"})),
            &[("x-requested-with", "XmlHttpRequest")],
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "calendar_scope_missing");
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM google_credentials").fetch_one(&h.pool).await.unwrap();
    assert_eq!(n, 0);
    h.finish().await;
}

#[tokio::test]
async fn calendar_features_refuse_cleanly_when_switched_off() {
    let Some(h) = harness_with(|g| {
        g.calendar_enabled = false;
        g.meet_enabled = false;
    })
    .await
    else {
        return;
    };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let tok = h.token(teacher, "teacher");
    let (st, body) = h
        .call_with(
            "POST",
            "/api/google/calendar/connect",
            Some(&tok),
            Some(json!({"code": "c"})),
            &[("x-requested-with", "XmlHttpRequest")],
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(body["error"], "google_calendar_disabled");
    let room = h.room(teacher, "حلقة").await;
    // AF-030: Meet no longer needs the calendar or GOOGLE_MEET_ENABLED; it
    // needs a pasted link.
    let (st, body) = h
        .call("PUT", &format!("/api/rooms/{room}/venue"), Some(&tok), Some(json!({"venue": "google_meet"})))
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "meet_link_required");
    let (st, body) = h
        .call(
            "PUT",
            &format!("/api/rooms/{room}/venue"),
            Some(&tok),
            Some(json!({"venue": "google_meet", "meet_link": "https://meet.google.com/abc-defg-hij"})),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["venue"], "google_meet");
    let (_, cfg) = h.call("GET", "/api/config", None, None).await;
    assert_eq!(cfg["google_calendar_enabled"], false);
    assert_eq!(cfg["google_meet_enabled"], false);
    h.finish().await;
}

#[tokio::test]
async fn single_session_create_edit_cancel_delete() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (student, student_email) = h.user("student", "Student").await;
    let room = h.room(teacher, "حلقة الفجر").await;
    h.enroll(room, student).await;
    h.connect(teacher).await;
    let tok = h.token(teacher, "teacher");

    let at = next_weekday_at(Weekday::Mon, 19);
    let (st, created) = h
        .call(
            "POST",
            "/api/sessions",
            Some(&tok),
            Some(json!({"room_id": room, "scheduled_at": at, "duration_minutes": 45})),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{created}");
    let sid = created["sessions"][0]["id"].as_str().unwrap().to_string();
    let queued: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM calendar_sync_jobs WHERE kind = 'room_sync' AND status = 'queued'")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(queued, 1, "job queued in the same transaction");

    let stats = h.drain().await;
    assert_eq!(stats.failed, 0, "{:?}", h.job_states().await);
    let ev = h.fake.by_unit(&format!("session:{sid}")).expect("event created");
    assert_eq!(ev["summary"], "حلقة الفجر — حلقة");
    assert_eq!(ev["guestsCanSeeOtherGuests"], false);
    assert_eq!(ev["guestsCanInviteOthers"], false);
    assert_eq!(ev["guestsCanModify"], false);
    assert_eq!(ev["start"]["timeZone"], "Asia/Muscat");
    assert!(ev["start"]["dateTime"].as_str().unwrap().ends_with("+04:00"));
    assert_eq!(ev["attendees"], json!([{"email": student_email}]));
    // AF-030: the join link of the series, first; the location is the link too.
    let join = h.join_link(room).await;
    let first_line = ev["description"].as_str().unwrap().lines().next().unwrap().to_string();
    assert!(first_line.contains(&join), "{first_line}");
    assert_eq!(ev["location"], join.as_str());
    let reqs = h.calendar_requests().await;
    let insert = reqs.iter().find(|r| r.method.as_str() == "POST").unwrap();
    assert_eq!(sends(insert).as_deref(), Some("all"));

    // Nothing changed: a new job makes no Calendar call (hash skip).
    let before = h.calendar_requests().await.len();
    maqraa::google::sync::enqueue_room_sync(&h.pool, room).await.unwrap();
    h.drain().await;
    assert_eq!(h.calendar_requests().await.len(), before, "unchanged event must not be patched");

    // Move it by an hour.
    let moved = at + Duration::hours(1);
    let (st, _) = h
        .call("PUT", &format!("/api/sessions/{sid}"), Some(&tok), Some(json!({"scheduled_at": moved})))
        .await;
    assert_eq!(st, StatusCode::OK);
    h.drain().await;
    let ev = h.fake.by_unit(&format!("session:{sid}")).unwrap();
    let start = DateTime::parse_from_rfc3339(ev["start"]["dateTime"].as_str().unwrap()).unwrap();
    assert_eq!(start.with_timezone(&Utc), moved);
    let patch = h.calendar_requests().await.into_iter().rev().find(|r| r.method.as_str() == "PATCH").unwrap();
    assert_eq!(sends(&patch).as_deref(), Some("all"));

    // Cancel it: the event is cancelled in Google.
    let event_id = ev["id"].as_str().unwrap().to_string();
    let (st, _) = h
        .call("PUT", &format!("/api/sessions/{sid}"), Some(&tok), Some(json!({"status": "cancelled"})))
        .await;
    assert_eq!(st, StatusCode::OK);
    h.drain().await;
    assert_eq!(h.fake.event(&event_id).unwrap()["status"], "cancelled");
    let links: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM google_event_links").fetch_one(&h.pool).await.unwrap();
    assert_eq!(links, 0);

    // Create another and delete it.
    let (_, created) = h
        .call(
            "POST",
            "/api/sessions",
            Some(&tok),
            Some(json!({"room_id": room, "scheduled_at": at + Duration::days(1), "duration_minutes": 30})),
        )
        .await;
    let sid2 = created["sessions"][0]["id"].as_str().unwrap().to_string();
    h.drain().await;
    let ev2 = h.fake.by_unit(&format!("session:{sid2}")).expect("second event");
    let (st, _) = h.call("DELETE", &format!("/api/sessions/{sid2}"), Some(&tok), None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    h.drain().await;
    assert_eq!(h.fake.event(ev2["id"].as_str().unwrap()).unwrap()["status"], "cancelled");
    let deletes: Vec<_> = h.calendar_requests().await.into_iter().filter(|r| r.method.as_str() == "DELETE").collect();
    assert_eq!(deletes.len(), 2);
    assert!(deletes.iter().all(|r| sends(r).as_deref() == Some("all")));
    h.finish().await;
}

#[tokio::test]
async fn weekly_group_is_one_series_with_instance_changes_and_group_delete() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let room = h.room(teacher, "حلقة المساء").await;
    h.connect(teacher).await;
    let tok = h.token(teacher, "teacher");
    let first = next_weekday_at(Weekday::Mon, 18);
    let (st, created) = h
        .call(
            "POST",
            "/api/sessions",
            Some(&tok),
            Some(json!({"room_id": room, "scheduled_at": first, "duration_minutes": 60,
                        "repeat_days": [0, 2], "repeat_weeks": 3, "title": "مراجعة"})),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{created}");
    let sessions = created["sessions"].as_array().unwrap().clone();
    assert_eq!(sessions.len(), 6);
    let group = sessions[0]["recurrence_group_id"].as_str().unwrap().to_string();
    h.drain().await;

    let ev = h.fake.by_unit(&format!("group:{group}")).expect("one series");
    assert_eq!(h.fake.live_events().len(), 1, "a series is one event, not one per session");
    let last: DateTime<Utc> = serde_json::from_value(sessions[5]["scheduled_at"].clone()).unwrap();
    let rule = ev["recurrence"][0].as_str().unwrap();
    assert_eq!(rule, format!("RRULE:FREQ=WEEKLY;BYDAY=MO,WE;UNTIL={}", last.format("%Y%m%dT%H%M%SZ")));
    assert_eq!(ev["summary"], "حلقة المساء — مراجعة");
    // AF-030: the weekly event carries the same join link.
    let join = h.join_link(room).await;
    assert!(ev["description"].as_str().unwrap().contains(&join));
    assert_eq!(ev["location"], join.as_str());
    let event_id = ev["id"].as_str().unwrap().to_string();
    assert_eq!(h.fake.instances(&event_id, None).len(), 6);

    // Cancel the second row and move the third by 30 minutes.
    let s2 = sessions[1]["id"].as_str().unwrap();
    let s3 = sessions[2]["id"].as_str().unwrap();
    let s3_at: DateTime<Utc> = serde_json::from_value(sessions[2]["scheduled_at"].clone()).unwrap();
    h.call("PUT", &format!("/api/sessions/{s2}"), Some(&tok), Some(json!({"status": "cancelled"}))).await;
    h.call("PUT", &format!("/api/sessions/{s3}"), Some(&tok), Some(json!({"scheduled_at": s3_at + Duration::minutes(30)})))
        .await;
    h.drain().await;
    let inst = h.fake.instances(&event_id, None);
    let s2_at: DateTime<Utc> = serde_json::from_value(sessions[1]["scheduled_at"].clone()).unwrap();
    let find = |orig: DateTime<Utc>| {
        inst.iter()
            .find(|i| {
                DateTime::parse_from_rfc3339(i["originalStartTime"]["dateTime"].as_str().unwrap()).unwrap() == orig
            })
            .cloned()
            .unwrap()
    };
    assert_eq!(find(s2_at)["status"], "cancelled");
    let moved = find(s3_at);
    assert_eq!(
        DateTime::parse_from_rfc3339(moved["start"]["dateTime"].as_str().unwrap()).unwrap(),
        s3_at + Duration::minutes(30)
    );
    assert_eq!(moved["status"], "confirmed");
    assert_eq!(h.fake.live_events().len(), 1, "instance edits stay inside the series");

    // Delete the group: the series goes.
    let (st, body) = h.call("DELETE", &format!("/api/sessions/group/{group}"), Some(&tok), None).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    h.drain().await;
    assert_eq!(h.fake.event(&event_id).unwrap()["status"], "cancelled");
    assert!(h.job_states().await.iter().all(|(_, s, _)| s == "done" || s == "skipped"));
    h.finish().await;
}

#[tokio::test]
async fn schedule_rows_with_the_same_time_merge_into_one_series() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let room = h.room(teacher, "حلقة الأسبوع").await;
    h.connect(teacher).await;
    let tok = h.token(teacher, "teacher");
    for day in [6, 1] {
        let (st, body) = h
            .call(
                "POST",
                "/api/schedules",
                Some(&tok),
                Some(json!({"room_id": room, "day_of_week": day, "start_time_minutes": 1140, "duration_minutes": 60})),
            )
            .await;
        assert!(st.is_success(), "{body}");
    }
    let (st, body) = h
        .call("POST", "/api/schedules/generate", Some(&tok), Some(json!({"room_id": room, "weeks": 2})))
        .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(body["created"].as_i64().unwrap() >= 3);
    h.drain().await;
    let events = h.fake.live_events();
    assert_eq!(events.len(), 1, "{events:?}");
    let rule = events[0]["recurrence"][0].as_str().unwrap();
    assert!(rule.starts_with("RRULE:FREQ=WEEKLY;BYDAY=TU,SU;UNTIL="), "{rule}");
    assert!(events[0]["extendedProperties"]["private"]["afifa_unit"]
        .as_str()
        .unwrap()
        .starts_with(&format!("sched:{room}:1140:60")));
    h.finish().await;
}

#[tokio::test]
async fn enrol_and_remove_student_patch_the_guest_list() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (admin, _) = h.user("admin", "Admin").await;
    let (student, student_email) = h.user("student", "Student").await;
    let room = h.room(teacher, "حلقة").await;
    h.connect(teacher).await;
    let ttok = h.token(teacher, "teacher");
    let atok = h.token(admin, "admin");
    let at = next_weekday_at(Weekday::Tue, 17);
    h.call("POST", "/api/sessions", Some(&ttok), Some(json!({"room_id": room, "scheduled_at": at}))).await;
    h.drain().await;
    let ev = h.fake.live_events().pop().unwrap();
    assert_eq!(ev["attendees"], json!([]));

    let (st, body) = h
        .call("POST", &format!("/api/rooms/{room}/enrollments"), Some(&atok), Some(json!({"student_id": student})))
        .await;
    assert_eq!(st, StatusCode::CREATED, "{body}");
    let enrollment_id = body["id"].as_str().unwrap().to_string();
    let job: (String, Value) = sqlx::query_as("SELECT kind, payload FROM calendar_sync_jobs WHERE status = 'queued'")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(job.0, "attendees");
    assert_eq!(job.1["send_updates"], "all");
    h.drain().await;
    let ev = h.fake.event(ev["id"].as_str().unwrap()).unwrap();
    assert_eq!(ev["attendees"], json!([{"email": student_email}]));
    let patch = h.calendar_requests().await.into_iter().rev().find(|r| r.method.as_str() == "PATCH").unwrap();
    assert_eq!(sends(&patch).as_deref(), Some("all"));
    let patch_body: Value = serde_json::from_slice(&patch.body).unwrap();
    assert_eq!(patch_body, json!({"attendees": [{"email": student_email}]}), "attendees-only patch");

    let (st, _) = h
        .call("DELETE", &format!("/api/rooms/{room}/enrollments/{enrollment_id}"), Some(&ttok), None)
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    h.drain().await;
    let ev = h.fake.event(ev["id"].as_str().unwrap()).unwrap();
    assert_eq!(ev["attendees"], json!([]));
    // A normal removal: Google sends the student a cancellation.
    let patch = h.calendar_requests().await.into_iter().rev().find(|r| r.method.as_str() == "PATCH").unwrap();
    assert_eq!(sends(&patch).as_deref(), Some("all"));
    h.finish().await;
}

#[tokio::test]
async fn attendees_job_mode_no_longer_decides_who_gets_an_e_mail() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (student, _) = h.user("student", "Student").await;
    let room = h.room(teacher, "حلقة").await;
    h.enroll(room, student).await;
    h.connect(teacher).await;
    let tok = h.token(teacher, "teacher");
    h.call("POST", "/api/sessions", Some(&tok), Some(json!({"room_id": room, "scheduled_at": next_weekday_at(Weekday::Wed, 16)})))
        .await;
    h.drain().await;
    // A normal removal queued as a "none" job: the student did not turn
    // invites off, so Google still sends the cancellation (all).
    sqlx::query("DELETE FROM enrollments WHERE student_id = $1").bind(student).execute(&h.pool).await.unwrap();
    enqueue_room_attendees_sync(&h.pool, room, SendUpdates::None).await.unwrap();
    // Coalesced: a second call while queued adds nothing.
    enqueue_room_attendees_sync(&h.pool, room, SendUpdates::None).await.unwrap();
    let queued: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM calendar_sync_jobs WHERE status = 'queued'")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(queued, 1);
    h.drain().await;
    let patch = h.calendar_requests().await.into_iter().rev().find(|r| r.method.as_str() == "PATCH").unwrap();
    assert_eq!(sends(&patch).as_deref(), Some("all"));
    assert_eq!(h.fake.live_events()[0]["attendees"], json!([]));
    h.finish().await;
}

/// `(sendUpdates, attendees, body)` of every PATCH after the first `skip` Calendar calls.
async fn patches_after(h: &Harness, skip: usize) -> Vec<(String, Value, Value)> {
    h.calendar_requests()
        .await
        .into_iter()
        .skip(skip)
        .filter(|r| r.method.as_str() == "PATCH")
        .map(|r| {
            let body: Value = serde_json::from_slice(&r.body).unwrap();
            (sends(&r).unwrap_or_default(), body["attendees"].clone(), body)
        })
        .collect()
}

fn guest_list(emails: &[&str]) -> Value {
    let mut v: Vec<&str> = emails.to_vec();
    v.sort();
    Value::Array(v.into_iter().map(|e| json!({ "email": e })).collect())
}

#[tokio::test]
async fn af013_opt_out_queued_before_an_enrolment_still_invites_the_new_student() {
    // Review finding 3, scenario A.
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (admin, _) = h.user("admin", "Admin").await;
    let (a, a_email) = h.user("student", "Amina").await;
    let (b, b_email) = h.user("student", "Badria").await;
    let (c, c_email) = h.user("student", "Chiara").await;
    let room = h.room(teacher, "حلقة").await;
    h.enroll(room, a).await;
    h.enroll(room, c).await;
    h.connect(teacher).await;
    let ttok = h.token(teacher, "teacher");
    create_session(&h, &ttok, room, next_weekday_at(Weekday::Thu, 16)).await;
    h.drain().await;
    assert_eq!(h.fake.live_events()[0]["attendees"], guest_list(&[&a_email, &c_email]));
    let before = h.calendar_requests().await.len();

    // A turns invitations off (a guest-list job is queued), then B is enrolled
    // before the worker runs.
    let (st, body) = h
        .call("PUT", "/api/notification-preferences", Some(&h.token(a, "student")), Some(json!({"calendar_invites": false})))
        .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let (st, body) = h
        .call("POST", &format!("/api/rooms/{room}/enrollments"), Some(&h.token(admin, "admin")), Some(json!({"student_id": b})))
        .await;
    assert_eq!(st, StatusCode::CREATED, "{body}");
    h.drain().await;

    let patches = patches_after(&h, before).await;
    let summary: Vec<(String, Value)> = patches.iter().map(|(s, a, _)| (s.clone(), a.clone())).collect();
    assert_eq!(
        summary,
        vec![
            // A leaves without an e-mail ...
            ("none".to_string(), guest_list(&[&c_email])),
            // ... and B is added with Google's invitation.
            ("all".to_string(), guest_list(&[&b_email, &c_email])),
        ]
    );
    assert_eq!(h.fake.live_events()[0]["attendees"], guest_list(&[&b_email, &c_email]));
    h.finish().await;
}

#[tokio::test]
async fn af013_room_sync_before_the_opt_out_job_removes_the_student_silently() {
    // Review finding 3, scenario B.
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (a, a_email) = h.user("student", "Amina").await;
    let (c, c_email) = h.user("student", "Chiara").await;
    let room = h.room(teacher, "حلقة").await;
    h.enroll(room, a).await;
    h.enroll(room, c).await;
    h.connect(teacher).await;
    let ttok = h.token(teacher, "teacher");
    let sid = create_session(&h, &ttok, room, next_weekday_at(Weekday::Sun, 16)).await;
    h.drain().await;
    assert_eq!(h.fake.live_events()[0]["attendees"], guest_list(&[&a_email, &c_email]));
    let before = h.calendar_requests().await.len();

    // The teacher edits the session (a room sync is queued), then A turns invitations off.
    let (st, body) = h
        .call("PUT", &format!("/api/sessions/{sid}"), Some(&ttok), Some(json!({"title": "مراجعة"})))
        .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    h.call("PUT", "/api/notification-preferences", Some(&h.token(a, "student")), Some(json!({"calendar_invites": false})))
        .await;
    h.drain().await;

    let patches = patches_after(&h, before).await;
    assert_eq!(patches.len(), 2, "{patches:?}");
    // First A is removed on its own, without an e-mail.
    assert_eq!(patches[0].0, "none");
    assert_eq!(patches[0].2, json!({ "attendees": guest_list(&[&c_email]) }));
    // Then the edit goes out to the remaining guests.
    assert_eq!(patches[1].0, "all");
    assert_eq!(patches[1].1, guest_list(&[&c_email]));
    assert!(patches[1].2["summary"].as_str().unwrap().contains("مراجعة"));
    // No PATCH with sendUpdates=all ever dropped A.
    assert!(patches.iter().all(|(s, att, _)| s == "none" || !att.to_string().contains(&a_email)));
    h.finish().await;
}

#[tokio::test]
async fn af013_cancelling_after_an_opt_out_sends_the_cancellation_only_to_the_others() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (a, _) = h.user("student", "Amina").await;
    let (c, c_email) = h.user("student", "Chiara").await;
    let room = h.room(teacher, "حلقة").await;
    h.enroll(room, a).await;
    h.enroll(room, c).await;
    h.connect(teacher).await;
    let ttok = h.token(teacher, "teacher");
    let sid = create_session(&h, &ttok, room, next_weekday_at(Weekday::Mon, 16)).await;
    h.drain().await;
    let before = h.calendar_requests().await.len();

    // The session is cancelled, then A turns invitations off, before the worker runs.
    let (st, _) = h
        .call("PUT", &format!("/api/sessions/{sid}"), Some(&ttok), Some(json!({"status": "cancelled"})))
        .await;
    assert_eq!(st, StatusCode::OK);
    h.call("PUT", "/api/notification-preferences", Some(&h.token(a, "student")), Some(json!({"calendar_invites": false})))
        .await;
    h.drain().await;

    let calls: Vec<(String, String)> = h
        .calendar_requests()
        .await
        .into_iter()
        .skip(before)
        .filter(|r| r.method.as_str() != "GET")
        .map(|r| (r.method.to_string(), sends(&r).unwrap_or_default()))
        .collect();
    assert_eq!(
        calls,
        vec![("PATCH".to_string(), "none".to_string()), ("DELETE".to_string(), "all".to_string())],
        "A leaves silently before Google sends the cancellation"
    );
    let patch = patches_after(&h, before).await;
    assert_eq!(patch[0].1, guest_list(&[&c_email]));
    h.finish().await;
}

#[tokio::test]
async fn af013_calendar_invites_off_removes_the_guest_silently_and_on_adds_them_back() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (a, a_email) = h.user("student", "Amina").await;
    let (b, b_email) = h.user("student", "Badria").await;
    let room = h.room(teacher, "حلقة").await;
    h.enroll(room, a).await;
    h.enroll(room, b).await;
    h.connect(teacher).await;
    let ttok = h.token(teacher, "teacher");
    let atok = h.token(a, "student");
    let (_, created) = h
        .call("POST", "/api/sessions", Some(&ttok), Some(json!({"room_id": room, "scheduled_at": next_weekday_at(Weekday::Thu, 16)})))
        .await;
    let sid = created["sessions"][0]["id"].as_str().unwrap().to_string();
    h.drain().await;
    let mut both = vec![a_email.clone(), b_email.clone()];
    both.sort();
    let guests = |ev: &Value| {
        let mut v: Vec<String> = ev["attendees"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["email"].as_str().unwrap().to_string())
            .collect();
        v.sort();
        v
    };
    assert_eq!(guests(&h.fake.live_events()[0]), both, "default: every student is a guest");

    // Student A turns Google Calendar invitations off.
    let (st, body) = h
        .call("PUT", "/api/notification-preferences", Some(&atok), Some(json!({"calendar_invites": false})))
        .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["calendar_invites"], false);
    h.drain().await;
    let patch = h.calendar_requests().await.into_iter().rev().find(|r| r.method.as_str() == "PATCH").unwrap();
    assert_eq!(sends(&patch).as_deref(), Some("none"), "no cancellation email to the student who opted out");
    assert_eq!(guests(&h.fake.live_events()[0]), vec![b_email.clone()]);

    // The session is still shown to A in Afifa.
    let (st, _) = h.call("GET", &format!("/api/sessions/{sid}"), Some(&atok), None).await;
    assert_eq!(st, StatusCode::OK);

    // A new session also leaves A out.
    h.call("POST", "/api/sessions", Some(&ttok), Some(json!({"room_id": room, "scheduled_at": next_weekday_at(Weekday::Sat, 16)})))
        .await;
    h.drain().await;
    for ev in h.fake.live_events() {
        assert_eq!(guests(&ev), vec![b_email.clone()]);
    }

    // Turning it back on adds A again, with Google's invitation.
    h.call("PUT", "/api/notification-preferences", Some(&atok), Some(json!({"calendar_invites": true})))
        .await;
    h.drain().await;
    let patch = h.calendar_requests().await.into_iter().rev().find(|r| r.method.as_str() == "PATCH").unwrap();
    assert_eq!(sends(&patch).as_deref(), Some("all"));
    for ev in h.fake.live_events() {
        assert_eq!(guests(&ev), both);
    }
    h.finish().await;
}

#[tokio::test]
async fn meet_venue_asks_google_for_no_conference_and_leaves_the_event_alone() {
    // AF-030 (plan 5.2, 7.2 rows 11-12): the calendar never requests a Meet
    // link (`conferenceData`); the description and the location carry the
    // join link and the fixed sentence whatever the mode, so a switch to Meet
    // changes nothing in Google Calendar (no patch, so no "event updated"
    // mail). `join-meet` is gone (410).
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (student, _) = h.user("student", "Student").await;
    let room = h.room(teacher, "حلقة").await;
    h.enroll(room, student).await;
    let ttok = h.token(teacher, "teacher");
    let stok = h.token(student, "student");

    // Meet needs a pasted link (no longer a connected calendar).
    let (st, body) = h
        .call("PUT", &format!("/api/rooms/{room}/venue"), Some(&ttok), Some(json!({"venue": "google_meet"})))
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "meet_link_required");
    h.connect(teacher).await;
    let pasted = "https://meet.google.com/pst-link-abc";
    let sid = create_session(&h, &ttok, room, Utc::now() + Duration::minutes(10)).await;
    let other = create_session(&h, &ttok, room, Utc::now() + Duration::days(3)).await;
    h.drain().await;
    let join = h.join_link(room).await;
    let before = h.fake.by_unit(&format!("session:{sid}")).expect("event");
    let desc = before["description"].as_str().unwrap().to_string();
    assert!(desc.starts_with(&format!("رابط الانضمام في عفيفة: {join}")), "{desc}");
    assert!(desc.contains(maqraa::notifications::join_sentence("ar")), "{desc}");
    assert!(desc.contains(maqraa::notifications::join_sentence("en")), "{desc}");
    assert_eq!(before["location"], join.as_str());
    let requests_before = h.calendar_requests().await.len();

    // The series goes to Meet with a pasted link; then one حلقة back to the
    // Afifa room and the other to Meet with a link of its own.
    let (st, body) = h
        .call(
            "PUT",
            &format!("/api/rooms/{room}/venue"),
            Some(&ttok),
            Some(json!({"venue": "google_meet", "meet_link": pasted})),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    h.drain().await;
    let (st, _) = h
        .call("PUT", &format!("/api/sessions/{other}/venue"), Some(&ttok), Some(json!({"venue": "livekit"})))
        .await;
    assert_eq!(st, StatusCode::OK);
    h.drain().await;

    let reqs = h.calendar_requests().await;
    for r in &reqs {
        let body: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
        assert!(body.get("conferenceData").is_none(), "{} asked for a conference: {body}", r.method);
        // AF-035 (plan 6): every write at version 1, with no conference asked for.
        if matches!(r.method.as_str(), "POST" | "PATCH") {
            assert_eq!(
                query(r, "conferenceDataVersion").as_deref(),
                Some("1"),
                "{}",
                r.url
            );
        }
        assert!(!String::from_utf8_lossy(&r.body).contains("meet.google.com"), "{}", r.url);
    }
    let writes_after: Vec<_> = reqs[requests_before..]
        .iter()
        .filter(|r| matches!(r.method.as_str(), "POST" | "PATCH" | "PUT" | "DELETE"))
        .collect();
    assert!(writes_after.is_empty(), "a mode change wrote to Google: {writes_after:?}");
    let after = h.fake.by_unit(&format!("session:{sid}")).expect("event");
    assert_eq!(after["description"], before["description"], "description equal in both modes");
    assert_eq!(after["location"], before["location"], "location equal in both modes");
    assert!(after.get("conferenceData").is_none());
    let meet: Option<String> = sqlx::query_scalar("SELECT meet_url FROM sessions WHERE id = $1::uuid")
        .bind(&sid)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(meet, None, "no calendar-made link");

    // The student sees the mode and that a link exists, never the address.
    let (_, detail) = h.call("GET", &format!("/api/sessions/{sid}"), Some(&stok), None).await;
    assert_eq!(detail["venue"], "google_meet");
    assert_eq!(detail["has_meet_link"], true);
    assert!(detail["meet_url"].is_null(), "{detail}");
    // join-meet is gone.
    for tok in [&stok, &ttok] {
        let (st, body) = h.call("POST", &format!("/api/sessions/{sid}/join-meet"), Some(tok), None).await;
        assert_eq!(st, StatusCode::GONE);
        assert_eq!(body, json!({"error": "gone", "code": "gone"}));
    }
    h.finish().await;
}

#[tokio::test]
async fn an_event_made_with_a_meet_conference_loses_it_at_the_next_sync() {
    // AF-030: an event AF-009 made with a Google Meet conference is patched
    // with `conferenceData: null` (and the calendar-made link blanked).
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let room = h.room(teacher, "حلقة").await;
    h.connect(teacher).await;
    let ttok = h.token(teacher, "teacher");
    let sid = create_session(&h, &ttok, room, Utc::now() + Duration::days(1)).await;
    h.drain().await;
    let ev = h.fake.by_unit(&format!("session:{sid}")).expect("event");
    let event_id = ev["id"].as_str().unwrap().to_string();
    // As AF-009 left it: a conference on the event, the link noted.
    {
        let mut st = h.fake.state.lock().unwrap();
        let e = st.events.get_mut(&event_id).unwrap();
        e["conferenceData"] = meet_success(&event_id, Some("https://meet.google.com/old-link-abc"));
    }
    sqlx::query("UPDATE google_event_links SET venue = 'google_meet', meet_url = 'https://meet.google.com/old-link-abc', meet_status = 'success' WHERE google_event_id = $1")
        .bind(&event_id)
        .execute(&h.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET meet_url = 'https://meet.google.com/old-link-abc' WHERE id = $1::uuid")
        .bind(&sid)
        .execute(&h.pool)
        .await
        .unwrap();
    maqraa::google::sync::enqueue_room_sync(&h.pool, room).await.unwrap();
    h.drain().await;
    let patch = h
        .calendar_requests()
        .await
        .into_iter()
        .rev()
        .find(|r| r.method.as_str() == "PATCH")
        .expect("a patch");
    let body: Value = serde_json::from_slice(&patch.body).unwrap();
    assert!(body["conferenceData"].is_null() && body.as_object().unwrap().contains_key("conferenceData"), "{body}");
    assert_eq!(query(&patch, "conferenceDataVersion").as_deref(), Some("1"));
    let ev = h.fake.by_unit(&format!("session:{sid}")).expect("event");
    assert!(ev.get("conferenceData").is_none(), "{ev}");
    let meet: Option<String> = sqlx::query_scalar("SELECT meet_url FROM sessions WHERE id = $1::uuid")
        .bind(&sid)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(meet, None);
    h.finish().await;
}

#[tokio::test]
async fn disconnect_revokes_the_token_through_the_worker() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    h.connect(teacher).await;
    let tok = h.token(teacher, "teacher");
    let (st, _) = h.call("DELETE", "/api/google/calendar", Some(&tok), None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let creds: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM google_credentials").fetch_one(&h.pool).await.unwrap();
    assert_eq!(creds, 0);
    let revoke_calls = |reqs: &[wiremock::Request]| reqs.iter().filter(|r| r.url.path() == "/revoke").count();
    assert_eq!(revoke_calls(&h.google.received_requests().await.unwrap()), 0, "never inside the request");

    let stats = h.drain().await;
    assert_eq!(stats.revoked, 1);
    let reqs = h.google.received_requests().await.unwrap();
    let revoke = reqs.iter().find(|r| r.url.path() == "/revoke").expect("revoke called");
    assert!(String::from_utf8_lossy(&revoke.body).contains("token=1%2F%2Ftest-refresh-token"));
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM google_token_revocations").fetch_one(&h.pool).await.unwrap();
    assert_eq!(left, 0);
    assert!(h.job_states().await.iter().all(|(_, s, _)| s != "queued"), "queued jobs dropped");
    let (_, status) = h.call("GET", "/api/google/calendar/status", Some(&tok), None).await;
    assert_eq!(status["connected"], false);
    h.finish().await;
}

#[tokio::test]
async fn invalid_grant_marks_the_credential_as_error() {
    let Some(h) = harness().await else { return };
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("grant_type=refresh_token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": "invalid_grant", "error_description": "Token has been expired or revoked."
        })))
        .with_priority(1)
        .mount(&h.google)
        .await;
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let room = h.room(teacher, "حلقة").await;
    h.connect(teacher).await;
    let tok = h.token(teacher, "teacher");
    h.call("POST", "/api/sessions", Some(&tok), Some(json!({"room_id": room, "scheduled_at": next_weekday_at(Weekday::Thu, 18)})))
        .await;
    let stats = h.drain().await;
    assert!(stats.failed >= 1, "{stats:?}");
    let (status, err): (String, Option<String>) =
        sqlx::query_as("SELECT status, last_error FROM google_credentials WHERE user_id = $1")
            .bind(teacher)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(status, "error");
    assert_eq!(err.as_deref(), Some("invalid_grant"));
    assert!(h.calendar_requests().await.is_empty(), "no Calendar call without a token");
    let (_, st) = h.call("GET", "/api/google/calendar/status", Some(&tok), None).await;
    assert_eq!(st["status"], "error");
    assert_eq!(st["last_error"], "invalid_grant");
    // New changes are not queued for a broken connection.
    h.call("POST", "/api/sessions", Some(&tok), Some(json!({"room_id": room, "scheduled_at": next_weekday_at(Weekday::Fri, 18)})))
        .await;
    let queued: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM calendar_sync_jobs WHERE status = 'queued'")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(queued, 0);
    h.finish().await;
}

#[tokio::test]
async fn quota_exceeded_pauses_the_teacher_for_an_hour() {
    let Some(h) = harness().await else { return };
    Mock::given(method("POST"))
        .and(path("/calendar/v3/calendars/primary/events"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({"error": {
            "code": 403, "message": "Calendar usage limits exceeded.",
            "errors": [{"domain": "usageLimits", "reason": "quotaExceeded", "message": "Calendar usage limits exceeded."}]
        }})))
        .with_priority(1)
        .mount(&h.google)
        .await;
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let room = h.room(teacher, "حلقة").await;
    h.connect(teacher).await;
    let tok = h.token(teacher, "teacher");
    h.call("POST", "/api/sessions", Some(&tok), Some(json!({"room_id": room, "scheduled_at": next_weekday_at(Weekday::Sat, 18)})))
        .await;
    let stats = h.drain().await;
    assert!(stats.paused >= 1, "{stats:?}");
    let (paused_until, last_quota): (Option<DateTime<Utc>>, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT paused_until, last_quota_exceeded_at FROM google_credentials WHERE user_id = $1")
            .bind(teacher)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    let paused_until = paused_until.expect("paused");
    assert!(paused_until > Utc::now() + Duration::minutes(55));
    assert!(last_quota.is_some());
    let (status, attempts): (String, i32) = sqlx::query_as(
        "SELECT status, attempts FROM calendar_sync_jobs WHERE last_error = 'quota_exceeded'",
    )
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(status, "queued", "job waits, it is not failed");
    assert_eq!(attempts, 0, "quota pauses do not use up attempts");
    // While paused the worker leaves the teacher alone, even when the job is due.
    let posts_before = h.calendar_requests().await.iter().filter(|r| r.method.as_str() == "POST").count();
    let stats = h.drain().await;
    assert_eq!(stats.processed, 0);
    let posts_after = h.calendar_requests().await.iter().filter(|r| r.method.as_str() == "POST").count();
    assert_eq!(posts_before, posts_after);
    // The admin card shows it.
    let (admin, _) = h.user("admin", "Admin").await;
    let (st, card) = h.call("GET", "/api/admin/google", Some(&h.token(admin, "admin")), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(card["paused_teachers"], 1);
    assert!(card["last_quota_exceeded_at"].is_string());
    // The paused job plus the room job queued behind it for the same teacher.
    assert_eq!(card["queue_length"], 2);
    h.finish().await;
}

#[tokio::test]
async fn retried_insert_adopts_the_existing_event_instead_of_duplicating() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let room = h.room(teacher, "حلقة").await;
    h.connect(teacher).await;
    let tok = h.token(teacher, "teacher");
    let (_, created) = h
        .call("POST", "/api/sessions", Some(&tok), Some(json!({"room_id": room, "scheduled_at": next_weekday_at(Weekday::Sun, 18)})))
        .await;
    let sid = created["sessions"][0]["id"].as_str().unwrap().to_string();
    // A previous attempt created the event but crashed before saving the link.
    h.fake.put_raw(
        "evOld",
        json!({"id": "evOld", "status": "confirmed", "summary": "old",
               "extendedProperties": {"private": {"afifa_unit": format!("session:{sid}")}}}),
    );
    h.drain().await;
    let posts = h.calendar_requests().await.iter().filter(|r| r.method.as_str() == "POST").count();
    assert_eq!(posts, 0, "no second insert");
    let ev = h.fake.event("evOld").unwrap();
    assert_eq!(ev["summary"], "حلقة — حلقة", "adopted event is brought up to date");
    let link: String = sqlx::query_scalar("SELECT google_event_id FROM google_event_links")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(link, "evOld");
    h.finish().await;
}

#[tokio::test]
async fn admin_can_retry_a_failed_job_and_meet_sessions_auto_complete() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (admin, _) = h.user("admin", "Admin").await;
    let room = h.room(teacher, "حلقة").await;
    h.connect(teacher).await;
    let job_id: Uuid = sqlx::query_scalar(
        "INSERT INTO calendar_sync_jobs (kind, organizer_id, payload, status, attempts, last_error) \
         VALUES ('room_sync', $1, jsonb_build_object('room_id', $2::uuid), 'failed', 8, 'Server') RETURNING id",
    )
    .bind(teacher)
    .bind(room)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    let atok = h.token(admin, "admin");
    let (st, card) = h.call("GET", "/api/admin/google", Some(&atok), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(card["failed_jobs"], 1);
    assert_eq!(card["connected_teachers"], 1);
    assert_eq!(card["calendar_enabled"], true);
    assert_eq!(card["sign_in_enabled"], true);
    assert_eq!(card["lifetime_grants"], 1);
    let (st, _) = h.call("GET", "/api/admin/google", Some(&h.token(teacher, "teacher")), None).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, body) = h.call("POST", &format!("/api/admin/google/jobs/{job_id}/retry"), Some(&atok), None).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let (status, attempts): (String, i32) = sqlx::query_as("SELECT status, attempts FROM calendar_sync_jobs WHERE id = $1")
        .bind(job_id)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!((status.as_str(), attempts), ("queued", 0));

    // D10: a Meet session still in progress 30 minutes after its end is completed.
    sqlx::query("UPDATE rooms SET venue = 'google_meet' WHERE id = $1").bind(room).execute(&h.pool).await.unwrap();
    let stale: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, now() - interval '2 hours', 60, 'in_progress') RETURNING id",
    )
    .bind(room)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    let fresh: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, now() - interval '70 minutes', 60, 'in_progress') RETURNING id",
    )
    .bind(room)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    let livekit = Arc::new(LivekitClient::new(h.cfg.livekit.clone()).unwrap());
    let state = AppState::new(
        h.pool.clone(),
        StorageService::new(std::env::temp_dir().to_str().unwrap()),
        h.cfg.clone(),
        Arc::new(RoomManager::new()),
        livekit,
    );
    maqraa::google::handlers::complete_stale_sessions(&state, chrono::Utc::now()).await;
    let s1: String = sqlx::query_scalar("SELECT status::text FROM sessions WHERE id = $1").bind(stale).fetch_one(&h.pool).await.unwrap();
    let s2: String = sqlx::query_scalar("SELECT status::text FROM sessions WHERE id = $1").bind(fresh).fetch_one(&h.pool).await.unwrap();
    assert_eq!(s1, "completed");
    assert_eq!(s2, "in_progress", "only 30 minutes after the scheduled end");
    h.finish().await;
}

// ───────────────────── Meet venue fallbacks (review findings 4 and 7) ─────────────────────

async fn create_session(h: &Harness, tok: &str, room: Uuid, at: DateTime<Utc>) -> String {
    let (st, created) = h
        .call("POST", "/api/sessions", Some(tok), Some(json!({"room_id": room, "scheduled_at": at})))
        .await;
    assert_eq!(st, StatusCode::CREATED, "{created}");
    created["sessions"][0]["id"].as_str().unwrap().to_string()
}

/// AF-009's calendar-made Meet series: mode Meet without a pasted link (the
/// API now needs one, AF-030), so it is set in the table.
async fn set_room_meet(h: &Harness, room: Uuid, _tok: &str) {
    sqlx::query("UPDATE rooms SET venue = 'google_meet' WHERE id = $1")
        .bind(room)
        .execute(&h.pool)
        .await
        .unwrap();
}

async fn stored_venue(h: &Harness, sid: &str) -> (Option<String>, Option<String>) {
    sqlx::query_as("SELECT venue, meet_url FROM sessions WHERE id = $1::uuid")
        .bind(sid)
        .fetch_one(&h.pool)
        .await
        .unwrap()
}

async fn room_venue(h: &Harness, room: Uuid) -> String {
    sqlx::query_scalar("SELECT venue FROM rooms WHERE id = $1")
        .bind(room)
        .fetch_one(&h.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn disconnect_sends_meet_rooms_back_to_the_audio_room() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (student, _) = h.user("student", "Student").await;
    let room = h.room(teacher, "حلقة").await;
    h.enroll(room, student).await;
    h.connect(teacher).await;
    let ttok = h.token(teacher, "teacher");
    let stok = h.token(student, "student");

    // A Meet room: one session follows the room, one has its own Meet override,
    // one is running in Meet right now.
    set_room_meet(&h, room, &ttok).await;
    let follows = create_session(&h, &ttok, room, Utc::now() + Duration::minutes(10)).await;
    let own = create_session(&h, &ttok, room, Utc::now() + Duration::days(2)).await;
    sqlx::query("UPDATE sessions SET venue = 'google_meet' WHERE id = $1::uuid")
        .bind(&own)
        .execute(&h.pool)
        .await
        .unwrap();
    let running = create_session(&h, &ttok, room, Utc::now() + Duration::days(3)).await;
    h.drain().await;
    sqlx::query("UPDATE sessions SET status = 'in_progress' WHERE id = $1::uuid")
        .bind(&running)
        .execute(&h.pool)
        .await
        .unwrap();
    // AF-030: the calendar makes no Meet link any more.
    for sid in [&follows, &own, &running] {
        assert!(stored_venue(&h, sid).await.1.is_none(), "no Meet link created for {sid}");
    }

    let (st, _) = h.call("DELETE", "/api/google/calendar", Some(&ttok), None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    assert_eq!(room_venue(&h, room).await, "livekit");
    assert_eq!(stored_venue(&h, &own).await.0, None, "the override follows the room again");
    assert_eq!(stored_venue(&h, &running).await.0.as_deref(), Some("google_meet"), "a session running in Meet stays there");
    for sid in [&follows, &own] {
        let (_, detail) = h.call("GET", &format!("/api/sessions/{sid}"), Some(&stok), None).await;
        assert_eq!(detail["venue"], "livekit", "{detail}");
        assert!(detail["meet_url"].is_null(), "{detail}");
    }
    let (st, body) = h.call("POST", &format!("/api/sessions/{follows}/join-meet"), Some(&stok), None).await;
    assert_eq!(st, StatusCode::GONE);
    assert_eq!(body["error"], "gone");
    // AF-030: a calendar-made link alone no longer makes a حلقة Meet (no
    // pasted link): the running one is reported in the Afifa room.
    let (_, detail) = h.call("GET", &format!("/api/sessions/{running}"), Some(&stok), None).await;
    assert_eq!(detail["venue"], "livekit");
    assert!(detail["meet_url"].is_null());
    let (_, list) = h.call("GET", &format!("/api/rooms/{room}/sessions"), Some(&stok), None).await;
    let listed = list.as_array().unwrap().iter().find(|s| s["id"] == follows.as_str()).unwrap();
    assert_eq!(listed["venue"], "livekit");
    assert!(listed["meet_url"].is_null());
    h.finish().await;
}

#[tokio::test]
async fn failed_credential_sends_meet_rooms_back_to_the_audio_room() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (student, _) = h.user("student", "Student").await;
    let room = h.room(teacher, "حلقة").await;
    h.enroll(room, student).await;
    h.connect(teacher).await;
    let ttok = h.token(teacher, "teacher");
    let stok = h.token(student, "student");
    set_room_meet(&h, room, &ttok).await;
    let sid = create_session(&h, &ttok, room, Utc::now() + Duration::minutes(10)).await;

    // The refresh token stops working before the worker runs.
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("grant_type=refresh_token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({"error": "invalid_grant"})))
        .with_priority(1)
        .mount(&h.google)
        .await;
    h.drain().await;
    let status: String = sqlx::query_scalar("SELECT status FROM google_credentials WHERE user_id = $1")
        .bind(teacher)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(status, "error");
    assert_eq!(room_venue(&h, room).await, "livekit");

    // Students get the audio room instead of "preparing the link" forever.
    let (_, detail) = h.call("GET", &format!("/api/sessions/{sid}"), Some(&stok), None).await;
    assert_eq!(detail["venue"], "livekit");
    let (st, body) = h.call("POST", &format!("/api/sessions/{sid}/join-meet"), Some(&stok), None).await;
    assert_eq!(st, StatusCode::GONE);
    assert_eq!(body["error"], "gone");
    h.finish().await;
}

#[tokio::test]
async fn meet_sessions_without_a_link_use_the_audio_room_while_meet_is_off() {
    let Some(h) = harness_with(|g| g.meet_enabled = false).await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (student, _) = h.user("student", "Student").await;
    let room = h.room(teacher, "حلقة").await;
    h.enroll(room, student).await;
    let ttok = h.token(teacher, "teacher");
    let stok = h.token(student, "student");
    // Meet chosen for the series; AF-030: only a pasted link makes it Meet
    // (GOOGLE_MEET_ENABLED, off here, is no longer read).
    sqlx::query("UPDATE rooms SET venue = 'google_meet' WHERE id = $1")
        .bind(room)
        .execute(&h.pool)
        .await
        .unwrap();
    let linked = create_session(&h, &ttok, room, Utc::now() + Duration::minutes(10)).await;
    let waiting = create_session(&h, &ttok, room, Utc::now() + Duration::hours(3)).await;
    sqlx::query("UPDATE sessions SET meet_link = 'https://meet.google.com/abc-defg-hij' WHERE id = $1::uuid")
        .bind(&linked)
        .execute(&h.pool)
        .await
        .unwrap();
    // A calendar-made link alone does not make it Meet.
    sqlx::query("UPDATE sessions SET meet_url = 'https://meet.google.com/cal-made-xyz' WHERE id = $1::uuid")
        .bind(&waiting)
        .execute(&h.pool)
        .await
        .unwrap();

    let (_, detail) = h.call("GET", &format!("/api/sessions/{waiting}"), Some(&stok), None).await;
    assert_eq!(detail["venue"], "livekit");
    assert!(detail["meet_url"].is_null());
    assert_eq!(detail["has_meet_link"], false);

    // A session with its own pasted link is Meet; the address is never in
    // the session answer (AF-030: only the join link hands it out).
    let (_, detail) = h.call("GET", &format!("/api/sessions/{linked}"), Some(&stok), None).await;
    assert_eq!(detail["venue"], "google_meet");
    assert_eq!(detail["has_meet_link"], true);
    assert!(detail["meet_url"].is_null(), "{detail}");
    let (st, _) = h.call("POST", &format!("/api/sessions/{linked}/join-meet"), Some(&stok), None).await;
    assert_eq!(st, StatusCode::GONE);

    let (_, upcoming) = h.call("GET", "/api/sessions/upcoming", Some(&stok), None).await;
    let venue_of = |id: &str| {
        upcoming.as_array().unwrap().iter().find(|s| s["id"] == id).map(|s| s["venue"].clone()).unwrap()
    };
    assert_eq!(venue_of(&waiting), "livekit");
    assert_eq!(venue_of(&linked), "google_meet");
    h.finish().await;
}

#[tokio::test]
async fn a_conference_link_that_is_not_google_meet_is_never_stored() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (student, _) = h.user("student", "Student").await;
    let room = h.room(teacher, "حلقة").await;
    h.enroll(room, student).await;
    h.connect(teacher).await;
    let ttok = h.token(teacher, "teacher");
    let stok = h.token(student, "student");
    // Someone who can edit the teacher's event put another address in its conference data.
    h.fake.state.lock().unwrap().meet_uri = Some("https://meet.google.com.evil.example/abc-defg-hij".into());
    set_room_meet(&h, room, &ttok).await;
    let sid = create_session(&h, &ttok, room, Utc::now() + Duration::minutes(10)).await;
    h.drain().await;

    assert_eq!(stored_venue(&h, &sid).await.1, None, "foreign link stored");
    let (_, detail) = h.call("GET", &format!("/api/sessions/{sid}"), Some(&stok), None).await;
    assert!(detail["meet_url"].is_null());
    // AF-030: no conference is requested at all; join-meet is gone.
    for r in h.calendar_requests().await {
        let body: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
        assert!(body.get("conferenceData").is_none(), "{body}");
    }
    let (st, _) = h.call("POST", &format!("/api/sessions/{sid}/join-meet"), Some(&stok), None).await;
    assert_eq!(st, StatusCode::GONE);
    let ev = h.fake.by_unit(&format!("session:{sid}")).unwrap();
    assert!(!ev["description"].as_str().unwrap_or("").contains("evil"), "foreign link put into the description");
    h.finish().await;
}

#[tokio::test]
async fn a_token_copied_to_another_teachers_row_is_refused() {
    let Some(h) = harness().await else { return };
    let (owner, _) = h.user("teacher", "Owner").await;
    let (other, _) = h.user("teacher", "Other").await;
    h.connect(owner).await;
    // Someone with database access copies the owner's encrypted token onto another teacher.
    sqlx::query(
        "INSERT INTO google_credentials (user_id, refresh_token_enc, key_version, scopes, status) \
         SELECT $2, refresh_token_enc, key_version, scopes, 'active' FROM google_credentials WHERE user_id = $1",
    )
    .bind(owner)
    .bind(other)
    .execute(&h.pool)
    .await
    .unwrap();
    let room = h.room(other, "حلقة").await;
    let tok = h.token(other, "teacher");
    create_session(&h, &tok, room, next_weekday_at(Weekday::Mon, 18)).await;
    h.drain().await;
    let (status, err): (String, Option<String>) =
        sqlx::query_as("SELECT status, last_error FROM google_credentials WHERE user_id = $1")
            .bind(other)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(status, "error");
    assert_eq!(err.as_deref(), Some("token_key_mismatch"));
    assert!(h.calendar_requests().await.is_empty(), "no Calendar call with a moved token");
    h.finish().await;
}

#[tokio::test]
async fn worker_prunes_old_finished_jobs_and_revocations_once_an_hour() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let old_job = |status: &'static str, days: i32| {
        let pool = h.pool.clone();
        async move {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO calendar_sync_jobs (kind, organizer_id, payload, status, created_at, finished_at) \
                 VALUES ('room_sync', $1, '{}'::jsonb, $2, now() - make_interval(days => $3), \
                         CASE WHEN $2 IN ('done', 'skipped', 'failed') THEN now() - make_interval(days => $3) END) \
                 RETURNING id",
            )
            .bind(teacher)
            .bind(status)
            .bind(days)
            .fetch_one(&pool)
            .await
            .unwrap();
            id
        }
    };
    let done_old = old_job("done", 31).await;
    let skipped_old = old_job("skipped", 40).await;
    let failed_old = old_job("failed", 40).await;
    let done_recent = old_job("done", 2).await;
    // A revocation left over for 31 days, and one queued just now (run later).
    for days in [31, 0] {
        sqlx::query(
            "INSERT INTO google_token_revocations (user_id, refresh_token_enc, created_at, run_after) \
             VALUES ($1, decode('00', 'hex'), now() - make_interval(days => $2), now() + interval '1 day')",
        )
        .bind(teacher)
        .bind(days)
        .execute(&h.pool)
        .await
        .unwrap();
    }

    let exists = |id: Uuid| {
        let pool = h.pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM calendar_sync_jobs WHERE id = $1)")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    h.sync.run_once().await.unwrap();
    assert!(!exists(done_old).await && !exists(skipped_old).await, "old finished jobs pruned");
    assert!(exists(failed_old).await, "failed jobs stay for the admin card");
    assert!(exists(done_recent).await);
    let revocations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM google_token_revocations")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(revocations, 1, "only the recent revocation is left");

    // Within the hour the next passes do not prune again.
    let another = old_job("done", 60).await;
    h.sync.run_once().await.unwrap();
    assert!(exists(another).await, "pruned twice within an hour");
    assert_eq!(h.sync.prune_history().await.unwrap(), (1, 0));
    h.finish().await;
}

#[tokio::test]
async fn af013_series_edit_after_an_opt_out_removes_the_student_silently_first() {
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (a, a_email) = h.user("student", "Amina").await;
    let (c, c_email) = h.user("student", "Chiara").await;
    let room = h.room(teacher, "حلقة المساء").await;
    h.enroll(room, a).await;
    h.enroll(room, c).await;
    h.connect(teacher).await;
    let tok = h.token(teacher, "teacher");
    let (st, created) = h
        .call(
            "POST",
            "/api/sessions",
            Some(&tok),
            Some(json!({"room_id": room, "scheduled_at": next_weekday_at(Weekday::Mon, 18), "duration_minutes": 60,
                        "repeat_days": [0, 2], "repeat_weeks": 2})),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{created}");
    let group = created["sessions"][0]["recurrence_group_id"].as_str().unwrap().to_string();
    h.drain().await;
    let series = h.fake.by_unit(&format!("group:{group}")).expect("one series");
    assert_eq!(series["attendees"], guest_list(&[&a_email, &c_email]));
    let before = h.calendar_requests().await.len();

    // A turns invitations off and, before that guest-list job runs, a full
    // room sync of the series goes through (any change to the room queues one).
    h.call("PUT", "/api/notification-preferences", Some(&h.token(a, "student")), Some(json!({"calendar_invites": false})))
        .await;
    sqlx::query("UPDATE calendar_sync_jobs SET created_at = now() + interval '1 minute' WHERE kind = 'attendees'")
        .execute(&h.pool)
        .await
        .unwrap();
    maqraa::google::sync::enqueue_room_sync(&h.pool, room).await.unwrap();
    h.drain().await;

    let patches = patches_after(&h, before).await;
    assert!(!patches.is_empty());
    assert_eq!(patches[0].0, "none", "{patches:?}");
    assert_eq!(patches[0].2, json!({ "attendees": guest_list(&[&c_email]) }));
    assert!(patches.iter().all(|(s, att, _)| s == "none" || !att.to_string().contains(&a_email)));
    assert_eq!(h.fake.by_unit(&format!("group:{group}")).unwrap()["attendees"], guest_list(&[&c_email]));
    h.finish().await;
}

#[tokio::test]
async fn af035_a_meet_conference_google_adds_gets_one_clearing_patch_and_is_counted() {
    // AF-035 (plan 6): every insert and patch goes at version 1 without any
    // conference asked for; an answer carrying `hangoutLink` gets exactly one
    // clearing patch (`conferenceData: null`, version 1, no e-mail) and one
    // more on the admin card's counter.
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (admin, _) = h.user("admin", "Admin").await;
    let (student, _) = h.user("student", "Student").await;
    let room = h.room(teacher, "حلقة").await;
    h.enroll(room, student).await;
    h.connect(teacher).await;
    h.fake.state.lock().unwrap().auto_meet = true;
    let ttok = h.token(teacher, "teacher");
    let sid = create_session(&h, &ttok, room, Utc::now() + Duration::days(1)).await;
    h.drain().await;

    let reqs = h.calendar_requests().await;
    let writes: Vec<&wiremock::Request> = reqs
        .iter()
        .filter(|r| matches!(r.method.as_str(), "POST" | "PATCH"))
        .collect();
    assert!(!writes.is_empty());
    let mut clearing = 0;
    for r in &writes {
        assert_eq!(
            query(r, "conferenceDataVersion").as_deref(),
            Some("1"),
            "{} {}",
            r.method,
            r.url
        );
        let body: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
        assert!(
            body.pointer("/conferenceData/createRequest").is_none(),
            "asked for a conference: {body}"
        );
        if body.get("conferenceData") == Some(&Value::Null) {
            clearing += 1;
            assert_eq!(r.method.as_str(), "PATCH");
            assert_eq!(
                sends(r).as_deref(),
                Some("none"),
                "no e-mail for the clearing patch"
            );
        } else {
            assert!(body.get("conferenceData").is_none(), "{body}");
        }
    }
    assert_eq!(clearing, 1, "exactly one clearing patch");
    let ev = h.fake.by_unit(&format!("session:{sid}")).expect("event");
    assert!(
        ev.get("hangoutLink").is_none() && ev.get("conferenceData").is_none(),
        "{ev}"
    );
    let counted: i64 = maqraa::app_settings::get_i64(&h.pool, "calendar_meet_cleared", 0)
        .await
        .unwrap();
    assert_eq!(counted, 1);
    let atok = h.token(admin, "admin");
    let (st, card) = h.call("GET", "/api/admin/google", Some(&atok), None).await;
    assert_eq!(st, StatusCode::OK, "{card}");
    assert_eq!(card["calendar_meet_cleared"], 1);

    // A later change of the event: no conference in the answer, no more clearing.
    h.fake.state.lock().unwrap().auto_meet = false;
    let (st, _) = h
        .call(
            "PUT",
            &format!("/api/sessions/{sid}"),
            Some(&ttok),
            Some(json!({"title": "عنوان جديد"})),
        )
        .await;
    assert!(st.is_success(), "{st}");
    h.drain().await;
    let counted: i64 = maqraa::app_settings::get_i64(&h.pool, "calendar_meet_cleared", 0)
        .await
        .unwrap();
    assert_eq!(counted, 1);
    h.finish().await;
}

#[tokio::test]
async fn af035_a_google_made_link_never_reaches_a_calendar_event() {
    // AF-035 (plan 6, step 3; AF-030's "no raw link" with a room Afifa
    // made): the events carry the join link only.
    let Some(h) = harness().await else { return };
    let (teacher, _) = h.user("teacher", "Teacher").await;
    let (student, _) = h.user("student", "Student").await;
    let room = h.room(teacher, "حلقة").await;
    h.enroll(room, student).await;
    h.connect(teacher).await;
    let made = "https://meet.google.com/gog-made-lnk";
    sqlx::query("UPDATE rooms SET venue = 'google_meet', meet_link = $2, meet_link_source = 'google' WHERE id = $1")
        .bind(room)
        .bind(made)
        .execute(&h.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO meet_spaces (owner_id, room_id, space_name, meeting_uri, access_type) VALUES ($1, $2, $3, $4, 'TRUSTED')",
    )
    .bind(teacher)
    .bind(room)
    .bind(format!("spaces/cal{}", Uuid::new_v4().simple()))
    .bind(made)
    .execute(&h.pool)
    .await
    .unwrap();
    let ttok = h.token(teacher, "teacher");
    let sid = create_session(&h, &ttok, room, Utc::now() + Duration::days(1)).await;
    h.drain().await;
    let join = h.join_link(room).await;
    let ev = h.fake.by_unit(&format!("session:{sid}")).expect("event");
    assert_eq!(ev["location"], join.as_str());
    for r in h.calendar_requests().await {
        let body = String::from_utf8_lossy(&r.body);
        assert!(
            !body.contains("meet.google.com"),
            "{} {}: {body}",
            r.method,
            r.url
        );
    }
    assert!(!ev.to_string().contains("meet.google.com"), "{ev}");
    h.finish().await;
}
