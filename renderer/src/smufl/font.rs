//! A SMuFL font: its outlines (read with skrifa) and its metadata.

use skrifa::{DrawMemory, Font, GlyphId, ScalerFont};

use super::error::SmuflError;
use super::glyphs::Glyph;
use super::metadata::{Anchor, EngravingDefaults, FontMetadata};
use super::path::{BBox, Path, Point, StaffSpaceSink};

/// Staff spaces in a SMuFL font's em (a five-line staff is one em high).
const STAFF_SPACES_PER_EM: f32 = 4.0;

/// A SMuFL music font with its metadata.
pub struct SmuflFont {
    scaler: ScalerFont,
    metadata: FontMetadata,
    /// The font's glyph for each [`Glyph`], by [`Glyph::index`].
    glyph_ids: Vec<Option<GlyphId>>,
    units_per_em: u16,
}

impl SmuflFont {
    /// A font from data that lives for the whole program (`include_bytes!`).
    pub fn from_static(font: &'static [u8], metadata_json: &str) -> Result<SmuflFont, SmuflError> {
        SmuflFont::from_font(Font::new(font, 0), metadata_json)
    }

    /// A font from owned data (read from a file, sent by JavaScript...).
    pub fn from_vec(font: Vec<u8>, metadata_json: &str) -> Result<SmuflFont, SmuflError> {
        SmuflFont::from_font(Font::new(font, 0), metadata_json)
    }

    fn from_font(font: Option<Font>, metadata_json: &str) -> Result<SmuflFont, SmuflError> {
        let font = font.ok_or(SmuflError::InvalidFont)?;
        let metadata = FontMetadata::from_json(metadata_json)?;
        let charmap = font.charmap();
        let glyph_ids = Glyph::ALL
            .iter()
            .map(|glyph| charmap.map_unicode(glyph.codepoint()))
            .collect();
        let units_per_em = font.units_per_em();
        Ok(SmuflFont {
            scaler: ScalerFont::unhinted(font.clone(), None),
            metadata,
            glyph_ids,
            units_per_em,
        })
    }

    /// The font's name, from its metadata.
    pub fn name(&self) -> &str {
        &self.metadata.font_name
    }

    pub fn metadata(&self) -> &FontMetadata {
        &self.metadata
    }

    pub fn engraving_defaults(&self) -> &EngravingDefaults {
        &self.metadata.engraving_defaults
    }

    pub fn units_per_em(&self) -> u16 {
        self.units_per_em
    }

    /// Whether the font draws this glyph.
    pub fn has_glyph(&self, glyph: Glyph) -> bool {
        self.glyph_id(glyph).is_some()
    }

    /// How many glyphs of the SMuFL standard the font draws.
    pub fn glyph_count(&self) -> usize {
        self.glyph_ids.iter().flatten().count()
    }

    /// The glyph's box, from the metadata.
    pub fn bbox(&self, glyph: Glyph) -> Option<BBox> {
        self.metadata.bbox(glyph)
    }

    /// The anchor's position on the glyph, from the metadata.
    pub fn anchor(&self, glyph: Glyph, anchor: Anchor) -> Option<Point> {
        self.metadata.anchor(glyph, anchor)
    }

    /// The glyph's advance width: from the metadata, else from the font.
    pub fn advance_width(&self, glyph: Glyph) -> Option<f32> {
        if let Some(width) = self.metadata.advance_width(glyph) {
            return Some(width);
        }
        let glyph_id = self.glyph_id(glyph)?;
        let outline = self.scaler.outline(glyph_id)?;
        let mut sink = self.sink();
        let drawn = outline.draw(DrawMemory::Scratch, &mut sink).ok()?;
        drawn.h_advance.map(|advance| advance * sink.scale)
    }

    /// The glyph's outline in staff spaces, y up, origin on the glyph's
    /// baseline (for a notehead: the middle of its staff position).
    pub fn outline(&self, glyph: Glyph) -> Result<Path, SmuflError> {
        let missing = || SmuflError::MissingGlyph(glyph.name());
        let glyph_id = self.glyph_id(glyph).ok_or_else(missing)?;
        let outline = self.scaler.outline(glyph_id).ok_or_else(missing)?;
        let mut sink = self.sink();
        outline
            .draw(DrawMemory::Scratch, &mut sink)
            .map_err(|source| SmuflError::Draw {
                glyph: glyph.name(),
                source,
            })?;
        Ok(sink.path)
    }

    fn glyph_id(&self, glyph: Glyph) -> Option<GlyphId> {
        self.glyph_ids.get(glyph.index()).copied().flatten()
    }

    fn sink(&self) -> StaffSpaceSink {
        StaffSpaceSink {
            scale: STAFF_SPACES_PER_EM / f32::from(self.units_per_em.max(1)),
            path: Path::default(),
        }
    }
}

#[cfg(all(test, feature = "bravura"))]
mod tests {
    use super::*;
    use crate::smufl::BRAVURA_METADATA;

    #[test]
    fn rejects_data_that_is_not_a_font() {
        let result = SmuflFont::from_vec(b"not a font".to_vec(), BRAVURA_METADATA);
        assert!(matches!(result, Err(SmuflError::InvalidFont)));
    }

    #[test]
    fn rejects_bad_metadata() {
        let result = SmuflFont::from_static(crate::smufl::BRAVURA_OTF, "{}");
        assert!(matches!(result, Err(SmuflError::Metadata(_))));
    }

    #[test]
    fn loads_bravura() -> Result<(), SmuflError> {
        let font = SmuflFont::bravura()?;
        assert_eq!(font.name(), "Bravura");
        assert_eq!(font.units_per_em(), 1000);
        assert!(font.metadata().font_version.is_some());
        assert_eq!(font.engraving_defaults().staff_line_thickness, 0.13);
        // Bravura is the SMuFL reference font: it draws nearly all of it.
        assert!(
            font.glyph_count() > Glyph::COUNT * 9 / 10,
            "{} of {}",
            font.glyph_count(),
            Glyph::COUNT
        );
        for glyph in [
            Glyph::NoteheadBlack,
            Glyph::GClef,
            Glyph::FClef,
            Glyph::N6stringTabClef,
            Glyph::AccidentalSharp,
            Glyph::RestQuarter,
        ] {
            assert!(font.has_glyph(glyph), "{glyph}");
        }
        Ok(())
    }

    #[test]
    fn notehead_metrics() -> Result<(), SmuflError> {
        let font = SmuflFont::bravura()?;
        let bbox = font.bbox(Glyph::NoteheadBlack).unwrap_or_default();
        // A black notehead is one staff space high, a bit wider.
        assert!((bbox.height() - 1.0).abs() < 0.1, "{bbox:?}");
        assert!(bbox.width() > 1.0 && bbox.width() < 1.4, "{bbox:?}");

        let stem_up = font.anchor(Glyph::NoteheadBlack, Anchor::StemUpSE);
        let stem_down = font.anchor(Glyph::NoteheadBlack, Anchor::StemDownNW);
        let (Some(stem_up), Some(stem_down)) = (stem_up, stem_down) else {
            panic!("noteheadBlack has no stem anchors");
        };
        // Up stems on the right, down stems on the left.
        assert!(stem_up.x > stem_down.x);
        assert!(font.advance_width(Glyph::NoteheadBlack).is_some());
        Ok(())
    }

    /// Bravura 1.48: the drawn `caesuraSingleStroke` (U+E4D7) is about a
    /// quarter of its `glyphBBoxes` size; every other glyph matches.
    const BRAVURA_BBOX_MISMATCHES: [Glyph; 1] = [Glyph::CaesuraSingleStroke];

    #[test]
    fn outline_matches_metadata_bbox() -> Result<(), SmuflError> {
        let font = SmuflFont::bravura()?;
        let mut checked = 0;
        for glyph in Glyph::ALL {
            let Some(expected) = font.bbox(glyph) else {
                continue;
            };
            if !font.has_glyph(glyph) || BRAVURA_BBOX_MISMATCHES.contains(&glyph) {
                continue;
            }
            let path = font.outline(glyph)?;
            let Some(drawn) = path.bounds() else {
                continue; // a blank glyph (spaces)
            };
            let corners = [
                (drawn.south_west.x, expected.south_west.x),
                (drawn.south_west.y, expected.south_west.y),
                (drawn.north_east.x, expected.north_east.x),
                (drawn.north_east.y, expected.north_east.y),
            ];
            for (found, wanted) in corners {
                assert!(
                    (found - wanted).abs() < 0.02,
                    "{glyph}: outline {drawn:?}, metadata {expected:?}"
                );
            }
            checked += 1;
        }
        assert!(checked > 2000, "only {checked} glyphs checked");
        Ok(())
    }

    #[test]
    fn missing_glyph() -> Result<(), SmuflError> {
        let font = SmuflFont::bravura()?;
        let Some(absent) = Glyph::ALL.into_iter().find(|glyph| !font.has_glyph(*glyph)) else {
            return Ok(()); // the font draws everything
        };
        assert!(matches!(
            font.outline(absent),
            Err(SmuflError::MissingGlyph(_))
        ));
        assert_eq!(
            font.advance_width(absent),
            font.metadata().advance_width(absent)
        );
        Ok(())
    }

    #[test]
    fn advance_width_from_the_font_when_metadata_has_none() -> Result<(), SmuflError> {
        let metadata = r#"{"fontName": "Bravura"}"#;
        let font = SmuflFont::from_static(crate::smufl::BRAVURA_OTF, metadata)?;
        let width = font.advance_width(Glyph::NoteheadBlack).unwrap_or_default();
        let expected = SmuflFont::bravura()?
            .advance_width(Glyph::NoteheadBlack)
            .unwrap_or_default();
        assert!((width - expected).abs() < 0.01, "{width} vs {expected}");
        Ok(())
    }
}
