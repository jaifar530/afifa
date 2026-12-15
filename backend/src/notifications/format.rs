// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use chrono::{DateTime, Datelike, Timelike, Utc};

use crate::timezone::{parse_tz, tz_city_label, validate_iana_timezone};

use super::surah_names::surah_name;

fn to_arabic_numerals(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32(0x0660 + (c as u32 - u8::from(b'0') as u32)).unwrap_or(c),
            _ => c,
        })
        .collect()
}

fn your_time_label(locale: &str) -> &'static str {
    match locale {
        "ar" => "بتوقيتك",
        "fr" => "votre heure",
        _ => "your time",
    }
}

const AR_WEEKDAYS: [&str; 7] = [
    "الأحد",
    "الإثنين",
    "الثلاثاء",
    "الأربعاء",
    "الخميس",
    "الجمعة",
    "السبت",
];

const AR_MONTHS: [&str; 12] = [
    "يناير",
    "فبراير",
    "مارس",
    "أبريل",
    "مايو",
    "يونيو",
    "يوليو",
    "أغسطس",
    "سبتمبر",
    "أكتوبر",
    "نوفمبر",
    "ديسمبر",
];

const EN_WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const EN_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

const FR_WEEKDAYS: [&str; 7] = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
const FR_MONTHS: [&str; 12] = [
    "janv.",
    "févr.",
    "mars",
    "avr.",
    "mai",
    "juin",
    "juil.",
    "août",
    "sept.",
    "oct.",
    "nov.",
    "déc.",
];

fn format_local_body(scheduled_at: DateTime<Utc>, locale: &str, display_tz: &str) -> String {
    let tz = parse_tz(display_tz);
    let local = scheduled_at.with_timezone(&tz);

    match locale {
        "ar" => {
            let weekday = AR_WEEKDAYS[local.weekday().num_days_from_sunday() as usize];
            let month = AR_MONTHS[(local.month() as usize).saturating_sub(1)];
            let hour = local.hour();
            let minute = local.minute();
            let (h12, period) = if hour == 0 {
                (12, "ص")
            } else if hour < 12 {
                (hour, "ص")
            } else if hour == 12 {
                (12, "م")
            } else {
                (hour - 12, "م")
            };
            let time = format!("{h12}:{minute:02} {period}");
            let body = format!("{weekday} {} {month}، {time}", local.day());
            to_arabic_numerals(&body)
        }
        "fr" => {
            let weekday = FR_WEEKDAYS[local.weekday().num_days_from_sunday() as usize];
            let month = FR_MONTHS[(local.month() as usize).saturating_sub(1)];
            format!(
                "{weekday} {} {month}, {:02}:{:02}",
                local.day(),
                local.hour(),
                local.minute()
            )
        }
        _ => {
            let weekday = EN_WEEKDAYS[local.weekday().num_days_from_sunday() as usize];
            let month = EN_MONTHS[(local.month() as usize).saturating_sub(1)];
            let hour = local.hour();
            let minute = local.minute();
            let (h12, period) = if hour == 0 {
                (12, "AM")
            } else if hour < 12 {
                (hour, "AM")
            } else if hour == 12 {
                (12, "PM")
            } else {
                (hour - 12, "PM")
            };
            format!("{weekday} {} {month}, {h12}:{minute:02} {period}", local.day())
        }
    }
}

/// AF-036: the time of day only, in `tz` (`٧:٣٠ م`, `7:30 PM`, `19:30`).
pub fn format_clock(at: DateTime<Utc>, locale: &str, tz: chrono_tz::Tz) -> String {
    let local = at.with_timezone(&tz);
    let (hour, minute) = (local.hour(), local.minute());
    let h12 = match hour % 12 {
        0 => 12,
        h => h,
    };
    match locale {
        "fr" => format!("{hour:02}:{minute:02}"),
        "en" => format!("{h12}:{minute:02} {}", if hour < 12 { "AM" } else { "PM" }),
        _ => to_arabic_numerals(&format!("{h12}:{minute:02} {}", if hour < 12 { "ص" } else { "م" })),
    }
}

/// AF-036: a day further than tomorrow, for a reminder subject («الثلاثاء ٧
/// مايو», "on Tue 7 May", "le mar. 7 mai").
pub fn format_day(at: DateTime<Utc>, locale: &str, tz: chrono_tz::Tz) -> String {
    let local = at.with_timezone(&tz);
    let wd = local.weekday().num_days_from_sunday() as usize;
    let month = (local.month() as usize).saturating_sub(1);
    match locale {
        "fr" => format!("le {} {} {}", FR_WEEKDAYS[wd], local.day(), FR_MONTHS[month]),
        "en" => format!("on {} {} {}", EN_WEEKDAYS[wd], local.day(), EN_MONTHS[month]),
        _ => to_arabic_numerals(&format!("{} {} {}", AR_WEEKDAYS[wd], local.day(), AR_MONTHS[month])),
    }
}

pub fn format_session_time(
    scheduled_at: DateTime<Utc>,
    locale: &str,
    display_tz: &str,
) -> String {
    let body = format_local_body(scheduled_at, locale, display_tz);
    let zone = tz_city_label(locale, display_tz);
    format!("{body} ({zone})")
}

/// Room time labeled with city; when `user_tz` differs, appends the recipient's local time.
pub fn format_session_time_dual(
    scheduled_at: DateTime<Utc>,
    locale: &str,
    room_tz: &str,
    user_tz: Option<&str>,
) -> String {
    let room = format_session_time(scheduled_at, locale, room_tz);
    let Some(utz) = user_tz.and_then(validate_iana_timezone) else {
        return room;
    };
    if utz == room_tz.trim() {
        return room;
    }
    let user_body = format_local_body(scheduled_at, locale, utz);
    format!("{room} · {user_body} ({})", your_time_label(locale))
}

pub fn format_count(n: usize, locale: &str) -> String {
    let s = n.to_string();
    if locale == "ar" {
        to_arabic_numerals(&s)
    } else {
        s
    }
}

/// AF-036 (fix pass 1): «n minutes» as a reader says it, for the stage B
/// subject. Arabic: «دقيقة واحدة» (1), «دقيقتين» (2), «n دقائق» (3 to 10),
/// «n دقيقة» otherwise, with Arabic digits; English and French: "1 minute",
/// "n minutes".
pub fn minutes_phrase(n: usize, locale: &str) -> String {
    match (locale, n) {
        ("ar", 1) => "دقيقة واحدة".to_string(),
        ("ar", 2) => "دقيقتين".to_string(),
        ("ar", 3..=10) => format!("{} دقائق", format_count(n, locale)),
        ("ar", _) => format!("{} دقيقة", format_count(n, locale)),
        (_, 1) => "1 minute".to_string(),
        (_, _) => format!("{n} minutes"),
    }
}

/// AF-036: «n students» for the أميرة's stage A subject. Arabic: «لا طالبات»
/// (0), «طالبة واحدة» (1), «طالبتان» (2), «n طالبات» (3 to 10), «n طالبة»
/// otherwise, with Arabic digits; English "1 student" / "n students", French
/// "1 étudiante" / "n étudiantes".
pub fn students_phrase(n: usize, locale: &str) -> String {
    match (locale, n) {
        ("ar", 0) => "لا طالبات".to_string(),
        ("ar", 1) => "طالبة واحدة".to_string(),
        ("ar", 2) => "طالبتان".to_string(),
        ("ar", 3..=10) => format!("{} طالبات", format_count(n, locale)),
        ("ar", _) => format!("{} طالبة", format_count(n, locale)),
        ("fr", 1) => "1 étudiante".to_string(),
        ("fr", _) => format!("{n} étudiantes"),
        (_, 1) => "1 student".to_string(),
        (_, _) => format!("{n} students"),
    }
}

/// The name of a role (`users.role`) in an e-mail. AF-031 (plan 3.6): the
/// admin is «مدير النظام» (no longer «الإدارة», which stays the collective
/// word in sentences), platform staff «مشرفة المنصة», the supervisor
/// «مشرفة الأميرات»: the bare «المشرفة» names no role.
pub fn role_label(role: &str, locale: &str) -> String {
    match (locale, role) {
        ("ar", "student") => "الطالبة".to_string(),
        ("ar", "teacher") => "الأميرة".to_string(),
        ("ar", "admin") => "مدير النظام".to_string(),
        ("ar", "platform_staff") => "مشرفة المنصة".to_string(),
        ("ar", "supervisor") => "مشرفة الأميرات".to_string(),
        ("fr", "student") => "Étudiant".to_string(),
        ("fr", "teacher") => "Enseignant".to_string(),
        ("fr", "admin") => "Super administrateur".to_string(),
        ("fr", "platform_staff") => "Équipe de la plateforme".to_string(),
        ("fr", "supervisor") => "Superviseure des enseignantes".to_string(),
        (_, "student") => "Student".to_string(),
        (_, "teacher") => "Teacher".to_string(),
        (_, "admin") => "Super admin".to_string(),
        (_, "platform_staff") => "Platform staff".to_string(),
        (_, "supervisor") => "Teachers' supervisor".to_string(),
        _ => role.to_string(),
    }
}

pub fn grade_label(grade: &str, locale: &str) -> String {
    match (locale, grade) {
        ("ar", "excellent") => "ممتاز".to_string(),
        ("ar", "good") => "جيد".to_string(),
        ("ar", "needs_work") => "يحتاج تحسين".to_string(),
        ("ar", "weak") => "ضعيف".to_string(),
        ("fr", "excellent") => "Excellent".to_string(),
        ("fr", "good") => "Bien".to_string(),
        ("fr", "needs_work") => "À améliorer".to_string(),
        ("fr", "weak") => "Faible".to_string(),
        (_, "excellent") => "Excellent".to_string(),
        (_, "good") => "Good".to_string(),
        (_, "needs_work") => "Needs work".to_string(),
        (_, "weak") => "Weak".to_string(),
        _ => grade.to_string(),
    }
}

/// Localized label for `error_category` enum values (matches frontend `error.*` keys).
pub fn error_category_label(category: &str, locale: &str) -> String {
    match (locale, category) {
        ("ar", "harf") => "حرف".to_string(),
        ("ar", "haraka") => "حركة".to_string(),
        ("ar", "kalima") => "كلمة".to_string(),
        ("ar", "waqf_qabih") => "وقف قبيح".to_string(),
        ("ar", "makharij") => "مخارج".to_string(),
        ("ar", "sifat") => "صفات".to_string(),
        ("ar", "tafkhim") => "تفخيم/ترقيق".to_string(),
        ("ar", "madd") => "مدّ".to_string(),
        ("ar", "ghunnah") => "غنّة".to_string(),
        ("ar", "noon_sakin") => "نون ساكنة".to_string(),
        ("ar", "meem_sakin") => "ميم ساكنة".to_string(),
        ("ar", "waqf_ibtida") => "وقف/ابتداء".to_string(),
        ("ar", "shadda") => "شدّة".to_string(),
        ("ar", "other") => "أخرى".to_string(),
        ("fr", "harf") => "Lettre".to_string(),
        ("fr", "haraka") => "Voyelle".to_string(),
        ("fr", "kalima") => "Mot".to_string(),
        ("fr", "waqf_qabih") => "Arrêt interdit".to_string(),
        ("fr", "makharij") => "Articulation".to_string(),
        ("fr", "sifat") => "Caractéristiques".to_string(),
        ("fr", "tafkhim") => "Lourd/léger".to_string(),
        ("fr", "madd") => "Allongement".to_string(),
        ("fr", "ghunnah") => "Nasalisation".to_string(),
        ("fr", "noon_sakin") => "Règles noun".to_string(),
        ("fr", "meem_sakin") => "Règles mim".to_string(),
        ("fr", "waqf_ibtida") => "Arrêt/reprise".to_string(),
        ("fr", "shadda") => "Accentuation".to_string(),
        ("fr", "other") => "Autre".to_string(),
        (_, "harf") => "Letter".to_string(),
        (_, "haraka") => "Vowel".to_string(),
        (_, "kalima") => "Word".to_string(),
        (_, "waqf_qabih") => "Bad stop".to_string(),
        (_, "makharij") => "Articulation".to_string(),
        (_, "sifat") => "Characteristics".to_string(),
        (_, "tafkhim") => "Heavy/light".to_string(),
        (_, "madd") => "Elongation".to_string(),
        (_, "ghunnah") => "Nasalization".to_string(),
        (_, "noon_sakin") => "Noon rules".to_string(),
        (_, "meem_sakin") => "Meem rules".to_string(),
        (_, "waqf_ibtida") => "Stop/start".to_string(),
        (_, "shadda") => "Emphasis".to_string(),
        (_, "other") => "Other".to_string(),
        _ => category.to_string(),
    }
}

/// Format top error categories like `"مدّ (2)، غنّة (1)"`.
pub fn corrections_summary_line(categories: &[(String, i64)], locale: &str) -> String {
    let sep = if locale == "ar" { "، " } else { ", " };
    categories
        .iter()
        .map(|(cat, n)| {
            format!(
                "{} ({})",
                error_category_label(cat, locale),
                format_count(*n as usize, locale)
            )
        })
        .collect::<Vec<_>>()
        .join(sep)
}

pub fn recitation_ref(surah: i32, ayah_start: i32, ayah_end: i32, locale: &str) -> String {
    let name = surah_name(surah, locale);
    match locale {
        "ar" => {
            let range = if ayah_start == ayah_end {
                to_arabic_numerals(&ayah_start.to_string())
            } else {
                format!(
                    "{}–{}",
                    to_arabic_numerals(&ayah_start.to_string()),
                    to_arabic_numerals(&ayah_end.to_string())
                )
            };
            format!("سورة {name} {range}")
        }
        _ => {
            if ayah_start == ayah_end {
                format!("{name} {ayah_start}")
            } else {
                format!("{name} {ayah_start}–{ayah_end}")
            }
        }
    }
}

/// AF-031 (plan 3.6): the words of the «مشرف» family in `text` that name no
/// role. Two roles share the word, so a user-visible string says
/// «مشرفة الأميرات» or «مشرفة المنصة» (also «مشرفاتُ المنصة»); only the
/// possessive («مشرفتكِ», «مشرفتها»: the one of this أميرة) may stand alone.
/// Tashkeel is ignored.
#[cfg(test)]
pub(crate) fn bare_supervisor_words(text: &str) -> Vec<String> {
    // The stem, escaped so that the scan below does not read this line.
    const STEM: &str = "\u{645}\u{634}\u{631}\u{641}";
    const ROLE_NAMES: [&str; 2] = ["الأميرات", "المنصة"];
    const POSSESSIVE: [&str; 8] = ["ك", "كِ", "ها", "ي", "كم", "كن", "نا", "هم"];
    let plain: String = text
        .chars()
        .filter(|c| !matches!(*c, '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}'))
        .collect();
    let letter = |c: char| matches!(c, '\u{0621}'..='\u{064A}' | '\u{0671}'..='\u{06D3}');
    // Byte ranges of the Arabic words.
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (i, c) in plain.char_indices() {
        match (letter(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                words.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        words.push((s, plain.len()));
    }
    let mut bare = Vec::new();
    for (n, &(s, e)) in words.iter().enumerate() {
        let word = &plain[s..e];
        let Some(at) = word.find(STEM) else { continue };
        let rest = &word[at + STEM.len()..];
        if rest.strip_prefix('ت').is_some_and(|suffix| POSSESSIVE.contains(&suffix)) {
            continue;
        }
        let named = words.get(n + 1).is_some_and(|&(ns, ne)| {
            plain[e..ns].chars().all(char::is_whitespace) && ROLE_NAMES.contains(&&plain[ns..ne])
        });
        if !named {
            bare.push(word.to_string());
        }
    }
    bare
}

#[cfg(test)]
mod wording_tests {
    use super::{bare_supervisor_words, role_label};

    #[test]
    fn bare_supervisor_words_are_found() {
        for bare in [
            "تُخرج المشرفةُ أو الإدارةُ الطالبةَ",
            "بلا مشرفة",
            "المشرفات",
            "تواصلي مع المشرف",
            "المشرفة، الأميرات",
            "مشرفة الحلقة",
            "للمشرفة",
        ] {
            assert!(!bare_supervisor_words(bare).is_empty(), "{bare}");
        }
        for named in [
            "تُخرج مشرفةُ الأميرات أو الإدارةُ الطالبةَ",
            "بصفة مشرفة المنصة، تتابعين",
            "مشرفاتُ المنصة",
            "للمشرفة الأميرات",
            "تواصلي مع مشرفتكِ",
            "تُبلَّغ مشرفتك صباح اليوم التالي.",
            "أبلغنا مشرفتها",
            "الإشراف والإدارة",
            "",
        ] {
            assert_eq!(bare_supervisor_words(named), Vec::<String>::new(), "{named}");
        }
    }

    /// Plan 3.6: every role label names its role in full.
    #[test]
    fn role_labels_name_the_role_in_full() {
        for role in crate::authz::Role::ALL {
            for locale in ["ar", "en", "fr"] {
                let label = role_label(role.key(), locale);
                assert_eq!(bare_supervisor_words(&label), Vec::<String>::new(), "{role:?}/{locale}");
            }
        }
    }

    /// Plan 3.6: every user-visible Arabic string in the backend (every line
    /// of `src` outside comments and test modules: the error messages, the
    /// in-app notices, the e-mail texts) names the role in full.
    #[test]
    fn user_visible_strings_name_the_role_in_full() {
        fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    files(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut paths = Vec::new();
        files(&src, &mut paths);
        assert!(paths.len() > 100, "found only {} files", paths.len());
        let mut bad = Vec::new();
        let mut seen = 0;
        for path in &paths {
            let text = std::fs::read_to_string(path).unwrap();
            let lines: Vec<&str> = text.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                let t = line.trim();
                // A test module ends the production code of the file.
                if t == "#[cfg(test)]" && lines.get(i + 1).is_some_and(|l| l.trim().starts_with("mod ")) {
                    break;
                }
                if t.starts_with("//") || !t.contains("مشرف") {
                    continue;
                }
                seen += 1;
                let words = bare_supervisor_words(t);
                if !words.is_empty() {
                    bad.push(format!("{}:{}: {words:?}", path.display(), i + 1));
                }
            }
        }
        assert!(seen >= 5, "the scan saw only {seen} lines");
        assert!(bad.is_empty(), "bare «مشرفة» in user-visible strings:\n{}", bad.join("\n"));
    }
}

#[cfg(test)]
mod minutes_phrase_tests {
    use super::{minutes_phrase, students_phrase};

    #[test]
    fn arabic_counts_students_as_a_reader_says_them() {
        assert_eq!(students_phrase(0, "ar"), "لا طالبات");
        assert_eq!(students_phrase(1, "ar"), "طالبة واحدة");
        assert_eq!(students_phrase(2, "ar"), "طالبتان");
        assert_eq!(students_phrase(3, "ar"), "٣ طالبات");
        assert_eq!(students_phrase(10, "ar"), "١٠ طالبات");
        assert_eq!(students_phrase(11, "ar"), "١١ طالبة");
        assert_eq!(students_phrase(15, "ar"), "١٥ طالبة");
        assert_eq!(students_phrase(1, "en"), "1 student");
        assert_eq!(students_phrase(15, "en"), "15 students");
        assert_eq!(students_phrase(1, "fr"), "1 étudiante");
        assert_eq!(students_phrase(15, "fr"), "15 étudiantes");
    }

    #[test]
    fn arabic_counts_minutes_as_a_reader_says_them() {
        assert_eq!(minutes_phrase(1, "ar"), "دقيقة واحدة");
        assert_eq!(minutes_phrase(2, "ar"), "دقيقتين");
        assert_eq!(minutes_phrase(3, "ar"), "٣ دقائق");
        assert_eq!(minutes_phrase(9, "ar"), "٩ دقائق");
        assert_eq!(minutes_phrase(10, "ar"), "١٠ دقائق");
        assert_eq!(minutes_phrase(11, "ar"), "١١ دقيقة");
        assert_eq!(minutes_phrase(15, "ar"), "١٥ دقيقة");
    }

    #[test]
    fn english_and_french_say_minute_or_minutes() {
        assert_eq!(minutes_phrase(1, "en"), "1 minute");
        assert_eq!(minutes_phrase(2, "en"), "2 minutes");
        assert_eq!(minutes_phrase(15, "en"), "15 minutes");
        assert_eq!(minutes_phrase(1, "fr"), "1 minute");
        assert_eq!(minutes_phrase(10, "fr"), "10 minutes");
    }
}

#[cfg(test)]
mod role_label_tests {
    use super::role_label;

    /// AF-019 phase 3: Arabic role names; the keys stay. AF-031: the
    /// admin is «مدير النظام» / "Super admin" (plan 3.6).
    #[test]
    fn arabic_role_names() {
        assert_eq!(role_label("admin", "ar"), "مدير النظام");
        assert_eq!(role_label("teacher", "ar"), "الأميرة");
        assert_eq!(role_label("student", "ar"), "الطالبة");
        assert_eq!(role_label("admin", "en"), "Super admin");
        assert_eq!(role_label("admin", "fr"), "Super administrateur");
        assert_eq!(role_label("teacher", "en"), "Teacher");
        assert_eq!(role_label("student", "en"), "Student");
    }

    /// AF-019 phase 4: the supervisor (study 8), named in full since AF-031.
    #[test]
    fn supervisor_label() {
        assert_eq!(role_label("supervisor", "ar"), "مشرفة الأميرات");
        assert_eq!(role_label("supervisor", "en"), "Teachers' supervisor");
        assert_eq!(role_label("supervisor", "fr"), "Superviseure des enseignantes");
    }

    /// AF-031 (plan 3.6): platform staff, and every role has its own label.
    #[test]
    fn platform_staff_label() {
        assert_eq!(role_label("platform_staff", "ar"), "مشرفة المنصة");
        assert_eq!(role_label("platform_staff", "en"), "Platform staff");
        assert_eq!(role_label("platform_staff", "fr"), "Équipe de la plateforme");
        for locale in ["ar", "en", "fr"] {
            let mut labels: Vec<String> =
                crate::authz::Role::ALL.iter().map(|r| role_label(r.key(), locale)).collect();
            for (r, l) in crate::authz::Role::ALL.iter().zip(&labels) {
                assert_ne!(l, r.key(), "{locale}: {r:?} has no label");
            }
            labels.sort();
            labels.dedup();
            assert_eq!(labels.len(), crate::authz::Role::ALL.len(), "{locale}");
        }
    }
}
