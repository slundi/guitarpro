//! A SMuFL font's metadata JSON (`<font>_metadata.json`): line thicknesses,
//! glyph boxes, anchors and advance widths, all in staff spaces.

use std::collections::HashMap;

use serde::Deserialize;

use super::error::SmuflError;
use super::glyphs::Glyph;
use super::path::{BBox, Point};

/// Line thicknesses and spacings the font's designer recommends, in staff
/// spaces. A value missing from the metadata takes Bravura's.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EngravingDefaults {
    pub arrow_shaft_thickness: f32,
    pub barline_separation: f32,
    pub beam_spacing: f32,
    pub beam_thickness: f32,
    pub bracket_thickness: f32,
    pub dashed_barline_dash_length: f32,
    pub dashed_barline_gap_length: f32,
    pub dashed_barline_thickness: f32,
    pub h_bar_thickness: f32,
    pub hairpin_thickness: f32,
    pub leger_line_extension: f32,
    pub leger_line_thickness: f32,
    pub lyric_line_thickness: f32,
    pub octave_line_thickness: f32,
    pub pedal_line_thickness: f32,
    pub repeat_barline_dot_separation: f32,
    pub repeat_ending_line_thickness: f32,
    pub slur_endpoint_thickness: f32,
    pub slur_midpoint_thickness: f32,
    pub staff_line_thickness: f32,
    pub stem_thickness: f32,
    pub sub_bracket_thickness: f32,
    pub text_enclosure_thickness: f32,
    /// Text fonts that suit the music font, best first.
    pub text_font_family: Vec<String>,
    pub thick_barline_thickness: f32,
    pub thin_barline_thickness: f32,
    pub thin_thick_barline_separation: f32,
    pub tie_endpoint_thickness: f32,
    pub tie_midpoint_thickness: f32,
    pub tuplet_bracket_thickness: f32,
}

impl Default for EngravingDefaults {
    /// Bravura 1.48's values.
    fn default() -> Self {
        EngravingDefaults {
            arrow_shaft_thickness: 0.16,
            barline_separation: 0.4,
            beam_spacing: 0.25,
            beam_thickness: 0.5,
            bracket_thickness: 0.5,
            dashed_barline_dash_length: 0.5,
            dashed_barline_gap_length: 0.25,
            dashed_barline_thickness: 0.16,
            h_bar_thickness: 1.0,
            hairpin_thickness: 0.16,
            leger_line_extension: 0.4,
            leger_line_thickness: 0.16,
            lyric_line_thickness: 0.16,
            octave_line_thickness: 0.16,
            pedal_line_thickness: 0.16,
            repeat_barline_dot_separation: 0.16,
            repeat_ending_line_thickness: 0.16,
            slur_endpoint_thickness: 0.1,
            slur_midpoint_thickness: 0.22,
            staff_line_thickness: 0.13,
            stem_thickness: 0.12,
            sub_bracket_thickness: 0.16,
            text_enclosure_thickness: 0.16,
            text_font_family: Vec::new(),
            thick_barline_thickness: 0.5,
            thin_barline_thickness: 0.16,
            thin_thick_barline_separation: 0.4,
            tie_endpoint_thickness: 0.1,
            tie_midpoint_thickness: 0.22,
            tuplet_bracket_thickness: 0.16,
        }
    }
}

/// A named point on a glyph, used to attach stems, stack accidentals, etc.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Anchor {
    StemUpSE,
    StemDownNW,
    StemUpNW,
    StemDownSW,
    SplitStemUpSE,
    SplitStemUpSW,
    SplitStemDownNE,
    SplitStemDownNW,
    NominalWidth,
    NumeralTop,
    NumeralBottom,
    CutOutNE,
    CutOutSE,
    CutOutSW,
    CutOutNW,
    GraceNoteSlashSW,
    GraceNoteSlashNE,
    GraceNoteSlashNW,
    GraceNoteSlashSE,
    RepeatOffset,
    NoteheadOrigin,
    OpticalCenter,
}

impl Anchor {
    /// The anchor with this SMuFL name (`"stemUpSE"`); `None` for names the
    /// SMuFL standard does not define.
    pub fn from_name(name: &str) -> Option<Anchor> {
        Some(match name {
            "stemUpSE" => Anchor::StemUpSE,
            "stemDownNW" => Anchor::StemDownNW,
            "stemUpNW" => Anchor::StemUpNW,
            "stemDownSW" => Anchor::StemDownSW,
            "splitStemUpSE" => Anchor::SplitStemUpSE,
            "splitStemUpSW" => Anchor::SplitStemUpSW,
            "splitStemDownNE" => Anchor::SplitStemDownNE,
            "splitStemDownNW" => Anchor::SplitStemDownNW,
            "nominalWidth" => Anchor::NominalWidth,
            "numeralTop" => Anchor::NumeralTop,
            "numeralBottom" => Anchor::NumeralBottom,
            "cutOutNE" => Anchor::CutOutNE,
            "cutOutSE" => Anchor::CutOutSE,
            "cutOutSW" => Anchor::CutOutSW,
            "cutOutNW" => Anchor::CutOutNW,
            "graceNoteSlashSW" => Anchor::GraceNoteSlashSW,
            "graceNoteSlashNE" => Anchor::GraceNoteSlashNE,
            "graceNoteSlashNW" => Anchor::GraceNoteSlashNW,
            "graceNoteSlashSE" => Anchor::GraceNoteSlashSE,
            "repeatOffset" => Anchor::RepeatOffset,
            "noteheadOrigin" => Anchor::NoteheadOrigin,
            "opticalCenter" => Anchor::OpticalCenter,
            _ => return None,
        })
    }
}

/// The parts of a SMuFL metadata file the renderer uses, indexed by
/// [`Glyph`]. Glyphs outside the SMuFL standard (a font's optional glyphs,
/// ligatures, stylistic sets) are left out.
#[derive(Clone, Debug)]
pub struct FontMetadata {
    pub font_name: String,
    /// As written in the file (a number for Bravura, sometimes a string).
    pub font_version: Option<String>,
    pub engraving_defaults: EngravingDefaults,
    bboxes: Vec<Option<BBox>>,
    advance_widths: Vec<Option<f32>>,
    anchors: HashMap<(Glyph, Anchor), Point>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMetadata {
    font_name: String,
    #[serde(default)]
    font_version: Option<serde_json::Value>,
    #[serde(default)]
    engraving_defaults: EngravingDefaults,
    #[serde(default, rename = "glyphBBoxes")]
    glyph_bboxes: HashMap<String, RawBBox>,
    #[serde(default)]
    glyph_advance_widths: HashMap<String, f32>,
    #[serde(default)]
    glyphs_with_anchors: HashMap<String, HashMap<String, [f32; 2]>>,
}

#[derive(Deserialize)]
struct RawBBox {
    #[serde(rename = "bBoxSW")]
    south_west: [f32; 2],
    #[serde(rename = "bBoxNE")]
    north_east: [f32; 2],
}

fn point([x, y]: [f32; 2]) -> Point {
    Point::new(x, y)
}

impl FontMetadata {
    /// Reads a SMuFL metadata file.
    pub fn from_json(json: &str) -> Result<FontMetadata, SmuflError> {
        let raw: RawMetadata = serde_json::from_str(json)?;

        let mut bboxes = vec![None; Glyph::COUNT];
        for (name, bbox) in &raw.glyph_bboxes {
            if let Some(glyph) = Glyph::from_name(name) {
                bboxes[glyph.index()] = Some(BBox {
                    south_west: point(bbox.south_west),
                    north_east: point(bbox.north_east),
                });
            }
        }

        let mut advance_widths = vec![None; Glyph::COUNT];
        for (name, width) in &raw.glyph_advance_widths {
            if let Some(glyph) = Glyph::from_name(name) {
                advance_widths[glyph.index()] = Some(*width);
            }
        }

        let mut anchors = HashMap::new();
        for (name, glyph_anchors) in &raw.glyphs_with_anchors {
            let Some(glyph) = Glyph::from_name(name) else {
                continue;
            };
            for (anchor_name, position) in glyph_anchors {
                if let Some(anchor) = Anchor::from_name(anchor_name) {
                    anchors.insert((glyph, anchor), point(*position));
                }
            }
        }

        let font_version = raw.font_version.map(|version| match version {
            serde_json::Value::String(text) => text,
            other => other.to_string(),
        });

        Ok(FontMetadata {
            font_name: raw.font_name,
            font_version,
            engraving_defaults: raw.engraving_defaults,
            bboxes,
            advance_widths,
            anchors,
        })
    }

    /// The glyph's box (`glyphBBoxes`).
    pub fn bbox(&self, glyph: Glyph) -> Option<BBox> {
        self.bboxes.get(glyph.index()).copied().flatten()
    }

    /// The glyph's advance width (`glyphAdvanceWidths`).
    pub fn advance_width(&self, glyph: Glyph) -> Option<f32> {
        self.advance_widths.get(glyph.index()).copied().flatten()
    }

    /// The anchor's position on the glyph (`glyphsWithAnchors`).
    pub fn anchor(&self, glyph: Glyph, anchor: Anchor) -> Option<Point> {
        self.anchors.get(&(glyph, anchor)).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "fontName": "Sample",
        "fontVersion": 1.5,
        "engravingDefaults": {"staffLineThickness": 0.1, "textFontFamily": ["Serif"]},
        "glyphBBoxes": {
            "noteheadBlack": {"bBoxNE": [1.18, 0.5], "bBoxSW": [0.0, -0.5]},
            "notAGlyph": {"bBoxNE": [1.0, 1.0], "bBoxSW": [0.0, 0.0]}
        },
        "glyphAdvanceWidths": {"noteheadBlack": 1.18},
        "glyphsWithAnchors": {
            "noteheadBlack": {"stemUpSE": [1.18, 0.168], "mark0": [0.0, 0.0]},
            "notAGlyph": {"stemUpSE": [1.0, 1.0]}
        },
        "optionalGlyphs": {}
    }"#;

    #[test]
    fn reads_metadata() -> Result<(), SmuflError> {
        let metadata = FontMetadata::from_json(SAMPLE)?;
        assert_eq!(metadata.font_name, "Sample");
        assert_eq!(metadata.font_version.as_deref(), Some("1.5"));

        let defaults = &metadata.engraving_defaults;
        assert_eq!(defaults.staff_line_thickness, 0.1);
        assert_eq!(defaults.text_font_family, vec!["Serif".to_string()]);
        // Missing from the file: Bravura's value.
        assert_eq!(defaults.stem_thickness, 0.12);

        let bbox = metadata.bbox(Glyph::NoteheadBlack);
        assert_eq!(
            bbox,
            Some(BBox {
                south_west: Point::new(0.0, -0.5),
                north_east: Point::new(1.18, 0.5),
            })
        );
        assert_eq!(metadata.bbox(Glyph::GClef), None);
        assert_eq!(metadata.advance_width(Glyph::NoteheadBlack), Some(1.18));
        assert_eq!(metadata.advance_width(Glyph::GClef), None);
        assert_eq!(
            metadata.anchor(Glyph::NoteheadBlack, Anchor::StemUpSE),
            Some(Point::new(1.18, 0.168))
        );
        assert_eq!(
            metadata.anchor(Glyph::NoteheadBlack, Anchor::StemDownNW),
            None
        );
        Ok(())
    }

    #[test]
    fn version_as_string_or_missing() -> Result<(), SmuflError> {
        let text = FontMetadata::from_json(r#"{"fontName": "A", "fontVersion": "2.0b"}"#)?;
        assert_eq!(text.font_version.as_deref(), Some("2.0b"));
        let missing = FontMetadata::from_json(r#"{"fontName": "B"}"#)?;
        assert_eq!(missing.font_version, None);
        assert_eq!(missing.engraving_defaults, EngravingDefaults::default());
        Ok(())
    }

    #[test]
    fn rejects_bad_json() {
        assert!(matches!(
            FontMetadata::from_json("{}"),
            Err(SmuflError::Metadata(_))
        ));
        assert!(FontMetadata::from_json("not json").is_err());
    }

    #[test]
    fn anchor_names() {
        assert_eq!(Anchor::from_name("cutOutNE"), Some(Anchor::CutOutNE));
        assert_eq!(
            Anchor::from_name("opticalCenter"),
            Some(Anchor::OpticalCenter)
        );
        assert_eq!(Anchor::from_name("mark0"), None);
    }
}
