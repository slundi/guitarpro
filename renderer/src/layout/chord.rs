//! One beat: a rest, or a chord's noteheads with their accidentals, ledger
//! lines, stem, flag and dots.

use guitarpro::model::optimized::note::{NoteValue, Notehead, StemDirection};
use guitarpro::model::optimized::track::Clef;

use super::signs::{glyph_width, line_y};
use crate::prepare::{PlannedBeat, ShownAccidental};
use crate::scene::Item;
use crate::smufl::{Anchor, Glyph, Point, SmuflFont};

/// A laid-out beat: its items around its x, and how far they reach.
pub(crate) struct BeatLayout {
    pub items: Vec<Item>,
    /// Room taken left of the beat's x (accidentals, a head left of a
    /// down stem).
    pub left: f32,
    /// Room taken right of the beat's x (heads, dots, flag).
    pub right: f32,
}

/// How many flags (or beams) a value has.
fn flag_count(value: NoteValue) -> u8 {
    match value {
        NoteValue::Whole | NoteValue::Half | NoteValue::Quarter => 0,
        NoteValue::Eighth => 1,
        NoteValue::Sixteenth => 2,
        NoteValue::ThirtySecond => 3,
        NoteValue::SixtyFourth => 4,
        NoteValue::HundredTwentyEighth | NoteValue::Other(_) => 5,
    }
}

/// Space a beat takes at fixed spacing (phase 1), before its own width.
pub(crate) fn spacing(value: NoteValue, dots: u8) -> f32 {
    let base = match value {
        NoteValue::Whole => 4.5,
        NoteValue::Half => 3.2,
        NoteValue::Quarter => 2.4,
        NoteValue::Eighth => 1.9,
        NoteValue::Sixteenth => 1.6,
        NoteValue::ThirtySecond => 1.4,
        _ => 1.3,
    };
    base * (1.0 + 0.25 * f32::from(dots))
}

fn rest_glyph(value: NoteValue) -> (Glyph, f32) {
    match value {
        NoteValue::Whole => (Glyph::RestWhole, 1.0),
        NoteValue::Half => (Glyph::RestHalf, 2.0),
        NoteValue::Quarter => (Glyph::RestQuarter, 2.0),
        NoteValue::Eighth => (Glyph::Rest8th, 2.0),
        NoteValue::Sixteenth => (Glyph::Rest16th, 2.0),
        NoteValue::ThirtySecond => (Glyph::Rest32nd, 2.0),
        NoteValue::SixtyFourth => (Glyph::Rest64th, 2.0),
        _ => (Glyph::Rest128th, 2.0),
    }
}

/// The notehead for a head kind and value; `None` draws no head.
fn head_glyph(head: Notehead, value: NoteValue) -> Option<Glyph> {
    let (whole, half, black) = match head {
        Notehead::None => return None,
        Notehead::Normal => (
            Glyph::NoteheadWhole,
            Glyph::NoteheadHalf,
            Glyph::NoteheadBlack,
        ),
        Notehead::X => (
            Glyph::NoteheadXWhole,
            Glyph::NoteheadXHalf,
            Glyph::NoteheadXBlack,
        ),
        Notehead::CircleX => (
            Glyph::NoteheadCircleX,
            Glyph::NoteheadCircleX,
            Glyph::NoteheadCircleX,
        ),
        Notehead::Diamond => (
            Glyph::NoteheadDiamondWhole,
            Glyph::NoteheadDiamondHalf,
            Glyph::NoteheadDiamondBlack,
        ),
        Notehead::Square => (
            Glyph::NoteheadSquareWhite,
            Glyph::NoteheadSquareWhite,
            Glyph::NoteheadSquareBlack,
        ),
        Notehead::Slash => (
            Glyph::NoteheadSlashWhiteWhole,
            Glyph::NoteheadSlashWhiteHalf,
            Glyph::NoteheadSlashHorizontalEnds,
        ),
        Notehead::Triangle => (
            Glyph::NoteheadTriangleUpWhole,
            Glyph::NoteheadTriangleUpWhite,
            Glyph::NoteheadTriangleUpBlack,
        ),
        Notehead::ArrowUp => (
            Glyph::NoteheadLargeArrowUpWhole,
            Glyph::NoteheadLargeArrowUpHalf,
            Glyph::NoteheadLargeArrowUpBlack,
        ),
        Notehead::ArrowDown => (
            Glyph::NoteheadLargeArrowDownWhole,
            Glyph::NoteheadLargeArrowDownHalf,
            Glyph::NoteheadLargeArrowDownBlack,
        ),
    };
    Some(match value {
        NoteValue::Whole => whole,
        NoteValue::Half => half,
        _ => black,
    })
}

fn flag_glyph(count: u8, up: bool) -> Option<Glyph> {
    Some(match (count, up) {
        (0, _) => return None,
        (1, true) => Glyph::Flag8thUp,
        (1, false) => Glyph::Flag8thDown,
        (2, true) => Glyph::Flag16thUp,
        (2, false) => Glyph::Flag16thDown,
        (3, true) => Glyph::Flag32ndUp,
        (3, false) => Glyph::Flag32ndDown,
        (4, true) => Glyph::Flag64thUp,
        (4, false) => Glyph::Flag64thDown,
        (_, true) => Glyph::Flag128thUp,
        (_, false) => Glyph::Flag128thDown,
    })
}

fn accidental_glyph(alter: i8) -> Glyph {
    match alter {
        i8::MIN..=-2 => Glyph::AccidentalDoubleFlat,
        -1 => Glyph::AccidentalFlat,
        0 => Glyph::AccidentalNatural,
        1 => Glyph::AccidentalSharp,
        _ => Glyph::AccidentalDoubleSharp,
    }
}

/// Where a glyph's origin goes so that its `anchor` lands on `target`
/// (anchors are y up, the scene y down).
fn origin_for(font: &SmuflFont, glyph: Glyph, anchor: Anchor, target: Point) -> Point {
    let offset = font.anchor(glyph, anchor).unwrap_or_default();
    Point::new(target.x - offset.x, target.y + offset.y)
}

/// Whether the stem goes up: as the model says, else away from the note
/// farthest from the middle line (down on a tie).
pub(crate) fn stem_up(stem: Option<StemDirection>, ys: &[f32]) -> bool {
    match stem {
        Some(StemDirection::Up) => true,
        Some(StemDirection::Down) => false,
        _ => {
            let highest = ys.iter().copied().fold(f32::INFINITY, f32::min);
            let lowest = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            lowest - 2.0 > 2.0 - highest
        }
    }
}

/// Stem length from the outermost note, by flag count.
fn stem_length(flags: u8) -> f32 {
    match flags {
        0..=2 => 3.5,
        3 => 4.25,
        4 => 5.0,
        _ => 5.75,
    }
}

pub(crate) fn rest(font: &SmuflFont, value: NoteValue, dots: u8, x: f32) -> BeatLayout {
    let (glyph, y) = rest_glyph(value);
    let width = glyph_width(font, glyph, 1.0);
    let mut items = vec![Item::Glyph {
        glyph,
        at: Point::new(x, y),
    }];
    let right = width + add_dots(font, dots, x + width + 0.3, &[1.5], &mut items);
    BeatLayout {
        items,
        left: 0.0,
        right,
    }
}

/// Dots right of `x` on each y; returns the room they take (with the gap).
fn add_dots(font: &SmuflFont, dots: u8, x: f32, ys: &[f32], items: &mut Vec<Item>) -> f32 {
    if dots == 0 {
        return 0.0;
    }
    let step = glyph_width(font, Glyph::AugmentationDot, 0.4) + 0.25;
    for dot in 0..dots {
        for y in ys {
            items.push(Item::Glyph {
                glyph: Glyph::AugmentationDot,
                at: Point::new(x + f32::from(dot) * step, *y),
            });
        }
    }
    0.3 + f32::from(dots) * step
}

struct Head {
    glyph: Option<Glyph>,
    y: f32,
    x: f32,
    accidental: Option<ShownAccidental>,
}

pub(crate) fn chord(font: &SmuflFont, beat: &PlannedBeat, clef: Clef, x: f32) -> BeatLayout {
    let defaults = font.engraving_defaults();
    let mut heads: Vec<Head> = beat
        .notes
        .iter()
        .map(|note| Head {
            glyph: head_glyph(note.head, beat.value),
            y: line_y(clef, note.line),
            x,
            accidental: note.accidental,
        })
        .collect();
    let ys: Vec<f32> = heads.iter().map(|head| head.y).collect();
    let up = stem_up(beat.stem, &ys);
    let main_head = head_glyph(Notehead::Normal, beat.value).unwrap_or(Glyph::NoteheadBlack);
    let head_width = glyph_width(font, main_head, 1.18);
    let stem_thickness = defaults.stem_thickness;
    let has_stem = beat.value != NoteValue::Whole && beat.stem != Some(StemDirection::None);

    // Seconds: the second head of a step goes to the other side of the stem.
    let shift = head_width - stem_thickness;
    if up {
        // From the lowest (heads are lowest first).
        let mut previous: Option<(f32, bool)> = None;
        for head in heads.iter_mut() {
            let moved =
                previous.is_some_and(|(y, moved)| !moved && (y - head.y - 0.5).abs() < 0.01);
            if moved {
                head.x += shift;
            }
            previous = Some((head.y, moved));
        }
    } else {
        let mut previous: Option<(f32, bool)> = None;
        for head in heads.iter_mut().rev() {
            let moved =
                previous.is_some_and(|(y, moved)| !moved && (head.y - y - 0.5).abs() < 0.01);
            if moved {
                head.x -= shift;
            }
            previous = Some((head.y, moved));
        }
    }

    let mut items = Vec::new();
    let leftmost = heads.iter().map(|head| head.x).fold(x, f32::min);
    let rightmost = heads
        .iter()
        .map(|head| {
            head.x
                + head
                    .glyph
                    .map_or(head_width, |glyph| glyph_width(font, glyph, head_width))
        })
        .fold(x + head_width, f32::max);

    ledger_lines(font, &ys, leftmost, rightmost, &mut items);

    for head in &heads {
        if let Some(glyph) = head.glyph {
            items.push(Item::Glyph {
                glyph,
                at: Point::new(head.x, head.y),
            });
        }
    }

    let accidentals_left = accidentals(font, &heads, leftmost, &mut items);

    let mut right = rightmost - x;
    let flags = flag_count(beat.value);
    if has_stem && !heads.is_empty() {
        right = right.max(stem(font, &heads, up, flags, x, &mut items) - x);
    }

    // One dot per head, in the space (a head on a line has its dot above).
    let mut dot_ys: Vec<f32> = ys
        .iter()
        .map(|y| if y.fract().abs() < 0.01 { y - 0.5 } else { *y })
        .collect();
    dot_ys.sort_by(f32::total_cmp);
    dot_ys.dedup();
    let dots = add_dots(font, beat.dots, rightmost + 0.3, &dot_ys, &mut items);

    BeatLayout {
        items,
        left: (x - leftmost) + accidentals_left,
        right: right.max(rightmost - x + dots),
    }
}

/// Ledger lines above and below the staff, spanning the heads.
fn ledger_lines(font: &SmuflFont, ys: &[f32], left: f32, right: f32, items: &mut Vec<Item>) {
    let defaults = font.engraving_defaults();
    let extension = defaults.leger_line_extension;
    let highest = ys.iter().copied().fold(0.0_f32, f32::min);
    let lowest = ys.iter().copied().fold(4.0_f32, f32::max);
    let mut lines = Vec::new();
    let mut y = -1.0;
    while y >= highest - 0.01 {
        lines.push(y);
        y -= 1.0;
    }
    let mut y = 5.0;
    while y <= lowest + 0.01 {
        lines.push(y);
        y += 1.0;
    }
    for y in lines {
        items.push(Item::Line {
            from: Point::new(left - extension, y),
            to: Point::new(right + extension, y),
            thickness: defaults.leger_line_thickness,
        });
    }
}

/// Accidentals left of the heads, from the top, each in the first column
/// where it clears those already placed. Returns the room they take.
/// A column of accidentals left of the heads: its right edge, its width
/// and the vertical spans (top, bottom) used in it.
struct Column {
    right: f32,
    width: f32,
    used: Vec<(f32, f32)>,
}

fn accidentals(font: &SmuflFont, heads: &[Head], leftmost: f32, items: &mut Vec<Item>) -> f32 {
    const GAP: f32 = 0.2;
    let mut columns: Vec<Column> = Vec::new();
    let mut room = 0.0_f32;
    for head in heads.iter().rev() {
        let Some(shown) = head.accidental else {
            continue;
        };
        let mut glyphs = vec![accidental_glyph(shown.alter)];
        if shown.parentheses {
            glyphs.insert(0, Glyph::AccidentalParensLeft);
            glyphs.push(Glyph::AccidentalParensRight);
        } else if shown.brackets {
            glyphs.insert(0, Glyph::AccidentalBracketLeft);
            glyphs.push(Glyph::AccidentalBracketRight);
        }
        let width: f32 = glyphs
            .iter()
            .map(|glyph| glyph_width(font, *glyph, 1.0))
            .sum();
        let main = font.bbox(accidental_glyph(shown.alter));
        let span = (
            head.y - main.map_or(1.4, |bbox| bbox.north_east.y),
            head.y - main.map_or(-1.4, |bbox| bbox.south_west.y),
        );
        let fits = |used: &[(f32, f32)]| {
            used.iter()
                .all(|(top, bottom)| span.1 <= *top + 0.1 || span.0 >= *bottom - 0.1)
        };
        let column = match columns
            .iter()
            .position(|column| fits(&column.used) && width <= column.width + 0.01)
        {
            Some(found) => found,
            None => {
                let right = columns
                    .last()
                    .map_or(leftmost - GAP, |last| last.right - last.width - 0.1);
                columns.push(Column {
                    right,
                    width,
                    used: Vec::new(),
                });
                columns.len() - 1
            }
        };
        let placed = &mut columns[column];
        placed.used.push(span);
        let mut cursor = placed.right - width;
        room = room.max(leftmost - cursor);
        for glyph in glyphs {
            items.push(Item::Glyph {
                glyph,
                at: Point::new(cursor, head.y),
            });
            cursor += glyph_width(font, glyph, 1.0);
        }
    }
    room
}

/// The stem (and flag) of a chord; returns the rightmost x it reaches.
fn stem(
    font: &SmuflFont,
    heads: &[Head],
    up: bool,
    flags: u8,
    x: f32,
    items: &mut Vec<Item>,
) -> f32 {
    let defaults = font.engraving_defaults();
    let thickness = defaults.stem_thickness;
    let head_glyph = heads
        .iter()
        .find_map(|head| head.glyph)
        .unwrap_or(Glyph::NoteheadBlack);
    let highest = heads
        .iter()
        .map(|head| head.y)
        .fold(f32::INFINITY, f32::min);
    let lowest = heads
        .iter()
        .map(|head| head.y)
        .fold(f32::NEG_INFINITY, f32::max);
    let length = stem_length(flags);
    let (anchor, start_y, end_y) = if up {
        let anchor = font
            .anchor(head_glyph, Anchor::StemUpSE)
            .unwrap_or(Point::new(1.18, 0.168));
        (anchor, lowest - anchor.y, (highest - length).min(2.0))
    } else {
        let anchor = font
            .anchor(head_glyph, Anchor::StemDownNW)
            .unwrap_or(Point::new(0.0, -0.168));
        (anchor, highest - anchor.y, (lowest + length).max(2.0))
    };
    // The stem's left edge: an up stem ends at the head's right side, a
    // down stem starts at its left side.
    let left = if up {
        x + anchor.x - thickness
    } else {
        x + anchor.x
    };
    items.push(Item::Line {
        from: Point::new(left + thickness / 2.0, start_y),
        to: Point::new(left + thickness / 2.0, end_y),
        thickness,
    });
    let mut reach = left + thickness;
    if let Some(flag) = flag_glyph(flags, up) {
        let (flag_anchor, target) = if up {
            (Anchor::StemUpNW, Point::new(left, end_y))
        } else {
            (Anchor::StemDownSW, Point::new(left, end_y))
        };
        let at = origin_for(font, flag, flag_anchor, target);
        reach = reach.max(at.x + glyph_width(font, flag, 1.0));
        items.push(Item::Glyph { glyph: flag, at });
    }
    reach
}

#[cfg(all(test, feature = "bravura"))]
mod tests {
    use super::*;
    use crate::prepare::PlannedNote;

    fn note(line: i32, alter: Option<i8>) -> PlannedNote {
        PlannedNote {
            line,
            accidental: alter.map(|alter| ShownAccidental {
                alter,
                parentheses: false,
                brackets: false,
            }),
            head: Notehead::Normal,
        }
    }

    fn beat(value: NoteValue, notes: Vec<PlannedNote>) -> PlannedBeat {
        PlannedBeat {
            value,
            dots: 0,
            notes,
            stem: None,
        }
    }

    fn glyphs(layout: &BeatLayout) -> Vec<Glyph> {
        layout
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Glyph { glyph, .. } => Some(*glyph),
                Item::Line { .. } => None,
            })
            .collect()
    }

    fn lines(layout: &BeatLayout) -> usize {
        layout
            .items
            .iter()
            .filter(|item| matches!(item, Item::Line { .. }))
            .count()
    }

    #[test]
    fn stem_directions() {
        // Below the middle line: up; on or above it: down.
        assert!(stem_up(None, &[3.0]));
        assert!(!stem_up(None, &[2.0]));
        assert!(!stem_up(None, &[0.5]));
        // The farthest note decides.
        assert!(!stem_up(None, &[3.0, -1.0]));
        assert!(stem_up(Some(StemDirection::Up), &[0.0]));
        assert!(!stem_up(Some(StemDirection::Down), &[4.0]));
    }

    #[test]
    fn eighth_note_with_sharp_below_the_staff() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        // C4 in treble: one ledger line, stem up, a flag, a sharp.
        let layout = chord(
            &font,
            &beat(NoteValue::Eighth, vec![note(28, Some(1))]),
            Clef::Treble,
            10.0,
        );
        assert_eq!(
            glyphs(&layout),
            vec![
                Glyph::NoteheadBlack,
                Glyph::AccidentalSharp,
                Glyph::Flag8thUp
            ]
        );
        assert_eq!(lines(&layout), 2); // ledger line + stem
        assert!(layout.left > 1.0, "{}", layout.left);
        assert!(layout.right > 1.18, "{}", layout.right);
        Ok(())
    }

    #[test]
    fn whole_note_has_no_stem() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let layout = chord(
            &font,
            &beat(NoteValue::Whole, vec![note(34, None)]),
            Clef::Treble,
            0.0,
        );
        assert_eq!(glyphs(&layout), vec![Glyph::NoteheadWhole]);
        assert_eq!(lines(&layout), 0);
        Ok(())
    }

    #[test]
    fn second_puts_a_head_across_the_stem() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        // E4 + F4, stem up: F4 moves right.
        let layout = chord(
            &font,
            &beat(NoteValue::Quarter, vec![note(30, None), note(31, None)]),
            Clef::Treble,
            0.0,
        );
        let xs: Vec<f32> = layout
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Glyph {
                    glyph: Glyph::NoteheadBlack,
                    at,
                } => Some(at.x),
                _ => None,
            })
            .collect();
        assert_eq!(xs.len(), 2);
        assert!(xs[1] > xs[0]);
        // A5 + B5, stem down: A5 moves left.
        let layout = chord(
            &font,
            &beat(NoteValue::Quarter, vec![note(40, None), note(41, None)]),
            Clef::Treble,
            0.0,
        );
        assert!(layout.left > 0.5, "{}", layout.left);
        Ok(())
    }

    #[test]
    fn accidentals_stack_in_columns() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        // C5, E5, G5 all sharp: too close for one column.
        let notes = vec![note(35, Some(1)), note(37, Some(1)), note(39, Some(-1))];
        let layout = chord(&font, &beat(NoteValue::Half, notes), Clef::Treble, 0.0);
        let xs: Vec<f32> = layout
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Glyph {
                    glyph: Glyph::AccidentalSharp | Glyph::AccidentalFlat,
                    at,
                } => Some(at.x),
                _ => None,
            })
            .collect();
        assert_eq!(xs.len(), 3);
        assert!(xs.iter().any(|x| (x - xs[0]).abs() > 0.5), "{xs:?}");
        Ok(())
    }

    #[test]
    fn parenthesized_and_bracketed_accidentals() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let mut parenthesized = note(30, Some(0));
        parenthesized.accidental = Some(ShownAccidental {
            alter: 0,
            parentheses: true,
            brackets: false,
        });
        let mut bracketed = note(34, Some(-2));
        bracketed.accidental = Some(ShownAccidental {
            alter: -2,
            parentheses: false,
            brackets: true,
        });
        let layout = chord(
            &font,
            &beat(NoteValue::Quarter, vec![parenthesized, bracketed]),
            Clef::Treble,
            0.0,
        );
        let found = glyphs(&layout);
        for glyph in [
            Glyph::AccidentalParensLeft,
            Glyph::AccidentalNatural,
            Glyph::AccidentalBracketLeft,
            Glyph::AccidentalDoubleFlat,
        ] {
            assert!(found.contains(&glyph), "{glyph} missing in {found:?}");
        }
        Ok(())
    }

    #[test]
    fn dotted_rests_and_short_values() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let layout = rest(&font, NoteValue::Quarter, 1, 0.0);
        assert_eq!(
            glyphs(&layout),
            vec![Glyph::RestQuarter, Glyph::AugmentationDot]
        );
        for value in [
            NoteValue::Whole,
            NoteValue::Half,
            NoteValue::Eighth,
            NoteValue::Sixteenth,
            NoteValue::ThirtySecond,
            NoteValue::SixtyFourth,
            NoteValue::HundredTwentyEighth,
        ] {
            assert!(rest(&font, value, 0, 0.0).right > 0.0);
            let mut dotted = beat(value, vec![note(33, None)]);
            dotted.dots = 2;
            let layout = chord(&font, &dotted, Clef::Treble, 0.0);
            assert_eq!(
                glyphs(&layout)
                    .iter()
                    .filter(|glyph| **glyph == Glyph::AugmentationDot)
                    .count(),
                2
            );
            assert!(spacing(value, 2) > spacing(value, 0));
        }
        Ok(())
    }

    #[test]
    fn noteheads_by_kind() {
        for head in [
            Notehead::Normal,
            Notehead::X,
            Notehead::CircleX,
            Notehead::Diamond,
            Notehead::Square,
            Notehead::Slash,
            Notehead::Triangle,
            Notehead::ArrowUp,
            Notehead::ArrowDown,
        ] {
            for value in [NoteValue::Whole, NoteValue::Half, NoteValue::Quarter] {
                assert!(head_glyph(head, value).is_some());
            }
        }
        assert_eq!(head_glyph(Notehead::None, NoteValue::Quarter), None);
        for alter in -2..=2 {
            let _ = accidental_glyph(alter);
        }
        for count in 0..=5 {
            assert_eq!(flag_glyph(count, true).is_some(), count > 0);
            assert_eq!(flag_glyph(count, false).is_some(), count > 0);
        }
    }
}
