// SPDX-License-Identifier: AGPL-3.0-or-later
//! Render every notification email to HTML files for visual review.
//!
//! ```bash
//! cargo run --example render_email_previews -- <out_dir> [locale...]
//! ```
//!
//! Writes `<out_dir>/<locale>/<template_key>.html` plus `index.html`, and
//! `<template_key>.txt` with the subject and plain-text part. Uses sample data only.

use chrono::{Duration, Utc};
use maqraa::notifications::{format_session_time, grade_label, recitation_ref, render, role_label, TemplateVars};

fn samples(locale: &str) -> Vec<(&'static str, TemplateVars)> {
    let base = "https://afifa.om";
    let ar = locale == "ar";
    let name = if ar { "فاطمة" } else { "Fatima" };
    let teacher = if ar { "مريم" } else { "Ms. Maryam" };
    let student = if ar { "عائشة" } else { "Aisha" };
    let room = if ar { "حلقة النور" } else { "Al-Nour circle" };
    let when = format_session_time(Utc::now() + Duration::hours(20), locale, "Asia/Muscat");
    let v = TemplateVars::new;

    vec![
        ("welcome_verify", v().with("name", name).with("verify_url", format!("{base}/verify-email/abc123"))),
        ("password_reset", v().with("name", name).with("reset_url", format!("{base}/reset-password/abc123"))),
        ("profile_completion_reminder", v().with("name", name).with("app_url", format!("{base}/profile/complete"))),
        ("first_session_guide", v().with("name", teacher)),
        ("halaqah_invite", v().with("teacher_name", teacher).with("halaqah_name", room).with("share_url", format!("{base}/s/abcd1234"))),
        ("staff_invite", v().with("app_url", format!("{base}/login"))),
        ("staff_invite__supervisor", v().with("app_url", format!("{base}/login")).with("staff_role", "supervisor")),
        ("enrollment_requested", v().with("name", teacher).with("student_name", student).with("room_name", room).with("app_url", format!("{base}/rooms/1"))),
        ("enrollment_approved", v().with("name", name).with("room_name", room).with("teacher_name", teacher).with("app_url", format!("{base}/rooms/1"))),
        ("enrollment_rejected", v().with("name", name).with("room_name", room).with("app_url", format!("{base}/rooms"))),
        ("enrollment_removed", v().with("name", name).with("room_name", room).with("app_url", format!("{base}/rooms"))),
        ("session_reminder", v().with("room_name", room).with("session_time", when.clone()).with("session_url", format!("{base}/sessions/1"))),
        ("teacher_session_nudge", v().with("room_name", room).with("session_time", when.clone()).with("room_url", format!("{base}/rooms/1"))),
        ("session_cancelled", v().with("session_title", if ar { "مراجعة جزء عمّ" } else { "Juz Amma review" }).with("room_name", room).with("session_time", when.clone()).with("app_url", format!("{base}/rooms/1"))),
        ("session_cancelled__untitled", v().with("session_title", "").with("room_name", room).with("session_time", when.clone()).with("app_url", format!("{base}/rooms/1"))),
        ("session_rescheduled", v().with("session_title", if ar { "مراجعة جزء عمّ" } else { "Juz Amma review" }).with("room_name", room).with("session_time", when.clone()).with("session_url", format!("{base}/sessions/1"))),
        ("session_summary", v().with("name", name).with("halaqah_name", room)
            .with("recited_line", recitation_ref(67, 1, 15, locale))
            .with("corrections_summary", if ar { "مدّ لازم (٢)، إخفاء (١)" } else { "Madd lazim (2), ikhfa (1)" })
            .with("grade_label", grade_label("good", locale))
            .with("next_target_line", recitation_ref(67, 16, 30, locale))
            .with("app_url", format!("{base}/students/1/progress"))),
        ("recitation_feedback", v().with("name", name).with("recitation_ref", recitation_ref(2, 1, 5, locale)).with("grade_label", grade_label("excellent", locale)).with("app_url", format!("{base}/recitations"))),
        ("setup_incomplete", v().with("teacher_name", teacher).with("halaqah_name", room).with("setup_url", format!("{base}/rooms/1/setup")).with("app_url", base)),
        ("share_nudge", v().with("teacher_name", teacher).with("halaqah_name", room).with("session_date", when.clone())
            .with("weekday", if ar { "الأحد" } else { "Sunday" })
            .with("share_url", format!("{base}/s/abcd1234")).with("room_url", format!("{base}/rooms/1"))
            .with("card_url", "").with("whatsapp_url", "https://wa.me/?text=...").with("app_url", base)),
        ("new_signup_digest", v().with("count", if ar { "٣" } else { "3" }).with("app_url", format!("{base}/users"))
            .with_list_lines(vec![
                format!("{name} — student@example.com — {} — {when}", role_label("student", locale)),
                format!("{teacher} — teacher@example.com — {} — {when}", role_label("teacher", locale)),
            ])),
        ("certificate_issued", v().with("name", name)
            .with("kind_label", maqraa::certificates::Kind::Memorization.label(locale))
            .with("achievement", if ar { "حفظ جزء عمّ" } else { "Juz Amma memorised" })
            .with("app_url", format!("{base}/certificates"))),
        ("certificate_issued__no_achievement", v().with("name", name)
            .with("kind_label", maqraa::certificates::Kind::Appreciation.label(locale))
            .with("app_url", format!("{base}/certificates"))),
        ("student_custom_message", v().with("name", name)
            .with("subject", if ar { "تذكير بموعد الاختبار" } else { "Exam reminder" })
            .with("message", if ar { "نذكّركم بأن اختبار الحفظ يوم الخميس.\n\nبالتوفيق للجميع." } else { "A reminder that the memorisation test is on Thursday.\n\nGood luck." })),
    ]
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("usage: render_email_previews <out_dir> [locale...]");
    let mut locales: Vec<String> = args.collect();
    if locales.is_empty() {
        locales = vec!["ar".into(), "en".into()];
    }
    let mut index = String::from("<!DOCTYPE html><meta charset=utf-8><title>Email previews</title><ul>");
    for locale in &locales {
        let dir = format!("{out}/{locale}");
        std::fs::create_dir_all(&dir).unwrap();
        for (key, vars) in samples(locale) {
            let template = key.split("__").next().unwrap();
            let r = render(template, locale, &vars);
            std::fs::write(format!("{dir}/{key}.html"), &r.html).unwrap();
            std::fs::write(format!("{dir}/{key}.txt"), format!("Subject: {}\n\n{}", r.subject, r.text)).unwrap();
            index.push_str(&format!("<li><a href=\"{locale}/{key}.html\">{locale} — {key}</a> — {}</li>", r.subject));
            if r.html.contains("{{") || r.subject.contains("{{") || r.text.contains("{{") {
                eprintln!("UNFILLED PLACEHOLDER: {locale}/{key}");
            }
        }
    }
    index.push_str("</ul>");
    std::fs::write(format!("{out}/index.html"), index).unwrap();
    println!("wrote previews to {out}");
}
