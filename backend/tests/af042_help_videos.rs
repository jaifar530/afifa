// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-042: help videos («فيديوهات الشرح»). HTTP-level tests of the role
//! ladder, the catalogue admin, the import, the `public` rule and the watched
//! marks. Cases that need PostgreSQL run when `TEST_DATABASE_URL` is set.
//!
//! The catalogue is global in the shared test database, so every database
//! test holds `TABLE` and empties it first. File keys here are synthetic,
//! with small text files of their own in a temporary videos directory.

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

/// Synthetic file key number `n`.
fn vid(n: u32) -> String {
    format!("T/test-video-{n:02}")
}

/// The bytes of every test video file (text, so `Reply::text` holds them).
fn video_bytes(n: u32) -> String {
    format!("{n:02}:").repeat(1024)
}

/// The keys whose `.mp4` is on the server (and the ones with a `.vtt` too).
const WITH_FILE: [u32; 7] = [1, 2, 3, 4, 5, 6, 9];
const WITH_CAPTIONS: [u32; 2] = [1, 9];
/// A key named in the catalogue whose file was never published.
const NO_FILE: u32 = 30;

fn videos_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("af042-videos-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(dir.join("T")).unwrap();
    for n in WITH_FILE.into_iter().chain([20]) {
        std::fs::write(dir.join(format!("{}.mp4", vid(n))), video_bytes(n)).unwrap();
    }
    for n in WITH_CAPTIONS {
        std::fs::write(dir.join(format!("{}.vtt", vid(n))), "WEBVTT\n\n1\n00:00:01.000 --> 00:00:02.000\nنص\n").unwrap();
    }
    dir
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
        "file_key": id,
        "orientation": if audience == "student" { "portrait" } else { "landscape" },
        "duration_seconds": 90,
        "status": status,
        "screens": [{"key": "home", "start": 0, "order": 10}, {"key": "users#invite", "start": 30, "order": 20}],
    })
}

/// One published video per audience but `public` (the admin adds that one
/// where a test needs it), plus a hidden one with a file and one without a
/// file key.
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
    cfg: maqraa::config::AppConfig,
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
    let mut cfg = default_config();
    cfg.help_videos_dir = videos_dir().to_string_lossy().into_owned();
    let app = app(state(pool.clone(), cfg.clone()));
    let mut tokens = Vec::new();
    for role in ROLES {
        // Inserted directly: no name parts, no profile step done (the list
        // must work before the setup steps are finished).
        let (id, _) = insert_password_user(&pool, role, "long-enough-password").await;
        tokens.push((role.to_string(), id, bearer(&cfg, id, role)));
    }
    let ctx = Ctx { pool, app, cfg, tokens };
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
        (Method::GET, "/api/admin/help-videos/watchers"),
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
        // Hidden rows and rows without a file key are never sent, to anyone.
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
    // Where the file lies is not sent.
    assert!(st01.get("file_key").is_none() && st01.get("provider").is_none());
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
    assert_eq!(put("admin", waiting).await, StatusCode::NOT_FOUND, "no file key");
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
        assert_eq!(r.json.as_array().unwrap().len(), 6, "{role}: hidden rows and rows without a file are listed for editors");
    }
}

#[tokio::test]
async fn platform_staff_edit_the_catalogue_with_audit_rows() {
    let _g = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    let staff = ctx.token("platform_staff");
    let before = ctx.audit_rows().await;

    // Create: published needs a file key; a trailing `.mp4` is dropped; a
    // key that would leave the videos directory is refused.
    let r = send(&ctx.app, Method::POST, "/api/admin/help-videos", Some(video("T09", "teacher", None, "published")), staff).await;
    assert_eq!((r.status, r.error()), (StatusCode::BAD_REQUEST, "published_requires_file"));
    for bad in ["../../etc/passwd", "T/../x", "T/a/b", "t/x"] {
        let r = send(&ctx.app, Method::POST, "/api/admin/help-videos", Some(video("T09", "teacher", Some(bad.into()), "published")), staff).await;
        assert_eq!((r.status, r.error()), (StatusCode::BAD_REQUEST, "invalid_file_key"), "{bad}");
    }
    let r = send(&ctx.app, Method::POST, "/api/admin/help-videos", Some(video("T09", "teacher", Some(format!("{}.mp4", vid(20))), "published")), staff).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!((r.json["file_key"].as_str(), r.json["provider"].as_str()), (Some(vid(20).as_str()), Some("self")));
    assert_eq!((r.json["file_present"].as_bool(), r.json["captions_present"].as_bool()), (Some(true), Some(false)));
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
    assert_eq!(r.json["without_file"], json!(["ST02"]));
    assert_eq!(r.json["file_missing"], json!([]));

    // The file published: ST02 gets its key and is published; a screen moves.
    let mut file = catalogue();
    file["videos"][5]["file_key"] = json!(vid(6));
    file["videos"][0]["screens"] = json!([{"key": "choose-series", "start": 18, "order": 10}]);
    file["videos"].as_array_mut().unwrap().push(video("T02", "teacher", None, "hidden"));
    let r = ctx.import("platform_staff", file).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["created"], json!(["T02"]));
    assert_eq!(r.json["updated"], json!(["ST01", "ST02"]));
    assert_eq!(r.json["without_file"], json!(["T02"]));
    let student = ctx.mine("student").await;
    assert_eq!(codes(&student), vec!["ST01", "ST02"]);
    let st01 = student.iter().find(|v| v["code"] == "ST01").unwrap();
    assert_eq!(st01["screens"], json!([{"key": "choose-series", "start": 18, "order": 10}]));
    // Rows without a file key are imported hidden, whatever the file says.
    let list = ctx.admin_list().await;
    let t02 = list.iter().find(|v| v["code"] == "T02").unwrap();
    assert_eq!((t02["status"].as_str(), t02["file_key"].is_null(), t02["file_present"].as_bool()), (Some("hidden"), true, Some(false)));
    // A key whose file is not on the server is imported, and reported.
    let r = ctx.import("platform_staff", json!([video("T05", "teacher", Some(vid(NO_FILE)), "published")])).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!((r.json["created"].clone(), r.json["file_missing"].clone()), (json!(["T05"]), json!(["T05"])));

    // A bad entry refuses the whole file, naming it; nothing is written.
    for (patch, err) in [
        (json!({"screens": [{"key": "home", "start": 999}]}), "invalid_start"),
        (json!({"screens": [{"key": "Home Page"}]}), "invalid_screen"),
        (json!({"screens": [{"key": "home", "start": -3}]}), "invalid_start"),
        (json!({"audience": "admin"}), "invalid_audience"),
        (json!({"file_key": "../etc/passwd"}), "invalid_file_key"),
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
    assert_eq!(ctx.audit_rows().await - before, 3);
}

impl Ctx {
    async fn links(&self, role: &str, id: Uuid) -> Reply {
        send(&self.app, Method::GET, &format!("/api/help/videos/{id}/media"), None, self.token(role)).await
    }

    async fn get(&self, uri: &str, headers: &[(&str, &str)]) -> Reply {
        call(&self.app, Method::GET, uri, None, headers).await
    }

    /// A link signed with the server's secret, for any values.
    fn forged(&self, video: Uuid, kind: maqraa::help_videos::media::Kind, user: Option<Uuid>, expires: i64) -> String {
        maqraa::help_videos::media::link(&self.cfg.jwt_secret, video, kind, user, expires)
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[tokio::test]
async fn a_published_video_whose_file_is_missing_is_hidden_from_users() {
    let _g = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    let r = ctx.import("admin", json!([video("S02", "supervisor", Some(vid(NO_FILE)), "published")])).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["file_missing"], json!(["S02"]));
    assert!(ctx.mine("supervisor").await.iter().all(|v| v["code"] != "S02"));
    assert!(ctx.mine("admin").await.iter().all(|v| v["code"] != "S02"));
    let id = ctx.id_of("S02").await;
    assert_eq!(ctx.links("supervisor", id).await.status, StatusCode::NOT_FOUND);
    // The admin list says so: published, file missing.
    let list = ctx.admin_list().await;
    let s02 = list.iter().find(|v| v["code"] == "S02").unwrap();
    assert_eq!((s02["status"].as_str(), s02["file_present"].as_bool()), (Some("published"), Some(false)));
    let st01 = list.iter().find(|v| v["code"] == "ST01").unwrap();
    assert_eq!((st01["file_present"].as_bool(), st01["captions_present"].as_bool()), (Some(true), Some(true)));
    let t01 = list.iter().find(|v| v["code"] == "T01").unwrap();
    assert_eq!((t01["file_present"].as_bool(), t01["captions_present"].as_bool()), (Some(true), Some(false)));
}

#[tokio::test]
async fn media_links_stream_her_videos_with_ranges_and_nothing_above_her_rank() {
    let _g = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    let st01 = ctx.id_of("ST01").await;
    let t01 = ctx.id_of("T01").await;
    let p01 = ctx.id_of("P01").await;

    // Links for her own video: the video and its subtitles.
    let r = ctx.links("student", st01).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let video_link = r.json["video"].as_str().unwrap().to_string();
    let captions = r.json["captions"].as_str().unwrap().to_string();
    assert!(video_link.starts_with(&format!("/api/help/media/{st01}/video?u={}&e=", ctx.user_id("student"))), "{video_link}");
    assert!(r.json["expires_at"].is_string());
    // Signed-out: 401; the public route does not give her non-public video.
    let r = call(&ctx.app, Method::GET, &format!("/api/help/videos/{st01}/media"), None, &[]).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let r = call(&ctx.app, Method::GET, &format!("/api/help/videos/public/{st01}/media"), None, &[]).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // The whole file, without any session header.
    let r = ctx.get(&video_link, &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.text, video_bytes(1));
    assert_eq!(r.headers["content-type"], "video/mp4");
    assert_eq!(r.headers["accept-ranges"], "bytes");
    assert!(r.headers["cache-control"].to_str().unwrap().starts_with("private"));
    // A range (how a phone seeks): 206 with Content-Range.
    let r = ctx.get(&video_link, &[("range", "bytes=100-199")]).await;
    assert_eq!(r.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(r.headers["content-range"], format!("bytes 100-199/{}", video_bytes(1).len()));
    assert_eq!(r.text, video_bytes(1)[100..200]);
    let r = ctx.get(&video_link, &[("range", "bytes=3000-")]).await;
    assert_eq!(r.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(r.text, video_bytes(1)[3000..]);
    // The subtitles, as WebVTT.
    let r = ctx.get(&captions, &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.headers["content-type"].to_str().unwrap().starts_with("text/vtt"));
    assert!(r.text.starts_with("WEBVTT"));
    // No .vtt on the server: no captions link.
    let r = ctx.links("teacher", t01).await;
    assert_eq!((r.status, r.json["captions"].is_null()), (StatusCode::OK, true));

    // A direct request for a video above her rank: no links, and a link
    // forged for her with the right secret is still refused by the role check.
    for (role, id) in [("student", t01), ("student", p01), ("teacher", p01), ("supervisor", p01)] {
        assert_eq!(ctx.links(role, id).await.status, StatusCode::NOT_FOUND, "{role}");
        let forged = ctx.forged(id, maqraa::help_videos::media::Kind::Video, Some(ctx.user_id(role)), now() + 600);
        assert_eq!(ctx.get(&forged, &[]).await.status, StatusCode::NOT_FOUND, "{role} forged");
    }
    // Staff and the admin get every one.
    for role in ["platform_staff", "admin"] {
        for id in [st01, t01, p01] {
            assert_eq!(ctx.links(role, id).await.status, StatusCode::OK, "{role}");
        }
    }

    // Checked again on every request: hidden after the link was made, or her
    // role lowered, the link stops working.
    let r = ctx.links("teacher", t01).await;
    let teacher_link = r.json["video"].as_str().unwrap().to_string();
    assert_eq!(ctx.get(&teacher_link, &[("range", "bytes=0-9")]).await.status, StatusCode::PARTIAL_CONTENT);
    sqlx::query("UPDATE users SET role = 'student' WHERE id = $1").bind(ctx.user_id("teacher")).execute(&ctx.pool).await.unwrap();
    assert_eq!(ctx.get(&teacher_link, &[]).await.status, StatusCode::NOT_FOUND);
    sqlx::query("UPDATE users SET role = 'teacher' WHERE id = $1").bind(ctx.user_id("teacher")).execute(&ctx.pool).await.unwrap();
    assert_eq!(ctx.get(&teacher_link, &[]).await.status, StatusCode::OK);
    sqlx::query("UPDATE help_videos SET status = 'hidden' WHERE id = $1").bind(t01).execute(&ctx.pool).await.unwrap();
    assert_eq!(ctx.get(&teacher_link, &[]).await.status, StatusCode::NOT_FOUND);

    // The editors' preview: hidden rows too, for staff and the admin only.
    for role in ["student", "teacher", "supervisor"] {
        let r = send(&ctx.app, Method::GET, &format!("/api/admin/help-videos/{t01}/media"), None, ctx.token(role)).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role}");
    }
    let r = send(&ctx.app, Method::GET, &format!("/api/admin/help-videos/{t01}/media"), None, ctx.token("platform_staff")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let preview = r.json["video"].as_str().unwrap().to_string();
    assert_eq!(ctx.get(&preview, &[]).await.text, video_bytes(2));
    // Users still do not get the hidden row, not even by asking.
    assert_eq!(ctx.links("teacher", t01).await.status, StatusCode::NOT_FOUND);
    let p02 = ctx.id_of("P02").await;
    let r = send(&ctx.app, Method::GET, &format!("/api/admin/help-videos/{p02}/media"), None, ctx.token("admin")).await;
    assert_eq!(r.status, StatusCode::OK, "hidden P02 has a file");
    let waiting = ctx.id_of("ST02").await;
    let r = send(&ctx.app, Method::GET, &format!("/api/admin/help-videos/{waiting}/media"), None, ctx.token("admin")).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "no file key");

    // A public video: links without sign-in, naming no user.
    let r = ctx.import("admin", json!([video("PB01", "public", Some(vid(9)), "published")])).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let pb01 = ctx.id_of("PB01").await;
    let r = call(&ctx.app, Method::GET, &format!("/api/help/videos/public/{pb01}/media"), None, &[]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let public = r.json["video"].as_str().unwrap().to_string();
    assert!(!public.contains("u="), "{public}");
    let r = ctx.get(&public, &[]).await;
    assert_eq!((r.status, r.text.clone()), (StatusCode::OK, video_bytes(9)));
}

#[tokio::test]
async fn media_links_refuse_missing_wrong_expired_or_borrowed_signatures() {
    let _g = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    use maqraa::help_videos::media::Kind;
    let st01 = ctx.id_of("ST01").await;
    let s01 = ctx.id_of("S01").await;
    let student = ctx.user_id("student");
    let r = ctx.links("student", st01).await;
    let good = r.json["video"].as_str().unwrap().to_string();
    assert_eq!(ctx.get(&good, &[]).await.status, StatusCode::OK);
    let (path, query) = good.split_once('?').unwrap();
    let sig = query.rsplit_once("s=").unwrap().1.to_string();
    let exp: i64 = query.split('&').find_map(|kv| kv.strip_prefix("e=")).unwrap().parse().unwrap();

    let refused = [
        // No signature, no expiry, nothing.
        path.to_string(),
        format!("{path}?u={student}&e={exp}"),
        format!("{path}?u={student}&s={sig}"),
        // Tampered signature, expiry or user.
        format!("{path}?u={student}&e={exp}&s={}", {
            let mut t = sig.clone();
            let last = t.pop().unwrap();
            t.push(if last == 'A' { 'B' } else { 'A' });
            t
        }),
        format!("{path}?u={student}&e={}&s={sig}", exp + 60),
        format!("{path}?u={}&e={exp}&s={sig}", ctx.user_id("supervisor")),
        format!("{path}?e={exp}&s={sig}"),
        // Her signature on another video, or on the other kind of file.
        format!("/api/help/media/{s01}/video?u={student}&e={exp}&s={sig}"),
        format!("/api/help/media/{st01}/captions?u={student}&e={exp}&s={sig}"),
        // Expired, or set too far ahead.
        ctx.forged(st01, Kind::Video, Some(student), now() - 1),
        ctx.forged(st01, Kind::Video, Some(student), now() + 30 * 24 * 3600),
        // Signed with another secret.
        maqraa::help_videos::media::link("another-secret-another-secret-another", st01, Kind::Video, Some(student), now() + 600),
        // Her session token in place of the signature.
        format!("{path}?u={student}&e={exp}&s={}", ctx.token("student").trim_start_matches("Bearer ")),
    ];
    for uri in refused {
        let r = ctx.get(&uri, &[]).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{uri}");
        assert!(r.text.is_empty() || !r.text.contains("01:01:"), "{uri}: no bytes of the file");
    }
    // Unknown kind or video: 404.
    assert_eq!(ctx.get(&format!("/api/help/media/{st01}/poster?u={student}&e={exp}&s={sig}"), &[]).await.status, StatusCode::NOT_FOUND);
    // And the media signature is not a session.
    let r = send(&ctx.app, Method::GET, "/api/help/videos", None, &format!("Bearer {sig}")).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

// AF-066: «من شاهدت ماذا».

impl Ctx {
    async fn watchers(&self, role: &str) -> Reply {
        send(&self.app, Method::GET, "/api/admin/help-videos/watchers", None, self.token(role)).await
    }

    /// A mark written straight to the table (the API refuses rows she may not see).
    async fn raw_mark(&self, role: &str, code: &str) {
        sqlx::query("INSERT INTO help_video_views (user_id, video_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(self.user_id(role))
            .bind(self.id_of(code).await)
            .execute(&self.pool)
            .await
            .unwrap();
    }
}

/// The person of `id` in the answer, if listed.
fn person(answer: &Value, id: Uuid) -> Option<Value> {
    answer["people"].as_array().unwrap().iter().find(|p| p["id"] == id.to_string()).cloned()
}

/// The codes she watched, by the answer's own video list, in its order.
fn watched_codes(answer: &Value, p: &Value) -> Vec<String> {
    let videos = answer["videos"].as_array().unwrap();
    p["watched"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            let v = videos.iter().find(|v| v["id"] == m["video_id"]).expect("a mark names a listed video");
            assert!(m["watched_at"].as_str().is_some_and(|t| t.len() >= 20), "{m}");
            v["code"].as_str().unwrap().to_string()
        })
        .collect()
}

#[tokio::test]
async fn watchers_refuse_students_amirat_and_supervisors() {
    let _g = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    for role in ["student", "teacher", "supervisor"] {
        assert_eq!(ctx.watchers(role).await.status, StatusCode::FORBIDDEN, "{role}");
    }
    for role in ["platform_staff", "admin"] {
        let r = ctx.watchers(role).await;
        assert_eq!(r.status, StatusCode::OK, "{role}: {}", r.text);
        assert!(r.json["videos"].is_array() && r.json["people"].is_array(), "{role}");
    }
}

#[tokio::test]
async fn watchers_count_only_published_videos_she_may_see_and_never_a_student() {
    let _g = TABLE.lock().await;
    let Some(ctx) = setup().await else { return };
    // A published row whose file is not on the server: not on the page, not counted.
    let r = ctx.import("admin", json!([video("S02", "supervisor", Some(vid(NO_FILE)), "published")])).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let put = |role: &'static str, code: &'static str| {
        let ctx = &ctx;
        async move {
            let id = ctx.id_of(code).await;
            let r = send(&ctx.app, Method::PUT, &format!("/api/help/videos/{id}/watched"), None, ctx.token(role)).await;
            assert_eq!(r.status, StatusCode::NO_CONTENT, "{role} {code}");
        }
    };
    // The student watched her video: never returned.
    put("student", "ST01").await;
    // The أميرة: her own and a student video count; a staff video (above her
    // rank), a hidden one and one whose file is missing do not, even when
    // the mark is in the table (written before a change of role or status).
    put("teacher", "T01").await;
    put("teacher", "ST01").await;
    ctx.raw_mark("teacher", "P01").await;
    ctx.raw_mark("teacher", "P02").await;
    ctx.raw_mark("teacher", "S02").await;
    // Staff: a staff video counts, the hidden one does not.
    put("platform_staff", "P01").await;
    ctx.raw_mark("platform_staff", "P02").await;
    // The supervisor and the admin watched nothing.

    let r = ctx.watchers("platform_staff").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let a = &r.json;

    // Videos: published with a file on the server, every rank; no file key sent.
    assert_eq!(codes(a["videos"].as_array().unwrap()), vec!["P01", "S01", "ST01", "T01"]);
    for v in a["videos"].as_array().unwrap() {
        assert!(v.get("file_key").is_none() && v.get("status").is_none(), "{v}");
    }
    let rank_of = |code: &str| a["videos"].as_array().unwrap().iter().find(|v| v["code"] == code).unwrap()["rank"].clone();
    assert_eq!((rank_of("ST01"), rank_of("T01"), rank_of("S01"), rank_of("P01")), (json!(1), json!(2), json!(3), json!(4)));

    // No student is listed, by id or by role, and no mark is hers.
    assert!(person(a, ctx.user_id("student")).is_none());
    assert!(a["people"].as_array().unwrap().iter().all(|p| p["role"] != "student"));
    let st01 = ctx.id_of("ST01").await.to_string();
    let teacher = person(a, ctx.user_id("teacher")).expect("teacher listed");
    assert_eq!((teacher["role"].as_str(), teacher["rank"].as_i64()), (Some("teacher"), Some(2)));
    let mut t = watched_codes(a, &teacher);
    t.sort();
    assert_eq!(t, vec!["ST01", "T01"]);
    let staff = person(a, ctx.user_id("platform_staff")).expect("staff listed");
    assert_eq!((staff["rank"].as_i64(), watched_codes(a, &staff)), (Some(4), vec!["P01".to_string()]));
    // Watched nothing: listed all the same.
    for role in ["supervisor", "admin"] {
        let p = person(a, ctx.user_id(role)).unwrap_or_else(|| panic!("{role} listed"));
        assert_eq!(p["watched"], json!([]), "{role}");
        assert_eq!(p["role"], role);
    }
    // The ST01 marks in the answer are the teacher's only (the student's is not sent).
    let st01_marks: usize = a["people"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["watched"].as_array().unwrap().iter().filter(|m| m["video_id"] == st01).count())
        .sum();
    assert_eq!(st01_marks, 1);

    // No e-mail address anywhere in the answer.
    assert!(!r.text.contains("\"email\""));
    let emails: Vec<String> = sqlx::query_scalar("SELECT email FROM users WHERE id = ANY($1)")
        .bind(ROLES.iter().map(|role| ctx.user_id(role)).collect::<Vec<_>>())
        .fetch_all(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(emails.len(), ROLES.len());
    for e in emails {
        assert!(!r.text.contains(&e), "an e-mail address is in the answer");
    }
    assert!(!r.text.contains('@'), "no e-mail address");
}
