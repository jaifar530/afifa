// SPDX-License-Identifier: AGPL-3.0-or-later
//! HTTP-level tests for AF-017: the four name parts (first, second, third,
//! tribe), `PUT /api/profile/name`, the `name_parts_pending` flag and the
//! derived short `name`. Cases that need PostgreSQL run when
//! `TEST_DATABASE_URL` is set.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use uuid::Uuid;

use common::*;

fn parts(first: &str, second: &str, third: &str, tribe: &str) -> Value {
    json!({"first_name": first, "second_name": second, "third_name": third, "tribe_name": tribe})
}

fn bearer(cfg: &maqraa::config::AppConfig, id: Uuid, role: &str) -> String {
    format!("Bearer {}", maqraa::auth::jwt::create_token(id, role, &cfg.jwt_secret).unwrap())
}

async fn put(app: &axum::Router, uri: &str, body: Value, auth: &str) -> Reply {
    call(app, Method::PUT, uri, Some(body), &[("authorization", auth)]).await
}

async fn get(app: &axum::Router, uri: &str, auth: &str) -> Reply {
    call(app, Method::GET, uri, None, &[("authorization", auth)]).await
}

#[tokio::test]
async fn name_endpoint_needs_a_signed_in_user() {
    let app = app(state(unreachable_pool(), default_config()));
    let r = call(&app, Method::PUT, "/api/profile/name", Some(parts("محمد", "سالم", "علي", "الحارثي")), &[]).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn migration_adds_four_nullable_columns() {
    let Some(pool) = test_pool().await else { return };
    let cols: Vec<(String, String)> = sqlx::query_as(
        "SELECT column_name::text, is_nullable::text FROM information_schema.columns \
         WHERE table_name = 'users' AND column_name IN ('first_name', 'second_name', 'third_name', 'tribe_name') \
         ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let names: Vec<&str> = cols.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["first_name", "second_name", "third_name", "tribe_name"]);
    assert!(cols.iter().all(|(_, nullable)| nullable == "YES"));
}

#[tokio::test]
async fn pending_flag_for_student_teacher_and_admin() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    for (role, pending) in [("student", true), ("teacher", true), ("admin", false)] {
        let (id, _) = insert_password_user(&pool, role, "long-enough-password").await;
        let auth = bearer(&cfg, id, role);
        let r = get(&app, "/api/auth/me", &auth).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["name_parts_pending"], pending, "{role}");
        assert_eq!(r.json["first_name"], Value::Null);
        assert_eq!(r.json["full_name"], "Pw User");

        let r = put(&app, "/api/profile/name", parts("محمد", "سالم", "عبد الله", "الحارثي"), &auth).await;
        assert_eq!(r.status, StatusCode::OK, "{role}: {}", r.text);
        assert_eq!(r.json["name_parts_pending"], false, "{role}");
        assert_eq!(r.json["name"], "محمد الحارثي");
        assert_eq!(r.json["full_name"], "محمد سالم عبد الله الحارثي");
        assert_eq!(r.json["third_name"], "عبد الله");
    }
}

#[tokio::test]
async fn name_endpoint_validates_every_part() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    let (id, _) = insert_password_user(&pool, "student", "long-enough-password").await;
    let auth = bearer(&cfg, id, "student");

    let cases = [
        (json!({"first_name": "محمد", "second_name": "سالم", "third_name": "علي"}), "name_part_required", "tribe_name"),
        (parts(" ", "سالم", "علي", "الحارثي"), "name_part_required", "first_name"),
        (parts("محمد", "س", "علي", "الحارثي"), "name_part_too_short", "second_name"),
        (parts("محمد", "سالم", &"ع".repeat(21), "الحارثي"), "name_part_too_long", "third_name"),
        (parts("محمد1", "سالم", "علي", "الحارثي"), "name_part_invalid", "first_name"),
        (parts("محمد", "سالم", "علي", "http"), "name_part_invalid", "tribe_name"),
        (parts("محمد", "سالم😀", "علي", "الحارثي"), "name_part_invalid", "second_name"),
    ];
    for (body, code, field) in cases {
        let r = put(&app, "/api/profile/name", body.clone(), &auth).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(r.json, json!({"error": code, "field": field}), "{body}");
    }
    // Nothing was stored.
    let r = get(&app, "/api/auth/me", &auth).await;
    assert_eq!(r.json["name_parts_pending"], true);
    assert_eq!(r.json["name"], "Pw User");

    // Spaces are trimmed and collapsed; Latin is accepted.
    let r = put(&app, "/api/profile/name", parts("  Mary ", "Ann", "de  la", "Smith"), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["third_name"], "de la");
    assert_eq!(r.json["name"], "Mary Smith");
}

#[tokio::test]
async fn raw_name_is_ignored_once_the_parts_exist() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    let (id, email) = insert_password_user(&pool, "student", "long-enough-password").await;
    let auth = bearer(&cfg, id, "student");

    // Before the parts: the plain name can still be changed.
    let r = put(&app, "/api/auth/me", json!({"name": "Before Parts", "email": email}), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name"], "Before Parts");

    let r = put(&app, "/api/profile/name", parts("محمد", "سالم", "علي", "الحارثي"), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    // An old client sends a name: the request works, the short name stays.
    let r = put(&app, "/api/auth/me", json!({"name": "Old Client", "email": email, "timezone": "Asia/Muscat"}), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name"], "محمد الحارثي");
    assert_eq!(r.json["timezone"], "Asia/Muscat");

    let r = put(&app, "/api/auth/profile", json!({"name": "Old Client"}), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name"], "محمد الحارثي");

    // The admin edit keeps it too, and can set new parts.
    let (admin_id, _) = insert_password_user(&pool, "admin", "long-enough-password").await;
    let admin = bearer(&cfg, admin_id, "admin");
    let uri = format!("/api/users/{id}");
    let r = put(&app, &uri, json!({"name": "Admin Typed"}), &admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name"], "محمد الحارثي");
    assert_eq!(r.json["full_name"], "محمد سالم علي الحارثي");

    let r = put(&app, &uri, json!({"name_parts": parts("أحمد", "سالم", "علي", "البلوشي")}), &admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name"], "أحمد البلوشي");
    assert_eq!(r.json["tribe_name"], "البلوشي");

    let r = put(&app, &uri, json!({"name_parts": parts("أحمد", "سالم", "علي", "")}), &admin).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json, json!({"error": "name_part_required", "field": "tribe_name"}));

    // Admin detail and search by a part.
    let r = get(&app, &uri, &admin).await;
    assert_eq!(r.json["full_name"], "أحمد سالم علي البلوشي");
    let r = get(&app, "/api/users?search=%D8%A7%D9%84%D8%A8%D9%84%D9%88%D8%B4%D9%8A", &admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let items = r.json["items"].as_array().unwrap();
    assert!(items.iter().any(|u| u["id"] == id.to_string()), "search by tribe found nothing");
}

#[tokio::test]
async fn users_without_parts_keep_their_plain_name() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    let (admin_id, admin_email) = insert_password_user(&pool, "admin", "long-enough-password").await;
    let admin = bearer(&cfg, admin_id, "admin");
    let r = put(&app, "/api/auth/me", json!({"name": "Head Admin", "email": admin_email}), &admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name"], "Head Admin");
    assert_eq!(r.json["full_name"], "Head Admin");
    assert_eq!(r.json["name_parts_pending"], false);

    let (sid, _) = insert_password_user(&pool, "teacher", "long-enough-password").await;
    let r = put(&app, &format!("/api/users/{sid}"), json!({"name": "Renamed Teacher"}), &admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name"], "Renamed Teacher");
    assert_eq!(r.json["full_name"], "Renamed Teacher");
    assert_eq!(r.json["first_name"], Value::Null);
}

#[tokio::test]
async fn attendance_shows_the_full_name_to_staff_only() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    let (admin_id, _) = insert_password_user(&pool, "admin", "long-enough-password").await;
    let (teacher_id, _) = insert_password_user(&pool, "teacher", "long-enough-password").await;
    let (student_id, _) = insert_password_user(&pool, "student", "long-enough-password").await;
    let student = bearer(&cfg, student_id, "student");
    let r = put(&app, "/api/profile/name", parts("فاطمة", "سالم", "علي", "الحارثي"), &student).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    let room = Uuid::new_v4();
    sqlx::query("INSERT INTO rooms (id, name, teacher_id) VALUES ($1, 'Names Room', $2)")
        .bind(room)
        .bind(teacher_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO enrollments (room_id, student_id) VALUES ($1, $2)")
        .bind(room)
        .bind(student_id)
        .execute(&pool)
        .await
        .unwrap();
    let session: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, now(), 60, 'completed') RETURNING id",
    )
    .bind(room)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO session_attendance (session_id, student_id, attended) VALUES ($1, $2, true)")
        .bind(session)
        .bind(student_id)
        .execute(&pool)
        .await
        .unwrap();

    let uri = format!("/api/sessions/{session}");
    for (auth, full) in [
        (bearer(&cfg, admin_id, "admin"), "فاطمة سالم علي الحارثي"),
        (bearer(&cfg, teacher_id, "teacher"), "فاطمة سالم علي الحارثي"),
        (student.clone(), "فاطمة الحارثي"),
    ] {
        let r = get(&app, &uri, &auth).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let row = &r.json["attendance"][0];
        assert_eq!(row["student_name"], "فاطمة الحارثي");
        assert_eq!(row["student_full_name"], full);
    }
}
