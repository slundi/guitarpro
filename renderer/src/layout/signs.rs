//! Clefs, key and time signatures, barlines: the signs around the notes.
//! Each function draws at `x` and returns the width it took.

use guitarpro::model::optimized::metadata::TimeSignature;
use guitarpro::model::optimized::timeline::BarlineStyle;
use guitarpro::model::optimized::track::Clef;

use crate::scene::{Item, StaffKind, StaffPlace};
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

/// A time signature: the numerator over the denominator, each centred, on
/// a five-line staff.
pub(crate) fn time(font: &SmuflFont, time: TimeSignature, x: f32, items: &mut Vec<Item>) -> f32 {
    time_at(font, time, x, 2.0, items)
}

/// A time signature centred on `middle` (y).
pub(crate) fn time_at(
    font: &SmuflFont,
    time: TimeSignature,
    x: f32,
    middle: f32,
    items: &mut Vec<Item>,
) -> f32 {
    let rows = [
        (digit_glyphs(time.numerator), middle - 1.0),
        (digit_glyphs(time.denominator), middle + 1.0),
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

/// The standard staff alone, for drawing a sign before the staves are
/// placed.
pub(crate) const SCORE_STAFF: StaffPlace = StaffPlace {
    track: 0,
    kind: StaffKind::Score,
    top: 0.0,
    lines: 5,
    spacing: 1.0,
};

/// The top and bottom y the staves cover together.
fn span(staves: &[StaffPlace]) -> (f32, f32) {
    match (staves.first(), staves.last()) {
        (Some(first), Some(last)) => (first.top, last.bottom()),
        _ => (SCORE_STAFF.top, SCORE_STAFF.bottom()),
    }
}

fn vertical(x: f32, thickness: f32, (top, bottom): (f32, f32), items: &mut Vec<Item>) {
    items.push(Item::Line {
        from: Point::new(x + thickness / 2.0, top),
        to: Point::new(x + thickness / 2.0, bottom),
        thickness,
    });
}

/// Where a staff's repeat dots go: the two spaces around its middle (the
/// spaces beside the middle one when there is one).
pub(crate) fn dot_ys(staff: &StaffPlace) -> [f32; 2] {
    let spaces = i32::from(staff.lines.saturating_sub(1)).max(2);
    let half = spaces / 2;
    let [first, second] = if spaces % 2 == 1 {
        [half - 1, half + 1]
    } else {
        [half - 1, half]
    };
    let y = |space: i32| staff.top + (space as f32 + 0.5) * staff.spacing;
    [y(first), y(second)]
}

fn repeat_dots(font: &SmuflFont, x: f32, staves: &[StaffPlace], items: &mut Vec<Item>) -> f32 {
    let staves = if staves.is_empty() {
        std::slice::from_ref(&SCORE_STAFF)
    } else {
        staves
    };
    for staff in staves {
        for y in dot_ys(staff) {
            items.push(Item::Glyph {
                glyph: Glyph::RepeatDot,
                at: Point::new(x, y),
            });
        }
    }
    glyph_width(font, Glyph::RepeatDot, 0.4)
}

/// The barline that opens a repeat across `staves`: thick, thin, dots.
pub(crate) fn repeat_open(
    font: &SmuflFont,
    x: f32,
    staves: &[StaffPlace],
    items: &mut Vec<Item>,
) -> f32 {
    let defaults = font.engraving_defaults();
    let thick = defaults.thick_barline_thickness;
    let thin = defaults.thin_barline_thickness;
    let gap = defaults.thin_thick_barline_separation;
    let dot_gap = defaults.repeat_barline_dot_separation;
    vertical(x, thick, span(staves), items);
    vertical(x + thick + gap, thin, span(staves), items);
    let dots_x = x + thick + gap + thin + dot_gap;
    dots_x + repeat_dots(font, dots_x, staves, items) - x
}

/// A bar's right barline across `staves`, of `style`; `repeat_close` puts
/// dots before it and makes it thin-thick, `last` turns a plain one into a
/// final one. Short, dotted and dashed lines are drawn on each staff, a
/// tick on the top one.
pub(crate) fn barline(
    font: &SmuflFont,
    style: BarlineStyle,
    repeat_close: bool,
    last: bool,
    x: f32,
    staves: &[StaffPlace],
    items: &mut Vec<Item>,
) -> f32 {
    let defaults = font.engraving_defaults();
    let thick = defaults.thick_barline_thickness;
    let thin = defaults.thin_barline_thickness;
    let staves = if staves.is_empty() {
        std::slice::from_ref(&SCORE_STAFF)
    } else {
        staves
    };
    let mut cursor = x;
    let style = match style {
        _ if repeat_close => {
            cursor +=
                repeat_dots(font, cursor, staves, items) + defaults.repeat_barline_dot_separation;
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
        // Between the second and the second-to-last lines.
        BarlineStyle::Short => {
            for staff in staves {
                items.push(Item::Line {
                    from: Point::new(cursor + thin / 2.0, staff.top + staff.spacing),
                    to: Point::new(cursor + thin / 2.0, staff.bottom() - staff.spacing),
                    thickness: thin,
                });
            }
            return cursor + thin - x;
        }
        BarlineStyle::Dotted | BarlineStyle::Dashed | BarlineStyle::Tick => {
            let glyph = match style {
                BarlineStyle::Dotted => Glyph::BarlineDotted,
                BarlineStyle::Dashed => Glyph::BarlineDashed,
                _ => Glyph::BarlineTick,
            };
            let staves = if style == BarlineStyle::Tick {
                &staves[..1]
            } else {
                staves
            };
            for staff in staves {
                broken_barline(glyph, cursor, thin, staff, items);
            }
            return cursor + glyph_width(font, glyph, thin) - x;
        }
    };
    for (position, thickness) in lines.iter().enumerate() {
        if position > 0 {
            cursor += separation;
        }
        vertical(cursor, *thickness, span(staves), items);
        cursor += thickness;
    }
    cursor - x
}

/// A dotted, dashed or tick barline on one staff: the font's glyph (on the
/// bottom line) on a five-line staff, else a dot in each space, a dash in
/// each space, or a short line through the top line.
fn broken_barline(glyph: Glyph, x: f32, thin: f32, staff: &StaffPlace, items: &mut Vec<Item>) {
    if staff.kind == StaffKind::Score {
        items.push(Item::Glyph {
            glyph,
            at: Point::new(x, staff.bottom()),
        });
        return;
    }
    let spaces = staff.lines.saturating_sub(1);
    let line_x = x + thin / 2.0;
    match glyph {
        Glyph::BarlineDotted => {
            for space in 0..spaces {
                items.push(Item::Glyph {
                    glyph: Glyph::RepeatDot,
                    at: Point::new(x, staff.top + (f32::from(space) + 0.5) * staff.spacing),
                });
            }
        }
        Glyph::BarlineDashed => {
            for space in 0..spaces {
                let top = staff.top + f32::from(space) * staff.spacing;
                items.push(Item::Line {
                    from: Point::new(line_x, top + staff.spacing * 0.25),
                    to: Point::new(line_x, top + staff.spacing * 0.75),
                    thickness: thin,
                });
            }
        }
        _ => items.push(Item::Line {
            from: Point::new(line_x, staff.top - 0.5),
            to: Point::new(line_x, staff.top + 0.5),
            thickness: thin,
        }),
    }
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
        let plain = barline(
            &font,
            BarlineStyle::Regular,
            false,
            false,
            0.0,
            &[],
            &mut items,
        );
        assert_eq!(items.len(), 1);
        items.clear();
        let last = barline(
            &font,
            BarlineStyle::Regular,
            false,
            true,
            0.0,
            &[],
            &mut items,
        );
        assert_eq!(items.len(), 2);
        assert!(last > plain);
        items.clear();
        barline(
            &font,
            BarlineStyle::Dotted,
            true,
            false,
            0.0,
            &[],
            &mut items,
        );
        // Two dots, then thin and thick lines.
        assert_eq!(items.len(), 4);
        items.clear();
        assert_eq!(
            barline(
                &font,
                BarlineStyle::None,
                false,
                false,
                0.0,
                &[],
                &mut items
            ),
            0.0
        );
        for style in [
            BarlineStyle::Heavy,
            BarlineStyle::LightLight,
            BarlineStyle::HeavyLight,
            BarlineStyle::HeavyHeavy,
        ] {
            assert!(barline(&font, style, false, false, 0.0, &[], &mut items) > 0.0);
        }
        items.clear();
        let open = repeat_open(&font, 0.0, &[], &mut items);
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

    #[test]
    fn barlines_across_a_score_and_a_tab() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let tab = StaffPlace {
            track: 0,
            kind: StaffKind::Tab,
            top: 8.0,
            lines: 6,
            spacing: 1.5,
        };
        let staves = [SCORE_STAFF, tab];
        // Repeat dots in the spaces beside the middle: 1.5 and 2.5 on the
        // score, the second and fourth spaces on the tab.
        assert_eq!(dot_ys(&SCORE_STAFF), [1.5, 2.5]);
        assert_eq!(dot_ys(&tab), [10.25, 13.25]);
        let mut items = Vec::new();
        barline(
            &font,
            BarlineStyle::Regular,
            false,
            false,
            0.0,
            &staves,
            &mut items,
        );
        assert!(matches!(items[0], Item::Line { from, to, .. } if from.y == 0.0 && to.y == 15.5));
        items.clear();
        repeat_open(&font, 0.0, &staves, &mut items);
        let dots = items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Item::Glyph {
                        glyph: Glyph::RepeatDot,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(dots, 4);
        // Short: one line per staff.
        items.clear();
        barline(
            &font,
            BarlineStyle::Short,
            false,
            false,
            0.0,
            &staves,
            &mut items,
        );
        assert_eq!(items.len(), 2);
        // Dotted: the glyph on the score, a dot per space on the tab.
        items.clear();
        barline(
            &font,
            BarlineStyle::Dotted,
            false,
            false,
            0.0,
            &staves,
            &mut items,
        );
        assert_eq!(items.len(), 1 + 5);
        // Dashed: a dash per space on the tab.
        items.clear();
        barline(
            &font,
            BarlineStyle::Dashed,
            false,
            false,
            0.0,
            &[tab],
            &mut items,
        );
        assert_eq!(items.len(), 5);
        // Tick: on the top staff only.
        items.clear();
        barline(
            &font,
            BarlineStyle::Tick,
            false,
            false,
            0.0,
            &[tab, SCORE_STAFF],
            &mut items,
        );
        assert!(matches!(items[..], [Item::Line { from, .. }] if from.y == 7.5));
        // A four-line tab: the top and bottom spaces.
        let four = StaffPlace {
            lines: 4,
            top: 0.0,
            ..tab
        };
        assert_eq!(dot_ys(&four), [0.75, 3.75]);
        Ok(())
    }
}
