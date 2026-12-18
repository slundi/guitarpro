//! Score and tab renderer for the `guitarpro` optimized model, drawn with
//! SMuFL music fonts. See `docs/Roadmap-renderer.md`.
//!
//! Phase 0: SMuFL font access ([`smufl`]). Layout and SVG output come next.

pub mod smufl;

pub use smufl::{
    Anchor, BBox, EngravingDefaults, FontMetadata, Glyph, Path, PathCommand, Point, SmuflError,
    SmuflFont,
};
