// SPDX-License-Identifier: AGPL-3.0-or-later

//! usvg tree, PNG (`resvg`) and PDF (`svg2pdf`) output, the asset image resolver and the
//! render concurrency limit (AF-018 plan 2.4, rules 8 to 10).

use std::collections::HashMap;
use std::sync::Arc;

use resvg::{tiny_skia, usvg};
use uuid::Uuid;

use super::doc::{CertificateDoc, Values};
use super::layout::Measurer;
use super::svg::{build_svg, ElementReport, SvgInput};

/// PDF text is drawn as outlines: PNG and PDF come from the same usvg tree with the same
/// glyph outlines. Text in the PDF is not selectable (accepted in the plan).
pub const PDF_EMBED_TEXT: bool = false;

/// Largest PNG width served (A4 at 300 dpi).
pub const MAX_PNG_WIDTH: u32 = 3508;
pub const MIN_PNG_WIDTH: u32 = 16;

/// Default number of renders that may run at once (`CERTIFICATE_RENDER_CONCURRENCY`).
pub const DEFAULT_RENDER_CONCURRENCY: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKind {
    Png,
    Jpeg,
}

impl AssetKind {
    /// Recognise PNG and JPEG by their magic bytes.
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else {
            None
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
        }
    }
}

/// An uploaded image (PNG or JPEG) as loaded from `certificate_assets`.
#[derive(Debug, Clone)]
pub struct Asset {
    pub kind: AssetKind,
    pub bytes: Arc<Vec<u8>>,
}

impl Asset {
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        Some(Self {
            kind: AssetKind::sniff(&bytes)?,
            bytes: Arc::new(bytes),
        })
    }
}

pub type AssetMap = HashMap<Uuid, Asset>;

/// The only way an `<image>` gets pixels: `asset:<uuid>` of an asset handed to the render.
/// File paths, URLs and data URLs resolve to nothing (the usvg default would read local files).
pub fn image_href_resolver(assets: Arc<AssetMap>) -> usvg::ImageHrefResolver<'static> {
    usvg::ImageHrefResolver {
        resolve_data: Box::new(|_, _, _| None),
        resolve_string: Box::new(move |href: &str, _opts: &usvg::Options| {
            let id = href.strip_prefix("asset:")?;
            let id = Uuid::parse_str(id).ok()?;
            let asset = assets.get(&id)?;
            Some(match asset.kind {
                AssetKind::Png => usvg::ImageKind::PNG(asset.bytes.clone()),
                AssetKind::Jpeg => usvg::ImageKind::JPEG(asset.bytes.clone()),
            })
        }),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("asset {0} is missing")]
    MissingAsset(Uuid),
    #[error("svg build: {0}")]
    Build(String),
    #[error("usvg parse: {0}")]
    Parse(String),
    #[error("pixmap allocation failed")]
    Pixmap,
    #[error("png encode: {0}")]
    Png(String),
    #[error("pdf: {0}")]
    Pdf(String),
    #[error("render task: {0}")]
    Task(String),
}

/// Everything a render needs.
pub struct RenderInput<'a> {
    pub doc: &'a CertificateDoc,
    pub values: &'a Values,
    /// Full verification address the QR code encodes.
    pub qr_url: &'a str,
    pub assets: Arc<AssetMap>,
}

/// A laid-out certificate, ready to be drawn as PNG or PDF.
pub struct Prepared {
    pub tree: usvg::Tree,
    pub svg: String,
    pub elements: Vec<ElementReport>,
    pub text_lines: Vec<(String, Vec<String>)>,
}

/// usvg options for certificates: shared fonts, Amiri fallback, asset-only images.
pub fn certificate_options(assets: Arc<AssetMap>) -> usvg::Options<'static> {
    let mut opt = crate::fonts::usvg_options();
    opt.image_href_resolver = image_href_resolver(assets);
    opt
}

/// Lay out the document and parse the SVG. Fails when the document refers to an asset that
/// was not provided.
pub fn prepare(input: &RenderInput) -> Result<Prepared, RenderError> {
    for id in input.doc.asset_ids() {
        if !input.assets.contains_key(&id) {
            return Err(RenderError::MissingAsset(id));
        }
    }
    let mut measurer = Measurer::new();
    let built = build_svg(
        &SvgInput {
            doc: input.doc,
            values: input.values,
            qr_url: input.qr_url,
        },
        &mut measurer,
    )
    .map_err(RenderError::Build)?;
    let opt = certificate_options(input.assets.clone());
    let tree =
        usvg::Tree::from_str(&built.svg, &opt).map_err(|e| RenderError::Parse(e.to_string()))?;
    Ok(Prepared {
        tree,
        svg: built.svg,
        elements: built.elements,
        text_lines: built.text_lines,
    })
}

impl Prepared {
    /// Pixel size for a given width, keeping the page's aspect ratio.
    pub fn pixel_size(&self, width_px: u32) -> (u32, u32) {
        let size = self.tree.size();
        let w = width_px.clamp(MIN_PNG_WIDTH, MAX_PNG_WIDTH);
        let h = (w as f64 * size.height() as f64 / size.width() as f64).round() as u32;
        (w, h.max(1))
    }

    pub fn render_pixmap(&self, width_px: u32) -> Result<tiny_skia::Pixmap, RenderError> {
        let (w, h) = self.pixel_size(width_px);
        let scale = w as f32 / self.tree.size().width();
        let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or(RenderError::Pixmap)?;
        resvg::render(
            &self.tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        Ok(pixmap)
    }

    pub fn render_png(&self, width_px: u32) -> Result<Vec<u8>, RenderError> {
        self.render_pixmap(width_px)?
            .encode_png()
            .map_err(|e| RenderError::Png(e.to_string()))
    }

    /// One-page PDF at the exact paper size, text as outlines.
    pub fn render_pdf(&self) -> Result<Vec<u8>, RenderError> {
        svg2pdf::to_pdf(&self.tree, pdf_conversion_options(), pdf_page_options())
            .map_err(|e| RenderError::Pdf(e.to_string()))
    }
}

pub fn pdf_conversion_options() -> svg2pdf::ConversionOptions {
    svg2pdf::ConversionOptions {
        embed_text: PDF_EMBED_TEXT,
        ..Default::default()
    }
}

/// The tree's size is in CSS pixels (96 dpi); svg2pdf turns it into points.
pub fn pdf_page_options() -> svg2pdf::PageOptions {
    svg2pdf::PageOptions { dpi: 96.0 }
}

// ---------------------------------------------------------------------------------------------
// Concurrency
// ---------------------------------------------------------------------------------------------

/// `CERTIFICATE_RENDER_CONCURRENCY`, 1 to 16, default 2.
pub fn concurrency_from_env() -> usize {
    parse_concurrency(
        std::env::var("CERTIFICATE_RENDER_CONCURRENCY")
            .ok()
            .as_deref(),
    )
}

pub fn parse_concurrency(raw: Option<&str>) -> usize {
    raw.and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|n| (1..=16).contains(n))
        .unwrap_or(DEFAULT_RENDER_CONCURRENCY)
}

/// Runs renders on the blocking thread pool, at most `permits` at a time, so a burst of
/// downloads cannot starve the async workers that carry live sessions.
#[derive(Clone)]
pub struct RenderPool {
    semaphore: Arc<tokio::sync::Semaphore>,
    permits: usize,
}

impl RenderPool {
    pub fn new(permits: usize) -> Self {
        let permits = permits.max(1);
        Self {
            semaphore: Arc::new(tokio::sync::Semaphore::new(permits)),
            permits,
        }
    }

    pub fn from_env() -> Self {
        Self::new(concurrency_from_env())
    }

    pub fn permits(&self) -> usize {
        self.permits
    }

    /// Run `job` on the blocking pool once a permit is free. The permit moves into the
    /// blocking task, so it is held until the render ends even if the caller goes away.
    pub async fn run<T, F>(&self, job: F) -> Result<T, RenderError>
    where
        F: FnOnce() -> Result<T, RenderError> + Send + 'static,
        T: Send + 'static,
    {
        let permit = self
            .semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| RenderError::Task(e.to_string()))?;
        tokio::task::spawn_blocking(move || {
            let result = job();
            drop(permit);
            result
        })
        .await
        .map_err(|e| RenderError::Task(e.to_string()))?
    }
}

/// Render a PNG through the pool (owned inputs, for handlers).
pub async fn render_png_pooled(
    pool: &RenderPool,
    doc: CertificateDoc,
    values: Values,
    qr_url: String,
    assets: Arc<AssetMap>,
    width_px: u32,
) -> Result<(Vec<u8>, Vec<ElementReport>), RenderError> {
    pool.run(move || {
        let prepared = prepare(&RenderInput {
            doc: &doc,
            values: &values,
            qr_url: &qr_url,
            assets,
        })?;
        let png = prepared.render_png(width_px)?;
        Ok((png, prepared.elements))
    })
    .await
}

/// Render a PDF through the pool (owned inputs, for handlers).
pub async fn render_pdf_pooled(
    pool: &RenderPool,
    doc: CertificateDoc,
    values: Values,
    qr_url: String,
    assets: Arc<AssetMap>,
) -> Result<Vec<u8>, RenderError> {
    pool.run(move || {
        prepare(&RenderInput {
            doc: &doc,
            values: &values,
            qr_url: &qr_url,
            assets,
        })?
        .render_pdf()
    })
    .await
}
