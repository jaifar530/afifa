// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-042: help videos («فيديوهات الشرح»). HTTP-level tests of the role
//! ladder, the catalogue admin, the import, the `public` rule and the watched
//! marks. Cases that need PostgreSQL run when `TEST_DATABASE_URL` is set.
//!
//! The catalogue is global in the shared test database, so every database
//! test holds `TABLE` and empties it first. Video IDs here are synthetic
//! 11-character strings, never a real video's.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;

use common::*;

static TABLE: Mutex<()> = Mutex::const_new(());

const ROLES: [&str; 5] = ["student", "teacher", "supervisor", "platform_staff", "admin"];

fn bearer(cfg: &maqraa::config::AppConfig, id: Uuid, role: &str) -> String {
    format!("Bearer {}", maqraa::auth::jwt::create_token(id, role, &cfg.jwt_secret).unwrap())
}

async fn send(app: &axum::Router, method: Method, uri: &str, body: Option<Value>, auth: &str) -> Reply {
    call(app, method, uri, body, &[("authorization", auth)]).await
}

/// Synthetic video ID number `n` (11 characters).
fn vid(n: u32) -> String {
    format!("TESTvid{n:04}")
}

fn video(code: &str, audience: &str, id: Option<String>, status: &str) -> Value {
    json!({
        "code": code,
        "audience": audience,
        "group_key": "start",
        "sort_order": 10,
        "title_ar": format!("فيديو {code}"),
        "title_en": format!("Video {code}"),
        "summary_ar": "ملخص",
        "keywords": "كلمة، word",
        "youtube_id": id,
        "orientation": if audience == "student" { "portrait" } else { "landscape" },
        "duration_seconds": 90,
        "status": status,
        "screens": [{"key": "home", "start": 0, "order": 10}, {"key": "users#invite", "start": 30, "order": 20}],
    })
}

/// One published video per audience but `public` (the admin adds that one
/// where a test needs it), plus a hidden one with an ID and one waiting for
/// its upload (no ID).
fn catalogue() -> Value {
    json!({"videos": [
        video("ST01", "student", Some(vid(1)), "published"),
        video("T01", "teacher", Some(vid(2)), "published"),
        video("S01", "supervisor", Some(vid(3)), "published"),
        video("P01", "staff", Some(vid(4)), "published"),
        video("P02", "staff", Some(vid(5)), "hidden"),
        video("ST02", "student", None, "published"),
    ]})
}

struct Ctx {
    pool: PgPool,
    app: axum::Router,
    tokens: Vec<(String, Uuid, String)>,
}

impl Ctx {
    fn token(&self, role: &str) -> &str {
        &self.tokens.iter().find(|(r, _, _)| r == role).unwrap().2
    }

    fn user_id(&self, role: &str) -> Uuid {
        self.tokens.iter().find(|(r, _, _)| r == role).unwrap().1
    }

    async fn import(&self, role: &str, body: Value) -> Reply {
        send(&self.app, Method::POST, "/api/admin/help-videos/import", Some(body), self.token(role)).await
    }

    async fn mine(&self, role: &str) -> Vec<Value> {
        let r = send(&self.app, Method::GET, "/api/help/videos", None, self.token(role)).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r.json.as_array().unwrap().clone()
    }

    async fn admin_list(&self) -> Vec<Value> {
        let r = send(&self.app, Method::GET, "/api/admin/help-videos", None, self.token("admin")).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r.json.as_array().unwrap().clone()
    }

    async fn id_of(&self, code: &str) -> Uuid {
        sqlx::query_scalar("SELECT id FROM help_videos WHERE code = $1").bind(code).fetch_one(&self.pool).await.unwrap()
    }

    async fn audit_rows(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE action = 'help_video_changed'")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

async fn setup() -> Option<Ctx> {
    let pool = test_pool().await?;
    sqlx::query("DELETE FROM help_videos").execute(&pool).await.unwrap();
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    let mut tokens = Vec::new();
    for role in ROLES {
        // Inserted directly: no name parts, no profile step done (the list
        // must work before the setup steps are finished).
        let (id, _) = insert_password_user(&pool, role, "long-enough-password").await;
        tokens.push((role.to_string(), id, bearer(&cfg, id, role)));
    }
    let ctx = Ctx { pool, app, tokens };
    let r = ctx.import("admin", catalogue()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    Some(ctx)
}

fn codes(list: &[Value]) -> Vec<String> {
    let mut c: Vec<String> = list.iter().map(|v| v["code"].as_str().unwrap().to_string()).collect();
    c.sort();
    c
}

#[tokio::test]
async fn routes_need_a_signed_in_user() {
    let app = app(state(unreachable_pool(), default_config()));
    for (method, uri) in [
        (Method::GET, "/api/help/videos"),
        (Method::PUT, "/api/help/videos/00000000-0000-0000-0000-000000000000/watched"),
        (Method::GET, "/api/admin/help-videos"),
        (Method::POST, "/api/admin/help-videos/import"),
    ] {
        let r = call(&app, method.clone(), uri, Some(json!({})), &[]).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{method} {uri}");
    }
}

#[tokio::test]
async fn each_role_receives_its_rank_and_below_only() {
    let _g = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    // The 5 × 5 matrix: add a public video so every audience is present.
    let r = ctx.import("admin", json!([video("PB01", "public", Some(vid(9)), "published")])).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let expected: [(&str, &[&str]); 5] = [
        ("student", &["PB01", "ST01"]),
        ("teacher", &["PB01", "ST01", "T01"]),
        ("supervisor", &["PB01", "S01", "ST01", "T01"]),
        ("platform_staff", &["P01", "PB01", "S01", "ST01", "T01"]),
        ("admin", &["P01", "PB01", "S01", "ST01", "T01"]),
    ];
    for (role, want) in expected {
        let list = ctx.mine(role).await;
        assert_eq!(codes(&list), want, "{role}");
        // Hidden rows and rows without an ID are never sent, to anyone.
        assert!(list.iter().all(|v| v["code"] != "P02" && v["code"] != "ST02"), "{role}");
        // No admin-only fields leak.
        assert!(list.iter().all(|v| v.get("staff_note").is_none() && v.get("status").is_none()), "{role}");
    }
    // A student never receives a teacher, supervisor or staff row.
    let student = ctx.mine("student").await;
    assert!(student.iter().all(|v| ["public", "student"].contains(&v["audience"].as_str().unwrap())));
    // Each row carries its screens, ordered, with start seconds.
    let st01 = student.iter().find(|v| v["code"] == "ST01").unwrap();
    assert_eq!(st01["screens"], json!([{"key": "home", "start": 0, "order": 10}, {"key": "users#invite", "start": 30, "order": 20}]));
    assert_eq!(st01["youtube_id"], vid(1));
    assert_eq!(st01["orientation"], "portrait");
    assert_eq!(st01["watched"], false);

    // The public list: only public published rows, without sign-in.
    let r = call(&ctx.app, Method::GET, "/api/help/videos/public", None, &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(codes(r.json.as_array().unwrap()), vec!["PB01"]);
    // Hidden, it leaves the public list too.
    let id = ctx.id_of("PB01").await;
    let mut body = video("PB01", "public", Some(vid(9)), "hidden");
    body["code"] = json!("PB01");
    let r = send(&ctx.app, Method::PUT, &format!("/api/admin/help-videos/{id}"), Some(body), ctx.token("admin")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = call(&ctx.app, Method::GET, "/api/help/videos/public", None, &[]).await;
    assert_eq!(r.json, json!([]));
}

#[tokio::test]
async fn watched_marks_are_her_own_and_only_on_rows_she_may_see() {
    let _g = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    let st01 = ctx.id_of("ST01").await;
    let t01 = ctx.id_of("T01").await;
    let p01 = ctx.id_of("P01").await;
    let hidden = ctx.id_of("P02").await;
    let waiting = ctx.id_of("ST02").await;
    let put = |role: &'static str, id: Uuid| {
        let ctx = &ctx;
        async move { send(&ctx.app, Method::PUT, &format!("/api/help/videos/{id}/watched"), None, ctx.token(role)).await.status }
    };
    assert_eq!(put("student", st01).await, StatusCode::NO_CONTENT);
    assert_eq!(put("student", st01).await, StatusCode::NO_CONTENT, "idempotent");
    // A direct request for a video above her rank answers as if it did not exist.
    assert_eq!(put("student", t01).await, StatusCode::NOT_FOUND);
    assert_eq!(put("student", p01).await, StatusCode::NOT_FOUND);
    assert_eq!(put("teacher", p01).await, StatusCode::NOT_FOUND);
    assert_eq!(put("supervisor", p01).await, StatusCode::NOT_FOUND);
    assert_eq!(put("admin", hidden).await, StatusCode::NOT_FOUND, "hidden");
    assert_eq!(put("admin", waiting).await, StatusCode::NOT_FOUND, "no video ID");
    assert_eq!(put("student", Uuid::new_v4()).await, StatusCode::NOT_FOUND);
    let r = send(&ctx.app, Method::DELETE, &format!("/api/help/videos/{t01}/watched"), None, ctx.token("student")).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(put("teacher", t01).await, StatusCode::NO_CONTENT);

    let watched = |list: &[Value], code: &str| list.iter().find(|v| v["code"] == code).unwrap()["watched"].clone();
    assert_eq!(watched(&ctx.mine("student").await, "ST01"), json!(true));
    // Hers only: the teacher has not watched ST01.
    assert_eq!(watched(&ctx.mine("teacher").await, "ST01"), json!(false));
    assert_eq!(watched(&ctx.mine("teacher").await, "T01"), json!(true));
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM help_video_views WHERE user_id = $1")
        .bind(ctx.user_id("student"))
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);

    // The admin list counts who watched.
    let list = ctx.admin_list().await;
    let st = list.iter().find(|v| v["code"] == "ST01").unwrap();
    assert_eq!(st["watched_count"], 1);

    // She can untick it.
    let r = send(&ctx.app, Method::DELETE, &format!("/api/help/videos/{st01}/watched"), None, ctx.token("student")).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(watched(&ctx.mine("student").await, "ST01"), json!(false));
}

#[tokio::test]
async fn admin_routes_refuse_students_amirat_and_supervisors() {
    let _g = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    let id = ctx.id_of("ST01").await;
    for role in ["student", "teacher", "supervisor"] {
        let t = ctx.token(role);
        let r = send(&ctx.app, Method::GET, "/api/admin/help-videos", None, t).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role} list");
        let r = send(&ctx.app, Method::POST, "/api/admin/help-videos", Some(video("T09", "teacher", None, "hidden")), t).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role} create");
        let r = send(&ctx.app, Method::PUT, &format!("/api/admin/help-videos/{id}"), Some(video("ST01", "student", None, "hidden")), t).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role} update");
        let r = send(&ctx.app, Method::DELETE, &format!("/api/admin/help-videos/{id}"), None, t).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role} delete");
        let r = ctx.import(role, catalogue()).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role} import");
    }
    for role in ["platform_staff", "admin"] {
        let r = send(&ctx.app, Method::GET, "/api/admin/help-videos", None, ctx.token(role)).await;
        assert_eq!(r.status, StatusCode::OK, "{role}");
        assert_eq!(r.json.as_array().unwrap().len(), 6, "{role}: hidden and waiting rows are listed for editors");
    }
}

#[tokio::test]
async fn platform_staff_edit_the_catalogue_with_audit_rows() {
    let _g = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    let staff = ctx.token("platform_staff");
    let before = ctx.audit_rows().await;

    // Create: published needs an ID; a link is reduced to the ID.
    let r = send(&ctx.app, Method::POST, "/api/admin/help-videos", Some(video("T09", "teacher", None, "published")), staff).await;
    assert_eq!((r.status, r.error()), (StatusCode::BAD_REQUEST, "published_requires_video_id"));
    let link = format!("https://youtu.be/{}?si=abc", vid(20));
    let r = send(&ctx.app, Method::POST, "/api/admin/help-videos", Some(video("T09", "teacher", Some(link), "published")), staff).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["youtube_id"], vid(20));
    assert!(r.json["updated_by_name"].is_string());
    let id: Uuid = r.json["id"].as_str().unwrap().parse().unwrap();
    // Duplicate code.
    let r = send(&ctx.app, Method::POST, "/api/admin/help-videos", Some(video("T09", "teacher", None, "hidden")), staff).await;
    assert_eq!((r.status, r.error()), (StatusCode::CONFLICT, "duplicate_code"));

    // Update: the screens are saved with the row (replaced as a whole).
    let mut body = video("T09", "teacher", Some(vid(20)), "published");
    body["screens"] = json!([{"key": "session#change-request", "start": 65, "order": 5}]);
    let r = send(&ctx.app, Method::PUT, &format!("/api/admin/help-videos/{id}"), Some(body), staff).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["screens"], json!([{"key": "session#change-request", "start": 65, "order": 5}]));
    // Bad screens.
    for (screens, err) in [
        (json!([{"key": "Not A Key"}]), "invalid_screen"),
        (json!([{"key": "home", "start": -1}]), "invalid_start"),
        (json!([{"key": "home", "start": 90}]), "invalid_start"),
        (json!([{"key": "home"}, {"key": "home"}]), "duplicate_screen"),
    ] {
        let mut body = video("T09", "teacher", Some(vid(20)), "published");
        body["screens"] = screens;
        let r = send(&ctx.app, Method::PUT, &format!("/api/admin/help-videos/{id}"), Some(body), staff).await;
        assert_eq!((r.status, r.error()), (StatusCode::BAD_REQUEST, err));
    }
    let r = send(&ctx.app, Method::PUT, &format!("/api/admin/help-videos/{}", Uuid::new_v4()), Some(video("T08", "teacher", None, "hidden")), staff).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // The teacher now receives it, with the new screen.
    let t = ctx.mine("teacher").await;
    let t09 = t.iter().find(|v| v["code"] == "T09").unwrap();
    assert_eq!(t09["screens"][0]["key"], "session#change-request");

    // Delete.
    let r = send(&ctx.app, Method::DELETE, &format!("/api/admin/help-videos/{id}"), None, staff).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert!(ctx.mine("teacher").await.iter().all(|v| v["code"] != "T09"));

    // One audit row per write (create, update, delete), by platform staff,
    // without the video ID itself.
    assert_eq!(ctx.audit_rows().await - before, 3);
    // The last three rows for T09 (a reused test database keeps older runs).
    let mut rows: Vec<(String, Value)> = sqlx::query_as(
        "SELECT actor_role, details FROM audit_log WHERE action = 'help_video_changed' AND target_label = 'T09' ORDER BY id DESC LIMIT 3",
    )
    .fetch_all(&ctx.pool)
    .await
    .unwrap();
    rows.reverse();
    let ops: Vec<&str> = rows.iter().map(|(_, d)| d["op"].as_str().unwrap()).collect();
    assert_eq!(ops, ["created", "updated", "deleted"]);
    assert!(rows.iter().all(|(role, _)| role == "platform_staff"));
    assert!(rows.iter().all(|(_, d)| !d.to_string().contains(&vid(20))));
}

#[tokio::test]
async fn only_the_super_admin_sets_or_changes_public_rows() {
    let _g = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    let staff = ctx.token("platform_staff");
    let admin = ctx.token("admin");
    let st01 = ctx.id_of("ST01").await;

    // Staff cannot create a public row, or make one public.
    let r = send(&ctx.app, Method::POST, "/api/admin/help-videos", Some(video("PB01", "public", None, "hidden")), staff).await;
    assert_eq!((r.status, r.error()), (StatusCode::FORBIDDEN, "public_requires_admin"));
    let r = send(&ctx.app, Method::PUT, &format!("/api/admin/help-videos/{st01}"), Some(video("ST01", "public", Some(vid(1)), "published")), staff).await;
    assert_eq!((r.status, r.error()), (StatusCode::FORBIDDEN, "public_requires_admin"));
    let r = ctx.import("platform_staff", json!([video("PB01", "public", None, "hidden")])).await;
    assert_eq!((r.status, r.error()), (StatusCode::FORBIDDEN, "public_requires_admin"));

    // The super admin can.
    let r = send(&ctx.app, Method::PUT, &format!("/api/admin/help-videos/{st01}"), Some(video("ST01", "public", Some(vid(1)), "published")), admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    // Then staff can neither change nor delete it, nor overwrite it by import.
    let r = send(&ctx.app, Method::PUT, &format!("/api/admin/help-videos/{st01}"), Some(video("ST01", "student", Some(vid(1)), "published")), staff).await;
    assert_eq!((r.status, r.error()), (StatusCode::FORBIDDEN, "public_requires_admin"));
    let r = send(&ctx.app, Method::DELETE, &format!("/api/admin/help-videos/{st01}"), None, staff).await;
    assert_eq!((r.status, r.error()), (StatusCode::FORBIDDEN, "public_requires_admin"));
    let r = ctx.import("platform_staff", catalogue()).await;
    assert_eq!((r.status, r.error(), r.json["code"].as_str()), (StatusCode::FORBIDDEN, "public_requires_admin", Some("ST01")));
    // Nothing was written by the refused import.
    let audience: String = sqlx::query_scalar("SELECT audience FROM help_videos WHERE code = 'ST01'").fetch_one(&ctx.pool).await.unwrap();
    assert_eq!(audience, "public");
    // The admin can put it back.
    let r = send(&ctx.app, Method::DELETE, &format!("/api/admin/help-videos/{st01}"), None, admin).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn import_is_idempotent_updates_by_code_and_refuses_bad_entries_whole() {
    let _g = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    let before = ctx.audit_rows().await;

    // The same file again changes nothing.
    let r = ctx.import("platform_staff", catalogue()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["created"], json!([]));
    assert_eq!(r.json["updated"], json!([]));
    assert_eq!(r.json["unchanged"].as_array().unwrap().len(), 6);
    assert_eq!(r.json["waiting_for_upload"], json!(["ST02"]));

    // The upload done: ST02 gets its ID and is published; a screen moves.
    let mut file = catalogue();
    file["videos"][5]["youtube_id"] = json!(format!("https://www.youtube.com/shorts/{}", vid(6)));
    file["videos"][0]["screens"] = json!([{"key": "choose-series", "start": 18, "order": 10}]);
    file["videos"].as_array_mut().unwrap().push(video("T02", "teacher", None, "hidden"));
    let r = ctx.import("platform_staff", file).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["created"], json!(["T02"]));
    assert_eq!(r.json["updated"], json!(["ST01", "ST02"]));
    assert_eq!(r.json["waiting_for_upload"], json!(["T02"]));
    let student = ctx.mine("student").await;
    assert_eq!(codes(&student), vec!["ST01", "ST02"]);
    let st01 = student.iter().find(|v| v["code"] == "ST01").unwrap();
    assert_eq!(st01["screens"], json!([{"key": "choose-series", "start": 18, "order": 10}]));
    // Rows without an ID are imported hidden, whatever the file says.
    let list = ctx.admin_list().await;
    let t02 = list.iter().find(|v| v["code"] == "T02").unwrap();
    assert_eq!((t02["status"].as_str(), t02["youtube_id"].is_null()), (Some("hidden"), true));

    // A bad entry refuses the whole file, naming it; nothing is written.
    for (patch, err) in [
        (json!({"screens": [{"key": "home", "start": 999}]}), "invalid_start"),
        (json!({"screens": [{"key": "Home Page"}]}), "invalid_screen"),
        (json!({"screens": [{"key": "home", "start": -3}]}), "invalid_start"),
        (json!({"audience": "admin"}), "invalid_audience"),
        (json!({"youtube_id": "https://vimeo.com/1"}), "invalid_video_id"),
    ] {
        let mut bad = video("T03", "teacher", None, "hidden");
        for (k, v) in patch.as_object().unwrap() {
            bad[k] = v.clone();
        }
        let r = ctx.import("admin", json!([video("T04", "teacher", None, "hidden"), bad])).await;
        assert_eq!((r.status, r.error()), (StatusCode::BAD_REQUEST, err), "{}", r.text);
        assert_eq!((r.json["index"].as_u64(), r.json["code"].as_str()), (Some(1), Some("T03")));
    }
    let r = ctx.import("admin", json!([video("T04", "teacher", None, "hidden"), video("T04", "teacher", None, "hidden")])).await;
    assert_eq!((r.status, r.error()), (StatusCode::BAD_REQUEST, "duplicate_code"));
    let r = ctx.import("admin", json!({"nothing": 1})).await;
    assert_eq!((r.status, r.error()), (StatusCode::BAD_REQUEST, "invalid_import"));
    let t04: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM help_videos WHERE code = 'T04'").fetch_one(&ctx.pool).await.unwrap();
    assert_eq!(t04, 0);

    // One audit row per accepted import, none for refused ones.
    assert_eq!(ctx.audit_rows().await - before, 2);
}
