//! Clefs, key and time signatures, barlines: the signs around the notes.
//! Each function draws at `x` and returns the width it took.

use guitarpro::model::optimized::metadata::TimeSignature;
use guitarpro::model::optimized::timeline::BarlineStyle;
use guitarpro::model::optimized::track::Clef;

use crate::scene::Item;
use crate::smufl::{Glyph, Point, SmuflFont};

/// The staff's top line as a diatonic number (octave × 7 + step), for the
/// clef's notes as they sound: a clef with an 8 below shows them an octave
/// higher.
pub(crate) fn top_line(clef: Clef) -> i32 {
    let base = match clef {
        clef if is_bass(clef) => 26, // A3
        Clef::Alto => 32,            // G4
        Clef::Tenor => 30,           // E4
        _ => 38,                     // F5
    };
    base + 7 * i32::from(clef.octave_change())
}

/// A note's y on the staff (0 = top line, 4 = bottom line).
pub(crate) fn line_y(clef: Clef, line: i32) -> f32 {
    (top_line(clef) - line) as f32 / 2.0
}

fn clef_glyph(clef: Clef, change: bool) -> (Glyph, f32) {
    match (clef, change) {
        (Clef::Treble, true) => (Glyph::GClefChange, 3.0),
        (Clef::Bass, true) => (Glyph::FClefChange, 1.0),
        (Clef::Alto, true) => (Glyph::CClefChange, 2.0),
        (Clef::Tenor, true) => (Glyph::CClefChange, 1.0),
        (Clef::Treble, false) | (Clef::Tab, _) => (Glyph::GClef, 3.0),
        (Clef::Treble8vb, _) => (Glyph::GClef8vb, 3.0),
        (Clef::Treble8va, _) => (Glyph::GClef8va, 3.0),
        (Clef::Bass, false) => (Glyph::FClef, 1.0),
        (Clef::Bass8vb, _) => (Glyph::FClef8vb, 1.0),
        (Clef::Bass8va, _) => (Glyph::FClef8va, 1.0),
        (Clef::Treble15ma, _) => (Glyph::GClef15ma, 3.0),
        (Clef::Treble15mb, _) => (Glyph::GClef15mb, 3.0),
        (Clef::Bass15ma, _) => (Glyph::FClef15ma, 1.0),
        (Clef::Bass15mb, _) => (Glyph::FClef15mb, 1.0),
        (Clef::Alto, false) => (Glyph::CClef, 2.0),
        (Clef::Tenor, false) => (Glyph::CClef, 1.0),
        (Clef::Percussion, _) => (Glyph::UnpitchedPercussionClef1, 2.0),
    }
}

/// The width of a glyph (its box), or `fallback` without metadata.
pub(crate) fn glyph_width(font: &SmuflFont, glyph: Glyph, fallback: f32) -> f32 {
    font.bbox(glyph).map_or(fallback, |bbox| bbox.north_east.x)
}

pub(crate) fn clef(
    font: &SmuflFont,
    clef: Clef,
    change: bool,
    x: f32,
    items: &mut Vec<Item>,
) -> f32 {
    let (glyph, y) = clef_glyph(clef, change);
    items.push(Item::Glyph {
        glyph,
        at: Point::new(x, y),
    });
    glyph_width(font, glyph, 2.7)
}

fn is_bass(clef: Clef) -> bool {
    matches!(
        clef,
        Clef::Bass | Clef::Bass8vb | Clef::Bass8va | Clef::Bass15mb | Clef::Bass15ma
    )
}

/// Where a key's sharps and flats go (y), by clef.
fn key_positions(clef: Clef, sharps: bool) -> [f32; 7] {
    let treble_sharps = [0.0, 1.5, -0.5, 1.0, 2.5, 0.5, 2.0];
    let treble_flats = [2.0, 0.5, 2.5, 1.0, 3.0, 1.5, 3.5];
    let shifted = |positions: [f32; 7], by: f32| positions.map(|y| y + by);
    match (clef, sharps) {
        (bass, true) if is_bass(bass) => shifted(treble_sharps, 1.0),
        (bass, false) if is_bass(bass) => shifted(treble_flats, 1.0),
        (Clef::Alto, true) => shifted(treble_sharps, 0.5),
        (Clef::Alto, false) => shifted(treble_flats, 0.5),
        // Tenor sharps zigzag from below the staff's middle.
        (Clef::Tenor, true) => [-0.5, 1.0, 2.5, 0.5, 2.0, 0.0, 1.5],
        (Clef::Tenor, false) => shifted(treble_flats, -0.5),
        (_, true) => treble_sharps,
        (_, false) => treble_flats,
    }
}

/// A key signature of `fifths` (sharps > 0, flats < 0); 0 draws nothing.
pub(crate) fn key(font: &SmuflFont, clef: Clef, fifths: i8, x: f32, items: &mut Vec<Item>) -> f32 {
    let count = usize::from(fifths.unsigned_abs()).min(7);
    if count == 0 || clef == Clef::Percussion {
        return 0.0;
    }
    let sharps = fifths > 0;
    let glyph = if sharps {
        Glyph::AccidentalSharp
    } else {
        Glyph::AccidentalFlat
    };
    let step = glyph_width(font, glyph, 1.0) + 0.1;
    for (position, y) in key_positions(clef, sharps).iter().take(count).enumerate() {
        items.push(Item::Glyph {
            glyph,
            at: Point::new(x + position as f32 * step, *y),
        });
    }
    count as f32 * step
}

/// A key change from `previous` to `fifths`: naturals cancelling the old
/// key's sharps or flats the new one drops (all of them going to C or to
/// the other kind), then the new key. Returns the width taken.
pub(crate) fn key_change(
    font: &SmuflFont,
    clef: Clef,
    previous: i8,
    fifths: i8,
    x: f32,
    items: &mut Vec<Item>,
) -> f32 {
    let old = usize::from(previous.unsigned_abs()).min(7);
    let new = usize::from(fifths.unsigned_abs()).min(7);
    let same_kind = (previous > 0) == (fifths > 0) && fifths != 0;
    let kept = if same_kind { new.min(old) } else { 0 };
    if clef == Clef::Percussion || old <= kept {
        return key(font, clef, fifths, x, items);
    }
    let step = glyph_width(font, Glyph::AccidentalNatural, 0.7) + 0.1;
    let positions = key_positions(clef, previous > 0);
    let mut cursor = x;
    for y in &positions[kept..old] {
        items.push(Item::Glyph {
            glyph: Glyph::AccidentalNatural,
            at: Point::new(cursor, *y),
        });
        cursor += step;
    }
    let width = key(font, clef, fifths, cursor + 0.4, items);
    if width > 0.0 {
        cursor + 0.4 + width - x
    } else {
        cursor - x
    }
}

fn digit_glyphs(number: u8) -> Vec<Glyph> {
    number
        .to_string()
        .chars()
        .filter_map(|digit| Glyph::from_name(&format!("timeSig{digit}")))
        .collect()
}

/// A time signature: the numerator over the denominator, each centred.
pub(crate) fn time(font: &SmuflFont, time: TimeSignature, x: f32, items: &mut Vec<Item>) -> f32 {
    let rows = [
        (digit_glyphs(time.numerator), 1.0),
        (digit_glyphs(time.denominator), 3.0),
    ];
    let row_width = |glyphs: &[Glyph]| -> f32 {
        glyphs
            .iter()
            .map(|glyph| font.advance_width(*glyph).unwrap_or(1.8))
            .sum()
    };
    let width = rows
        .iter()
        .map(|(glyphs, _)| row_width(glyphs))
        .fold(0.0_f32, f32::max);
    for (glyphs, y) in &rows {
        let mut cursor = x + (width - row_width(glyphs)) / 2.0;
        for glyph in glyphs {
            items.push(Item::Glyph {
                glyph: *glyph,
                at: Point::new(cursor, *y),
            });
            cursor += font.advance_width(*glyph).unwrap_or(1.8);
        }
    }
    width
}

fn vertical(x: f32, thickness: f32, items: &mut Vec<Item>) {
    items.push(Item::Line {
        from: Point::new(x + thickness / 2.0, 0.0),
        to: Point::new(x + thickness / 2.0, 4.0),
        thickness,
    });
}

fn repeat_dots(font: &SmuflFont, x: f32, items: &mut Vec<Item>) -> f32 {
    for y in [1.5, 2.5] {
        items.push(Item::Glyph {
            glyph: Glyph::RepeatDot,
            at: Point::new(x, y),
        });
    }
    glyph_width(font, Glyph::RepeatDot, 0.4)
}

/// The barline that opens a repeat: thick, thin, dots.
pub(crate) fn repeat_open(font: &SmuflFont, x: f32, items: &mut Vec<Item>) -> f32 {
    let defaults = font.engraving_defaults();
    let thick = defaults.thick_barline_thickness;
    let thin = defaults.thin_barline_thickness;
    let gap = defaults.thin_thick_barline_separation;
    let dot_gap = defaults.repeat_barline_dot_separation;
    vertical(x, thick, items);
    vertical(x + thick + gap, thin, items);
    let dots_x = x + thick + gap + thin + dot_gap;
    dots_x + repeat_dots(font, dots_x, items) - x
}

/// A bar's right barline of `style`; `repeat_close` puts dots before it
/// and makes it thin-thick, `last` turns a plain one into a final one.
pub(crate) fn barline(
    font: &SmuflFont,
    style: BarlineStyle,
    repeat_close: bool,
    last: bool,
    x: f32,
    items: &mut Vec<Item>,
) -> f32 {
    let defaults = font.engraving_defaults();
    let thick = defaults.thick_barline_thickness;
    let thin = defaults.thin_barline_thickness;
    let mut cursor = x;
    let style = match style {
        _ if repeat_close => {
            cursor += repeat_dots(font, cursor, items) + defaults.repeat_barline_dot_separation;
            BarlineStyle::LightHeavy
        }
        BarlineStyle::Regular if last => BarlineStyle::LightHeavy,
        other => other,
    };
    let (lines, separation): (&[f32], f32) = match style {
        BarlineStyle::None => (&[], 0.0),
        BarlineStyle::Heavy => (&[thick], 0.0),
        BarlineStyle::LightLight => (&[thin, thin], defaults.barline_separation),
        BarlineStyle::LightHeavy => (&[thin, thick], defaults.thin_thick_barline_separation),
        BarlineStyle::HeavyLight => (&[thick, thin], defaults.thin_thick_barline_separation),
        BarlineStyle::HeavyHeavy => (&[thick, thick], defaults.thin_thick_barline_separation),
        BarlineStyle::Regular => (&[thin], 0.0),
        // Between the second and fourth lines.
        BarlineStyle::Short => {
            items.push(Item::Line {
                from: Point::new(cursor + thin / 2.0, 1.0),
                to: Point::new(cursor + thin / 2.0, 3.0),
                thickness: thin,
            });
            return cursor + thin - x;
        }
        // The others as the font draws them, on the bottom line.
        BarlineStyle::Dotted | BarlineStyle::Dashed | BarlineStyle::Tick => {
            let glyph = match style {
                BarlineStyle::Dotted => Glyph::BarlineDotted,
                BarlineStyle::Dashed => Glyph::BarlineDashed,
                _ => Glyph::BarlineTick,
            };
            items.push(Item::Glyph {
                glyph,
                at: Point::new(cursor, 4.0),
            });
            return cursor + glyph_width(font, glyph, thin) - x;
        }
    };
    for (position, thickness) in lines.iter().enumerate() {
        if position > 0 {
            cursor += separation;
        }
        vertical(cursor, *thickness, items);
        cursor += thickness;
    }
    cursor - x
}

#[cfg(all(test, feature = "bravura"))]
mod tests {
    use super::*;

    #[test]
    fn staff_positions() {
        assert_eq!(line_y(Clef::Treble, 38), 0.0); // F5, top line
        assert_eq!(line_y(Clef::Treble, 30), 4.0); // E4, bottom line
        assert_eq!(line_y(Clef::Treble, 28), 5.0); // C4, first ledger line
        // A guitar's low E2 sounds an octave below its written E3.
        assert_eq!(line_y(Clef::Treble8vb, 2 * 7 + 2), 7.5);
        assert_eq!(line_y(Clef::Bass, 26), 0.0);
        assert_eq!(line_y(Clef::Alto, 28), 2.0); // middle C on the middle line
        assert_eq!(line_y(Clef::Tenor, 28), 1.0);
    }

    #[test]
    fn key_signature_glyphs() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let mut items = Vec::new();
        assert_eq!(key(&font, Clef::Treble, 0, 0.0, &mut items), 0.0);
        assert!(key(&font, Clef::Treble, -3, 0.0, &mut items) > 0.0);
        assert_eq!(items.len(), 3);
        assert!(matches!(
            items[0],
            Item::Glyph { glyph: Glyph::AccidentalFlat, at } if at.y == 2.0
        ));
        items.clear();
        key(&font, Clef::Bass, 2, 0.0, &mut items);
        assert!(matches!(
            items[1],
            Item::Glyph { glyph: Glyph::AccidentalSharp, at } if at.y == 2.5
        ));
        assert_eq!(key(&font, Clef::Percussion, 2, 0.0, &mut items), 0.0);
        Ok(())
    }

    #[test]
    fn time_signature_centres_rows() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let mut items = Vec::new();
        let signature = TimeSignature {
            numerator: 12,
            denominator: 8,
        };
        let width = time(&font, signature, 0.0, &mut items);
        assert_eq!(items.len(), 3);
        let Item::Glyph { at: eight, .. } = items[2] else {
            panic!("no denominator glyph");
        };
        assert!(
            eight.x > 0.0 && eight.x < width / 2.0,
            "{eight:?} in {width}"
        );
        Ok(())
    }

    #[test]
    fn barline_styles() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let mut items = Vec::new();
        let plain = barline(&font, BarlineStyle::Regular, false, false, 0.0, &mut items);
        assert_eq!(items.len(), 1);
        items.clear();
        let last = barline(&font, BarlineStyle::Regular, false, true, 0.0, &mut items);
        assert_eq!(items.len(), 2);
        assert!(last > plain);
        items.clear();
        barline(&font, BarlineStyle::Dotted, true, false, 0.0, &mut items);
        // Two dots, then thin and thick lines.
        assert_eq!(items.len(), 4);
        items.clear();
        assert_eq!(
            barline(&font, BarlineStyle::None, false, false, 0.0, &mut items),
            0.0
        );
        for style in [
            BarlineStyle::Heavy,
            BarlineStyle::LightLight,
            BarlineStyle::HeavyLight,
            BarlineStyle::HeavyHeavy,
        ] {
            assert!(barline(&font, style, false, false, 0.0, &mut items) > 0.0);
        }
        items.clear();
        let open = repeat_open(&font, 0.0, &mut items);
        assert_eq!(items.len(), 4);
        assert!(open > 1.0);
        let mut clefs = Vec::new();
        for (each, change) in [
            (Clef::Treble, true),
            (Clef::Bass, true),
            (Clef::Alto, true),
            (Clef::Tenor, true),
            (Clef::Tenor, false),
            (Clef::Percussion, false),
            (Clef::Tab, false),
            (Clef::Bass8va, false),
            (Clef::Treble8va, false),
        ] {
            assert!(clef(&font, each, change, 0.0, &mut clefs) > 1.0);
        }
        Ok(())
    }
}
