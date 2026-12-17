// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-049 phase B1: one مقرر a year (contract 2 D17, D19; plan 4.2, 6.3, 7).
//!
//! While `courses.parallel` is off (the default) a second non-archived مقرر
//! in one academic year is refused `409 year_has_course` (with `course_id`,
//! `course_name`) on create, clone, the year copy, update when the year
//! changes, unarchive and the year merge; the row itself and archived rows
//! never count; two creates at once make one. Under "several" none of those
//! refusals. Turning the setting to "one" while a year holds two is refused
//! `409 several_courses_in_year` with the years, and accepted once one is
//! archived. A database that already holds two in a year with the setting
//! off keeps both editable and refuses a third.
//!
//! Every test gives its مقررات periods that never meet, so `course_overlap`
//! (kept as it is) does not answer first. Courses are global, so every test
//! holds one lock and starts by deleting every course and course series and
//! resetting the course settings. Needs `TEST_DATABASE_URL`; without it the
//! tests pass without checking.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[derive(Clone, Copy, Debug)]
struct U {
    id: Uuid,
    role: &'static str,
}

#[derive(Clone)]
struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    a: U,
    ps: U,
}

const SETTINGS: &str =
    "('courses.parallel', 'courses.teacher_course_limit', 'courses.series_approval')";

async fn clean(pool: &PgPool) {
    sqlx::query("DELETE FROM rooms WHERE course_id IS NOT NULL")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM courses")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(&format!("DELETE FROM app_settings WHERE key IN {SETTINGS}"))
        .execute(pool)
        .await
        .unwrap();
}

async fn user(pool: &PgPool, role: &'static str) -> U {
    let (id, _) = insert_password_user(pool, role, PW).await;
    U { id, role }
}

fn year_name() -> String {
    format!("af049-{}", &Uuid::new_v4().simple().to_string()[..10])
}

/// A period far in the future, `n` apart from the others: registration a
/// week, teaching from two weeks after opening for 60 days (81 days in all,
/// slots 120 days apart, so no two slots meet).
fn slot(n: i64) -> DateTime<Utc> {
    Utc::now() + Duration::days(30 + 120 * n)
}

fn body(year: Uuid, n: i64, name: &str) -> Value {
    let opens = slot(n);
    let starts = (opens + Duration::days(14)).date_naive();
    json!({
        "academic_year_id": year,
        "name_ar": name,
        "registration_opens_at": opens,
        "registration_closes_at": opens + Duration::days(7),
        "teaching_starts_on": starts,
        "teaching_ends_on": starts + Duration::days(60),
    })
}

fn code(r: &Reply) -> &str {
    r.json["code"]
        .as_str()
        .unwrap_or_else(|| r.json["error"].as_str().unwrap_or(""))
}

fn id_of(r: &Reply) -> Uuid {
    r.json["id"].as_str().unwrap().parse().unwrap()
}

/// `409 year_has_course` naming `course`.
fn assert_year_has(r: &Reply, course: Uuid, name: &str) {
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(r), "year_has_course", "{}", r.text);
    assert_eq!(r.json["course_id"], json!(course.to_string()), "{}", r.text);
    assert_eq!(r.json["course_name"], json!(name), "{}", r.text);
}

/// Sends every request at once and returns the replies in order.
async fn all_at_once<F, Fut>(n: usize, f: F) -> Vec<Reply>
where
    F: Fn(usize) -> Fut,
    Fut: std::future::Future<Output = Reply> + Send + 'static,
{
    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(n));
    let mut handles = Vec::with_capacity(n);
    for i in 0..n {
        let fut = f(i);
        let b = barrier.clone();
        handles.push(tokio::spawn(async move {
            b.wait().await;
            fut.await
        }));
    }
    let mut out = Vec::with_capacity(n);
    for h in handles {
        out.push(h.await.unwrap());
    }
    out
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let cfg = default_config();
        let app = app(state(pool.clone(), cfg.clone()));
        let a = user(&pool, "admin").await;
        let ps = user(&pool, "platform_staff").await;
        Some(Fx {
            pool,
            cfg,
            app,
            a,
            ps,
        })
    }

    fn token(&self, u: U) -> String {
        maqraa::auth::jwt::create_token(u.id, u.role, &self.cfg.jwt_secret).unwrap()
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, u: U) -> Reply {
        let bearer = format!("Bearer {}", self.token(u));
        call(
            &self.app,
            method,
            uri,
            body,
            &[("authorization", &bearer), ("x-real-ip", "10.49.2.1")],
        )
        .await
    }

    async fn get(&self, uri: &str, u: U) -> Reply {
        self.req(Method::GET, uri, None, u).await
    }

    async fn post(&self, uri: &str, body: Value, u: U) -> Reply {
        self.req(Method::POST, uri, Some(body), u).await
    }

    async fn put(&self, uri: &str, body: Value, u: U) -> Reply {
        self.req(Method::PUT, uri, Some(body), u).await
    }

    async fn year(&self) -> (Uuid, String) {
        let name = year_name();
        let r = self
            .post("/api/admin/academic-years", json!({ "name": name }), self.a)
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        (id_of(&r), name)
    }

    async fn create(&self, year: Uuid, n: i64, name: &str) -> Reply {
        self.post("/api/admin/courses", body(year, n, name), self.a)
            .await
    }

    async fn course(&self, year: Uuid, n: i64, name: &str) -> Uuid {
        let r = self.create(year, n, name).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        id_of(&r)
    }

    async fn archive(&self, course: Uuid) {
        let r = self
            .post(
                &format!("/api/admin/courses/{course}/archive"),
                json!({}),
                self.a,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }

    async fn set_setting(&self, key: &str, value: Value) {
        sqlx::query(
            "INSERT INTO app_settings (key, value, updated_at) VALUES ($1, $2, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        )
        .bind(key)
        .bind(value)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn parallel(&self) -> bool {
        let r = self.get("/api/admin/course-settings", self.a).await;
        r.json["parallel_courses"].as_bool().unwrap()
    }

    async fn in_year(&self, year: Uuid) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM courses WHERE academic_year_id = $1")
            .bind(year)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

/// Create: a second non-archived مقرر in the year is refused (and named);
/// another year is free; an archived one does not count; the refusal writes
/// nothing. `course_overlap` still answers for periods that meet.
#[tokio::test]
async fn t_one_course_on_create() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    assert!(!f.parallel().await);
    let (y, _) = f.year().await;
    let first = f.course(y, 0, "سورة الملك").await;
    let r = f.create(y, 1, "سورة مريم").await;
    println!("AF049-EXAMPLE year_has_course {}", r.text);
    assert_year_has(&r, first, "سورة الملك");
    assert_eq!(f.in_year(y).await, 1);
    // With a سورة and no name: refused the same way.
    let mut b = body(y, 1, "x");
    b.as_object_mut().unwrap().remove("name_ar");
    b["surah"] = json!(19);
    let r = f.post("/api/admin/courses", b, f.a).await;
    assert_year_has(&r, first, "سورة الملك");
    // مشرفة المنصة too.
    let r = f
        .post("/api/admin/courses", body(y, 1, "سورة مريم"), f.ps)
        .await;
    assert_year_has(&r, first, "سورة الملك");
    // Periods that meet: `course_overlap`, as before.
    let r = f.create(y, 0, "سورة مريم").await;
    assert_eq!(code(&r), "course_overlap", "{}", r.text);
    // Another year is free.
    let (y2, _) = f.year().await;
    f.course(y2, 2, "سورة مريم").await;
    // An archived one does not count.
    f.archive(first).await;
    f.course(y, 3, "سورة الكهف").await;
    assert_eq!(f.in_year(y).await, 2);
}

/// Two creates in one year at once: one مقرر.
#[tokio::test]
async fn t_two_creates_at_once_give_one() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (y, _) = f.year().await;
    let replies = all_at_once(4, |i| {
        let f = f.clone();
        async move { f.create(y, i as i64, &format!("مقرر {i}")).await }
    })
    .await;
    let made = replies
        .iter()
        .filter(|r| r.status == StatusCode::CREATED)
        .count();
    let refused = replies
        .iter()
        .filter(|r| r.status == StatusCode::CONFLICT && code(r) == "year_has_course")
        .count();
    assert_eq!(
        (made, refused),
        (1, 3),
        "{:?}",
        replies.iter().map(|r| &r.text).collect::<Vec<_>>()
    );
    assert_eq!(f.in_year(y).await, 1);
}

/// Clone: into a year that has its مقرر (also «نسخ داخل العام», the same
/// year) refused; into another year accepted.
#[tokio::test]
async fn t_one_course_on_clone() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (y1, _) = f.year().await;
    let (y2, _) = f.year().await;
    let src = f.course(y1, 0, "سورة الملك").await;
    let other = f.course(y2, 1, "سورة مريم").await;
    let uri = format!("/api/admin/courses/{src}/clone");
    let r = f.post(&uri, body(y2, 2, "سورة الكهف"), f.a).await;
    assert_year_has(&r, other, "سورة مريم");
    let mut same = body(y1, 3, "سورة الملك ٢");
    same["copy_series"] = json!(false);
    let r = f.post(&uri, same, f.a).await;
    assert_year_has(&r, src, "سورة الملك");
    assert_eq!(f.in_year(y1).await, 1);
    assert_eq!(f.in_year(y2).await, 1);
    let (y3, _) = f.year().await;
    let r = f.post(&uri, body(y3, 4, "سورة الكهف"), f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
}

/// Update: moving into a year that has its مقرر refused; an edit that keeps
/// the year never refused for this; a move into a free year accepted.
#[tokio::test]
async fn t_one_course_on_update_year_change() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (y1, y1_name) = f.year().await;
    let (y2, _) = f.year().await;
    let c1 = f.course(y1, 0, "سورة الملك").await;
    let c2 = f.course(y2, 1, "سورة مريم").await;
    let uri = format!("/api/admin/courses/{c2}");
    let r = f.put(&uri, json!({ "academic_year_id": y1 }), f.a).await;
    assert_year_has(&r, c1, "سورة الملك");
    // By the year's text (older clients) too.
    let r = f.put(&uri, json!({ "academic_year": y1_name }), f.a).await;
    assert_year_has(&r, c1, "سورة الملك");
    // Keeping the year: accepted (also naming it again).
    let r = f
        .put(
            &uri,
            json!({ "academic_year_id": y2, "description_ar": "سطر" }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f
        .put(&uri, json!({ "surah": 67, "name_ar": "" }), f.a)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Into a free year: accepted.
    let (y3, _) = f.year().await;
    let r = f.put(&uri, json!({ "academic_year_id": y3 }), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["academic_year_id"], json!(y3.to_string()));
}

/// Unarchive: refused while its year has another non-archived مقرر;
/// accepted once that one is archived.
#[tokio::test]
async fn t_one_course_on_unarchive() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (y, _) = f.year().await;
    let old = f.course(y, 0, "سورة الملك").await;
    f.archive(old).await;
    let now = f.course(y, 1, "سورة مريم").await;
    let uri = format!("/api/admin/courses/{old}/unarchive");
    let r = f.post(&uri, json!({}), f.a).await;
    assert_year_has(&r, now, "سورة مريم");
    f.archive(now).await;
    let r = f.post(&uri, json!({}), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["archived_at"], Value::Null);
}

/// The year copy: refused (nothing written) when the target year has its
/// مقرر, and when the source year holds two (written before this rule)
/// while the target is empty; accepted into an empty year.
#[tokio::test]
async fn t_one_course_on_year_copy() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (y1, _) = f.year().await;
    let (y2, _) = f.year().await;
    f.course(y1, 0, "سورة الملك").await;
    // Slot 5: away from slot 0 moved by 52 weeks (slot ~3).
    let there = f.course(y2, 5, "سورة مريم").await;
    let r = f
        .post(
            &format!("/api/admin/academic-years/{y1}/copy"),
            json!({ "academic_year_id": y2, "weeks": 52 }),
            f.a,
        )
        .await;
    assert_year_has(&r, there, "سورة مريم");
    assert_eq!(f.in_year(y2).await, 1);
    let (y3, _) = f.year().await;
    let r = f
        .post(
            &format!("/api/admin/academic-years/{y1}/copy"),
            json!({ "academic_year_id": y3, "weeks": 52 }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(f.in_year(y3).await, 1);

    // A year that holds two (made while the setting was on): its copy would
    // put two in the target year.
    f.set_setting("courses.parallel", json!(true)).await;
    let (y4, _) = f.year().await;
    let first = f.course(y4, 7, "سورة الكهف").await;
    f.course(y4, 8, "سورة طه").await;
    f.set_setting("courses.parallel", json!(false)).await;
    let (y5, _) = f.year().await;
    let r = f
        .post(
            &format!("/api/admin/academic-years/{y4}/copy"),
            json!({ "academic_year_id": y5, "weeks": 52 }),
            f.a,
        )
        .await;
    assert_eq!(code(&r), "year_has_course", "{}", r.text);
    assert_eq!(r.json["course_name"], json!("سورة الكهف"));
    assert_ne!(r.json["course_id"], json!(first.to_string()));
    assert_eq!(f.in_year(y5).await, 0);
}

/// The year merge: refused when the year kept would hold two non-archived
/// مقررات (nothing moved); a year with none, or only archived ones, merges.
#[tokio::test]
async fn t_one_course_on_merge() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (y1, _) = f.year().await;
    let (y2, _) = f.year().await;
    let c1 = f.course(y1, 0, "سورة الملك").await;
    let c2 = f.course(y2, 1, "سورة مريم").await;
    let r = f
        .post(
            &format!("/api/admin/academic-years/{y1}/merge"),
            json!({ "into_id": y2 }),
            f.a,
        )
        .await;
    assert_year_has(&r, c2, "سورة مريم");
    assert_eq!(f.in_year(y1).await, 1);
    // A year with no مقرر merges.
    let (y3, _) = f.year().await;
    let r = f
        .post(
            &format!("/api/admin/academic-years/{y3}/merge"),
            json!({ "into_id": y2 }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Only an archived one: merges.
    f.archive(c1).await;
    let r = f
        .post(
            &format!("/api/admin/academic-years/{y1}/merge"),
            json!({ "into_id": y2 }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["courses_moved"], json!(1));
    assert_eq!(f.in_year(y2).await, 2);
}

/// Under "several" (AF-046) none of the six refusals.
#[tokio::test]
async fn t_several_refuses_none() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    f.set_setting("courses.parallel", json!(true)).await;
    let (y1, _) = f.year().await;
    let (y2, _) = f.year().await;
    let a = f.course(y1, 0, "سورة الملك").await;
    let b = f.course(y1, 1, "سورة مريم").await;
    // Clone into the same year.
    let r = f
        .post(
            &format!("/api/admin/courses/{a}/clone"),
            body(y1, 2, "سورة الكهف"),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    // Update into a year that has one.
    let c = f.course(y2, 3, "سورة طه").await;
    let r = f
        .put(
            &format!("/api/admin/courses/{c}"),
            json!({ "academic_year_id": y1 }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Unarchive next to others.
    f.archive(b).await;
    let r = f
        .post(&format!("/api/admin/courses/{b}/unarchive"), json!({}), f.a)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Year copy into a year that has one, and merge.
    let (y3, _) = f.year().await;
    f.course(y3, 30, "سورة يس").await;
    let r = f
        .post(
            &format!("/api/admin/academic-years/{y1}/copy"),
            json!({ "academic_year_id": y3, "weeks": 52 }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let r = f
        .post(
            &format!("/api/admin/academic-years/{y3}/merge"),
            json!({ "into_id": y1 }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Create a second in the year.
    let r = f.create(y1, 40, "سورة ق").await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
}

/// Turning the setting to "one" while a year holds two non-archived مقررات:
/// `409 several_courses_in_year` with the years and names, nothing written
/// (the setting, its audit row); accepted once one is archived. Turning it
/// on is unchanged; مشرفة المنصة still cannot change it.
#[tokio::test]
async fn t_setting_to_one_refused_while_a_year_holds_two() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let r = f
        .put(
            "/api/admin/course-settings",
            json!({ "parallel_courses": true }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["parallel_courses"], json!(true));
    let (y, y_name) = f.year().await;
    let (y2, _) = f.year().await;
    f.course(y, 0, "سورة مريم").await;
    let hajj = f.course(y, 1, "سورة الحج").await;
    let archived = f.course(y, 2, "سورة طه").await;
    f.archive(archived).await;
    f.course(y2, 3, "سورة الملك").await;
    let audits = |pool: PgPool| async move {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM audit_log WHERE action = 'setting_changed' \
             AND target_label = 'courses.parallel'",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let before = audits(f.pool.clone()).await;
    let r = f
        .put(
            "/api/admin/course-settings",
            json!({ "parallel_courses": false, "teacher_course_limit": 3 }),
            f.a,
        )
        .await;
    println!("AF049-EXAMPLE several_courses_in_year {}", r.text);
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "several_courses_in_year");
    assert_eq!(
        r.json["years"],
        json!([{ "id": y.to_string(), "name": y_name, "courses": ["سورة مريم", "سورة الحج"] }])
    );
    assert!(f.parallel().await);
    assert_eq!(audits(f.pool.clone()).await, before);
    // Nothing of the body was written (the limit neither).
    let r = f.get("/api/admin/course-settings", f.a).await;
    assert_eq!(r.json["teacher_course_limit"], json!(1), "{}", r.text);
    // مشرفة المنصة cannot change it at all (as before).
    let r = f
        .put(
            "/api/admin/course-settings",
            json!({ "parallel_courses": false }),
            f.ps,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    // Archive one: accepted.
    f.archive(hajj).await;
    let r = f
        .put(
            "/api/admin/course-settings",
            json!({ "parallel_courses": false }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["parallel_courses"], json!(false));
    assert_eq!(audits(f.pool.clone()).await, before + 1);
    // And now "one" acts.
    let r = f.create(y, 4, "سورة يس").await;
    assert_eq!(code(&r), "year_has_course", "{}", r.text);
}

/// A database that already holds two in a year with the setting off (made
/// before this build): an edit of either that keeps its year is accepted,
/// and a third is refused (naming the first in the open order).
#[tokio::test]
async fn t_two_already_in_a_year_stay_editable() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    f.set_setting("courses.parallel", json!(true)).await;
    let (y, _) = f.year().await;
    let a = f.course(y, 0, "سورة مريم").await;
    let b = f.course(y, 1, "سورة الحج").await;
    // Off, as a database before this build could be.
    f.set_setting("courses.parallel", json!(false)).await;
    for (c, desc) in [(a, "سطر أ"), (b, "سطر ب")] {
        let r = f
            .put(
                &format!("/api/admin/courses/{c}"),
                json!({ "description_ar": desc, "academic_year_id": y, "default_capacity": 20 }),
                f.a,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }
    let r = f
        .put(
            &format!("/api/admin/courses/{b}"),
            json!({ "surah": 22, "name_ar": "" }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name_ar"], json!("سورة الحج"));
    let r = f.create(y, 2, "سورة طه").await;
    assert_year_has(&r, a, "سورة مريم");
    assert_eq!(f.in_year(y).await, 2);
}
