// SPDX-License-Identifier: AGPL-3.0-or-later

//! The certificate template document (AF-018 plan, section 3), its validation, the
//! placeholder list (section 4) and the font registry (section 2.5).
//!
//! Units are millimetres, origin top-left; `x`/`y` are the top-left corner of an element's
//! box. Every struct rejects unknown fields, so a typo in a saved document is an error, not a
//! silently ignored setting. The types serialise as-is to the frontend.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Current document version.
pub const DOC_VERSION: u32 = 1;
/// At most this many elements per document.
pub const MAX_ELEMENTS: usize = 60;
/// Longest text of one text block, in characters.
pub const MAX_TEXT_CHARS: usize = 2000;
/// Smallest QR code that phones still read reliably.
pub const MIN_QR_MM: f64 = 18.0;
/// Smallest contrast ratio (WCAG formula) between the QR's dark and light colours.
pub const MIN_QR_CONTRAST: f64 = 4.5;

// ---------------------------------------------------------------------------------------------
// Document types
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CertificateDoc {
    pub v: u32,
    pub page: Page,
    #[serde(default)]
    pub digits: Digits,
    #[serde(default)]
    pub elements: Vec<Element>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub width_mm: f64,
    pub height_mm: f64,
    #[serde(default = "default_page_color")]
    pub background_color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Background {
    pub asset_id: Uuid,
    #[serde(default)]
    pub fit: BackgroundFit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundFit {
    #[default]
    Cover,
    Contain,
    Stretch,
}

/// Digits used by the date placeholders. The serial and the numeric date are always Latin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Digits {
    #[default]
    ArabicIndic,
    Latin,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Element {
    Text(TextElement),
    Image(ImageElement),
    Qr(QrElement),
    Line(LineElement),
}

impl Element {
    pub fn id(&self) -> &str {
        match self {
            Element::Text(e) => &e.id,
            Element::Image(e) => &e.id,
            Element::Qr(e) => &e.id,
            Element::Line(e) => &e.id,
        }
    }

    /// The element's box `(x, y, w, h)` in millimetres.
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        match self {
            Element::Text(e) => (e.x, e.y, e.w, e.h),
            Element::Image(e) => (e.x, e.y, e.w, e.h),
            Element::Qr(e) => (e.x, e.y, e.size, e.size),
            Element::Line(e) => (e.x, e.y, e.w, e.thickness),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Right,
    #[default]
    Center,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Rtl,
    Ltr,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextElement {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub text: String,
    #[serde(default = "default_font")]
    pub font: String,
    #[serde(default = "default_weight")]
    pub weight: u16,
    pub size_pt: f64,
    /// Smallest size shrink may reach; defaults to half of `size_pt` (at least 6 pt).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_size_pt: Option<f64>,
    #[serde(default = "default_text_color")]
    pub color: String,
    #[serde(default)]
    pub align: Align,
    #[serde(default)]
    pub direction: Direction,
    #[serde(default = "default_line_height")]
    pub line_height: f64,
    #[serde(default = "default_max_lines")]
    pub max_lines: u32,
    /// Shrink to fit. Unset: on when the text contains a name placeholder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shrink: Option<bool>,
    #[serde(default = "default_opacity")]
    pub opacity: f64,
}

impl TextElement {
    pub fn effective_min_size_pt(&self) -> f64 {
        self.min_size_pt
            .unwrap_or_else(|| ((self.size_pt / 2.0) * 2.0).round() / 2.0)
            .max(6.0)
            .min(self.size_pt)
    }

    pub fn effective_shrink(&self) -> bool {
        self.shrink.unwrap_or_else(|| {
            parse_template(&self.text)
                .iter()
                .any(|s| matches!(s, Segment::Placeholder(p) if p.name))
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageRole {
    Logo,
    Signature,
    Stamp,
    #[default]
    Image,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    #[default]
    Contain,
    Stretch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageElement {
    pub id: String,
    #[serde(default)]
    pub role: ImageRole,
    pub asset_id: Uuid,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default)]
    pub fit: ImageFit,
    #[serde(default = "default_opacity")]
    pub opacity: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QrElement {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    #[serde(default = "default_text_color")]
    pub color: String,
    #[serde(default = "default_page_color")]
    pub background: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineElement {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub thickness: f64,
    #[serde(default = "default_text_color")]
    pub color: String,
}

fn default_page_color() -> String {
    "#FFFFFF".into()
}
fn default_text_color() -> String {
    "#1A1A1A".into()
}
fn default_font() -> String {
    "Amiri".into()
}
fn default_weight() -> u16 {
    400
}
fn default_line_height() -> f64 {
    1.5
}
fn default_max_lines() -> u32 {
    1
}
fn default_opacity() -> f64 {
    1.0
}

impl CertificateDoc {
    pub fn from_json(value: &serde_json::Value) -> Result<Self, DocError> {
        serde_json::from_value(value.clone()).map_err(|e| DocError::invalid("", e.to_string()))
    }

    pub fn from_json_str(s: &str) -> Result<Self, DocError> {
        serde_json::from_str(s).map_err(|e| DocError::invalid("", e.to_string()))
    }

    /// Asset ids the document refers to (background first, then images in order).
    pub fn asset_ids(&self) -> Vec<Uuid> {
        let mut out = Vec::new();
        if let Some(bg) = &self.page.background {
            out.push(bg.asset_id);
        }
        for e in &self.elements {
            if let Element::Image(i) = e {
                if !out.contains(&i.asset_id) {
                    out.push(i.asset_id);
                }
            }
        }
        out
    }

    /// Placeholder keys used anywhere in the document's text blocks.
    pub fn placeholders_used(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for e in &self.elements {
            if let Element::Text(t) = e {
                for seg in parse_template(&t.text) {
                    if let Segment::Placeholder(p) = seg {
                        if !out.contains(&p.key) {
                            out.push(p.key);
                        }
                    }
                }
            }
        }
        out
    }

    /// A certificate can be verified when it shows a QR code or prints its serial.
    pub fn is_verifiable(&self) -> bool {
        self.elements.iter().any(|e| matches!(e, Element::Qr(_)))
            || self.placeholders_used().contains(&"serial")
    }
}

// ---------------------------------------------------------------------------------------------
// Font registry
// ---------------------------------------------------------------------------------------------

/// A font family offered by the certificate builder.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct FontFamilyInfo {
    /// Family name as stored in the document (`font`).
    pub family: &'static str,
    pub label_ar: &'static str,
    pub label_en: &'static str,
    /// Weights offered, as stored in the document (`weight`).
    pub weights: &'static [u16],
    /// What the family is meant for.
    pub usage: &'static str,
}

/// Families and weights the renderer offers. Each pair resolves to one bundled file
/// ([`crate::fonts::BUNDLED_FACES`]); a test checks it.
pub const FONT_FAMILIES: &[FontFamilyInfo] = &[
    FontFamilyInfo {
        family: "Amiri",
        label_ar: "أميري",
        label_en: "Amiri",
        weights: &[400, 700],
        usage: "naskh: names, titles, Quranic text",
    },
    FontFamilyInfo {
        family: "IBM Plex Sans Arabic",
        label_ar: "آي بي إم بلكس",
        label_en: "IBM Plex Sans Arabic",
        weights: &[400, 600],
        usage: "body text, small print",
    },
    FontFamilyInfo {
        family: "Noto Naskh Arabic",
        label_ar: "نوتو نسخ",
        label_en: "Noto Naskh Arabic",
        weights: &[400, 700],
        usage: "body text",
    },
    FontFamilyInfo {
        family: "Cairo",
        label_ar: "القاهرة",
        label_en: "Cairo",
        weights: &[400, 700],
        usage: "modern titles",
    },
    FontFamilyInfo {
        family: "Aref Ruqaa",
        label_ar: "عارف رقعة",
        label_en: "Aref Ruqaa",
        weights: &[400, 700],
        usage: "decorative titles",
    },
    FontFamilyInfo {
        family: "Amiri Quran",
        label_ar: "أميري قرآن",
        label_en: "Amiri Quran",
        weights: &[400],
        usage: "verses",
    },
];

pub fn font_family(family: &str) -> Option<&'static FontFamilyInfo> {
    FONT_FAMILIES.iter().find(|f| f.family == family)
}

// ---------------------------------------------------------------------------------------------
// Placeholders
// ---------------------------------------------------------------------------------------------

/// How a placeholder value is isolated inside the line (plan 2.4 rule 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Isolation {
    /// Digits and Latin (serial, numeric date, address): U+2066 LRI … U+2069 PDI.
    Ltr,
    /// Names and free text: U+2068 FSI … U+2069 PDI.
    FirstStrong,
}

/// What a placeholder needs at issue time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Requirement {
    Room,
    Achievement,
    Grade,
    /// AF-049 phase B3 (A5): filled only in a course series (a halaqah of a
    /// مقرر). Without a halaqah the issue is refused as for [`Self::Room`];
    /// in a free halaqah the value stays empty (`course_surah` also in a
    /// مقرر with no سورة).
    Course,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PlaceholderInfo {
    pub key: &'static str,
    pub label_ar: &'static str,
    pub label_en: &'static str,
    /// Example shown in the "insert field" menu (Latin digits; dates follow `digits`).
    pub example: &'static str,
    pub isolation: Isolation,
    /// A date written with words: the document's `digits` applies.
    pub date: bool,
    /// A person's name: text blocks using it shrink to fit by default.
    pub name: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requires: Option<Requirement>,
}

#[allow(clippy::too_many_arguments)]
const fn ph(
    key: &'static str,
    label_ar: &'static str,
    label_en: &'static str,
    example: &'static str,
    isolation: Isolation,
    date: bool,
    name: bool,
    requires: Option<Requirement>,
) -> PlaceholderInfo {
    PlaceholderInfo {
        key,
        label_ar,
        label_en,
        example,
        isolation,
        date,
        name,
        requires,
    }
}

use Isolation::{FirstStrong, Ltr};

#[rustfmt::skip]
pub const PLACEHOLDERS: &[PlaceholderInfo] = &[
    ph("student_full_name", "اسم الطالبة الرباعي", "Student full name", "فاطمة بنت سالم بن حمد البوسعيدية", FirstStrong, false, true, None),
    ph("student_short_name", "اسم الطالبة المختصر", "Student short name", "فاطمة البوسعيدية", FirstStrong, false, true, None),
    ph("teacher_full_name", "اسم المعلّمة الرباعي", "Teacher full name", "نورة بنت سيف الحارثية", FirstStrong, false, true, Some(Requirement::Room)),
    ph("teacher_name", "اسم المعلّمة المختصر", "Teacher short name", "نورة الحارثية", FirstStrong, false, true, Some(Requirement::Room)),
    ph("room_name", "اسم سلسلة الحلقات", "Halaqah name", "حلقة نور البيان", FirstStrong, false, false, Some(Requirement::Room)),
    // AF-049 phase B3 (A5): the مقرر of a course series.
    ph("course_name", "اسم المقرر", "Course name", "مقرر سورة الملك", FirstStrong, false, false, Some(Requirement::Course)),
    ph("course_surah", "سورة المقرر", "Course surah", "سورة الملك", FirstStrong, false, false, Some(Requirement::Course)),
    ph("academic_year", "العام الدراسي", "Academic year", "1448هـ", FirstStrong, false, false, Some(Requirement::Course)),
    ph("achievement","الإنجاز", "Achievement", "حفظ جزء عمّ", FirstStrong, false, false, Some(Requirement::Achievement)),
    ph("grade", "التقدير", "Grade", "ممتاز", FirstStrong, false, false, Some(Requirement::Grade)),
    ph("date_hijri", "التاريخ الهجري", "Hijri date", "3 رجب 1448 هـ", FirstStrong, true, false, None),
    ph("date_gregorian", "التاريخ الميلادي", "Gregorian date", "12 ديسمبر 2026 م", FirstStrong, true, false, None),
    ph("date_gregorian_numeric", "التاريخ الميلادي بالأرقام", "Gregorian date (numeric)", "2026-12-12", Ltr, false, false, None),
    ph("serial", "رقم الشهادة", "Serial", "AF-SAMPL-E0000", Ltr, false, false, None),
    ph("verify_url", "رابط التحقق", "Verification address", "afifa.om/c/AF-SAMPL-E0000", Ltr, false, false, None),
];

pub fn placeholder(key: &str) -> Option<&'static PlaceholderInfo> {
    PLACEHOLDERS.iter().find(|p| p.key == key)
}

/// One piece of a text block: literal text or a placeholder.
#[derive(Debug, Clone, PartialEq)]
pub enum Segment<'a> {
    Literal(&'a str),
    Placeholder(&'static PlaceholderInfo),
    /// `{{…}}` whose key is not in [`PLACEHOLDERS`].
    Unknown(&'a str),
}

/// Longest text between `{{` and `}}` still read as a placeholder attempt.
const MAX_TOKEN_CHARS: usize = 64;

/// Split a text block into literal text and `{{key}}` placeholders. Spaces around the key are
/// tolerated (`{{ serial }}`); any other `{{…}}` on one line is returned as [`Segment::Unknown`]
/// so that saving fails instead of printing the braces.
pub fn parse_template(text: &str) -> Vec<Segment<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut literal_start = 0usize;
    let mut offset = 0usize;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        let close = after
            .find("}}")
            .filter(|&c| c <= MAX_TOKEN_CHARS && !after[..c].contains('\n'));
        match close {
            Some(c) => {
                let abs_open = offset + open;
                if abs_open > literal_start {
                    out.push(Segment::Literal(&text[literal_start..abs_open]));
                }
                let inner = &after[..c];
                match placeholder(inner.trim()) {
                    Some(p) => out.push(Segment::Placeholder(p)),
                    None => out.push(Segment::Unknown(inner)),
                }
                let consumed = open + 2 + c + 2;
                offset += consumed;
                rest = &rest[consumed..];
                literal_start = offset;
            }
            None => {
                let consumed = open + 2;
                offset += consumed;
                rest = &rest[consumed..];
            }
        }
    }
    if literal_start < text.len() {
        out.push(Segment::Literal(&text[literal_start..]));
    }
    out
}

/// Resolved placeholder values, keyed by placeholder key. Stored as-is in a certificate's
/// snapshot. Dates are kept with Latin digits; the document's `digits` applies at render time.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Values(pub BTreeMap<String, String>);

impl Values {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, key: &str, value: impl Into<String>) -> Self {
        self.0.insert(key.to_string(), value.into());
        self
    }

    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        self.0.insert(key.to_string(), value.into());
    }

    pub fn get(&self, key: &str) -> &str {
        self.0.get(key).map(String::as_str).unwrap_or("")
    }
}

/// A four-part name of the longest length AF-017 allows (4 × 20 characters + 3 spaces).
pub const LONG_SAMPLE_NAME: &str =
    "فاطمة الزهراء البتول عبد العزيز بن سليمان عبد اللطيف بن سليمان آل بوسعيد البوسعيدية";

/// Sample values for the builder preview (plan section 4). `public_host` is the site host
/// without scheme, e.g. `afifa.om`.
pub fn sample_values(today: chrono::NaiveDate, public_host: &str, long_name: bool) -> Values {
    use chrono::Datelike;
    let (hy, hm, hd) = super::hijri::gregorian_to_hijri(today);
    let serial = "AF-SAMPL-E0000";
    Values::new()
        .with(
            "student_full_name",
            if long_name {
                LONG_SAMPLE_NAME
            } else {
                "فاطمة بنت سالم بن حمد البوسعيدية"
            },
        )
        .with("student_short_name", "فاطمة البوسعيدية")
        .with("teacher_full_name", "نورة بنت سيف الحارثية")
        .with("teacher_name", "نورة الحارثية")
        .with("room_name", "حلقة نور البيان")
        .with("course_name", "مقرر سورة الملك")
        .with("course_surah", "سورة الملك")
        .with("academic_year", "1448هـ")
        .with("achievement", "حفظ جزء عمّ")
        .with("grade", "ممتاز")
        .with("date_hijri", super::hijri::format_hijri(hy, hm, hd))
        .with(
            "date_gregorian",
            super::hijri::format_gregorian(today.year(), today.month(), today.day()),
        )
        .with(
            "date_gregorian_numeric",
            today.format("%Y-%m-%d").to_string(),
        )
        .with("serial", serial)
        .with("verify_url", format!("{public_host}/c/{serial}"))
}

// ---------------------------------------------------------------------------------------------
// Ijazah wording (plan section 1)
// ---------------------------------------------------------------------------------------------

/// Words that would present a certificate as an ijazah. Matched as whole words after
/// stripping tashkeel and tatweel and unifying alef and taa-marbuta forms.
pub const IJAZAH_WORDS: &[&str] = &[
    "إجازة",
    "اجازة",
    "إجازه",
    "الإجازة",
    "مجازة",
    "مجاز",
    "أجيزت",
    "أجزت",
    "بالسند",
    "السند المتصل",
    "ijazah",
    "ijaza",
    "idjaza",
    "sanad",
];

fn is_tashkeel(c: char) -> bool {
    matches!(c,
        '\u{0610}'..='\u{061A}'
        | '\u{064B}'..='\u{065F}'
        | '\u{0670}'
        | '\u{06D6}'..='\u{06DC}'
        | '\u{06DF}'..='\u{06E8}'
        | '\u{06EA}'..='\u{06ED}'
        | '\u{08D3}'..='\u{08FF}'
        | '\u{0640}' // tatweel
    )
}

fn fold_char(c: char) -> char {
    match c {
        'أ' | 'إ' | 'آ' | 'ٱ' | 'ٲ' | 'ٳ' => 'ا',
        'ة' => 'ه',
        'ى' => 'ي',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

/// Words of `text` after folding, for the ijazah check.
fn folded_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        if is_tashkeel(c) || super::layout::is_bidi_control(c) || c == '\u{200C}' || c == '\u{200D}'
        {
            continue;
        }
        if c.is_alphanumeric() {
            cur.push(fold_char(c));
        } else if !cur.is_empty() {
            words.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

fn folded_phrase(p: &str) -> Vec<String> {
    folded_words(p)
}

/// The first ijazah word found in `text`, if any. A leading conjunction («و», «ف») on a word is
/// also tried, so «والإجازة» is caught.
pub fn find_ijazah_word(text: &str) -> Option<&'static str> {
    let words = folded_words(text);
    let variants: Vec<Vec<String>> = words
        .iter()
        .map(|w| {
            let mut v = vec![w.clone()];
            for prefix in ['و', 'ف'] {
                if let Some(stripped) = w.strip_prefix(prefix) {
                    if stripped.chars().count() >= 3 {
                        v.push(stripped.to_string());
                    }
                }
            }
            v
        })
        .collect();
    for entry in IJAZAH_WORDS {
        let phrase = folded_phrase(entry);
        if phrase.is_empty() || phrase.len() > words.len() {
            continue;
        }
        for start in 0..=(words.len() - phrase.len()) {
            let hit = phrase.iter().enumerate().all(|(k, pw)| {
                if k == 0 {
                    variants[start].iter().any(|v| v == pw)
                } else {
                    &words[start + k] == pw
                }
            });
            if hit {
                return Some(entry);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------------------------

/// A validation failure. `code` is the API error code; `path` points at the field
/// (`elements[3].size_pt`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocError {
    pub code: &'static str,
    pub path: String,
    pub message: String,
}

impl DocError {
    pub fn invalid(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: "certificate_invalid_doc",
            path: path.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for DocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} at {}: {}", self.code, self.path, self.message)
    }
}

impl std::error::Error for DocError {}

/// Switches for [`CertificateDoc::validate`].
#[derive(Debug, Clone, Copy)]
pub struct ValidateOptions {
    /// `CERTIFICATES_BLOCK_IJAZAH_WORDS` (default true).
    pub block_ijazah_words: bool,
}

impl Default for ValidateOptions {
    fn default() -> Self {
        Self {
            block_ijazah_words: true,
        }
    }
}

pub fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

pub fn parse_hex_color(s: &str) -> Option<(u8, u8, u8)> {
    if !is_hex_color(s) {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some((p(1)?, p(3)?, p(5)?))
}

fn relative_luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let ch = |v: u8| {
        let c = v as f64 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)
}

/// WCAG contrast ratio of two `#RRGGBB` colours (1.0 to 21.0).
pub fn contrast_ratio(a: &str, b: &str) -> Option<f64> {
    let la = relative_luminance(parse_hex_color(a)?);
    let lb = relative_luminance(parse_hex_color(b)?);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    Some((hi + 0.05) / (lo + 0.05))
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

struct Checker {
    errors: Vec<DocError>,
}

impl Checker {
    fn range(&mut self, path: &str, v: f64, min: f64, max: f64) {
        if !v.is_finite() || v < min || v > max {
            self.errors.push(DocError::invalid(
                path,
                format!("must be between {min} and {max}"),
            ));
        }
    }

    fn color(&mut self, path: &str, v: &str) {
        if !is_hex_color(v) {
            self.errors
                .push(DocError::invalid(path, "must be a colour #RRGGBB"));
        }
    }

    /// Coordinates may leave the page a little (bleed) but must stay sane.
    fn position(&mut self, path: &str, x: f64, y: f64) {
        self.range(&format!("{path}.x"), x, -1000.0, 1000.0);
        self.range(&format!("{path}.y"), y, -1000.0, 1000.0);
    }
}

impl CertificateDoc {
    /// Check a document before saving it. Returns every problem found, the first one first.
    pub fn validate(&self, opts: ValidateOptions) -> Result<(), Vec<DocError>> {
        let mut c = Checker { errors: Vec::new() };
        if self.v != DOC_VERSION {
            c.errors
                .push(DocError::invalid("v", format!("must be {DOC_VERSION}")));
        }
        c.range("page.width_mm", self.page.width_mm, 100.0, 600.0);
        c.range("page.height_mm", self.page.height_mm, 100.0, 600.0);
        c.color("page.background_color", &self.page.background_color);
        if self.elements.len() > MAX_ELEMENTS {
            c.errors.push(DocError::invalid(
                "elements",
                format!("at most {MAX_ELEMENTS} elements"),
            ));
        }
        let mut ids = HashSet::new();
        for (i, e) in self.elements.iter().enumerate() {
            let path = format!("elements[{i}]");
            if !is_valid_id(e.id()) {
                c.errors.push(DocError::invalid(
                    format!("{path}.id"),
                    "1 to 40 characters: letters, digits, _ or -",
                ));
            } else if !ids.insert(e.id().to_string()) {
                c.errors
                    .push(DocError::invalid(format!("{path}.id"), "duplicate id"));
            }
            match e {
                Element::Text(t) => validate_text(&mut c, &path, t, opts),
                Element::Image(im) => {
                    c.position(&path, im.x, im.y);
                    c.range(&format!("{path}.w"), im.w, 1.0, 1000.0);
                    c.range(&format!("{path}.h"), im.h, 1.0, 1000.0);
                    c.range(&format!("{path}.opacity"), im.opacity, 0.0, 1.0);
                }
                Element::Qr(q) => {
                    c.position(&path, q.x, q.y);
                    let max = self.page.width_mm.min(self.page.height_mm);
                    if q.size.is_finite() && q.size < MIN_QR_MM {
                        c.errors.push(DocError::invalid(
                            format!("{path}.size"),
                            format!("a QR code must be at least {MIN_QR_MM} mm"),
                        ));
                    } else {
                        c.range(
                            &format!("{path}.size"),
                            q.size,
                            MIN_QR_MM,
                            max.max(MIN_QR_MM),
                        );
                    }
                    c.color(&format!("{path}.color"), &q.color);
                    c.color(&format!("{path}.background"), &q.background);
                    if let (Some(dark), Some(light)) =
                        (parse_hex_color(&q.color), parse_hex_color(&q.background))
                    {
                        let ratio = contrast_ratio(&q.color, &q.background).unwrap_or(1.0);
                        if relative_luminance(dark) >= relative_luminance(light)
                            || ratio < MIN_QR_CONTRAST
                        {
                            c.errors.push(DocError::invalid(
                                format!("{path}.color"),
                                format!(
                                    "the QR code needs a dark colour on a light background (contrast {ratio:.1}, at least {MIN_QR_CONTRAST})"
                                ),
                            ));
                        }
                    }
                }
                Element::Line(l) => {
                    c.position(&path, l.x, l.y);
                    c.range(&format!("{path}.w"), l.w, 1.0, 1000.0);
                    c.range(&format!("{path}.thickness"), l.thickness, 0.1, 5.0);
                    c.color(&format!("{path}.color"), &l.color);
                }
            }
        }
        if c.errors.is_empty() {
            Ok(())
        } else {
            Err(c.errors)
        }
    }

    /// Extra checks before publishing: the certificate must be verifiable (a QR element or
    /// the `{{serial}}` placeholder). Missing glyphs are checked by the renderer.
    pub fn validate_publishable(&self, opts: ValidateOptions) -> Result<(), Vec<DocError>> {
        self.validate(opts)?;
        if !self.is_verifiable() {
            return Err(vec![DocError {
                code: "certificate_not_verifiable",
                path: "elements".into(),
                message: "add a QR code or the {{serial}} field".into(),
            }]);
        }
        Ok(())
    }
}

fn validate_text(c: &mut Checker, path: &str, t: &TextElement, opts: ValidateOptions) {
    c.position(path, t.x, t.y);
    c.range(&format!("{path}.w"), t.w, 1.0, 1000.0);
    c.range(&format!("{path}.h"), t.h, 1.0, 1000.0);
    match font_family(&t.font) {
        None => c.errors.push(DocError::invalid(
            format!("{path}.font"),
            format!("unknown font {:?}", t.font),
        )),
        Some(f) if !f.weights.contains(&t.weight) => c.errors.push(DocError::invalid(
            format!("{path}.weight"),
            format!("{} offers weights {:?}", f.family, f.weights),
        )),
        Some(_) => {}
    }
    c.range(&format!("{path}.size_pt"), t.size_pt, 6.0, 200.0);
    if let Some(min) = t.min_size_pt {
        c.range(&format!("{path}.min_size_pt"), min, 6.0, t.size_pt.max(6.0));
    }
    c.color(&format!("{path}.color"), &t.color);
    c.range(&format!("{path}.line_height"), t.line_height, 1.0, 3.0);
    if !(1..=12).contains(&t.max_lines) {
        c.errors.push(DocError::invalid(
            format!("{path}.max_lines"),
            "must be between 1 and 12",
        ));
    }
    c.range(&format!("{path}.opacity"), t.opacity, 0.0, 1.0);
    if t.text.chars().count() > MAX_TEXT_CHARS {
        c.errors.push(DocError::invalid(
            format!("{path}.text"),
            format!("at most {MAX_TEXT_CHARS} characters"),
        ));
    }
    let mut fixed = String::new();
    for seg in parse_template(&t.text) {
        match seg {
            Segment::Unknown(key) => c.errors.push(DocError {
                code: "certificate_unknown_placeholder",
                path: format!("{path}.text"),
                message: format!("unknown field {{{{{}}}}}", key.trim()),
            }),
            Segment::Literal(s) => {
                fixed.push_str(s);
                fixed.push(' ');
            }
            Segment::Placeholder(_) => fixed.push(' '),
        }
    }
    if opts.block_ijazah_words {
        if let Some(word) = find_ijazah_word(&fixed) {
            c.errors.push(DocError {
                code: "certificate_ijazah_wording",
                path: format!("{path}.text"),
                message: format!(
                    "«{word}»: الشهادات لا تُسمّى إجازة؛ الإجازة القرآنية بالسند لا تصدر عن المنصة"
                ),
            });
        }
    }
}

/// Check free text typed by staff (template name, achievement, grade) for ijazah wording.
pub fn check_free_text(path: &str, text: &str, opts: ValidateOptions) -> Result<(), DocError> {
    if !opts.block_ijazah_words {
        return Ok(());
    }
    match find_ijazah_word(text) {
        Some(word) => Err(DocError {
            code: "certificate_ijazah_wording",
            path: path.into(),
            message: format!(
                "«{word}»: الشهادات لا تُسمّى إجازة؛ الإجازة القرآنية بالسند لا تصدر عن المنصة"
            ),
        }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests;
