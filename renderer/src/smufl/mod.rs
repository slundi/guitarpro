//! SMuFL music fonts: glyphs by name, outlines and metadata.
//!
//! Every length here is in **staff spaces** (the gap between two staff
//! lines), with y pointing **up**, as in the SMuFL metadata. A SMuFL font's
//! em is four staff spaces: the height of a five-line staff.

#[cfg(feature = "bravura")]
mod bravura;
mod error;
mod font;
mod glyph;
#[rustfmt::skip]
mod glyphs;
mod metadata;
mod path;

#[cfg(feature = "bravura")]
pub use bravura::{BRAVURA_METADATA, BRAVURA_OTF};
pub use error::SmuflError;
pub use font::SmuflFont;
pub use glyphs::Glyph;
pub use metadata::{Anchor, EngravingDefaults, FontMetadata};
pub use path::{BBox, Path, PathCommand, Point};
