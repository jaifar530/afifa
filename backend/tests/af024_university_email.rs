// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase A: the university e-mail check at sign-up (study R12, D17-D19)
//! and the institutions' domains. Cases that need PostgreSQL run when
//! `TEST_DATABASE_URL` is set.
//!
//! The switch `university_email_check` is global, so every database test here
//! holds `SWITCH` and leaves the switch on. Each test makes its own
//! institutions (own domains), never touching the seeded ones, so other suites
//! that use `a_sharqiyah` are not affected. The code is read from the queued
//! e-mail, as the student reads it.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{Duration, TimeZone, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;

use common::*;
use maqraa::university_email::{self as ue, Error, Refusal};

static SWITCH: Mutex<()> = Mutex::const_new(());
const PW: &str = "long-enough-password";

fn bearer(cfg: &maqraa::config::AppConfig, id: Uuid, role: &str) -> String {
    format!("Bearer {}", maqraa::auth::jwt::create_token(id, role, &cfg.jwt_secret).unwrap())
}

struct Ctx {
    pool: PgPool,
    app: axum::Router,
    cfg: maqraa::config::AppConfig,
    admin_id: Uuid,
    admin: String,
}

async fn setup() -> Option<Ctx> {
    let pool = test_pool().await?;
    let mut cfg = default_config();
    // Mail is queued (never sent in tests): the code is read from the queue.
    cfg.notifications_enabled = true;
    let app = app(state_with_google(pool.clone(), cfg.clone()));
    let (admin_id, _) = insert_password_user(&pool, "admin", PW).await;
    let admin = bearer(&cfg, admin_id, "admin");
    let ctx = Ctx { pool, app, cfg, admin_id, admin };
    ctx.set_switch(true).await;
    Some(ctx)
}

fn tag() -> String {
    Uuid::new_v4().simple().to_string()[..10].to_string()
}

impl Ctx {
    async fn send(&self, method: Method, uri: &str, body: Option<Value>, auth: &str) -> Reply {
        call(&self.app, method, uri, body, &[("authorization", auth), ("x-real-ip", "10.24.0.1")]).await
    }

    async fn set_switch(&self, on: bool) {
        let r = self
            .send(Method::PUT, "/api/admin/settings", Some(json!({ "university_email_check": on })), &self.admin)
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["university_email_check"], json!(on));
    }

    /// A new institution with these domains (through the admin API); its code.
    async fn institution(&self, domains: &[&str]) -> String {
        let r = self
            .send(
                Method::POST,
                "/api/admin/institutions",
                Some(json!({
                    "name_ar": format!("جامعة اختبار {}", tag()),
                    "kind": "university",
                    "email_domains": domains,
                })),
                &self.admin,
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        r.json["code"].as_str().unwrap().to_string()
    }

    async fn set_domains(&self, code: &str, domains: &[&str]) -> Reply {
        self.send(
            Method::PUT,
            &format!("/api/admin/institutions/{code}"),
            Some(json!({ "email_domains": domains })),
            &self.admin,
        )
        .await
    }

    /// A user of `role` whose profile names `institution`.
    async fn user_at(&self, role: &str, institution: Option<&str>) -> (Uuid, String) {
        let (id, _) = insert_password_user(&self.pool, role, PW).await;
        sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1")
            .bind(id)
            .bind(institution)
            .execute(&self.pool)
            .await
            .unwrap();
        (id, bearer(&self.cfg, id, role))
    }

    async fn me(&self, token: &str) -> Value {
        let r = self.send(Method::GET, "/api/auth/me", None, token).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r.json
    }

    async fn required(&self, token: &str) -> bool {
        self.me(token).await["university_email_required"].as_bool().expect("university_email_required")
    }

    async fn request(&self, token: &str, email: &str) -> Reply {
        self.send(Method::POST, "/api/me/university-email/code", Some(json!({ "email": email })), token)
            .await
    }

    async fn verify(&self, token: &str, code: &str) -> Reply {
        self.send(Method::POST, "/api/me/university-email/verify", Some(json!({ "code": code })), token)
            .await
    }

    /// The code in the latest OTP e-mail queued for this user.
    async fn mailed_code(&self, user: Uuid) -> String {
        let text: String = sqlx::query_scalar(
            "SELECT body_text FROM notifications WHERE recipient_user_id = $1 AND template_key = 'university_email_code' \
             ORDER BY created_at DESC, id DESC LIMIT 1",
        )
        .bind(user)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        six_digits(&text).expect("a code in the mail")
    }

    /// Ages this user's codes, as if `secs` seconds had passed.
    async fn age_codes(&self, user: Uuid, secs: i64) {
        sqlx::query(
            "UPDATE university_email_codes SET created_at = created_at - make_interval(secs => $2), \
             expires_at = expires_at - make_interval(secs => $2) WHERE user_id = $1",
        )
        .bind(user)
        .bind(secs as f64)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// A public open halaqah (no approval) of a new teacher.
    async fn open_room(&self) -> (Uuid, Uuid) {
        let (teacher, _) = insert_password_user(&self.pool, "teacher", PW).await;
        let room = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, max_students, is_public, enrollment_open, requires_approval) \
             VALUES ($1, $2, $3, 20, TRUE, TRUE, FALSE)",
        )
        .bind(room)
        .bind(format!("حلقة {}", tag()))
        .bind(teacher)
        .execute(&self.pool)
        .await
        .unwrap();
        (room, teacher)
    }

    /// Request + verify with the mailed code.
    async fn pass(&self, user: Uuid, token: &str, email: &str) {
        let r = self.request(token, email).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let code = self.mailed_code(user).await;
        let r = self.verify(token, &code).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }
}

/// The first run of exactly six ASCII digits.
fn six_digits(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i - start == 6 {
                return Some(chars[start..i].iter().collect());
            }
        } else {
            i += 1;
        }
    }
    None
}

fn code_of(r: &Reply) -> &str {
    r.json.get("code").and_then(Value::as_str).unwrap_or("")
}

fn refusal(res: Result<impl std::fmt::Debug, Error>) -> Refusal {
    match res {
        Err(Error::Refused(r)) => r,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------

#[tokio::test]
async fn wrong_domain_refused() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (_, st) = c.user_at("student", Some(&inst)).await;
    assert!(c.required(&st).await);
    let r = c.request(&st, "sara@gmail.com").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(code_of(&r), "wrong_domain");
    let r = c.request(&st, "not-an-address").await;
    assert_eq!(code_of(&r), "invalid_email");
    // The state answers the domain hint.
    let s = c.send(Method::GET, "/api/me/university-email", None, &st).await;
    assert_eq!(s.json["domains"], json!([d]));
    assert_eq!(s.json["required"], json!(true));
}

#[tokio::test]
async fn sub_domain_refused() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (_, st) = c.user_at("student", Some(&inst)).await;
    let r = c.request(&st, &format!("sara@student.{d}")).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(code_of(&r), "wrong_domain");
    // The exact domain in capitals is fine (case-insensitive).
    let r = c.request(&st, &format!("Sara@{}", d.to_uppercase())).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["pending"]["email"], json!(format!("sara@{d}")));
}

#[tokio::test]
async fn right_code_completes_and_sets_verified() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (id, st) = c.user_at("student", Some(&inst)).await;
    let email = format!("s{}@{d}", tag());
    let r = c.request(&st, &email).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Five a day for her, but three a day for one address (fix pass 1, finding 2).
    assert_eq!(r.json["codes_left_today"], json!(2));
    assert!(r.json["resend_at"].is_string());
    let code = c.mailed_code(id).await;
    // Arabic digits are accepted too.
    let arabic: String = code.chars().map(|ch| char::from_u32(0x0660 + ch.to_digit(10).unwrap()).unwrap()).collect();
    let r = c.verify(&st, &arabic).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_email_required"], json!(false));
    assert_eq!(r.json["university_email"], json!(email));
    assert!(r.json["university_email_verified_at"].is_string());
    let me = c.me(&st).await;
    assert_eq!(me["university_email_required"], json!(false));
    let (at, by): (Option<chrono::DateTime<Utc>>, Option<Uuid>) = sqlx::query_as(
        "SELECT university_email_verified_at, university_email_verified_by FROM users WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert!(at.is_some());
    assert_eq!(by, None, "verified with a code, not by hand");
    // The code is never stored in clear.
    let stored: String = sqlx::query_scalar("SELECT code_hash FROM university_email_codes WHERE user_id = $1")
        .bind(id)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_ne!(stored, code);
    assert!(!stored.contains(&code));
}

#[tokio::test]
async fn expired_code_refused() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (id, _) = c.user_at("student", Some(&inst)).await;
    let t0 = Utc.with_ymd_and_hms(2031, 2, 10, 8, 0, 0).unwrap();
    ue::request_code(&c.pool, &c.cfg, id, &format!("x@{d}"), t0).await.unwrap();
    let code = c.mailed_code(id).await;
    // Ten minutes later it is dead; one second before, it would still work.
    let late = t0 + Duration::minutes(ue::CODE_TTL_MINUTES);
    assert_eq!(refusal(ue::verify_code(&c.pool, &c.cfg, id, &code, late).await), Refusal::CodeExpired);
    let s = ue::status(&c.pool, id, late).await.unwrap();
    assert!(s.pending.is_none());
    ue::verify_code(&c.pool, &c.cfg, id, &code, late - Duration::seconds(1)).await.unwrap();
}

#[tokio::test]
async fn reused_code_refused() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (id, st) = c.user_at("student", Some(&inst)).await;
    c.pass(id, &st, &format!("r{}@{d}", tag())).await;
    let code = c.mailed_code(id).await;
    // Once verified she is not asked again.
    let r = c.verify(&st, &code).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code_of(&r), "not_required");
    // Even if her verification is cleared later, the used code stays used.
    sqlx::query("UPDATE users SET university_email_verified_at = NULL WHERE id = $1")
        .bind(id)
        .execute(&c.pool)
        .await
        .unwrap();
    let r = c.verify(&st, &code).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(code_of(&r), "code_used");
}

#[tokio::test]
async fn five_wrong_attempts_kill_the_code() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (id, st) = c.user_at("student", Some(&inst)).await;
    let r = c.request(&st, &format!("w@{d}")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let code = c.mailed_code(id).await;
    let wrong = if code == "000000" { "111111" } else { "000000" };
    for left in [4, 3, 2, 1] {
        let r = c.verify(&st, wrong).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
        assert_eq!(code_of(&r), "code_wrong");
        assert_eq!(r.json["attempts_left"], json!(left));
    }
    let r = c.verify(&st, wrong).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "{}", r.text);
    assert_eq!(code_of(&r), "too_many_attempts");
    // The right code no longer works either.
    let r = c.verify(&st, &code).await;
    assert_eq!(code_of(&r), "too_many_attempts");
    assert!(c.required(&st).await);
    // Malformed input is refused without costing an attempt.
    let r = c.verify(&st, "12ab").await;
    assert_eq!(code_of(&r), "invalid_code");
}

#[tokio::test]
async fn resend_before_60_seconds_refused() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (id, st) = c.user_at("student", Some(&inst)).await;
    let email = format!("q@{d}");
    assert_eq!(c.request(&st, &email).await.status, StatusCode::OK);
    let r = c.request(&st, &email).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "{}", r.text);
    assert_eq!(code_of(&r), "resend_too_soon");
    let wait = r.json["retry_after"].as_i64().unwrap();
    assert!((55..=60).contains(&wait), "{wait}");

    // On a moved clock: 59 s refused, 60 s allowed, and the old code dies.
    let (id2, _) = c.user_at("student", Some(&inst)).await;
    let t0 = Utc.with_ymd_and_hms(2031, 3, 10, 8, 0, 0).unwrap();
    ue::request_code(&c.pool, &c.cfg, id2, &format!("q2@{d}"), t0).await.unwrap();
    let first = c.mailed_code(id2).await;
    assert_eq!(
        refusal(ue::request_code(&c.pool, &c.cfg, id2, &format!("q2@{d}"), t0 + Duration::seconds(59)).await),
        Refusal::ResendTooSoon { retry_after: 1 }
    );
    ue::request_code(&c.pool, &c.cfg, id2, &format!("q2@{d}"), t0 + Duration::seconds(60)).await.unwrap();
    let second = c.mailed_code(id2).await;
    if first != second {
        assert_eq!(
            refusal(ue::verify_code(&c.pool, &c.cfg, id2, &first, t0 + Duration::seconds(61)).await),
            Refusal::CodeWrong { attempts_left: 4 },
            "the replaced code does not open the new one"
        );
    }
    ue::verify_code(&c.pool, &c.cfg, id2, &second, t0 + Duration::seconds(62)).await.unwrap();
    let _ = id;
}

#[tokio::test]
async fn sixth_code_in_a_day_refused() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (id, _) = c.user_at("student", Some(&inst)).await;
    // 2031-04-10 06:00 Muscat; five codes two minutes apart. Fix pass 1
    // (finding 2): one address takes three codes a day, so the last two go to
    // a second address.
    let t0 = Utc.with_ymd_and_hms(2031, 4, 10, 2, 0, 0).unwrap();
    let email = format!("day@{d}");
    let other = format!("day2@{d}");
    for i in 0..5 {
        let at = t0 + Duration::minutes(2 * i);
        if i == 3 {
            let s = ue::request_code(&c.pool, &c.cfg, id, &email, at).await;
            assert_eq!(refusal(s), Refusal::DailyCodeLimit, "a fourth code to one address");
        }
        let to = if i < 3 { &email } else { &other };
        let s = ue::request_code(&c.pool, &c.cfg, id, to, at).await.unwrap();
        let address_left = if i < 3 { 2 - i } else { 5 - i };
        assert_eq!(s.codes_left_today, (4 - i).min(address_left), "code {i}");
    }
    let sixth = t0 + Duration::minutes(12);
    assert_eq!(refusal(ue::request_code(&c.pool, &c.cfg, id, &email, sixth).await), Refusal::DailyCodeLimit);
    // Same day in Muscat until 20:00 UTC; the next Muscat day allows codes again.
    let late = Utc.with_ymd_and_hms(2031, 4, 10, 19, 59, 0).unwrap();
    assert_eq!(refusal(ue::request_code(&c.pool, &c.cfg, id, &email, late).await), Refusal::DailyCodeLimit);
    let next_day = Utc.with_ymd_and_hms(2031, 4, 10, 20, 0, 0).unwrap();
    ue::request_code(&c.pool, &c.cfg, id, &email, next_day).await.unwrap();
}

#[tokio::test]
async fn address_verified_by_another_account_refused() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (a, ta) = c.user_at("student", Some(&inst)).await;
    let (b, tb) = c.user_at("student", Some(&inst)).await;
    let email = format!("shared{}@{d}", tag());
    // Both ask for a code for the same address; A verifies first.
    assert_eq!(c.request(&ta, &email).await.status, StatusCode::OK);
    assert_eq!(c.request(&tb, &email.to_uppercase()).await.status, StatusCode::OK);
    let code_b = c.mailed_code(b).await;
    c.verify(&ta, &c.mailed_code(a).await).await;
    assert!(!c.required(&ta).await);
    let r = c.verify(&tb, &code_b).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code_of(&r), "email_taken");
    // And a new request for it is refused before any mail goes out.
    c.age_codes(b, 120).await;
    let r = c.request(&tb, &email).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code_of(&r), "email_taken");
    assert!(c.required(&tb).await);
}

#[tokio::test]
async fn staff_never_required() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    for role in ["admin", "supervisor", "teacher"] {
        let (_, t) = c.user_at(role, Some(&inst)).await;
        assert!(!c.required(&t).await, "{role}");
        let r = c.request(&t, &format!("staff@{d}")).await;
        assert_eq!(code_of(&r), "not_required", "{role}");
    }
    // A teacher invited by the admin (AF-019 staff invitation), signing in
    // with Google for the first time.
    let email = unique_email("invited-teacher");
    let r = c
        .send(
            Method::POST,
            "/api/admin/staff",
            Some(json!({ "email": email, "name": "Invited Teacher", "role": "teacher" })),
            &c.admin,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let invited = Uuid::parse_str(r.json["user"]["id"].as_str().unwrap()).unwrap();
    sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1")
        .bind(invited)
        .bind(&inst)
        .execute(&c.pool)
        .await
        .unwrap();
    let r = post(
        &c.app,
        "/api/auth/google",
        json!({ "credential": format!("sub-{}|{email}|Invited Teacher", tag()) }),
        "10.24.0.2",
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["user"]["role"], json!("teacher"));
    assert_eq!(r.json["user"]["university_email_required"], json!(false));
}

#[tokio::test]
async fn institution_without_domains_not_required() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let inst = c.institution(&[]).await;
    let (_, st) = c.user_at("student", Some(&inst)).await;
    assert!(!c.required(&st).await);
    let r = c.request(&st, "a@x.edu.om").await;
    assert_eq!(code_of(&r), "not_required");
    // No institution at all: not asked either.
    let (_, none) = c.user_at("student", None).await;
    assert!(!c.required(&none).await);
}

#[tokio::test]
async fn switch_off_not_required() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (_, st) = c.user_at("student", Some(&inst)).await;
    assert!(c.required(&st).await);
    c.set_switch(false).await;
    let off = c.required(&st).await;
    let r = c.request(&st, &format!("s@{d}")).await;
    c.set_switch(true).await;
    assert!(!off);
    assert_eq!(code_of(&r), "not_required");
    assert!(c.required(&st).await, "on again: asked again");
    // Each change is audited.
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'setting_changed' AND target_label = 'university_email_check' \
         AND actor_id = $1",
    )
    .bind(c.admin_id)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(n, 2);
}

#[tokio::test]
async fn student_from_before_the_switch_becomes_required_when_domains_are_added() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let inst = c.institution(&[]).await;
    // An existing student who already has a halaqah.
    let (id, st) = c.user_at("student", Some(&inst)).await;
    let (room, _) = c.open_room().await;
    let r = c.send(Method::POST, &format!("/api/rooms/{room}/join"), Some(json!({})), &st).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert!(!c.required(&st).await);
    // The admin enters the institution's domains: at her next sign-in she gets the step.
    let d = format!("u{}.edu.om", tag());
    let r = c.set_domains(&inst, &[&d]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["email_domains"], json!([d]));
    assert!(c.required(&st).await);
    c.pass(id, &st, &format!("old{}@{d}", tag())).await;
    assert!(!c.required(&st).await);
    // Verified once: removing the domains later does not undo it, and adding
    // them back does not ask again.
    c.set_domains(&inst, &[]).await;
    c.set_domains(&inst, &[&d]).await;
    assert!(!c.required(&st).await);
}

#[tokio::test]
async fn join_refused_while_pending_and_allowed_after() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (id, st) = c.user_at("student", Some(&inst)).await;
    let (room, teacher) = c.open_room().await;
    let r = c.send(Method::POST, &format!("/api/rooms/{room}/join"), Some(json!({})), &st).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code_of(&r), "university_email_required");
    // The share link too.
    let token = format!("tok{}", tag());
    sqlx::query("INSERT INTO share_links (token, target_type, target_id, created_by) VALUES ($1, 'halaqah', $2, $3)")
        .bind(&token)
        .bind(room)
        .bind(teacher)
        .execute(&c.pool)
        .await
        .unwrap();
    let r = c.send(Method::POST, &format!("/api/share-links/{token}/accept"), Some(json!({})), &st).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code_of(&r), "university_email_required");
    let enrolled: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM enrollments WHERE student_id = $1")
        .bind(id)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(enrolled, 0);

    c.pass(id, &st, &format!("j{}@{d}", tag())).await;
    let r = c.send(Method::POST, &format!("/api/share-links/{token}/accept"), Some(json!({})), &st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["joined"], json!(true));
    let (room2, _) = c.open_room().await;
    let r = c.send(Method::POST, &format!("/api/rooms/{room2}/join"), Some(json!({})), &st).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
}

#[tokio::test]
async fn admin_manual_verify_writes_audit_and_non_admin_refused() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (id, st) = c.user_at("student", Some(&inst)).await;
    let email = format!("m{}@{d}", tag());
    assert_eq!(c.request(&st, &email).await.status, StatusCode::OK);
    let uri = format!("/api/admin/users/{id}/university-email/verify");
    for role in ["supervisor", "teacher", "student"] {
        let (_, t) = c.user_at(role, None).await;
        let r = c.send(Method::POST, &uri, Some(json!({})), &t).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role}: {}", r.text);
    }
    assert!(c.required(&st).await);

    // The admin page shows the address and its state.
    let r = c.send(Method::GET, &format!("/api/users/{id}"), None, &c.admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_email_status"]["email"], json!(email));
    assert_eq!(r.json["university_email_status"]["required"], json!(true));

    let r = c.send(Method::POST, &uri, None, &c.admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_email_status"]["required"], json!(false));
    assert_eq!(r.json["university_email_status"]["verified_by"], json!(c.admin_id.to_string()));
    assert!(!c.required(&st).await);
    let rows: Vec<(String, Value)> = sqlx::query_as(
        "SELECT actor_role, details FROM audit_log WHERE action = 'university_email_verified' AND target_id = $1",
    )
    .bind(id)
    .fetch_all(&c.pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "admin");
    assert_eq!(rows[0].1["email"], json!(email));
    assert_eq!(rows[0].1["manual"], json!(true));

    // Twice → already verified; a staff account → not a student.
    let r = c.send(Method::POST, &uri, Some(json!({})), &c.admin).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code_of(&r), "already_verified");
    let (t, _) = c.user_at("teacher", Some(&inst)).await;
    let r = c
        .send(Method::POST, &format!("/api/admin/users/{t}/university-email/verify"), Some(json!({})), &c.admin)
        .await;
    assert_eq!(code_of(&r), "not_student");
    // A student who never typed an address can be confirmed with one given by the admin.
    let (other, _) = c.user_at("student", Some(&inst)).await;
    let r = c
        .send(
            Method::POST,
            &format!("/api/admin/users/{other}/university-email/verify"),
            Some(json!({ "email": email })),
            &c.admin,
        )
        .await;
    assert_eq!(code_of(&r), "email_taken", "one address, one account");
}

#[tokio::test]
async fn otp_mail_is_queued_with_the_security_class_and_the_code_only_in_the_body() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (id, st) = c.user_at("student", Some(&inst)).await;
    // She turned every e-mail category off: the code is still sent.
    sqlx::query(
        "INSERT INTO notification_preferences (user_id, calendar_invites, invitation_emails, session_reminders, \
         session_updates, other_emails) VALUES ($1, FALSE, FALSE, FALSE, FALSE, FALSE)",
    )
    .bind(id)
    .execute(&c.pool)
    .await
    .unwrap();
    let uni = format!("otp{}@{d}", tag());
    assert_eq!(c.request(&st, &uni).await.status, StatusCode::OK);
    let (to, class, subject, html, text, locale): (String, Option<String>, String, String, String, String) = sqlx::query_as(
        "SELECT recipient_email, email_class, subject, body_html, body_text, locale FROM notifications \
         WHERE recipient_user_id = $1 AND template_key = 'university_email_code'",
    )
    .bind(id)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let sign_in: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(to, uni, "sent to the university address");
    assert_ne!(to, sign_in);
    assert_eq!(class.as_deref(), Some("security"));
    assert_eq!(locale, "ar");
    let code = six_digits(&text).unwrap();
    assert!(html.contains(&code));
    assert!(!subject.contains(&code), "the code is not in the subject");
    assert!(html.contains("dir=\"rtl\""));
    assert!(!html.contains("/settings/notifications"), "security mail has no opt-out link");
}

#[tokio::test]
async fn admin_edits_domains_validated() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let inst = c.institution(&[]).await;
    let r = c.set_domains(&inst, &[" UTAS.edu.OM ", "utas.edu.om", "chs.moh.gov.om"]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["email_domains"], json!(["utas.edu.om", "chs.moh.gov.om"]));
    for bad in ["@utas.edu.om", "*.utas.edu.om", "utas", "a b.om", "x@y.om"] {
        let r = c.set_domains(&inst, &[bad]).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}: {}", r.text);
        assert_eq!(r.error(), "invalid_domain", "{bad}");
    }
    let many: Vec<String> = (0..11).map(|i| format!("d{i}.om")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(c.set_domains(&inst, &many).await.error(), "too_many_domains");
    // The list is unchanged by the refused edits; the admin list shows it.
    let r = c.send(Method::GET, "/api/admin/institutions", None, &c.admin).await;
    let row = r.json.as_array().unwrap().iter().find(|i| i["code"] == json!(inst)).unwrap().clone();
    assert_eq!(row["email_domains"], json!(["utas.edu.om", "chs.moh.gov.om"]));
    // Not an admin: refused.
    let (_, t) = c.user_at("teacher", None).await;
    let r = c
        .send(Method::PUT, &format!("/api/admin/institutions/{inst}"), Some(json!({"email_domains": []})), &t)
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn changing_institution_clears_the_verification() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d1 = format!("u{}.edu.om", tag());
    let d2 = format!("u{}.edu.om", tag());
    let i1 = c.institution(&[&d1]).await;
    let i2 = c.institution(&[&d2]).await;
    let (id, st) = c.user_at("student", Some(&i1)).await;
    c.pass(id, &st, &format!("c{}@{d1}", tag())).await;
    let step = |code: &str| {
        json!({
            "gender": "female", "birth_year": 2000, "country": "OM", "phone": "+96891234567",
            "spoken_languages": ["ar"], "university_code": code,
        })
    };
    // Saving the same institution keeps it.
    let r = c.send(Method::PUT, "/api/profile", Some(step(&i1)), &st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_email_required"], json!(false));
    // Another institution with domains: the step comes back.
    let r = c.send(Method::PUT, "/api/profile", Some(step(&i2)), &st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_email_required"], json!(true));
    // The old address does not fit the new institution.
    c.age_codes(id, 120).await;
    let r = c.request(&st, &format!("c@{d1}")).await;
    assert_eq!(code_of(&r), "wrong_domain");
}

#[tokio::test]
async fn new_google_student_gets_the_step_after_the_profile() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let email = unique_email("new-student");
    let r = post(
        &c.app,
        "/api/auth/google",
        json!({ "credential": format!("sub-{}|{email}|New Student", tag()), "role": "student" }),
        "10.24.0.3",
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // No institution yet: not asked (the profile step comes first).
    assert_eq!(r.json["user"]["university_email_required"], json!(false));
    let token = format!("Bearer {}", r.json["token"].as_str().unwrap());
    let r = c
        .send(
            Method::PUT,
            "/api/profile",
            Some(json!({
                "gender": "female", "birth_year": 2004, "country": "OM", "phone": "+96891234567",
                "spoken_languages": ["ar"], "university_code": inst,
            })),
            &token,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_email_required"], json!(true));
}

#[tokio::test]
async fn migration_seeds_the_two_ibra_institutions() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    // Re-running 070 is harmless (idempotent) and puts the seeds back if
    // another suite removed them.
    sqlx::raw_sql(include_str!("../migrations/070_university_email.sql"))
        .execute(&c.pool)
        .await
        .unwrap();
    type Row = (String, String, Option<String>, String, bool, Vec<String>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT code, name_ar, name_en, kind, enabled, email_domains FROM institutions \
         WHERE code IN ('utas_ibra', 'chs_ibra') ORDER BY code",
    )
    .fetch_all(&c.pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, "chs_ibra");
    assert_eq!(rows[0].1, "كلية العلوم الصحية إبراء");
    assert_eq!(rows[0].2.as_deref(), Some("College of Health Sciences – Ibra"));
    assert_eq!(rows[0].3, "college");
    assert_eq!(rows[1].0, "utas_ibra");
    assert_eq!(rows[1].1, "جامعة التقنية والعلوم التطبيقية بإبراء");
    assert_eq!(rows[1].2.as_deref(), Some("University of Technology and Applied Sciences – Ibra"));
    assert_eq!(rows[1].3, "university");
    for r in &rows {
        assert!(r.4, "{} enabled", r.0);
        assert!(r.5.is_empty(), "{} has no domains (the admin enters them)", r.0);
    }
    // Both are offered on the public list (the profile step).
    let r = call(&c.app, Method::GET, "/api/institutions", None, &[]).await;
    let codes: Vec<&str> = r.json.as_array().unwrap().iter().filter_map(|i| i["code"].as_str()).collect();
    assert!(codes.contains(&"utas_ibra") && codes.contains(&"chs_ibra"), "{codes:?}");
}

/// Two requests at the same moment cannot both pass the 60-second rule.
#[tokio::test]
async fn concurrent_requests_send_one_code() {
    let _g = SWITCH.lock().await;
    let Some(c) = setup().await else { return };
    let d = format!("u{}.edu.om", tag());
    let inst = c.institution(&[&d]).await;
    let (id, _) = c.user_at("student", Some(&inst)).await;
    let now = Utc.with_ymd_and_hms(2031, 5, 10, 8, 0, 0).unwrap();
    let email = format!("race@{d}");
    let (a, b) = tokio::join!(
        ue::request_code(&c.pool, &c.cfg, id, &email, now),
        ue::request_code(&c.pool, &c.cfg, id, &email, now),
    );
    assert_eq!([a.is_ok(), b.is_ok()].iter().filter(|ok| **ok).count(), 1);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM university_email_codes WHERE user_id = $1")
        .bind(id)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}
