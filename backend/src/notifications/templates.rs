// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct TemplateVars {
    pub values: HashMap<String, String>,
    /// Extra body paragraphs appended after the intro (e.g. digest signup lines).
    pub list_lines: Vec<String>,
}

impl TemplateVars {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, key: &str, value: impl Into<String>) -> Self {
        self.values.insert(key.to_string(), value.into());
        self
    }

    pub fn with_list_lines(mut self, lines: Vec<String>) -> Self {
        self.list_lines = lines;
        self
    }
}

#[derive(Debug, Clone)]
pub struct RenderedEmail {
    pub subject: String,
    pub html: String,
    pub text: String,
}

fn normalize_locale(locale: &str) -> &str {
    match locale {
        "ar" | "en" | "fr" => locale,
        _ => "ar",
    }
}

/// Template variable set by the queue: `"false"` when the recipient has not
/// verified their address yet.
pub const EMAIL_VERIFIED_VAR: &str = "email_verified";

/// True when the email goes to an address that is not verified yet. Such
/// emails greet without the name, because the name was typed by whoever
/// signed up with that address (production behaves the same way).
pub fn recipient_unverified(vars: &TemplateVars) -> bool {
    vars.values.get(EMAIL_VERIFIED_VAR).map(String::as_str) == Some("false")
}

/// "Welcome, {{name}}" → "Welcome"; "مرحبًا {{name}}" → "مرحبًا";
/// "السلام عليكم …، {{name}}،" → "السلام عليكم …،".
fn without_name(template: &str) -> String {
    template
        .replace(", {{name}}", "")
        .replace("، {{name}}", "")
        .replace(" {{name}}", "")
        .replace("{{name}}", "")
}

/// A variable's value with line breaks turned into spaces (fix pass 1,
/// finding 5: no typed value adds a line to the subject or the text part).
fn one_line(value: &str) -> String {
    value.replace("\r\n", " ").replace(['\r', '\n'], " ")
}

/// Fills `{{key}}` with the variables **escaped for HTML** (fix pass 1,
/// finding 5): a name, title or place typed by a user never becomes markup.
/// The few parts that carry markup (the Meet link, the code box, buttons)
/// are built by the arms after escaping. The text part is made from the HTML
/// paragraphs by [`strip_tags`], and [`render`] turns the subject back into
/// plain text, so both show the value as typed.
fn substitute(template: &str, vars: &TemplateVars) -> String {
    let mut out = if recipient_unverified(vars) {
        without_name(template)
    } else {
        template.to_string()
    };
    for (key, value) in &vars.values {
        out = out.replace(&format!("{{{{{key}}}}}"), &html_escape_attr(&one_line(value)));
    }
    out
}

/// Undoes [`html_escape_attr`] and [`html_escape_body`] (`&amp;` last).
fn unescape(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// A subject made by [`substitute`], as plain text on one line.
fn plain_subject(subject: &str) -> String {
    one_line(&unescape(subject)).trim().to_string()
}

/// Public site URL used for the logo and footer links (same variable the email links use).
fn website_url() -> String {
    let base = std::env::var("APP_BASE_URL").unwrap_or_default();
    let base = base.trim().trim_end_matches('/');
    if base.is_empty() || base.contains("localhost") {
        "https://afifa.om/".to_string()
    } else {
        format!("{base}/")
    }
}

/// PNG, not SVG: Gmail and Outlook do not display SVG images.
fn logo_url() -> String {
    format!("{}logo-email.png", website_url())
}

fn html_escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Fix pass 1 (finding 5): text content is escaped like an attribute, quotes
/// included, so no value is ever markup whatever its place.
fn html_escape_body(value: &str) -> String {
    html_escape_attr(value)
}

fn message_to_html_paragraphs(message: &str) -> Vec<String> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return vec![];
    }

    trimmed
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|paragraph| {
            paragraph
                .lines()
                .map(html_escape_body)
                .collect::<Vec<_>>()
                .join("<br>")
        })
        .collect()
}

/// Plain-text version of a body paragraph: drops HTML tags, turns <br> into new lines.
fn strip_tags(html: &str) -> String {
    let html = html.replace("<br>", "\n");
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    unescape(&out).trim().to_string()
}

fn message_to_text_paragraphs(message: &str) -> Vec<String> {
    message
        .trim()
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

fn cta_fallback_copy(locale: &str) -> &'static str {
    match locale {
        "ar" => "إن لم يعمل الزر، انسخ الرابط التالي ولصقه في المتصفح:",
        "fr" => "Si le bouton ne fonctionne pas, copiez ce lien dans votre navigateur :",
        _ => "If the button doesn't work, copy and paste this link into your browser:",
    }
}

fn footer_copy(locale: &str) -> &'static str {
    match locale {
        "ar" => "عفيفة — منصة لتعليم القرآن الكريم",
        "fr" => "Afifa — plateforme d'enseignement du Coran",
        _ => "Afifa — Quran education platform",
    }
}

fn no_reply_copy(locale: &str) -> &'static str {
    match locale {
        "ar" => "هذه رسالة آلية، يُرجى عدم الرد عليها.",
        "fr" => "Ceci est un message automatique, merci de ne pas y répondre.",
        _ => "This is an automated message, please do not reply.",
    }
}

fn brand_name(locale: &str) -> &'static str {
    if locale == "ar" { "عفيفة" } else { "Afifa" }
}

/// AF-030 (plan 7.1): the fixed sentence of every message a student may use
/// to attend a حلقة (the website's `joinLink.always`).
pub fn join_sentence(locale: &str) -> &'static str {
    match locale {
        "ar" => "ادخلي إلى الحلقة من رابط عفيفة دائمًا: به يُسجَّل حضوركِ، ومنه تصلين إلى الغرفة أو إلى Google Meet أينما عُقدت الحلقة.",
        "fr" => "Rejoignez toujours par le lien Afifa : il enregistre votre présence et vous mène à la séance où qu'elle ait lieu, la salle Afifa ou Google Meet.",
        _ => "Always join through the Afifa link: it records your attendance and takes you to the session wherever it is held, the Afifa room or Google Meet.",
    }
}

/// AF-030: the join link of the series (`join_url`), when the sender gave it.
fn join_url(vars: &TemplateVars) -> Option<&str> {
    vars.values.get("join_url").map(|u| u.trim()).filter(|u| !u.is_empty())
}

/// AF-030: a حضوري series (`delivery` = `in_person`): its messages carry
/// the place, not the sentence (plan 7.1).
fn in_person_series(vars: &TemplateVars) -> bool {
    vars.values.get("delivery").map(String::as_str) == Some("in_person")
}

/// AF-030: the join link as its own line, «رابط الانضمام: …» to a student or
/// «رابط الانضمام لطالباتكِ: …» to the أميرة (plan 7.2 row 2). The link is
/// escaped like every value.
fn join_link_line(locale: &str, url: &str, for_teacher: bool) -> String {
    let label = match (locale, for_teacher) {
        ("ar", false) => "رابط الانضمام:",
        ("ar", true) => "رابط الانضمام لطالباتكِ:",
        ("fr", false) => "Lien d'accès :",
        ("fr", true) => "Lien d'accès pour vos étudiantes :",
        (_, false) => "Join link:",
        (_, true) => "Join link for your students:",
    };
    format!(
        "{label} <a href=\"{href}\" dir=\"ltr\" style=\"color:#00399E;word-break:break-all;\">{shown}</a>",
        href = html_escape_attr(&one_line(url)),
        shown = html_escape_body(&one_line(url)),
    )
}

/// AF-030 (plan 7.2 rows 4-5): the join link line and, for an online series,
/// the sentence; nothing when the sender gave no link.
fn student_join_paragraphs(locale: &str, vars: &TemplateVars) -> Vec<String> {
    let Some(url) = join_url(vars) else {
        return Vec::new();
    };
    let mut out = vec![join_link_line(locale, url, false)];
    if !in_person_series(vars) {
        out.push(join_sentence(locale).to_string());
    }
    out
}

fn email_layout(
    locale: &str,
    heading: &str,
    body_paragraphs: &[String],
    cta: Option<(&str, &str)>,
) -> (String, String) {
    let dir = if locale == "ar" { "rtl" } else { "ltr" };
    let lang = if locale == "ar" {
        "ar"
    } else if locale == "fr" {
        "fr"
    } else {
        "en"
    };
    let text_align = if locale == "ar" { "right" } else { "left" };
    let font_family = if locale == "ar" {
        "Tahoma, 'Segoe UI', Arial, sans-serif"
    } else {
        "system-ui, -apple-system, 'Segoe UI', sans-serif"
    };

    let body_html: String = body_paragraphs
        .iter()
        .map(|p| {
            format!(
                "<p style=\"margin:0 0 16px;font-size:16px;line-height:1.7;color:#1A1A1A;\
                 direction:{dir};text-align:{text_align};\">{p}</p>"
            )
        })
        .collect();

    let cta_html = cta.map(|(label, url)| {
        let fallback = cta_fallback_copy(locale);
        let href = html_escape_attr(url);
        format!(
            "<div style=\"margin:24px 0 32px;text-align:center;\">\
             <a href=\"{href}\" style=\"display:inline-block;background:#00399E;color:#FFFFFF;\
             text-decoration:none;font-size:16px;font-weight:600;padding:12px 24px;border-radius:8px;\">\
             {label}</a>\
             <p style=\"margin:24px 0 0;font-size:13px;line-height:1.6;color:#6B7280;\">{fallback}</p>\
             <p dir=\"ltr\" style=\"margin:8px 0 0;font-size:13px;line-height:1.6;color:#00399E;word-break:break-all;\
             direction:ltr;text-align:center;\">{shown}</p></div>",
            shown = html_escape_body(url),
        )
    }).unwrap_or_default();

    let cta_text = cta
        .map(|(label, url)| {
            format!(
                "\n\n{label}: {url}\n\n{} {url}",
                cta_fallback_copy(locale)
            )
        })
        .unwrap_or_default();

    let footer_label = footer_copy(locale);

    let html = format!(
        "<!DOCTYPE html><html dir=\"{dir}\" lang=\"{lang}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{heading}</title></head><body style=\"margin:0;padding:0;background:#F8F9FC;\
         font-family:{font_family};direction:{dir};\">\
         <table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" \
         style=\"background:#F8F9FC;padding:32px 16px;direction:{dir};\">\
         <tr><td align=\"center\">\
         <table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" \
         style=\"max-width:560px;background:#FFFFFF;border-radius:12px;box-shadow:0 2px 8px rgba(0,0,0,0.06);padding:32px 28px;direction:{dir};\">\
         <tr><td style=\"text-align:center;padding-bottom:24px;\">\
         <a href=\"{website_url}\" style=\"text-decoration:none;\">\
         <img src=\"{logo_url}\" alt=\"{brand}\" width=\"96\" height=\"96\" \
         style=\"display:block;margin:0 auto;width:96px;height:96px;border:0;\" />\
         </a></td></tr>\
         <tr><td dir=\"{dir}\" style=\"direction:{dir};text-align:{text_align};\">\
         <h1 style=\"margin:0 0 20px;font-size:22px;line-height:1.4;color:#1A1A1A;\
         direction:{dir};text-align:{text_align};\">{heading}</h1>\
         {body_html}\
         {cta_html}\
         </td></tr>\
         <tr><td style=\"padding-top:32px;border-top:1px solid #E5E7EB;\">\
         <p style=\"margin:0;font-size:13px;line-height:1.5;color:#6B7280;text-align:center;\">\
         <a href=\"{website_url}\" style=\"color:#00399E;text-decoration:none;\">{footer_label}</a>\
         </p>\
         <p style=\"margin:8px 0 0;font-size:12px;line-height:1.5;color:#9CA3AF;text-align:center;\">{no_reply}</p><!--afifa:prefs-->\
         </td></tr>\
         </table></td></tr></table></body></html>",
        website_url = website_url(),
        logo_url = logo_url(),
        brand = brand_name(locale),
        no_reply = no_reply_copy(locale),
    );

    let text_body: String = body_paragraphs
        .iter()
        .map(|p| strip_tags(p))
        .collect::<Vec<_>>()
        .join("\n\n");
    let text = format!(
        "{heading}\n\n{text_body}{cta_text}\n\n{footer_label}: {website_url}\n{no_reply}",
        heading = strip_tags(heading),
        website_url = website_url(),
        no_reply = no_reply_copy(locale),
    );

    (html, text)
}

fn render_custom_message(locale: &str, vars: &TemplateVars, sub: &dyn Fn(&str) -> String) -> RenderedEmail {
    let greeting = match locale {
        "ar" => "السلام عليكم ورحمة الله وبركاته، {{name}}،",
        "fr" => "Assalamou alaykoum {{name}},",
        _ => "Assalamu alaikum {{name}},",
    };
    // The subject is typed by the sender: escaped itself, then its `{{name}}`
    // filled (escaped) — HTML for the heading; plain for the subject line.
    let heading = vars
        .values
        .get("subject")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| sub(&html_escape_attr(s)))
        .unwrap_or_else(|| match locale {
            "ar" => "رسالة من عفيفة".to_string(),
            "fr" => "Message d'Afifa".to_string(),
            _ => "Message from Afifa".to_string(),
        });
    let subject = plain_subject(&heading);
    let message = vars.values.get("message").cloned().unwrap_or_default();

    let mut html_paragraphs = vec![sub(greeting)];
    html_paragraphs.extend(message_to_html_paragraphs(&message));

    let mut text_paragraphs = vec![strip_tags(&sub(greeting))];
    text_paragraphs.extend(message_to_text_paragraphs(&message));

    let (html, _) = email_layout(locale, &heading, &html_paragraphs, None);
    let text_body = text_paragraphs.join("\n\n");
    let text = format!(
        "{subject}\n\n{text_body}\n\n{footer_label}: {website_url}\n{no_reply}",
        footer_label = footer_copy(locale),
        website_url = website_url(),
        no_reply = no_reply_copy(locale),
    );

    RenderedEmail {
        subject,
        html,
        text,
    }
}

/// AF-036 (plan 13.3): the `session_reminder` of an online حلقة at a stage
/// (`stage` = `a`, hours before, or `b`, minutes before). Students: the
/// button «ادخلي إلى الحلقة» to the join link and AF-030's sentence. The
/// أميرة (`audience` = `teacher`): her stage A subject carries the number of
/// students (R7: it replaces the old nudge), the button «افتحي الحلقة» to the
/// same link (for her it leads to the start) and the link for her students.
/// Never a Meet address and never the mode (R8).
fn staged_session_reminder(locale: &str, vars: &TemplateVars, stage_b: bool) -> RenderedEmail {
    let sub = |s: &str| substitute(s, vars);
    let for_teacher = vars.values.get("audience").map(String::as_str) == Some("teacher");
    let subject = match (locale, stage_b, for_teacher) {
        ("ar", false, false) => "تذكير: حلقتكِ {{day}} الساعة {{time}}",
        ("ar", false, true) => "تذكير: حلقتكِ {{day}} الساعة {{time}}، {{students_phrase}}",
        ("ar", true, _) => "تبدأ حلقتكِ بعد {{minutes_phrase}}",
        ("fr", false, false) => "Rappel : votre séance {{day}} à {{time}}",
        ("fr", false, true) => "Rappel : votre séance {{day}} à {{time}}, {{students_phrase}}",
        ("fr", true, _) => "Votre séance commence dans {{minutes_phrase}}",
        (_, false, false) => "Reminder: your session {{day}} at {{time}}",
        (_, false, true) => "Reminder: your session {{day}} at {{time}}, {{students_phrase}}",
        (_, true, _) => "Your session starts in {{minutes_phrase}}",
    };
    let (heading, series, time, students, cta) = match (locale, for_teacher) {
        ("ar", t) => (
            "تذكير بالحلقة",
            "حلقات «{{room_name}}»: {{session_title}}.",
            "الموعد: {{session_time}}.",
            "عدد الطالبات المسجَّلات: {{count}}.",
            if t { "افتحي الحلقة" } else { "ادخلي إلى الحلقة" },
        ),
        ("fr", t) => (
            "Rappel de séance",
            "Série « {{room_name}} » : {{session_title}}.",
            "Horaire : {{session_time}}.",
            "Étudiantes inscrites : {{count}}.",
            if t { "Ouvrir la séance" } else { "Rejoindre la séance" },
        ),
        (_, t) => (
            "Session reminder",
            "Series \"{{room_name}}\": {{session_title}}.",
            "Time: {{session_time}}.",
            "Students enrolled: {{count}}.",
            if t { "Open the session" } else { "Join the session" },
        ),
    };
    let mut paragraphs = vec![sub(series), sub(time)];
    let session_url = vars.values.get("session_url").cloned().unwrap_or_default();
    let button = match join_url(vars) {
        Some(url) if for_teacher => {
            paragraphs.push(sub(students));
            paragraphs.push(join_link_line(locale, url, true));
            url.to_string()
        }
        Some(url) => {
            paragraphs.push(join_sentence(locale).to_string());
            url.to_string()
        }
        None => session_url,
    };
    let (html, text) = email_layout(locale, heading, &paragraphs, Some((cta, &button)));
    RenderedEmail {
        subject: sub(subject),
        html,
        text,
    }
}

pub fn render(template_key: &str, locale: &str, vars: &TemplateVars) -> RenderedEmail {
    let mut rendered = render_arm(template_key, locale, vars);
    // Fix pass 1 (finding 5): whatever an arm built its subject from, the
    // subject is plain text on one line (the variables were escaped for the
    // HTML part).
    rendered.subject = plain_subject(&rendered.subject);
    rendered
}

fn render_arm(template_key: &str, locale: &str, vars: &TemplateVars) -> RenderedEmail {
    let locale = normalize_locale(locale);
    let sub = |s: &str| substitute(s, vars);

    match template_key {
        "welcome_verify" => {
            let (subject, heading, p1, p2, cta_label) = match locale {
                "ar" => (
                    "مرحبًا بك في عفيفة — فعِّل بريدك الإلكتروني",
                    "مرحبًا {{name}}",
                    "أهلًا بك في عفيفة. لتفعيل حسابك، يُرجى تأكيد بريدك الإلكتروني بالضغط على الزر أدناه.",
                    "هذا الرابط صالح لمدة ٢٤ ساعة. إن لم تنشئ هذا الحساب فتجاهل هذه الرسالة.",
                    "تفعيل البريد الإلكتروني",
                ),
                "fr" => (
                    "Bienvenue sur Afifa — vérifiez votre e-mail",
                    "Bienvenue, {{name}}",
                    "Bienvenue sur Afifa. Pour activer votre compte, veuillez confirmer votre e-mail à l'aide du bouton ci-dessous.",
                    "Ce lien est valable 24 heures. Si vous n'êtes pas à l'origine de cette inscription, ignorez cet e-mail.",
                    "Vérifier l'e-mail",
                ),
                _ => (
                    "Welcome to Afifa — verify your email",
                    "Welcome, {{name}}",
                    "Welcome to Afifa. To activate your account, please confirm your email using the button below.",
                    "This link is valid for 24 hours. If you didn't create this account, you can ignore this email.",
                    "Verify email",
                ),
            };
            let verify_url = vars.values.get("verify_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &[sub(p1), sub(p2)],
                Some((cta_label, &verify_url)),
            );
            RenderedEmail {
                subject: subject.to_string(),
                html,
                text,
            }
        }
        "password_reset" => {
            let (subject, heading, p1, p2, cta_label) = match locale {
                "ar" => (
                    "إعادة تعيين كلمة المرور",
                    "إعادة تعيين كلمة المرور",
                    "وصلنا طلب لإعادة تعيين كلمة مرور حسابك. اضغط الزر أدناه لتعيين كلمة مرور جديدة.",
                    "هذا الرابط صالح لمدة ساعة واحدة. إن لم تطلب ذلك فتجاهل هذه الرسالة وستبقى كلمة مرورك كما هي.",
                    "إعادة تعيين كلمة المرور",
                ),
                "fr" => (
                    "Réinitialiser votre mot de passe",
                    "Réinitialiser le mot de passe",
                    "Nous avons reçu une demande de réinitialisation de votre mot de passe. Utilisez le bouton ci-dessous pour en définir un nouveau.",
                    "Ce lien est valable 1 heure. Si vous n'êtes pas à l'origine de cette demande, ignorez cet e-mail — votre mot de passe reste inchangé.",
                    "Réinitialiser",
                ),
                _ => (
                    "Reset your password",
                    "Reset your password",
                    "We received a request to reset your account password. Use the button below to set a new one.",
                    "This link is valid for 1 hour. If you didn't request this, ignore this email — your password stays unchanged.",
                    "Reset password",
                ),
            };
            let reset_url = vars.values.get("reset_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &[sub(p1), sub(p2)],
                Some((cta_label, &reset_url)),
            );
            RenderedEmail {
                subject: subject.to_string(),
                html,
                text,
            }
        }
        "staff_invite" => {
            // AF-019 phase 2: the admin added this address as staff. No name
            // in it: the address was typed by the admin and is not verified.
            // Phase 4: `staff_role` = `supervisor` names that role; AF-031:
            // `platform_staff` too, each by its full name (plan 3.6).
            let staff_role = vars.values.get("staff_role").map(String::as_str);
            let supervisor = staff_role == Some("supervisor");
            let platform_staff = staff_role == Some("platform_staff");
            let (subject, heading, p1, p2, cta_label) = match locale {
                "ar" => (
                    "أضافتكِ إدارة عفيفة إلى المنصة",
                    "السلام عليكم ورحمة الله",
                    if platform_staff {
                        "أضافكِ مدير النظام إلى منصة عفيفة لتعليم القرآن الكريم بصفة مشرفة المنصة، تتابعين فيها العمل اليومي للمنصة: المستخدمات والحلقات والمقررات والشهادات والدعم."
                    } else if supervisor {
                        "أضافتكِ إدارة عفيفة إلى منصة تعليم القرآن الكريم بصفة مشرفة الأميرات، تتابعين فيها أميرات الحلقات اللاتي تُسندهنّ الإدارة إليكِ وطالباتهنّ."
                    } else {
                        "أضافتكِ إدارة عفيفة إلى منصة تعليم القرآن الكريم بصفة أميرة حلقات."
                    },
                    "لتسجيل الدخول اضغطي الزر أدناه واختاري حساب Google بالبريد الذي وصلتكِ عليه هذه الرسالة. إن لم تتوقعي هذه الرسالة فتجاهليها.",
                    "تسجيل الدخول",
                ),
                "fr" => (
                    "Vous avez été ajoutée à Afifa",
                    "Assalamou alaykoum",
                    if platform_staff {
                        "Le super administrateur d'Afifa vous a ajoutée à la plateforme en tant que membre de l'équipe de la plateforme : vous assurez son fonctionnement quotidien (utilisatrices, halaqat, cursus, certificats et assistance)."
                    } else if supervisor {
                        "L'administration d'Afifa vous a ajoutée à la plateforme en tant que superviseure des enseignantes : vous suivez les enseignantes que l'administration vous confie et leurs étudiantes."
                    } else {
                        "L'administration d'Afifa vous a ajoutée à la plateforme en tant qu'enseignante."
                    },
                    "Pour vous connecter, utilisez le bouton ci-dessous et choisissez le compte Google de l'adresse qui a reçu cet e-mail. Si vous n'attendiez pas ce message, ignorez-le.",
                    "Se connecter",
                ),
                _ => (
                    "You have been added to Afifa",
                    "Assalamu alaykum",
                    if platform_staff {
                        "The Afifa super admin has added you to the platform as platform staff: you run its daily operations (users, halaqat, courses, certificates and support)."
                    } else if supervisor {
                        "The Afifa administration has added you to the platform as a teachers' supervisor: you follow the teachers the administration assigns to you and their students."
                    } else {
                        "The Afifa administration has added you to the platform as a teacher."
                    },
                    "To sign in, use the button below and choose the Google account of the address this email was sent to. If you did not expect this message, you can ignore it.",
                    "Sign in",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &[sub(p1), sub(p2)],
                Some((cta_label, &app_url)),
            );
            RenderedEmail {
                subject: subject.to_string(),
                html,
                text,
            }
        }
        "university_email_code" => {
            // AF-024: the code that proves a student's university address.
            // Fixed text and the code only: the address was typed by the
            // account holder and is not verified, so no name or other
            // user-typed text goes into it. The code is never in the subject.
            let (subject, heading, p1, p2, p3) = match locale {
                "ar" => (
                    "رمز التحقق من بريدك الجامعي — عفيفة",
                    "رمز التحقق من البريد الجامعي",
                    "استخدمي الرمز التالي لتأكيد بريدك الجامعي في منصة عفيفة:",
                    "الرمز صالح لمدة ١٠ دقائق ولمرة واحدة فقط. لا تشاركيه مع أحد، فلن تطلبه منكِ إدارة عفيفة أبدًا.",
                    "إن لم تطلبي هذا الرمز فتجاهلي هذه الرسالة.",
                ),
                "fr" => (
                    "Code de vérification de votre e-mail universitaire — Afifa",
                    "Code de vérification de l'e-mail universitaire",
                    "Utilisez le code suivant pour confirmer votre adresse universitaire sur Afifa :",
                    "Ce code est valable 10 minutes et une seule fois. Ne le communiquez à personne : l'administration d'Afifa ne vous le demandera jamais.",
                    "Si vous n'avez pas demandé ce code, ignorez cet e-mail.",
                ),
                _ => (
                    "Your university e-mail verification code — Afifa",
                    "University e-mail verification code",
                    "Use the following code to confirm your university address on Afifa:",
                    "The code is valid for 10 minutes and can be used once. Do not share it with anyone: the Afifa administration will never ask you for it.",
                    "If you did not ask for this code, you can ignore this email.",
                ),
            };
            let code = html_escape_body(vars.values.get("code").map(String::as_str).unwrap_or_default());
            let code_box = format!(
                "<span dir=\"ltr\" style=\"display:inline-block;direction:ltr;unicode-bidi:isolate;                 font-family:'Courier New',monospace;font-size:30px;font-weight:700;letter-spacing:8px;                 color:#00399E;background:#EEF3FF;border-radius:8px;padding:10px 18px;\">{code}</span>"
            );
            let (html, text) = email_layout(
                locale,
                heading,
                &[p1.to_string(), code_box, p2.to_string(), p3.to_string()],
                None,
            );
            RenderedEmail {
                subject: subject.to_string(),
                html,
                text,
            }
        }
        "enrollment_approved" => {
            let (subject, heading, p1, p2, cta_label) = match locale {
                "ar" => (
                    "تم قبول انضمامكِ إلى حلقات «{{room_name}}»",
                    "تهانينا {{name}}",
                    "تم قبول طلب انضمامكِ إلى حلقات «{{room_name}}» مع الأميرة {{teacher_name}}.",
                    "يمكنكِ الآن متابعة حلقاتها من حسابكِ.",
                    "الذهاب إلى الحلقات",
                ),
                "fr" => (
                    "Vous avez rejoint {{room_name}}",
                    "Félicitations, {{name}}",
                    "Votre demande pour rejoindre « {{room_name}} » avec {{teacher_name}} a été acceptée.",
                    "Vous pouvez maintenant ouvrir la halaqah et suivre ses séances.",
                    "Aller à la halaqah",
                ),
                _ => (
                    "You've joined {{room_name}}",
                    "Congratulations, {{name}}",
                    "Your request to join \"{{room_name}}\" with {{teacher_name}} has been approved.",
                    "You can now open the halaqah and follow its sessions.",
                    "Go to halaqah",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &[sub(p1), sub(p2)],
                Some((cta_label, &app_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "enrollment_rejected" => {
            let (subject, heading, p1, p2, cta_label) = match locale {
                "ar" => (
                    "بخصوص طلب انضمامكِ إلى حلقات «{{room_name}}»",
                    "مرحبًا {{name}}",
                    "نعتذر، لم يُقبل طلب انضمامكِ إلى حلقات «{{room_name}}» هذه المرة.",
                    "يمكنكِ تصفّح حلقات أخرى متاحة والانضمام إليها في أي وقت.",
                    "تصفّحي الحلقات",
                ),
                "fr" => (
                    "Concernant votre demande pour {{room_name}}",
                    "Bonjour {{name}}",
                    "Nous sommes désolés — votre demande pour rejoindre « {{room_name}} » n'a pas été acceptée cette fois.",
                    "Vous pouvez parcourir d'autres halaqat disponibles et demander à les rejoindre.",
                    "Parcourir les halaqat",
                ),
                _ => (
                    "Update on your request to join {{room_name}}",
                    "Hello {{name}}",
                    "We're sorry — your request to join \"{{room_name}}\" wasn't approved this time.",
                    "You can browse other available halaqat and request to join any of them.",
                    "Browse halaqat",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &[sub(p1), sub(p2)],
                Some((cta_label, &app_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "enrollment_requested" => {
            let (subject, heading, p1, p2, cta_label) = match locale {
                "ar" => (
                    "طلب انضمام جديد إلى حلقات «{{room_name}}»",
                    "مرحبًا {{name}}",
                    "قدّمت الطالبة {{student_name}} طلبًا للانضمام إلى حلقاتكِ «{{room_name}}».",
                    "يمكنكِ قبول الطلب أو رفضه من صفحة الحلقات.",
                    "مراجعة الطلب",
                ),
                "fr" => (
                    "Nouvelle demande pour {{room_name}}",
                    "Bonjour {{name}}",
                    "{{student_name}} a demandé à rejoindre votre halaqah « {{room_name}} ».",
                    "Vous pouvez accepter ou refuser depuis la page de la halaqah.",
                    "Examiner la demande",
                ),
                _ => (
                    "New join request for {{room_name}}",
                    "Hello {{name}}",
                    "{{student_name}} has requested to join your halaqah \"{{room_name}}\".",
                    "You can approve or reject the request from the halaqah page.",
                    "Review request",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &[sub(p1), sub(p2)],
                Some((cta_label, &app_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "session_reminder" => {
            // AF-024 phase D (B8): a حضوري حلقة of a course series is
            // reminded the evening before, with its place and no join link.
            let place = vars.values.get("place_name").map(|p| p.trim()).filter(|p| !p.is_empty());
            // AF-036: an online حلقة at a stage (A or B).
            if place.is_none() {
                match vars.values.get("stage").map(String::as_str) {
                    Some("a") => return staged_session_reminder(locale, vars, false),
                    Some("b") => return staged_session_reminder(locale, vars, true),
                    _ => {}
                }
            }
            let (subject, heading, p1, p2, cta_label) = match (locale, place.is_some()) {
                ("ar", true) => (
                    "تذكير: حلقة «{{room_name}}» الحضورية",
                    "تذكير بالحلقة",
                    "لديكِ حلقة حضورية من حلقات «{{room_name}}» — {{session_time}}.",
                    "المكان: {{place_name}}.",
                    "تفاصيل الحلقة",
                ),
                ("fr", true) => (
                    "Rappel : séance en présentiel « {{room_name}} »",
                    "Rappel de séance",
                    "Vous avez une séance en présentiel dans « {{room_name}} » — {{session_time}}.",
                    "Lieu : {{place_name}}.",
                    "Détails de la séance",
                ),
                (_, true) => (
                    "Reminder: in-person session \"{{room_name}}\"",
                    "Session reminder",
                    "You have an in-person session in \"{{room_name}}\" — {{session_time}}.",
                    "Place: {{place_name}}.",
                    "Session details",
                ),
                ("ar", false) => (
                    "تذكير: حلقة «{{room_name}}» قريبًا",
                    "تذكير بالحلقة",
                    "لديكِ حلقة من حلقات «{{room_name}}» — {{session_time}}.",
                    "اضغط للدخول إلى الحلقة في الموعد.",
                    "الدخول إلى الحلقة",
                ),
                ("fr", false) => (
                    "Rappel : séance « {{room_name}} » bientôt",
                    "Rappel de séance",
                    "Vous avez une séance dans « {{room_name}} » — {{session_time}}.",
                    "Ouvrez le lien pour rejoindre à l'heure.",
                    "Rejoindre la séance",
                ),
                (_, false) => (
                    "Reminder: \"{{room_name}}\" session coming up",
                    "Session reminder",
                    "You have a session in \"{{room_name}}\" — {{session_time}}.",
                    "Open the link to join at the scheduled time.",
                    "Join session",
                ),
            };
            // AF-030 (plan 7.2 rows 1 and 3): the button is the series' join
            // link, with the sentence (online) or the place (حضوري); the
            // أميرة's own reminder (`audience` = `teacher`) keeps her حلقة's
            // page as the button and shows the link for her students. Never a
            // Meet address.
            let session_url = vars.values.get("session_url").cloned().unwrap_or_default();
            let for_teacher = vars.values.get("audience").map(String::as_str) == Some("teacher");
            let mut paragraphs = vec![sub(p1), sub(p2)];
            let button = match join_url(vars) {
                Some(url) if for_teacher => {
                    paragraphs.push(join_link_line(locale, url, true));
                    session_url
                }
                Some(url) => {
                    if place.is_none() {
                        paragraphs.push(join_sentence(locale).to_string());
                    }
                    url.to_string()
                }
                None => session_url,
            };
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &paragraphs,
                Some((cta_label, &button)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        // AF-024 phase D: the أميرة's title digest (R7, D8), her attendance
        // reminder (D32) and the notice to her مشرفة (D33). Lists go in
        // `list_lines` (escaped, one paragraph each).
        "title_reminder" => {
            let (subject, heading, intro, outro, cta_label) = match locale {
                "ar" => (
                    "عناوين حلقاتك: {{count}} بلا عنوان",
                    "السلام عليكم {{name}}",
                    "هذه حلقاتك القادمة التي لم يُضف لها عنوان بعد:",
                    "العنوان ليس شرطًا لعقد الحلقة: تظهر باسم «الحلقة N» حتى تسمّيها. يمكنك تعبئة عناوين كل الأسابيع من صفحة «عناوين الحلقات».",
                    "عناوين الحلقات",
                ),
                "fr" => (
                    "Titres de vos séances : {{count}} sans titre",
                    "Assalamou alaykoum {{name}}",
                    "Ces prochaines séances n'ont pas encore de titre :",
                    "Un titre n'est pas obligatoire : la séance s'affiche « Séance N » tant qu'elle n'est pas nommée. Vous pouvez remplir tous les titres depuis la page des titres.",
                    "Titres des séances",
                ),
                _ => (
                    "Session titles: {{count}} without a title",
                    "Assalamu alaykum {{name}}",
                    "These coming sessions have no title yet:",
                    "A title is never required: the session shows as \"Session N\" until you name it. You can fill in every week's title on the titles page.",
                    "Session titles",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let mut paragraphs = vec![sub(intro)];
            paragraphs.extend(vars.list_lines.iter().map(|l| html_escape_body(l)));
            paragraphs.push(sub(outro));
            let (html, text) = email_layout(locale, &sub(heading), &paragraphs, Some((cta_label, &app_url)));
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "attendance_reminder" => {
            let (subject, heading, p1, p2, p3, cta_label) = match locale {
                "ar" => (
                    "أخذ الحضور: {{session_label}} في «{{room_name}}»",
                    "السلام عليكم {{name}}",
                    "انتهت {{session_label}} من حلقات «{{room_name}}» ({{session_time}}) ولم يُعتمد حضورها بعد.",
                    "افتحي ورقة الحضور، راجعي حالة كل طالبة ثم اضغطي «اعتماد الحضور». إن لم تُعقد الحلقة فاختاري «لم تُعقد» واذكري السبب.",
                    "إن بقي الحضور دون اعتماد تُبلَّغ مشرفتك صباح اليوم التالي.",
                    "ورقة الحضور",
                ),
                "fr" => (
                    "Présences : {{session_label}} de « {{room_name}} »",
                    "Assalamou alaykoum {{name}}",
                    "{{session_label}} de « {{room_name}} » ({{session_time}}) est terminée et ses présences ne sont pas encore validées.",
                    "Ouvrez la feuille de présence, vérifiez chaque étudiante puis validez. Si la séance n'a pas eu lieu, choisissez « Non tenue » et indiquez la raison.",
                    "Sans validation, votre superviseure en sera informée le lendemain matin.",
                    "Feuille de présence",
                ),
                _ => (
                    "Attendance: {{session_label}} of \"{{room_name}}\"",
                    "Assalamu alaykum {{name}}",
                    "{{session_label}} of \"{{room_name}}\" ({{session_time}}) has ended and its attendance is not confirmed yet.",
                    "Open the attendance sheet, check each student and confirm it. If the session did not take place, choose \"Not held\" and give the reason.",
                    "If it stays unconfirmed, your supervisor is told the next morning.",
                    "Attendance sheet",
                ),
            };
            // AF-035 (plan 5.9.6, `att.meet.reminderLeft`): a sheet read from
            // Google Meet with students left says how many need her decision.
            // The number decides the words, as the website's `reminderLeft`
            // plural forms do: 1, 2, 3 to 10, and 11 or more.
            let left_n: usize = vars
                .values
                .get("left_count")
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(3);
            let left = match (locale, left_n) {
                ("ar", 1) => "بقيت طالبة واحدة تحتاج قراركِ في حضور حلقة اليوم.",
                ("ar", 2) => "بقيت طالبتان تحتاجان قراركِ في حضور حلقة اليوم.",
                ("ar", 3..=10) => "بقيت {{left_count}} طالبات يحتجن قراركِ في حضور حلقة اليوم.",
                ("ar", _) => "بقيت {{left_count}} طالبة تحتاج قراركِ في حضور حلقة اليوم.",
                ("fr", 1) => "1 étudiante de la séance d'aujourd'hui attend encore votre décision.",
                ("fr", _) => "{{left_count}} étudiantes de la séance d'aujourd'hui attendent encore votre décision.",
                (_, 1) => "1 student in today's attendance still needs your decision.",
                _ => "{{left_count}} students in today's attendance still need your decision.",
            };
            let p2 = if vars.values.contains_key("left_count") { left } else { p2 };
            let sheet_url = vars.values.get("sheet_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &[sub(p1), sub(p2), sub(p3)],
                Some((cta_label, &sheet_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "attendance_notice" => {
            let (subject, heading, intro, outro, cta_label) = match locale {
                "ar" => (
                    "حضور لم يؤخذ: {{count}}",
                    "السلام عليكم {{name}}",
                    "هذه الحلقات انتهت ولم يُعتمد حضورها حتى صباح اليوم التالي لموعدها:",
                    "تبقى هذه الحلقات في قائمة «حضور لم يؤخذ» حتى يُعتمد حضورها أو تُغلق بـ«لم تُعقد». يمكنك أخذ الحضور بدل الأميرة من الورقة نفسها.",
                    "حضور لم يؤخذ",
                ),
                "fr" => (
                    "Présences non prises : {{count}}",
                    "Assalamou alaykoum {{name}}",
                    "Ces séances sont terminées et leurs présences n'étaient pas validées le lendemain matin :",
                    "Elles restent dans la liste « Présences non prises » jusqu'à leur validation ou leur clôture « Non tenue ».",
                    "Présences non prises",
                ),
                _ => (
                    "Attendance not taken: {{count}}",
                    "Assalamu alaykum {{name}}",
                    "These sessions have ended and their attendance was still not confirmed the morning after:",
                    "They stay on the \"Attendance not taken\" list until confirmed or closed as \"Not held\".",
                    "Attendance not taken",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let mut paragraphs = vec![sub(intro)];
            paragraphs.extend(vars.list_lines.iter().map(|l| html_escape_body(l)));
            paragraphs.push(sub(outro));
            let (html, text) = email_layout(locale, &sub(heading), &paragraphs, Some((cta_label, &app_url)));
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "teacher_session_nudge" => {
            let (subject, heading, p1, p2, cta_label) = match locale {
                "ar" => (
                    "حلقتك تبدأ قريبًا — ذكّر طلابك",
                    "ذكّر طلابك",
                    "حلقتكِ من حلقات «{{room_name}}» تبدأ {{session_time}}.",
                    "ذكّر طلابك عبر واتساب أو أي قناة يستخدمونها حتى لا يتغيب أحد.",
                    "الذهاب إلى الحلقات",
                ),
                "fr" => (
                    "Votre séance commence bientôt — rappelez vos étudiants",
                    "Rappelez vos étudiants",
                    "Votre séance dans « {{room_name}} » commence {{session_time}}.",
                    "Rappelez vos étudiants sur WhatsApp ou le canal qu'ils utilisent.",
                    "Voir la halaqa",
                ),
                _ => (
                    "Your session starts soon — remind your students",
                    "Remind your students",
                    "Your session in \"{{room_name}}\" starts {{session_time}}.",
                    "Remind your students on WhatsApp or whatever channel they use.",
                    "Go to halaqah",
                ),
            };
            let room_url = vars.values.get("room_url").cloned().unwrap_or_default();
            let mut paragraphs = vec![sub(p1), sub(p2)];
            // AF-030 (plan 7.2 row 2): the link to send to her students.
            if let Some(url) = join_url(vars) {
                paragraphs.push(join_link_line(locale, url, true));
            }
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &paragraphs,
                Some((cta_label, &room_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        // AF-024 phase B: the launch e-mail of a مقرر to an أميرة (R2, D21,
        // D26), and a changed place of a حضوري حلقة to its students (R5, D5).
        "course_launch" => {
            // AF-046 (build notes 1.3): the sentence about last year only for
            // a مقرر copied from an earlier one (`cloned` set).
            let cloned = vars.values.get("cloned").is_some_and(|v| !v.is_empty());
            let (subject, heading, p1, p2, cta_label) = match locale {
                "ar" => (
                    "مقرر «{{course_name}}»: أضيفي حلقاتك",
                    "السلام عليكم {{name}}",
                    if cloned {
                        "بدأ الإعداد لمقرر «{{course_name}}» ({{academic_year}}). نرجو أن تضيفي حلقاتكِ الأسبوعية: اليوم والوقت، عن بُعد أو حضوري ومكانه، أو أن تراجعي ما نُسخ لكِ من العام السابق وتؤكديه."
                    } else {
                        "بدأ الإعداد لمقرر «{{course_name}}» ({{academic_year}}). نرجو أن تضيفي حلقاتكِ الأسبوعية: اليوم والوقت، عن بُعد أو حضوري ومكانه."
                    },
                    "آخر يوم لإضافة حلقاتكِ بنفسكِ: {{last_day}}. بعد بدء التسجيل تُضاف الحلقات الجديدة عن طريق مشرفتكِ.",
                    "أضيفي حلقاتك",
                ),
                "fr" => (
                    "Cours « {{course_name}} » : ajoutez vos séries",
                    "Assalamou alaykoum {{name}}",
                    if cloned {
                        "La préparation du cours « {{course_name}} » ({{academic_year}}) commence. Merci d'ajouter vos séries hebdomadaires (jour et heure, en ligne ou en présentiel avec le lieu), ou de vérifier et confirmer celles copiées de l'année précédente."
                    } else {
                        "La préparation du cours « {{course_name}} » ({{academic_year}}) commence. Merci d'ajouter vos séries hebdomadaires (jour et heure, en ligne ou en présentiel avec le lieu)."
                    },
                    "Dernier jour pour ajouter vos séries vous-même : {{last_day}}. Après l'ouverture des inscriptions, une nouvelle série est ajoutée par votre superviseure.",
                    "Ajouter mes séries",
                ),
                _ => (
                    "Course \"{{course_name}}\": add your series",
                    "Assalamu alaykum {{name}}",
                    if cloned {
                        "Preparation of the course \"{{course_name}}\" ({{academic_year}}) has started. Please add your weekly series (day and time, online or in person with its place), or review and confirm the ones copied from last year."
                    } else {
                        "Preparation of the course \"{{course_name}}\" ({{academic_year}}) has started. Please add your weekly series (day and time, online or in person with its place)."
                    },
                    "Last day to add your series yourself: {{last_day}}. After registration opens, a new series is added by your supervisor.",
                    "Add my series",
                ),
            };
            let add_url = vars.values.get("add_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &[sub(p1), sub(p2)],
                Some((cta_label, &add_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "series_subscribed" | "series_switched" => {
            // AF-024 phase C: the confirmation of a seat in a course series
            // (D12) or of a switch to another series (D16).
            let switched = template_key == "series_switched";
            let (subject, heading, p1) = match (locale, switched) {
                ("ar", false) => (
                    "تم اشتراككِ في حلقات «{{room_name}}»",
                    "أهلًا {{name}}",
                    "تم اشتراككِ في حلقات «{{room_name}}» مع الأميرة {{teacher_name}}.",
                ),
                ("ar", true) => (
                    "انتقلتِ إلى حلقات «{{room_name}}»",
                    "أهلًا {{name}}",
                    "تم نقل اشتراكك من «{{left_room_name}}» إلى حلقات «{{room_name}}» مع الأميرة {{teacher_name}}. مقعدكِ في الحلقات السابقة لم يعد محجوزًا.",
                ),
                ("fr", false) => (
                    "Inscription confirmée — {{room_name}}",
                    "Bonjour {{name}}",
                    "Vous êtes inscrite à la série « {{room_name}} » avec {{teacher_name}}.",
                ),
                ("fr", true) => (
                    "Changement de série — {{room_name}}",
                    "Bonjour {{name}}",
                    "Votre inscription est passée de « {{left_room_name}} » à la série « {{room_name}} » avec {{teacher_name}}. Votre place dans l'ancienne série est libérée.",
                ),
                (_, false) => (
                    "You're subscribed to {{room_name}}",
                    "Hello {{name}}",
                    "You are subscribed to the series \"{{room_name}}\" with {{teacher_name}}.",
                ),
                (_, true) => (
                    "You've switched to {{room_name}}",
                    "Hello {{name}}",
                    "Your subscription moved from \"{{left_room_name}}\" to the series \"{{room_name}}\" with {{teacher_name}}. Your seat in the previous series is no longer held.",
                ),
            };
            let has = |k: &str| vars.values.get(k).is_some_and(|v| !v.trim().is_empty());
            let (weekly, first, place, note, cta_label) = match locale {
                "ar" => (
                    "تُعقد الحلقات كل يوم {{weekday}}.",
                    "أول حلقة قادمة: {{session_time}}.",
                    "المكان: {{where}}.",
                    "ستصلك تذكيرات الحلقات على هذا البريد.",
                    "الذهاب إلى الحلقات",
                ),
                "fr" => (
                    "Les séances ont lieu chaque {{weekday}}.",
                    "Prochaine séance : {{session_time}}.",
                    "Lieu : {{where}}.",
                    "Vous recevrez les rappels des séances à cette adresse.",
                    "Voir la série",
                ),
                _ => (
                    "Sessions are held every {{weekday}}.",
                    "Next session: {{session_time}}.",
                    "Where: {{where}}.",
                    "Session reminders will come to this address.",
                    "View series",
                ),
            };
            let mut paras = vec![sub(p1)];
            if has("weekday") {
                paras.push(sub(weekly));
            }
            if has("session_time") {
                paras.push(sub(first));
            }
            if has("where") {
                paras.push(sub(place));
            }
            // AF-030 (plan 7.2 row 5): she has the join link from the day she
            // subscribes; the button stays the series' page.
            paras.extend(student_join_paragraphs(locale, vars));
            paras.push(note.to_string());
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(locale, &sub(heading), &paras, Some((cta_label, &app_url)));
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "series_retimed" => {
            // AF-024 fix pass 1 (finding 10): one summary to each student when
            // staff re-time her series (`change` = `slot`: the new weekday and
            // time) or the admin's change of the course dates adds or cancels
            // its weeks (`weeks`: how many).
            let slot = vars.values.get("change").map(String::as_str) == Some("slot");
            let has = |k: &str| vars.values.get(k).is_some_and(|v| !v.trim().is_empty() && v.trim() != "0");
            let (subject, heading, intro, added, cancelled, next, cta_label) = match locale {
                "ar" => (
                    if slot { "تغيّر موعد حلقات «{{room_name}}»" } else { "تغيّرت حلقات «{{room_name}}» القادمة" },
                    "أهلًا {{name}}",
                    if slot {
                        "تغيّر موعد حلقات «{{room_name}}»: تُعقد الحلقات القادمة كل يوم {{weekday}} الساعة {{time}}."
                    } else {
                        "تغيّر تقويم المقرر، فتغيّرت حلقات «{{room_name}}» القادمة."
                    },
                    "أُضيفت حلقات: {{added}}.",
                    "أُلغيت حلقات: {{cancelled}}.",
                    "أول حلقة قادمة: {{session_time}}.",
                    "الذهاب إلى الحلقات",
                ),
                "fr" => (
                    if slot { "Nouvel horaire — {{room_name}}" } else { "Séances modifiées — {{room_name}}" },
                    "Bonjour {{name}}",
                    if slot {
                        "L'horaire de la série « {{room_name}} » change : les prochaines séances ont lieu chaque {{weekday}} à {{time}}."
                    } else {
                        "Le calendrier du cursus a changé, et avec lui les prochaines séances de « {{room_name}} »."
                    },
                    "Séances ajoutées : {{added}}.",
                    "Séances annulées : {{cancelled}}.",
                    "Prochaine séance : {{session_time}}.",
                    "Voir la série",
                ),
                _ => (
                    if slot { "New time — {{room_name}}" } else { "Sessions changed — {{room_name}}" },
                    "Hello {{name}}",
                    if slot {
                        "The series \"{{room_name}}\" has a new time: the coming sessions are held every {{weekday}} at {{time}}."
                    } else {
                        "The course calendar changed, and with it the coming sessions of \"{{room_name}}\"."
                    },
                    "Sessions added: {{added}}.",
                    "Sessions cancelled: {{cancelled}}.",
                    "Next session: {{session_time}}.",
                    "View series",
                ),
            };
            let mut paras = vec![sub(intro)];
            if !slot && has("added") {
                paras.push(sub(added));
            }
            if !slot && has("cancelled") {
                paras.push(sub(cancelled));
            }
            if has("session_time") {
                paras.push(sub(next));
            }
            paras.extend(student_join_paragraphs(locale, vars));
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(locale, &sub(heading), &paras, Some((cta_label, &app_url)));
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "place_changed" => {
            let all = vars.values.get("scope").map(String::as_str) == Some("all");
            let (subject, heading, p1, cta_label) = match locale {
                "ar" if all => (
                    "تغيير مكان حلقات «{{room_name}}»",
                    "تغيير المكان",
                    "تغيّر مكان حلقات «{{room_name}}» القادمة. المكان الجديد: {{place_name}}.",
                    "الذهاب إلى الحلقات",
                ),
                "fr" if all => (
                    "Nouveau lieu — {{room_name}}",
                    "Changement de lieu",
                    "Les prochaines séances de « {{room_name}} » ont lieu désormais à : {{place_name}}.",
                    "Voir la série",
                ),
                _ if all => (
                    "New place — {{room_name}}",
                    "Change of place",
                    "The coming sessions of \"{{room_name}}\" now take place at: {{place_name}}.",
                    "View series",
                ),
                "ar" => (
                    "تغيير مكان {{session_label}} في «{{room_name}}»",
                    "تغيير المكان",
                    "تغيّر مكان {{session_label}} ({{session_time}}) من حلقات «{{room_name}}». المكان الجديد: {{place_name}}.",
                    "الذهاب إلى الحلقات",
                ),
                "fr" => (
                    "Nouveau lieu — {{session_label}}",
                    "Changement de lieu",
                    "{{session_label}} de « {{room_name}} » ({{session_time}}) a lieu à : {{place_name}}.",
                    "Voir la série",
                ),
                _ => (
                    "New place — {{session_label}}",
                    "Change of place",
                    "{{session_label}} of \"{{room_name}}\" ({{session_time}}) takes place at: {{place_name}}.",
                    "View series",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let mut paras = vec![sub(p1)];
            paras.extend(student_join_paragraphs(locale, vars));
            let (html, text) = email_layout(locale, &sub(heading), &paras, Some((cta_label, &app_url)));
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "session_cancelled" => {
            let untitled = vars.values.get("session_title").map_or(true, |t| t.trim().is_empty());
            let (subject, heading, p1, cta_label) = match locale {
                "ar" if untitled => (
                    "إلغاء حلقة من حلقات «{{room_name}}»",
                    "إلغاء الحلقة",
                    "نأسف لإبلاغكِ بأن الحلقة المقرّرة {{session_time}} من حلقات «{{room_name}}» قد أُلغيت.",
                    "الذهاب إلى الحلقات",
                ),
                "fr" if untitled => (
                    "Séance annulée — {{room_name}}",
                    "Séance annulée",
                    "La séance de « {{room_name}} » prévue le {{session_time}} a été annulée.",
                    "Voir la halaqah",
                ),
                _ if untitled => (
                    "Session cancelled — {{room_name}}",
                    "Session cancelled",
                    "We're sorry to let you know that the \"{{room_name}}\" session scheduled for {{session_time}} has been cancelled.",
                    "View halaqah",
                ),
                "ar" => (
                    "إلغاء حلقة «{{session_title}}»",
                    "إلغاء الحلقة",
                    "نأسف لإبلاغكِ بأن حلقة «{{session_title}}» من حلقات «{{room_name}}» المقرّرة {{session_time}} قد أُلغيت.",
                    "الذهاب إلى الحلقات",
                ),
                "fr" => (
                    "{{session_title}} a été annulée",
                    "Séance annulée",
                    "Nous vous informons que « {{session_title}} » dans « {{room_name}} » prévue le {{session_time}} a été annulée.",
                    "Voir la halaqah",
                ),
                _ => (
                    "{{session_title}} has been cancelled",
                    "Session cancelled",
                    "We're sorry to let you know that \"{{session_title}}\" in \"{{room_name}}\" scheduled for {{session_time}} has been cancelled.",
                    "View halaqah",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &[sub(p1)],
                Some((cta_label, &app_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "session_rescheduled" => {
            let untitled = vars.values.get("session_title").map_or(true, |t| t.trim().is_empty());
            // AF-024 phase E: a whole series moved by an approved request
            // (one e-mail per student, not one per حلقة).
            let series = vars.values.get("scope").map(String::as_str) == Some("series");
            let (subject, heading, p1, cta_label) = match locale {
                "ar" if series => (
                    "تغيير موعد حلقات «{{room_name}}»",
                    "تغيير موعد الحلقات",
                    "تغيّر موعد حلقات «{{room_name}}» القادمة: أصبحت تُعقد يوم {{weekday}}. أول حلقة بالموعد الجديد: {{session_time}}.",
                    "الذهاب إلى الحلقات",
                ),
                "fr" if series => (
                    "Nouvel horaire — {{room_name}}",
                    "Nouvel horaire",
                    "Les prochaines séances de « {{room_name}} » ont lieu désormais le {{weekday}}. Première séance au nouvel horaire : {{session_time}}.",
                    "Voir la série",
                ),
                _ if series => (
                    "New schedule — {{room_name}}",
                    "New schedule",
                    "The coming sessions of \"{{room_name}}\" now take place on {{weekday}}. First session at the new time: {{session_time}}.",
                    "View series",
                ),
                "ar" if untitled => (
                    "تغيير موعد حلقة من حلقات «{{room_name}}»",
                    "تغيير موعد الحلقة",
                    "تم تغيير موعد الحلقة من حلقات «{{room_name}}» إلى {{session_time}}.",
                    "الذهاب إلى الحلقة",
                ),
                "fr" if untitled => (
                    "Séance reprogrammée — {{room_name}}",
                    "Séance reprogrammée",
                    "La séance de « {{room_name}} » a été déplacée au {{session_time}}.",
                    "Aller à la séance",
                ),
                _ if untitled => (
                    "Session rescheduled — {{room_name}}",
                    "Session rescheduled",
                    "The \"{{room_name}}\" session has been moved to {{session_time}}.",
                    "Go to session",
                ),
                "ar" => (
                    "تغيير موعد حلقة «{{session_title}}»",
                    "تغيير موعد الحلقة",
                    "تم تغيير موعد حلقة «{{session_title}}» من حلقات «{{room_name}}» إلى {{session_time}}.",
                    "الذهاب إلى الحلقة",
                ),
                "fr" => (
                    "{{session_title}} a été reprogrammée",
                    "Séance reprogrammée",
                    "« {{session_title}} » dans « {{room_name}} » a été déplacée au {{session_time}}.",
                    "Aller à la séance",
                ),
                _ => (
                    "{{session_title}} has been rescheduled",
                    "Session rescheduled",
                    "\"{{session_title}}\" in \"{{room_name}}\" has been moved to {{session_time}}.",
                    "Go to session",
                ),
            };
            // AF-030 (plan 7.2 row 4): the button is the series' join link,
            // with the sentence for an online series.
            let session_url = vars.values.get("session_url").cloned().unwrap_or_default();
            let button = join_url(vars).map(str::to_string).unwrap_or(session_url);
            let mut paragraphs = vec![sub(p1)];
            // Fix pass 2 (finding 5): the حلقات a series move kept at their
            // own time (a break on the new day, the new day already past,
            // the slot taken), one escaped line each.
            if series && !vars.list_lines.is_empty() {
                paragraphs.push(sub(match locale {
                    "ar" => "تبقى هذه الحلقات على موعدها السابق:",
                    "fr" => "Ces séances gardent leur horaire :",
                    _ => "These sessions keep their time:",
                }));
                paragraphs.extend(vars.list_lines.iter().map(|l| html_escape_body(&one_line(l))));
            }
            if join_url(vars).is_some() && !in_person_series(vars) {
                paragraphs.push(join_sentence(locale).to_string());
            }
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &paragraphs,
                Some((cta_label, &button)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        // AF-024 phase E: her change request was approved or rejected
        // (D9, D10); class change.
        "change_request_decided" => {
            let approved = vars.values.get("decision").map(String::as_str) == Some("approved");
            let has_note = vars.values.get("note").is_some_and(|n| !n.trim().is_empty());
            let (subject, heading, p1, note, cta_label) = match (locale, approved) {
                ("ar", true) => (
                    "قُبل طلب التغيير: «{{room_name}}»",
                    "السلام عليكم {{name}}",
                    "قُبل طلبك: {{what}}. أُبلغت الطالبات بالتغيير.",
                    "ملاحظة: {{note}}",
                    "طلبات التغيير",
                ),
                ("ar", false) => (
                    "لم يُقبل طلب التغيير: «{{room_name}}»",
                    "السلام عليكم {{name}}",
                    "لم يُقبل طلبك: {{what}}. تبقى الحلقة على موعدها.",
                    "السبب: {{note}}",
                    "طلبات التغيير",
                ),
                ("fr", true) => (
                    "Demande acceptée — {{room_name}}",
                    "Assalamou alaykoum {{name}}",
                    "Votre demande a été acceptée : {{what}}. Les étudiantes ont été informées.",
                    "Note : {{note}}",
                    "Mes demandes",
                ),
                ("fr", false) => (
                    "Demande refusée — {{room_name}}",
                    "Assalamou alaykoum {{name}}",
                    "Votre demande n'a pas été acceptée : {{what}}. La séance garde son horaire.",
                    "Raison : {{note}}",
                    "Mes demandes",
                ),
                (_, true) => (
                    "Change request approved — {{room_name}}",
                    "Assalamu alaykum {{name}}",
                    "Your request was approved: {{what}}. The students have been told.",
                    "Note: {{note}}",
                    "My requests",
                ),
                (_, false) => (
                    "Change request not approved — {{room_name}}",
                    "Assalamu alaykum {{name}}",
                    "Your request was not approved: {{what}}. The session keeps its time.",
                    "Reason: {{note}}",
                    "My requests",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let mut paragraphs = vec![sub(p1)];
            if has_note {
                paragraphs.push(sub(note));
            }
            let (html, text) = email_layout(locale, &sub(heading), &paragraphs, Some((cta_label, &app_url)));
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "recitation_feedback" => {
            let (subject, heading, p1, p2, cta_label) = match locale {
                "ar" => (
                    "ملاحظات جديدة على تلاوتك",
                    "مرحبًا {{name}}",
                    "سجّلت أميرة حلقاتكِ تقييمًا جديدًا لتلاوتكِ ({{recitation_ref}}) بتقدير: {{grade_label}}.",
                    "يمكنك الاطلاع على التفاصيل والملاحظات في حسابك.",
                    "عرض التلاوة",
                ),
                "fr" => (
                    "Nouveau retour sur votre récitation",
                    "Bonjour {{name}}",
                    "Votre enseignant a ajouté un retour sur votre récitation ({{recitation_ref}}), note : {{grade_label}}.",
                    "Consultez les détails et les remarques dans votre compte.",
                    "Voir la récitation",
                ),
                _ => (
                    "New feedback on your recitation",
                    "Hello {{name}}",
                    "Your teacher logged new feedback on your recitation ({{recitation_ref}}), graded {{grade_label}}.",
                    "You can review the details and notes in your account.",
                    "View recitation",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &[sub(p1), sub(p2)],
                Some((cta_label, &app_url)),
            );
            RenderedEmail {
                subject: subject.to_string(),
                html,
                text,
            }
        }
        "session_summary" => {
            let (subject, heading, recited, corrections, grade_line, next_line, cta_label) =
                match locale {
                    "ar" => (
                        "ملخص حلقتك اليوم — {{halaqah_name}}",
                        "ملخص حلقتك اليوم",
                        "اليوم تلوت: {{recited_line}}",
                        "أبرز التصحيحات: {{corrections_summary}}",
                        "التقدير: {{grade_label}}",
                        "هدفك القادم: {{next_target_line}}",
                        "عرض تقدّمك",
                    ),
                    "fr" => (
                        "Résumé de votre séance — {{halaqah_name}}",
                        "Résumé de votre séance",
                        "Aujourd'hui vous avez récité : {{recited_line}}",
                        "Principales corrections : {{corrections_summary}}",
                        "Note : {{grade_label}}",
                        "Objectif suivant : {{next_target_line}}",
                        "Voir votre progrès",
                    ),
                    _ => (
                        "Your session summary — {{halaqah_name}}",
                        "Your session summary",
                        "Today you recited: {{recited_line}}",
                        "Top corrections: {{corrections_summary}}",
                        "Grade: {{grade_label}}",
                        "Next target: {{next_target_line}}",
                        "View your progress",
                    ),
                };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let mut paragraphs = vec![sub(recited)];
            let corrections_val = vars
                .values
                .get("corrections_summary")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty());
            if corrections_val.is_some() {
                paragraphs.push(sub(corrections));
            }
            if vars
                .values
                .get("grade_label")
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
            {
                paragraphs.push(sub(grade_line));
            }
            if vars
                .values
                .get("next_target_line")
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
            {
                paragraphs.push(sub(next_line));
            }
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &paragraphs,
                Some((cta_label, &app_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "profile_completion_reminder" => {
            let (subject, heading, p1, cta_label) = match locale {
                "ar" => (
                    "أكمل ملفك الشخصي في عفيفة",
                    "مرحبًا {{name}}",
                    "لم تُكمل بيانات ملفك الشخصي بعد. إكمالها يستغرق أقل من دقيقة ويساعدنا على تحسين تجربتك.",
                    "إكمال الملف",
                ),
                "fr" => (
                    "Complétez votre profil Afifa",
                    "Bonjour {{name}}",
                    "Vous n'avez pas encore terminé votre profil. Cela prend moins d'une minute et améliore votre expérience.",
                    "Compléter le profil",
                ),
                _ => (
                    "Complete your Afifa profile",
                    "Hello {{name}}",
                    "You haven't finished setting up your profile yet. It takes less than a minute and helps us improve your experience.",
                    "Complete profile",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &[sub(p1)],
                Some((cta_label, &app_url)),
            );
            RenderedEmail {
                subject: subject.to_string(),
                html,
                text,
            }
        }
        "teacher_custom_message" | "student_custom_message" => render_custom_message(locale, vars, &sub),
        "first_session_guide" => {
            let (subject, heading, paragraphs) = match locale {
                "ar" => (
                    "إنشاء حلقتكِ الأولى",
                    "إنشاء حلقتكِ الأولى",
                    &[
                        "السلام عليكم ورحمة الله وبركاته، {{name}}،",
                        "فيما يلي توضيح سريع للفرق بين «الحلقات» و«الحلقة»:",
                        "• الحلقات: تجمع طالباتكِ كل أسبوع طوال العام الدراسي — لها اسمها ونوعها وقائمة طالباتها، وتبقى معكِ طوال العام.",
                        "• الحلقة: واحدة من حلقاتكِ في يوم ووقت محددين — وفيها تجري التلاوة المباشرة والتقييم. تُعقد في حلقاتكِ حلقة بعد حلقة طوال العام.",
                        "باختصار: «الحلقات» هي الإطار الدائم، و«الحلقة» هي الدرس في وقته.",
                        "خطوات إنشاء حلقتكِ الأولى:",
                        "١. افتحي حلقاتكِ من قائمة «الحلقات».",
                        "٢. اختاري «إنشاء حلقة» من صفحة حلقاتكِ.",
                        "٣. حدّدي العنوان والتاريخ والوقت والمدة، ثم احفظي.",
                        "وبذلك تصبح الحلقة جاهزة، وتتمكن الطالبات من الانضمام في موعدها.",
                        "ولأي مساعدة، نحن في الخدمة.",
                    ][..],
                ),
                "fr" => (
                    "Créez votre première session",
                    "Créez votre première session",
                    &[
                        "Assalamou alaykoum {{name}},",
                        "Pour vous aider à démarrer, voici une explication rapide de la différence entre une « halaqa » et une « session » :",
                        "• La halaqa (room) : la classe permanente à laquelle vos élèves appartiennent — elle a un nom, un type et une liste d'élèves inscrits, et reste en place dans le temps.",
                        "• La session : une rencontre planifiée qui a lieu à l'intérieur d'une halaqa à un moment précis — c'est là que se déroulent la récitation en direct et la correction. Chaque halaqa contient plusieurs sessions au fil du temps.",
                        "En bref : la halaqa est le cadre permanent ; la session est le rendez-vous concret du cours.",
                        "Pour créer votre première session :",
                        "1. Ouvrez votre halaqa depuis la liste des halaqat.",
                        "2. À l'intérieur de la halaqa, choisissez « Créer une session ».",
                        "3. Renseignez le titre, la date, l'heure et la durée, puis enregistrez.",
                        "Votre session est alors prête, et vos élèves pourront la rejoindre à l'heure prévue.",
                        "Si vous avez besoin d'aide, je suis à votre disposition.",
                    ][..],
                ),
                _ => (
                    "Create your first session",
                    "Create your first session",
                    &[
                        "Assalamu alaikum {{name}},",
                        "To help you get started, here is a quick explanation of the difference between a \"halaqah\" and a \"session\":",
                        "• Halaqah (room): the permanent class your students belong to — it has a name, a type, and an enrolled student list, and it stays in place over time.",
                        "• Session: a scheduled meeting that happens inside a halaqah at a specific time — this is where live recitation and correction take place. Each halaqah holds many sessions over time.",
                        "In short: the halaqah is the lasting frame; the session is the actual lesson appointment.",
                        "To create your first session:",
                        "1. Open your halaqah from the halaqat list.",
                        "2. Inside the halaqah, choose \"Create session\".",
                        "3. Set the title, date, time, and duration, then save.",
                        "Your session is then ready, and your students can join at its scheduled time.",
                        "If you need any help, I'm here for you.",
                    ][..],
                ),
            };
            let body: Vec<String> = paragraphs.iter().map(|p| sub(p)).collect();
            let (html, text) = email_layout(locale, heading, &body, None);
            RenderedEmail {
                subject: subject.to_string(),
                html,
                text,
            }
        }
        "enrollment_removed" => {
            let (subject, heading, p1, p2, cta_label) = match locale {
                "ar" => (
                    "انتهاء اشتراككِ في حلقات «{{room_name}}»",
                    "مرحبًا {{name}}",
                    "نودّ إعلامكِ بأنه تم إنهاء اشتراككِ في حلقات «{{room_name}}».",
                    "إن كان لديكِ أي استفسار يمكنكِ التواصل مع أميرة الحلقات، كما يمكنكِ تصفّح حلقات أخرى والانضمام إليها في أي وقت.",
                    "تصفّحي الحلقات",
                ),
                "fr" => (
                    "Votre inscription à {{room_name}} a pris fin",
                    "Bonjour {{name}}",
                    "Nous vous informons que votre inscription à « {{room_name}} » a pris fin.",
                    "Pour toute question, contactez l'enseignant de la halaqah. Vous pouvez parcourir et rejoindre d'autres halaqat à tout moment.",
                    "Parcourir les halaqat",
                ),
                _ => (
                    "Your enrollment in {{room_name}} has ended",
                    "Hello {{name}}",
                    "We're letting you know that your enrollment in \"{{room_name}}\" has ended.",
                    "If you have any questions, reach out to the halaqah's teacher. You're welcome to browse and join other halaqat anytime.",
                    "Browse halaqat",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &[sub(p1), sub(p2)],
                Some((cta_label, &app_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "halaqah_invite" => {
            let (subject, line, note, cta_label) = match locale {
                "ar" => (
                    "دعوة للانضمام إلى حلقات «{{halaqah_name}}»",
                    "تدعوكِ {{teacher_name}} للانضمام إلى حلقات «{{halaqah_name}}» على عفيفة.",
                    "إذا لم يكن لديك حساب، يمكنك إنشاؤه بهذا البريد نفسه.",
                    "الانضمام إلى الحلقات",
                ),
                "fr" => (
                    "Invitation à rejoindre « {{halaqah_name}} »",
                    "{{teacher_name}} vous invite à rejoindre « {{halaqah_name}} » sur Afifa.",
                    "Si vous n'avez pas de compte, créez-en un avec ce même e-mail.",
                    "Rejoindre le cercle",
                ),
                _ => (
                    "Invitation to join \"{{halaqah_name}}\"",
                    "{{teacher_name}} invites you to join \"{{halaqah_name}}\" on Afifa.",
                    "If you don't have an account, create one with this same email.",
                    "Join the circle",
                ),
            };
            let share_url = vars.values.get("share_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(subject),
                &[sub(line), sub(note)],
                Some((cta_label, &share_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "setup_incomplete" => {
            let (subject, greeting, body, note, cta_label) = match locale {
                "ar" => (
                    "حلقاتكِ «{{halaqah_name}}» بانتظار موعد حلقتها الأولى",
                    "السلام عليكم {{teacher_name}}،",
                    "لا يمكن مشاركة الحلقات قبل تحديد موعد الحلقة الأولى — تحتاج الطالبات إلى معرفة متى ينضممن.",
                    "يستغرق ذلك أقل من دقيقة.",
                    "حدّد موعد الحلقة الأولى",
                ),
                "fr" => (
                    "Votre halaqa « {{halaqah_name}} » attend sa première séance",
                    "Assalamou alaykoum {{teacher_name}},",
                    "La halaqa ne peut pas être partagée avant qu'une date soit fixée — les élèves doivent savoir quand rejoindre.",
                    "Cela prend moins d'une minute.",
                    "Fixer la date de la première séance",
                ),
                _ => (
                    "Your halaqah \"{{halaqah_name}}\" is waiting for its first session date",
                    "Assalamu alaikum {{teacher_name}},",
                    "The halaqah can't be shared before a date is set — students need to know when to join.",
                    "It takes less than a minute.",
                    "Set the first session date",
                ),
            };
            let setup_url = vars.values.get("setup_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(subject),
                &[sub(greeting), sub(body), sub(note)],
                Some((cta_label, &setup_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "share_nudge" => {
            let (subject, greeting, date_line, body, url_label, wa_label, open_label) =
                match locale {
                    "ar" => (
                        "حلقاتكِ جاهزة — شاركي الرابط قبل {{weekday}}",
                        "السلام عليكم {{teacher_name}}،",
                        "الحلقة الأولى: <strong>{{session_date}}</strong>",
                        "الطالبات لا يجدن الحلقات بأنفسهن — الرابط هو الطريقة الوحيدة.",
                        "رابط المشاركة",
                        "أرسل عبر واتساب",
                        "افتحي الحلقات",
                    ),
                    "fr" => (
                        "Votre halaqa est prête — partagez le lien avant {{weekday}}",
                        "Assalamou alaykoum {{teacher_name}},",
                        "Première séance : <strong>{{session_date}}</strong>",
                        "Les élèves ne trouvent pas la halaqa seuls — le lien est le seul moyen.",
                        "Lien de partage",
                        "Envoyer via WhatsApp",
                        "Ouvrir la halaqa",
                    ),
                    _ => (
                        "Your halaqah is ready — share the link before {{weekday}}",
                        "Assalamu alaikum {{teacher_name}},",
                        "First session: <strong>{{session_date}}</strong>",
                        "Students won't find the halaqah on their own — the link is the only way.",
                        "Share link",
                        "Send via WhatsApp",
                        "Open the halaqah",
                    ),
                };
            let share_url = vars.values.get("share_url").cloned().unwrap_or_default();
            let room_url = vars.values.get("room_url").cloned().unwrap_or_default();
            let card_url = vars.values.get("card_url").cloned().unwrap_or_default();
            let wa_url = vars.values.get("whatsapp_url").cloned().unwrap_or_default();
            let card_img = if card_url.is_empty() {
                String::new()
            } else {
                format!(
                    "<p style=\"margin:16px 0;text-align:center;\"><img src=\"{}\" width=\"320\" alt=\"\" style=\"max-width:100%;height:auto;border-radius:8px;\" /></p>",
                    html_escape_attr(&card_url)
                )
            };
            let buttons = format!(
                "<div style=\"margin:24px 0;text-align:center;\">\
                 <a href=\"{wa}\" style=\"display:inline-block;background:#25D366;color:#fff;text-decoration:none;\
                 font-size:15px;font-weight:600;padding:12px 20px;border-radius:8px;margin:4px;\">{wa_label}</a>\
                 <a href=\"{room}\" style=\"display:inline-block;background:#00399E;color:#fff;text-decoration:none;\
                 font-size:15px;font-weight:600;padding:12px 20px;border-radius:8px;margin:4px;\">{open_label}</a>\
                 </div>",
                wa = html_escape_attr(&wa_url),
                room = html_escape_attr(&room_url),
            );
            let url_block = format!(
                "<p style=\"margin:0 0 8px;font-size:14px;color:#6B7280;\">{url_label}</p>\
                 <p dir=\"ltr\" style=\"margin:0 0 16px;font-family:ui-monospace,Menlo,monospace;font-size:13px;direction:ltr;text-align:left;\
                 background:#F8F9FC;padding:12px;border-radius:8px;word-break:break-all;\">{url}</p>",
                url = html_escape_body(&share_url),
            );
            let (html, _) = email_layout(
                locale,
                &sub(subject),
                &[
                    sub(greeting),
                    sub(date_line),
                    sub(body),
                    url_block,
                    card_img,
                    buttons,
                ],
                None,
            );
            let text = format!(
                "{}\n\n{}\n\n{}\n\n{}\n\n{}: {}\n\n{}: {}\n{}: {}\n\n{}: {}\n{}",
                strip_tags(&sub(subject)),
                strip_tags(&sub(greeting)),
                strip_tags(&sub(date_line)),
                strip_tags(&sub(body)),
                url_label,
                share_url,
                wa_label,
                wa_url,
                open_label,
                room_url,
                footer_copy(locale),
                website_url(),
                no_reply_copy(locale),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "new_signup_digest" => {
            let (subject, heading, intro, cta_label) = match locale {
                "ar" => (
                    "تسجيلات جديدة في عفيفة: {{count}}",
                    "تسجيلات آخر ٢٤ ساعة",
                    "عدد المستخدمين الجدد خلال آخر ٢٤ ساعة: {{count}}",
                    "إدارة المستخدمين",
                ),
                "fr" => (
                    "Nouvelles inscriptions — {{count}} utilisateurs",
                    "Inscriptions des dernières 24 h",
                    "{{count}} nouveaux utilisateurs ont rejoint au cours des dernières 24 h :",
                    "Gérer les utilisateurs",
                ),
                _ => (
                    "New signups — {{count}} new users",
                    "Signups in the last 24 hours",
                    "{{count}} new users joined in the last 24 hours:",
                    "Manage users",
                ),
            };
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let mut paragraphs = vec![sub(intro)];
            // Fix pass 1 (finding 5): names and addresses typed at sign-up.
            paragraphs.extend(vars.list_lines.iter().map(|l| html_escape_body(&one_line(l))));
            let (html, text) = email_layout(
                locale,
                heading,
                &paragraphs,
                Some((cta_label, &app_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        "certificate_issued" => {
            // AF-018: a certificate was issued (or re-issued with a corrected name). No
            // attachment: the student downloads it from "my certificates".
            let (subject, heading, p1, p2, cta_label) = match locale {
                "ar" => (
                    "مبارك! صدرت لكِ {{kind_label}}",
                    "مبارك {{name}}",
                    "صدرت لكِ {{kind_label}} من منصة عفيفة.",
                    "يمكنكِ عرضها وتنزيلها من صفحة «شهاداتي»، ولكل شهادة رقم ورمز (QR) يُتحقّق بهما من صحتها.",
                    "عرض شهاداتي",
                ),
                "fr" => (
                    "Félicitations ! Vous avez reçu un {{kind_label}}",
                    "Félicitations, {{name}}",
                    "Afifa vous a délivré un {{kind_label}}.",
                    "Vous pouvez le consulter et le télécharger depuis « Mes certificats ». Chaque certificat porte un numéro et un code QR qui permettent de vérifier son authenticité.",
                    "Voir mes certificats",
                ),
                _ => (
                    "Congratulations! You have received a {{kind_label}}",
                    "Congratulations, {{name}}",
                    "Afifa has issued you a {{kind_label}}.",
                    "You can view and download it from \"My certificates\". Each certificate carries a serial and a QR code that confirm it is genuine.",
                    "View my certificates",
                ),
            };
            let mut paragraphs = vec![sub(p1)];
            if let Some(achievement) = vars
                .values
                .get("achievement")
                .map(|a| a.trim())
                .filter(|a| !a.is_empty())
            {
                let label = match locale {
                    "ar" => "الإنجاز",
                    "fr" => "Acquis",
                    _ => "Achievement",
                };
                let sep = if locale == "fr" { " : " } else { ": " };
                paragraphs.push(format!("{label}{sep}{}", html_escape_body(achievement)));
            }
            paragraphs.push(sub(p2));
            let app_url = vars.values.get("app_url").cloned().unwrap_or_default();
            let (html, text) = email_layout(
                locale,
                &sub(heading),
                &paragraphs,
                Some((cta_label, &app_url)),
            );
            RenderedEmail {
                subject: sub(subject),
                html,
                text,
            }
        }
        other => {
            tracing::warn!(template_key = %other, "unknown email template");
            let title = match locale {
                "ar" => "إشعار من عفيفة",
                "fr" => "Notification d'Afifa",
                _ => "Notification from Afifa",
            };
            let (html, text) = email_layout(locale, title, &[], None);
            RenderedEmail {
                subject: title.to_string(),
                html,
                text,
            }
        }
    }
}

/// AF-053 (owner, 2026-12-18): the weekly group is «الحلقات» and one meeting
/// «الحلقة»; no user-facing Arabic says «سلسلة / سلاسل» (any form) or
/// «حصة / حصص». Returns the first such word in `text`. «الحصاد» and «إحصاء»
/// are other words and pass.
#[cfg(test)]
pub(crate) fn af053_banned_word(text: &str) -> Option<String> {
    for word in ["سلسل", "سلاسل"] {
        if text.contains(word) {
            return Some(word.to_string());
        }
    }
    let chars: Vec<char> = text.chars().collect();
    for i in 0..chars.len() {
        if chars[i] == 'ح' && chars.get(i + 1) == Some(&'ص') {
            let mut j = i + 2;
            if chars.get(j) == Some(&'\u{651}') {
                j += 1;
            }
            if matches!(chars.get(j), Some('ة' | 'ص' | 'ت')) {
                return Some(chars[i..=j].iter().collect());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS: &[&str] = &[
        "welcome_verify", "password_reset", "profile_completion_reminder", "first_session_guide",
        "halaqah_invite", "enrollment_requested", "enrollment_approved", "enrollment_rejected",
        "enrollment_removed", "session_reminder", "teacher_session_nudge", "session_cancelled",
        "session_rescheduled", "session_summary", "recitation_feedback", "setup_incomplete",
        "share_nudge", "new_signup_digest", "student_custom_message", "teacher_custom_message",
        "staff_invite", "certificate_issued", "university_email_code", "series_subscribed",
        "series_switched", "title_reminder", "attendance_reminder", "attendance_notice", "series_retimed",
        "change_request_decided",
    ];

    fn vars() -> TemplateVars {
        let mut v = TemplateVars::new();
        for k in [
            "name", "teacher_name", "student_name", "room_name", "halaqah_name", "session_title",
            "session_time", "session_date", "weekday", "recitation_ref", "grade_label", "recited_line",
            "corrections_summary", "next_target_line", "count", "subject", "message", "kind_label",
            "left_room_name", "where", "session_label", "what", "note",
        ] {
            v = v.with(k, "س");
        }
        for k in [
            "verify_url", "reset_url", "app_url", "session_url", "room_url", "share_url",
            "setup_url", "card_url", "whatsapp_url", "sheet_url",
        ] {
            v = v.with(k, "https://afifa.om/x");
        }
        v
    }

    /// Fix pass 1 (finding 5): every template (read from the arms of
    /// `render`), every placeholder and the list lines set to markup, quotes
    /// and a line break: nothing of it is markup in the HTML part, the text
    /// part and the subject show it as typed, and the subject is one line.
    #[test]
    fn f05_every_variable_is_escaped_in_every_template() {
        let src = include_str!("templates.rs");
        let render_fn = src
            .split("pub fn render(")
            .nth(1)
            .expect("render fn")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        let mut keys = Vec::new();
        for line in render_fn.lines() {
            if !line.starts_with("        \"") || line.starts_with("         ") {
                continue;
            }
            let arm = line.split("=>").next().unwrap_or("");
            for part in arm.split('|') {
                let k = part.trim().trim_matches('"');
                if !k.is_empty() && k.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
                    keys.push(k.to_string());
                }
            }
        }
        assert!(keys.len() >= 28, "scanner found only {keys:?}");
        let mut names: Vec<String> = render_fn
            .split("{{")
            .skip(1)
            .filter_map(|p| p.split("}}").next())
            .filter(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
            .map(str::to_string)
            .collect();
        names.sort();
        names.dedup();
        assert!(names.len() >= 25, "{names:?}");
        let evil = "<b>\"x'\r\ny";
        let mut v = TemplateVars::new().with_list_lines(vec![evil.to_string()]);
        for n in &names {
            v = v.with(n, evil);
        }
        for extra in ["meet_url", "join_url", "app_url", "session_url", "verify_url", "reset_url", "share_url", "room_url"] {
            v = v.with(extra, evil);
        }
        for key in &keys {
            for locale in ["ar", "en", "fr"] {
                let r = render(key, locale, &v);
                assert!(!r.html.contains("<b>"), "{key}/{locale}: markup in the HTML");
                assert!(!r.html.contains("\"x'"), "{key}/{locale}: a raw quote in the HTML");
                assert!(!r.subject.contains(['\r', '\n']), "{key}/{locale}: subject {:?}", r.subject);
                for entity in ["&lt;", "&quot;", "&#39;", "&amp;"] {
                    assert!(!r.subject.contains(entity), "{key}/{locale}: subject {:?}", r.subject);
                    assert!(!r.text.contains(entity), "{key}/{locale}: text has {entity}: {}", r.text);
                }
            }
        }
        // Fix pass 2 (finding 10): phase E's variables (`what`, `note`,
        // `weekday`, `decision`, the kept list) in the arms the scan above
        // cannot reach with every value set to the same text.
        let decided = |d: &str| {
            TemplateVars::new()
                .with("name", evil)
                .with("room_name", evil)
                .with("what", evil)
                .with("note", evil)
                .with("decision", d)
                .with("app_url", evil)
        };
        let series = TemplateVars::new()
            .with("scope", "series")
            .with("room_name", evil)
            .with("weekday", evil)
            .with("session_time", evil)
            .with("session_url", evil)
            .with_list_lines(vec![evil.to_string(), evil.to_string()]);
        for locale in ["ar", "en", "fr"] {
            for (key, v) in [
                ("change_request_decided", decided("approved")),
                ("change_request_decided", decided("rejected")),
                ("session_rescheduled", series.clone()),
            ] {
                let r = render(key, locale, &v);
                assert!(!r.html.contains("<b>"), "{key}/{locale}: markup in the HTML");
                assert!(!r.html.contains("\"x'"), "{key}/{locale}: a raw quote in the HTML");
                assert!(r.html.contains("&lt;b&gt;&quot;x&#39; y"), "{key}/{locale}: the value is shown: {}", r.html);
                assert!(!r.subject.contains(['\r', '\n']), "{key}/{locale}: subject {:?}", r.subject);
                for entity in ["&lt;", "&quot;", "&#39;", "&amp;"] {
                    assert!(!r.subject.contains(entity), "{key}/{locale}: subject {:?}", r.subject);
                    assert!(!r.text.contains(entity), "{key}/{locale}: text has {entity}: {}", r.text);
                }
            }
        }
        // As typed in the text and the subject (one line).
        let r = render("series_subscribed", "ar", &v);
        assert!(r.text.contains("<b>\"x' y"), "{}", r.text);
        assert!(r.subject.contains("<b>\"x' y"), "{}", r.subject);
        assert!(r.html.contains("&lt;b&gt;&quot;x&#39; y"), "{}", r.html);
    }

    /// AF-030 (plan 7.1, 7.2 rows 1-5): the join link and the fixed
    /// sentence; never a Meet address, even when a `meet_url` is passed.
    #[test]
    fn af030_mails_carry_the_join_link_and_never_a_meet_link() {
        let join = "https://afifa.om/j/k7m2-p9xd";
        let meet = "https://meet.google.com/abc-defg-hij";
        let with = |v: TemplateVars| v.with("join_url", join).with("meet_url", meet);
        for locale in ["ar", "en", "fr"] {
            let sentence = join_sentence(locale);
            let no_meet = |key: &str, r: &RenderedEmail| {
                for part in [&r.subject, &r.html, &r.text] {
                    assert!(!part.contains("meet.google.com"), "{key}/{locale}: Meet address");
                }
            };
            // Reminder to a student: the button is the join link, with the sentence.
            let r = render("session_reminder", locale, &with(vars()));
            no_meet("session_reminder", &r);
            assert!(r.html.contains(&format!("href=\"{join}\"")), "{locale}: join button");
            assert!(!r.html.contains("https://afifa.om/x"), "{locale}: the session page is not the button");
            assert!(r.html.contains(sentence) && r.text.contains(sentence), "{locale}: sentence");
            // The أميرة's own reminder: her حلقة page, and the link for her students.
            let r = render("session_reminder", locale, &with(vars()).with("audience", "teacher"));
            no_meet("session_reminder/teacher", &r);
            assert!(r.html.contains("https://afifa.om/x") && r.text.contains(join), "{locale}");
            assert!(!r.html.contains(sentence), "{locale}: the sentence is for students");
            // حضوري: the join link as the button, the place, no sentence.
            let r = render("session_reminder", locale, &with(vars()).with("place_name", "قاعة النور"));
            no_meet("session_reminder/in_person", &r);
            assert!(r.html.contains(&format!("href=\"{join}\"")) && r.html.contains("قاعة النور"), "{locale}");
            assert!(!r.html.contains(sentence), "{locale}");
            // Nudge to the أميرة: the room page, the link for her students.
            let r = render("teacher_session_nudge", locale, &with(vars()));
            no_meet("teacher_session_nudge", &r);
            assert!(r.text.contains(join) && r.html.contains("https://afifa.om/x"), "{locale}");
            // Rescheduled: the join link as the button, the sentence.
            for v in [with(vars()), with(vars()).with("scope", "series").with("weekday", "W")] {
                let r = render("session_rescheduled", locale, &v);
                no_meet("session_rescheduled", &r);
                assert!(r.html.contains(&format!("href=\"{join}\"")) && r.html.contains(sentence), "{locale}");
            }
            let r = render("session_rescheduled", locale, &with(vars()).with("delivery", "in_person"));
            assert!(!r.html.contains(sentence), "{locale}: حضوري keeps no sentence");
            // The series mails: the series page stays the button; the link and the sentence.
            for key in ["series_subscribed", "series_switched", "series_retimed"] {
                let r = render(key, locale, &with(vars()));
                no_meet(key, &r);
                assert!(r.html.contains("https://afifa.om/x"), "{key}/{locale}: button");
                assert!(r.html.contains(&format!("href=\"{join}\"")) && r.text.contains(join), "{key}/{locale}");
                assert!(r.html.contains(sentence), "{key}/{locale}");
                let r = render(key, locale, &with(vars()).with("delivery", "in_person"));
                assert!(r.text.contains(join) && !r.html.contains(sentence), "{key}/{locale}: حضوري");
            }
            let r = render("place_changed", locale, &with(vars()).with("delivery", "in_person"));
            no_meet("place_changed", &r);
            assert!(r.text.contains(join) && !r.html.contains(sentence), "{locale}");
            // Without a join link (older callers): the old button, no sentence.
            let r = render("session_reminder", locale, &vars().with("meet_url", meet));
            no_meet("session_reminder/old", &r);
            assert!(r.html.contains("https://afifa.om/x") && !r.html.contains(sentence), "{locale}");
        }
        // Plan 7.1, word for word.
        assert_eq!(
            join_sentence("ar"),
            "ادخلي إلى الحلقة من رابط عفيفة دائمًا: به يُسجَّل حضوركِ، ومنه تصلين إلى الغرفة أو إلى Google Meet أينما عُقدت الحلقة."
        );
        assert_eq!(
            join_sentence("en"),
            "Always join through the Afifa link: it records your attendance and takes you to the session wherever it is held, the Afifa room or Google Meet."
        );
        let ar = render("teacher_session_nudge", "ar", &with(vars()));
        assert!(ar.text.contains("رابط الانضمام لطالباتكِ:"), "{}", ar.text);
        let ar = render("series_subscribed", "ar", &with(vars()));
        assert!(ar.text.contains("رابط الانضمام:"), "{}", ar.text);
        assert!(ar.html.contains("dir=\"ltr\""), "the link reads left to right");
    }

    /// AF-024 phase E: the decided e-mail (approved / rejected, the note
    /// only when given) and the series variant of `session_rescheduled`.
    #[test]
    fn change_request_emails() {
        for locale in ["ar", "en", "fr"] {
            let ok = render("change_request_decided", locale, &vars().with("decision", "approved").with("what", "نقل X"));
            let no = render("change_request_decided", locale, &vars().with("decision", "rejected").with("note", "تعارض"));
            assert_ne!(ok.subject, no.subject, "{locale}");
            assert!(no.text.contains("تعارض"), "{locale}");
            let bare = render("change_request_decided", locale, &vars().with("decision", "rejected").with("note", " "));
            assert!(!bare.text.contains("{{"), "{locale}");
            let series = render("session_rescheduled", locale, &vars().with("scope", "series").with("weekday", "W"));
            let one = render("session_rescheduled", locale, &vars());
            assert_ne!(series.subject, one.subject, "{locale}");
            assert!(series.text.contains('W'), "{locale}");
        }
        let ar = render("change_request_decided", "ar", &vars().with("decision", "approved").with("what", "نقل الحلقة ٣"));
        assert!(ar.subject.starts_with("قُبل طلب التغيير"));
        assert!(ar.text.contains("نقل الحلقة ٣"));
        let ar_no = render("change_request_decided", "ar", &vars().with("decision", "rejected"));
        assert!(ar_no.subject.starts_with("لم يُقبل"));
    }

    #[test]
    fn every_email_is_arabic_rtl_and_branded() {
        for key in KEYS {
            let r = render(key, "ar", &vars());
            for part in [&r.subject, &r.html, &r.text] {
                assert!(!part.contains("{{"), "{key}: unfilled placeholder");
                assert!(!part.to_lowercase().contains("maqraa"), "{key}: old brand");
                assert!(!part.contains("المقرأة"), "{key}: old Arabic name");
            }
            assert!(r.html.contains("dir=\"rtl\" lang=\"ar\""), "{key}: not RTL");
            assert!(r.html.contains("<meta charset=\"utf-8\">"), "{key}: no charset");
            assert!(r.html.contains("logo-email.png"), "{key}: no PNG logo");
            assert!(r.html.contains("عفيفة"), "{key}: no brand name");
            assert!(!r.text.contains('<'), "{key}: HTML in plain-text part");
        }
    }

    #[test]
    fn university_email_code_has_the_code_in_the_body_only() {
        for locale in ["ar", "en", "fr"] {
            let v = vars().with("code", "042917").with("name", "ZZNAMEZZ");
            let r = render("university_email_code", locale, &v);
            assert!(!r.subject.contains("042917"), "{locale}: code in the subject");
            assert!(r.html.contains("042917"), "{locale}");
            assert!(r.text.contains("042917"), "{locale}");
            // Fixed text only: no name, no link button.
            assert!(!r.html.contains("ZZNAMEZZ") && !r.text.contains("ZZNAMEZZ"), "{locale}: name in the mail");
            assert!(!r.html.contains("https://afifa.om/x"), "{locale}");
        }
        let ar = render("university_email_code", "ar", &vars().with("code", "042917"));
        assert!(ar.html.contains("dir=\"rtl\" lang=\"ar\""));
        assert!(ar.html.contains("dir=\"ltr\""), "the code reads left to right");
        assert!(ar.subject.contains("رمز التحقق"));
    }

    /// AF-024 phase D (B8): the حضوري reminder names the place and never
    /// carries a Meet link; the online one is unchanged.
    #[test]
    fn in_person_reminder_has_the_place() {
        for locale in ["ar", "en", "fr"] {
            let v = vars().with("place_name", "قاعة النور").with("meet_url", "https://meet.google.com/x");
            let r = render("session_reminder", locale, &v);
            assert!(r.html.contains("قاعة النور") && r.text.contains("قاعة النور"), "{locale}");
            assert!(!r.html.contains("meet.google.com"), "{locale}: no Meet in person");
        }
        let ar = render("session_reminder", "ar", &vars().with("place_name", "قاعة النور"));
        assert!(ar.subject.contains("الحضورية"));
        let online = render("session_reminder", "ar", &vars());
        assert!(!online.html.contains("المكان"));
    }

    /// AF-024 phase D: the digests list their lines (escaped) and link; the
    /// attendance mails use «أخذ الحضور» / «اعتماد الحضور», never «تسجيل الحضور».
    #[test]
    fn attendance_and_title_mails() {
        let lines = vec!["«سلسلة <أ>» — الحلقة 3".to_string(), "«ب» — الحلقة 4".to_string()];
        for key in ["title_reminder", "attendance_notice"] {
            for locale in ["ar", "en", "fr"] {
                let r = render(key, locale, &vars().with_list_lines(lines.clone()));
                assert!(r.html.contains("«سلسلة &lt;أ&gt;» — الحلقة 3"), "{key} {locale}: escaped line");
                assert!(r.text.contains("«ب» — الحلقة 4"), "{key} {locale}");
                assert!(r.html.contains("https://afifa.om/x"), "{key} {locale}: link");
            }
        }
        let r = render("attendance_reminder", "ar", &vars().with("session_label", "الحلقة 7"));
        assert!(r.subject.contains("أخذ الحضور") && r.html.contains("اعتماد الحضور"));
        assert!(r.html.contains("الحلقة 7") && r.html.contains("https://afifa.om/x"));
        for key in ["title_reminder", "attendance_reminder", "attendance_notice"] {
            let r = render(key, "ar", &vars());
            assert!(!r.html.contains("تسجيل الحضور"), "{key}");
        }
    }

    /// AF-035 (plan 5.9.6): the reminder of a sheet read from Google Meet with
    /// students left says how many (`att.meet.reminderLeft`); without the
    /// count it is AF-024's text.
    #[test]
    fn attendance_reminder_left_line() {
        let r = render("attendance_reminder", "ar", &vars().with("left_count", "3"));
        assert!(r.text.contains("بقيت 3 طالبات يحتجن قراركِ في حضور حلقة اليوم."), "{}", r.text);
        for (n, line) in [
            ("1", "بقيت طالبة واحدة تحتاج قراركِ"),
            ("2", "بقيت طالبتان تحتاجان قراركِ"),
            ("10", "بقيت 10 طالبات يحتجن قراركِ"),
            ("11", "بقيت 11 طالبة تحتاج قراركِ"),
        ] {
            let r = render("attendance_reminder", "ar", &vars().with("left_count", n));
            assert!(r.text.contains(line), "{n}: {}", r.text);
        }
        let r = render("attendance_reminder", "en", &vars().with("left_count", "1"));
        assert!(r.text.contains("1 student in today's attendance still needs your decision."), "{}", r.text);
        assert!(!r.text.contains("اعتماد الحضور"), "the left line replaces the instruction");
        let r = render("attendance_reminder", "en", &vars().with("left_count", "3"));
        assert!(r.text.contains("3 students in today's attendance still need your decision."), "{}", r.text);
        let r = render("attendance_reminder", "fr", &vars().with("left_count", "3"));
        assert!(r.text.contains("3 étudiantes"), "{}", r.text);
        let r = render("attendance_reminder", "ar", &vars());
        assert!(r.text.contains("اعتماد الحضور") && !r.text.contains("بقيت"), "{}", r.text);
    }

    #[test]
    fn unknown_locale_falls_back_to_arabic() {
        let r = render("password_reset", "de", &vars());
        assert!(r.html.contains("lang=\"ar\""));
    }

    #[test]
    fn unverified_recipient_gets_no_name() {
        let named = vars().with("name", "SPAMNAME http");
        for locale in ["ar", "en", "fr"] {
            for key in KEYS {
                let unverified = named.clone().with(EMAIL_VERIFIED_VAR, "false");
                let r = render(key, locale, &unverified);
                for part in [&r.subject, &r.html, &r.text] {
                    assert!(!part.contains("SPAMNAME"), "{key}/{locale}: name shown to unverified");
                    assert!(!part.contains("{{"), "{key}/{locale}: unfilled placeholder");
                }
            }
        }
        let verified = named.clone().with(EMAIL_VERIFIED_VAR, "true");
        assert!(render("welcome_verify", "en", &verified).html.contains("SPAMNAME"));
        assert!(render("welcome_verify", "en", &named).html.contains("SPAMNAME"));
    }

    #[test]
    fn nameless_greetings_keep_their_punctuation() {
        assert_eq!(without_name("Welcome, {{name}}"), "Welcome");
        assert_eq!(without_name("Hello {{name}}"), "Hello");
        assert_eq!(without_name("Assalamu alaikum {{name}},"), "Assalamu alaikum,");
        assert_eq!(
            without_name("السلام عليكم ورحمة الله وبركاته، {{name}}،"),
            "السلام عليكم ورحمة الله وبركاته،"
        );
        assert_eq!(without_name("مرحبًا {{name}}"), "مرحبًا");
    }

    #[test]
    fn untitled_session_has_no_empty_quotes() {
        for key in ["session_cancelled", "session_rescheduled"] {
            let r = render(key, "ar", &vars().with("session_title", ""));
            assert!(!r.subject.contains("«»") && !r.html.contains("«»"), "{key}");
        }
    }

    /// AF-031 (plan 3.6): every e-mail in Arabic, and each staff invitation,
    /// names a مشرفة's role in full (only the possessive «مشرفتكِ» stands
    /// alone).
    #[test]
    fn every_email_names_the_role_in_full() {
        let bare = crate::notifications::format::bare_supervisor_words;
        let mut rendered: Vec<(String, RenderedEmail)> =
            KEYS.iter().map(|k| (k.to_string(), render(k, "ar", &vars()))).collect();
        for role in ["teacher", "supervisor", "platform_staff"] {
            rendered.push((format!("staff_invite/{role}"), render("staff_invite", "ar", &vars().with("staff_role", role))));
        }
        for (what, r) in &rendered {
            for part in [&r.subject, &r.text, &r.html] {
                assert_eq!(bare(part), Vec::<String>::new(), "{what}");
            }
        }
    }

    /// AF-019 phase 4: the staff invitation names the role.
    #[test]
    fn staff_invite_names_the_supervisor() {
        let base = TemplateVars::new().with("app_url", "https://example.test/login");
        let teacher = render("staff_invite", "ar", &base);
        assert!(teacher.text.contains("بصفة أميرة حلقات"), "{}", teacher.text);
        let sup = render("staff_invite", "ar", &base.clone().with("staff_role", "supervisor"));
        assert!(sup.text.contains("بصفة مشرفة الأميرات"), "{}", sup.text);
        assert!(!sup.text.contains("أميرة حلقات."), "{}", sup.text);
        assert!(sup.html.contains("dir=\"rtl\""));
        let en = render("staff_invite", "en", &TemplateVars::new().with("staff_role", "supervisor"));
        assert!(en.text.contains("as a teachers' supervisor"), "{}", en.text);
        let fr = render("staff_invite", "fr", &TemplateVars::new().with("staff_role", "supervisor"));
        assert!(fr.text.contains("superviseure des enseignantes"), "{}", fr.text);
        // AF-031: platform staff, by its full name, never the أميرة text.
        let staff = render("staff_invite", "ar", &base.clone().with("staff_role", "platform_staff"));
        assert!(staff.text.contains("بصفة مشرفة المنصة"), "{}", staff.text);
        assert!(!staff.text.contains("أميرة حلقات") && !staff.text.contains("مشرفة الأميرات"), "{}", staff.text);
        let en = render("staff_invite", "en", &TemplateVars::new().with("staff_role", "platform_staff"));
        assert!(en.text.contains("as platform staff"), "{}", en.text);
        let fr = render("staff_invite", "fr", &TemplateVars::new().with("staff_role", "platform_staff"));
        assert!(fr.text.contains("équipe de la plateforme"), "{}", fr.text);
    }

    /// AF-018: the certificate e-mail in three languages; the achievement line only when
    /// given, escaped in HTML; the button to "my certificates".
    #[test]
    fn certificate_issued_email() {
        let base = TemplateVars::new()
            .with("name", "فاطمة")
            .with("app_url", "https://afifa.om/certificates");
        for (locale, kind) in [
            ("ar", "شهادة إتمام"),
            ("en", "certificate of completion"),
            ("fr", "certificat d'achèvement"),
        ] {
            let v = base
                .clone()
                .with("kind_label", kind)
                .with("achievement", "حفظ <جزء> عمّ");
            let r = render("certificate_issued", locale, &v);
            assert!(r.subject.contains(kind), "{locale}: {}", r.subject);
            assert!(r.html.contains("https://afifa.om/certificates"), "{locale}");
            assert!(
                r.html.contains("حفظ &lt;جزء&gt; عمّ"),
                "{locale}: achievement escaped"
            );
            assert!(
                r.text.contains("حفظ <جزء> عمّ"),
                "{locale}: plain text unescaped"
            );
            assert!(!r.html.contains("{{") && !r.text.contains("{{"), "{locale}");
            for word in ["إجازة", "ijazah", "sanad"] {
                assert!(!r.html.contains(word), "{locale}: {word}");
            }
            let without = render(
                "certificate_issued",
                locale,
                &base.clone().with("kind_label", kind),
            );
            assert!(
                !without.html.contains("الإنجاز") && !without.html.contains("Achievement:"),
                "{locale}"
            );
        }
        let ar = render(
            "certificate_issued",
            "ar",
            &base.clone().with("kind_label", "شهادة حفظ"),
        );
        assert!(ar.html.contains("dir=\"rtl\" lang=\"ar\""));
        assert_eq!(ar.subject, "مبارك! صدرت لكِ شهادة حفظ");
        assert!(ar.html.contains("«شهاداتي»"));
    }

    /// AF-053: the words the guard refuses and the ones it lets through.
    #[test]
    fn af053_banned_word_tells_the_words_apart() {
        for w in [
            "سلسلة",
            "السلسلة",
            "سلسلتكِ",
            "سلاسل",
            "لسلاسلهن",
            "حصة",
            "الحصة",
            "حصّة",
            "الحصص",
            "حصتكِ",
        ] {
            assert!(af053_banned_word(w).is_some(), "{w}");
        }
        for w in ["الحصاد", "إحصاءات", "حصل", "الحلقات", "الحلقة"] {
            assert_eq!(af053_banned_word(w), None, "{w}");
        }
    }

    /// AF-053: every template, in Arabic, under every switch its arms read
    /// (audience, staff role, place, copy, change, scope, stage, untitled),
    /// says «الحلقات» / «الحلقة»: never «سلسلة / سلاسل» or «حصة / حصص».
    #[test]
    fn af053_no_series_or_hissa_in_any_arabic_template() {
        let variants: Vec<TemplateVars> = vec![
            vars(),
            vars().with("audience", "teacher"),
            vars().with("staff_role", "supervisor"),
            vars().with("staff_role", "platform_staff"),
            vars().with("place_name", "قاعة النور"),
            vars().with("cloned", "1"),
            vars().with("change", "slot"),
            vars().with("change", "calendar"),
            vars().with("scope", "all"),
            vars().with("scope", "series"),
            vars().with("session_title", ""),
            vars().with("session_title", "").with("scope", "series"),
            vars().with("stage", "a"),
            vars().with("stage", "a").with("audience", "teacher"),
            vars().with("stage", "b"),
            vars().with("stage", "b").with("audience", "teacher"),
        ];
        for key in KEYS {
            for v in &variants {
                let r = render(key, "ar", v);
                for (part, text) in [
                    ("subject", &r.subject),
                    ("html", &r.html),
                    ("text", &r.text),
                ] {
                    assert_eq!(af053_banned_word(text), None, "{key} {part}: {text}");
                }
            }
        }
    }

    /// AF-053: the same for every line of the templates' code (comments
    /// left out), so a branch no variant above reaches is checked too.
    #[test]
    fn af053_no_series_or_hissa_in_the_template_source() {
        let src = include_str!("templates.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        let mut offenders = Vec::new();
        for (n, line) in code.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            if let Some(word) = af053_banned_word(line) {
                offenders.push(format!("{}: {word}: {trimmed}", n + 1));
            }
        }
        assert!(offenders.is_empty(), "{offenders:#?}");
    }
}
