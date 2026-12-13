// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-018 certificates: the template document and the server-side renderer.
//!
//! JSON document → SVG string (built here, never taken from a user) → usvg tree → PNG
//! (`resvg`) and PDF (`svg2pdf`, text as outlines). See `plans/AF-018-certificate-builder.md`
//! in the workspace for the design and the evidence behind each rule.

pub mod assets;
pub mod doc;
pub mod hijri;
pub mod kind;
pub mod layout;
pub mod render;
pub mod runtime;
pub mod serial;
pub mod settings;
pub mod starters;
pub mod svg;

pub use doc::{CertificateDoc, Values, FONT_FAMILIES, PLACEHOLDERS};
pub use kind::Kind;
pub use render::{
    prepare, Asset, AssetKind, AssetMap, Prepared, RenderError, RenderInput, RenderPool,
};
pub use runtime::CertificateRuntime;
pub use settings::CertificateSettings;
