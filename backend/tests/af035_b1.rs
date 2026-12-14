// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 phase B1 (plan steps 1, 2, 3; build notes 1.2-1.5): the Google
//! switches and test accounts, the grants counter and its guard, the connect
//! call per purpose, the disconnect, the Meet client against the fake Google,
//! the meet-space endpoints, retirement, the venue fields, the permission
//! matrix of every new route, and that nothing calls Google while the feature
//! is off.
//!
//! Every test holds one lock (the switches and `google_grants` are global).
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use std::collections::HashMap;

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use rand::RngCore;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::fake_google::{FakeGoogleApi, FakePerson, CAL_SCOPE, MEET_SCOPE};
use common::*;
use maqraa::api::AppState;
use maqraa::google::GoogleConfig;

const PW: &str = "long-enough-password";
const PASTED: &str = "https://meet.google.com/pst-mlnk-abc";

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Who {
    /// The super admin («مدير النظام»).
    A,
    /// «مشرفة المنصة».
    P,
    /// The مشرفة of T1.
    S1,
    /// The مشرفة of T2.
    S2,
    T1,
    T2,
    St,
}
use Who::*;

const ALL: [Who; 7] = [A, P, S1, S2, T1, T2, St];

fn role(w: Who) -> &'static str {
    match w {
        A => "admin",
        P => "platform_staff",
        S1 | S2 => "supervisor",
        T1 | T2 => "teacher",
        St => "student",
    }
}

/// Every key B1 owns, reset at the start of each test.
const KEYS: [&str; 11] = [
    "meet_auto_mode",
    "calendar_sync_mode",
    "google_testers",
    "google_verified",
    "google_cap_guard_lifted",
    "meet_rest_access",
    "meet_attendance_enabled",
    "meet_attendance_auto_close_hours",
    "meet_self_confirm_absent",
    "calendar_meet_cleared",
    "meet_delivery_enabled",
];

fn random_key() -> [u8; 32] {
    let mut k = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut k);
    k
}

#[track_caller]
fn no_meet(label: &str, text: &str) {
    assert!(
        !text.contains("meet.google.com"),
        "{label}: Meet address leaked: {text}"
    );
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    state: AppState,
    app: axum::Router,
    fake: FakeGoogleApi,
    ids: HashMap<Who, Uuid>,
}

impl Fx {
    /// The Meet API configured (client, secret, key) against a fresh fake,
    /// Calendar off, `meet_auto_mode = on`.
    async fn new() -> Option<Fx> {
        Fx::with(|_| {}, true).await
    }

    async fn with(tweak: impl FnOnce(&mut GoogleConfig), auto_on: bool) -> Option<Fx> {
        let _ = tracing_subscriber::fmt().with_test_writer().try_init();
        let pool = test_pool().await?;
        sqlx::query("DELETE FROM google_grants")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM app_settings WHERE key = ANY($1)")
            .bind(KEYS)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM in_app_notifications WHERE kind = 'google_grants'")
            .execute(&pool)
            .await
            .unwrap();
        let fake = FakeGoogleApi::start().await;
        let mut cfg = default_config();
        cfg.public_base_url = "https://afifa.test".into();
        cfg.app_base_url = "https://afifa.test".into();
        let mut g = GoogleConfig::disabled();
        g.client_id = Some("test-client-id".into());
        g.client_secret = Some("test-client-secret".into());
        g.token_key = Some(random_key());
        fake.configure(&mut g);
        tweak(&mut g);
        cfg.google = g;
        let state = state(pool.clone(), cfg.clone());
        let app = app(state.clone());
        let mut ids = HashMap::new();
        for w in ALL {
            let (id, _) = insert_password_user(&pool, role(w), PW).await;
            sqlx::query("UPDATE users SET email_verified_at = NOW(), name = $2 WHERE id = $1")
                .bind(id)
                .bind(format!("{w:?}"))
                .execute(&pool)
                .await
                .unwrap();
            ids.insert(w, id);
        }
        for (t, s) in [(T1, S1), (T2, S2)] {
            sqlx::query(
                "INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)",
            )
            .bind(ids[&t])
            .bind(ids[&s])
            .execute(&pool)
            .await
            .unwrap();
        }
        let f = Fx {
            pool,
            cfg,
            state,
            app,
            fake,
            ids,
        };
        if auto_on {
            f.set("meet_auto_mode", json!("on")).await;
        }
        Some(f)
    }

    fn id(&self, w: Who) -> Uuid {
        self.ids[&w]
    }

    fn token_for(&self, id: Uuid, role: &str) -> String {
        maqraa::auth::jwt::create_token(id, role, &self.cfg.jwt_secret).unwrap()
    }

    async fn req_as(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        who: Option<(Uuid, &str)>,
    ) -> Reply {
        let bearer = who.map(|(id, role)| format!("Bearer {}", self.token_for(id, role)));
        let mut headers: Vec<(&str, &str)> = vec![
            ("x-real-ip", "10.35.1.1"),
            ("x-requested-with", "XmlHttpRequest"),
        ];
        if let Some(b) = bearer.as_deref() {
            headers.push(("authorization", b));
        }
        call(&self.app, method, uri, body, &headers).await
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, w: Who) -> Reply {
        self.req_as(method, uri, body, Some((self.id(w), role(w))))
            .await
    }

    async fn get(&self, uri: &str, w: Who) -> Reply {
        self.req(Method::GET, uri, None, w).await
    }

    async fn set(&self, key: &str, value: Value) {
        maqraa::app_settings::set_json(&self.pool, key, value, None)
            .await
            .unwrap();
    }

    async fn connect_as(&self, id: Uuid, role: &str, purpose: &str) -> Reply {
        self.req_as(
            Method::POST,
            "/api/google/connect",
            Some(json!({"code": "4/one-time", "purpose": purpose})),
            Some((id, role)),
        )
        .await
    }

    async fn connect(&self, w: Who, purpose: &str) -> Reply {
        self.connect_as(self.id(w), role(w), purpose).await
    }

    async fn new_teacher(&self) -> Uuid {
        insert_password_user(&self.pool, "teacher", PW).await.0
    }

    /// An online series of `teacher`.
    async fn room(&self, teacher: Who) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, timezone) VALUES ($1, $2, $3, 'Asia/Muscat')",
        )
        .bind(id)
        .bind(format!("سلسلة {}", &id.simple().to_string()[..4]))
        .bind(self.id(teacher))
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }

    async fn session(&self, room: Uuid, status: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
             VALUES ($1, $2, 60, $3::session_status) RETURNING id",
        )
        .bind(room)
        .bind(Utc::now() + Duration::days(2))
        .bind(status)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn enroll(&self, room: Uuid, w: Who) {
        sqlx::query(
            "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')",
        )
        .bind(room)
        .bind(self.id(w))
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// `(state, session_id, space_name, access_type, rest_closed, owner)` of a series' rooms, oldest first.
    async fn spaces(&self, room: Uuid) -> Vec<(String, Option<Uuid>, String, String, bool, Uuid)> {
        sqlx::query_as(
            "SELECT state, session_id, space_name, access_type, rest_closed, owner_id FROM meet_spaces \
             WHERE room_id = $1 ORDER BY created_at",
        )
        .bind(room)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn room_link(&self, room: Uuid) -> (Option<String>, String) {
        sqlx::query_as("SELECT meet_link, meet_link_source FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn grants(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM google_grants")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn seed_grants(&self, n: i64) {
        sqlx::query("INSERT INTO google_grants (user_id, first_scope) SELECT gen_random_uuid(), 'seed' FROM generate_series(1, $1)")
            .bind(n)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn notices(&self, w: Who, threshold: i64) -> i64 {
        sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM in_app_notifications WHERE user_id = $1 AND kind = 'google_grants' \
             AND (payload->>'threshold')::bigint = $2",
        )
        .bind(self.id(w))
        .bind(threshold)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn scopes_of(&self, id: Uuid) -> Option<(String, Vec<u8>, String)> {
        sqlx::query_as(
            "SELECT scopes, refresh_token_enc, status FROM google_credentials WHERE user_id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .unwrap()
    }

    async fn create(&self, room: Uuid, w: Who) -> Reply {
        self.req(
            Method::POST,
            &format!("/api/rooms/{room}/meet-space"),
            Some(json!({})),
            w,
        )
        .await
    }
}

// ───────────────────────── migration ─────────────────────────

#[tokio::test]
async fn t_migration_092_runs_twice() {
    let _g = lock().lock().await;
    let Some(pool) = test_pool().await else {
        return;
    };
    let sql = include_str!("../migrations/092_meet_api.sql");
    sqlx::raw_sql(sql).execute(&pool).await.expect("second run");
    sqlx::raw_sql(sql).execute(&pool).await.expect("third run");
    let cols: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM information_schema.columns WHERE \
         (table_name = 'sessions' AND column_name IN ('meet_link_source', 'started_at', 'attendance_confirmed_how', \
            'meet_attendance_state', 'meet_attendance_read_at', 'meet_records_expire_at', 'meet_attendance_next_at', \
            'meet_attendance_tries')) \
         OR (table_name = 'rooms' AND column_name = 'meet_link_source') \
         OR (table_name = 'session_attendance' AND column_name IN ('present_seconds', 'matched_by', \
            'meet_first_joined_at', 'meet_last_left_at')) \
         OR (table_name = 'courses' AND column_name = 'meet_min_presence_percent')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cols, 14);
    for t in [
        "meet_spaces",
        "google_grants",
        "meet_participants",
        "meet_identities",
    ] {
        let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
            .bind(format!("public.{t}"))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(exists, "{t}");
    }
}

// ───────────────────────── settings and test accounts ─────────────────────────

#[tokio::test]
async fn t_settings_defaults_validation_audit_and_rights() {
    let _g = lock().lock().await;
    let Some(f) = Fx::with(|_| {}, false).await else {
        return;
    };
    let r = f.get("/api/admin/settings", A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    for (k, v) in [
        ("meet_auto_mode", json!("off")),
        ("calendar_sync_mode", json!("testers")),
        ("google_verified", json!(false)),
        ("google_cap_guard_lifted", json!(false)),
        ("meet_rest_access", json!("TRUSTED")),
        ("meet_attendance_enabled", json!(true)),
        ("meet_attendance_auto_close_hours", json!(48)),
        ("meet_self_confirm_absent", json!(true)),
    ] {
        assert_eq!(r.json[k], v, "{k}");
    }

    let before: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM audit_log WHERE action = 'setting_changed'",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let all = json!({
        "meet_auto_mode": "testers", "calendar_sync_mode": "on", "google_verified": true,
        "google_cap_guard_lifted": true, "meet_rest_access": "RESTRICTED", "meet_attendance_enabled": false,
        "meet_attendance_auto_close_hours": 0, "meet_self_confirm_absent": false,
    });
    let r = f
        .req(Method::PUT, "/api/admin/settings", Some(all.clone()), A)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    for (k, v) in all.as_object().unwrap() {
        assert_eq!(&r.json[k], v, "{k}");
    }
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'setting_changed' ORDER BY id DESC LIMIT 8",
    )
    .fetch_all(&f.pool)
    .await
    .unwrap();
    let after: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM audit_log WHERE action = 'setting_changed'",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(after - before, 8, "one row per changed key");
    assert!(rows
        .iter()
        .any(|d| d["key"] == "meet_auto_mode" && d["from"] == "off" && d["to"] == "testers"));
    // The same body again changes nothing and writes nothing.
    let r = f
        .req(Method::PUT, "/api/admin/settings", Some(all), A)
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let again: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM audit_log WHERE action = 'setting_changed'",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(again, after);

    // Out of range: 400 invalid_setting, nothing written (also the valid part).
    for bad in [
        json!({"meet_auto_mode": "everyone"}),
        json!({"calendar_sync_mode": "ON"}),
        json!({"meet_rest_access": "OPEN"}),
        json!({"meet_attendance_auto_close_hours": 721}),
        json!({"meet_attendance_auto_close_hours": -1}),
        json!({"male_registration_open": true, "meet_auto_mode": "x"}),
    ] {
        let r = f
            .req(Method::PUT, "/api/admin/settings", Some(bad.clone()), A)
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}: {}", r.text);
        assert_eq!(r.error(), "invalid_setting", "{bad}");
    }
    let r = f.get("/api/admin/settings", A).await;
    assert_eq!(r.json["meet_auto_mode"], "testers");
    assert_eq!(r.json["meet_attendance_auto_close_hours"], 0);
    assert_eq!(r.json["male_registration_open"], false);

    // Platform staff read the page but change no Google switch; others neither.
    let r = f
        .req(
            Method::PUT,
            "/api/admin/settings",
            Some(json!({"meet_auto_mode": "on"})),
            P,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.error(), "app_settings_required");
    for w in [S1, T1, St] {
        let r = f
            .req(
                Method::PUT,
                "/api/admin/settings",
                Some(json!({"meet_auto_mode": "on"})),
                w,
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{w:?}");
    }
    let r = f.get("/api/admin/settings", A).await;
    assert_eq!(r.json["meet_auto_mode"], "testers");
}

#[tokio::test]
async fn t_testers_list_unknown_ids_order_and_audit() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let unknown = Uuid::new_v4();
    let r = f
        .req(
            Method::PUT,
            "/api/admin/google/testers",
            Some(json!({"user_ids": [f.id(T1), unknown]})),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(r.error(), "unknown_user");
    let r = f
        .req(
            Method::PUT,
            "/api/admin/google/testers",
            Some(json!({"user_ids": [f.id(T2), f.id(T1), f.id(T2)]})),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let list = r.json["testers"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["id"], f.id(T2).to_string());
    assert_eq!(list[1]["id"], f.id(T1).to_string());
    assert_eq!(list[0]["role"], "teacher");
    assert!(list[0]["email"].as_str().unwrap().contains('@'));
    let card = f.get("/api/admin/google", A).await;
    assert_eq!(card.json["testers"], r.json["testers"]);
    let audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM audit_log WHERE action = 'setting_changed' AND details->>'key' = 'google_testers' \
         AND actor_id = $1",
    )
    .bind(f.id(A))
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(audit >= 1);
}

// ───────────────────────── connect, status, grants ─────────────────────────

#[tokio::test]
async fn t_connect_per_purpose_meet_calendar_both_and_first_grant_once() {
    let _g = lock().lock().await;
    let Some(f) = Fx::with(|g| g.calendar_enabled = true, true).await else {
        return;
    };
    f.set("calendar_sync_mode", json!("on")).await;

    // Before: offered, not connected.
    let r = f.get("/api/google/status", T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        r.json,
        json!({"connected": false, "google_email": null, "calendar": false, "meet": false, "meet_offered": true,
               "calendar_offered": true, "google_verified": false, "meet_paused": false})
    );

    // Meet only.
    f.fake.set_scope(&format!("openid email {MEET_SCOPE}"));
    let r = f.connect(T1, "meet").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["connected"], true);
    assert_eq!(r.json["meet"], true);
    assert_eq!(r.json["calendar"], false);
    assert_eq!(r.json["google_email"], "teacher.google@example.com");
    assert_eq!(f.grants().await, 1);
    let first: String =
        sqlx::query_scalar("SELECT first_scope FROM google_grants WHERE user_id = $1")
            .bind(f.id(T1))
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(first, MEET_SCOPE);
    // A Meet-only connection is not a calendar one for AF-009's card.
    let r = f.get("/api/google/calendar/status", T1).await;
    assert_eq!(r.json["connected"], false, "{}", r.text);

    // Both: the second grant (Google answers both scopes).
    f.fake
        .set_scope(&format!("openid email {MEET_SCOPE} {CAL_SCOPE}"));
    let r = f.connect(T1, "calendar").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet"], true);
    assert_eq!(r.json["calendar"], true);
    assert_eq!(f.grants().await, 1, "the first grant is counted once");
    let r = f.get("/api/google/calendar/status", T1).await;
    assert_eq!(r.json["connected"], true);

    // Calendar only, for another أميرة.
    f.fake.set_scope(&format!("openid email {CAL_SCOPE}"));
    let r = f.connect(T2, "calendar").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["calendar"], true);
    assert_eq!(r.json["meet"], false);
    assert_eq!(f.grants().await, 2);

    // AF-009's route is the calendar form of the same call.
    let t3 = f.new_teacher().await;
    let r = f
        .req_as(
            Method::POST,
            "/api/google/calendar/connect",
            Some(json!({"code": "4/x"})),
            Some((t3, "teacher")),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["connected"], true);
    assert_eq!(f.grants().await, 3);
}

#[tokio::test]
async fn t_connect_without_the_wanted_scope_stores_nothing_and_keeps_the_connection() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let r = f.connect(T1, "meet").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let before = f.scopes_of(f.id(T1)).await.unwrap();

    // Google's answer lacks the Meet permission (she unticked it).
    f.fake.set_scope(&format!("openid email {CAL_SCOPE}"));
    let r = f.connect(T1, "meet").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(r.error(), "scope_missing");
    assert_eq!(
        f.scopes_of(f.id(T1)).await.unwrap(),
        before,
        "existing connection unchanged"
    );
    // Fix pass 1 (review 6): Google revokes a grant app-wide, so the fresh
    // token of a user who has a stored credential is dropped, not revoked.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(f.fake.count("revoke"), 0, "her stored grant is left alone");
    // A new user: nothing stored, no place taken; her unkept token is revoked.
    let r = f.connect(T2, "meet").await;
    assert_eq!(r.error(), "scope_missing");
    assert!(f.scopes_of(f.id(T2)).await.is_none());
    assert_eq!(f.grants().await, 1);
    let mut revoked = 0;
    for _ in 0..20 {
        revoked = f.fake.count("revoke");
        if revoked > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(revoked, 1, "a token nobody keeps is revoked");
    // Bad purpose, missing header.
    let r = f
        .req(
            Method::POST,
            "/api/google/connect",
            Some(json!({"code": "x", "purpose": "drive"})),
            T1,
        )
        .await;
    assert_eq!(r.error(), "invalid_purpose");
    let r = call(
        &f.app,
        Method::POST,
        "/api/google/connect",
        Some(json!({"code": "x", "purpose": "meet"})),
        &[(
            "authorization",
            &format!("Bearer {}", f.token_for(f.id(T1), "teacher")),
        )],
    )
    .await;
    assert_eq!(r.error(), "requested_with_required");
}

#[tokio::test]
async fn t_connect_refusals_student_switch_positions_and_test_accounts() {
    let _g = lock().lock().await;
    let Some(f) = Fx::with(|_| {}, false).await else {
        return;
    };
    // Off (the default).
    let r = f.connect(T1, "meet").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(r.error(), "not_offered");
    let r = f.get("/api/google/status", T1).await;
    assert_eq!(r.json["meet_offered"], false);
    // A student never.
    f.set("meet_auto_mode", json!("on")).await;
    let r = f.connect(St, "meet").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.error(), "forbidden");
    let r = f.get("/api/google/status", St).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["meet_offered"], false);
    assert_eq!(r.json["calendar_offered"], false);
    // Test accounts only: T1 is one, T2 is not.
    f.set("meet_auto_mode", json!("testers")).await;
    f.set("google_testers", json!([f.id(T1).to_string()])).await;
    let r = f.connect(T2, "meet").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(r.error(), "not_offered");
    assert_eq!(
        f.get("/api/google/status", T2).await.json["meet_offered"],
        false
    );
    assert_eq!(
        f.get("/api/google/status", T1).await.json["meet_offered"],
        true
    );
    let r = f.connect(T1, "meet").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // On: everyone with the permission.
    f.set("meet_auto_mode", json!("on")).await;
    let r = f.connect(T2, "meet").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Calendar is off in this config: not offered, whatever the switch.
    f.set("calendar_sync_mode", json!("on")).await;
    let r = f.connect(T1, "calendar").await;
    assert_eq!(r.error(), "not_offered");
    // Calendar on, switch at test accounts (default) with T1 not listed for it... the list is shared.
    assert_eq!(
        f.get("/api/google/status", T1).await.json["calendar_offered"],
        false
    );
}

#[tokio::test]
async fn t_connect_refused_without_the_meet_api_configuration() {
    let _g = lock().lock().await;
    let Some(f) = Fx::with(|g| g.token_key = None, true).await else {
        return;
    };
    let r = f.connect(T1, "meet").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.error(), "not_offered");
    assert_eq!(f.fake.calls().len(), 0);
}

#[tokio::test]
async fn t_grants_notices_at_50_and_80_guard_lift_and_verified() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    f.seed_grants(48).await;
    let r = f.connect(T1, "meet").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.grants().await, 49);
    assert_eq!(f.notices(A, 50).await, 0);
    let r = f.connect(T2, "meet").await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(f.grants().await, 50);
    assert_eq!(f.notices(A, 50).await, 1, "notice at 50");
    // Not again for the 51st; never to platform staff.
    let t = f.new_teacher().await;
    assert_eq!(
        f.connect_as(t, "teacher", "meet").await.status,
        StatusCode::OK
    );
    assert_eq!(f.notices(A, 50).await, 1);
    assert_eq!(f.notices(P, 50).await, 0);

    // Up to 80: the second notice and the guard.
    f.seed_grants(28).await; // 79
    let t80 = f.new_teacher().await;
    assert_eq!(
        f.connect_as(t80, "teacher", "meet").await.status,
        StatusCode::OK
    );
    assert_eq!(f.grants().await, 80);
    assert_eq!(f.notices(A, 80).await, 1);
    let card = f.get("/api/admin/google", A).await;
    assert_eq!(
        card.json["grants"],
        json!({"count": 80, "cap": 100, "warn_at": 50, "guard_at": 80, "guard_lifted": false})
    );
    let t81 = f.new_teacher().await;
    let tokens_before = f.fake.count("token");
    let s = f
        .req_as(
            Method::GET,
            "/api/google/status",
            None,
            Some((t81, "teacher")),
        )
        .await;
    assert_eq!(s.json["meet_paused"], true);
    let r = f.connect_as(t81, "teacher", "meet").await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.error(), "google_cap_reached");
    assert_eq!(
        f.fake.count("token"),
        tokens_before,
        "Google is not asked when the guard is closed"
    );
    assert_eq!(f.grants().await, 80);
    // Someone who already holds a place is never affected.
    assert_eq!(
        f.get("/api/google/status", T1).await.json["meet_paused"],
        false
    );
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);

    // The guard lifted: up to 99.
    f.set("google_cap_guard_lifted", json!(true)).await;
    assert_eq!(
        f.connect_as(t81, "teacher", "meet").await.status,
        StatusCode::OK
    );
    f.seed_grants(18).await; // 99
    let t100 = f.new_teacher().await;
    let r = f.connect_as(t100, "teacher", "meet").await;
    assert_eq!(r.error(), "google_cap_reached");

    // Verified: no guard, no more notices.
    f.set("google_verified", json!(true)).await;
    let s = f
        .req_as(
            Method::GET,
            "/api/google/status",
            None,
            Some((t100, "teacher")),
        )
        .await;
    assert_eq!(s.json["meet_paused"], false);
    assert_eq!(s.json["google_verified"], true);
    let r = f.connect_as(t100, "teacher", "meet").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM in_app_notifications WHERE user_id = $1 AND kind = 'google_grants'",
    )
    .bind(f.id(A))
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(total, 2, "one notice per threshold, none once verified");
}

#[tokio::test]
async fn t_disconnect_covers_both_and_leaves_her_rooms_unmanaged() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    f.fake
        .set_scope(&format!("openid email {MEET_SCOPE} {CAL_SCOPE}"));
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let room = f.room(T1).await;
    let r = f.create(room, T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let google_calls = f.fake.calls().len();

    let r = f.req(Method::DELETE, "/api/google", None, T1).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert!(f.scopes_of(f.id(T1)).await.is_none(), "credential deleted");
    let spaces = f.spaces(room).await;
    assert_eq!(spaces.len(), 1);
    assert_eq!(spaces[0].0, "unmanaged");
    assert_eq!(
        f.fake.calls().len(),
        google_calls,
        "no call to Google inside the request"
    );
    let s = f.get("/api/google/status", T1).await;
    assert_eq!(
        (
            s.json["connected"].clone(),
            s.json["meet"].clone(),
            s.json["calendar"].clone()
        ),
        (json!(false), json!(false), json!(false))
    );
    // The link stays (a room in her account, treated as a pasted one).
    let (link, source) = f.room_link(room).await;
    assert!(link.is_some());
    assert_eq!(source, "google");
    let v = f.get(&format!("/api/rooms/{room}/venue"), T1).await;
    assert_eq!(v.json["meet_space"]["state"], "unmanaged");

    // The queued token is revoked by the worker pass (also with Calendar off).
    let n = maqraa::google::sync::process_revocations(
        &f.pool,
        &f.cfg.google,
        maqraa::google::http_client(),
        Some(f.id(T1)),
    )
    .await
    .unwrap();
    assert_eq!(n, 1);
    assert_eq!(f.fake.count("revoke"), 1);

    // AF-009's route does the same; a student may not.
    assert_eq!(f.connect(T2, "meet").await.status, StatusCode::OK);
    let r = f
        .req(Method::DELETE, "/api/google/calendar", None, T2)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert!(f.scopes_of(f.id(T2)).await.is_none());
    let r = f.req(Method::DELETE, "/api/google", None, St).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

// ───────────────────────── the permission matrix ─────────────────────────

#[tokio::test]
async fn t_permission_matrix_of_every_new_route() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let room = f.room(T1).await;
    let session = f.session(room, "scheduled").await;

    // GET /api/google/status: every signed-in user.
    for w in ALL {
        assert_eq!(
            f.get("/api/google/status", w).await.status,
            StatusCode::OK,
            "{w:?}"
        );
    }
    let r = f
        .req_as(Method::GET, "/api/google/status", None, None)
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);

    // POST /api/google/connect (purpose meet): every role with MeetConnect.
    let expect_connect = [
        (A, StatusCode::OK),
        (P, StatusCode::OK),
        (S1, StatusCode::OK),
        (S2, StatusCode::OK),
        (T2, StatusCode::OK),
        (St, StatusCode::FORBIDDEN),
    ];
    for (w, want) in expect_connect {
        let r = f.connect(w, "meet").await;
        assert_eq!(r.status, want, "{w:?} connect: {}", r.text);
    }

    // Admin: the card, the test accounts, the Google settings (super admin only).
    for w in ALL {
        let want = if w == A {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };
        assert_eq!(
            f.get("/api/admin/google", w).await.status,
            want,
            "{w:?} card"
        );
        let r = f
            .req(
                Method::PUT,
                "/api/admin/google/testers",
                Some(json!({"user_ids": [f.id(T1)]})),
                w,
            )
            .await;
        assert_eq!(r.status, want, "{w:?} testers");
        let r = f
            .req(
                Method::PUT,
                "/api/admin/settings",
                Some(json!({"meet_rest_access": "TRUSTED"})),
                w,
            )
            .await;
        assert_eq!(r.status, want, "{w:?} settings");
    }

    // meet-space on T1's series and حلقة: the super admin, platform staff,
    // T1's مشرفة and T1; not another مشرفة (out of scope: 404), not another
    // أميرة, not a student.
    let expect_space = [
        (A, StatusCode::OK),
        (P, StatusCode::OK),
        (S1, StatusCode::OK),
        (S2, StatusCode::NOT_FOUND),
        (T1, StatusCode::OK),
        (T2, StatusCode::FORBIDDEN),
        (St, StatusCode::FORBIDDEN),
    ];
    for (w, want) in expect_space {
        let r = f.create(room, w).await;
        assert_eq!(r.status, want, "{w:?} room meet-space: {}", r.text);
        let r = f
            .req(
                Method::POST,
                &format!("/api/sessions/{session}/meet-space"),
                Some(json!({})),
                w,
            )
            .await;
        assert_eq!(r.status, want, "{w:?} session meet-space: {}", r.text);
        if want != StatusCode::OK {
            no_meet(&format!("{w:?} refusal"), &r.text);
        }
    }
    // Every room made is T1's, whoever pressed.
    let owners: Vec<Uuid> =
        sqlx::query_scalar("SELECT DISTINCT owner_id FROM meet_spaces WHERE room_id = $1")
            .bind(room)
            .fetch_all(&f.pool)
            .await
            .unwrap();
    assert_eq!(owners, vec![f.id(T1)]);

    // DELETE /api/google: every role with either permission; not a student.
    for w in [A, P, S1, S2, T2] {
        assert_eq!(
            f.req(Method::DELETE, "/api/google", None, w).await.status,
            StatusCode::NO_CONTENT,
            "{w:?}"
        );
    }
    assert_eq!(
        f.req(Method::DELETE, "/api/google", None, St).await.status,
        StatusCode::FORBIDDEN
    );
}

// ───────────────────────── meet-space: create, replace, errors ─────────────────────────

#[tokio::test]
async fn t_create_answered_open_then_closed_and_the_venue_shows_it() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let room = f.room(T1).await;
    let r = f.create(room, T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let link = r.json["meet_link"].as_str().unwrap().to_string();
    assert!(link.starts_with("https://meet.google.com/"), "{link}");
    assert_eq!(r.json["meet_link_source"], "google");
    assert_eq!(r.json["has_meet_link"], true);
    assert_eq!(r.json["notice"], Value::Null);
    assert_eq!(r.json["space"]["state"], "active");
    assert_eq!(r.json["space"]["access_type"], "TRUSTED");
    assert_eq!(r.json["space"]["rest_closed"], true);

    // Google saw: create OPEN, read back, patch to TRUSTED.
    let creates = f.fake.calls_of("create_space");
    assert_eq!(creates.len(), 1);
    assert!(creates[0].body.contains("\"OPEN\""), "{}", creates[0].body);
    assert_eq!(f.fake.count("get_space"), 1);
    let patches = f.fake.calls_of("patch_access");
    assert_eq!(patches.len(), 1);
    assert!(patches[0].body.contains("\"TRUSTED\""));
    assert_eq!(patches[0].query, "updateMask=config.accessType");
    let spaces = f.spaces(room).await;
    assert_eq!(spaces.len(), 1);
    assert_eq!(
        f.fake.space(&spaces[0].2).unwrap()["config"]["accessType"],
        "TRUSTED"
    );

    assert_eq!(
        f.room_link(room).await,
        (Some(link.clone()), "google".to_string())
    );
    let v = f.get(&format!("/api/rooms/{room}/venue"), T1).await;
    assert_eq!(v.json["meet_link"], link.as_str());
    assert_eq!(v.json["meet_link_source"], "google");
    assert_eq!(v.json["meet_space"]["state"], "active");
    assert_eq!(v.json["meet_space"]["access_type"], "TRUSTED");
    assert_eq!(v.json["meet_space"]["last_error"], Value::Null);
    // A حلقة following the series: the series' source and room.
    let s = f.session(room, "scheduled").await;
    let v = f.get(&format!("/api/sessions/{s}/venue"), T1).await;
    assert_eq!(v.json["meet_link_source"], "google");
    assert_eq!(v.json["meet_space"]["state"], "active");
    // Without a link: null source and room.
    let bare = f.room(T2).await;
    let v = f.get(&format!("/api/rooms/{bare}/venue"), T2).await;
    assert_eq!(v.json["meet_link_source"], Value::Null);
    assert_eq!(v.json["meet_space"], Value::Null);
    // The admin card counts it.
    let card = f.get("/api/admin/google", A).await;
    assert!(card.json["meet_spaces"]["active"].as_i64().unwrap() >= 1);
    assert_eq!(card.json["meet_api_ready"], true);
}

#[tokio::test]
async fn t_create_for_one_session_and_its_own_link() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let room = f.room(T1).await;
    let s = f.session(room, "scheduled").await;
    let r = f
        .req(
            Method::POST,
            &format!("/api/sessions/{s}/meet-space"),
            Some(json!({})),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let (link, source): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT meet_link, meet_link_source FROM sessions WHERE id = $1")
            .bind(s)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(link.as_deref(), r.json["meet_link"].as_str());
    assert_eq!(source.as_deref(), Some("google"));
    assert_eq!(f.room_link(room).await.0, None, "the series keeps no link");
    let v = f.get(&format!("/api/sessions/{s}/venue"), T1).await;
    assert_eq!(v.json["meet_link_source"], "google");
    assert_eq!(v.json["meet_space"]["state"], "active");
    let spaces = f.spaces(room).await;
    assert_eq!(spaces[0].1, Some(s));
    // A completed حلقة: refused.
    let done = f.session(room, "completed").await;
    let r = f
        .req(
            Method::POST,
            &format!("/api/sessions/{done}/meet-space"),
            Some(json!({})),
            T1,
        )
        .await;
    assert_eq!(r.error(), "session_completed");
}

#[tokio::test]
async fn t_create_answered_trusted_gives_not_open() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    f.fake.set_open_allowed(false);
    let room = f.room(T1).await;
    let r = f.create(room, T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["notice"], "not_open");
    assert_eq!(f.spaces(room).await.len(), 1, "the room is kept");
}

#[tokio::test]
async fn t_closing_patch_refused_keeps_the_room_open_and_says_so() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    f.fake.set_close_allowed(false);
    let room = f.room(T1).await;
    let r = f.create(room, T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["notice"], "not_closed");
    assert_eq!(r.json["space"]["rest_closed"], false);
    assert_eq!(r.json["space"]["access_type"], "OPEN");
    let v = f.get(&format!("/api/rooms/{room}/venue"), T1).await;
    assert_eq!(v.json["meet_space"]["rest_closed"], false);
    assert_eq!(v.json["meet_space"]["last_error"], "error");
}

#[tokio::test]
async fn t_rest_access_none_sends_no_closing_patch_and_restricted_is_used() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    f.set("meet_rest_access", json!("none")).await;
    let room = f.room(T1).await;
    let r = f.create(room, T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.fake.count("patch_access"), 0);
    assert_eq!(r.json["notice"], Value::Null);
    assert_eq!(r.json["space"]["access_type"], "OPEN");
    assert_eq!(r.json["space"]["rest_closed"], false);

    f.set("meet_rest_access", json!("RESTRICTED")).await;
    let other = f.room(T1).await;
    let r = f.create(other, T1).await;
    assert_eq!(r.json["space"]["access_type"], "RESTRICTED");
    assert!(f.fake.calls_of("patch_access")[0]
        .body
        .contains("RESTRICTED"));
}

#[tokio::test]
async fn t_replace_outside_and_during_a_running_session() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let room = f.room(T1).await;
    let first = f.create(room, T1).await;
    let first_link = first.json["meet_link"].as_str().unwrap().to_string();

    // «رابط جديد» outside a حلقة: a new room; the old one closed and retired.
    let second = f.create(room, T1).await;
    assert_eq!(second.status, StatusCode::OK, "{}", second.text);
    let second_link = second.json["meet_link"].as_str().unwrap().to_string();
    assert_ne!(first_link, second_link);
    let spaces = f.spaces(room).await;
    assert_eq!(spaces.len(), 2);
    assert_eq!(spaces[0].0, "retired");
    assert_eq!(spaces[1].0, "active");
    assert_eq!(f.fake.count("end_active_conference"), 0);
    assert_eq!(
        f.room_link(room).await.0.as_deref(),
        Some(second_link.as_str())
    );

    // During a running حلقة that follows the series' link: the new room stays
    // open, the old one is closed and its meeting ended.
    let live = f.session(room, "in_progress").await;
    f.fake
        .add_conference(&spaces[1].2, "2026-12-14T17:00:00Z", None, &[]);
    let patches_before = f.fake.count("patch_access");
    let third = f.create(room, T1).await;
    assert_eq!(third.status, StatusCode::OK, "{}", third.text);
    assert_eq!(third.json["space"]["access_type"], "OPEN");
    assert_eq!(third.json["notice"], Value::Null);
    let spaces = f.spaces(room).await;
    assert_eq!(spaces.iter().filter(|s| s.0 == "active").count(), 1);
    let ends = f.fake.calls_of("end_active_conference");
    assert_eq!(ends.len(), 1);
    assert!(ends[0].path.contains(&spaces[1].2), "{:?}", ends[0]);
    let patches = f.fake.calls_of("patch_access");
    assert_eq!(
        patches.len(),
        patches_before + 1,
        "only the old room is patched"
    );
    assert!(patches.last().unwrap().path.contains(&spaces[1].2));
    assert_eq!(
        f.fake.space(&spaces[2].2).unwrap()["config"]["accessType"],
        "OPEN"
    );
    assert_eq!(
        f.fake.space(&spaces[1].2).unwrap()["config"]["accessType"],
        "TRUSTED"
    );
    let _ = live;
}

#[tokio::test]
async fn t_two_presses_at_once_leave_one_active_room() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let room = f.room(T1).await;
    f.fake.set_create_delay(400);
    let (a, b) = tokio::join!(f.create(room, T1), f.create(room, T1));
    assert_eq!(a.status, StatusCode::OK, "{}", a.text);
    assert_eq!(b.status, StatusCode::OK, "{}", b.text);
    assert_eq!(
        a.json["meet_link"], b.json["meet_link"],
        "the second press answers with the first room"
    );
    let spaces = f.spaces(room).await;
    assert_eq!(spaces.iter().filter(|s| s.0 == "active").count(), 1);
    assert_eq!(f.fake.count("create_space"), 1);
}

#[tokio::test]
async fn t_dead_permission_is_409_and_changes_nothing() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let room = f.room(T1).await;
    f.fake.kill_refresh();
    let r = f.create(room, T1).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.error(), "google_reconnect_needed");
    assert!(f.spaces(room).await.is_empty());
    assert_eq!(f.room_link(room).await, (None, "pasted".to_string()));
    assert_eq!(f.fake.count("create_space"), 0);
    assert_eq!(f.scopes_of(f.id(T1)).await.unwrap().2, "error");
    // The next press says the same without asking Google.
    let calls = f.fake.calls().len();
    let r = f.create(room, T1).await;
    assert_eq!(r.error(), "google_reconnect_needed");
    assert_eq!(f.fake.calls().len(), calls);
}

#[tokio::test]
async fn t_google_429_and_500_are_502_and_store_nothing() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let room = f.room(T1).await;
    for status in [429, 500, 503] {
        f.fake.fail("create_space", status, 1);
        let r = f.create(room, T1).await;
        assert_eq!(r.status, StatusCode::BAD_GATEWAY, "{status}: {}", r.text);
        assert_eq!(r.error(), "google_unavailable");
        assert!(f.spaces(room).await.is_empty());
        assert_eq!(f.room_link(room).await.0, None);
    }
    f.fake.fail("create_space", 403, 1);
    let r = f.create(room, T1).await;
    assert_eq!(r.error(), "google_error");
    assert!(f.spaces(room).await.is_empty());
}

#[tokio::test]
async fn t_staff_create_with_her_credential_and_refuse_an_unconnected_one() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let room1 = f.room(T1).await;
    let room2 = f.room(T2).await;
    // Her مشرفة, for a connected أميرة: her credential (the مشرفة has none).
    let r = f.create(room1, S1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.spaces(room1).await[0].5, f.id(T1));
    // The super admin for an أميرة who is not connected.
    let r = f.create(room2, A).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.error(), "teacher_not_connected");
    // Connected for Calendar only is not connected for Meet.
    let calendar_only = f.room(T2).await;
    sqlx::query(
        "INSERT INTO google_credentials (user_id, refresh_token_enc, scopes, status) VALUES ($1, '\\x00', $2, 'active')",
    )
    .bind(f.id(T2))
    .bind(CAL_SCOPE)
    .execute(&f.pool)
    .await
    .unwrap();
    let r = f.create(calendar_only, A).await;
    assert_eq!(r.error(), "teacher_not_connected");
    // The switch is judged on the أميرة, not on the caller.
    f.set("meet_auto_mode", json!("testers")).await;
    f.set("google_testers", json!([f.id(A).to_string()])).await;
    let r = f.create(room1, A).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "meet_auto_off");
    f.set("google_testers", json!([f.id(T1).to_string()])).await;
    let r = f.create(room1, A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

#[tokio::test]
async fn t_paste_over_a_google_made_link_retires_it() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let room = f.room(T1).await;
    assert_eq!(f.create(room, T1).await.status, StatusCode::OK);
    let patches = f.fake.count("patch_access");
    let r = f
        .req(
            Method::PUT,
            &format!("/api/rooms/{room}/venue"),
            Some(json!({"venue": "google_meet", "meet_link": PASTED})),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet_link_source"], "pasted");
    assert_eq!(r.json["meet_space"], Value::Null);
    assert_eq!(
        f.room_link(room).await,
        (Some(PASTED.to_string()), "pasted".to_string())
    );
    let spaces = f.spaces(room).await;
    assert_eq!(spaces[0].0, "retired");
    assert_eq!(
        f.fake.count("patch_access"),
        patches + 1,
        "closed at Google"
    );
    assert_eq!(
        f.fake.space(&spaces[0].2).unwrap()["config"]["accessType"],
        "TRUSTED"
    );

    // The same for one حلقة's own Google-made link.
    let s = f.session(room, "scheduled").await;
    assert_eq!(
        f.req(
            Method::POST,
            &format!("/api/sessions/{s}/meet-space"),
            Some(json!({})),
            T1
        )
        .await
        .status,
        StatusCode::OK
    );
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{s}/venue"),
            Some(json!({"meet_link": PASTED})),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet_link_source"], "pasted");
    let source: Option<String> =
        sqlx::query_scalar("SELECT meet_link_source FROM sessions WHERE id = $1")
            .bind(s)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(source.as_deref(), Some("pasted"));
    let active: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM meet_spaces WHERE room_id = $1 AND state = 'active'",
    )
    .bind(room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(active, 0);
}

#[tokio::test]
async fn t_off_switch_refuses_creation_and_keeps_existing_links() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let room = f.room(T1).await;
    let made = f.create(room, T1).await;
    let link = made.json["meet_link"].as_str().unwrap().to_string();
    f.set("meet_auto_mode", json!("off")).await;
    let calls = f.fake.calls().len();
    let r = f.create(room, T1).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.error(), "meet_auto_off");
    assert_eq!(f.fake.calls().len(), calls);
    let v = f.get(&format!("/api/rooms/{room}/venue"), T1).await;
    assert_eq!(v.json["meet_link"], link.as_str());
    assert_eq!(v.json["meet_link_source"], "google");
    assert_eq!(v.json["meet_space"]["state"], "active");
    // Meet delivery off (AF-030): refused too, before Google.
    f.set("meet_auto_mode", json!("on")).await;
    f.set("meet_delivery_enabled", json!(false)).await;
    let r = f.create(room, T1).await;
    assert_eq!(r.error(), "meet_delivery_disabled");
}

#[tokio::test]
async fn t_archive_teacher_change_and_course_end_retire_the_room() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    // Archived.
    let room = f.room(T1).await;
    assert_eq!(f.create(room, T1).await.status, StatusCode::OK);
    let patches = f.fake.count("patch_access");
    let r = f
        .req(Method::DELETE, &format!("/api/rooms/{room}"), None, T1)
        .await;
    assert!(r.status.is_success(), "{}: {}", r.status, r.text);
    assert_eq!(f.spaces(room).await[0].0, "retired");
    assert_eq!(f.fake.count("patch_access"), patches + 1);
    // Purged for good: the row goes, the room is closed first.
    let patches = f.fake.count("patch_access");
    let space_name = f.spaces(room).await[0].2.clone();
    sqlx::query("UPDATE meet_spaces SET state = 'active' WHERE room_id = $1")
        .bind(room)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f
        .req(
            Method::DELETE,
            &format!("/api/rooms/{room}/permanent"),
            None,
            A,
        )
        .await;
    assert!(r.status.is_success(), "{}: {}", r.status, r.text);
    assert!(f.spaces(room).await.is_empty());
    assert_eq!(f.fake.count("patch_access"), patches + 1);
    assert!(f
        .fake
        .calls_of("patch_access")
        .last()
        .unwrap()
        .path
        .contains(&space_name));

    // Another أميرة on the series: retired with the old أميرة's permission,
    // the Google-made link cleared.
    let room = f.room(T1).await;
    assert_eq!(f.create(room, T1).await.status, StatusCode::OK);
    sqlx::query("UPDATE rooms SET teacher_id = $2 WHERE id = $1")
        .bind(room)
        .bind(f.id(T2))
        .execute(&f.pool)
        .await
        .unwrap();
    let n = maqraa::google::meet_space::on_teacher_changed(&f.state, room, f.id(T1))
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(f.spaces(room).await[0].0, "retired");
    assert_eq!(f.room_link(room).await, (None, "pasted".to_string()));
}

// ───────────────────────── no raw link, nothing called while off ─────────────────────────

#[tokio::test]
async fn t_google_made_link_never_reaches_a_student_or_an_audit_row() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let room = f.room(T1).await;
    sqlx::query("UPDATE rooms SET venue = 'google_meet' WHERE id = $1")
        .bind(room)
        .execute(&f.pool)
        .await
        .unwrap();
    f.enroll(room, St).await;
    let s = f.session(room, "scheduled").await;
    let r = f.create(room, T1).await;
    assert_eq!(r.status, StatusCode::OK);
    let own = f.session(room, "scheduled").await;
    assert_eq!(
        f.req(
            Method::POST,
            &format!("/api/sessions/{own}/meet-space"),
            Some(json!({})),
            T1
        )
        .await
        .status,
        StatusCode::OK
    );
    for uri in [
        format!("/api/sessions/{s}"),
        format!("/api/sessions/{own}"),
        "/api/sessions?limit=100".to_string(),
        "/api/sessions/upcoming".to_string(),
        format!("/api/rooms/{room}/sessions"),
        format!("/api/rooms/{room}"),
        "/api/rooms?limit=100".to_string(),
        "/api/google/status".to_string(),
        format!("/api/sessions/{s}/ics"),
    ] {
        let r = f.get(&uri, St).await;
        no_meet(&format!("student GET {uri} ({})", r.status), &r.text);
    }
    for uri in [
        format!("/api/rooms/{room}/venue"),
        format!("/api/sessions/{s}/venue"),
    ] {
        let r = f.get(&uri, St).await;
        assert!(
            r.status == StatusCode::FORBIDDEN || r.status == StatusCode::NOT_FOUND,
            "{uri}: {}",
            r.status
        );
        no_meet(&uri, &r.text);
    }
    let r = f
        .req(
            Method::POST,
            &format!("/api/rooms/{room}/meet-space"),
            Some(json!({})),
            St,
        )
        .await;
    no_meet("student meet-space", &r.text);
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT row_to_json(a)::text FROM audit_log a WHERE a.target_id = ANY($1)",
    )
    .bind(vec![room, s, own])
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert!(!rows.is_empty());
    for row in &rows {
        no_meet("audit", row);
    }
    let notes: Vec<String> = sqlx::query_scalar(
        "SELECT payload::text FROM in_app_notifications WHERE user_id = ANY($1)",
    )
    .bind(vec![f.id(St), f.id(T1), f.id(A)])
    .fetch_all(&f.pool)
    .await
    .unwrap();
    for n in &notes {
        no_meet("in-app", n);
    }
    let mails: Vec<String> = sqlx::query_scalar(
        "SELECT subject || ' ' || body_html || ' ' || body_text FROM notifications WHERE recipient_user_id = $1",
    )
    .bind(f.id(St))
    .fetch_all(&f.pool)
    .await
    .unwrap();
    for m in &mails {
        no_meet("mail", m);
    }
}

#[tokio::test]
async fn t_ship_off_makes_no_outbound_call() {
    let _g = lock().lock().await;
    // No Google configuration at all; the URLs still point at the fake so a
    // stray call would be seen.
    let Some(f) = Fx::with(
        |g| {
            g.client_id = None;
            g.client_secret = None;
            g.token_key = None;
        },
        false,
    )
    .await
    else {
        return;
    };
    let room = f.room(T1).await;
    let s = f.session(room, "scheduled").await;
    for w in ALL {
        let r = f.get("/api/google/status", w).await;
        assert_eq!(r.status, StatusCode::OK);
        assert_eq!(r.json["meet_offered"], false);
    }
    assert_eq!(f.connect(T1, "meet").await.error(), "not_offered");
    assert_eq!(f.connect(T1, "calendar").await.error(), "not_offered");
    assert_eq!(f.create(room, T1).await.error(), "meet_auto_off");
    let r = f
        .req(
            Method::POST,
            &format!("/api/sessions/{s}/meet-space"),
            Some(json!({})),
            A,
        )
        .await;
    assert_eq!(r.error(), "meet_auto_off");
    let r = f
        .req(
            Method::PUT,
            &format!("/api/rooms/{room}/venue"),
            Some(json!({"venue": "google_meet", "meet_link": PASTED})),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet_link_source"], "pasted");
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{s}/venue"),
            Some(json!({"meet_link": null})),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        f.get(&format!("/api/rooms/{room}/venue"), T1).await.status,
        StatusCode::OK
    );
    assert_eq!(
        f.req(Method::DELETE, "/api/google", None, T1).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(f.get("/api/admin/google", A).await.status, StatusCode::OK);
    assert_eq!(f.get("/api/admin/settings", A).await.status, StatusCode::OK);
    let r = f
        .req(Method::DELETE, &format!("/api/rooms/{room}"), None, T1)
        .await;
    assert!(r.status.is_success(), "{}", r.status);
    let n = maqraa::google::sync::process_revocations(
        &f.pool,
        &f.cfg.google,
        maqraa::google::http_client(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(n, 0);
    assert_eq!(
        f.fake.calls().len(),
        0,
        "no outbound call: {:?}",
        f.fake.calls()
    );
}

// ───────────────────────── the stack's fake ─────────────────────────

/// The standalone fake for the local stack answers every endpoint (its own
/// self-check, standard library only). Skipped when no Python 3 is found.
#[test]
fn t_python_fake_google_answers_every_endpoint() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fake-google");
    for python in ["python3", "python"] {
        let out = match std::process::Command::new(python)
            .args(["-I", "-B"])
            .arg("check_fake.py")
            .current_dir(&dir)
            .output()
        {
            Ok(o) => o,
            Err(_) => continue,
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        if !out.status.success()
            && stdout.is_empty()
            && String::from_utf8_lossy(&out.stderr).contains("not found")
        {
            continue;
        }
        assert!(
            out.status.success(),
            "{stdout}\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(stdout.contains("checks passed"), "{stdout}");
        return;
    }
    eprintln!("no Python 3 found: the fake's self-check was not run");
}

// ───────────────────────── the Meet client against the fake ─────────────────────────

#[tokio::test]
async fn t_meet_client_paging_error_classes_and_ids_as_text() {
    use maqraa::google::meet::MeetError;
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.connect(T1, "meet").await.status, StatusCode::OK);
    let (cred, _) = maqraa::google::meet_space::meet_credential(&f.pool, f.id(T1))
        .await
        .unwrap()
        .unwrap();
    let api = f.state.meet.clone();
    let space = api.create_space(&cred, "OPEN").await.unwrap();
    assert_eq!(space.access_type(), Some("OPEN"));

    // IDs as text: a 21-digit and a 25-digit account, stored and read back exactly.
    let id21 = "123456789012345678901";
    let id25 = "1234567890123456789012345";
    // A rerun on the same database: the IDs belong to this run's users.
    sqlx::query("UPDATE users SET google_sub = NULL WHERE google_sub = ANY($1)")
        .bind(vec![id21, id25])
        .execute(&f.pool)
        .await
        .unwrap();
    for (who, id) in [(St, id21), (S2, id25)] {
        sqlx::query("UPDATE users SET google_sub = $2 WHERE id = $1")
            .bind(f.id(who))
            .bind(id)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    let person = |kind: &'static str,
                  user: Option<&str>,
                  name: &str,
                  sessions: Vec<(&str, Option<&str>)>| FakePerson {
        kind,
        user: user.map(str::to_string),
        display_name: name.to_string(),
        sessions: sessions
            .into_iter()
            .map(|(a, b)| (a.to_string(), b.map(str::to_string)))
            .collect(),
    };
    let record = f.fake.add_conference(
        &space.name,
        "2026-12-14T17:00:00Z",
        Some("2026-12-14T18:00:00Z"),
        &[
            person(
                "signed_in",
                Some(id21),
                "Amal",
                vec![
                    ("2026-12-14T17:00:00Z", Some("2026-12-14T17:20:00Z")),
                    ("2026-12-14T17:30:00Z", Some("2026-12-14T18:00:00Z")),
                ],
            ),
            person(
                "signed_in",
                Some(id25),
                "Huda",
                vec![("2026-12-14T17:05:00Z", None)],
            ),
            person(
                "anonymous",
                None,
                "Guest",
                vec![("2026-12-14T17:10:00Z", Some("2026-12-14T17:15:00Z"))],
            ),
        ],
    );
    f.fake.add_conference(
        &space.name,
        "2026-12-15T17:00:00Z",
        Some("2026-12-15T18:00:00Z"),
        &[],
    );
    f.fake.set_page_limit(1);
    let before = "2026-12-14T19:00:00Z".parse().unwrap();
    let records = api
        .list_conference_records(&cred, &space.name, before)
        .await
        .unwrap();
    assert_eq!(records.len(), 1, "the later meeting is filtered out");
    assert_eq!(records[0].name, record);
    let people = api.list_participants(&cred, &record).await.unwrap();
    assert_eq!(people.len(), 3, "read across three pages");
    assert!(f.fake.calls_of("list_participants").len() >= 3);
    assert_eq!(people[0].google_user_id(), Some(id21));
    assert_eq!(people[1].google_user_id(), Some(id25));
    assert_eq!(people[2].kind(), "anonymous");
    let sessions = api
        .list_participant_sessions(&cred, &people[0].name)
        .await
        .unwrap();
    assert_eq!(sessions.len(), 2);
    assert!(api
        .list_participant_sessions(&cred, &people[1].name)
        .await
        .unwrap()[0]
        .end_time
        .is_none());
    let filter = &f.fake.calls_of("list_conference_records")[0].query;
    assert!(filter.contains("start_time"), "{filter}");

    let s = f.session(f.room(T1).await, "completed").await;
    let room: Uuid = sqlx::query_scalar("SELECT room_id FROM sessions WHERE id = $1")
        .bind(s)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    for p in &people[..2] {
        sqlx::query(
            "INSERT INTO meet_participants (session_id, conference_record, participant, kind, google_user_id, display_name) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(s)
        .bind(&record)
        .bind(&p.name)
        .bind(p.kind())
        .bind(p.google_user_id())
        .bind(p.display_name())
        .execute(&f.pool)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO meet_identities (room_id, google_user_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(room)
    .bind(id25)
    .bind(f.id(S2))
    .execute(&f.pool)
    .await
    .unwrap();
    let matched: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT mp.google_user_id, u.id FROM meet_participants mp JOIN users u ON u.google_sub = mp.google_user_id \
         WHERE mp.session_id = $1 ORDER BY length(mp.google_user_id)",
    )
    .bind(s)
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        matched,
        vec![(id21.to_string(), f.id(St)), (id25.to_string(), f.id(S2))]
    );
    let remembered: String =
        sqlx::query_scalar("SELECT google_user_id FROM meet_identities WHERE room_id = $1")
            .bind(room)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(remembered, id25);

    // Error classes.
    for (status, want) in [
        (404, MeetError::NotFound),
        (403, MeetError::NoPermission),
        (429, MeetError::RateLimited),
    ] {
        f.fake.fail("get_space", status, 1);
        assert_eq!(
            api.get_space(&cred, &space.name).await.unwrap_err(),
            want,
            "{status}"
        );
    }
    f.fake.fail("get_space", 500, 1);
    assert!(matches!(
        api.get_space(&cred, &space.name).await,
        Err(MeetError::Unavailable(_))
    ));
    f.fake.fail("patch_access", 400, 1);
    assert!(matches!(
        api.patch_access(&cred, &space.name, "TRUSTED").await,
        Err(MeetError::Other(_))
    ));
    // A 401 with the cached token: one fresh token and a retry.
    let refreshes = f.fake.count("refresh");
    f.fake.fail("get_space", 401, 1);
    assert!(api.get_space(&cred, &space.name).await.is_ok());
    assert_eq!(f.fake.count("refresh"), refreshes + 1);
    // 401 again with the fresh token: a dead credential.
    f.fake.fail("get_space", 401, 2);
    assert_eq!(
        api.get_space(&cred, &space.name).await.unwrap_err(),
        MeetError::DeadCredential
    );
    // The token endpoint answers invalid_grant: a dead credential.
    api.forget_token(f.id(T1));
    f.fake.kill_refresh();
    assert_eq!(
        api.end_active_conference(&cred, &space.name)
            .await
            .unwrap_err(),
        MeetError::DeadCredential
    );
}
