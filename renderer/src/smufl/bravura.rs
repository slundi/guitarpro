//! Bravura (Steinberg, SIL Open Font License 1.1), embedded with the
//! `bravura` feature. Sources and license: `renderer/README.md`.

use super::error::SmuflError;
use super::font::SmuflFont;

/// `Bravura.otf`.
pub const BRAVURA_OTF: &[u8] = include_bytes!("../../assets/Bravura.otf");
/// Bravura's SMuFL metadata (minified `redist/Bravura.json`).
pub const BRAVURA_METADATA: &str = include_str!("../../assets/bravura_metadata.json");

impl SmuflFont {
    /// Bravura, from the embedded font and metadata.
    pub fn bravura() -> Result<SmuflFont, SmuflError> {
        SmuflFont::from_static(BRAVURA_OTF, BRAVURA_METADATA)
    }
}
