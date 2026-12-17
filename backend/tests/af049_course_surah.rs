// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-049 phase B1: the سورة of a مقرر (contract 2-4; plan 4.1 D1-D8, D15,
//! 6.2, 6.3, 7).
//!
//! - migration 100 on a database of its own migrated up to 099, run twice;
//! - create with a سورة and no name (the derived names, for all 114), with a
//!   name only (as before), with neither (`surah_required`), out of range
//!   (`invalid_surah`), with both (the given name stays);
//! - update sets, changes and clears the سورة; a derived name follows, a
//!   custom one stays; default-named series are renamed, hand-named are not;
//!   one `course_surah_changed` audit row;
//! - clone keeps the source's سورة unless given; the year copy keeps each;
//! - `surah` and `ayahs_total` on the course answers, the open list, the
//!   current course and the series choice; `course_surah` on the room and
//!   حلقة answers (null for a free room).
//!
//! Courses are global, so every test holds one lock and starts by deleting
//! every course and course series and resetting the course settings (as the
//! AF-046 suites do). Needs `TEST_DATABASE_URL`; without it the tests pass
//! without checking.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::postgres::PgPoolOptions;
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
    t1: U,
    st: U,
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

/// A unique year name per call (the shared database keeps its years).
fn year_name() -> String {
    format!("af049-{}", &Uuid::new_v4().simple().to_string()[..10])
}

/// A course body in `year`: registration opens `opens`, closes a week later,
/// teaching from two weeks after opening for 60 days.
fn body(year: Uuid, opens: DateTime<Utc>) -> Value {
    let starts = (opens + Duration::days(14)).date_naive();
    json!({
        "academic_year_id": year,
        "registration_opens_at": opens,
        "registration_closes_at": opens + Duration::days(7),
        "teaching_starts_on": starts,
        "teaching_ends_on": starts + Duration::days(60),
    })
}

/// `body` with extra keys.
fn with(mut b: Value, extra: Value) -> Value {
    for (k, v) in extra.as_object().unwrap() {
        b[k] = v.clone();
    }
    b
}

/// A period far in the future, `slot` apart from the others (no two slots
/// meet).
fn slot(n: i64) -> DateTime<Utc> {
    Utc::now() + Duration::days(30 + 120 * n)
}

fn code(r: &Reply) -> &str {
    r.json["code"]
        .as_str()
        .unwrap_or_else(|| r.json["error"].as_str().unwrap_or(""))
}

fn id_of(r: &Reply) -> Uuid {
    r.json["id"].as_str().unwrap().parse().unwrap()
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let mut cfg = default_config();
        cfg.notifications_enabled = true;
        let app = app(state(pool.clone(), cfg.clone()));
        let a = user(&pool, "admin").await;
        let t1 = user(&pool, "teacher").await;
        let st = user(&pool, "student").await;
        Some(Fx {
            pool,
            cfg,
            app,
            a,
            t1,
            st,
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
            &[("authorization", &bearer), ("x-real-ip", "10.49.1.1")],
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

    async fn year(&self) -> Uuid {
        let r = self
            .post(
                "/api/admin/academic-years",
                json!({ "name": year_name() }),
                self.a,
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        id_of(&r)
    }

    async fn create(&self, b: Value) -> Reply {
        self.post("/api/admin/courses", b, self.a).await
    }

    /// A course made through the API in a year of its own; panics unless 201.
    async fn course(&self, extra: Value, opens: DateTime<Utc>) -> Uuid {
        let y = self.year().await;
        let r = self.create(with(body(y, opens), extra)).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        id_of(&r)
    }

    async fn publish(&self, course: Uuid) {
        let r = self
            .post(
                &format!("/api/admin/courses/{course}/publish"),
                json!({}),
                self.a,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }

    /// A confirmed series of T1, added by the admin (default name).
    async fn series(&self, course: Uuid, weekday: i16, start: i16) -> Uuid {
        let b = json!({ "teacher_id": self.t1.id, "weekday": weekday, "start_minute": start,
                        "delivery_mode": "online" });
        let r = self
            .post(&format!("/api/courses/{course}/series"), b, self.a)
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        id_of(&r)
    }

    async fn room_name(&self, room: Uuid) -> String {
        sqlx::query_scalar("SELECT name FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap()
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

    /// The details of the audit rows of `action` on `target`, oldest first.
    async fn audit(&self, action: &str, target: Uuid) -> Vec<Value> {
        sqlx::query_scalar(
            "SELECT details FROM audit_log WHERE action = $1 AND target_id = $2 ORDER BY id",
        )
        .bind(action)
        .bind(target)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }
}

/// The website's surah list, when the repository has it (`nameEn`,
/// `totalAyahs` by number).
fn surahs_json() -> Option<Vec<Value>> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../frontend/src/data/quran/surahs.json");
    let text = std::fs::read_to_string(p).ok()?;
    serde_json::from_str::<Vec<Value>>(&text).ok()
}

fn is_tashkeel(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}')
}

// ------------------------------------------------------------------ migration 100

/// A database of its own, migrated up to (not including) 100.
async fn db_before_100() -> Option<(PgPool, String)> {
    let url = std::env::var("TEST_DATABASE_URL")
        .ok()
        .filter(|u| !u.trim().is_empty())?;
    let server = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .expect("connect");
    let name = format!("af049_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {name}"))
        .execute(&server)
        .await
        .expect("create database");
    server.close().await;
    let base = url.rsplit_once('/').expect("database in the URL").0;
    let pool = PgPoolOptions::new()
        .max_connections(3)
        .connect(&format!("{base}/{name}"))
        .await
        .expect("connect");
    let mut m = sqlx::migrate!("./migrations");
    m.migrations = std::borrow::Cow::Owned(
        m.migrations
            .iter()
            .filter(|x| x.version < 100)
            .cloned()
            .collect(),
    );
    m.run(&pool).await.expect("migrations up to 099");
    Some((pool, name))
}

async fn drop_db(pool: PgPool, name: &str) {
    pool.close().await;
    let url = std::env::var("TEST_DATABASE_URL").unwrap();
    let server = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .unwrap();
    sqlx::query(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"))
        .execute(&server)
        .await
        .unwrap();
}

const MIGRATION_100: &str = include_str!("../migrations/100_course_surah.sql");

/// 100 on a database that has a مقرر (made by name), run twice: the column
/// is added once, the existing row keeps its name with no سورة, the check
/// exists once and refuses 0 and 115, accepts 1, 67 and 114.
#[tokio::test]
async fn t_migration_100_runs_twice() {
    let Some((pool, name)) = db_before_100().await else {
        return;
    };
    let course: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, academic_year, registration_opens_at, registration_closes_at, \
         teaching_starts_on, teaching_ends_on) \
         VALUES ('مقرر قديم', '1448', NOW(), NOW() + interval '5 days', CURRENT_DATE + 10, CURRENT_DATE + 60) \
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for _ in 0..2 {
        sqlx::raw_sql(MIGRATION_100).execute(&pool).await.unwrap();
    }
    let (name_ar, surah): (String, Option<i16>) =
        sqlx::query_as("SELECT name_ar, surah FROM courses WHERE id = $1")
            .bind(course)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(name_ar, "مقرر قديم");
    assert_eq!(surah, None);
    let checks: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pg_constraint WHERE conname = 'courses_surah_check'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(checks, 1);
    let (kind, nullable): (String, String) = sqlx::query_as(
        "SELECT data_type, is_nullable FROM information_schema.columns \
         WHERE table_name = 'courses' AND column_name = 'surah'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((kind.as_str(), nullable.as_str()), ("smallint", "YES"));
    for bad in [0, 115, -1] {
        let r = sqlx::query("UPDATE courses SET surah = $2 WHERE id = $1")
            .bind(course)
            .bind(bad as i16)
            .execute(&pool)
            .await;
        let e = r.expect_err("out of range");
        assert_eq!(
            e.as_database_error().and_then(|d| d.constraint()),
            Some("courses_surah_check"),
            "{bad}"
        );
    }
    for good in [1, 67, 114] {
        sqlx::query("UPDATE courses SET surah = $2 WHERE id = $1")
            .bind(course)
            .bind(good as i16)
            .execute(&pool)
            .await
            .unwrap();
    }
    // The file keeps LF line endings (SQLx checksums).
    assert!(!MIGRATION_100.contains('\r'));
    drop_db(pool, &name).await;
}

// ------------------------------------------------------------------ names

/// With a سورة and no name, all 114: «سورة <name without تشكيل>», "Surah
/// <nameEn>", `surah` and `ayahs_total` (رواية حفص, equal to the website's
/// `totalAyahs`). Printed as a table for the report (`--nocapture`).
#[tokio::test]
async fn t_derived_names_for_all_114() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    // Several مقررات in one year here (the rule is tested in af049_one_course).
    f.set_setting("courses.parallel", json!(true)).await;
    let y = f.year().await;
    let site = surahs_json();
    let mut table = String::from("| # | name_ar | name_en | ayahs_total |\n|---|---|---|---|\n");
    for n in 1..=114_i64 {
        let r = f
            .create(with(body(y, slot(0)), json!({ "surah": n })))
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{n}: {}", r.text);
        let name_ar = r.json["name_ar"].as_str().unwrap().to_string();
        let name_en = r.json["name_en"].as_str().unwrap().to_string();
        assert_eq!(r.json["surah"], json!(n), "{}", r.text);
        let plain = maqraa::notifications::surah_name_plain_ar(n as i32).unwrap();
        assert_eq!(name_ar, format!("سورة {plain}"), "{n}");
        assert!(!name_ar.chars().any(is_tashkeel), "{n}: {name_ar}");
        let total = maqraa::quran_ayah_counts::total_ayahs_in_surah(n as i32);
        assert_eq!(r.json["ayahs_total"], json!(total), "{n}");
        if let Some(site) = &site {
            let s = &site[(n - 1) as usize];
            assert_eq!(s["number"], json!(n));
            assert_eq!(
                name_en,
                format!("Surah {}", s["nameEn"].as_str().unwrap()),
                "{n}"
            );
            assert_eq!(s["totalAyahs"], json!(total), "{n}");
        }
        table.push_str(&format!("| {n} | {name_ar} | {name_en} | {total} |\n"));
    }
    println!("AF049-TABLE-BEGIN\n{table}AF049-TABLE-END");
    let r = f.get("/api/admin/courses", f.a).await;
    assert_eq!(r.json.as_array().unwrap().len(), 114);
}

/// The create rules: a name only (as before), neither (`surah_required`),
/// out of range or not a whole number (`invalid_surah`), both (the given name
/// stays), a سورة with an English name only.
#[tokio::test]
async fn t_create_rules() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;

    // سورة 67 and no name: the done-when example.
    let y = f.year().await;
    let r = f
        .create(with(body(y, slot(0)), json!({ "surah": 67 })))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    println!("AF049-EXAMPLE created-course {}", r.text);
    assert_eq!(r.json["name_ar"], json!("سورة الملك"));
    assert_eq!(r.json["name_en"], json!("Surah Al-Mulk"));
    assert_eq!(r.json["surah"], json!(67));
    assert_eq!(r.json["ayahs_total"], json!(30));
    let mulk = id_of(&r);
    let r = f.get(&format!("/api/admin/courses/{mulk}"), f.a).await;
    assert_eq!(r.json["name_ar"], json!("سورة الملك"), "{}", r.text);
    assert_eq!(r.json["surah"], json!(67));
    assert_eq!(r.json["ayahs_total"], json!(30));

    // A name only, as before: no سورة.
    let y = f.year().await;
    let r = f
        .create(with(body(y, slot(1)), json!({ "name_ar": "مقرر بالاسم" })))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["name_ar"], json!("مقرر بالاسم"));
    assert_eq!(r.json["name_en"], Value::Null);
    assert_eq!(r.json["surah"], Value::Null);
    assert_eq!(r.json["ayahs_total"], Value::Null);

    // Neither: no key, a blank name, a null سورة.
    let y = f.year().await;
    for extra in [
        json!({}),
        json!({ "name_ar": "   " }),
        json!({ "surah": null }),
        json!({ "name_ar": "", "surah": null, "name_en": "English only" }),
    ] {
        let r = f.create(with(body(y, slot(2)), extra.clone())).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{extra}: {}", r.text);
        assert_eq!(code(&r), "surah_required", "{extra}");
        if extra == json!({}) {
            println!("AF049-EXAMPLE surah_required {}", r.text);
        }
    }
    // Out of range, or not a whole number.
    for bad in [
        json!(0),
        json!(115),
        json!(-1),
        json!(67.5),
        json!("67"),
        json!(true),
    ] {
        let r = f
            .create(with(body(y, slot(2)), json!({ "surah": bad.clone() })))
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}: {}", r.text);
        assert_eq!(code(&r), "invalid_surah", "{bad}");
        if bad == json!(0) {
            println!("AF049-EXAMPLE invalid_surah {}", r.text);
        }
    }
    // A bad name next to a سورة is still a bad name.
    let r = f
        .create(with(
            body(y, slot(2)),
            json!({ "surah": 67, "name_ar": "x" }),
        ))
        .await;
    assert_eq!(code(&r), "invalid_name", "{}", r.text);
    // Nothing was written in that year.
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM courses WHERE academic_year_id = $1")
        .bind(y)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);

    // Both: the given name stays (D7); no English name was given.
    let r = f
        .create(with(
            body(y, slot(2)),
            json!({ "surah": 2, "name_ar": "مقرر البقرة المتقدم" }),
        ))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["name_ar"], json!("مقرر البقرة المتقدم"));
    assert_eq!(r.json["name_en"], Value::Null);
    assert_eq!(r.json["surah"], json!(2));
    assert_eq!(r.json["ayahs_total"], json!(286));

    // A سورة and an English name only: the Arabic name is derived, the
    // English one kept.
    let y = f.year().await;
    let r = f
        .create(with(
            body(y, slot(3)),
            json!({ "surah": 36, "name_en": "Ya-Sin, spring term" }),
        ))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["name_ar"], json!("سورة يس"));
    assert_eq!(r.json["name_en"], json!("Ya-Sin, spring term"));
}

/// Update: absent keeps the سورة; a new one renames a derived name (both
/// names) and the default-named series, not a hand-named one; null clears it
/// and keeps the names; a custom name stays; a blank `name_ar` with a سورة
/// asks for the derived names; out of range refused. One
/// `course_surah_changed` audit row per change.
#[tokio::test]
async fn t_update_surah_and_renames() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.course(json!({ "surah": 19 }), slot(0)).await;
    f.publish(c).await;
    let s1 = f.series(c, 6, 20 * 60).await;
    let s2 = f.series(c, 1, 18 * 60).await;
    assert_eq!(f.room_name(s1).await, "سورة مريم · الأحد 20:00");
    sqlx::query("UPDATE rooms SET name = 'حلقة الفجر' WHERE id = $1")
        .bind(s2)
        .execute(&f.pool)
        .await
        .unwrap();
    let uri = format!("/api/admin/courses/{c}");

    // Absent: unchanged.
    let r = f
        .put(&uri, json!({ "description_ar": "سطر للطالبات" }), f.a)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["surah"], json!(19));
    assert_eq!(r.json["name_ar"], json!("سورة مريم"));
    assert!(f.audit("course_surah_changed", c).await.is_empty());

    // Out of range.
    for bad in [json!(0), json!(115), json!("x")] {
        let r = f.put(&uri, json!({ "surah": bad.clone() }), f.a).await;
        assert_eq!(code(&r), "invalid_surah", "{bad}: {}", r.text);
    }

    // A new سورة: the derived names follow, the default-named series too.
    let r = f.put(&uri, json!({ "surah": 67 }), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    println!("AF049-EXAMPLE updated-course {}", r.text);
    assert_eq!(r.json["surah"], json!(67));
    assert_eq!(r.json["ayahs_total"], json!(30));
    assert_eq!(r.json["name_ar"], json!("سورة الملك"));
    assert_eq!(r.json["name_en"], json!("Surah Al-Mulk"));
    assert_eq!(f.room_name(s1).await, "سورة الملك · الأحد 20:00");
    assert_eq!(f.room_name(s2).await, "حلقة الفجر");
    let rows = f.audit("course_surah_changed", c).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0],
        json!({
            "surah": { "from": 19, "to": 67 },
            "name_ar": { "from": "سورة مريم", "to": "سورة الملك" },
            "series_renamed": 1,
        })
    );

    // A form that sends the names back unchanged with a new سورة: the derived
    // names still follow (an unchanged name is not a name given), and back.
    let r = f
        .put(
            &uri,
            json!({ "surah": 19, "name_ar": "سورة الملك", "name_en": "Surah Al-Mulk" }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name_ar"], json!("سورة مريم"));
    assert_eq!(r.json["name_en"], json!("Surah Maryam"));
    assert_eq!(f.room_name(s1).await, "سورة مريم · الأحد 20:00");
    let r = f
        .put(
            &uri,
            json!({ "surah": 67, "name_ar": "سورة مريم", "name_en": "Surah Maryam" }),
            f.a,
        )
        .await;
    assert_eq!(r.json["name_ar"], json!("سورة الملك"), "{}", r.text);
    assert_eq!(r.json["name_en"], json!("Surah Al-Mulk"));
    assert_eq!(f.room_name(s1).await, "سورة الملك · الأحد 20:00");

    // Null clears it; the names stay.
    let r = f.put(&uri, json!({ "surah": null }), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["surah"], Value::Null);
    assert_eq!(r.json["ayahs_total"], Value::Null);
    assert_eq!(r.json["name_ar"], json!("سورة الملك"));
    assert_eq!(r.json["name_en"], json!("Surah Al-Mulk"));
    // Set again from none: a name is not derived from no سورة, so it stays.
    let r = f.put(&uri, json!({ "surah": 18 }), f.a).await;
    assert_eq!(r.json["surah"], json!(18), "{}", r.text);
    assert_eq!(r.json["name_ar"], json!("سورة الملك"));
    assert_eq!(f.room_name(s1).await, "سورة الملك · الأحد 20:00");
    // A blank name with a سورة asks for the derived names (series follow).
    let r = f.put(&uri, json!({ "name_ar": "" }), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name_ar"], json!("سورة الكهف"));
    assert_eq!(r.json["name_en"], json!("Surah Al-Kahf"));
    assert_eq!(f.room_name(s1).await, "سورة الكهف · الأحد 20:00");
    assert_eq!(f.room_name(s2).await, "حلقة الفجر");
    // A name and a سورة in one body: the given name stays, series too.
    let r = f
        .put(&uri, json!({ "surah": 36, "name_ar": "مقرر يس" }), f.a)
        .await;
    assert_eq!(r.json["name_ar"], json!("مقرر يس"), "{}", r.text);
    assert_eq!(r.json["surah"], json!(36));
    assert_eq!(f.room_name(s1).await, "سورة الكهف · الأحد 20:00");
    // A custom name stays when the سورة changes.
    let r = f.put(&uri, json!({ "surah": 55 }), f.a).await;
    assert_eq!(r.json["name_ar"], json!("مقرر يس"), "{}", r.text);
    assert_eq!(r.json["surah"], json!(55));
    // Without a سورة a blank name is refused as before.
    let r = f
        .put(&uri, json!({ "surah": null, "name_ar": " " }), f.a)
        .await;
    assert_eq!(code(&r), "invalid_name", "{}", r.text);
    let surahs: Vec<Value> = f
        .audit("course_surah_changed", c)
        .await
        .into_iter()
        .map(|d| d["surah"].clone())
        .collect();
    assert_eq!(
        surahs,
        vec![
            json!({ "from": 19, "to": 67 }),
            json!({ "from": 67, "to": 19 }),
            json!({ "from": 19, "to": 67 }),
            json!({ "from": 67, "to": null }),
            json!({ "from": null, "to": 18 }),
            json!({ "from": 18, "to": 36 }),
            json!({ "from": 36, "to": 55 }),
        ]
    );
}

/// Clone keeps the source's سورة unless the body gives one; names: a body
/// name wins, else derived from the copy's سورة, else required as before.
/// Default-named series follow the copy's name. The year copy keeps each
/// سورة. The clone's audit row carries `surah: {from, to}`.
#[tokio::test]
async fn t_clone_and_year_copy_keep_surah() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let src = f.course(json!({ "surah": 67 }), slot(0)).await;
    f.publish(src).await;
    let s1 = f.series(src, 6, 20 * 60).await;
    assert_eq!(f.room_name(s1).await, "سورة الملك · الأحد 20:00");
    let uri = format!("/api/admin/courses/{src}/clone");

    // No سورة, no name: the source's سورة and the derived names.
    let y = f.year().await;
    let r = f.post(&uri, body(y, slot(1)), f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["surah"], json!(67));
    assert_eq!(r.json["ayahs_total"], json!(30));
    assert_eq!(r.json["name_ar"], json!("سورة الملك"));
    assert_eq!(r.json["name_en"], json!("Surah Al-Mulk"));
    assert_eq!(r.json["drafts"], json!(1));

    // Another سورة: the names and the copied default-named series follow.
    let y = f.year().await;
    let r = f
        .post(&uri, with(body(y, slot(2)), json!({ "surah": 19 })), f.a)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let copy = id_of(&r);
    assert_eq!(r.json["surah"], json!(19));
    assert_eq!(r.json["name_ar"], json!("سورة مريم"));
    assert_eq!(r.json["name_en"], json!("Surah Maryam"));
    let names: Vec<String> =
        sqlx::query_scalar("SELECT name FROM rooms WHERE course_id = $1 ORDER BY name")
            .bind(copy)
            .fetch_all(&f.pool)
            .await
            .unwrap();
    assert_eq!(names, vec!["سورة مريم · الأحد 20:00".to_string()]);
    let rows = f.audit("course_cloned", copy).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["surah"], json!({ "from": 67, "to": 19 }));

    // A body name wins; the source's سورة stays; the English name is the
    // source's (as before).
    let y = f.year().await;
    let r = f
        .post(
            &uri,
            with(body(y, slot(3)), json!({ "name_ar": "مقرر الملك الصيفي" })),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["surah"], json!(67));
    assert_eq!(r.json["name_ar"], json!("مقرر الملك الصيفي"));
    assert_eq!(r.json["name_en"], json!("Surah Al-Mulk"));

    // `null` clears it: a name is required again, as before.
    let y = f.year().await;
    let r = f
        .post(&uri, with(body(y, slot(4)), json!({ "surah": null })), f.a)
        .await;
    assert_eq!(code(&r), "invalid_name", "{}", r.text);
    let r = f
        .post(
            &uri,
            with(
                body(y, slot(4)),
                json!({ "surah": null, "name_ar": "بلا سورة" }),
            ),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["surah"], Value::Null);
    let r = f
        .post(&uri, with(body(y, slot(5)), json!({ "surah": 115 })), f.a)
        .await;
    assert_eq!(code(&r), "invalid_surah", "{}", r.text);

    // The year copy keeps each سورة (one course per year: the source's
    // year has only `src`).
    let src_year: Uuid = sqlx::query_scalar("SELECT academic_year_id FROM courses WHERE id = $1")
        .bind(src)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f
        .post(
            &format!("/api/admin/academic-years/{src_year}/copy"),
            // 104 weeks: past every slot used above (no `course_overlap`).
            json!({ "name": year_name(), "weeks": 104 }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let made = r.json["courses"].as_array().unwrap();
    assert_eq!(made.len(), 1, "{}", r.text);
    assert_eq!(made[0]["surah"], json!(67));
    assert_eq!(made[0]["ayahs_total"], json!(30));
    assert_eq!(made[0]["name_ar"], json!("سورة الملك"));
    let copy_id: Uuid = made[0]["id"].as_str().unwrap().parse().unwrap();
    let rows = f.audit("course_cloned", copy_id).await;
    assert_eq!(rows[0]["surah"], json!({ "from": 67, "to": 67 }));
}

/// `surah` and `ayahs_total` on the open list, the current course and both
/// series-choice answers; null for a مقرر made by name.
#[tokio::test]
async fn t_surah_on_open_current_and_series_choice() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let now = Utc::now();
    let c = f
        .course(json!({ "surah": 67 }), now - Duration::hours(1))
        .await;
    f.publish(c).await;
    f.series(c, 6, 20 * 60).await;

    let r = f.get("/api/courses/open", f.st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let list = r.json["courses"].as_array().unwrap();
    assert_eq!(list.len(), 1, "{}", r.text);
    println!("AF049-EXAMPLE open-course {}", list[0]);
    assert_eq!(list[0]["surah"], json!(67));
    assert_eq!(list[0]["ayahs_total"], json!(30));
    assert_eq!(list[0]["name_ar"], json!("سورة الملك"));
    assert_eq!(r.json["parallel_courses"], json!(false));

    let r = f.get("/api/courses/current", f.st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    println!("AF049-EXAMPLE current-course {}", r.text);
    assert_eq!(r.json["course"]["surah"], json!(67));
    assert_eq!(r.json["course"]["ayahs_total"], json!(30));

    let r = f.get("/api/courses/current/series-choice", f.st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    println!("AF049-EXAMPLE series-choice {}", r.text);
    assert_eq!(r.json["course"]["surah"], json!(67));
    assert_eq!(r.json["course"]["ayahs_total"], json!(30));
    let r = f
        .get(&format!("/api/courses/{c}/series-choice"), f.t1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["course"]["surah"], json!(67));
    assert_eq!(r.json["course"]["ayahs_total"], json!(30));

    // A مقرر made by name: null.
    sqlx::query("UPDATE courses SET surah = NULL WHERE id = $1")
        .bind(c)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.get("/api/courses/open", f.st).await;
    assert_eq!(r.json["courses"][0]["surah"], Value::Null);
    assert_eq!(r.json["courses"][0]["ayahs_total"], Value::Null);
    let r = f.get("/api/courses/current", f.st).await;
    assert_eq!(r.json["course"]["surah"], Value::Null);
    assert_eq!(r.json["course"]["ayahs_total"], Value::Null);
    let r = f.get("/api/courses/current/series-choice", f.st).await;
    assert_eq!(r.json["course"]["surah"], Value::Null);
    assert_eq!(r.json["course"]["ayahs_total"], Value::Null);
}

/// `course_surah` beside `course_name` on the room list, the room, the حلقة
/// list, a room's حلقات and one حلقة; null for a free room and for a مقرر
/// made by name.
#[tokio::test]
async fn t_course_surah_on_rooms_and_sessions() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.course(json!({ "surah": 67 }), slot(0)).await;
    f.publish(c).await;
    let room = f.series(c, 6, 20 * 60).await;

    let r = f
        .get(&format!("/api/rooms?course_id={c}&limit=100"), f.a)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let items = r.json["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", r.text);
    assert_eq!(items[0]["course_name"], json!("سورة الملك"));
    assert_eq!(items[0]["course_surah"], json!(67));
    let r = f.get(&format!("/api/rooms/{room}"), f.t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    println!("AF049-EXAMPLE room {}", r.text);
    assert_eq!(r.json["course_name"], json!("سورة الملك"));
    assert_eq!(r.json["course_surah"], json!(67));

    let r = f
        .get(&format!("/api/sessions?room_id={room}&limit=5"), f.t1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let s0 = r.json["items"][0].clone();
    assert_eq!(s0["course_name"], json!("سورة الملك"), "{}", r.text);
    assert_eq!(s0["course_surah"], json!(67));
    let sid = s0["id"].as_str().unwrap().to_string();
    let r = f.get(&format!("/api/sessions/{sid}"), f.t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    println!("AF049-EXAMPLE session {}", r.text);
    assert_eq!(r.json["course_surah"], json!(67), "{}", r.text);
    let r = f.get(&format!("/api/rooms/{room}/sessions"), f.t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let first = r
        .json
        .get("items")
        .and_then(|i| i.get(0))
        .or_else(|| r.json.get(0));
    assert_eq!(first.unwrap()["course_surah"], json!(67), "{}", r.text);

    // A مقرر made by name: null.
    sqlx::query("UPDATE courses SET surah = NULL WHERE id = $1")
        .bind(c)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.get(&format!("/api/rooms/{room}"), f.t1).await;
    assert_eq!(r.json["course_name"], json!("سورة الملك"));
    assert_eq!(r.json["course_surah"], Value::Null);
    let r = f.get(&format!("/api/sessions/{sid}"), f.t1).await;
    assert_eq!(r.json["course_surah"], Value::Null);

    // A free room and its حلقة: no مقرر.
    let free: Uuid = sqlx::query_scalar(
        "INSERT INTO rooms (id, name, teacher_id, max_students) \
         VALUES (gen_random_uuid(), 'حلقة حرة', $1, 10) RETURNING id",
    )
    .bind(f.t1.id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let fs: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes) \
         VALUES ($1, NOW() + interval '1 day', 60) RETURNING id",
    )
    .bind(free)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let r = f.get(&format!("/api/rooms/{free}"), f.t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["course_id"], Value::Null);
    assert_eq!(r.json["course_name"], Value::Null);
    assert_eq!(r.json["course_surah"], Value::Null);
    let r = f.get(&format!("/api/sessions/{fs}"), f.t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    println!("AF049-EXAMPLE free-session {}", r.text);
    assert_eq!(r.json["course_name"], Value::Null);
    assert_eq!(r.json["course_surah"], Value::Null);
    sqlx::query("DELETE FROM rooms WHERE id = $1")
        .bind(free)
        .execute(&f.pool)
        .await
        .unwrap();
}
