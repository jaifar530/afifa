// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-018: render a certificate document to PNG and PDF (golden images, manual checks, timing).
//!
//! ```bash
//! cargo run --example render_certificate -- examples/certificate-sample.json out/
//! cargo run --release --example render_certificate -- sample.json out/ \
//!     --background bg.jpg --width 3508 --asset <uuid>=signature.png --long-name
//! ```
//!
//! The input is either a bare document or `{ "doc": …, "values": {…}, "qr_url": "…" }`.
//! Missing values are filled with the builder's sample values. `--background` sets the page
//! background to an image file; `--asset` maps an asset id of the document to a file. Image
//! files are read here, by this tool; the renderer itself only accepts asset ids.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use maqraa::certificates::doc::{
    sample_values, Background, BackgroundFit, CertificateDoc, ValidateOptions, Values,
};
use maqraa::certificates::render::{prepare, Asset, AssetMap, RenderInput};
use uuid::Uuid;

/// Asset id used for `--background`.
const BACKGROUND_ID: &str = "00000000-0000-4000-8000-00000000b001";

fn usage() -> ! {
    eprintln!(
        "usage: render_certificate <doc.json> <out_dir> [--background FILE] [--asset UUID=FILE]... [--width PX] [--long-name]"
    );
    std::process::exit(2)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let input = PathBuf::from(args.next().unwrap_or_else(|| usage()));
    let out_dir = PathBuf::from(args.next().unwrap_or_else(|| usage()));
    let mut background: Option<PathBuf> = None;
    let mut asset_files: Vec<(Uuid, PathBuf)> = Vec::new();
    let mut width: u32 = 2000;
    let mut long_name = false;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--background" => background = Some(args.next().unwrap_or_else(|| usage()).into()),
            "--asset" => {
                let v = args.next().unwrap_or_else(|| usage());
                let (id, path) = v.split_once('=').unwrap_or_else(|| usage());
                asset_files.push((Uuid::parse_str(id).expect("asset uuid"), path.into()));
            }
            "--width" => {
                width = args
                    .next()
                    .and_then(|w| w.parse().ok())
                    .unwrap_or_else(|| usage())
            }
            "--long-name" => long_name = true,
            _ => usage(),
        }
    }

    let raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&input).expect("read input")).expect("json");
    let (doc_json, given_values, qr_url) = match raw.get("doc") {
        Some(doc) => (
            doc.clone(),
            raw.get("values").cloned(),
            raw.get("qr_url").and_then(|v| v.as_str()).map(String::from),
        ),
        None => (raw.clone(), None, None),
    };
    let mut doc = CertificateDoc::from_json(&doc_json).unwrap_or_else(|e| {
        eprintln!("invalid document: {e}");
        std::process::exit(1)
    });

    let today = chrono::Utc::now().date_naive();
    let mut values = sample_values(today, "afifa.om", long_name);
    if let Some(v) = given_values {
        let given: Values = serde_json::from_value(v).expect("values");
        for (k, v) in given.0 {
            if !(long_name && k == "student_full_name") {
                values.set(&k, v);
            }
        }
    }
    let qr_url = qr_url.unwrap_or_else(|| format!("https://{}", values.get("verify_url")));

    let mut assets: HashMap<Uuid, Asset> = HashMap::new();
    if let Some(path) = &background {
        let id = Uuid::parse_str(BACKGROUND_ID).unwrap();
        doc.page.background = Some(Background {
            asset_id: id,
            fit: BackgroundFit::Cover,
        });
        asset_files.push((id, path.clone()));
    }
    for (id, path) in asset_files {
        let bytes = std::fs::read(&path).expect("read asset");
        let asset = Asset::from_bytes(bytes).expect("assets must be PNG or JPEG");
        assets.insert(id, asset);
    }
    let assets: Arc<AssetMap> = Arc::new(assets);

    if let Err(errors) = doc.validate_publishable(ValidateOptions::default()) {
        for e in errors {
            eprintln!("warning: {e}");
        }
    }

    let t0 = Instant::now();
    let prepared = prepare(&RenderInput {
        doc: &doc,
        values: &values,
        qr_url: &qr_url,
        assets,
    })
    .expect("prepare");
    let t_prepare = t0.elapsed();
    for e in &prepared.elements {
        let size = e.size_pt.map(|s| format!(" {s} pt")).unwrap_or_default();
        let mut flags = Vec::new();
        if e.shrunk {
            flags.push("shrunk".to_string());
        }
        if e.overflow {
            flags.push("OVERFLOW".to_string());
        }
        if !e.missing_glyphs.is_empty() {
            flags.push(format!("MISSING GLYPHS {:?}", e.missing_glyphs));
        }
        println!("  {:<10} lines {}{size} {}", e.id, e.lines, flags.join(" "));
    }

    std::fs::create_dir_all(&out_dir).expect("out dir");
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "certificate".into());

    let t1 = Instant::now();
    let png = prepared.render_png(width).expect("png");
    let t_png = t1.elapsed();
    let t2 = Instant::now();
    let pdf = prepared.render_pdf().expect("pdf");
    let t_pdf = t2.elapsed();

    let (pw, ph) = prepared.pixel_size(width);
    let png_path = out_dir.join(format!("{stem}.png"));
    let pdf_path = out_dir.join(format!("{stem}.pdf"));
    std::fs::write(&png_path, &png).expect("write png");
    std::fs::write(&pdf_path, &pdf).expect("write pdf");
    println!(
        "wrote {} ({pw}x{ph}, {} KB) and {} ({} KB)",
        png_path.display(),
        png.len() / 1024,
        pdf_path.display(),
        pdf.len() / 1024
    );
    println!(
        "timing: layout+parse {:.0} ms, png {:.0} ms, pdf {:.0} ms",
        t_prepare.as_secs_f64() * 1000.0,
        t_png.as_secs_f64() * 1000.0,
        t_pdf.as_secs_f64() * 1000.0
    );
}
