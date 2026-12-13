use super::*;
use crate::certificates::doc::{Digits, Values};
use crate::fonts::{self, BUNDLED_FACES};

/// Lay out one `<text>` with the shared fonts and return its glyphs in visual order as
/// `(x, cluster text, font, glyph id)`.
fn glyphs_with(
    attrs: &str,
    content: &str,
    family: &str,
    weight: u16,
) -> Vec<(f32, String, fontdb::ID, u16)> {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="6000" height="200"><text x="10" y="150" font-family="{}" font-weight="{weight}" font-size="100"{attrs}>{}</text></svg>"#,
        family_attr(family),
        xml_escape(content)
    );
    let tree = usvg::Tree::from_str(&svg, &fonts::usvg_options()).expect("parse");
    let text = first_text(tree.root()).expect("text node");
    let mut out: Vec<(f32, String, fontdb::ID, u16)> = text
        .layouted()
        .iter()
        .flat_map(|span| {
            span.positioned_glyphs
                .iter()
                .map(|g| (g.transform().tx, g.text.clone(), g.font, g.id.0))
        })
        .collect();
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    out
}

fn glyphs(content: &str) -> Vec<(f32, String, fontdb::ID, u16)> {
    glyphs_with("", content, "Amiri", 400)
}

/// x of the first glyph whose cluster contains `needle`.
fn x_of(g: &[(f32, String, fontdb::ID, u16)], needle: char) -> f32 {
    g.iter()
        .find(|(_, t, _, _)| t.contains(needle))
        .unwrap_or_else(|| panic!("no glyph for {needle:?}"))
        .0
}

fn rle(s: &str) -> String {
    format!("{RLE}{s}{PDF}")
}

// ---------------------------------------------------------------------------------------------
// The four findings of the spike (plan 2.2), as regression tests. If a usvg upgrade changes
// one of them, the test says so before a certificate does.
// ---------------------------------------------------------------------------------------------

const MIXED: &str = "عربي Latin";

#[test]
fn spike_direction_attribute_alone_is_not_enough() {
    // usvg 0.45.1 lays out an LTR paragraph whatever `direction` says: the Arabic word, first
    // in logical order, lands on the left of the Latin word.
    let g = glyphs_with(r#" direction="rtl""#, MIXED, "Amiri", 400);
    assert!(
        x_of(&g, 'ع') < x_of(&g, 'L'),
        "direction=rtl now gives RTL order: revisit plan 2.4 rule 2"
    );
    // Wrapped in RLE … PDF, the Arabic word is on the right, as it must be.
    let g = glyphs(&rle(MIXED));
    assert!(x_of(&g, 'ع') > x_of(&g, 'L'));
}

#[test]
fn spike_rlm_alone_is_not_enough() {
    let g = glyphs(&format!("\u{200F}{MIXED}"));
    assert!(
        x_of(&g, 'ع') < x_of(&g, 'L'),
        "a leading RLM now gives RTL order: revisit plan 2.4 rule 2"
    );
}

#[test]
fn spike_unisolated_date_reorders() {
    // Every digit of 1987-06-25 is distinct, so the visual order is unambiguous.
    let line = |date: &str| rle(&format!("بتاريخ {date} م"));
    let g = glyphs(&line("1987-06-25"));
    assert!(
        x_of(&g, '1') > x_of(&g, '5'),
        "an unisolated date kept its order: the bidi algorithm or usvg changed"
    );
    // Isolated (LRI … PDI) the year stays on the left: 1987-06-25.
    let g = glyphs(&line(&format!("{LRI}1987-06-25{PDI}")));
    assert!(x_of(&g, '1') < x_of(&g, '9'));
    assert!(x_of(&g, '7') < x_of(&g, '0'));
    assert!(x_of(&g, '6') < x_of(&g, '2'));
    assert!(x_of(&g, '2') < x_of(&g, '5'));
    // And the date sits left of «بتاريخ» (it follows it in an RTL line).
    assert!(x_of(&g, '5') < x_of(&g, 'ب'));
}

#[test]
fn spike_waqf_mark_after_a_space_floats() {
    // Typed after a space, the waqf mark is shaped with the space: it floats over the gap.
    let g = glyphs(&rle("ٱلْقَيُّومُ ۚ لَا"));
    let (_, cluster, _, _) = g.iter().find(|(_, t, _, _)| t.contains('ۚ')).unwrap();
    assert!(
        cluster.contains(' ') && !cluster.contains('م'),
        "{cluster:?}"
    );
    // Attached to the word, it is shaped with the last letter.
    let g = glyphs(&rle("ٱلْقَيُّومُۚ لَا"));
    let (_, cluster, _, _) = g.iter().find(|(_, t, _, _)| t.contains('ۚ')).unwrap();
    assert!(cluster.contains('م'), "{cluster:?}");
    // The renderer attaches it for the user.
    assert_eq!(clean_text("ٱلْقَيُّومُ ۚ لَا", true), "ٱلْقَيُّومُۚ لَا");
    assert_eq!(clean_text("ٱلْقَيُّومُ  \u{00A0}ۚ لَا", true), "ٱلْقَيُّومُۚ لَا");
}

#[test]
fn typed_dates_in_fixed_text_keep_their_order() {
    let paragraphs = resolve_paragraphs("بتاريخ 1987-06-25 م", &Values::new(), Digits::Latin);
    assert_eq!(paragraphs, vec![format!("بتاريخ {LRI}1987-06-25{PDI} م")]);
    let g = glyphs(&rle(&paragraphs[0]));
    assert!(x_of(&g, '1') < x_of(&g, '5'));
}

#[test]
fn isolate_typed_numbers_cases() {
    assert_eq!(
        isolate_typed_numbers("2026-12-12"),
        format!("{LRI}2026-12-12{PDI}")
    );
    assert_eq!(
        isolate_typed_numbers("الأجزاء 1-5"),
        format!("الأجزاء {LRI}1-5{PDI}")
    );
    assert_eq!(
        isolate_typed_numbers("+968 24"),
        format!("{LRI}+968{PDI} 24")
    );
    // Single numbers and slash or colon forms are left alone (the bidi algorithm keeps them).
    assert_eq!(isolate_typed_numbers("المستوى 3"), "المستوى 3");
    assert_eq!(isolate_typed_numbers("1447/9/1"), "1447/9/1");
    assert_eq!(isolate_typed_numbers("10:30"), "10:30");
    assert_eq!(isolate_typed_numbers("2026-"), "2026-");
    // Glued to a Latin word: already left-to-right, untouched.
    assert_eq!(isolate_typed_numbers("Level3-4"), "Level3-4");
    // Arabic-Indic digits follow the Arabic convention and are untouched.
    assert_eq!(isolate_typed_numbers("٢٠٢٦-١٢-١٢"), "٢٠٢٦-١٢-١٢");
}

// ---------------------------------------------------------------------------------------------
// Fonts: the acceptance sample is drawn by the chosen face only, with no missing glyph.
// ---------------------------------------------------------------------------------------------

#[test]
fn acceptance_sample_uses_only_the_chosen_face_and_no_tofu() {
    let db = fonts::font_db();
    for face in BUNDLED_FACES {
        let expected = fonts::query_face(face.family, face.weight).unwrap();
        assert_eq!(
            db.face(expected).unwrap().post_script_name,
            face.post_script_name
        );
        for line in FONT_ACCEPTANCE_SAMPLE {
            let paragraphs = resolve_paragraphs(line, &Values::new(), Digits::Latin);
            let g = glyphs_with("", &rle(&paragraphs[0]), face.family, face.weight);
            assert!(!g.is_empty(), "{} drew nothing", face.file);
            for (_, cluster, font, gid) in &g {
                assert_eq!(
                    *font, expected,
                    "{}: {cluster:?} came from another font",
                    face.file
                );
                assert_ne!(*gid, 0, "{}: tofu for {cluster:?}", face.file);
            }
            assert!(
                missing_glyphs(face.family, face.weight, line).is_empty(),
                "{}",
                face.file
            );
        }
    }
}

#[test]
fn a_character_missing_from_every_font_is_reported() {
    // U+1F600 (emoji) and U+0F00 (Tibetan) are in no bundled font.
    let missing = missing_glyphs("Cairo", 400, "شهادة 😀 ༀ");
    assert_eq!(missing, vec!['😀', 'ༀ']);
    // A character missing from the chosen face but present in Amiri is fine (fallback).
    let quranic = '\u{06DE}'; // ۞
    assert!(missing_glyphs("Amiri", 400, &quranic.to_string()).is_empty());
}

// ---------------------------------------------------------------------------------------------
// Cleaning, digits and isolation
// ---------------------------------------------------------------------------------------------

#[test]
fn typed_bidi_controls_and_control_characters_are_stripped() {
    let typed = "\u{202E}شهادة\u{202C} \u{2066}x\u{2069}\u{200F}\u{200E}\u{061C}\u{0007}\ty\r\nz";
    assert_eq!(clean_text(typed, true), "شهادة x y\nz");
    assert_eq!(clean_text(typed, false), "شهادة x y z");
    // ZWJ / ZWNJ are kept (they shape Arabic and Persian words).
    assert_eq!(clean_text("لا\u{200D}م", true), "لا\u{200D}م");
}

#[test]
fn digits_conversion() {
    assert_eq!(to_arabic_indic("3 رجب 1448 هـ"), "٣ رجب ١٤٤٨ هـ");
    assert_eq!(to_latin_digits("٣ رجب ١٤٤٨ هـ"), "3 رجب 1448 هـ");
    assert_eq!(to_latin_digits("۱۲۳"), "123");
    assert_eq!(
        apply_digits("12 ديسمبر 2026 م", Digits::ArabicIndic),
        "١٢ ديسمبر ٢٠٢٦ م"
    );
    assert_eq!(
        apply_digits("١٢ ديسمبر ٢٠٢٦ م", Digits::Latin),
        "12 ديسمبر 2026 م"
    );
    assert_eq!(apply_digits("١2", Digits::ArabicIndic), "١٢");
}

#[test]
fn placeholders_are_isolated_and_dates_follow_digits() {
    let values = Values::new()
        .with("student_full_name", "Fatima \u{202E}Al-Busaidi")
        .with("serial", "AF-K7QXM-2PD4T")
        .with("date_hijri", "3 رجب 1448 هـ")
        .with("date_gregorian_numeric", "2026-12-12");
    let p = resolve_paragraphs(
        "الطالبة {{student_full_name}}\nرقم {{serial}} في {{date_hijri}} ({{date_gregorian_numeric}})",
        &values,
        Digits::ArabicIndic,
    );
    assert_eq!(
        p,
        vec![
            format!("الطالبة {FSI}Fatima Al-Busaidi{PDI}"),
            format!(
                "رقم {LRI}AF-K7QXM-2PD4T{PDI} في {FSI}٣ رجب ١٤٤٨ هـ{PDI} ({LRI}2026-12-12{PDI})"
            ),
        ]
    );
    // Latin digits when the document asks for them; the numeric date is Latin either way.
    let p = resolve_paragraphs("{{date_hijri}}", &values, Digits::Latin);
    assert_eq!(p, vec![format!("{FSI}3 رجب 1448 هـ{PDI}")]);
    // An empty value leaves no marks and no double space.
    let p = resolve_paragraphs("أ {{grade}} ب", &Values::new(), Digits::Latin);
    assert_eq!(p, vec!["أ ب".to_string()]);
}

#[test]
fn newlines_make_paragraphs_and_blank_lines_are_kept() {
    let p = resolve_paragraphs("سطر أول\n\n  سطر   ثالث  \n", &Values::new(), Digits::Latin);
    assert_eq!(
        p,
        vec!["سطر أول".to_string(), String::new(), "سطر ثالث".to_string()]
    );
}

// ---------------------------------------------------------------------------------------------
// Wrapping and shrink
// ---------------------------------------------------------------------------------------------

fn spec(family: &'static str, size_pt: f64, box_w_mm: f64, box_h_mm: f64) -> BlockSpec<'static> {
    BlockSpec {
        family,
        weight: 400,
        size_pt,
        min_size_pt: size_pt,
        shrink: false,
        max_lines: 12,
        line_height: 1.5,
        direction: Direction::Rtl,
        box_w_mm,
        box_h_mm,
    }
}

const BODY: &str = "تشهد منصة عفيفة لتعليم القرآن الكريم بأن الطالبة المذكورة أعلاه قد أتمّت بفضل الله حفظ جزء عمّ كاملًا مع إتقان أحكام التجويد";

#[test]
fn greedy_wrap_breaks_on_measured_width() {
    let mut m = Measurer::new();
    let s = spec("IBM Plex Sans Arabic", 14.0, 120.0, 200.0);
    let paragraphs = resolve_paragraphs(BODY, &Values::new(), Digits::Latin);
    let l = layout_block(&mut m, &s, &paragraphs);
    assert!(l.lines.len() >= 2, "{:?}", l.lines);
    assert!(!l.overflow && !l.shrunk);
    for (line, w) in l.lines.iter().zip(&l.widths_mm) {
        assert!(*w <= 120.0 + 0.01, "{w} > 120: {line}");
        assert!(line.starts_with(RLE) && line.ends_with(PDF), "{line:?}");
    }
    // Greedy: adding the next line's first word to a line would overflow it.
    for i in 0..l.lines.len() - 1 {
        let next_first = l.lines[i + 1]
            .trim_matches([RLE, PDF])
            .split(' ')
            .next()
            .unwrap();
        let joined = format!("{} {}{PDF}", l.lines[i].trim_end_matches(PDF), next_first);
        assert!(m.width_mm(s.family, s.weight, &joined, s.size_pt) > 120.0);
    }
    // All words kept, in order.
    let words: Vec<String> = l
        .lines
        .iter()
        .flat_map(|x| {
            x.trim_matches([RLE, PDF])
                .split(' ')
                .map(String::from)
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(words.join(" "), BODY);
}

#[test]
fn explicit_newlines_force_breaks() {
    let mut m = Measurer::new();
    let s = spec("Amiri", 14.0, 250.0, 200.0);
    let p = resolve_paragraphs(
        "السطر الأول\nالسطر الثاني\n\nالسطر الرابع",
        &Values::new(),
        Digits::Latin,
    );
    let l = layout_block(&mut m, &s, &p);
    assert_eq!(l.lines.len(), 4);
    assert_eq!(l.lines[2], "");
    assert_eq!(l.lines[3], format!("{RLE}السطر الرابع{PDF}"));
}

#[test]
fn a_word_wider_than_the_box_stays_alone_and_overflows() {
    let mut m = Measurer::new();
    let s = spec("Amiri", 40.0, 20.0, 200.0);
    let p = resolve_paragraphs("البوسعيدية بن", &Values::new(), Digits::Latin);
    let l = layout_block(&mut m, &s, &p);
    assert_eq!(l.lines.len(), 2);
    assert_eq!(l.lines[0], format!("{RLE}البوسعيدية{PDF}"));
    assert!(l.widths_mm[0] > 20.0);
    assert!(l.overflow);
}

#[test]
fn shrink_finds_the_largest_fitting_size_on_the_half_point_grid() {
    let mut m = Measurer::new();
    let mut s = spec("Amiri", 34.0, 120.0, 22.0);
    s.max_lines = 1;
    s.min_size_pt = 16.0;
    s.shrink = true;
    let name = "فاطمة بنت سالم بن حمد البوسعيدية";
    let p = resolve_paragraphs(name, &Values::new(), Digits::Latin);
    let l = layout_block(&mut m, &s, &p);
    assert_eq!(l.lines.len(), 1);
    assert!(l.shrunk && !l.overflow);
    assert!(l.size_pt < 34.0 && l.size_pt >= 16.0);
    assert_eq!(
        (l.size_pt * 2.0).fract(),
        0.0,
        "{} is not on the 0.5 pt grid",
        l.size_pt
    );
    assert!(l.widths_mm[0] <= 120.0 + 0.01);
    // Half a point larger would not fit.
    let w_up = m.width_mm(s.family, s.weight, &l.lines[0], l.size_pt + 0.5);
    assert!(w_up > 120.0, "{} pt also fits", l.size_pt + 0.5);
}

#[test]
fn shrink_stops_at_the_minimum_and_flags_overflow() {
    let mut m = Measurer::new();
    let mut s = spec("Amiri", 34.0, 40.0, 22.0);
    s.max_lines = 1;
    s.min_size_pt = 20.0;
    s.shrink = true;
    let p = resolve_paragraphs(
        "فاطمة بنت سالم بن حمد البوسعيدية",
        &Values::new(),
        Digits::Latin,
    );
    let l = layout_block(&mut m, &s, &p);
    assert!(l.overflow && l.shrunk);
    assert_eq!(l.size_pt, 20.0);
    // Nothing is cut: every word is still drawn.
    let words: usize = l.lines.iter().map(|x| x.split(' ').count()).sum();
    assert_eq!(words, 6);
}

#[test]
fn text_that_fits_is_not_shrunk() {
    let mut m = Measurer::new();
    let mut s = spec("Amiri", 20.0, 250.0, 22.0);
    s.max_lines = 1;
    s.min_size_pt = 10.0;
    s.shrink = true;
    let p = resolve_paragraphs("فاطمة", &Values::new(), Digits::Latin);
    let l = layout_block(&mut m, &s, &p);
    assert_eq!(l.size_pt, 20.0);
    assert!(!l.shrunk && !l.overflow);
}

#[test]
fn eighty_three_character_name_on_one_line_and_on_two() {
    let name = crate::certificates::doc::LONG_SAMPLE_NAME;
    assert_eq!(name.chars().count(), 83);
    let values = Values::new().with("student_full_name", name);
    let p = resolve_paragraphs("{{student_full_name}}", &values, Digits::Latin);
    let mut m = Measurer::new();

    // One line on an A4 landscape name block: shrinks until the whole name fits.
    let mut one = spec("Amiri", 34.0, 257.0, 22.0);
    one.weight = 700;
    one.max_lines = 1;
    one.min_size_pt = 16.0;
    one.shrink = true;
    let l1 = layout_block(&mut m, &one, &p);
    assert_eq!(l1.lines.len(), 1, "{:?}", l1.lines);
    assert!(l1.shrunk && !l1.overflow, "{l1:?}");
    assert!(l1.widths_mm[0] <= 257.0 + 0.01);
    assert!(l1.lines[0].starts_with(&format!("{RLE}{FSI}")));
    assert!(l1.lines[0].ends_with(&format!("{PDI}{PDF}")));

    // Two lines when allowed: the isolate is closed at the end of line 1 and re-opened on
    // line 2, so each line is a complete bidi unit.
    let mut two = one.clone();
    two.max_lines = 2;
    two.box_h_mm = 40.0;
    two.box_w_mm = 180.0;
    two.shrink = false;
    two.size_pt = 24.0;
    let l2 = layout_block(&mut m, &two, &p);
    assert_eq!(l2.lines.len(), 2, "{:?}", l2.lines);
    assert!(!l2.overflow, "{l2:?}");
    for line in &l2.lines {
        assert!(line.starts_with(&format!("{RLE}{FSI}")), "{line:?}");
        assert!(line.ends_with(&format!("{PDI}{PDF}")), "{line:?}");
        assert_eq!(line.matches(FSI).count(), line.matches(PDI).count());
    }
    let rebuilt: String = l2
        .lines
        .iter()
        .map(|x| x.trim_matches([RLE, PDF, FSI, PDI]))
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(rebuilt, name);

    // The same name with shrink off and one line overflows.
    let mut tight = one.clone();
    tight.shrink = false;
    let l3 = layout_block(&mut m, &tight, &p);
    assert!(l3.overflow);
}

#[test]
fn ltr_blocks_use_lre() {
    let mut m = Measurer::new();
    let mut s = spec("IBM Plex Sans Arabic", 12.0, 200.0, 20.0);
    s.direction = Direction::Ltr;
    let p = resolve_paragraphs("Certificate of completion", &Values::new(), Digits::Latin);
    let l = layout_block(&mut m, &s, &p);
    assert_eq!(
        l.lines,
        vec![format!("{LRE}Certificate of completion{PDF}")]
    );
}

#[test]
fn widths_scale_linearly_with_size() {
    let mut m = Measurer::new();
    let line = rle("فاطمة بنت سالم");
    let a = m.width_mm("Amiri", 400, &line, 10.0);
    let b = m.width_mm("Amiri", 400, &line, 20.0);
    assert!(a > 0.0);
    assert!((b - 2.0 * a).abs() < 1e-6);
    assert_eq!(m.parses, 1, "the second size must come from the cache");
}

/// Brackets and guillemets in a right-to-left run are drawn with their mirrored glyph, so
/// «حلقة» and (جدًا) open on the right as in print; in a left-to-right run they are not.
#[test]
fn brackets_are_mirrored_in_rtl_runs_only() {
    let family = "IBM Plex Sans Arabic";
    let db = fonts::font_db();
    let id = fonts::query_face(family, 400).unwrap();
    let gid = |c: char| {
        db.with_face_data(id, |d, i| {
            ttf_parser::Face::parse(d, i)
                .unwrap()
                .glyph_index(c)
                .unwrap()
                .0
        })
        .unwrap()
    };
    let glyph_of = |g: &[(f32, String, fontdb::ID, u16)], c: char| {
        g.iter().find(|(_, t, _, _)| t.contains(c)).unwrap().3
    };
    let rtl = glyphs_with("", &rle("في «حلقة» (جدًا)"), family, 400);
    assert_eq!(glyph_of(&rtl, '«'), gid('»'));
    assert_eq!(glyph_of(&rtl, '»'), gid('«'));
    assert_eq!(glyph_of(&rtl, '('), gid(')'));
    // The opening mark is on the right of the quoted word.
    assert!(x_of(&rtl, '«') > x_of(&rtl, 'ح'));
    let ltr = glyphs_with(
        "",
        &format!("{LRE}room («{FSI}حلقة نور{PDI}»){PDF}"),
        family,
        400,
    );
    assert_eq!(glyph_of(&ltr, '«'), gid('«'));
    assert_eq!(glyph_of(&ltr, '('), gid('('));
    // The Arabic isolate inside the LTR line keeps its own order: «نور» left of «حلقة».
    assert!(x_of(&ltr, 'ن') < x_of(&ltr, 'ح'));
}
