// SPDX-License-Identifier: AGPL-3.0-or-later
//! Renders the three built-in certificate starters (AF-018) with sample values, for a look.
//!
//! ```bash
//! cargo run --release --example render_certificate_starters -- <out_dir> [kind]
//! ```
//!
//! Writes `<starter>.png` and `<starter>-long-name.png` (1400 px wide, the preview width) and
//! `<starter>.pdf`. `kind` is one of completion (default), memorization, attendance,
//! appreciation.

use std::sync::Arc;

use maqraa::certificates::doc::sample_values;
use maqraa::certificates::render::{prepare, Asset, AssetMap, RenderInput};
use maqraa::certificates::starters::{background_png, logo_png, starter_doc, Starter};
use maqraa::certificates::Kind;
use uuid::Uuid;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().unwrap_or_else(|| "out".into()));
    let kind = args
        .next()
        .and_then(|k| Kind::parse(&k))
        .unwrap_or(Kind::Completion);
    std::fs::create_dir_all(&out).expect("create out dir");
    let logo = Uuid::from_u128(2);
    let today = chrono::Local::now().date_naive();
    for starter in Starter::ALL {
        let bg = Uuid::from_u128(1);
        let mut assets = AssetMap::new();
        if let Some(png) = background_png(starter) {
            assets.insert(bg, Asset::from_bytes(png.to_vec()).unwrap());
        }
        assets.insert(logo, Asset::from_bytes(logo_png().to_vec()).unwrap());
        let assets = Arc::new(assets);
        let doc = starter_doc(starter, kind, Some(bg), Some(logo));
        for long in [false, true] {
            let values = sample_values(today, "afifa.om", long);
            let p = prepare(&RenderInput {
                doc: &doc,
                values: &values,
                qr_url: "https://afifa.om/c/AF-SAMPL-E0000",
                assets: assets.clone(),
            })
            .expect("render");
            let suffix = if long { "-long-name" } else { "" };
            let png = p.render_png(1400).expect("png");
            std::fs::write(out.join(format!("{}{suffix}.png", starter.key())), png).unwrap();
            if !long {
                let pdf = p.render_pdf().expect("pdf");
                std::fs::write(out.join(format!("{}.pdf", starter.key())), pdf).unwrap();
            }
            for r in &p.elements {
                if r.overflow || r.shrunk || !r.missing_glyphs.is_empty() {
                    println!(
                        "{} long={long} {}: size {:?} lines {} shrunk {} overflow {} missing {:?}",
                        starter.key(),
                        r.id,
                        r.size_pt,
                        r.lines,
                        r.shrunk,
                        r.overflow,
                        r.missing_glyphs
                    );
                }
            }
        }
    }
    println!("written to {}", out.display());
}
