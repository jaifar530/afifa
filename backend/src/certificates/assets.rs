// SPDX-License-Identifier: AGPL-3.0-or-later

//! Uploaded certificate images (AF-018 plan, section 5 "Images" and 2.4 rule 9).
//!
//! An upload is accepted only when it is a PNG or a JPEG by its magic bytes, its header
//! decodes, it is at most 6000×6000 px, and the **whole image decodes**: usvg drops an image it
//! cannot decode without an error (phase 1 finding), so a truncated file must be refused here,
//! not discovered as a blank area on a printed certificate. Phase 1 showed that JPEG renders,
//! so both formats are accepted. The decoders are the `image` crate's (already in the build
//! through `svg2pdf`). Its JPEG decoder accepts a truncated file (it fills the missing part),
//! while resvg's drops it, so a JPEG is also drawn once through resvg ([`resvg_draws_jpeg`]).
//!
//! Previews and thumbnails draw a scaled-down copy of each image ([`scale_for`],
//! [`scaled_copy`]), made once and cached by the runtime.

use std::io::Cursor;

use image::{ImageFormat, ImageReader, Limits};
use sha2::{Digest, Sha256};

use super::render::AssetKind;

/// Largest width or height of an uploaded image.
pub const MAX_ASSET_DIM: u32 = 6000;
/// Size cap of a page background.
pub const MAX_BACKGROUND_BYTES: usize = 12 * 1024 * 1024;
/// Size cap of any other image (logo, signature, stamp).
pub const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
/// Route-level body limit of the upload endpoint: the background cap and a little room.
pub const UPLOAD_BODY_LIMIT: usize = MAX_BACKGROUND_BYTES + 64 * 1024;
/// Memory a full decode may take (a 6000×6000 RGBA image is 144 MB).
const DECODE_MAX_ALLOC: u64 = 192 * 1024 * 1024;

/// What an upload is for (`?use=`): it decides the size cap only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetUse {
    Background,
    Image,
}

impl AssetUse {
    pub fn parse(s: Option<&str>) -> Option<Self> {
        match s.unwrap_or("image") {
            "background" => Some(Self::Background),
            "image" => Some(Self::Image),
            _ => None,
        }
    }

    pub fn max_bytes(self) -> usize {
        match self {
            Self::Background => MAX_BACKGROUND_BYTES,
            Self::Image => MAX_IMAGE_BYTES,
        }
    }
}

/// An upload that passed every check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedImage {
    pub kind: AssetKind,
    pub width: u32,
    pub height: u32,
    /// Lower-case hex SHA-256 of the bytes (deduplication key).
    pub sha256: String,
}

/// Why an upload was refused. `TooLarge` answers `certificate_asset_too_large`, `Invalid`
/// answers `certificate_asset_invalid`; the reason goes into the answer for the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetCheckError {
    /// `bytes`, `dimensions`.
    TooLarge(&'static str),
    /// `empty`, `format`, `header`, `decode`.
    Invalid(&'static str),
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn image_format(kind: AssetKind) -> ImageFormat {
    match kind {
        AssetKind::Png => ImageFormat::Png,
        AssetKind::Jpeg => ImageFormat::Jpeg,
    }
}

fn decode_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_ASSET_DIM);
    limits.max_image_height = Some(MAX_ASSET_DIM);
    limits.max_alloc = Some(DECODE_MAX_ALLOC);
    limits
}

/// Every upload check, in order: size cap for the use, magic bytes, header, dimensions, full
/// decode. CPU work: run it on the render pool.
pub fn check_upload(bytes: &[u8], use_: AssetUse) -> Result<CheckedImage, AssetCheckError> {
    if bytes.is_empty() {
        return Err(AssetCheckError::Invalid("empty"));
    }
    if bytes.len() > use_.max_bytes() {
        return Err(AssetCheckError::TooLarge("bytes"));
    }
    let kind = AssetKind::sniff(bytes).ok_or(AssetCheckError::Invalid("format"))?;
    let reader = || ImageReader::with_format(Cursor::new(bytes), image_format(kind));
    let (width, height) = reader()
        .into_dimensions()
        .map_err(|_| AssetCheckError::Invalid("header"))?;
    if width == 0 || height == 0 {
        return Err(AssetCheckError::Invalid("header"));
    }
    if width > MAX_ASSET_DIM || height > MAX_ASSET_DIM {
        return Err(AssetCheckError::TooLarge("dimensions"));
    }
    let mut full = reader();
    full.limits(decode_limits());
    full.decode()
        .map_err(|_| AssetCheckError::Invalid("decode"))?;
    if kind == AssetKind::Jpeg && !resvg_draws_jpeg(bytes) {
        return Err(AssetCheckError::Invalid("decode"));
    }
    Ok(CheckedImage {
        kind,
        width,
        height,
        sha256: sha256_hex(bytes),
    })
}

/// Draws the JPEG through the certificate renderer on a transparent canvas. A JPEG has no
/// transparency, so every pixel is opaque when resvg decoded it, and the canvas stays empty when
/// it did not.
pub fn resvg_draws_jpeg(bytes: &[u8]) -> bool {
    use resvg::{tiny_skia, usvg};
    let id = uuid::Uuid::nil();
    let Some(asset) = super::render::Asset::from_bytes(bytes.to_vec()) else {
        return false;
    };
    let mut map = super::render::AssetMap::new();
    map.insert(id, asset);
    let opt = super::render::certificate_options(std::sync::Arc::new(map));
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="16" height="16" viewBox="0 0 16 16"><image href="{}" x="0" y="0" width="16" height="16" preserveAspectRatio="none"/></svg>"#,
        super::svg::asset_href(&id)
    );
    let Ok(tree) = usvg::Tree::from_str(&svg, &opt) else {
        return false;
    };
    let Some(mut pixmap) = tiny_skia::Pixmap::new(16, 16) else {
        return false;
    };
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    pixmap.pixels().iter().all(|p| p.alpha() == 255)
}

/// Size of the scaled copy of a `w`×`h` image used when the page is drawn `page_px` pixels
/// wide and `page_px_h` high, or None when the original is not larger than needed. The copy
/// still covers the whole page at that size (the `cover` case needs the most pixels), so the
/// preview looks the same as a render from the original at that width.
pub fn scale_for(w: u32, h: u32, page_px: u32, page_px_h: u32) -> Option<(u32, u32)> {
    if w == 0 || h == 0 {
        return None;
    }
    let factor = (page_px as f64 / w as f64).max(page_px_h as f64 / h as f64);
    if factor >= 0.9 {
        return None;
    }
    let sw = ((w as f64 * factor).ceil() as u32).clamp(1, w);
    let sh = ((h as f64 * factor).ceil() as u32).clamp(1, h);
    Some((sw, sh))
}

/// Decodes an image and returns a `w`×`h` copy in the same format (JPEG quality 90, PNG with
/// its transparency). CPU work: run it on the render pool.
pub fn scaled_copy(bytes: &[u8], kind: AssetKind, w: u32, h: u32) -> Result<Vec<u8>, String> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), image_format(kind));
    reader.limits(decode_limits());
    let img = reader.decode().map_err(|e| e.to_string())?;
    let small = img.thumbnail_exact(w, h);
    let mut out = Vec::new();
    match kind {
        AssetKind::Jpeg => {
            let rgb = small.to_rgb8();
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
            enc.encode_image(&rgb).map_err(|e| e.to_string())?;
        }
        AssetKind::Png => {
            let rgba = small.to_rgba8();
            let enc = image::codecs::png::PngEncoder::new_with_quality(
                &mut out,
                image::codecs::png::CompressionType::Fast,
                image::codecs::png::FilterType::Adaptive,
            );
            image::ImageEncoder::write_image(
                enc,
                rgba.as_raw(),
                rgba.width(),
                rgba.height(),
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 30, 255]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }

    fn jpeg(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(w, h, image::Rgb([30, 30, 200]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Jpeg)
            .unwrap();
        out
    }

    /// A JPEG with detail (a flat one compresses into almost nothing).
    fn jpeg_noise(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([
                (x * 7 % 251) as u8,
                (y * 13 % 241) as u8,
                ((x ^ y) % 256) as u8,
            ])
        });
        let mut out = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Jpeg)
            .unwrap();
        out
    }

    #[test]
    fn accepts_png_and_jpeg() {
        let p = check_upload(&png(40, 20), AssetUse::Image).unwrap();
        assert_eq!((p.kind, p.width, p.height), (AssetKind::Png, 40, 20));
        assert_eq!(p.sha256.len(), 64);
        let j = check_upload(&jpeg(30, 50), AssetUse::Background).unwrap();
        assert_eq!((j.kind, j.width, j.height), (AssetKind::Jpeg, 30, 50));
    }

    #[test]
    fn refuses_bad_files() {
        assert_eq!(
            check_upload(b"", AssetUse::Image),
            Err(AssetCheckError::Invalid("empty"))
        );
        assert_eq!(
            check_upload(b"GIF89a....", AssetUse::Image),
            Err(AssetCheckError::Invalid("format"))
        );
        assert_eq!(
            check_upload(
                b"<svg xmlns='http://www.w3.org/2000/svg'/>",
                AssetUse::Image
            ),
            Err(AssetCheckError::Invalid("format"))
        );
        // PNG magic bytes and nothing else.
        assert_eq!(
            check_upload(
                &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
                AssetUse::Image
            ),
            Err(AssetCheckError::Invalid("header"))
        );
        // A truncated PNG: the header reads, the pixels do not.
        let full = png(300, 300);
        let cut = &full[..full.len() / 2];
        assert_eq!(
            check_upload(cut, AssetUse::Image),
            Err(AssetCheckError::Invalid("decode"))
        );
        // A JPEG cut before its scan: refused, and resvg would not draw it either.
        let full = jpeg_noise(300, 300);
        assert!(resvg_draws_jpeg(&full));
        let sos = full.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
        let cut = &full[..sos];
        assert!(!resvg_draws_jpeg(cut));
        assert!(matches!(
            check_upload(cut, AssetUse::Image),
            Err(AssetCheckError::Invalid("header" | "decode"))
        ));
        // Cut inside the scan: both decoders fill the missing part (grey), so it is accepted;
        // the builder's preview shows it as it will print.
        let cut = &full[..full.len() * 2 / 3];
        assert!(resvg_draws_jpeg(cut));
        assert!(check_upload(cut, AssetUse::Image).is_ok());
        // Only the start of the header (phase 1's undecodable JPEG).
        assert!(!resvg_draws_jpeg(&full[..40]));
        assert_eq!(
            check_upload(&full[..40], AssetUse::Image),
            Err(AssetCheckError::Invalid("header"))
        );
    }

    #[test]
    fn size_caps() {
        let big = vec![0u8; MAX_IMAGE_BYTES + 1];
        assert_eq!(
            check_upload(&big, AssetUse::Image),
            Err(AssetCheckError::TooLarge("bytes"))
        );
        let huge = vec![0u8; MAX_BACKGROUND_BYTES + 1];
        assert_eq!(
            check_upload(&huge, AssetUse::Background),
            Err(AssetCheckError::TooLarge("bytes"))
        );
        // 6001 px wide: refused before decoding.
        let wide = png(6001, 1);
        assert_eq!(
            check_upload(&wide, AssetUse::Image),
            Err(AssetCheckError::TooLarge("dimensions"))
        );
        assert!(check_upload(&png(6000, 1), AssetUse::Image).is_ok());
        assert_eq!(AssetUse::parse(None), Some(AssetUse::Image));
        assert_eq!(
            AssetUse::parse(Some("background")),
            Some(AssetUse::Background)
        );
        assert_eq!(AssetUse::parse(Some("frame")), None);
    }

    #[test]
    fn scaled_copies_cover_the_page() {
        // A4 at 1400 px is 1400×990: a 3508×2480 background is scaled to 1401×991 or so.
        let (w, h) = scale_for(3508, 2480, 1400, 990).unwrap();
        assert!(w >= 1400 && h >= 990 && w < 1420, "{w}×{h}");
        // Already small enough: the original is used.
        assert_eq!(scale_for(1400, 990, 1400, 990), None);
        assert_eq!(scale_for(300, 300, 1400, 990), None);
        // A tall image on a wide page keeps the page width covered.
        let (w, h) = scale_for(2000, 6000, 1400, 990).unwrap();
        assert!(w >= 1400 && h >= 990, "{w}×{h}");

        for (bytes, kind) in [
            (png(800, 400), AssetKind::Png),
            (jpeg(800, 400), AssetKind::Jpeg),
        ] {
            let copy = scaled_copy(&bytes, kind, 200, 100).unwrap();
            let c = check_upload(&copy, AssetUse::Image).unwrap();
            assert_eq!((c.kind, c.width, c.height), (kind, 200, 100));
        }
    }
}
