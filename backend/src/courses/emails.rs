// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024: the two e-mails of phase 1. The launch e-mail to an أميرة
//! (`course_launch`, R2, D21, D26) and a changed place to the students of a
//! حضوري series (`place_changed`, R5, D5). Templates: `notifications/templates.rs`.

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::config::AppConfig;
use crate::notifications::{enqueue_in_tx, format_session_time_dual, TemplateVars};

use super::Course;

const AR_MONTHS: [&str; 12] = [
    "يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو", "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر",
];
const AR_WEEKDAYS: [&str; 7] = ["الأحد", "الاثنين", "الثلاثاء", "الأربعاء", "الخميس", "الجمعة", "السبت"];
const EN_MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];
const EN_WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const FR_MONTHS: [&str; 12] = [
    "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre",
    "décembre",
];
const FR_WEEKDAYS: [&str; 7] = ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"];

fn arabic_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32(0x0660 + (c as u32 - '0' as u32)).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// A calendar date in words: «السبت ٩ يناير ٢٠٢٧».
pub fn format_date(d: NaiveDate, locale: &str) -> String {
    let wd = d.weekday().num_days_from_sunday() as usize;
    let m = (d.month() as usize).saturating_sub(1);
    match locale {
        "ar" => arabic_digits(&format!("{} {} {} {}", AR_WEEKDAYS[wd], d.day(), AR_MONTHS[m], d.year())),
        "fr" => format!("{} {} {} {}", FR_WEEKDAYS[wd], d.day(), FR_MONTHS[m], d.year()),
        _ => format!("{}, {} {} {}", EN_WEEKDAYS[wd], d.day(), EN_MONTHS[m], d.year()),
    }
}

/// The «أضيفي حلقاتك» page.
pub fn add_series_url(config: &AppConfig) -> String {
    format!("{}/my-series", config.app_base_url.trim_end_matches('/'))
}

/// AF-046: the «أضيفي حلقاتك» page at one course's block
/// (`/my-series?course=<id>`).
pub fn add_series_url_for(config: &AppConfig, course_id: Uuid) -> String {
    format!("{}?course={course_id}", add_series_url(config))
}

/// One launch e-mail to one أميرة, in the caller's transaction (after the
/// send was claimed).
pub async fn enqueue_launch(
    conn: &mut PgConnection,
    config: &AppConfig,
    course: &Course,
    teacher_id: Uuid,
) -> Result<(), sqlx::Error> {
    let row: Option<(String, String, String)> =
        sqlx::query_as("SELECT email, name, preferred_language FROM users WHERE id = $1")
            .bind(teacher_id)
            .fetch_optional(&mut *conn)
            .await?;
    let Some((email, name, locale)) = row else { return Ok(()) };
    let vars = TemplateVars::new()
        .with("name", name)
        .with("course_name", course.name_ar.clone())
        .with("academic_year", course.academic_year.clone())
        .with("last_day", format_date(course.last_day_to_add(), &locale))
        .with("add_url", add_series_url_for(config, course.id))
        // AF-046: «من العام السابق» only for a copied مقرر.
        .with("cloned", if course.cloned_from_id.is_some() { "yes" } else { "" });
    enqueue_in_tx(conn, config, "course_launch", &locale, &email, Some(teacher_id), vars).await
}

/// «الحلقة N» (or the title) for an e-mail.
pub fn session_label(title: Option<&str>, sequence_no: Option<i32>, locale: &str) -> String {
    if let Some(t) = title.map(str::trim).filter(|t| !t.is_empty()) {
        return match locale {
            "ar" => format!("«{t}»"),
            "fr" => format!("« {t} »"),
            _ => format!("\"{t}\""),
        };
    }
    match (locale, sequence_no) {
        ("ar", Some(n)) => arabic_digits(&format!("الحلقة {n}")),
        ("ar", None) => "الحلقة".to_string(),
        ("fr", Some(n)) => format!("La séance {n}"),
        ("fr", None) => "La séance".to_string(),
        (_, Some(n)) => format!("Session {n}"),
        (_, None) => "The session".to_string(),
    }
}

/// What changed place: one حلقة, or all the future ones.
pub enum PlaceScope {
    One {
        title: Option<String>,
        sequence_no: Option<i32>,
        scheduled_at: DateTime<Utc>,
    },
    AllFuture,
}

/// Fix pass 1 (finding 2): takes the throttled e-mail slot `key` when no
/// e-mail with that key went in the hour before `now` (and records `now`);
/// `false` otherwise. One statement, so two requests at once take it once.
pub async fn take_mail_slot(conn: &mut PgConnection, key: &str, now: DateTime<Utc>) -> Result<bool, sqlx::Error> {
    let got: Option<String> = sqlx::query_scalar(
        "INSERT INTO mail_throttle (throttle_key, last_at) VALUES ($1, $2) \
         ON CONFLICT (throttle_key) DO UPDATE SET last_at = EXCLUDED.last_at \
         WHERE mail_throttle.last_at <= EXCLUDED.last_at - interval '1 hour' \
         RETURNING throttle_key",
    )
    .bind(key)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(got.is_some())
}

/// Tells every approved student of the series the new place, in the
/// caller's transaction: an in-app entry per student and series that carries
/// the latest place, and an e-mail at most once an hour per student and
/// series (fix pass 1, finding 2). Answers the e-mails queued.
pub async fn enqueue_place_changed(
    conn: &mut PgConnection,
    config: &AppConfig,
    room_id: Uuid,
    place_name: &str,
    scope: &PlaceScope,
    now: DateTime<Utc>,
) -> Result<usize, sqlx::Error> {
    let (room_name, room_tz): (String, String) = sqlx::query_as("SELECT name, timezone FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_one(&mut *conn)
        .await?;
    let students: Vec<(Uuid, String, String, Option<String>)> = sqlx::query_as(
        "SELECT u.id, u.email, u.preferred_language, u.timezone FROM enrollments e \
         JOIN users u ON u.id = e.student_id WHERE e.room_id = $1 AND e.status = 'approved' ORDER BY u.id",
    )
    .bind(room_id)
    .fetch_all(&mut *conn)
    .await?;
    let app_url = format!("{}/rooms/{room_id}", config.app_base_url.trim_end_matches('/'));
    // AF-030 (plan 7.2 row 5): the join link as its own line.
    let link = crate::join_link::mail_link(&mut *conn, &config.public_base_url, room_id).await?;
    let mut payload = json!({
        "room_id": room_id, "room_name": room_name, "place_name": place_name, "timezone": room_tz,
        "scope": match scope { PlaceScope::One { .. } => "one", PlaceScope::AllFuture => "all" },
    });
    if let PlaceScope::One { title, sequence_no, scheduled_at } = scope {
        payload["title"] = json!(title);
        payload["sequence_no"] = json!(sequence_no);
        payload["scheduled_at"] = json!(scheduled_at);
    }
    let mut n = 0;
    for (id, email, locale, user_tz) in students {
        crate::in_app::notify_latest(
            conn,
            id,
            crate::in_app::KIND_PLACE_CHANGED,
            payload.clone(),
            &format!("place:{room_id}"),
            now,
        )
        .await?;
        if !take_mail_slot(conn, &format!("place_mail:{room_id}:{id}"), now).await? {
            continue;
        }
        let mut vars = TemplateVars::new()
            .with("room_name", room_name.clone())
            .with("place_name", place_name.to_string())
            .with("app_url", app_url.clone());
        match scope {
            PlaceScope::One { title, sequence_no, scheduled_at } => {
                vars = vars
                    .with("scope", "one")
                    .with("session_label", session_label(title.as_deref(), *sequence_no, &locale))
                    .with(
                        "session_time",
                        format_session_time_dual(*scheduled_at, &locale, &room_tz, user_tz.as_deref()),
                    );
            }
            PlaceScope::AllFuture => vars = vars.with("scope", "all"),
        }
        if let Some(link) = &link {
            vars = link.add_to(vars);
        }
        enqueue_in_tx(conn, config, "place_changed", &locale, &email, Some(id), vars).await?;
        n += 1;
    }
    Ok(n)
}

/// What changed in a series' timetable (fix pass 1, finding 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retimed {
    /// Staff moved its weekly slot (0 = Monday).
    Slot { weekday: i16, start_minute: i16 },
    /// The admin changed the course dates or breaks: weeks added, cancelled.
    Weeks { added: usize, cancelled: usize },
}

/// Fix pass 1 (finding 10): one summary e-mail (`series_retimed`, class
/// change) to every approved student of the series, in the caller's
/// transaction, never one per حلقة. Answers the e-mails queued.
pub async fn enqueue_series_retimed(
    conn: &mut PgConnection,
    config: &AppConfig,
    room_id: Uuid,
    what: Retimed,
    now: DateTime<Utc>,
) -> Result<usize, sqlx::Error> {
    let (room_name, room_tz, next_at): (String, String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT r.name, r.timezone, (SELECT MIN(s.scheduled_at) FROM sessions s WHERE s.room_id = r.id \
            AND s.status = 'scheduled'::session_status AND s.scheduled_at > $2) \
         FROM rooms r WHERE r.id = $1",
    )
    .bind(room_id)
    .bind(now)
    .fetch_one(&mut *conn)
    .await?;
    let students: Vec<(Uuid, String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT u.id, u.email, u.name, u.preferred_language, u.timezone FROM enrollments e \
         JOIN users u ON u.id = e.student_id WHERE e.room_id = $1 AND e.status = 'approved' ORDER BY u.id",
    )
    .bind(room_id)
    .fetch_all(&mut *conn)
    .await?;
    let app_url = format!("{}/rooms/{room_id}", config.app_base_url.trim_end_matches('/'));
    let link = crate::join_link::mail_link(&mut *conn, &config.public_base_url, room_id).await?;
    let n = students.len();
    for (id, email, name, locale, user_tz) in students {
        let mut vars = TemplateVars::new()
            .with("name", name)
            .with("room_name", room_name.clone())
            .with("app_url", app_url.clone());
        match what {
            Retimed::Slot { weekday, start_minute } => {
                let time = super::clock(start_minute);
                vars = vars
                    .with("change", "slot")
                    .with("weekday", weekday_name(weekday, &locale))
                    .with("time", if locale == "ar" { arabic_digits(&time) } else { time });
            }
            Retimed::Weeks { added, cancelled } => {
                let count = |n: usize| if locale == "ar" { arabic_digits(&n.to_string()) } else { n.to_string() };
                vars = vars.with("change", "weeks").with("added", count(added)).with("cancelled", count(cancelled));
            }
        }
        if let Some(at) = next_at {
            vars = vars.with("session_time", format_session_time_dual(at, &locale, &room_tz, user_tz.as_deref()));
        }
        if let Some(link) = &link {
            vars = link.add_to(vars);
        }
        enqueue_in_tx(conn, config, "series_retimed", &locale, &email, Some(id), vars).await?;
    }
    Ok(n)
}

/// A weekday of a series (0 = Monday) in words.
pub fn weekday_name(weekday: i16, locale: &str) -> &'static str {
    // EN/FR/AR arrays above start on Sunday.
    let i = ((weekday.clamp(0, 6) + 1) % 7) as usize;
    match locale {
        "ar" => AR_WEEKDAYS[i],
        "fr" => FR_WEEKDAYS[i],
        _ => EN_WEEKDAYS[i],
    }
}

/// Which confirmation (phase C, D12, D16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatMail {
    /// She subscribed to a series.
    Subscribed,
    /// She switched to it from another series.
    Switched,
}

impl SeatMail {
    pub fn template(self) -> &'static str {
        match self {
            SeatMail::Subscribed => "series_subscribed",
            SeatMail::Switched => "series_switched",
        }
    }
}

#[derive(sqlx::FromRow)]
struct SeatMailRow {
    email: String,
    name: String,
    preferred_language: String,
    user_tz: Option<String>,
    room_name: String,
    room_tz: String,
    teacher_name: String,
    delivery_mode: String,
    weekday: Option<i16>,
    place_name: Option<String>,
    institution_name: Option<String>,
    next_at: Option<DateTime<Utc>>,
}

/// Where a series meets, in words: «عن بُعد عبر منصة عفيفة», or the place and
/// the institution.
pub fn where_text(delivery_mode: &str, place: Option<&str>, institution: Option<&str>, locale: &str) -> String {
    if delivery_mode != super::DELIVERY_IN_PERSON {
        return match locale {
            "ar" => "عن بُعد عبر منصة عفيفة".to_string(),
            "fr" => "En ligne, sur Afifa".to_string(),
            _ => "Online, on Afifa".to_string(),
        };
    }
    match (place.filter(|p| !p.trim().is_empty()), institution.filter(|i| !i.trim().is_empty())) {
        (Some(p), Some(i)) => match locale {
            "ar" => format!("حضوري: {p} — {i}"),
            "fr" => format!("En présentiel : {p} — {i}"),
            _ => format!("In person: {p} — {i}"),
        },
        (Some(p), None) => match locale {
            "ar" => format!("حضوري: {p}"),
            "fr" => format!("En présentiel : {p}"),
            _ => format!("In person: {p}"),
        },
        _ => match locale {
            "ar" => "حضوري".to_string(),
            "fr" => "En présentiel".to_string(),
            _ => "In person".to_string(),
        },
    }
}

/// The confirmation of a seat to the student (`series_subscribed` or
/// `series_switched`), in the caller's transaction so that a refused seat
/// sends nothing. `left_room_id`: the series she left (a switch). Fix pass 1
/// (finding 2): an in-app entry every time; the e-mail at most once an hour
/// per student (a later one in that hour is not queued).
pub async fn enqueue_seat_mail(
    conn: &mut PgConnection,
    config: &AppConfig,
    kind: SeatMail,
    room_id: Uuid,
    student_id: Uuid,
    left_room_id: Option<Uuid>,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let row: Option<SeatMailRow> = sqlx::query_as(
        "SELECT u.email, u.name, u.preferred_language, u.timezone AS user_tz, r.name AS room_name, \
         r.timezone AS room_tz, t.name AS teacher_name, r.delivery_mode, r.series_weekday AS weekday, \
         p.name_ar AS place_name, i.name_ar AS institution_name, \
         (SELECT MIN(s.scheduled_at) FROM sessions s WHERE s.room_id = r.id \
            AND s.status = 'scheduled'::session_status AND s.scheduled_at >= $3) AS next_at \
         FROM users u, rooms r JOIN users t ON t.id = r.teacher_id \
         LEFT JOIN places p ON p.id = r.place_id \
         LEFT JOIN institutions i ON i.code = r.institution_code \
         WHERE u.id = $1 AND r.id = $2",
    )
    .bind(student_id)
    .bind(room_id)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else { return Ok(()) };
    let locale = row.preferred_language.as_str();
    let left_name: Option<String> = match left_room_id {
        Some(id) => sqlx::query_scalar("SELECT name FROM rooms WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?,
        None => None,
    };
    let mut vars = TemplateVars::new()
        .with("name", row.name.clone())
        .with("room_name", row.room_name.clone())
        .with("teacher_name", row.teacher_name.clone())
        .with(
            "where",
            where_text(&row.delivery_mode, row.place_name.as_deref(), row.institution_name.as_deref(), locale),
        )
        .with("app_url", format!("{}/rooms/{room_id}", config.app_base_url.trim_end_matches('/')));
    if let Some(day) = row.weekday {
        vars = vars.with("weekday", weekday_name(day, locale));
    }
    if let Some(at) = row.next_at {
        vars = vars.with("session_time", format_session_time_dual(at, locale, &row.room_tz, row.user_tz.as_deref()));
    }
    crate::in_app::notify(
        conn,
        student_id,
        crate::in_app::KIND_SERIES_SEAT,
        json!({
            "room_id": room_id, "room_name": row.room_name, "teacher_name": row.teacher_name,
            "change": match kind { SeatMail::Subscribed => "subscribed", SeatMail::Switched => "switched" },
            "left_room_name": left_name,
        }),
        None,
        now,
    )
    .await?;
    if let Some(n) = left_name {
        vars = vars.with("left_room_name", n);
    }
    // AF-030 (plan 7.2 row 5): she has the join link from the day she subscribes.
    if let Some(link) = crate::join_link::mail_link(&mut *conn, &config.public_base_url, room_id).await? {
        vars = link.add_to(vars);
    }
    if !take_mail_slot(conn, &format!("seat_mail:{student_id}"), now).await? {
        return Ok(());
    }
    enqueue_in_tx(conn, config, kind.template(), locale, &row.email, Some(student_id), vars).await
}

/// For tests and tools: the queued e-mails of a template to a user.
pub async fn queued_count(db: &PgPool, template_key: &str, user_id: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE template_key = $1 AND recipient_user_id = $2")
        .bind(template_key)
        .bind(user_id)
        .fetch_one(db)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_labels() {
        let d = NaiveDate::from_ymd_opt(2027, 1, 9).unwrap();
        assert_eq!(format_date(d, "ar"), "السبت ٩ يناير ٢٠٢٧");
        assert_eq!(format_date(d, "en"), "Saturday, 9 January 2027");
        assert_eq!(format_date(d, "fr"), "samedi 9 janvier 2027");
        assert_eq!(session_label(None, Some(3), "ar"), "الحلقة ٣");
        assert_eq!(session_label(Some("  "), Some(3), "en"), "Session 3");
        assert_eq!(session_label(Some("حلقة أنس"), Some(3), "ar"), "«حلقة أنس»");
    }

    #[test]
    fn weekdays_and_where() {
        assert_eq!(weekday_name(0, "ar"), "الاثنين");
        assert_eq!(weekday_name(6, "ar"), "الأحد");
        assert_eq!(weekday_name(6, "en"), "Sunday");
        assert_eq!(weekday_name(4, "fr"), "vendredi");
        assert_eq!(where_text("online", Some("x"), None, "ar"), "عن بُعد عبر منصة عفيفة");
        assert_eq!(where_text("in_person", Some("القاعة ١"), Some("جامعة"), "ar"), "حضوري: القاعة ١ — جامعة");
        assert_eq!(where_text("in_person", None, None, "en"), "In person");
    }
}
