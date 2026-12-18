//! Lookups on [`Glyph`]; the enum itself is generated in `glyphs.rs`.

use std::fmt;

use super::glyphs::{Glyph, TABLE};

impl Glyph {
    /// Position in [`Glyph::ALL`], for tables indexed by glyph.
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The glyph at `index` in [`Glyph::ALL`].
    pub fn from_index(index: usize) -> Option<Glyph> {
        Glyph::ALL.get(index).copied()
    }

    /// The SMuFL name, e.g. `"noteheadBlack"`.
    pub fn name(self) -> &'static str {
        TABLE[self as usize].0
    }

    /// The SMuFL codepoint, e.g. `0xE0A4`.
    pub fn codepoint(self) -> u32 {
        TABLE[self as usize].1
    }

    /// The codepoint as a `char` (all SMuFL codepoints are characters).
    pub fn as_char(self) -> char {
        char::from_u32(self.codepoint()).unwrap_or(char::REPLACEMENT_CHARACTER)
    }

    /// The glyph with this SMuFL name.
    pub fn from_name(name: &str) -> Option<Glyph> {
        TABLE
            .binary_search_by(|(entry, _)| (*entry).cmp(name))
            .ok()
            .and_then(Glyph::from_index)
    }
}

impl fmt::Display for Glyph {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_by_name() {
        assert_eq!(
            Glyph::from_name("noteheadBlack"),
            Some(Glyph::NoteheadBlack)
        );
        assert_eq!(Glyph::from_name("gClef"), Some(Glyph::GClef));
        assert_eq!(
            Glyph::from_name("6stringTabClef"),
            Some(Glyph::N6stringTabClef)
        );
        assert_eq!(Glyph::from_name("NoteheadBlack"), None);
        assert_eq!(Glyph::from_name(""), None);
    }

    #[test]
    fn name_and_codepoint() {
        assert_eq!(Glyph::NoteheadBlack.name(), "noteheadBlack");
        assert_eq!(Glyph::NoteheadBlack.codepoint(), 0xE0A4);
        assert_eq!(Glyph::GClef.as_char(), '\u{E050}');
        assert_eq!(Glyph::N6stringTabClef.to_string(), "6stringTabClef");
    }

    #[test]
    fn every_glyph_round_trips() {
        for (index, glyph) in Glyph::ALL.iter().enumerate() {
            assert_eq!(glyph.index(), index);
            assert_eq!(Glyph::from_index(index), Some(*glyph));
            assert_eq!(Glyph::from_name(glyph.name()), Some(*glyph));
            assert_ne!(glyph.as_char(), char::REPLACEMENT_CHARACTER);
        }
        assert_eq!(Glyph::from_index(Glyph::COUNT), None);
    }
}
