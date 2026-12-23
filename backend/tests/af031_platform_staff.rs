// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-031: platform staff (مشرفة المنصة) under the super admin
//! (`plans/AF-031-platform-staff-role.md` 6.1, build notes B2-B7).
//!
//! - Staff do the daily operations (users, invitations of أميرات, role
//!   changes below them, courses, institutions, support contact, templates,
//!   the audit log) and are refused the super admin's five permissions.
//! - The rank rule (`403 account_locked`) on every endpoint that writes,
//!   re-mails or resets another account; admin accounts locked for everyone.
//! - Deleting an account with history needs `users_delete_any` (`409
//!   user_has_history`).
//! - The invitation of a مشرفة منصة, her Google sign-in, her permissions;
//!   an admin linked to Google signs in by subject, never by e-mail.
//! - `promote-admin` / `demote-admin` (B7: by Google account ID).
//! - The operational notices reach super admins and staff.
//! - A permission matrix over every admin route for the five roles, checked
//!   against the routes registered in `src/api/router.rs` and
//!   `src/google/mod.rs`.
//!
//! Tests that count rows, need "the last admin" or claim the daily digest run
//! in a database of their own (created in the same server, dropped at the
//! end), so the suite passes on a second run against a reused database.
//! Needs `TEST_DATABASE_URL`; without it the database part is skipped.

mod common;

use std::collections::BTreeSet;

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use uuid::Uuid;

use common::*;
use maqraa::admin_commands::{self, CommandError, Refusal};
use maqraa::authz::{permission_names, Role, RoleSettings};

const PW: &str = "long-enough-password";

// ------------------------------------------------------------------ fixture

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    /// A super admin with a password (as `create-admin` makes one).
    admin: Uuid,
    /// A مشرفة المنصة.
    staff: Uuid,
    /// Set when the fixture owns its database (dropped by [`Fx::finish`]).
    own_db: Option<String>,
}

/// A database of its own: created next to `TEST_DATABASE_URL`'s, migrated.
async fn fresh_pool() -> Option<(PgPool, String)> {
    let url = std::env::var("TEST_DATABASE_URL").ok().filter(|u| !u.trim().is_empty())?;
    let server = PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect");
    let name = format!("af031_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {name}")).execute(&server).await.expect("create database");
    server.close().await;
    let base = url.rsplit_once('/').expect("database in the URL").0;
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&format!("{base}/{name}"))
        .await
        .expect("connect to the new database");
    maqraa::run_migrations(&pool).await.expect("migrations");
    Some((pool, name))
}

async fn drop_db(pool: PgPool, name: &str) {
    pool.close().await;
    let url = std::env::var("TEST_DATABASE_URL").unwrap();
    let server = PgPoolOptions::new().max_connections(1).connect(&url).await.unwrap();
    sqlx::query(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"))
        .execute(&server)
        .await
        .unwrap();
}

impl Fx {
    async fn shared() -> Option<Fx> {
        let pool = test_pool().await?;
        Some(Fx::build(pool, default_config(), None).await)
    }

    async fn own(cfg: maqraa::config::AppConfig) -> Option<Fx> {
        let (pool, name) = fresh_pool().await?;
        Some(Fx::build(pool, cfg, Some(name)).await)
    }

    async fn build(pool: PgPool, cfg: maqraa::config::AppConfig, own_db: Option<String>) -> Fx {
        let app = app(state_with_google(pool.clone(), cfg.clone()));
        let admin = insert_password_user(&pool, "admin", PW).await.0;
        let staff = google_user(&pool, "platform_staff").await.0;
        Fx { pool, cfg, app, admin, staff, own_db }
    }

    async fn finish(self) {
        if let Some(name) = self.own_db {
            drop_db(self.pool, &name).await;
        }
    }

    fn token(&self, id: Uuid) -> String {
        // The role in the token is never used for a decision.
        format!("Bearer {}", maqraa::auth::jwt::create_token(id, "student", &self.cfg.jwt_secret).unwrap())
    }

    async fn call(&self, who: Uuid, method: Method, uri: &str, body: Option<Value>) -> Reply {
        let auth = self.token(who);
        call(&self.app, method, uri, body, &[("authorization", &auth), ("x-real-ip", "10.31.0.1")]).await
    }

    async fn get(&self, who: Uuid, uri: &str) -> Reply {
        self.call(who, Method::GET, uri, None).await
    }

    async fn post(&self, who: Uuid, uri: &str, body: Value) -> Reply {
        self.call(who, Method::POST, uri, Some(body)).await
    }

    async fn put(&self, who: Uuid, uri: &str, body: Value) -> Reply {
        self.call(who, Method::PUT, uri, Some(body)).await
    }

    async fn delete(&self, who: Uuid, uri: &str) -> Reply {
        self.call(who, Method::DELETE, uri, None).await
    }

    async fn user(&self, role: &str) -> Uuid {
        insert_password_user(&self.pool, role, PW).await.0
    }

    async fn google(&self, role: &str) -> (Uuid, String, String) {
        google_user(&self.pool, role).await
    }

    async fn role_of(&self, id: Uuid) -> String {
        sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn email_of(&self, id: Uuid) -> String {
        sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn exists(&self, id: Uuid) -> bool {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// Audit rows of `action` written by `actor`: (target_type, details).
    async fn audit_by(&self, actor: Uuid, action: &str) -> Vec<(Option<String>, Value)> {
        sqlx::query_as("SELECT target_type, details FROM audit_log WHERE actor_id = $1 AND action = $2 ORDER BY id")
            .bind(actor)
            .bind(action)
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }

    async fn room(&self, teacher: Uuid, active: bool) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO rooms (id, name, teacher_id, max_students, is_active) VALUES ($1, $2, $3, 20, $4)")
            .bind(id)
            .bind(format!("حلقة {}", &id.simple().to_string()[..6]))
            .bind(teacher)
            .bind(active)
            .execute(&self.pool)
            .await
            .unwrap();
        id
    }
}

/// An account linked to Google, without a password, as an invited or a
/// Google sign-up account is: (id, e-mail, Google subject).
async fn google_user(pool: &PgPool, role: &str) -> (Uuid, String, String) {
    let id = Uuid::new_v4();
    let email = unique_email(role);
    let sub = format!("sub-{}", Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO users (id, name, email, password_hash, role, google_sub, email_verified_at) \
         VALUES ($1, 'Google User', $2, NULL, $3::user_role, $4, NOW())",
    )
    .bind(id)
    .bind(&email)
    .bind(role)
    .bind(&sub)
    .execute(pool)
    .await
    .unwrap();
    (id, email, sub)
}

fn code(r: &Reply) -> &str {
    r.json["code"].as_str().or_else(|| r.json["error"].as_str()).unwrap_or("")
}

fn names(v: &Value) -> Vec<String> {
    let mut out: Vec<String> = v
        .as_array()
        .unwrap_or_else(|| panic!("not a list: {v}"))
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    out.sort();
    out
}

fn staff_permission_names() -> Vec<String> {
    let mut v: Vec<String> = permission_names(Role::PlatformStaff, &RoleSettings::ALL_ON)
        .into_iter()
        .map(String::from)
        .collect();
    v.sort();
    v
}

fn refused(r: &Reply, want: &str, what: &str) {
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{what}: {}", r.text);
    assert_eq!(code(r), want, "{what}: {}", r.text);
}

// ------------------------------------------------- daily operations (6.1)

/// Staff: users list (and `?role=platform_staff`), counts, invitation of an
/// أميرة, role change student → teacher, a course, an institution (audited),
/// the support contact (audited), a certificate template, the audit log, the
/// settings and role-switch pages, and `/api/auth/me` lists exactly the
/// staff permissions.
#[tokio::test]
async fn t_staff_daily_operations() {
    let Some(f) = Fx::own(default_config()).await else { return };
    let p = f.staff;
    let st = f.user("student").await;

    let r = f.get(p, "/api/users").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.get(p, "/api/users?role=platform_staff").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["total"], json!(1));
    assert_eq!(r.json["items"][0]["role"], json!("platform_staff"));
    let r = f.get(p, "/api/users/stats").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!((r.json["platform_staff"].clone(), r.json["admins"].clone()), (json!(1), json!(1)));
    let r = f.get(p, "/api/admin/dashboard").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["totals"]["platform_staff"], json!(1), "{}", r.json["totals"]);
    assert_eq!(r.json["totals"]["admins"], json!(1));

    let r = f
        .post(p, "/api/admin/staff", json!({ "email": unique_email("amira"), "name": "أميرة جديدة", "role": "teacher" }))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let r = f.put(p, &format!("/api/admin/users/{st}/role"), json!({ "role": "teacher" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.role_of(st).await, "teacher");

    let course = json!({
        "name_ar": "سورة مريم", "academic_year": "2031/2032",
        "registration_opens_at": "2031-12-01T04:00:00Z", "registration_closes_at": "2031-12-20T04:00:00Z",
        "teaching_starts_on": "2032-01-04", "teaching_ends_on": "2032-05-23"
    });
    let r = f.post(p, "/api/admin/courses", course).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);

    let r = f.post(p, "/api/admin/institutions", json!({ "name_ar": "جامعة الاختبار ٣١", "kind": "university" })).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let inst = r.json["code"].as_str().unwrap().to_string();
    let r = f.put(p, &format!("/api/admin/institutions/{inst}"), json!({ "email_domains": ["uni31.example"] })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.delete(p, &format!("/api/admin/institutions/{inst}")).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    let rows = f.audit_by(p, "institution_changed").await;
    let ops: Vec<&str> = rows.iter().map(|(_, d)| d["op"].as_str().unwrap()).collect();
    assert_eq!(ops, ["created", "updated", "deleted"], "{rows:?}");
    assert!(rows.iter().all(|(t, d)| t.as_deref() == Some("institution") && d["code"] == json!(inst)));
    assert_eq!(rows[1].1["to"]["email_domains"], json!(["uni31.example"]));

    // B4: one `setting_changed` row per changed support field; the same
    // values again write none.
    let body = json!({ "support_enabled": true, "support_email": "help@example.com" });
    let r = f.put(p, "/api/admin/settings", body.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["support_email"], json!("help@example.com"));
    let r = f.put(p, "/api/admin/settings", body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let rows = f.audit_by(p, "setting_changed").await;
    let keys: BTreeSet<&str> = rows.iter().map(|(_, d)| d["key"].as_str().unwrap()).collect();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(keys, BTreeSet::from(["support_email", "support_enabled"]));
    let email_row = rows.iter().find(|(_, d)| d["key"] == json!("support_email")).unwrap();
    assert_eq!((email_row.1["from"].clone(), email_row.1["to"].clone()), (Value::Null, json!("help@example.com")));
    assert!(rows.iter().all(|(t, _)| t.as_deref() == Some("setting")));

    let r = f.post(p, "/api/certificate-templates", json!({ "name": "شهادة إتمام", "kind": "completion" })).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);

    for uri in ["/api/admin/audit-log", "/api/admin/role-settings", "/api/admin/settings", "/api/admin/institutions"] {
        let r = f.get(p, uri).await;
        assert_eq!(r.status, StatusCode::OK, "{uri}: {}", r.text);
    }

    let r = f.get(p, "/api/auth/me").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["role"], json!("platform_staff"));
    assert_eq!(names(&r.json["permissions"]), staff_permission_names());
    f.finish().await;
}

// ------------------------------------------------------- refusals (6.1)

/// Staff are refused the super admin's things: the role switches, the two
/// platform switches (a mixed body writes nothing), the Google card,
/// recordings usage, a permanent delete, anything about platform staff and
/// admins.
#[tokio::test]
async fn t_staff_refusals() {
    let Some(f) = Fx::shared().await else { return };
    let p = f.staff;
    let p2 = f.google("platform_staff").await.0;
    let t = f.user("teacher").await;

    let r = f.put(p, "/api/admin/role-settings", json!({ "key": "teacher_create_rooms", "enabled": true })).await;
    refused(&r, "forbidden", "role switch");

    // B3: a body that touches a switch is refused whole.
    let before: Value = f.get(f.admin, "/api/admin/settings").await.json;
    let r = f.put(p, "/api/admin/settings", json!({ "male_registration_open": before["male_registration_open"] })).await;
    refused(&r, "app_settings_required", "male switch");
    let r = f
        .put(
            p,
            "/api/admin/settings",
            json!({ "support_email": "mixed-af031@example.com", "university_email_check": before["university_email_check"] }),
        )
        .await;
    refused(&r, "app_settings_required", "mixed body");
    let after: Value = f.get(f.admin, "/api/admin/settings").await.json;
    assert_eq!(after["support_email"], before["support_email"], "nothing written");
    assert!(f.audit_by(p, "setting_changed").await.is_empty());

    for uri in ["/api/admin/google", "/api/admin/recordings/usage"] {
        let r = f.get(p, uri).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{uri}: {}", r.text);
    }
    let r = f.post(p, &format!("/api/admin/google/jobs/{}/retry", Uuid::new_v4()), json!({})).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);

    // Room purge: refused by the role (`room_purge`), whatever the room
    // relation; the website's signal is the role-level permission list.
    let archived = f.room(t, false).await;
    let r = f.delete(p, &format!("/api/rooms/{archived}/permanent")).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    let r = f.get(p, &format!("/api/rooms/{archived}")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(!names(&r.json["capabilities"]).contains(&"room_purge".to_string()));
    let me = f.get(p, "/api/auth/me").await;
    assert!(!names(&me.json["permissions"]).contains(&"room_purge".to_string()));
    let me = f.get(f.admin, "/api/auth/me").await;
    assert!(names(&me.json["permissions"]).contains(&"room_purge".to_string()));
    let r = f.delete(f.admin, &format!("/api/rooms/{archived}/permanent")).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "the super admin purges: {}", r.text);

    // Platform staff are the super admin's to add, change and remove.
    let invite = json!({ "email": unique_email("ps"), "name": "مشرفة", "role": "platform_staff" });
    refused(&f.post(p, "/api/admin/staff", invite).await, "staff_manage_required", "invite staff");
    let create = json!({ "name": "مشرفة", "email": unique_email("ps"), "role": "platform_staff" });
    refused(&f.post(p, "/api/users", create).await, "staff_manage_required", "create staff");
    let r = f.put(p, &format!("/api/admin/users/{t}/role"), json!({ "role": "platform_staff" })).await;
    refused(&r, "staff_manage_required", "promote to staff");
    let r = f.put(p, &format!("/api/admin/users/{p2}/role"), json!({ "role": "teacher" })).await;
    refused(&r, "staff_manage_required", "demote staff");
    let r = f.put(p, &format!("/api/admin/users/{}/role", f.admin), json!({ "role": "teacher" })).await;
    refused(&r, "admin_role_locked", "demote admin");
    assert_eq!(f.role_of(t).await, "teacher");
    assert_eq!(f.role_of(p2).await, "platform_staff");

    // Edit, e-mail change and delete of an admin or another مشرفة منصة.
    let admin_email = f.email_of(f.admin).await;
    for target in [f.admin, p2] {
        let r = f.put(p, &format!("/api/users/{target}"), json!({ "name": "اسم آخر" })).await;
        refused(&r, "account_locked", "edit");
        let r = f.put(p, &format!("/api/users/{target}"), json!({ "email": unique_email("taken") })).await;
        refused(&r, "account_locked", "e-mail change");
        let r = f.delete(p, &format!("/api/users/{target}")).await;
        refused(&r, "account_locked", "delete");
        assert!(f.exists(target).await);
    }
    assert_eq!(f.email_of(f.admin).await, admin_email);
}

// ------------------------------------------------------------ rank rule

/// Every endpoint that writes, re-mails or resets another account, for the
/// pairs the rank rule refuses (staff → admin, staff → staff, admin → admin,
/// an admin on her own account through the user endpoints) and for the
/// pairs it allows (admin → staff, staff → أميرة).
#[tokio::test]
async fn t_rank_rule_on_every_account_writer() {
    let Some(f) = Fx::shared().await else { return };
    let (a, p) = (f.admin, f.staff);
    let a2 = f.user("admin").await;
    let p2 = f.google("platform_staff").await.0;
    let t = f.google("teacher").await.0;
    let mail = json!({ "subject": "موضوع", "message": "رسالة" });
    // (method, uri template, body): every writer of another account.
    let writers: Vec<(Method, &str, Option<Value>)> = vec![
        (Method::PUT, "/api/users/{t}", Some(json!({ "name": "اسم جديد" }))),
        (Method::POST, "/api/users/{t}/send-session-guide", None),
        (Method::POST, "/api/users/{t}/send-profile-reminder", None),
        (Method::POST, "/api/users/{t}/preview-custom-email", Some(mail.clone())),
        (Method::POST, "/api/users/{t}/send-custom-email", Some(mail.clone())),
        (Method::POST, "/api/users/{t}/notifications/{n}/resend", None),
        (Method::POST, "/api/admin/users/{t}/university-email/verify", Some(json!({}))),
        (Method::PUT, "/api/admin/users/{t}/institution", Some(json!({ "university_code": "nothing" }))),
        (Method::DELETE, "/api/users/{t}", None),
    ];
    let uri = |tpl: &str, target: Uuid| {
        tpl.replace("{t}", &target.to_string()).replace("{n}", &Uuid::new_v4().to_string())
    };
    for (actor, target, what) in [(p, a, "staff → admin"), (p, p2, "staff → staff"), (a, a2, "admin → admin"), (a, a, "admin → herself")] {
        for (method, tpl, body) in &writers {
            if actor == target && *method == Method::DELETE {
                continue; // deleting oneself is its own refusal (400 delete_self_account)
            }
            let r = f.call(actor, method.clone(), &uri(tpl, target), body.clone()).await;
            refused(&r, "account_locked", &format!("{what} {method} {tpl}"));
        }
        assert!(f.exists(target).await);
    }
    // Role changes: the role refusals come first (`admin_role_locked`,
    // `staff_manage_required`), `own_role` for oneself.
    let r = f.put(a, &format!("/api/admin/users/{a2}/role"), json!({ "role": "teacher" })).await;
    refused(&r, "admin_role_locked", "admin → admin role");
    let r = f.put(p, &format!("/api/admin/users/{p2}/role"), json!({ "role": "student" })).await;
    refused(&r, "staff_manage_required", "staff → staff role");

    // Allowed pairs: never `account_locked` (other answers belong to the
    // endpoint: 400 not a teaching role, 404 no such notification, 503
    // mail off, 400 unknown institution, 409 no reminder pending, 400 not a
    // student).
    for (actor, target) in [(a, p2), (p, t)] {
        for (method, tpl, body) in &writers {
            if *method == Method::DELETE {
                continue;
            }
            let r = f.call(actor, method.clone(), &uri(tpl, target), body.clone()).await;
            assert_ne!(r.status, StatusCode::FORBIDDEN, "{method} {tpl}: {}", r.text);
            assert_ne!(code(&r), "account_locked");
        }
    }
    let r = f.put(a, &format!("/api/users/{p2}"), json!({ "name": "مشرفة المنصة" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // The super admin changes a مشرفة منصة's role and removes her.
    let r = f.put(a, &format!("/api/admin/users/{p2}/role"), json!({ "role": "teacher" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.delete(a, &format!("/api/users/{p2}")).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
}

// -------------------------------------------------- takeover of 2.4 / passwords

/// Plan 2.4 as a scenario: staff cannot change the admin's e-mail (so no
/// reset link can go to an address of hers), `forgot_password` sends nothing
/// for an account without a password, a reset link does not give a password
/// back to an account that lost it, `change_password` sets no first
/// password, and a Google-linked admin cannot change her e-mail.
#[tokio::test]
async fn t_takeover_and_passwords() {
    let Some(f) = Fx::shared().await else { return };
    let (a, p) = (f.admin, f.staff);
    let mine = unique_email("mine");
    let r = f.put(p, &format!("/api/users/{a}"), json!({ "email": mine })).await;
    refused(&r, "account_locked", "e-mail change of the admin");
    assert_ne!(f.email_of(a).await, mine);

    let tokens = |id: Uuid| {
        let pool = f.pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM password_reset_tokens WHERE user_id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    let (g_admin, g_admin_email, _) = f.google("admin").await;
    let (g_student, g_student_email, _) = f.google("student").await;
    for (id, email) in [(g_admin, &g_admin_email), (g_student, &g_student_email)] {
        let r = post(&f.app, "/api/auth/password/forgot", json!({ "email": email }), "10.31.0.2").await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(tokens(id).await, 0, "no reset for an account without a password");
    }
    // Positive control: the password admin gets one.
    let pw_admin = f.user("admin").await;
    let r = post(&f.app, "/api/auth/password/forgot", json!({ "email": f.email_of(pw_admin).await }), "10.31.0.3").await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(tokens(pw_admin).await, 1);

    // A link sent while the account had a password, used after it lost it.
    let token = maqraa::auth::create_reset_token(&f.pool, pw_admin).await.unwrap();
    sqlx::query("UPDATE users SET password_hash = NULL WHERE id = $1").bind(pw_admin).execute(&f.pool).await.unwrap();
    let r = post(
        &f.app,
        "/api/auth/password/reset",
        json!({ "token": token, "new_password": "another-long-password" }),
        "10.31.0.4",
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    let hash: Option<String> = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(pw_admin)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert!(hash.is_none(), "no password was set");

    // No first password through the session (plan 3.3).
    let r = f.put(g_admin, "/api/auth/password", json!({ "new_password": "a-first-password" })).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code(&r), "password_not_set");
    // With a password: changed against the current one, as before.
    let r = f
        .put(a, "/api/auth/password", json!({ "current_password": PW, "new_password": PW }))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);

    // The e-mail of a Google-linked account is Google's, also an admin's.
    let r = f.put(g_admin, "/api/auth/me", json!({ "name": "مدير", "email": unique_email("new") })).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(code(&r), "email_managed_by_google");
}

// -------------------------------------------------------------- delete

/// Staff delete a fresh sign-up; an account with history is the super
/// admin's (`409 user_has_history`); a teacher with halaqat stays `409
/// teacher_has_rooms` for everyone.
#[tokio::test]
async fn t_delete_with_and_without_history() {
    let Some(f) = Fx::shared().await else { return };
    let (a, p) = (f.admin, f.staff);
    let fresh = f.google("student").await.0;
    let r = f.delete(p, &format!("/api/users/{fresh}")).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert!(!f.exists(fresh).await);

    let t = f.user("teacher").await;
    let room = f.room(t, true).await;
    let enrolled = f.user("student").await;
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'rejected')")
        .bind(room)
        .bind(enrolled)
        .execute(&f.pool)
        .await
        .unwrap();
    let sup = f.user("supervisor").await;
    let supervised = f.user("teacher").await;
    sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
        .bind(supervised)
        .bind(sup)
        .execute(&f.pool)
        .await
        .unwrap();
    for id in [enrolled, sup, supervised] {
        let r = f.delete(p, &format!("/api/users/{id}")).await;
        assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
        assert_eq!(code(&r), "user_has_history");
        assert!(f.exists(id).await);
    }
    let r = f.delete(p, &format!("/api/users/{t}")).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "teacher_has_rooms"), "{}", r.text);
    let r = f.delete(a, &format!("/api/users/{t}")).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "teacher_has_rooms"), "{}", r.text);

    for id in [enrolled, sup, supervised] {
        let r = f.delete(a, &format!("/api/users/{id}")).await;
        assert_eq!(r.status, StatusCode::NO_CONTENT, "the super admin: {}", r.text);
        assert!(!f.exists(id).await);
    }
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'user_deleted' AND actor_id = $1 AND target_id = $2",
    )
    .bind(p)
    .bind(fresh)
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(rows, vec![json!({ "role": "student" })]);
}

// ------------------------------------------------- invitation and sign-in

/// The super admin invites a مشرفة منصة (never with a supervisor); her first
/// Google sign-in links the account and `/api/auth/me` lists the staff
/// permissions; password sign-in stays refused to her (production default);
/// the super admin demotes her. An admin linked to Google signs in by
/// subject; found by e-mail only she is refused and not linked.
#[tokio::test]
async fn t_invitation_and_sign_in() {
    let Some(f) = Fx::shared().await else { return };
    let a = f.admin;
    let email = unique_email("platform-staff");
    let r = f
        .post(a, "/api/admin/staff", json!({ "email": email, "name": "مشرفة المنصة", "role": "platform_staff" }))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["user"]["role"], json!("platform_staff"));
    let id: Uuid = r.json["user"]["id"].as_str().unwrap().parse().unwrap();
    let rows = f.audit_by(a, "staff_invited").await;
    assert!(rows.iter().any(|(_, d)| d["role"] == json!("platform_staff")), "{rows:?}");
    let sup = f.user("supervisor").await;
    let r = f
        .post(
            a,
            "/api/admin/staff",
            json!({ "email": unique_email("ps"), "name": "مشرفة", "role": "platform_staff", "supervisor_id": sup }),
        )
        .await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_supervisor"), "{}", r.text);

    let sub = format!("sub-{}", Uuid::new_v4().simple());
    let r = post(&f.app, "/api/auth/google", json!({ "credential": format!("{sub}|{email}|Staff") }), "10.31.0.5").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["user"]["role"], json!("platform_staff"));
    let linked: Option<String> = sqlx::query_scalar("SELECT google_sub FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(linked.as_deref(), Some(sub.as_str()));
    let token = format!("Bearer {}", r.json["token"].as_str().unwrap());
    let me = call(&f.app, Method::GET, "/api/auth/me", None, &[("authorization", &token)]).await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.text);
    assert_eq!(names(&me.json["permissions"]), staff_permission_names());
    for p in ["operations_settings", "users_manage", "scope_all"] {
        assert!(names(&me.json["permissions"]).contains(&p.to_string()), "{p}");
    }
    for p in ["app_settings", "google_admin", "room_purge", "staff_manage", "users_delete_any"] {
        assert!(!names(&me.json["permissions"]).contains(&p.to_string()), "{p}");
    }

    // Password sign-in: refused to platform staff with the production
    // default (`PASSWORD_LOGIN_ROLES=admin`), like a wrong password.
    let (pw_staff, pw_staff_email) = insert_password_user(&f.pool, "platform_staff", PW).await;
    let r = post(&f.app, "/api/auth/login", json!({ "email": pw_staff_email, "password": PW }), "10.31.0.6").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.text);
    let r = f.put(a, &format!("/api/admin/users/{pw_staff}/role"), json!({ "role": "student" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    let r = f.put(a, &format!("/api/admin/users/{id}/role"), json!({ "role": "teacher" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.role_of(id).await, "teacher");
    let rows = f.audit_by(a, "role_changed").await;
    assert!(rows.iter().any(|(_, d)| d["from"] == json!("platform_staff") && d["to"] == json!("teacher")));

    // An admin linked to Google (by `promote-admin`) signs in by subject.
    let (g_admin, g_admin_email, g_sub) = f.google("admin").await;
    let r = post(&f.app, "/api/auth/google", json!({ "credential": format!("{g_sub}|{g_admin_email}|Owner") }), "10.31.0.7").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["user"]["id"], json!(g_admin.to_string()));
    assert_eq!(r.json["user"]["role"], json!("admin"));
    // Found by e-mail only: refused, never linked (AF-012), also with
    // another Google subject on the admin.
    let pw_admin_email = f.email_of(a).await;
    let other = format!("sub-{}", Uuid::new_v4().simple());
    let r = post(&f.app, "/api/auth/google", json!({ "credential": format!("{other}|{pw_admin_email}|X") }), "10.31.0.8").await;
    assert_eq!((r.status, r.error()), (StatusCode::FORBIDDEN, "admin_password_only"), "{}", r.text);
    let r = post(&f.app, "/api/auth/google", json!({ "credential": format!("{other}|{g_admin_email}|X") }), "10.31.0.9").await;
    assert_eq!((r.status, r.error()), (StatusCode::FORBIDDEN, "admin_password_only"), "{}", r.text);
    let subs: Vec<Option<String>> = sqlx::query_scalar("SELECT google_sub FROM users WHERE id = ANY($1) ORDER BY id")
        .bind(vec![a, g_admin])
        .fetch_all(&f.pool)
        .await
        .unwrap();
    assert!(!subs.contains(&Some(other.clone())), "not linked");
}

/// The super admin moves accounts with attachments into platform staff: the
/// guards of every role change hold (active enrolments: 409 until handled; a
/// supervised أميرة leaves her supervision row). What she teaches and the
/// أميرات assigned to her stay hers (AF-065 phases 1 and 2). A taken address is a 409 on invitation and creation; the account
/// behind it is neither changed nor mailed.
#[tokio::test]
async fn t_role_change_into_platform_staff() {
    let Some(f) = Fx::shared().await else { return };
    let (a, p) = (f.admin, f.staff);
    let supervise = |teacher: Uuid, supervisor: Uuid| {
        let pool = f.pool.clone();
        async move {
            sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
                .bind(teacher)
                .bind(supervisor)
                .execute(&pool)
                .await
                .unwrap();
        }
    };
    let to_staff = |id: Uuid, extra: Value| {
        let mut body = json!({ "role": "platform_staff" });
        body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        (format!("/api/admin/users/{id}/role"), body)
    };

    let teaching = f.user("teacher").await;
    f.room(teaching, true).await;
    let teaching_sup = f.user("supervisor").await;
    f.room(teaching_sup, false).await;
    for id in [teaching, teaching_sup] {
        let (uri, body) = to_staff(id, json!({}));
        let r = f.put(a, &uri, body).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(f.role_of(id).await, "platform_staff");
        let rooms: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rooms WHERE teacher_id = $1")
            .bind(id)
            .fetch_one(&f.pool)
            .await
            .unwrap();
        assert_eq!(rooms, 1, "she keeps her halaqah");
    }

    let sup = f.user("supervisor").await;
    let her_teacher = f.user("teacher").await;
    supervise(her_teacher, sup).await;
    let (uri, body) = to_staff(sup, json!({ "unassign": true }));
    let r = f.put(a, &uri, body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // AF-065 phase 2: with no option she keeps the أميرات assigned to her.
    let keeps = f.user("supervisor").await;
    supervise(her_teacher, keeps).await;
    let (uri, body) = to_staff(keeps, json!({}));
    let r = f.put(a, &uri, body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let kept: Option<Uuid> =
        sqlx::query_scalar("SELECT supervisor_id FROM teacher_supervision WHERE teacher_id = $1")
            .bind(her_teacher)
            .fetch_optional(&f.pool)
            .await
            .unwrap();
    assert_eq!(kept, Some(keeps));

    let supervised = f.user("teacher").await;
    supervise(supervised, f.user("supervisor").await).await;
    let (uri, body) = to_staff(supervised, json!({}));
    let r = f.put(a, &uri, body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    let student = f.user("student").await;
    let room = f.room(teaching, true).await;
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'pending')")
        .bind(room)
        .bind(student)
        .execute(&f.pool)
        .await
        .unwrap();
    let (uri, body) = to_staff(student, json!({}));
    let r = f.put(a, &uri, body).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "has_enrollments"), "{}", r.text);
    let (uri, body) = to_staff(student, json!({ "drop_enrollments": true }));
    let r = f.put(a, &uri, body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    for id in [sup, supervised, student] {
        assert_eq!(f.role_of(id).await, "platform_staff");
        let attached: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM rooms WHERE teacher_id = $1) \
             OR EXISTS (SELECT 1 FROM teacher_supervision WHERE teacher_id = $1 OR supervisor_id = $1) \
             OR EXISTS (SELECT 1 FROM enrollments WHERE student_id = $1 AND status IN ('pending', 'approved'))",
        )
        .bind(id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
        assert!(!attached, "{id} keeps a teaching or learning attachment");
    }

    // Taken addresses: the super admin's, another مشرفة منصة's.
    let p2 = f.google("platform_staff").await.0;
    for target in [a, p2] {
        let email = f.email_of(target).await;
        let invite = json!({ "email": email.to_uppercase(), "name": "أميرة", "role": "teacher" });
        let r = f.post(p, "/api/admin/staff", invite).await;
        assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "email_exists"), "{}", r.text);
        let create = json!({ "name": "أميرة", "email": email, "password": PW, "role": "teacher" });
        let r = f.post(p, "/api/users", create).await;
        assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
        let (name, role): (String, String) = sqlx::query_as("SELECT name, role::text FROM users WHERE id = $1")
            .bind(target)
            .fetch_one(&f.pool)
            .await
            .unwrap();
        assert_ne!(name, "أميرة");
        assert!(role == "admin" || role == "platform_staff", "{role}");
        let mailed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE recipient_user_id = $1")
            .bind(target)
            .fetch_one(&f.pool)
            .await
            .unwrap();
        assert_eq!(mailed, 0, "nothing sent to the existing account");
    }
}

// ------------------------------------------------------------ commands

fn refusal(r: Result<admin_commands::RoleChange, CommandError>) -> Refusal {
    match r {
        Err(CommandError::Refused(x)) => x,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// `promote-admin` matches by Google account ID only (B7); its
/// preconditions; `demote-admin` and the last admin; the audit rows; the
/// binary prints the user id, never the address.
#[tokio::test]
async fn t_promote_and_demote_admin() {
    let Some(f) = Fx::own(default_config()).await else { return };
    let pool = &f.pool;
    let a = f.admin;
    let a_email = f.email_of(a).await;
    let (t, t_email, t_sub) = f.google("teacher").await;
    let (other, other_email, other_sub) = f.google("student").await;

    // Refused: no subject (an e-mail alone), an unknown subject, an e-mail
    // that is not the account's, a password-only account.
    assert_eq!(refusal(admin_commands::promote_admin(pool, None, Some(&t_email)).await), Refusal::GoogleSubRequired);
    assert_eq!(refusal(admin_commands::promote_admin(pool, Some("  "), Some(&t_email)).await), Refusal::GoogleSubRequired);
    assert_eq!(refusal(admin_commands::promote_admin(pool, Some("sub-nobody"), None).await), Refusal::NotFound);
    assert_eq!(
        refusal(admin_commands::promote_admin(pool, Some(&t_sub), Some(&other_email)).await),
        Refusal::EmailMismatch
    );
    let pw_teacher = f.user("teacher").await;
    let pw_email = f.email_of(pw_teacher).await;
    assert_eq!(refusal(admin_commands::promote_admin(pool, None, Some(&pw_email)).await), Refusal::GoogleSubRequired);
    assert_eq!(refusal(admin_commands::promote_admin(pool, Some(&a_email), None).await), Refusal::NotFound);
    // Preconditions: a حلقة taught, teachers supervised, being supervised,
    // an enrolment; already an admin.
    let (teaching, _, teaching_sub) = f.google("teacher").await;
    f.room(teaching, false).await;
    assert_eq!(refusal(admin_commands::promote_admin(pool, Some(&teaching_sub), None).await), Refusal::TeachesHalaqat);
    let (sup, _, sup_sub) = f.google("supervisor").await;
    let (assigned, _, assigned_sub) = f.google("teacher").await;
    sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
        .bind(assigned)
        .bind(sup)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(refusal(admin_commands::promote_admin(pool, Some(&sup_sub), None).await), Refusal::Supervises);
    assert_eq!(refusal(admin_commands::promote_admin(pool, Some(&assigned_sub), None).await), Refusal::Supervised);
    let room = f.room(pw_teacher, true).await;
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'pending')")
        .bind(room)
        .bind(other)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(refusal(admin_commands::promote_admin(pool, Some(&other_sub), None).await), Refusal::HasEnrollments);
    for id in [t, teaching, sup, assigned, other] {
        assert_ne!(f.role_of(id).await, "admin");
    }
    let none: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE action = 'role_changed'")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(none, 0, "a refusal writes nothing");

    // The right subject (and the matching address, any case): promoted.
    let done = admin_commands::promote_admin(pool, Some(&t_sub), Some(&t_email.to_uppercase())).await.unwrap();
    assert_eq!((done.user_id, done.from, done.to), (t, Role::Teacher, Role::Admin));
    assert_eq!(f.role_of(t).await, "admin");
    assert_eq!(refusal(admin_commands::promote_admin(pool, Some(&t_sub), None).await), Refusal::AlreadyAdmin);
    let row: (Option<Uuid>, String, String, Option<Uuid>, Value) = sqlx::query_as(
        "SELECT actor_id, actor_role, action, target_id, details FROM audit_log WHERE action = 'role_changed' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(row.0, None);
    assert_eq!(row.1, "cli");
    assert_eq!(row.3, Some(t));
    assert_eq!(row.4, json!({ "from": "teacher", "to": "admin", "command": "promote-admin" }));
    // The promoted account signs in with Google (by its subject).
    let r = post(&f.app, "/api/auth/google", json!({ "credential": format!("{t_sub}|{t_email}|Owner") }), "10.31.0.10").await;
    assert_eq!((r.status, r.json["user"]["role"].clone()), (StatusCode::OK, json!("admin")), "{}", r.text);

    // demote-admin: argument checks, not an admin, then back to teacher.
    assert_eq!(refusal(admin_commands::demote_admin(pool, None, None, "teacher").await), Refusal::LookupRequired);
    assert_eq!(refusal(admin_commands::demote_admin(pool, Some(&t_sub), None, "admin").await), Refusal::InvalidTarget);
    assert_eq!(
        refusal(admin_commands::demote_admin(pool, Some(&t_sub), None, "platform_staff").await),
        Refusal::InvalidTarget
    );
    assert_eq!(refusal(admin_commands::demote_admin(pool, Some(&other_sub), None, "student").await), Refusal::NotAdmin);
    assert_eq!(
        refusal(admin_commands::demote_admin(pool, Some(&t_sub), Some(&a_email), "teacher").await),
        Refusal::EmailMismatch
    );
    let done = admin_commands::demote_admin(pool, Some(&t_sub), None, "teacher").await.unwrap();
    assert_eq!((done.from, done.to), (Role::Admin, Role::Teacher));
    assert_eq!(f.role_of(t).await, "teacher");
    // The password admin is the last one: never demoted (by e-mail alone).
    assert_eq!(
        refusal(admin_commands::demote_admin(pool, None, Some(&a_email), "student").await),
        Refusal::LastAdmin
    );
    assert_eq!(f.role_of(a).await, "admin");
    let details: Vec<Value> = sqlx::query_scalar("SELECT details FROM audit_log WHERE action = 'role_changed' ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap();
    assert_eq!(details.len(), 2);
    assert_eq!(details[1], json!({ "from": "admin", "to": "teacher", "command": "demote-admin" }));

    // The binary prints its one result line and nothing else, also with
    // every log level on: the user id, never the address or the subject.
    let url = std::env::var("TEST_DATABASE_URL").unwrap();
    let db_url = format!("{}/{}", url.rsplit_once('/').unwrap().0, f.own_db.as_deref().unwrap());
    let run = |args: &[&str]| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_maqraa-backend"))
            .args(args)
            .env("DATABASE_URL", &db_url)
            .env("JWT_SECRET", "test-secret-test-secret-test-secret-test-secret")
            .env("RUST_LOG", "debug")
            .output()
            .expect("run the backend binary");
        let text = |b: &[u8]| String::from_utf8_lossy(b).to_string();
        (out.status.success(), text(&out.stdout), text(&out.stderr))
    };
    let (ok, stdout, stderr) = run(&["promote-admin", "--google-sub", &t_sub, "--email", &t_email]);
    assert!(ok, "{stdout} {stderr}");
    assert_eq!(stdout, format!("promote-admin: user {t} is now admin (was teacher)\n"));
    assert_eq!(stderr, "");
    let (ok, stdout, stderr) = run(&["promote-admin", "--email", &t_email]);
    assert!(!ok);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "promote-admin: refused: --google-sub is required: the account is found by its Google account ID only\n"
    );
    let (ok, stdout, stderr) = run(&["demote-admin", "--google-sub", &t_sub, "--to", "teacher"]);
    assert!(ok, "{stderr}");
    assert_eq!((stdout, stderr), (format!("demote-admin: user {t} is now teacher (was admin)\n"), String::new()));
    let (ok, stdout, stderr) = run(&["demote-admin", "--email", &a_email, "--to", "student"]);
    assert!(!ok);
    assert_eq!(stdout, "");
    assert!(stderr.starts_with("demote-admin: refused: ") && stderr.lines().count() == 1, "{stderr}");
    assert!(!stderr.contains('@'), "{stderr}");
    f.finish().await;
}

// ------------------------------------------------------------- notices

/// P11: the daily sign-ups digest and a change request of an أميرة without
/// a مشرفة reach the super admin and platform staff, nobody else.
#[tokio::test]
async fn t_operational_notices_reach_staff() {
    let mut cfg = default_config();
    cfg.notifications_enabled = true;
    cfg.digest_send_hour = 0;
    let Some(f) = Fx::own(cfg).await else { return };
    let (a, p) = (f.admin, f.staff);
    let sup = f.user("supervisor").await;
    let t = f.user("teacher").await;
    let _new = f.google("student").await;

    maqraa::notifications::run_jobs(&f.pool, &f.cfg, Utc::now()).await.unwrap();
    let digest: Vec<Uuid> = sqlx::query_scalar(
        "SELECT recipient_user_id FROM notifications WHERE template_key = 'new_signup_digest' ORDER BY recipient_user_id",
    )
    .fetch_all(&f.pool)
    .await
    .unwrap();
    let mut want = vec![a, p];
    want.sort();
    assert_eq!(digest, want);

    // A change request of an أميرة with no مشرفة: one in-app entry each for
    // the super admin and the staff member.
    let inst = format!("af31_{}", &Uuid::new_v4().simple().to_string()[..8]);
    sqlx::query("INSERT INTO institutions (code, name_ar, kind) VALUES ($1, $2, 'university')")
        .bind(&inst)
        .bind(format!("جامعة {inst}"))
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1")
        .bind(t)
        .bind(&inst)
        .execute(&f.pool)
        .await
        .unwrap();
    let now = Utc::now();
    let course: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
         teaching_starts_on, teaching_ends_on, published_at) \
         VALUES ('سورة مريم', '2026/2027', 'Asia/Muscat', $1, $2, $3, $4, NOW()) RETURNING id",
    )
    .bind(now - Duration::hours(1))
    .bind(now + Duration::days(5))
    .bind(now.date_naive() + Duration::days(10))
    .bind(now.date_naive() + Duration::days(65))
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let r = f
        .post(
            a,
            &format!("/api/courses/{course}/series"),
            json!({ "teacher_id": t, "weekday": 2, "start_minute": 600, "delivery_mode": "online" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let room: Uuid = r.json["id"].as_str().unwrap().parse().unwrap();
    let session: Uuid = sqlx::query_scalar("SELECT id FROM sessions WHERE room_id = $1 ORDER BY scheduled_at LIMIT 1")
        .bind(room)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f
        .post(t, &format!("/api/sessions/{session}/change-requests"), json!({ "kind": "cancel", "reason": "مرض" }))
        .await;
    assert!(r.status.is_success(), "{}", r.text);
    let told: Vec<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM in_app_notifications WHERE kind = 'change_request' ORDER BY user_id",
    )
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(told, want, "not the مشرفة الأميرات {sup}, not the أميرة {t}");
    // Staff decide it.
    let request: Uuid = r.json["id"].as_str().unwrap().parse().unwrap();
    let r = f.post(p, &format!("/api/change-requests/{request}/reject"), json!({ "note": "لا" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    f.finish().await;
}

// ------------------------------------------------------ permission matrix

/// Expected answer of one row for one role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    /// Anything but 401/403 (a 400, 404 or 409 for the dummy body or id is
    /// fine: the permission check was passed).
    Allowed,
    /// 403.
    Refused,
}

/// `"yynnn"` → per role (admin, platform staff, supervisor, teacher, student).
fn wants(s: &str) -> [Want; 5] {
    let w: Vec<Want> = s
        .chars()
        .map(|c| match c {
            'y' => Want::Allowed,
            'n' => Want::Refused,
            _ => panic!("bad matrix cell {c}"),
        })
        .collect();
    w.try_into().unwrap()
}

/// The routes of the matrix: (method, path as registered, the URI to call,
/// a body that deserialises, the expected answers). `{x}` in the URI is a
/// random id (or code); nothing a row calls changes shared state for the
/// roles allowed (unknown ids and keys, empty or invalid bodies).
///
/// Keep in sync with `src/api/router.rs` and `src/google/mod.rs`: the test
/// fails when a route under `/api/admin` is registered there and missing
/// here, or when a row here names a route that no longer exists.
/// One matrix row: method, path as registered, URI to call, body, answers.
type Row = (&'static str, &'static str, String, Option<Value>, [Want; 5]);

#[rustfmt::skip]
fn matrix() -> Vec<Row> {
    let id = || Uuid::new_v4().to_string();
    let sched = json!({ "teaching_starts_on": "2033-01-01", "teaching_ends_on": "2033-02-01" });
    let mail = json!({ "subject": "s", "message": "m" });
    vec![
        // ---- /api/admin
        ("POST", "/api/admin/users/{id}/university-email/verify", format!("/api/admin/users/{}/university-email/verify", id()), Some(json!({})), wants("yynnn")),
        ("PUT", "/api/admin/users/{id}/institution", format!("/api/admin/users/{}/institution", id()), Some(json!({ "university_code": "x" })), wants("yynnn")),
        ("GET", "/api/admin/dashboard", "/api/admin/dashboard".into(), None, wants("yynnn")),
        ("GET", "/api/admin/funnel", "/api/admin/funnel".into(), None, wants("yynnn")),
        ("GET", "/api/admin/settings", "/api/admin/settings".into(), None, wants("yynnn")),
        ("PUT", "/api/admin/settings", "/api/admin/settings".into(), Some(json!({})), wants("yynnn")),
        ("GET", "/api/admin/audit-log", "/api/admin/audit-log".into(), None, wants("yynnn")),
        ("GET", "/api/admin/role-settings", "/api/admin/role-settings".into(), None, wants("yynnn")),
        ("PUT", "/api/admin/role-settings", "/api/admin/role-settings".into(), Some(json!({ "key": "no_such_switch", "enabled": true })), wants("ynnnn")),
        ("POST", "/api/admin/staff", "/api/admin/staff".into(), Some(json!({ "email": "matrix@example.com", "name": "س", "role": "student" })), wants("yynnn")),
        ("PUT", "/api/admin/users/{id}/role", format!("/api/admin/users/{}/role", id()), Some(json!({ "role": "teacher" })), wants("yynnn")),
        ("GET", "/api/admin/supervision", "/api/admin/supervision".into(), None, wants("yynnn")),
        ("PUT", "/api/admin/supervision/{teacher_id}", format!("/api/admin/supervision/{}", id()), Some(json!({ "supervisor_id": null })), wants("yynnn")),
        ("GET", "/api/admin/institutions", "/api/admin/institutions".into(), None, wants("yynnn")),
        ("POST", "/api/admin/institutions", "/api/admin/institutions".into(), Some(json!({})), wants("yynnn")),
        ("PUT", "/api/admin/institutions/{code}", "/api/admin/institutions/inst_none0000".into(), Some(json!({})), wants("yynnn")),
        ("DELETE", "/api/admin/institutions/{code}", "/api/admin/institutions/inst_none0000".into(), None, wants("yynnn")),
        // AF-042: the help videos catalogue (operations_settings). Empty bodies and
        // unknown ids, so an allowed call writes nothing (400 or 404).
        ("GET", "/api/admin/help-videos", "/api/admin/help-videos".into(), None, wants("yynnn")),
        ("POST", "/api/admin/help-videos", "/api/admin/help-videos".into(), Some(json!({})), wants("yynnn")),
        ("POST", "/api/admin/help-videos/import", "/api/admin/help-videos/import".into(), Some(json!({})), wants("yynnn")),
        // AF-066: «من شاهدت ماذا».
        ("GET", "/api/admin/help-videos/watchers", "/api/admin/help-videos/watchers".into(), None, wants("yynnn")),
        ("PUT", "/api/admin/help-videos/{id}", format!("/api/admin/help-videos/{}", id()), Some(json!({})), wants("yynnn")),
        ("DELETE", "/api/admin/help-videos/{id}", format!("/api/admin/help-videos/{}", id()), None, wants("yynnn")),
        ("GET", "/api/admin/help-videos/{id}/media", format!("/api/admin/help-videos/{}/media", id()), None, wants("yynnn")),
        ("PUT", "/api/admin/rooms/{id}/website-listing", format!("/api/admin/rooms/{}/website-listing", id()), Some(json!({ "website_listed": false })), wants("yynnn")),
        ("GET", "/api/admin/courses", "/api/admin/courses".into(), None, wants("yynnn")),
        ("POST", "/api/admin/courses", "/api/admin/courses".into(), Some(json!({})), wants("yynnn")),
        ("GET", "/api/admin/courses/{id}", format!("/api/admin/courses/{}", id()), None, wants("yynnn")),
        ("PUT", "/api/admin/courses/{id}", format!("/api/admin/courses/{}", id()), Some(json!({})), wants("yynnn")),
        ("DELETE", "/api/admin/courses/{id}", format!("/api/admin/courses/{}", id()), None, wants("yynnn")),
        ("POST", "/api/admin/courses/{id}/publish", format!("/api/admin/courses/{}/publish", id()), None, wants("yynnn")),
        ("POST", "/api/admin/courses/{id}/archive", format!("/api/admin/courses/{}/archive", id()), None, wants("yynnn")),
        ("POST", "/api/admin/courses/{id}/unarchive", format!("/api/admin/courses/{}/unarchive", id()), None, wants("yynnn")),
        ("POST", "/api/admin/courses/{id}/clone", format!("/api/admin/courses/{}/clone", id()), Some(json!({})), wants("yynnn")),
        ("GET", "/api/admin/courses/{id}/teachers", format!("/api/admin/courses/{}/teachers", id()), None, wants("yynnn")),
        ("POST", "/api/admin/courses/{id}/invitations", format!("/api/admin/courses/{}/invitations", id()), Some(json!({})), wants("yynnn")),
        ("POST", "/api/admin/courses/{id}/schedule-change/preview", format!("/api/admin/courses/{}/schedule-change/preview", id()), Some(sched.clone()), wants("yynnn")),
        ("POST", "/api/admin/courses/{id}/schedule-change/apply", format!("/api/admin/courses/{}/schedule-change/apply", id()), Some(sched), wants("yynnn")),
        // AF-046: academic years and the course settings (bodies that write nothing).
        ("GET", "/api/admin/academic-years", "/api/admin/academic-years".into(), None, wants("yynnn")),
        ("POST", "/api/admin/academic-years", "/api/admin/academic-years".into(), Some(json!({})), wants("yynnn")),
        ("PUT", "/api/admin/academic-years/{id}", format!("/api/admin/academic-years/{}", id()), Some(json!({})), wants("yynnn")),
        // AF-046 phase B2: unknown years and empty bodies, so an allowed call
        // writes nothing (404 or 400).
        ("POST", "/api/admin/academic-years/{id}/copy", format!("/api/admin/academic-years/{}/copy", id()), Some(json!({})), wants("yynnn")),
        ("POST", "/api/admin/academic-years/{id}/archive", format!("/api/admin/academic-years/{}/archive", id()), Some(json!({})), wants("yynnn")),
        ("POST", "/api/admin/academic-years/{id}/merge", format!("/api/admin/academic-years/{}/merge", id()), Some(json!({})), wants("yynnn")),
        ("GET", "/api/admin/course-settings", "/api/admin/course-settings".into(), None, wants("yynnn")),
        ("PUT", "/api/admin/course-settings", "/api/admin/course-settings".into(), Some(json!({})), wants("yynnn")),
        ("GET", "/api/admin/recordings/usage", "/api/admin/recordings/usage".into(), None, wants("ynnnn")),
        ("GET", "/api/admin/google", "/api/admin/google".into(), None, wants("ynnnn")),
        ("POST", "/api/admin/google/jobs/{id}/retry", format!("/api/admin/google/jobs/{}/retry", id()), None, wants("ynnnn")),
        // AF-035: an unknown id, so the allowed call writes nothing (400 unknown_user).
        ("PUT", "/api/admin/google/testers", "/api/admin/google/testers".into(), Some(json!({ "user_ids": [id()] })), wants("ynnnn")),
        // ---- users
        ("GET", "/api/users", "/api/users".into(), None, wants("yynnn")),
        ("POST", "/api/users", "/api/users".into(), Some(json!({ "name": "س", "email": "matrix@example.com", "role": "no_such_role" })), wants("yynnn")),
        ("GET", "/api/users/stats", "/api/users/stats".into(), None, wants("yynnn")),
        ("GET", "/api/users/{id}", format!("/api/users/{}", id()), None, wants("yynnn")),
        ("PUT", "/api/users/{id}", format!("/api/users/{}", id()), Some(json!({})), wants("yynnn")),
        ("DELETE", "/api/users/{id}", format!("/api/users/{}", id()), None, wants("yynnn")),
        ("POST", "/api/users/{id}/send-session-guide", format!("/api/users/{}/send-session-guide", id()), None, wants("yynnn")),
        ("POST", "/api/users/{id}/send-profile-reminder", format!("/api/users/{}/send-profile-reminder", id()), None, wants("yynnn")),
        ("POST", "/api/users/{id}/preview-custom-email", format!("/api/users/{}/preview-custom-email", id()), Some(mail.clone()), wants("yynnn")),
        ("POST", "/api/users/{id}/send-custom-email", format!("/api/users/{}/send-custom-email", id()), Some(mail), wants("yynnn")),
        ("GET", "/api/users/{id}/notifications", format!("/api/users/{}/notifications", id()), None, wants("yynnn")),
        ("POST", "/api/users/{id}/notifications/{notification_id}/resend", format!("/api/users/{}/notifications/{}/resend", id(), id()), None, wants("yynnn")),
        // ---- a حلقة for good
        ("DELETE", "/api/rooms/{id}/permanent", format!("/api/rooms/{}/permanent", id()), None, wants("ynnnn")),
        // ---- certificate templates and their images (AF-047: a teacher only while
        // «الأميرات يُصدرن الشهادات» is on; off by default)
        ("GET", "/api/certificate-templates", "/api/certificate-templates".into(), None, wants("yyynn")),
        ("POST", "/api/certificate-templates", "/api/certificate-templates".into(), Some(json!({ "name": "x", "kind": "no_such_kind" })), wants("yynnn")),
        ("POST", "/api/certificate-templates/from-starter", "/api/certificate-templates/from-starter".into(), Some(json!({ "starter": "no_such", "name": "x", "kind": "completion" })), wants("yynnn")),
        ("POST", "/api/certificate-templates/preview", "/api/certificate-templates/preview".into(), Some(json!({ "doc": {} })), wants("yynnn")),
        ("GET", "/api/certificate-templates/{id}", format!("/api/certificate-templates/{}", id()), None, wants("yynnn")),
        ("PUT", "/api/certificate-templates/{id}", format!("/api/certificate-templates/{}", id()), Some(json!({ "name": "x", "kind": "completion", "teachers_can_issue": false, "doc": {}, "version": 1 })), wants("yynnn")),
        ("DELETE", "/api/certificate-templates/{id}", format!("/api/certificate-templates/{}", id()), None, wants("yynnn")),
        ("POST", "/api/certificate-templates/{id}/publish", format!("/api/certificate-templates/{}/publish", id()), None, wants("yynnn")),
        ("POST", "/api/certificate-templates/{id}/archive", format!("/api/certificate-templates/{}/archive", id()), None, wants("yynnn")),
        ("POST", "/api/certificate-templates/{id}/duplicate", format!("/api/certificate-templates/{}/duplicate", id()), None, wants("yynnn")),
        ("GET", "/api/certificate-templates/{id}/preview.pdf", format!("/api/certificate-templates/{}/preview.pdf", id()), None, wants("yynnn")),
        ("GET", "/api/certificate-templates/{id}/thumb.png", format!("/api/certificate-templates/{}/thumb.png", id()), None, wants("yyynn")),
        ("GET", "/api/certificate-fonts", "/api/certificate-fonts".into(), None, wants("yynnn")),
        ("GET", "/api/certificate-assets", "/api/certificate-assets".into(), None, wants("yynnn")),
        ("GET", "/api/certificate-assets/{id}", format!("/api/certificate-assets/{}", id()), None, wants("yynnn")),
        ("DELETE", "/api/certificate-assets/{id}", format!("/api/certificate-assets/{}", id()), None, wants("yynnn")),
        // ---- supervision pages (the admin board is under /api/admin)
        ("GET", "/api/supervision/teachers", "/api/supervision/teachers".into(), None, wants("yyynn")),
        ("GET", "/api/supervision/teachers/{teacher_id}", format!("/api/supervision/teachers/{}", id()), None, wants("yyynn")),
        ("GET", "/api/supervision/teachers/{teacher_id}/students", format!("/api/supervision/teachers/{}/students", id()), None, wants("yyynn")),
    ]
}

/// (method, path) of every route registered in a router source file.
fn registered_routes(source: &str) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    for block in source.split(".route(").skip(1) {
        let block = block.split(".merge(").next().unwrap().split(".with_state(").next().unwrap();
        let Some(start) = block.find('"') else { continue };
        let rest = &block[start + 1..];
        let path = &rest[..rest.find('"').unwrap()];
        for method in ["get", "post", "put", "delete", "patch"] {
            let calls = [format!(" {method}("), format!("({method}("), format!(".{method}("), format!("::{method}(")];
            if calls.iter().any(|c| rest.contains(c.as_str())) {
                out.insert((method.to_uppercase(), path.to_string()));
            }
        }
    }
    out
}

/// Every admin route, for the five roles: allowed (not 401/403) or refused
/// (403), as plan 2.2 and 3.2 say. The table must cover every route under
/// `/api/admin` that the routers register.
#[tokio::test]
async fn t_permission_matrix() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut routes = registered_routes(&std::fs::read_to_string(src.join("api/router.rs")).unwrap());
    routes.extend(registered_routes(&std::fs::read_to_string(src.join("google/mod.rs")).unwrap()));
    assert!(routes.len() > 150, "the route parser found only {} routes", routes.len());
    let table = matrix();
    let rows: BTreeSet<(String, String)> = table.iter().map(|r| (r.0.to_string(), r.1.to_string())).collect();
    let missing: Vec<_> = routes.iter().filter(|(_, p)| p.starts_with("/api/admin")).filter(|r| !rows.contains(*r)).collect();
    assert!(missing.is_empty(), "admin routes missing from the matrix: {missing:?}");
    let stale: Vec<_> = rows.iter().filter(|r| !routes.contains(*r)).collect();
    assert!(stale.is_empty(), "matrix rows naming no registered route: {stale:?}");

    // A database of its own: some admin lists are not paginated, and on a
    // reused database they outgrow the test client's 1 MiB body limit.
    let Some(f) = Fx::own(default_config()).await else { return };
    let actors = [
        f.admin,
        f.staff,
        f.user("supervisor").await,
        f.user("teacher").await,
        f.user("student").await,
    ];
    let role_names = ["admin", "platform_staff", "supervisor", "teacher", "student"];
    let mut wrong = Vec::new();
    for (method, path, uri, body, want) in &table {
        for (i, actor) in actors.iter().enumerate() {
            let m = Method::from_bytes(method.as_bytes()).unwrap();
            let r = f.call(*actor, m, uri, body.clone()).await;
            let ok = match want[i] {
                Want::Allowed => r.status != StatusCode::FORBIDDEN && r.status != StatusCode::UNAUTHORIZED,
                Want::Refused => r.status == StatusCode::FORBIDDEN,
            };
            if !ok {
                wrong.push(format!("{method} {path} as {}: {} {}", role_names[i], r.status, r.text));
            }
        }
    }
    f.finish().await;
    assert!(wrong.is_empty(), "{} cells differ:\n{}", wrong.len(), wrong.join("\n"));
}
