// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024: the two e-mails of phase 1. The launch e-mail to an أميرة
//! (`course_launch`, R2, D21, D26) and a changed place to the students of a
//! حضوري series (`place_changed`, R5, D5). Templates: `notifications/templates.rs`.

use chrono::{DateTime, Datelike, NaiveDate, Utc};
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
        .with("add_url", add_series_url(config));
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

/// Tells every approved student of the series the new place (one e-mail
/// each), in the caller's transaction.
pub async fn enqueue_place_changed(
    conn: &mut PgConnection,
    config: &AppConfig,
    room_id: Uuid,
    place_name: &str,
    scope: &PlaceScope,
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
    let n = students.len();
    for (id, email, locale, user_tz) in students {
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
        enqueue_in_tx(conn, config, "place_changed", &locale, &email, Some(id), vars).await?;
    }
    Ok(n)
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
}
