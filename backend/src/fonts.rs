// SPDX-License-Identifier: AGPL-3.0-or-later

//! Shared font database for every server-side renderer (share card, certificates).
//!
//! Only the files bundled in `backend/assets/fonts/` are loaded, never the system fonts, so a
//! render on a developer PC and in the Linux Docker image uses the same outlines. Each file, its
//! upstream and its sha256 are listed in `assets/fonts/licenses/SOURCES.md`; all are static
//! (non-variable) TTF files under the SIL Open Font License 1.1.

use std::sync::{Arc, OnceLock};

use serde::Serialize;

/// One bundled font file.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct BundledFace {
    /// File name under `assets/fonts/`.
    pub file: &'static str,
    /// Family name as written in `font-family` (the font's typographic family).
    pub family: &'static str,
    /// CSS weight of the face (`usWeightClass`).
    pub weight: u16,
    /// PostScript name; used by the tests to prove a query resolves to this exact file.
    pub post_script_name: &'static str,
    #[serde(skip)]
    pub data: &'static [u8],
}

macro_rules! face {
    ($file:literal, $family:literal, $weight:literal, $ps:literal) => {
        BundledFace {
            file: $file,
            family: $family,
            weight: $weight,
            post_script_name: $ps,
            data: include_bytes!(concat!("../assets/fonts/", $file)),
        }
    };
}

/// Every bundled face, in load order. Amiri comes first: it is the fallback font, and the
/// fallback search walks the database in this order.
pub const BUNDLED_FACES: &[BundledFace] = &[
    face!("Amiri-Regular.ttf", "Amiri", 400, "Amiri-Regular"),
    face!("Amiri-Bold.ttf", "Amiri", 700, "Amiri-Bold"),
    face!(
        "IBMPlexSansArabic-Regular.ttf",
        "IBM Plex Sans Arabic",
        400,
        "IBMPlexSansArabic"
    ),
    face!(
        "IBMPlexSansArabic-SemiBold.ttf",
        "IBM Plex Sans Arabic",
        600,
        "IBMPlexSansArabic-SmBld"
    ),
    face!(
        "NotoNaskhArabic-Regular.ttf",
        "Noto Naskh Arabic",
        400,
        "NotoNaskhArabic-Regular"
    ),
    face!(
        "NotoNaskhArabic-Bold.ttf",
        "Noto Naskh Arabic",
        700,
        "NotoNaskhArabic-Bold"
    ),
    face!("Cairo-Regular.ttf", "Cairo", 400, "Cairo-Regular"),
    face!("Cairo-Bold.ttf", "Cairo", 700, "Cairo-Bold"),
    face!(
        "ArefRuqaa-Regular.ttf",
        "Aref Ruqaa",
        400,
        "ArefRuqaa-Regular"
    ),
    face!("ArefRuqaa-Bold.ttf", "Aref Ruqaa", 700, "ArefRuqaa-Bold"),
    face!("AmiriQuran.ttf", "Amiri Quran", 400, "AmiriQuran-Regular"),
];

/// The family used when a character is missing from the chosen font.
pub const FALLBACK_FAMILY: &str = "Amiri";

/// The shared database: built once, holds only [`BUNDLED_FACES`].
pub fn font_db() -> Arc<fontdb::Database> {
    static DB: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| Arc::new(build_db())).clone()
}

fn build_db() -> fontdb::Database {
    let mut db = fontdb::Database::new();
    for face in BUNDLED_FACES {
        // `Source::Binary` borrows the static bytes instead of copying 2.5 MB.
        db.load_font_source(fontdb::Source::Binary(Arc::new(face.data)));
    }
    // Generic families must never resolve to a font that is not bundled (the fontdb
    // defaults are "Times New Roman" and friends, which are absent and drop the text).
    db.set_serif_family(FALLBACK_FAMILY);
    db.set_sans_serif_family("IBM Plex Sans Arabic");
    db.set_cursive_family(FALLBACK_FAMILY);
    db.set_fantasy_family(FALLBACK_FAMILY);
    db.set_monospace_family(FALLBACK_FAMILY);
    db
}

/// The face a `font-family` + `font-weight` pair resolves to (the query usvg makes).
pub fn query_face(family: &str, weight: u16) -> Option<fontdb::ID> {
    let db = font_db();
    db.query(&fontdb::Query {
        families: &[fontdb::Family::Name(family)],
        weight: fontdb::Weight(weight),
        stretch: fontdb::Stretch::Normal,
        style: fontdb::Style::Normal,
    })
}

/// The bundled face for an exact family and weight, if it exists.
pub fn bundled_face(family: &str, weight: u16) -> Option<&'static BundledFace> {
    BUNDLED_FACES
        .iter()
        .find(|f| f.family == family && f.weight == weight)
}

/// Whether a face of the database maps `c` to a glyph.
pub fn has_char(db: &fontdb::Database, id: fontdb::ID, c: char) -> bool {
    db.with_face_data(id, |data, index| {
        ttf_parser::Face::parse(data, index)
            .ok()
            .and_then(|f| f.glyph_index(c))
            .is_some()
    })
    .unwrap_or(false)
}

/// Fallback selection for usvg (plan 2.4 rule 12): a character missing from the chosen font is
/// taken from Amiri (Bold for a bold base font, then the other weight). Characters Amiri lacks
/// too are not drawn from any other font; the certificate renderer reports them as missing.
pub fn fallback_selector() -> resvg::usvg::FallbackSelectionFn<'static> {
    Box::new(|c, used: &[fontdb::ID], db: &mut Arc<fontdb::Database>| {
        let base_weight = used
            .first()
            .and_then(|id| db.face(*id))
            .map(|f| f.weight.0)
            .unwrap_or(400);
        let preferred = if base_weight >= 600 { 700 } else { 400 };
        [preferred, 1100 - preferred]
            .into_iter()
            .filter_map(|w| bundled_face(FALLBACK_FAMILY, w))
            .filter_map(|f| {
                db.query(&fontdb::Query {
                    families: &[fontdb::Family::Name(f.family)],
                    weight: fontdb::Weight(f.weight),
                    ..Default::default()
                })
            })
            .find(|id| !used.contains(id) && has_char(db, *id, c))
    })
}

/// usvg options that use the shared database and the deterministic fallback. Image hrefs are
/// refused (no file paths, no data URLs); the certificate renderer sets its own resolver.
pub fn usvg_options() -> resvg::usvg::Options<'static> {
    let mut opt = resvg::usvg::Options {
        fontdb: font_db(),
        font_family: FALLBACK_FAMILY.to_string(),
        ..Default::default()
    };
    opt.font_resolver.select_fallback = fallback_selector();
    opt.image_href_resolver = resvg::usvg::ImageHrefResolver {
        resolve_data: Box::new(|_, _, _| None),
        resolve_string: Box::new(|_, _| None),
    };
    opt
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The database holds exactly the bundled files: no system font can leak in, so renders
    /// on Windows and in the Linux image use the same outlines.
    #[test]
    fn database_holds_only_the_bundled_files() {
        let db = font_db();
        assert_eq!(db.len(), BUNDLED_FACES.len());
        let mut names: Vec<&str> = db.faces().map(|f| f.post_script_name.as_str()).collect();
        let mut expected: Vec<&str> = BUNDLED_FACES.iter().map(|f| f.post_script_name).collect();
        names.sort_unstable();
        expected.sort_unstable();
        assert_eq!(names, expected);
        for face in db.faces() {
            assert!(
                matches!(face.source, fontdb::Source::Binary(_)),
                "{} was not loaded from the bundled bytes",
                face.post_script_name
            );
        }
    }

    /// Each family/weight name used by the renderers resolves to that exact file, so a typo or
    /// a missing file fails here instead of silently falling back to another font.
    #[test]
    fn every_family_and_weight_resolves_to_its_exact_face() {
        let db = font_db();
        for f in BUNDLED_FACES {
            let id = query_face(f.family, f.weight)
                .unwrap_or_else(|| panic!("{} {} not found", f.family, f.weight));
            let face = db.face(id).expect("face");
            assert_eq!(
                face.post_script_name, f.post_script_name,
                "{} {} resolved to another face",
                f.family, f.weight
            );
            assert_eq!(face.weight.0, f.weight, "{}", f.post_script_name);
            assert!(
                face.families.iter().any(|(n, _)| n == f.family),
                "{} family names {:?}",
                f.post_script_name,
                face.families
            );
        }
    }

    #[test]
    fn unknown_family_does_not_resolve() {
        assert!(query_face("Times New Roman", 400).is_none());
        assert!(query_face("Arial", 400).is_none());
    }

    /// No bundled file is a variable font (variable fonts were not tested with usvg 0.45).
    #[test]
    fn no_bundled_file_is_a_variable_font() {
        for f in BUNDLED_FACES {
            let face = ttf_parser::Face::parse(f.data, 0).expect("parse");
            assert!(!face.is_variable(), "{} is variable", f.file);
        }
    }

    /// Generic families point at bundled fonts, never at absent system fonts.
    #[test]
    fn generic_families_resolve_to_bundled_fonts() {
        let db = font_db();
        for generic in [
            fontdb::Family::Serif,
            fontdb::Family::SansSerif,
            fontdb::Family::Cursive,
            fontdb::Family::Fantasy,
            fontdb::Family::Monospace,
        ] {
            let id = db
                .query(&fontdb::Query {
                    families: &[generic],
                    ..Default::default()
                })
                .expect("generic family resolves");
            assert!(db.face(id).is_some());
        }
    }
}
