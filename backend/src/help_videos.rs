// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-042: the help videos catalogue («فيديوهات الشرح»; migration 096).
//!
//! - Each video has one `audience` on a ladder (`public` < `student` <
//!   `teacher` < `supervisor` < `staff`). A signed-in user receives the
//!   published videos at or below her role's rank
//!   ([`crate::authz::help_video_rank`]); rows above it are never sent.
//! - The videos are served from our own server (provider `self`). A row
//!   names its files by `file_key` (`ST/AF-033-ST05-join` → `<dir>/ST/
//!   AF-033-ST05-join.mp4` and `.vtt`, the Arabic subtitles), under
//!   `HELP_VIDEOS_DIR` ([`MediaDir`]). A published row always has a key
//!   (table constraint and [`validate`]); a row without one is kept hidden,
//!   and a published row whose video file is not on the server is not sent
//!   to users ("file missing" in the admin).
//! - The browser's video element cannot send the session header, so the
//!   files are reached through short-lived signed links ([`media`]), made
//!   for a user who may see the video and checked again on every request.
//! - `screens`: which screen of the website a video explains, from which
//!   second, in which order. Keys are the website's list
//!   (`frontend/src/data/helpScreens.ts`); here only their shape is checked,
//!   so a key a later release removes stays readable as an orphan.
//! - Editing is `operations_settings`; a row that is or becomes `public`
//!   also needs `app_settings` (the super admin), checked by the handlers.
//! - Every write leaves one `help_video_changed` audit row.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

/// The audiences, lowest rank first (`public` 0 … `staff` 4).
pub const AUDIENCES: &[&str] = &["public", "student", "teacher", "supervisor", "staff"];

/// The task groups of the videos page (plan D6); fixed in the code.
pub const GROUPS: &[&str] = &[
    "start",
    "series",
    "live",
    "attendance",
    "changes",
    "progress",
    "people",
    "certificates",
    "supervision",
    "setup",
    "support",
];

pub const ORIENTATIONS: &[&str] = &["landscape", "portrait"];
pub const STATUSES: &[&str] = &["published", "hidden"];

pub const TITLE_MIN_CHARS: usize = 2;
pub const TITLE_MAX_CHARS: usize = 160;
pub const SUMMARY_MAX_CHARS: usize = 400;
pub const KEYWORDS_MAX_CHARS: usize = 500;
pub const NOTE_MAX_CHARS: usize = 500;
pub const MAX_DURATION_SECONDS: i32 = 4 * 60 * 60;
pub const MAX_SCREENS: usize = 40;
pub const MAX_IMPORT: usize = 200;

/// Error codes answered by the API (`{"error": code}`).
pub const ERR_INVALID_CODE: &str = "invalid_code";
pub const ERR_INVALID_AUDIENCE: &str = "invalid_audience";
pub const ERR_INVALID_GROUP: &str = "invalid_group";
pub const ERR_INVALID_TITLE: &str = "invalid_title";
pub const ERR_INVALID_TEXT: &str = "invalid_text";
pub const ERR_INVALID_FILE_KEY: &str = "invalid_file_key";
pub const ERR_INVALID_ORIENTATION: &str = "invalid_orientation";
pub const ERR_INVALID_DURATION: &str = "invalid_duration";
pub const ERR_INVALID_STATUS: &str = "invalid_status";
pub const ERR_INVALID_ORDER: &str = "invalid_order";
pub const ERR_INVALID_SCREEN: &str = "invalid_screen";
pub const ERR_INVALID_START: &str = "invalid_start";
pub const ERR_DUPLICATE_SCREEN: &str = "duplicate_screen";
pub const ERR_TOO_MANY_SCREENS: &str = "too_many_screens";
pub const ERR_PUBLISHED_NEEDS_FILE: &str = "published_requires_file";
pub const ERR_DUPLICATE_CODE: &str = "duplicate_code";
pub const ERR_PUBLIC_REQUIRES_ADMIN: &str = "public_requires_admin";
pub const ERR_INVALID_IMPORT: &str = "invalid_import";

/// The rank of an audience value (`public` 0 … `staff` 4); None if unknown.
pub fn audience_rank(audience: &str) -> Option<i32> {
    AUDIENCES.iter().position(|a| *a == audience).map(|i| i as i32)
}

/// SQL for the rank of `help_videos.audience` (alias `v`).
const RANK_SQL: &str = "CASE v.audience WHEN 'public' THEN 0 WHEN 'student' THEN 1 WHEN 'teacher' THEN 2 \
                        WHEN 'supervisor' THEN 3 ELSE 4 END";

/// A file key: the series folder (one to three capitals) and a file name
/// without extension (letters, digits, `_`, `-`; up to 120), e.g.
/// `ST/AF-033-ST05-join`. No other `/`, no dots: a key can never leave the
/// videos directory.
pub fn is_file_key(s: &str) -> bool {
    let Some((folder, name)) = s.split_once('/') else { return false };
    (1..=3).contains(&folder.len())
        && folder.bytes().all(|b| b.is_ascii_uppercase())
        && (1..=120).contains(&name.len())
        && name.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The file key from what an editor types: trimmed, `\\` as `/`, without a
/// trailing `.mp4`. None when the result is not a valid key.
pub fn parse_file_key(raw: &str) -> Option<String> {
    let s = raw.trim().replace('\\', "/");
    let s = s.strip_suffix(".mp4").unwrap_or(&s);
    is_file_key(s).then(|| s.to_string())
}

/// A screen key: `page` or `page#part`, lowercase letters, digits and `-`.
pub fn is_screen_key(s: &str) -> bool {
    let ok_part = |p: &str| !p.is_empty() && p.len() <= 48 && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    match s.split_once('#') {
        None => ok_part(s),
        Some((page, part)) => ok_part(page) && ok_part(part),
    }
}

/// A video code: one to three capitals and two or three digits (`ST03`, `P21`).
pub fn is_code(s: &str) -> bool {
    let letters = s.bytes().take_while(|b| b.is_ascii_uppercase()).count();
    let digits = s.len() - letters;
    (1..=3).contains(&letters) && (2..=3).contains(&digits) && s.bytes().skip(letters).all(|b| b.is_ascii_digit())
}

/// One screen a video explains.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub key: String,
    pub start: i32,
    pub order: i32,
}

/// A validated video, as the admin form and the import send it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoInput {
    pub code: String,
    pub audience: String,
    pub group_key: String,
    pub sort_order: i32,
    pub start_here: bool,
    pub title_ar: String,
    pub title_en: Option<String>,
    pub summary_ar: Option<String>,
    pub summary_en: Option<String>,
    pub keywords: String,
    pub file_key: Option<String>,
    pub orientation: String,
    pub duration_seconds: i32,
    pub status: String,
    pub staff_note: Option<String>,
    pub screens: Vec<Screen>,
}

/// A refused field: the error code, and for the import, which entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid(pub &'static str);

fn text(body: &Map<String, Value>, key: &str) -> Result<Option<String>, Invalid> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let t = s.trim();
            Ok(if t.is_empty() { None } else { Some(t.to_string()) })
        }
        Some(_) => Err(Invalid(ERR_INVALID_TEXT)),
    }
}

fn bounded(v: Option<String>, max: usize, err: &'static str) -> Result<Option<String>, Invalid> {
    match v {
        Some(s) if s.chars().count() > max => Err(Invalid(err)),
        other => Ok(other),
    }
}

fn int(body: &Map<String, Value>, key: &str, err: &'static str) -> Result<Option<i64>, Invalid> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n.as_i64().map(Some).ok_or(Invalid(err)),
        Some(_) => Err(Invalid(err)),
    }
}

fn one_of(v: Option<String>, allowed: &[&str], err: &'static str) -> Result<String, Invalid> {
    match v {
        Some(s) if allowed.contains(&s.as_str()) => Ok(s),
        _ => Err(Invalid(err)),
    }
}

/// Reads and checks one video from JSON. Rules: code shape, audience,
/// group, titles (Arabic 2-160 characters), lengths of the free texts,
/// a valid file key (or none), duration 1 s to 4 h, screens of a valid
/// shape, unique, starting inside the video (`start` < duration), at most
/// 40. A `published` row needs a file key ([`ERR_PUBLISHED_NEEDS_FILE`]);
/// with `hide_without_file` (the import) a row without one is made hidden
/// instead.
pub fn validate(body: &Map<String, Value>, hide_without_file: bool) -> Result<VideoInput, Invalid> {
    let code = text(body, "code").map_err(|_| Invalid(ERR_INVALID_CODE))?.unwrap_or_default();
    if !is_code(&code) {
        return Err(Invalid(ERR_INVALID_CODE));
    }
    let audience = one_of(text(body, "audience").map_err(|_| Invalid(ERR_INVALID_AUDIENCE))?, AUDIENCES, ERR_INVALID_AUDIENCE)?;
    let group_key = one_of(text(body, "group_key").map_err(|_| Invalid(ERR_INVALID_GROUP))?, GROUPS, ERR_INVALID_GROUP)?;
    let sort_order = int(body, "sort_order", ERR_INVALID_ORDER)?.unwrap_or(0);
    if !(-100_000..=100_000).contains(&sort_order) {
        return Err(Invalid(ERR_INVALID_ORDER));
    }
    let start_here = match body.get("start_here") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(Invalid(ERR_INVALID_TEXT)),
    };
    let title_ar = text(body, "title_ar").map_err(|_| Invalid(ERR_INVALID_TITLE))?.unwrap_or_default();
    if !(TITLE_MIN_CHARS..=TITLE_MAX_CHARS).contains(&title_ar.chars().count()) {
        return Err(Invalid(ERR_INVALID_TITLE));
    }
    let title_en = bounded(text(body, "title_en").map_err(|_| Invalid(ERR_INVALID_TITLE))?, TITLE_MAX_CHARS, ERR_INVALID_TITLE)?;
    let summary_ar = bounded(text(body, "summary_ar")?, SUMMARY_MAX_CHARS, ERR_INVALID_TEXT)?;
    let summary_en = bounded(text(body, "summary_en")?, SUMMARY_MAX_CHARS, ERR_INVALID_TEXT)?;
    let keywords = bounded(text(body, "keywords")?, KEYWORDS_MAX_CHARS, ERR_INVALID_TEXT)?.unwrap_or_default();
    let staff_note = bounded(text(body, "staff_note")?, NOTE_MAX_CHARS, ERR_INVALID_TEXT)?;
    let file_key = match text(body, "file_key").map_err(|_| Invalid(ERR_INVALID_FILE_KEY))? {
        None => None,
        Some(raw) => Some(parse_file_key(&raw).ok_or(Invalid(ERR_INVALID_FILE_KEY))?),
    };
    let orientation = match text(body, "orientation").map_err(|_| Invalid(ERR_INVALID_ORIENTATION))? {
        None => "landscape".to_string(),
        v => one_of(v, ORIENTATIONS, ERR_INVALID_ORIENTATION)?,
    };
    let duration = int(body, "duration_seconds", ERR_INVALID_DURATION)?.ok_or(Invalid(ERR_INVALID_DURATION))?;
    if !(1..=MAX_DURATION_SECONDS as i64).contains(&duration) {
        return Err(Invalid(ERR_INVALID_DURATION));
    }
    let duration_seconds = duration as i32;
    let mut status = match text(body, "status").map_err(|_| Invalid(ERR_INVALID_STATUS))? {
        None => "hidden".to_string(),
        v => one_of(v, STATUSES, ERR_INVALID_STATUS)?,
    };
    if status == "published" && file_key.is_none() {
        if hide_without_file {
            status = "hidden".to_string();
        } else {
            return Err(Invalid(ERR_PUBLISHED_NEEDS_FILE));
        }
    }
    let screens = screens(body, duration_seconds)?;
    Ok(VideoInput {
        code,
        audience,
        group_key,
        sort_order: sort_order as i32,
        start_here,
        title_ar,
        title_en,
        summary_ar,
        summary_en,
        keywords,
        file_key,
        orientation,
        duration_seconds,
        status,
        staff_note,
        screens,
    })
}

fn screens(body: &Map<String, Value>, duration: i32) -> Result<Vec<Screen>, Invalid> {
    let items = match body.get("screens") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(Invalid(ERR_INVALID_SCREEN)),
    };
    if items.len() > MAX_SCREENS {
        return Err(Invalid(ERR_TOO_MANY_SCREENS));
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let obj = item.as_object().ok_or(Invalid(ERR_INVALID_SCREEN))?;
        let key = text(obj, "key").map_err(|_| Invalid(ERR_INVALID_SCREEN))?.unwrap_or_default();
        if !is_screen_key(&key) {
            return Err(Invalid(ERR_INVALID_SCREEN));
        }
        if !seen.insert(key.clone()) {
            return Err(Invalid(ERR_DUPLICATE_SCREEN));
        }
        let start = int(obj, "start", ERR_INVALID_START)?.unwrap_or(0);
        if start < 0 || start >= duration as i64 {
            return Err(Invalid(ERR_INVALID_START));
        }
        let order = int(obj, "order", ERR_INVALID_ORDER)?.unwrap_or(((i + 1) * 10) as i64);
        if !(-100_000..=100_000).contains(&order) {
            return Err(Invalid(ERR_INVALID_ORDER));
        }
        out.push(Screen { key, start: start as i32, order: order as i32 });
    }
    Ok(out)
}

/// A video as a signed-in user receives it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct UserVideo {
    pub id: Uuid,
    pub code: String,
    pub audience: String,
    pub group_key: String,
    pub sort_order: i32,
    pub start_here: bool,
    pub title_ar: String,
    pub title_en: Option<String>,
    pub summary_ar: Option<String>,
    pub summary_en: Option<String>,
    pub keywords: String,
    pub orientation: String,
    pub duration_seconds: i32,
    pub watched: bool,
    /// Not sent: used to drop rows whose video file is missing.
    #[serde(skip)]
    pub file_key: String,
    #[sqlx(json)]
    pub screens: Vec<Screen>,
}

/// A row of the admin list.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct AdminVideo {
    pub id: Uuid,
    pub code: String,
    pub audience: String,
    pub group_key: String,
    pub sort_order: i32,
    pub start_here: bool,
    pub title_ar: String,
    pub title_en: Option<String>,
    pub summary_ar: Option<String>,
    pub summary_en: Option<String>,
    pub keywords: String,
    pub provider: String,
    pub file_key: Option<String>,
    /// Whether `<key>.mp4` / `<key>.vtt` are on the server (filled after
    /// the query, [`MediaDir::mark`]).
    #[sqlx(skip)]
    pub file_present: bool,
    #[sqlx(skip)]
    pub captions_present: bool,
    pub orientation: String,
    pub duration_seconds: i32,
    pub status: String,
    pub staff_note: Option<String>,
    pub watched_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub updated_by_name: Option<String>,
    #[sqlx(json)]
    pub screens: Vec<Screen>,
}

const SCREENS_JSON: &str = "COALESCE((SELECT json_agg(json_build_object('key', s.screen_key, 'start', s.start_seconds, \
     'order', s.sort_order) ORDER BY s.sort_order, s.screen_key) FROM help_video_screens s WHERE s.video_id = v.id), '[]'::json)";

/// Published rows with a file key whose audience is at or below `rank`, and
/// whose video file is on the server. With `user`, `watched` is hers;
/// without, false.
pub async fn list_for_rank(
    db: &sqlx::PgPool,
    media: &MediaDir,
    rank: i32,
    user: Option<Uuid>,
    only_public: bool,
) -> Result<Vec<UserVideo>, sqlx::Error> {
    let sql = format!(
        "SELECT v.id, v.code, v.audience, v.group_key, v.sort_order, v.start_here, v.title_ar, v.title_en, \
                v.summary_ar, v.summary_en, v.keywords, v.file_key, v.orientation, v.duration_seconds, \
                ($2::uuid IS NOT NULL AND EXISTS (SELECT 1 FROM help_video_views w WHERE w.video_id = v.id AND w.user_id = $2)) AS watched, \
                {SCREENS_JSON} AS screens \
         FROM help_videos v \
         WHERE v.status = 'published' AND v.file_key IS NOT NULL AND {RANK_SQL} <= $1 \
           AND (NOT $3 OR v.audience = 'public') \
         ORDER BY {RANK_SQL} DESC, v.group_key, v.sort_order, v.code"
    );
    let rows = sqlx::query_as::<_, UserVideo>(&sql)
        .bind(rank)
        .bind(user)
        .bind(only_public)
        .fetch_all(db)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        if media.has_video(&row.file_key).await {
            out.push(row);
        }
    }
    Ok(out)
}

/// The file key of a video a user of `rank` may see (published, with a
/// key, at or below her rank), or None. Callers answer None as if the row
/// did not exist; whether the file is on the server is checked apart.
pub async fn visible_to(db: &sqlx::PgPool, id: Uuid, rank: i32) -> Result<Option<String>, sqlx::Error> {
    let sql = format!(
        "SELECT v.file_key FROM help_videos v WHERE v.id = $1 AND v.status = 'published' \
         AND v.file_key IS NOT NULL AND {RANK_SQL} <= $2"
    );
    sqlx::query_scalar(&sql).bind(id).bind(rank).fetch_optional(db).await
}

/// The file key of any row (hidden ones too): the catalogue editors'
/// preview.
pub async fn file_key_of(db: &sqlx::PgPool, id: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar::<_, Option<String>>("SELECT file_key FROM help_videos WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await
        .map(Option::flatten)
}

pub async fn set_watched(db: &sqlx::PgPool, user: Uuid, video: Uuid, watched: bool) -> Result<(), sqlx::Error> {
    if watched {
        sqlx::query("INSERT INTO help_video_views (user_id, video_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(user)
            .bind(video)
            .execute(db)
            .await?;
    } else {
        sqlx::query("DELETE FROM help_video_views WHERE user_id = $1 AND video_id = $2")
            .bind(user)
            .bind(video)
            .execute(db)
            .await?;
    }
    Ok(())
}

fn admin_select(where_sql: &str) -> String {
    format!(
        "SELECT v.id, v.code, v.audience, v.group_key, v.sort_order, v.start_here, v.title_ar, v.title_en, \
                v.summary_ar, v.summary_en, v.keywords, v.provider, v.file_key, v.orientation, v.duration_seconds, \
                v.status, v.staff_note, \
                (SELECT COUNT(*) FROM help_video_views w WHERE w.video_id = v.id) AS watched_count, \
                v.created_at, v.updated_at, u.name AS updated_by_name, \
                {SCREENS_JSON} AS screens \
         FROM help_videos v LEFT JOIN users u ON u.id = v.updated_by \
         {where_sql}"
    )
}

pub async fn list_admin(db: &sqlx::PgPool) -> Result<Vec<AdminVideo>, sqlx::Error> {
    let sql = admin_select(&format!("ORDER BY {RANK_SQL}, v.group_key, v.sort_order, v.code"));
    sqlx::query_as::<_, AdminVideo>(&sql).fetch_all(db).await
}

pub async fn get_admin<'e, E>(conn: E, id: Uuid) -> Result<Option<AdminVideo>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let sql = admin_select("WHERE v.id = $1");
    sqlx::query_as::<_, AdminVideo>(&sql).bind(id).fetch_optional(conn).await
}

/// AF-066: a video of «من شاهدت ماذا»: published, with its file on the
/// server (what the videos page shows). `rank` is its audience's.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct WatchVideo {
    pub id: Uuid,
    pub code: String,
    pub audience: String,
    pub group_key: String,
    pub sort_order: i32,
    pub title_ar: String,
    pub title_en: Option<String>,
    #[sqlx(skip)]
    pub rank: i32,
    #[serde(skip)]
    pub file_key: String,
}

/// One mark: which video, and when it was set.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct WatchMark {
    pub video_id: Uuid,
    pub watched_at: DateTime<Utc>,
}

/// One person of «من شاهدت ماذا». `rank` is her role's
/// ([`crate::authz::help_video_rank`]): she may see the videos of `rank` and
/// below. `watched` holds only those (oldest first). No e-mail.
#[derive(Debug, Clone, Serialize)]
pub struct Watcher {
    pub id: Uuid,
    pub name: String,
    pub role: String,
    pub rank: i32,
    pub watched: Vec<WatchMark>,
}

/// `GET /api/admin/help-videos/watchers`. The totals per set are the
/// website's (one place): it counts `videos` of rank ≤ hers.
#[derive(Debug, Clone, Serialize)]
pub struct Watchers {
    pub videos: Vec<WatchVideo>,
    pub people: Vec<Watcher>,
}

#[derive(sqlx::FromRow)]
struct WatcherRow {
    id: Uuid,
    name: String,
    role: String,
}

#[derive(sqlx::FromRow)]
struct WatcherMarkRow {
    user_id: Uuid,
    video_id: Uuid,
    watched_at: DateTime<Utc>,
}

/// AF-066: who watched which help video, for the catalogue admin. Every
/// account whose role teaches, supervises or runs the platform
/// ([`crate::authz::HELP_WATCHER_ROLES_SQL`]), also those who watched
/// nothing; a طالبة's marks are never read. Only published videos whose file
/// is on the server and that she may see count, so "x of y" is true for her.
/// Three queries, whatever the number of people. Accounts are deleted for
/// good (`DELETE FROM users`, the marks go with them): there is no disabled
/// state to leave out.
pub async fn watchers(db: &sqlx::PgPool, media: &MediaDir) -> Result<Watchers, sqlx::Error> {
    let sql = format!(
        "SELECT v.id, v.code, v.audience, v.group_key, v.sort_order, v.title_ar, v.title_en, v.file_key \
         FROM help_videos v \
         WHERE v.status = 'published' AND v.file_key IS NOT NULL \
         ORDER BY {RANK_SQL} DESC, v.group_key, v.sort_order, v.code"
    );
    let mut videos = Vec::new();
    for mut v in sqlx::query_as::<_, WatchVideo>(&sql).fetch_all(db).await? {
        if media.has_video(&v.file_key).await {
            v.rank = audience_rank(&v.audience).unwrap_or(i32::MAX);
            videos.push(v);
        }
    }
    let people_sql = format!(
        "SELECT id, name, role::text AS role FROM users WHERE role::text IN {} ORDER BY name, id",
        crate::authz::HELP_WATCHER_ROLES_SQL
    );
    let rows = sqlx::query_as::<_, WatcherRow>(&people_sql).fetch_all(db).await?;
    let ids: Vec<Uuid> = videos.iter().map(|v| v.id).collect();
    let marks_sql = format!(
        "SELECT w.user_id, w.video_id, w.watched_at FROM help_video_views w JOIN users u ON u.id = w.user_id \
         WHERE u.role::text IN {} AND w.video_id = ANY($1) ORDER BY w.watched_at, w.video_id",
        crate::authz::HELP_WATCHER_ROLES_SQL
    );
    let marks = sqlx::query_as::<_, WatcherMarkRow>(&marks_sql).bind(&ids).fetch_all(db).await?;
    let rank_of: std::collections::HashMap<Uuid, i32> = videos.iter().map(|v| (v.id, v.rank)).collect();
    let mut people: Vec<Watcher> = rows
        .into_iter()
        .filter_map(|r| {
            let role = crate::authz::Role::parse(&r.role).filter(|role| crate::authz::help_watcher_role(*role))?;
            Some(Watcher { id: r.id, name: r.name, rank: crate::authz::help_video_rank(role), role: r.role, watched: Vec::new() })
        })
        .collect();
    let index: std::collections::HashMap<Uuid, usize> = people.iter().enumerate().map(|(i, p)| (p.id, i)).collect();
    for m in marks {
        let (Some(&i), Some(&rank)) = (index.get(&m.user_id), rank_of.get(&m.video_id)) else { continue };
        if rank <= people[i].rank {
            people[i].watched.push(WatchMark { video_id: m.video_id, watched_at: m.watched_at });
        }
    }
    Ok(Watchers { videos, people })
}

async fn get_admin_by_code(conn: &mut sqlx::PgConnection, code: &str) -> Result<Option<AdminVideo>, sqlx::Error> {
    let sql = admin_select("WHERE v.code = $1");
    sqlx::query_as::<_, AdminVideo>(&sql).bind(code).fetch_optional(conn).await
}

#[derive(Debug)]
pub enum HelpVideoError {
    NotFound,
    /// `409` with this code.
    Conflict(&'static str),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for HelpVideoError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

/// Who writes, for the audit row.
#[derive(Clone, Copy, Debug)]
pub struct Audited<'a> {
    pub who: crate::audit::Who<'a>,
    pub ip: Option<std::net::IpAddr>,
}

impl Audited<'_> {
    async fn record(&self, conn: &mut sqlx::PgConnection, id: Option<Uuid>, label: &str, details: Value) -> Result<(), sqlx::Error> {
        crate::audit::record(
            conn,
            self.who,
            crate::audit::Action::HelpVideoChanged,
            crate::audit::Target::help_video(id, label),
            details,
            self.ip,
        )
        .await
    }
}

/// What an audit row shows of a video.
fn audit_view(v: &AdminVideo) -> Value {
    serde_json::json!({
        "audience": v.audience,
        "group_key": v.group_key,
        "title_ar": v.title_ar,
        "status": v.status,
        "file_key": v.file_key,
        "screens": v.screens.len(),
    })
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    matches!(err, sqlx::Error::Database(db) if db.code().as_deref() == Some("23505"))
}

async fn write_screens(conn: &mut sqlx::PgConnection, id: Uuid, screens: &[Screen]) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM help_video_screens WHERE video_id = $1").bind(id).execute(&mut *conn).await?;
    for s in screens {
        sqlx::query("INSERT INTO help_video_screens (video_id, screen_key, start_seconds, sort_order) VALUES ($1, $2, $3, $4)")
            .bind(id)
            .bind(&s.key)
            .bind(s.start)
            .bind(s.order)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

async fn insert_row(conn: &mut sqlx::PgConnection, v: &VideoInput, by: Uuid) -> Result<Uuid, sqlx::Error> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO help_videos (code, audience, group_key, sort_order, start_here, title_ar, title_en, summary_ar, \
           summary_en, keywords, file_key, orientation, duration_seconds, status, staff_note, updated_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16) RETURNING id",
    )
    .bind(&v.code)
    .bind(&v.audience)
    .bind(&v.group_key)
    .bind(v.sort_order)
    .bind(v.start_here)
    .bind(&v.title_ar)
    .bind(&v.title_en)
    .bind(&v.summary_ar)
    .bind(&v.summary_en)
    .bind(&v.keywords)
    .bind(&v.file_key)
    .bind(&v.orientation)
    .bind(v.duration_seconds)
    .bind(&v.status)
    .bind(&v.staff_note)
    .bind(by)
    .fetch_one(&mut *conn)
    .await?;
    write_screens(conn, id, &v.screens).await?;
    Ok(id)
}

async fn update_row(conn: &mut sqlx::PgConnection, id: Uuid, v: &VideoInput, by: Uuid) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE help_videos SET code = $2, audience = $3, group_key = $4, sort_order = $5, start_here = $6, \
           title_ar = $7, title_en = $8, summary_ar = $9, summary_en = $10, keywords = $11, file_key = $12, \
           orientation = $13, duration_seconds = $14, status = $15, staff_note = $16, updated_at = NOW(), updated_by = $17 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(&v.code)
    .bind(&v.audience)
    .bind(&v.group_key)
    .bind(v.sort_order)
    .bind(v.start_here)
    .bind(&v.title_ar)
    .bind(&v.title_en)
    .bind(&v.summary_ar)
    .bind(&v.summary_en)
    .bind(&v.keywords)
    .bind(&v.file_key)
    .bind(&v.orientation)
    .bind(v.duration_seconds)
    .bind(&v.status)
    .bind(&v.staff_note)
    .bind(by)
    .execute(&mut *conn)
    .await?;
    if done.rows_affected() == 0 {
        return Ok(false);
    }
    write_screens(conn, id, &v.screens).await?;
    Ok(true)
}

/// The audience stored for a row (for the `public` rule), or None.
pub async fn stored_audience(db: &sqlx::PgPool, id: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT audience FROM help_videos WHERE id = $1").bind(id).fetch_optional(db).await
}

/// The codes among `codes` stored with audience `public`.
pub async fn public_codes(db: &sqlx::PgPool, codes: &[String]) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT code FROM help_videos WHERE audience = 'public' AND code = ANY($1)")
        .bind(codes)
        .fetch_all(db)
        .await
}

pub async fn create(db: &sqlx::PgPool, v: &VideoInput, by: Uuid, audited: Audited<'_>) -> Result<AdminVideo, HelpVideoError> {
    let mut tx = db.begin().await?;
    let id = match insert_row(&mut tx, v, by).await {
        Ok(id) => id,
        Err(e) if is_unique_violation(&e) => return Err(HelpVideoError::Conflict(ERR_DUPLICATE_CODE)),
        Err(e) => return Err(e.into()),
    };
    let row = get_admin(&mut *tx, id).await?.ok_or(HelpVideoError::NotFound)?;
    audited
        .record(&mut tx, Some(id), &row.code, serde_json::json!({"op": "created", "code": row.code, "to": audit_view(&row)}))
        .await?;
    tx.commit().await?;
    Ok(row)
}

pub async fn update(db: &sqlx::PgPool, id: Uuid, v: &VideoInput, by: Uuid, audited: Audited<'_>) -> Result<AdminVideo, HelpVideoError> {
    let mut tx = db.begin().await?;
    let before = get_admin(&mut *tx, id).await?.ok_or(HelpVideoError::NotFound)?;
    match update_row(&mut tx, id, v, by).await {
        Ok(true) => {}
        Ok(false) => return Err(HelpVideoError::NotFound),
        Err(e) if is_unique_violation(&e) => return Err(HelpVideoError::Conflict(ERR_DUPLICATE_CODE)),
        Err(e) => return Err(e.into()),
    }
    let row = get_admin(&mut *tx, id).await?.ok_or(HelpVideoError::NotFound)?;
    audited
        .record(
            &mut tx,
            Some(id),
            &row.code,
            serde_json::json!({"op": "updated", "code": row.code, "from": audit_view(&before), "to": audit_view(&row)}),
        )
        .await?;
    tx.commit().await?;
    Ok(row)
}

pub async fn delete(db: &sqlx::PgPool, id: Uuid, audited: Audited<'_>) -> Result<(), HelpVideoError> {
    let mut tx = db.begin().await?;
    let before = get_admin(&mut *tx, id).await?.ok_or(HelpVideoError::NotFound)?;
    sqlx::query("DELETE FROM help_videos WHERE id = $1").bind(id).execute(&mut *tx).await?;
    audited
        .record(&mut tx, None, &before.code, serde_json::json!({"op": "deleted", "code": before.code, "from": audit_view(&before)}))
        .await?;
    tx.commit().await?;
    Ok(())
}

/// What an import did, by code.
#[derive(Debug, Default, Serialize, PartialEq, Eq)]
pub struct ImportReport {
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub unchanged: Vec<String>,
    /// Imported hidden because they have no file key.
    pub without_file: Vec<String>,
    /// With a file key whose video file is not on the server (filled by the
    /// handler, which knows the videos directory).
    pub file_missing: Vec<String>,
}

fn same(row: &AdminVideo, v: &VideoInput) -> bool {
    row.audience == v.audience
        && row.group_key == v.group_key
        && row.sort_order == v.sort_order
        && row.start_here == v.start_here
        && row.title_ar == v.title_ar
        && row.title_en == v.title_en
        && row.summary_ar == v.summary_ar
        && row.summary_en == v.summary_en
        && row.keywords == v.keywords
        && row.file_key == v.file_key
        && row.orientation == v.orientation
        && row.duration_seconds == v.duration_seconds
        && row.status == v.status
        && row.staff_note == v.staff_note
        && {
            let mut a = row.screens.clone();
            let mut b = v.screens.clone();
            a.sort_by(|x, y| x.key.cmp(&y.key));
            b.sort_by(|x, y| x.key.cmp(&y.key));
            a == b
        }
}

/// Inserts or updates every video by code, in one transaction, and leaves
/// one audit row. Validation happened before; nothing is written if any
/// statement fails.
pub async fn import(db: &sqlx::PgPool, videos: &[VideoInput], by: Uuid, audited: Audited<'_>) -> Result<ImportReport, HelpVideoError> {
    let mut tx = db.begin().await?;
    let mut report = ImportReport::default();
    for v in videos {
        match get_admin_by_code(&mut tx, &v.code).await? {
            None => {
                insert_row(&mut tx, v, by).await?;
                report.created.push(v.code.clone());
            }
            Some(row) if same(&row, v) => report.unchanged.push(v.code.clone()),
            Some(row) => {
                update_row(&mut tx, row.id, v, by).await?;
                report.updated.push(v.code.clone());
            }
        }
        if v.file_key.is_none() {
            report.without_file.push(v.code.clone());
        }
    }
    audited
        .record(
            &mut tx,
            None,
            "import",
            serde_json::json!({
                "op": "imported",
                "created": report.created,
                "updated": report.updated,
                "unchanged": report.unchanged.len(),
                "without_file": report.without_file.len(),
            }),
        )
        .await?;
    tx.commit().await?;
    Ok(report)
}

/// The videos directory (`HELP_VIDEOS_DIR`). Paths are built only from a
/// valid [`is_file_key`], never from the request.
#[derive(Debug, Clone)]
pub struct MediaDir {
    root: std::path::PathBuf,
}

impl MediaDir {
    pub fn new(root: impl Into<std::path::PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn from_config(config: &crate::config::AppConfig) -> Self {
        Self::new(&config.help_videos_dir)
    }

    fn path(&self, key: &str, ext: &str) -> Option<std::path::PathBuf> {
        let (folder, name) = key.split_once('/')?;
        is_file_key(key).then(|| self.root.join(folder).join(format!("{name}.{ext}")))
    }

    /// `<key>.mp4`, when the key is valid.
    pub fn video_path(&self, key: &str) -> Option<std::path::PathBuf> {
        self.path(key, "mp4")
    }

    /// `<key>.vtt` (Arabic subtitles), when the key is valid.
    pub fn captions_path(&self, key: &str) -> Option<std::path::PathBuf> {
        self.path(key, "vtt")
    }

    async fn is_file(path: Option<std::path::PathBuf>) -> bool {
        match path {
            Some(p) => tokio::fs::metadata(p).await.map(|m| m.is_file()).unwrap_or(false),
            None => false,
        }
    }

    pub async fn has_video(&self, key: &str) -> bool {
        Self::is_file(self.video_path(key)).await
    }

    pub async fn has_captions(&self, key: &str) -> bool {
        Self::is_file(self.captions_path(key)).await
    }

    /// Fills `file_present` and `captions_present` of admin rows.
    pub async fn mark(&self, rows: &mut [AdminVideo]) {
        for row in rows.iter_mut() {
            if let Some(key) = row.file_key.clone() {
                row.file_present = self.has_video(&key).await;
                row.captions_present = self.has_captions(&key).await;
            }
        }
    }
}

/// Signed links to a video's files. A link names the video, the file kind,
/// the user it was made for (none for a `public` video reached without
/// signing in) and when it expires; the server checks the signature, the
/// expiry and, again, that this user may see this video. Until it expires a
/// link works for whoever holds it (like any bearer link), so it lives only
/// two hours and is made when the player opens, never put in the catalogue.
pub mod media {
    use base64::Engine;
    use uuid::Uuid;

    use crate::notifications::preferences::hmac_sha256;

    /// How long a link works.
    pub const TTL_SECONDS: i64 = 2 * 60 * 60;
    const KEY_LABEL: &[u8] = b"afifa-help-media-key-v1";
    const CONTEXT: &str = "afifa-help-media-v1";

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Kind {
        Video,
        Captions,
    }

    impl Kind {
        pub fn as_str(self) -> &'static str {
            match self {
                Kind::Video => "video",
                Kind::Captions => "captions",
            }
        }

        pub fn parse(s: &str) -> Option<Kind> {
            match s {
                "video" => Some(Kind::Video),
                "captions" => Some(Kind::Captions),
                _ => None,
            }
        }
    }

    fn signature(secret: &str, video: Uuid, kind: Kind, user: Option<Uuid>, expires: i64) -> String {
        let key = hmac_sha256(secret.as_bytes(), KEY_LABEL);
        let user = user.map(|u| u.to_string()).unwrap_or_else(|| "-".into());
        let msg = format!("{CONTEXT}|{video}|{}|{user}|{expires}", kind.as_str());
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hmac_sha256(&key, msg.as_bytes()))
    }

    /// The path and query of a link (same origin as the API).
    pub fn link(secret: &str, video: Uuid, kind: Kind, user: Option<Uuid>, expires: i64) -> String {
        let sig = signature(secret, video, kind, user, expires);
        let u = user.map(|u| format!("u={u}&")).unwrap_or_default();
        format!("/api/help/media/{video}/{}?{u}e={expires}&s={sig}", kind.as_str())
    }

    /// Whether `sig` is this link's signature and `expires` is still ahead
    /// of `now` (unix seconds).
    pub fn verify(secret: &str, video: Uuid, kind: Kind, user: Option<Uuid>, expires: i64, sig: &str, now: i64) -> bool {
        if expires <= now || expires > now + TTL_SECONDS + 60 {
            return false;
        }
        let expected = signature(secret, video, kind, user, expires);
        if expected.len() != sig.len() {
            return false;
        }
        expected.bytes().zip(sig.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Synthetic keys only; never a real video's file.
    const KEY: &str = "ST/test-video-01";

    #[test]
    fn file_keys() {
        for ok in [KEY, "P/a", "ABC/AF-033-P21-join-link-meet", "T/x_y-Z9"] {
            assert!(is_file_key(ok), "{ok}");
        }
        for bad in ["", "ST", "ST/", "/x", "st/x", "ABCD/x", "ST/../x", "ST/a/b", "ST/a.mp4", "ST/-x", "ST/a b", "..", "ST/..", "ST\\x"] {
            assert!(!is_file_key(bad), "{bad}");
        }
        assert_eq!(parse_file_key(" ST/test-video-01.mp4 ").as_deref(), Some(KEY));
        assert_eq!(parse_file_key("ST\\test-video-01").as_deref(), Some(KEY));
        assert_eq!(parse_file_key("../etc/passwd"), None);
        let dir = MediaDir::new("/srv/v");
        assert_eq!(dir.video_path(KEY), Some(std::path::Path::new("/srv/v").join("ST").join("test-video-01.mp4")));
        assert_eq!(dir.captions_path(KEY), Some(std::path::Path::new("/srv/v").join("ST").join("test-video-01.vtt")));
        assert_eq!(dir.video_path("ST/../x"), None);
    }

    #[test]
    fn media_links() {
        use media::{link, verify, Kind, TTL_SECONDS};
        let (secret, video, user, now) = ("secret-a", Uuid::new_v4(), Some(Uuid::new_v4()), 1_900_000_000);
        let exp = now + TTL_SECONDS;
        let l = link(secret, video, Kind::Video, user, exp);
        assert!(l.starts_with(&format!("/api/help/media/{video}/video?u={}&e={exp}&s=", user.unwrap())), "{l}");
        let sig = l.rsplit_once("s=").unwrap().1.to_string();
        assert!(verify(secret, video, Kind::Video, user, exp, &sig, now));
        // Another secret, video, kind, user or expiry; expired; too far ahead.
        assert!(!verify("secret-b", video, Kind::Video, user, exp, &sig, now));
        assert!(!verify(secret, Uuid::new_v4(), Kind::Video, user, exp, &sig, now));
        assert!(!verify(secret, video, Kind::Captions, user, exp, &sig, now));
        assert!(!verify(secret, video, Kind::Video, None, exp, &sig, now));
        assert!(!verify(secret, video, Kind::Video, user, exp + 1, &sig, now));
        assert!(!verify(secret, video, Kind::Video, user, exp, &sig, exp));
        let far = now + TTL_SECONDS * 10;
        let far_sig = link(secret, video, Kind::Video, user, far).rsplit_once("s=").unwrap().1.to_string();
        assert!(!verify(secret, video, Kind::Video, user, far, &far_sig, now));
        // A public link names no user.
        let p = link(secret, video, Kind::Captions, None, exp);
        assert!(!p.contains("u="), "{p}");
        let psig = p.rsplit_once("s=").unwrap().1.to_string();
        assert!(verify(secret, video, Kind::Captions, None, exp, &psig, now));
    }

    #[test]
    fn shapes() {
        for ok in ["ST03", "P21", "T01", "S08", "ABC123"] {
            assert!(is_code(ok), "{ok}");
        }
        for bad in ["", "st03", "ST3", "STAB03", "03", "ST03a"] {
            assert!(!is_code(bad), "{bad}");
        }
        for ok in ["home", "users#invite", "admin-settings#support", "setup-name"] {
            assert!(is_screen_key(ok), "{ok}");
        }
        for bad in ["", "Home", "users#", "#x", "a#b#c", "a b", "users/invite"] {
            assert!(!is_screen_key(bad), "{bad}");
        }
        assert_eq!(audience_rank("public"), Some(0));
        assert_eq!(audience_rank("staff"), Some(4));
        assert_eq!(audience_rank("admin"), None);
    }

    fn base() -> Map<String, Value> {
        json!({
            "code": "ST03", "audience": "student", "group_key": "series", "title_ar": "اختاري حلقتكِ",
            "duration_seconds": 88, "screens": [{"key": "choose-series", "start": 18, "order": 10}]
        })
        .as_object()
        .unwrap()
        .clone()
    }

    #[test]
    fn validation() {
        let v = validate(&base(), false).unwrap();
        assert_eq!(v.status, "hidden");
        assert_eq!(v.orientation, "landscape");
        assert_eq!(v.screens, vec![Screen { key: "choose-series".into(), start: 18, order: 10 }]);

        let with = |k: &str, val: Value| {
            let mut b = base();
            b.insert(k.into(), val);
            b
        };
        assert_eq!(validate(&with("audience", json!("admin")), false), Err(Invalid(ERR_INVALID_AUDIENCE)));
        assert_eq!(validate(&with("group_key", json!("x")), false), Err(Invalid(ERR_INVALID_GROUP)));
        assert_eq!(validate(&with("title_ar", json!("ا")), false), Err(Invalid(ERR_INVALID_TITLE)));
        assert_eq!(validate(&with("file_key", json!("../x")), false), Err(Invalid(ERR_INVALID_FILE_KEY)));
        assert_eq!(validate(&with("duration_seconds", json!(0)), false), Err(Invalid(ERR_INVALID_DURATION)));
        assert_eq!(validate(&with("status", json!("published")), false), Err(Invalid(ERR_PUBLISHED_NEEDS_FILE)));
        assert_eq!(validate(&with("status", json!("published")), true).unwrap().status, "hidden");
        let published = {
            let mut b = with("status", json!("published"));
            b.insert("file_key".into(), json!(format!("{KEY}.mp4")));
            b
        };
        let v = validate(&published, false).unwrap();
        assert_eq!((v.status.as_str(), v.file_key.as_deref()), ("published", Some(KEY)));

        let screens = |s: Value| with("screens", s);
        assert_eq!(validate(&screens(json!([{"key": "Bad Key"}])), false), Err(Invalid(ERR_INVALID_SCREEN)));
        assert_eq!(validate(&screens(json!([{"key": "home", "start": -1}])), false), Err(Invalid(ERR_INVALID_START)));
        assert_eq!(validate(&screens(json!([{"key": "home", "start": 88}])), false), Err(Invalid(ERR_INVALID_START)));
        assert_eq!(validate(&screens(json!([{"key": "home"}, {"key": "home"}])), false), Err(Invalid(ERR_DUPLICATE_SCREEN)));
        let many: Vec<Value> = (0..41).map(|i| json!({"key": format!("s{i}")})).collect();
        assert_eq!(validate(&screens(json!(many)), false), Err(Invalid(ERR_TOO_MANY_SCREENS)));
        // Order defaults to the position ×10.
        let v = validate(&screens(json!([{"key": "home"}, {"key": "users#invite", "start": 5}])), false).unwrap();
        assert_eq!(v.screens[1], Screen { key: "users#invite".into(), start: 5, order: 20 });
    }
}
