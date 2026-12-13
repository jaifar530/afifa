// SPDX-License-Identifier: AGPL-3.0-or-later
//! HTTP-level tests for AF-023: institutions an admin manages
//! (`/api/admin/institutions`), the public list (`/api/institutions`) and the
//! institution rule of `PUT /api/profile`. Cases that need PostgreSQL run when
//! `TEST_DATABASE_URL` is set.
//!
//! The `institutions` table is global in the shared test database, so every
//! database test holds `TABLE` and puts the seed state back (only
//! `a_sharqiyah`, enabled) at its start and its end.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;

use common::*;

static TABLE: Mutex<()> = Mutex::const_new(());

fn bearer(cfg: &maqraa::config::AppConfig, id: Uuid, role: &str) -> String {
    format!("Bearer {}", maqraa::auth::jwt::create_token(id, role, &cfg.jwt_secret).unwrap())
}

async fn send(app: &axum::Router, method: Method, uri: &str, body: Option<Value>, auth: &str) -> Reply {
    call(app, method, uri, body, &[("authorization", auth)]).await
}

/// A valid profile-step body for a student.
fn step() -> Value {
    json!({
        "gender": "female",
        "birth_year": 2000,
        "country": "OM",
        "phone": "+96891234567",
        "spoken_languages": ["ar"],
    })
}

fn step_with(code: &str) -> Value {
    let mut v = step();
    v["university_code"] = json!(code);
    v
}

/// The seed state: only `a_sharqiyah`, enabled. Users pointed at a removed
/// institution are reset first.
async fn reset(pool: &PgPool) {
    sqlx::query(
        "UPDATE users SET university_code = NULL \
         WHERE university_code IN (SELECT code FROM institutions WHERE code <> 'a_sharqiyah')",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM institutions WHERE code <> 'a_sharqiyah'").execute(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO institutions (code, name_ar, name_en, kind, enabled) \
         VALUES ('a_sharqiyah', 'جامعة الشرقية', 'A''Sharqiyah University', 'university', TRUE) \
         ON CONFLICT (code) DO UPDATE SET name_ar = EXCLUDED.name_ar, name_en = EXCLUDED.name_en, \
         kind = EXCLUDED.kind, enabled = TRUE",
    )
    .execute(pool)
    .await
    .unwrap();
}

struct Ctx {
    pool: PgPool,
    app: axum::Router,
    cfg: maqraa::config::AppConfig,
    admin: String,
}

impl Ctx {
    async fn user(&self, role: &str) -> (Uuid, String) {
        let (id, _) = insert_password_user(&self.pool, role, "long-enough-password").await;
        (id, bearer(&self.cfg, id, role))
    }

    async fn create(&self, body: Value) -> Reply {
        send(&self.app, Method::POST, "/api/admin/institutions", Some(body), &self.admin).await
    }

    /// Adds an institution and answers its code.
    async fn add(&self, name_ar: &str, kind: &str, enabled: bool) -> String {
        let r = self.create(json!({"name_ar": name_ar, "kind": kind, "enabled": enabled})).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        r.json["code"].as_str().unwrap().to_string()
    }

    async fn update(&self, code: &str, body: Value) -> Reply {
        send(&self.app, Method::PUT, &format!("/api/admin/institutions/{code}"), Some(body), &self.admin).await
    }

    async fn delete(&self, code: &str) -> Reply {
        send(&self.app, Method::DELETE, &format!("/api/admin/institutions/{code}"), None, &self.admin).await
    }

    async fn admin_list(&self) -> Vec<Value> {
        let r = send(&self.app, Method::GET, "/api/admin/institutions", None, &self.admin).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r.json.as_array().unwrap().clone()
    }

    async fn public_list(&self, query: &str) -> Vec<Value> {
        let r = call(&self.app, Method::GET, &format!("/api/institutions{query}"), None, &[]).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r.json.as_array().unwrap().clone()
    }
}

async fn setup() -> Option<Ctx> {
    let pool = test_pool().await?;
    reset(&pool).await;
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    let (admin_id, _) = insert_password_user(&pool, "admin", "long-enough-password").await;
    let admin = bearer(&cfg, admin_id, "admin");
    Some(Ctx { pool, app, cfg, admin })
}

fn codes(list: &[Value]) -> Vec<String> {
    list.iter().map(|v| v["code"].as_str().unwrap().to_string()).collect()
}

fn find<'a>(list: &'a [Value], code: &str) -> &'a Value {
    list.iter().find(|v| v["code"] == code).unwrap_or_else(|| panic!("{code} not listed"))
}

#[tokio::test]
async fn admin_routes_need_a_signed_in_user() {
    let app = app(state(unreachable_pool(), default_config()));
    let r = call(&app, Method::GET, "/api/admin/institutions", None, &[]).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let r = call(&app, Method::DELETE, "/api/admin/institutions/a_sharqiyah", None, &[]).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn migration_creates_the_table_and_seeds_a_sharqiyah() {
    let _guard = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    let cols: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns \
         WHERE table_name = 'institutions' ORDER BY ordinal_position",
    )
    .fetch_all(&ctx.pool)
    .await
    .unwrap();
    // AF-024 (migration 070) added `email_domains`.
    assert_eq!(
        cols,
        ["code", "name_ar", "name_en", "kind", "enabled", "created_at", "updated_at", "updated_by", "email_domains"]
    );
    let list = ctx.public_list("").await;
    assert_eq!(
        list,
        vec![json!({
            "code": "a_sharqiyah",
            "name_ar": "جامعة الشرقية",
            "name_en": "A'Sharqiyah University",
            "kind": "university",
            "enabled": true,
        })]
    );
    reset(&ctx.pool).await;
}

#[tokio::test]
async fn admin_routes_are_admin_only() {
    let _guard = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    for role in ["student", "teacher"] {
        let (_, auth) = ctx.user(role).await;
        let r = send(&ctx.app, Method::GET, "/api/admin/institutions", None, &auth).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role} list");
        let body = json!({"name_ar": "كلية الاختبار", "kind": "college"});
        let r = send(&ctx.app, Method::POST, "/api/admin/institutions", Some(body), &auth).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role} create");
        let r = send(
            &ctx.app,
            Method::PUT,
            "/api/admin/institutions/a_sharqiyah",
            Some(json!({"enabled": false})),
            &auth,
        )
        .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role} update");
        let r = send(&ctx.app, Method::DELETE, "/api/admin/institutions/a_sharqiyah", None, &auth).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role} delete");
    }
    // Nothing changed.
    assert_eq!(codes(&ctx.admin_list().await), ["a_sharqiyah"]);
    reset(&ctx.pool).await;
}

#[tokio::test]
async fn admin_creates_lists_and_edits_institutions() {
    let _guard = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };

    let r = ctx
        .create(json!({"name_ar": "  كلية الدراسات المصرفية  ", "name_en": " College of Banking ", "kind": "college"}))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let code = r.json["code"].as_str().unwrap().to_string();
    let hex = code.strip_prefix("inst_").expect("inst_ prefix");
    assert!(hex.len() == 8 && hex.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{code}");
    assert_eq!(r.json["name_ar"], "كلية الدراسات المصرفية");
    assert_eq!(r.json["name_en"], "College of Banking");
    assert_eq!(r.json["kind"], "college");
    assert_eq!(r.json["enabled"], true, "enabled by default");
    assert_eq!(r.json["users_count"], 0);

    let list = ctx.admin_list().await;
    assert_eq!(codes(&list), ["a_sharqiyah".to_string(), code.clone()]);
    assert_eq!(find(&list, &code)["users_count"], 0);

    // Only the keys sent change.
    let r = ctx.update(&code, json!({"kind": "school"})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["kind"], "school");
    assert_eq!(r.json["name_en"], "College of Banking");
    assert_eq!(r.json["name_ar"], "كلية الدراسات المصرفية");

    let r = ctx.update(&code, json!({"name_ar": "مدرسة الاختبار", "name_en": null})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name_ar"], "مدرسة الاختبار");
    assert_eq!(r.json["name_en"], Value::Null, "null clears the English name");

    let r = ctx.update(&code, json!({"name_en": "Test School"})).await;
    assert_eq!(r.json["name_en"], "Test School");
    let r = ctx.update(&code, json!({"name_en": "  "})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name_en"], Value::Null, "empty clears the English name");

    let r = ctx.update(&code, json!({})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name_ar"], "مدرسة الاختبار");

    // Added disabled on purpose.
    let r = ctx.create(json!({"name_ar": "جامعة قيد الإعداد", "kind": "university", "enabled": false})).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["enabled"], false);

    let r = ctx.update("inst_00000000", json!({"kind": "school"})).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let r = ctx.delete("inst_00000000").await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    let by: Option<Uuid> = sqlx::query_scalar("SELECT updated_by FROM institutions WHERE code = $1")
        .bind(&code)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert!(by.is_some(), "updated_by records the admin");
    reset(&ctx.pool).await;
}

#[tokio::test]
async fn invalid_names_kinds_and_duplicates_are_refused() {
    let _guard = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };

    for body in [
        json!({"kind": "college"}),
        json!({"name_ar": "ك", "kind": "college"}),
        json!({"name_ar": "   ", "kind": "college"}),
        json!({"name_ar": "ج".repeat(121), "kind": "college"}),
        json!({"name_ar": "كلية طويلة", "name_en": "a".repeat(121), "kind": "college"}),
        json!({"name_ar": 12, "kind": "college"}),
    ] {
        let r = ctx.create(body.clone()).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(r.error(), "invalid_name", "{body}");
    }
    for body in [
        json!({"name_ar": "كلية جديدة"}),
        json!({"name_ar": "كلية جديدة", "kind": "institute"}),
        json!({"name_ar": "كلية جديدة", "kind": "University"}),
    ] {
        let r = ctx.create(body.clone()).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(r.error(), "invalid_kind", "{body}");
    }
    // 120 Arabic characters are fine.
    let r = ctx.create(json!({"name_ar": "ج".repeat(120), "kind": "school"})).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);

    // Same Arabic name (after trim) as another.
    let r = ctx.create(json!({"name_ar": " جامعة الشرقية ", "kind": "university"})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.error(), "duplicate_institution");

    let other = ctx.add("كلية العلوم التطبيقية", "college", true).await;
    let r = ctx.update(&other, json!({"name_ar": "جامعة الشرقية"})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.error(), "duplicate_institution");

    let r = ctx.update(&other, json!({"name_ar": "x"})).await;
    assert_eq!(r.error(), "invalid_name");
    let r = ctx.update(&other, json!({"name_ar": null})).await;
    assert_eq!(r.error(), "invalid_name");
    let r = ctx.update(&other, json!({"kind": "academy"})).await;
    assert_eq!(r.error(), "invalid_kind");
    reset(&ctx.pool).await;
}

#[tokio::test]
async fn disable_enable_and_the_last_enabled_one_is_kept() {
    let _guard = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };

    // Only a_sharqiyah: it cannot be disabled or deleted.
    let r = ctx.update("a_sharqiyah", json!({"enabled": false})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.error(), "last_enabled_institution");

    let x = ctx.add("كلية عمان البحرية", "college", true).await;
    let r = ctx.update("a_sharqiyah", json!({"enabled": false})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["enabled"], false);

    // Now x is the last enabled one: neither disable nor delete.
    let r = ctx.update(&x, json!({"enabled": false})).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "last_enabled_institution");
    let r = ctx.delete(&x).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "last_enabled_institution");
    // Other edits of the last enabled one still work.
    let r = ctx.update(&x, json!({"enabled": true, "name_en": "Oman Maritime College"})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    // A disabled one is not offered publicly; enabling brings it back.
    assert_eq!(codes(&ctx.public_list("").await), std::slice::from_ref(&x));
    let r = ctx.update("a_sharqiyah", json!({"enabled": true})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(codes(&ctx.public_list("").await), ["a_sharqiyah".to_string(), x.clone()]);

    let r = ctx.update(&x, json!({"enabled": false})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    reset(&ctx.pool).await;
}

#[tokio::test]
async fn two_admins_cannot_disable_the_two_last_enabled_ones_at_once() {
    let _guard = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    for _ in 0..5 {
        let x = ctx.add(&format!("كلية {}", Uuid::new_v4().simple()), "college", true).await;
        let (a, b) = tokio::join!(
            ctx.update("a_sharqiyah", json!({"enabled": false})),
            ctx.update(&x, json!({"enabled": false})),
        );
        let ok = [a.status, b.status].iter().filter(|s| **s == StatusCode::OK).count();
        assert_eq!(ok, 1, "{} / {}", a.text, b.text);
        let enabled: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM institutions WHERE enabled")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
        assert_eq!(enabled, 1);
        reset(&ctx.pool).await;
    }
}

#[tokio::test]
async fn delete_only_when_no_user_stores_it() {
    let _guard = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    let used = ctx.add("جامعة نزوى", "university", true).await;
    let (_, student) = ctx.user("student").await;
    let r = send(&ctx.app, Method::PUT, "/api/profile", Some(step_with(&used)), &student).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_code"], used.as_str());

    assert_eq!(find(&ctx.admin_list().await, &used)["users_count"], 1);
    let r = ctx.delete(&used).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.error(), "institution_in_use");
    // Disabled and still in use: refused all the same.
    let r = ctx.update(&used, json!({"enabled": false})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(ctx.delete(&used).await.error(), "institution_in_use");

    let unused = ctx.add("مدرسة الاختبار الخاصة", "school", false).await;
    let r = ctx.delete(&unused).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert!(!codes(&ctx.admin_list().await).contains(&unused));
    let r = ctx.delete(&unused).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    reset(&ctx.pool).await;
}

#[tokio::test]
async fn public_list_shows_enabled_ones_in_order_and_the_included_one() {
    let _guard = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    let school = ctx.add("مدرسة الأمل", "school", true).await;
    let college_b = ctx.add("كلية ب", "college", true).await;
    let college_a = ctx.add("كلية أ", "college", true).await;
    let hidden = ctx.add("جامعة مخفية", "university", false).await;

    let list = ctx.public_list("").await;
    assert_eq!(codes(&list), ["a_sharqiyah".to_string(), college_a.clone(), college_b.clone(), school.clone()]);
    let keys: Vec<&String> = list[0].as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 5, "{keys:?}");
    for k in ["code", "name_ar", "name_en", "kind", "enabled"] {
        assert!(list[0].get(k).is_some(), "{k}");
    }

    let list = ctx.public_list(&format!("?include={hidden}")).await;
    assert_eq!(list.len(), 5);
    assert_eq!(find(&list, &hidden)["enabled"], false);
    assert_eq!(list[1]["code"], hidden.as_str(), "ordered with the universities");
    // Including an enabled or unknown code changes nothing.
    assert_eq!(ctx.public_list(&format!("?include={school}")).await.len(), 4);
    assert_eq!(ctx.public_list("?include=inst_ffffffff").await.len(), 4);
    reset(&ctx.pool).await;
}

#[tokio::test]
async fn profile_takes_an_offered_institution() {
    let _guard = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    let (_, student) = ctx.user("student").await;
    let put = |body: Value, auth: String| {
        let app = ctx.app.clone();
        async move { send(&app, Method::PUT, "/api/profile", Some(body), &auth).await }
    };

    // One enabled: absent → that one.
    let r = put(step(), student.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_code"], "a_sharqiyah");

    let x = ctx.add("الكلية التقنية العليا", "college", true).await;
    let disabled = ctx.add("جامعة موقوفة", "university", false).await;

    // Two enabled: absent or empty → required for a user with nothing stored;
    // a user with a stored code keeps it.
    let (_, fresh) = ctx.user("student").await;
    let r = put(step(), fresh.clone()).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json["code"], "university_required", "{}", r.text);
    let r = put(step_with(""), fresh.clone()).await;
    assert_eq!(r.json["code"], "university_required", "{}", r.text);
    let r = put(step(), student.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_code"], "a_sharqiyah");

    // A chosen enabled one is stored.
    let r = put(step_with(&x), student.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_code"], x.as_str());

    // A disabled one is refused for a user who does not store it; unknown too.
    let (_, newcomer) = ctx.user("student").await;
    let r = put(step_with(&disabled), newcomer.clone()).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json["code"], "invalid_university");
    let r = put(step_with("squ"), newcomer.clone()).await;
    assert_eq!(r.json["code"], "invalid_university");

    // x disabled later: its user keeps it; a new user cannot take it.
    let r = ctx.update(&x, json!({"enabled": false})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = put(step_with(&x), student.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_code"], x.as_str());
    let r = put(step_with(&x), newcomer.clone()).await;
    assert_eq!(r.json["code"], "invalid_university");

    // One enabled again: absent keeps x for its user (a save without the
    // field never replaces a stored code); a user with nothing stored gets
    // the only enabled one.
    let r = put(step(), student.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_code"], x.as_str());
    let r = put(step(), fresh.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_code"], "a_sharqiyah");
    reset(&ctx.pool).await;
}
