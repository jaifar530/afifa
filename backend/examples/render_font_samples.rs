// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-018 font acceptance: render the fixed sample with every bundled face, one PNG per
//! family/weight, so each can be checked by eye (joining, right-to-left order, tashkeel on the
//! right letters, no tofu boxes).
//!
//! ```bash
//! cargo run --example render_font_samples -- <out_dir>
//! ```

use maqraa::certificates::doc::{Digits, Values};
use maqraa::certificates::layout::{resolve_paragraphs, FONT_ACCEPTANCE_SAMPLE};
use maqraa::fonts::{usvg_options, BUNDLED_FACES};
use resvg::{tiny_skia, usvg};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .expect("usage: render_font_samples <out_dir>");
    std::fs::create_dir_all(&out).expect("create out dir");
    let opt = usvg_options();
    let (w, h) = (1600u32, 900u32);
    for face in BUNDLED_FACES {
        let mut body = String::new();
        for (i, line) in FONT_ACCEPTANCE_SAMPLE.iter().enumerate() {
            let y = 230 + i * 170;
            // Through the renderer's cleaning: typed numbers such as the date get isolated.
            let line = &resolve_paragraphs(line, &Values::new(), Digits::Latin)[0];
            // Right-aligned, as an RTL certificate line: one <text>, wrapped in RLE … PDF.
            body.push_str(&format!(
                r##"<text x="1540" y="{y}" text-anchor="end" font-family="{fam}" font-weight="{wt}" font-size="64" fill="#1A1A1A">&#x202B;{t}&#x202C;</text>"##,
                fam = face.family,
                wt = face.weight,
                t = esc(line),
            ));
        }
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">
<rect width="{w}" height="{h}" fill="#FFFFFF"/>
<line x1="1540" y1="90" x2="1540" y2="860" stroke="#C0392B" stroke-width="1"/>
<text x="40" y="60" font-family="IBM Plex Sans Arabic" font-size="28" fill="#6B7280">{label}</text>
{body}
</svg>"##,
            label = esc(&format!(
                "{} {} ({})",
                face.family, face.weight, face.post_script_name
            )),
        );
        let tree = usvg::Tree::from_str(&svg, &opt).expect("parse");
        let mut pm = tiny_skia::Pixmap::new(w, h).expect("pixmap");
        resvg::render(&tree, tiny_skia::Transform::default(), &mut pm.as_mut());
        let name = face.file.trim_end_matches(".ttf");
        let path = format!("{out}/{name}.png");
        pm.save_png(&path).expect("save");
        println!("wrote {path}");
    }
}
