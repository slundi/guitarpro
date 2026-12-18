use skrifa::ScaleError;

/// What can go wrong when loading a SMuFL font or drawing one of its glyphs.
#[derive(Debug, thiserror::Error)]
pub enum SmuflError {
    #[error("the font data is not a font that can be read (OpenType, TrueType or CFF)")]
    InvalidFont,
    #[error("invalid SMuFL metadata: {0}")]
    Metadata(#[from] serde_json::Error),
    #[error("the font has no glyph {0}")]
    MissingGlyph(&'static str),
    #[error("cannot draw glyph {glyph}: {source}")]
    Draw {
        glyph: &'static str,
        #[source]
        source: ScaleError,
    },
}
