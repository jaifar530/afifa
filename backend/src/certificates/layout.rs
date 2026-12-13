// SPDX-License-Identifier: AGPL-3.0-or-later

//! Text layout for certificates: cleaning, bidi marks, digits, measuring, wrapping and
//! shrink-to-fit (AF-018 plan 2.4, rules 2 to 7 and 12).
//!
//! `usvg 0.45.1` lays every `<text>` out as a left-to-right paragraph and ignores the
//! `direction` attribute, so the renderer:
//! - puts each laid-out line in its own `<text>` and wraps it in U+202B RLE … U+202C PDF
//!   (U+202A LRE … PDF for a left-to-right block);
//! - isolates placeholder values (U+2066 LRI or U+2068 FSI … U+2069 PDI) so a date, a serial
//!   or a Latin name keeps its order inside an Arabic line;
//! - strips every bidi control typed by a user, then adds only its own;
//! - breaks lines itself, measuring each candidate line through usvg with the same fonts.

use std::collections::HashMap;

use resvg::usvg;

use super::doc::{parse_template, Digits, Direction, Isolation, Segment, TextElement, Values};
use crate::fonts;

pub const LRE: char = '\u{202A}';
pub const RLE: char = '\u{202B}';
pub const PDF: char = '\u{202C}';
pub const LRI: char = '\u{2066}';
pub const RLI: char = '\u{2067}';
pub const FSI: char = '\u{2068}';
pub const PDI: char = '\u{2069}';

/// Millimetres per typographic point.
pub const PT_TO_MM: f64 = 25.4 / 72.0;
/// Shrink-to-fit step.
pub const SHRINK_STEP_PT: f64 = 0.5;
/// Width and height tolerance when deciding whether text fits its box (mm).
const FIT_EPSILON_MM: f64 = 0.01;

/// The font acceptance sample (plan 2.5): a four-part name, a mixed Arabic/Latin line,
/// Arabic-Indic digits and a fully vowelled verse.
pub const FONT_ACCEPTANCE_SAMPLE: [&str; 4] = [
    "فاطمة بنت سالم بن حمد البوسعيدية",
    "أتمّت المستوى 3 من برنامج Tajweed بتاريخ 2026-12-12",
    "١٢٣٤٥٦٧٨٩٠",
    "بِسْمِ ٱللَّهِ ٱلرَّحْمَٰنِ ٱلرَّحِيمِ",
];

// ---------------------------------------------------------------------------------------------
// Cleaning
// ---------------------------------------------------------------------------------------------

/// Bidi formatting characters a user may type; all are removed before layout (rule 5).
pub fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}'
    )
}

/// Arabic combining marks (harakat, Quranic annotation and waqf marks).
pub fn is_arabic_mark(c: char) -> bool {
    matches!(c,
        '\u{0610}'..='\u{061A}'
        | '\u{064B}'..='\u{065F}'
        | '\u{0670}'
        | '\u{06D6}'..='\u{06DC}'
        | '\u{06DF}'..='\u{06E4}'
        | '\u{06E7}'..='\u{06E8}'
        | '\u{06EA}'..='\u{06ED}'
        | '\u{0897}'..='\u{089F}'
        | '\u{08CA}'..='\u{08E1}'
        | '\u{08E3}'..='\u{08FF}'
    )
}

/// Characters that draw nothing and need no glyph.
fn is_ignorable(c: char) -> bool {
    is_bidi_control(c)
        || c.is_whitespace()
        || matches!(
            c,
            '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{FE00}'..='\u{FE0F}'
        )
}

/// Clean user text: unify line breaks, drop bidi controls and other control characters,
/// turn tabs into spaces, and attach a combining mark typed after a space to the word before
/// it (a waqf mark after a space would otherwise float alone above the gap).
/// With `keep_newlines` false, line breaks become spaces (placeholder values are one line).
pub fn clean_text(s: &str, keep_newlines: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        let c = match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                '\n'
            }
            '\u{2028}' | '\u{2029}' | '\u{0085}' => '\n',
            '\t' => ' ',
            _ => c,
        };
        if c == '\n' {
            out.push(if keep_newlines { '\n' } else { ' ' });
            continue;
        }
        if is_bidi_control(c) || c.is_control() || c == '\u{FEFF}' {
            continue;
        }
        if is_arabic_mark(c) {
            // Remove the spaces between the mark and the letter before it.
            let trimmed_len = out.trim_end_matches([' ', '\u{00A0}']).len();
            if trimmed_len < out.len() && trimmed_len > 0 {
                out.truncate(trimmed_len);
            }
        }
        out.push(c);
    }
    out
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Isolate Latin-digit groups joined by `-` or `+` typed in fixed text («2026-12-12»,
/// «1-5», «+968-24»). After an Arabic letter the bidi algorithm turns such digits into Arabic
/// numbers and the hyphens into right-to-left neutrals, so «2026-12-12» shows as «12-12-2026»
/// (it does so in browsers too). An LRI … PDI isolate keeps the typed order. Slashes, colons
/// and dots already keep a number together («1447/9/1», «10:30») and are left alone.
pub fn isolate_typed_numbers(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        let starts_run = chars[i].is_ascii_digit()
            || (matches!(chars[i], '+') && chars.get(i + 1).is_some_and(|c| c.is_ascii_digit()));
        if !starts_run || (i > 0 && (chars[i - 1].is_ascii_alphanumeric())) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        // Scan digits ( [-+] digits )*
        let mut j = i;
        if chars[j] == '+' {
            j += 1;
        }
        let mut groups = 0;
        let mut end = i;
        loop {
            let start_digits = j;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            if j == start_digits {
                break;
            }
            groups += 1;
            end = j;
            if j + 1 < chars.len() && matches!(chars[j], '-' | '+') && chars[j + 1].is_ascii_digit()
            {
                j += 1;
            } else {
                break;
            }
        }
        if groups >= 2 || (groups == 1 && chars[i] == '+') {
            out.push(LRI);
            out.extend(&chars[i..end]);
            out.push(PDI);
        } else {
            out.extend(&chars[i..end.max(i + 1)]);
        }
        i = end.max(i + 1);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Digits and isolation
// ---------------------------------------------------------------------------------------------

/// `0-9` → `٠-٩`.
pub fn to_arabic_indic(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32('٠' as u32 + (c as u32 - '0' as u32)).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// `٠-٩` and `۰-۹` → `0-9`.
pub fn to_latin_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '٠'..='٩' => char::from_u32('0' as u32 + (c as u32 - '٠' as u32)).unwrap_or(c),
            '۰'..='۹' => char::from_u32('0' as u32 + (c as u32 - '۰' as u32)).unwrap_or(c),
            _ => c,
        })
        .collect()
}

pub fn apply_digits(s: &str, digits: Digits) -> String {
    match digits {
        Digits::ArabicIndic => to_arabic_indic(&to_latin_digits(s)),
        Digits::Latin => to_latin_digits(s),
    }
}

/// Wrap a value in its isolate (rule 4). An empty value stays empty.
pub fn isolate(value: &str, isolation: Isolation) -> String {
    if value.is_empty() {
        return String::new();
    }
    let open = match isolation {
        Isolation::Ltr => LRI,
        Isolation::FirstStrong => FSI,
    };
    format!("{open}{value}{PDI}")
}

/// The logical paragraphs of a text block: admin text cleaned, placeholders replaced by their
/// cleaned and isolated values, dates converted to the document's digits, spaces collapsed.
/// Paragraphs are separated by the newlines typed in the block; an empty paragraph is kept
/// (it is an empty line).
pub fn resolve_paragraphs(text: &str, values: &Values, digits: Digits) -> Vec<String> {
    let mut joined = String::new();
    for seg in parse_template(text) {
        match seg {
            Segment::Literal(s) => joined.push_str(&isolate_typed_numbers(&clean_text(s, true))),
            Segment::Placeholder(p) => {
                let mut v = collapse_spaces(&clean_text(values.get(p.key), false));
                if p.date {
                    v = apply_digits(&v, digits);
                }
                joined.push_str(&isolate(&v, p.isolation));
            }
            // Unknown placeholders are refused when a document is saved; never print them.
            Segment::Unknown(_) => {}
        }
    }
    let trimmed = joined.trim_end_matches(['\n', ' ']);
    trimmed
        .split('\n')
        .map(|p| {
            p.split([' ', '\u{00A0}'])
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Measuring
// ---------------------------------------------------------------------------------------------

/// Font size of the measuring SVG. usvg widens a zero-advance cluster (the RLE/PDF glyphs of
/// Amiri) to one user unit in the text bounding box; at 1000 units that is 0.001 em.
const MEASURE_SIZE: f32 = 1000.0;

pub fn xml_escape(s: &str) -> String {
    crate::api::handlers::share_card::xml_escape(s)
}

/// `font-family` attribute value for a bundled family (quoted: names contain spaces).
pub fn family_attr(family: &str) -> String {
    format!("'{}'", family.replace(['\'', '"'], ""))
}

/// Measures line widths through usvg with the shared fonts, as the renderer draws them.
/// Widths are cached per family, weight and line at a reference size and scaled linearly
/// (usvg applies no hinting, so advances scale exactly with the font size).
pub struct Measurer {
    opt: usvg::Options<'static>,
    cache: HashMap<(String, u16, String), f32>,
    /// Number of usvg parses made (cache misses).
    pub parses: usize,
}

impl Default for Measurer {
    fn default() -> Self {
        Self::new()
    }
}

impl Measurer {
    pub fn new() -> Self {
        Self {
            opt: fonts::usvg_options(),
            cache: HashMap::new(),
            parses: 0,
        }
    }

    pub fn options(&self) -> &usvg::Options<'static> {
        &self.opt
    }

    /// Advance width of `line` (marks included) at a font size of one user unit.
    pub fn unit_width(&mut self, family: &str, weight: u16, line: &str) -> f32 {
        if line.chars().all(is_ignorable) {
            return 0.0;
        }
        let key = (family.to_string(), weight, line.to_string());
        if let Some(w) = self.cache.get(&key) {
            return *w;
        }
        self.parses += 1;
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><text x="0" y="0" font-family="{f}" font-weight="{weight}" font-size="{MEASURE_SIZE}">{t}</text></svg>"#,
            f = family_attr(family),
            t = xml_escape(line),
        );
        let w = usvg::Tree::from_str(&svg, &self.opt)
            .ok()
            .and_then(|tree| first_text(tree.root()).map(|t| t.bounding_box().width()))
            .unwrap_or(0.0)
            / MEASURE_SIZE;
        self.cache.insert(key, w);
        w
    }

    /// Width in millimetres of `line` at `size_pt`.
    pub fn width_mm(&mut self, family: &str, weight: u16, line: &str, size_pt: f64) -> f64 {
        self.unit_width(family, weight, line) as f64 * size_pt * PT_TO_MM
    }
}

/// First `<text>` node of a tree, depth first.
pub fn first_text(group: &usvg::Group) -> Option<&usvg::Text> {
    for node in group.children() {
        match node {
            usvg::Node::Text(t) => return Some(t),
            usvg::Node::Group(g) => {
                if let Some(t) = first_text(g) {
                    return Some(t);
                }
            }
            _ => {}
        }
    }
    None
}

/// Ascender and descender of a face as fractions of the em (descender negative).
pub fn face_metrics(family: &str, weight: u16) -> (f64, f64) {
    let db = fonts::font_db();
    fonts::query_face(family, weight)
        .and_then(|id| {
            db.with_face_data(id, |data, index| {
                let face = ttf_parser::Face::parse(data, index).ok()?;
                let upem = face.units_per_em() as f64;
                Some((
                    face.ascender() as f64 / upem,
                    face.descender() as f64 / upem,
                ))
            })
            .flatten()
        })
        .unwrap_or((0.8, -0.2))
}

// ---------------------------------------------------------------------------------------------
// Wrapping and shrink
// ---------------------------------------------------------------------------------------------

/// A word of a paragraph with the isolates open before and after it.
#[derive(Debug, Clone)]
struct Word {
    text: String,
    open_before: Vec<char>,
    open_after: Vec<char>,
}

fn split_words(paragraph: &str) -> Vec<Word> {
    let mut stack: Vec<char> = Vec::new();
    let mut words = Vec::new();
    for w in paragraph.split(' ').filter(|w| !w.is_empty()) {
        let before = stack.clone();
        for c in w.chars() {
            match c {
                LRI | RLI | FSI => stack.push(c),
                PDI => {
                    stack.pop();
                }
                _ => {}
            }
        }
        words.push(Word {
            text: w.to_string(),
            open_before: before,
            open_after: stack.clone(),
        });
    }
    words
}

/// The text of one laid-out line: embedding open, the isolates still open from the previous
/// line re-opened, the words, the isolates closed, embedding closed.
fn line_text(words: &[Word], direction: Direction) -> String {
    let (Some(first), Some(last)) = (words.first(), words.last()) else {
        return String::new();
    };
    let mut s = String::new();
    s.push(match direction {
        Direction::Rtl => RLE,
        Direction::Ltr => LRE,
    });
    s.extend(first.open_before.iter());
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        s.push_str(&w.text);
    }
    for _ in &last.open_after {
        s.push(PDI);
    }
    s.push(PDF);
    s
}

/// What [`layout_block`] needs from a text element.
#[derive(Debug, Clone)]
pub struct BlockSpec<'a> {
    pub family: &'a str,
    pub weight: u16,
    pub size_pt: f64,
    pub min_size_pt: f64,
    pub shrink: bool,
    pub max_lines: u32,
    pub line_height: f64,
    pub direction: Direction,
    pub box_w_mm: f64,
    pub box_h_mm: f64,
}

impl<'a> BlockSpec<'a> {
    pub fn from_element(t: &'a TextElement) -> Self {
        Self {
            family: &t.font,
            weight: t.weight,
            size_pt: t.size_pt,
            min_size_pt: t.effective_min_size_pt(),
            shrink: t.effective_shrink(),
            max_lines: t.max_lines,
            line_height: t.line_height,
            direction: t.direction,
            box_w_mm: t.w,
            box_h_mm: t.h,
        }
    }
}

/// The laid-out lines of a text block.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockLayout {
    /// One string per line, each wrapped in its embedding marks; an empty line is "".
    pub lines: Vec<String>,
    pub widths_mm: Vec<f64>,
    pub size_pt: f64,
    /// Smaller than the block's size because of shrink to fit.
    pub shrunk: bool,
    /// Does not fit the box (too wide, too many lines or too tall) even at the minimum size.
    pub overflow: bool,
}

impl BlockLayout {
    pub fn line_height_mm(&self, spec: &BlockSpec) -> f64 {
        self.size_pt * PT_TO_MM * spec.line_height
    }
}

fn wrap_at(
    m: &mut Measurer,
    spec: &BlockSpec,
    paragraphs: &[Vec<Word>],
    size_pt: f64,
) -> (Vec<String>, Vec<f64>) {
    let mut lines = Vec::new();
    let mut widths = Vec::new();
    for words in paragraphs {
        if words.is_empty() {
            lines.push(String::new());
            widths.push(0.0);
            continue;
        }
        let mut start = 0usize;
        let mut end = 1usize; // words[start..end] is the current line, never empty
        let mut cur_text = line_text(&words[start..end], spec.direction);
        let mut cur_w = m.width_mm(spec.family, spec.weight, &cur_text, size_pt);
        while end < words.len() {
            let cand = line_text(&words[start..end + 1], spec.direction);
            let w = m.width_mm(spec.family, spec.weight, &cand, size_pt);
            if w > spec.box_w_mm + FIT_EPSILON_MM {
                lines.push(std::mem::take(&mut cur_text));
                widths.push(cur_w);
                start = end;
                end = start + 1;
                cur_text = line_text(&words[start..end], spec.direction);
                cur_w = m.width_mm(spec.family, spec.weight, &cur_text, size_pt);
            } else {
                end += 1;
                cur_text = cand;
                cur_w = w;
            }
        }
        lines.push(cur_text);
        widths.push(cur_w);
    }
    (lines, widths)
}

fn fits(spec: &BlockSpec, lines: &[String], widths: &[f64], size_pt: f64) -> bool {
    let max_w = widths.iter().cloned().fold(0.0, f64::max);
    let block_h = lines.len() as f64 * size_pt * PT_TO_MM * spec.line_height;
    lines.len() <= spec.max_lines as usize
        && max_w <= spec.box_w_mm + FIT_EPSILON_MM
        && block_h <= spec.box_h_mm + FIT_EPSILON_MM
}

/// Lay a block out (rules 6 and 7): split on newlines, greedy word wrap with measured widths,
/// then, when shrink is on, the largest size on the 0.5 pt grid between `size_pt` and
/// `min_size_pt` that fits. A word wider than the box stays alone on its line. Text that does
/// not fit is drawn in full (at `min_size_pt` when shrinking) and flagged `overflow`.
pub fn layout_block(m: &mut Measurer, spec: &BlockSpec, paragraphs: &[String]) -> BlockLayout {
    let paragraphs: Vec<Vec<Word>> = paragraphs.iter().map(|p| split_words(p)).collect();
    let attempt = |m: &mut Measurer, size: f64| {
        let (lines, widths) = wrap_at(m, spec, &paragraphs, size);
        let ok = fits(spec, &lines, &widths, size);
        (lines, widths, ok)
    };
    let (lines, widths, ok) = attempt(m, spec.size_pt);
    if ok || !spec.shrink || spec.min_size_pt >= spec.size_pt {
        return BlockLayout {
            lines,
            widths_mm: widths,
            size_pt: spec.size_pt,
            shrunk: false,
            overflow: !ok,
        };
    }
    // Candidate sizes below size_pt: size - 0.5, size - 1.0, … and min_size_pt itself.
    let mut sizes = Vec::new();
    let mut k = 1;
    loop {
        let s = spec.size_pt - SHRINK_STEP_PT * k as f64;
        if s < spec.min_size_pt - 1e-9 {
            break;
        }
        sizes.push(s);
        k += 1;
    }
    if sizes
        .last()
        .is_none_or(|last| (last - spec.min_size_pt).abs() > 1e-9)
    {
        sizes.push(spec.min_size_pt);
    }
    // Fit is monotonic in the size (narrower words never need more lines), so binary search
    // for the first (largest) fitting size.
    let (mut lo, mut hi) = (0usize, sizes.len());
    let mut best: Option<(Vec<String>, Vec<f64>, f64)> = None;
    while lo < hi {
        let mid = (lo + hi) / 2;
        let (l, w, ok) = attempt(m, sizes[mid]);
        if ok {
            best = Some((l, w, sizes[mid]));
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    match best {
        Some((lines, widths, size)) => BlockLayout {
            lines,
            widths_mm: widths,
            size_pt: size,
            shrunk: true,
            overflow: false,
        },
        None => {
            let size = spec.min_size_pt;
            let (lines, widths, _) = attempt(m, size);
            BlockLayout {
                lines,
                widths_mm: widths,
                size_pt: size,
                shrunk: true,
                overflow: true,
            }
        }
    }
}

/// Characters of `text` found neither in the chosen face nor in the fallback (Amiri), in
/// order of first appearance (rule 12).
pub fn missing_glyphs(family: &str, weight: u16, text: &str) -> Vec<char> {
    let db = fonts::font_db();
    let mut faces: Vec<fontdb::ID> = Vec::new();
    faces.extend(fonts::query_face(family, weight));
    faces.extend(fonts::query_face(fonts::FALLBACK_FAMILY, 400));
    faces.extend(fonts::query_face(fonts::FALLBACK_FAMILY, 700));
    let mut out: Vec<char> = Vec::new();
    for c in text.chars() {
        if is_ignorable(c) || out.contains(&c) {
            continue;
        }
        if !faces.iter().any(|id| fonts::has_char(&db, *id, c)) {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests;
