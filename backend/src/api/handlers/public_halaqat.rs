// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

//! Public feed of halaqat for an external website (no login):
//! - `GET /api/public/halaqat?limit=&halaqah_type=` (limit 1-100, default 50)
//! - `GET /api/public/halaqat/{id}` (adds up to 5 upcoming sessions)
//! - `PUT /api/admin/rooms/{id}/website-listing` `{website_listed}` (admin)
//!
//! A halaqah is listed when it is public, active, set up and `website_listed`.
//! Browsers may read the feed from the origins in `WEBSITE_ORIGINS`.
//! JSON shape and rules match the production backend (2026-11-01 image).

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;

const DEFAULT_LIMIT: i64 = 50;
const MAX_LIMIT: i64 = 100;
const DETAIL_UPCOMING: i64 = 5;
/// Same value as the share-card links elsewhere in the backend.
const CARD_VERSION: &str = "5";
const HALAQAH_TYPES: [&str; 4] = ["hifz", "tilawa", "muraja", "tajweed"];

#[derive(Debug, Deserialize)]
pub struct ListPublicHalaqatQuery {
    pub limit: Option<i64>,
    pub halaqah_type: Option<String>,
}

#[derive(Debug, FromRow)]
pub struct PublicHalaqahRow {
    pub id: Uuid,
    pub name: String,
    pub teacher_name: String,
    pub teacher_languages: Option<Vec<String>>,
    pub halaqah_type: String,
    pub riwaya: String,
    pub description: Option<String>,
    pub max_students: i32,
    pub enrolled_count: i64,
    pub enrollment_open: bool,
    pub requires_approval: bool,
    pub enrollment_deadline_at: Option<DateTime<Utc>>,
    pub timezone: String,
    pub next_scheduled_at: Option<DateTime<Utc>>,
    pub next_duration_minutes: Option<i32>,
    pub is_live: bool,
    pub share_token: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct PublicNextSession {
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: i32,
}

#[derive(Debug, Serialize)]
pub struct PublicHalaqah {
    pub id: Uuid,
    pub name: String,
    pub teacher_name: String,
    pub teacher_languages: Vec<String>,
    pub halaqah_type: String,
    pub riwaya: String,
    pub description: Option<String>,
    pub max_students: i32,
    pub enrolled_count: i64,
    pub seats_left: i64,
    pub can_enroll: bool,
    pub requires_approval: bool,
    pub enrollment_deadline_at: Option<DateTime<Utc>>,
    pub timezone: String,
    pub next_session: Option<PublicNextSession>,
    pub is_live: bool,
    pub join_url: String,
    pub share_url: Option<String>,
    pub card_image_url: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PublicHalaqahDetail {
    #[serde(flatten)]
    pub halaqah: PublicHalaqah,
    pub upcoming_sessions: Vec<PublicNextSession>,
}

#[derive(Debug, Serialize)]
pub struct PublicHalaqatResponse {
    pub items: Vec<PublicHalaqah>,
    pub total: i64,
    pub generated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct SetWebsiteListingRequest {
    pub website_listed: bool,
}

#[derive(Debug, Serialize)]
pub struct WebsiteListingResponse {
    pub id: Uuid,
    pub website_listed: bool,
}

const SELECT_PUBLIC: &str = "SELECT r.id, r.name, u.name AS teacher_name, \
    u.spoken_languages AS teacher_languages, \
    r.halaqah_type::text AS halaqah_type, r.riwaya::text AS riwaya, r.description, r.max_students, \
    COALESCE((SELECT COUNT(*)::bigint FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved'), 0) AS enrolled_count, \
    r.enrollment_open, r.requires_approval, r.enrollment_deadline_at, r.timezone, \
    ns.scheduled_at AS next_scheduled_at, ns.duration_minutes AS next_duration_minutes, \
    EXISTS (SELECT 1 FROM sessions s WHERE s.room_id = r.id AND s.status = 'in_progress') AS is_live, \
    sl.token AS share_token \
    FROM rooms r \
    INNER JOIN users u ON u.id = r.teacher_id \
    LEFT JOIN LATERAL ( \
        SELECT scheduled_at, duration_minutes FROM sessions \
        WHERE room_id = r.id AND status = 'scheduled' AND scheduled_at >= NOW() \
        ORDER BY scheduled_at LIMIT 1 \
    ) ns ON true \
    LEFT JOIN LATERAL ( \
        SELECT sl.token FROM share_links sl \
        WHERE sl.target_id = r.id AND sl.target_type = 'halaqah' AND sl.email_bound IS NULL \
          AND sl.revoked_at IS NULL \
          AND (sl.expires_at IS NULL OR sl.expires_at > NOW()) \
          AND (sl.max_uses IS NULL OR sl.use_count < sl.max_uses) \
        ORDER BY (sl.expires_at IS NULL AND sl.max_uses IS NULL) DESC, sl.created_at ASC \
        LIMIT 1 \
    ) sl ON true";

const LISTED: &str = " WHERE r.is_public = true AND r.is_active = true \
    AND r.website_listed = true AND r.setup_completed_at IS NOT NULL";

fn base_url(url: &str) -> &str {
    url.trim().trim_end_matches('/')
}

/// Row → public JSON. `now` is passed in so tests can fix it.
pub fn to_public(state_cfg: &crate::config::AppConfig, row: PublicHalaqahRow, now: DateTime<Utc>) -> PublicHalaqah {
    let seats_left = (i64::from(row.max_students) - row.enrolled_count).max(0);
    let deadline_ok = row.enrollment_deadline_at.is_none_or(|d| d > now);
    let can_enroll = row.enrollment_open && seats_left > 0 && deadline_ok;
    let public_base = base_url(&state_cfg.public_base_url);
    let app_base = base_url(&state_cfg.app_base_url);
    let share_url = row
        .share_token
        .as_ref()
        .map(|t| format!("{public_base}/s/{t}"));
    let card_image_url = row
        .share_token
        .as_ref()
        .map(|t| format!("{public_base}/s/{t}/card.png?format=square&v={CARD_VERSION}"));
    let join_url = share_url
        .clone()
        .unwrap_or_else(|| format!("{app_base}/register?next=%2Frooms%2F{}", row.id));
    let next_session = match (row.next_scheduled_at, row.next_duration_minutes) {
        (Some(scheduled_at), Some(duration_minutes)) => Some(PublicNextSession {
            scheduled_at,
            duration_minutes,
        }),
        _ => None,
    };
    PublicHalaqah {
        id: row.id,
        name: row.name,
        teacher_name: row.teacher_name,
        teacher_languages: row.teacher_languages.unwrap_or_default(),
        halaqah_type: row.halaqah_type,
        riwaya: row.riwaya,
        description: row.description,
        max_students: row.max_students,
        enrolled_count: row.enrolled_count,
        seats_left,
        can_enroll,
        requires_approval: row.requires_approval,
        enrollment_deadline_at: row.enrollment_deadline_at,
        timezone: row.timezone,
        next_session,
        is_live: row.is_live,
        join_url,
        share_url,
        card_image_url,
    }
}

/// Lets websites and CDNs cache the feed for a few minutes.
pub fn listing_cache_headers(mut resp: Response) -> Response {
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=120, s-maxage=300"),
    );
    resp
}

/// `limit` clamped to 1..=100 (default 50); `halaqah_type` empty means all.
pub fn normalize_list_query(q: &ListPublicHalaqatQuery) -> Result<(i64, Option<String>), StatusCode> {
    let limit = q.limit.map(|l| l.clamp(1, MAX_LIMIT)).unwrap_or(DEFAULT_LIMIT);
    let halaqah_type = match q.halaqah_type.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(t) if HALAQAH_TYPES.contains(&t) => Some(t.to_string()),
        Some(_) => return Err(StatusCode::BAD_REQUEST),
    };
    Ok((limit, halaqah_type))
}

fn push_filters(qb: &mut QueryBuilder<'_, Postgres>, halaqah_type: &Option<String>) {
    qb.push(LISTED);
    if let Some(t) = halaqah_type {
        qb.push(" AND r.halaqah_type::text = ");
        qb.push_bind(t.clone());
    }
}

pub async fn list_public_halaqat(
    State(state): State<AppState>,
    Query(q): Query<ListPublicHalaqatQuery>,
) -> Result<Response, StatusCode> {
    let (limit, halaqah_type) = normalize_list_query(&q)?;

    let mut count_qb: QueryBuilder<Postgres> =
        QueryBuilder::new("SELECT COUNT(r.id)::bigint FROM rooms r INNER JOIN users u ON u.id = r.teacher_id");
    push_filters(&mut count_qb, &halaqah_type);
    let total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "public halaqat count failed");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(SELECT_PUBLIC);
    push_filters(&mut qb, &halaqah_type);
    qb.push(
        " ORDER BY is_live DESC, r.enrollment_open DESC, ns.scheduled_at ASC NULLS LAST, r.created_at DESC LIMIT ",
    );
    qb.push_bind(limit);
    let rows = qb
        .build_query_as::<PublicHalaqahRow>()
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "public halaqat list failed");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    let now = Utc::now();
    let items = rows
        .into_iter()
        .map(|r| to_public(&state.config, r, now))
        .collect();
    Ok(listing_cache_headers(
        Json(PublicHalaqatResponse {
            items,
            total,
            generated_at: now,
        })
        .into_response(),
    ))
}

pub async fn get_public_halaqah(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Response, StatusCode> {
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(SELECT_PUBLIC);
    qb.push(LISTED);
    qb.push(" AND r.id = ");
    qb.push_bind(id);
    let row = qb
        .build_query_as::<PublicHalaqahRow>()
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "public halaqah lookup failed");
            StatusCode::INTERNAL_SERVER_ERROR
        })?
        .ok_or(StatusCode::NOT_FOUND)?;

    let upcoming_sessions = sqlx::query_as::<_, PublicNextSession>(
        "SELECT scheduled_at, duration_minutes FROM sessions \
         WHERE room_id = $1 AND status = 'scheduled' AND scheduled_at >= NOW() \
         ORDER BY scheduled_at ASC LIMIT $2",
    )
    .bind(id)
    .bind(DETAIL_UPCOMING)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "public halaqah sessions failed");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    let halaqah = to_public(&state.config, row, Utc::now());
    Ok(listing_cache_headers(
        Json(PublicHalaqahDetail {
            halaqah,
            upcoming_sessions,
        })
        .into_response(),
    ))
}

/// `PUT /api/admin/rooms/{id}/website-listing` — show or hide a halaqah in the feed.
pub async fn set_website_listing(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(req): Json<SetWebsiteListingRequest>,
) -> Result<Json<WebsiteListingResponse>, StatusCode> {
    if !auth.can(crate::authz::Permission::WebsiteListing) {
        return Err(StatusCode::FORBIDDEN);
    }
    let listed: Option<bool> = sqlx::query_scalar(
        "UPDATE rooms SET website_listed = $1 WHERE id = $2 RETURNING website_listed",
    )
    .bind(req.website_listed)
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let website_listed = listed.ok_or(StatusCode::NOT_FOUND)?;
    tracing::info!(room_id = %id, website_listed, admin_id = %auth.id, "updated room website listing");
    Ok(Json(WebsiteListingResponse { id, website_listed }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;

    fn row() -> PublicHalaqahRow {
        PublicHalaqahRow {
            id: Uuid::nil(),
            name: "H".into(),
            teacher_name: "T".into(),
            teacher_languages: None,
            halaqah_type: "hifz".into(),
            riwaya: "hafs".into(),
            description: None,
            max_students: 10,
            enrolled_count: 0,
            enrollment_open: true,
            requires_approval: true,
            enrollment_deadline_at: None,
            timezone: "Asia/Muscat".into(),
            next_scheduled_at: None,
            next_duration_minutes: None,
            is_live: false,
            share_token: None,
        }
    }

    fn cfg() -> AppConfig {
        let mut c = AppConfig::for_tests();
        c.app_base_url = "https://app.example/".into();
        c.public_base_url = "https://pub.example/".into();
        c
    }

    #[test]
    fn links_use_public_base_for_share_and_app_base_otherwise() {
        let now = Utc::now();
        let p = to_public(&cfg(), row(), now);
        assert_eq!(p.join_url, format!("https://app.example/register?next=%2Frooms%2F{}", Uuid::nil()));
        assert!(p.share_url.is_none() && p.card_image_url.is_none());
        let mut r = row();
        r.share_token = Some("tok".into());
        let p = to_public(&cfg(), r, now);
        assert_eq!(p.join_url, "https://pub.example/s/tok");
        assert_eq!(p.share_url.as_deref(), Some("https://pub.example/s/tok"));
        assert_eq!(
            p.card_image_url.as_deref(),
            Some("https://pub.example/s/tok/card.png?format=square&v=5")
        );
        assert!(p.teacher_languages.is_empty());
    }

    #[test]
    fn can_enroll_needs_open_seats_and_deadline() {
        let now = Utc::now();
        assert!(to_public(&cfg(), row(), now).can_enroll);
        let mut r = row();
        r.enrollment_open = false;
        assert!(!to_public(&cfg(), r, now).can_enroll);
        let mut r = row();
        r.enrolled_count = 10;
        let p = to_public(&cfg(), r, now);
        assert_eq!(p.seats_left, 0);
        assert!(!p.can_enroll);
        let mut r = row();
        r.enrolled_count = 12;
        assert_eq!(to_public(&cfg(), r, now).seats_left, 0);
        let mut r = row();
        r.enrollment_deadline_at = Some(now - chrono::Duration::days(1));
        assert!(!to_public(&cfg(), r, now).can_enroll);
        let mut r = row();
        r.enrollment_deadline_at = Some(now + chrono::Duration::days(1));
        assert!(to_public(&cfg(), r, now).can_enroll);
    }

    #[test]
    fn query_normalisation_matches_production() {
        let q = |limit: Option<i64>, t: Option<&str>| ListPublicHalaqatQuery {
            limit,
            halaqah_type: t.map(str::to_string),
        };
        assert_eq!(normalize_list_query(&q(None, None)).unwrap(), (50, None));
        assert_eq!(normalize_list_query(&q(Some(0), None)).unwrap().0, 1);
        assert_eq!(normalize_list_query(&q(Some(-5), None)).unwrap().0, 1);
        assert_eq!(normalize_list_query(&q(Some(1000), None)).unwrap().0, 100);
        assert_eq!(normalize_list_query(&q(None, Some(""))).unwrap().1, None);
        assert_eq!(
            normalize_list_query(&q(None, Some("tilawa"))).unwrap().1.as_deref(),
            Some("tilawa")
        );
        assert_eq!(normalize_list_query(&q(None, Some("HIFZ"))), Err(StatusCode::BAD_REQUEST));
        assert_eq!(normalize_list_query(&q(None, Some("bogus"))), Err(StatusCode::BAD_REQUEST));
    }

    #[test]
    fn cache_header_is_set() {
        let r = listing_cache_headers(StatusCode::OK.into_response());
        assert_eq!(
            r.headers().get(header::CACHE_CONTROL).unwrap(),
            "public, max-age=120, s-maxage=300"
        );
    }
}
