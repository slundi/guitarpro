//! One beat: a rest, or a chord's noteheads with their accidentals, ledger
//! lines and dots, and where its stem goes. Unbeamed stems (and flags) are
//! drawn by [`draw_stem`]; beamed ones by the beams.

use guitarpro::model::optimized::note::{NoteValue, Notehead, StemDirection};
use guitarpro::model::optimized::track::Clef;

use super::signs::{glyph_width, line_y};
use crate::prepare::{PlannedNote, ShownAccidental, flag_count};
use crate::scene::{Item, Rgb, TEXT_CAP_HEIGHT, TextAnchor, TextStyle, glyph_item, text_width};
use crate::smufl::{Anchor, Glyph, Point, SmuflFont};

/// The size of grace notes.
pub(crate) const GRACE_SCALE: f32 = 0.6;

/// What a chord is drawn from.
pub(crate) struct ChordInput<'a> {
    /// From the lowest.
    pub notes: &'a [PlannedNote],
    pub value: NoteValue,
    pub dots: u8,
    pub up: bool,
    pub has_stem: bool,
    pub clef: Clef,
    pub scale: f32,
}

/// Where a notehead is.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct HeadPlace {
    pub left: f32,
    pub right: f32,
    pub y: f32,
}

/// Where a chord's stem goes.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct StemPlace {
    /// Its centre line.
    pub x: f32,
    pub up: bool,
    /// Its start, at the head farthest from its tip.
    pub start: f32,
    /// The head nearest its tip.
    pub far: f32,
    /// Its tip without a beam.
    pub tip: f32,
    pub flags: u8,
    pub thickness: f32,
    pub scale: f32,
}

/// A laid-out beat: its items around x = 0, and how far they reach.
pub(crate) struct ChordLayout {
    pub items: Vec<Item>,
    /// Room taken left of x = 0 (accidentals, a head left of a down stem).
    pub left: f32,
    /// Room taken right of x = 0 (heads, dots, the stem).
    pub right: f32,
    /// One per note, in the notes' order.
    pub heads: Vec<HeadPlace>,
    pub stem: Option<StemPlace>,
}

impl ChordLayout {
    pub(crate) fn shift_x(&mut self, dx: f32) {
        for item in &mut self.items {
            item.shift_x(dx);
        }
        for head in &mut self.heads {
            head.left += dx;
            head.right += dx;
        }
        if let Some(stem) = &mut self.stem {
            stem.x += dx;
        }
    }
}

/// Space a beat of `ticks` takes (fixed spacing by duration), at `quarter`
/// ticks per quarter: 2.4 staff spaces a quarter, 3.2 a half, 4.5 a whole,
/// 1.9 an eighth, 1.6 a 16th…, in between for dots and tuplets.
pub(crate) fn spacing(ticks: u32, quarter: u32) -> f32 {
    // (log2 of the length in quarters, space)
    const POINTS: [(f32, f32); 7] = [
        (-4.0, 1.3),
        (-3.0, 1.4),
        (-2.0, 1.6),
        (-1.0, 1.9),
        (0.0, 2.4),
        (1.0, 3.2),
        (2.0, 4.5),
    ];
    if ticks == 0 || quarter == 0 {
        return POINTS[0].1;
    }
    let position = (ticks as f32 / quarter as f32).log2();
    if position <= POINTS[0].0 {
        return POINTS[0].1;
    }
    for pair in POINTS.windows(2) {
        let ((from, low), (to, high)) = (pair[0], pair[1]);
        if position <= to {
            return low + (high - low) * (position - from) / (to - from);
        }
    }
    // Longer than a whole: 1.3 more per doubling.
    4.5 + 1.3 * (position - 2.0)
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

/// How far a voice's rests move off the middle: up (−) for the first
/// voice, down (+) for the second, none alone.
pub(crate) fn rest_shift(value: NoteValue, voice_up: Option<bool>) -> f32 {
    let distance = match value {
        NoteValue::Whole | NoteValue::Half => 1.0,
        _ => 1.5,
    };
    match voice_up {
        Some(true) => -distance,
        Some(false) => distance,
        None => 0.0,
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

pub(crate) fn accidental_glyph(alter: i8) -> Glyph {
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
fn origin_for(font: &SmuflFont, glyph: Glyph, anchor: Anchor, target: Point, scale: f32) -> Point {
    let offset = font.anchor(glyph, anchor).unwrap_or_default();
    Point::new(target.x - offset.x * scale, target.y + offset.y * scale)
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
pub(crate) fn stem_length(flags: u8) -> f32 {
    match flags {
        0..=2 => 3.5,
        3 => 4.25,
        4 => 5.0,
        _ => 5.75,
    }
}

/// A rest of `value`, moved down by `shift`.
pub(crate) fn rest(font: &SmuflFont, value: NoteValue, dots: u8, shift: f32) -> ChordLayout {
    let (glyph, y) = rest_glyph(value);
    let width = glyph_width(font, glyph, 1.0);
    let mut items = vec![Item::Glyph {
        glyph,
        at: Point::new(0.0, y + shift),
    }];
    let right = width + add_dots(font, dots, width + 0.3, &[1.5 + shift], 1.0, &mut items);
    ChordLayout {
        items,
        left: 0.0,
        right,
        heads: Vec::new(),
        stem: None,
    }
}

/// Dots right of `x` on each y; returns the room they take (with the gap).
fn add_dots(
    font: &SmuflFont,
    dots: u8,
    x: f32,
    ys: &[f32],
    scale: f32,
    items: &mut Vec<Item>,
) -> f32 {
    if dots == 0 {
        return 0.0;
    }
    let step = (glyph_width(font, Glyph::AugmentationDot, 0.4) + 0.25) * scale;
    for dot in 0..dots {
        for y in ys {
            items.push(glyph_item(
                Glyph::AugmentationDot,
                Point::new(x + f32::from(dot) * step, *y),
                scale,
            ));
        }
    }
    0.3 * scale + f32::from(dots) * step
}

struct Head {
    glyph: Option<Glyph>,
    y: f32,
    x: f32,
    accidental: Option<ShownAccidental>,
    ghost: bool,
    color: Option<Rgb>,
    finger: Option<u8>,
}

/// A chord's heads, accidentals, ledger lines and dots around x = 0, and
/// where its stem goes (not drawn).
pub(crate) fn chord(font: &SmuflFont, input: &ChordInput) -> ChordLayout {
    let scale = input.scale;
    let defaults = font.engraving_defaults();
    let mut heads: Vec<Head> = input
        .notes
        .iter()
        .map(|note| Head {
            glyph: head_glyph(note.head, input.value),
            y: line_y(input.clef, note.line),
            x: 0.0,
            accidental: note.accidental,
            ghost: note.marks.ghost,
            color: note.marks.color,
            finger: note.marks.finger,
        })
        .collect();
    let ys: Vec<f32> = heads.iter().map(|head| head.y).collect();
    let up = input.up;
    let main_head = head_glyph(Notehead::Normal, input.value).unwrap_or(Glyph::NoteheadBlack);
    let head_width = glyph_width(font, main_head, 1.18) * scale;
    let stem_thickness = defaults.stem_thickness * scale.max(0.75);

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

    let width_of = |head: &Head| {
        head.glyph
            .map_or(head_width, |glyph| glyph_width(font, glyph, 1.18) * scale)
    };
    let mut items = Vec::new();
    let leftmost = heads.iter().map(|head| head.x).fold(0.0, f32::min);
    let rightmost = heads
        .iter()
        .map(|head| head.x + width_of(head))
        .fold(head_width, f32::max);

    ledger_lines(font, &ys, leftmost, rightmost, scale, &mut items);

    for head in &heads {
        if let Some(glyph) = head.glyph {
            let item = glyph_item(glyph, Point::new(head.x, head.y), scale);
            items.push(item.colored(head.color));
        }
    }

    // Ghost notes in parentheses, inside the accidentals.
    let (mut leftmost, mut rightmost) = (leftmost, rightmost);
    if heads.iter().any(|head| head.ghost) {
        let width = glyph_width(font, Glyph::NoteheadParenthesisLeft, 0.4) * scale + 0.1;
        for head in heads.iter().filter(|head| head.ghost) {
            for (glyph, x) in [
                (Glyph::NoteheadParenthesisLeft, head.x - width),
                (
                    Glyph::NoteheadParenthesisRight,
                    head.x + width_of(head) + 0.1,
                ),
            ] {
                items.push(glyph_item(glyph, Point::new(x, head.y), scale));
            }
        }
        leftmost -= width;
        rightmost += width;
    }

    let accidentals_left = accidentals(font, &heads, leftmost, scale, &mut items);
    let fingers_left = finger_numbers(&heads, leftmost - accidentals_left, scale, &mut items);

    let flags = flag_count(input.value);
    let stem = (input.has_stem && !heads.is_empty())
        .then(|| stem_place(font, &heads, up, flags, stem_thickness, scale));
    let mut right = rightmost;
    if let Some(stem) = &stem {
        right = right.max(stem.x + stem.thickness / 2.0);
    }

    // One dot per head, in the space (a head on a line has its dot above).
    let mut dot_ys: Vec<f32> = ys
        .iter()
        .map(|y| if y.fract().abs() < 0.01 { y - 0.5 } else { *y })
        .collect();
    dot_ys.sort_by(f32::total_cmp);
    dot_ys.dedup();
    let dots = add_dots(
        font,
        input.dots,
        rightmost + 0.3 * scale,
        &dot_ys,
        scale,
        &mut items,
    );

    ChordLayout {
        items,
        left: -leftmost + accidentals_left + fingers_left,
        right: right.max(rightmost + dots),
        heads: heads
            .iter()
            .map(|head| HeadPlace {
                left: head.x,
                right: head.x + width_of(head),
                y: head.y,
            })
            .collect(),
        stem,
    }
}

/// Each colored head's finger number left of `edge`, in its color; numbers
/// too close in height go further left. Returns the room they take.
fn finger_numbers(heads: &[Head], edge: f32, scale: f32, items: &mut Vec<Item>) -> f32 {
    let size = FINGER_NUMBER_SIZE * scale;
    let step = text_width("0", size, TextStyle::Digits) + FINGER_NUMBER_GAP * scale;
    // The y of the last number in each column, from the heads outwards.
    let mut columns: Vec<f32> = Vec::new();
    for head in heads {
        let Some(finger) = head.finger else {
            continue;
        };
        let apart = |y: &f32| (*y - head.y).abs() >= size * TEXT_CAP_HEIGHT;
        let column = columns.iter().position(apart).unwrap_or(columns.len());
        match columns.get_mut(column) {
            Some(last) => *last = head.y,
            None => columns.push(head.y),
        }
        let item = Item::Text {
            text: finger.to_string(),
            at: Point::new(
                edge - column as f32 * step - FINGER_NUMBER_GAP * scale,
                head.y + TEXT_CAP_HEIGHT * size / 2.0,
            ),
            size,
            style: TextStyle::Digits,
            anchor: TextAnchor::End,
        };
        items.push(item.colored(head.color));
    }
    columns.len() as f32 * step
}

const FINGER_NUMBER_SIZE: f32 = 1.1;
const FINGER_NUMBER_GAP: f32 = 0.15;

/// Ledger lines above and below the staff, spanning the heads.
fn ledger_lines(
    font: &SmuflFont,
    ys: &[f32],
    left: f32,
    right: f32,
    scale: f32,
    items: &mut Vec<Item>,
) {
    let defaults = font.engraving_defaults();
    let extension = defaults.leger_line_extension * scale;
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

/// A column of accidentals left of the heads: its right edge, its width
/// and the vertical spans (top, bottom) used in it.
struct Column {
    right: f32,
    width: f32,
    used: Vec<(f32, f32)>,
}

/// Accidentals left of the heads, from the top, each in the first column
/// where it clears those already placed. Returns the room they take.
fn accidentals(
    font: &SmuflFont,
    heads: &[Head],
    leftmost: f32,
    scale: f32,
    items: &mut Vec<Item>,
) -> f32 {
    let gap = 0.2 * scale;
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
        let glyph_size = |glyph: Glyph| glyph_width(font, glyph, 1.0) * scale;
        let width: f32 = glyphs.iter().map(|glyph| glyph_size(*glyph)).sum();
        let main = font.bbox(accidental_glyph(shown.alter));
        let span = (
            head.y - main.map_or(1.4, |bbox| bbox.north_east.y) * scale,
            head.y - main.map_or(-1.4, |bbox| bbox.south_west.y) * scale,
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
                    .map_or(leftmost - gap, |last| last.right - last.width - 0.1 * scale);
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
            items.push(glyph_item(glyph, Point::new(cursor, head.y), scale));
            cursor += glyph_size(glyph);
        }
    }
    room
}

/// Where a chord's stem goes: from its outer head's anchor to a tip
/// `stem_length` past the head nearest it, reaching the middle line at
/// full size.
fn stem_place(
    font: &SmuflFont,
    heads: &[Head],
    up: bool,
    flags: u8,
    thickness: f32,
    scale: f32,
) -> StemPlace {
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
    let length = stem_length(flags) * scale;
    let full_size = scale >= 1.0;
    if up {
        let anchor = font
            .anchor(head_glyph, Anchor::StemUpSE)
            .unwrap_or(Point::new(1.18, 0.168));
        let tip = highest - length;
        StemPlace {
            x: anchor.x * scale - thickness / 2.0,
            up,
            start: lowest - anchor.y * scale,
            far: highest,
            tip: if full_size { tip.min(2.0) } else { tip },
            flags,
            thickness,
            scale,
        }
    } else {
        let anchor = font
            .anchor(head_glyph, Anchor::StemDownNW)
            .unwrap_or(Point::new(0.0, -0.168));
        let tip = lowest + length;
        StemPlace {
            x: anchor.x * scale + thickness / 2.0,
            up,
            start: highest - anchor.y * scale,
            far: lowest,
            tip: if full_size { tip.max(2.0) } else { tip },
            flags,
            thickness,
            scale,
        }
    }
}

/// Draws a stem to `tip`, with its flag when `flag`; returns the rightmost
/// x it reaches.
pub(crate) fn draw_stem(
    font: &SmuflFont,
    stem: &StemPlace,
    tip: f32,
    flag: bool,
    items: &mut Vec<Item>,
) -> f32 {
    items.push(Item::Line {
        from: Point::new(stem.x, stem.start),
        to: Point::new(stem.x, tip),
        thickness: stem.thickness,
    });
    let left = stem.x - stem.thickness / 2.0;
    let mut reach = stem.x + stem.thickness / 2.0;
    let glyph = if flag {
        flag_glyph(stem.flags, stem.up)
    } else {
        None
    };
    if let Some(glyph) = glyph {
        let anchor = if stem.up {
            Anchor::StemUpNW
        } else {
            Anchor::StemDownSW
        };
        let at = origin_for(font, glyph, anchor, Point::new(left, tip), stem.scale);
        reach = reach.max(at.x + glyph_width(font, glyph, 1.0) * stem.scale);
        items.push(glyph_item(glyph, at, stem.scale));
    }
    reach
}

/// The slash across a grace note's stem, near its tip.
pub(crate) fn draw_slash(font: &SmuflFont, stem: &StemPlace, tip: f32, items: &mut Vec<Item>) {
    let scale = stem.scale;
    let toward_head = if stem.up { 1.0 } else { -1.0 };
    items.push(Item::Line {
        from: Point::new(stem.x - 0.6 * scale, tip + toward_head * 2.0 * scale),
        to: Point::new(stem.x + 0.9 * scale, tip + toward_head * 0.7 * scale),
        thickness: font.engraving_defaults().stem_thickness,
    });
}

#[cfg(all(test, feature = "bravura"))]
mod tests {
    use super::*;

    fn note(line: i32, alter: Option<i8>) -> PlannedNote {
        PlannedNote {
            line,
            accidental: alter.map(|alter| ShownAccidental {
                alter,
                parentheses: false,
                brackets: false,
            }),
            head: Notehead::Normal,
            midi: 60,
            tie_start: false,
            tie_end: false,
            string: None,
            fret: None,
            marks: Default::default(),
        }
    }

    fn input(notes: &[PlannedNote], value: NoteValue) -> ChordInput<'_> {
        let ys: Vec<f32> = notes
            .iter()
            .map(|note| line_y(Clef::Treble, note.line))
            .collect();
        ChordInput {
            notes,
            value,
            dots: 0,
            up: stem_up(None, &ys),
            has_stem: value != NoteValue::Whole,
            clef: Clef::Treble,
            scale: 1.0,
        }
    }

    /// The chord with its stem and flag drawn.
    fn drawn(font: &SmuflFont, input: &ChordInput) -> ChordLayout {
        let mut layout = chord(font, input);
        if let Some(stem) = layout.stem {
            let reach = draw_stem(font, &stem, stem.tip, true, &mut layout.items);
            layout.right = layout.right.max(reach);
        }
        layout
    }

    fn glyphs(layout: &ChordLayout) -> Vec<Glyph> {
        layout
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Glyph { glyph, .. } | Item::Scaled { glyph, .. } => Some(*glyph),
                _ => None,
            })
            .collect()
    }

    fn lines(layout: &ChordLayout) -> usize {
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
    fn spacing_by_duration() {
        assert!((spacing(960, 960) - 2.4).abs() < 0.001);
        assert!((spacing(1920, 960) - 3.2).abs() < 0.001);
        assert!((spacing(3840, 960) - 4.5).abs() < 0.001);
        assert!((spacing(240, 960) - 1.6).abs() < 0.001);
        // A dotted quarter between a quarter and a half; a triplet eighth
        // between a 16th and an eighth.
        let dotted = spacing(1440, 960);
        assert!(dotted > 2.4 && dotted < 3.2);
        let triplet = spacing(320, 960);
        assert!(triplet > 1.6 && triplet < 1.9);
        assert!(spacing(7680, 960) > 4.5);
        assert_eq!(spacing(1, 960), 1.3);
        assert_eq!(spacing(0, 960), 1.3);
    }

    #[test]
    fn eighth_note_with_sharp_below_the_staff() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        // C4 in treble: one ledger line, stem up, a flag, a sharp.
        let notes = [note(28, Some(1))];
        let layout = drawn(&font, &input(&notes, NoteValue::Eighth));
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
        assert_eq!(layout.heads.len(), 1);
        assert_eq!(layout.heads[0].y, 5.0);
        Ok(())
    }

    #[test]
    fn whole_note_has_no_stem() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let notes = [note(34, None)];
        let layout = drawn(&font, &input(&notes, NoteValue::Whole));
        assert_eq!(glyphs(&layout), vec![Glyph::NoteheadWhole]);
        assert_eq!(lines(&layout), 0);
        assert!(layout.stem.is_none());
        Ok(())
    }

    #[test]
    fn second_puts_a_head_across_the_stem() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        // E4 + F4, stem up: F4 moves right.
        let notes = [note(30, None), note(31, None)];
        let layout = chord(&font, &input(&notes, NoteValue::Quarter));
        assert!(layout.heads[1].left > layout.heads[0].left);
        // A5 + B5, stem down: A5 moves left.
        let notes = [note(40, None), note(41, None)];
        let layout = chord(&font, &input(&notes, NoteValue::Quarter));
        assert!(layout.left > 0.5, "{}", layout.left);
        Ok(())
    }

    #[test]
    fn accidentals_stack_in_columns() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        // C5, E5, G5 all altered: too close for one column.
        let notes = [note(35, Some(1)), note(37, Some(1)), note(39, Some(-1))];
        let layout = chord(&font, &input(&notes, NoteValue::Half));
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
        let notes = [parenthesized, bracketed];
        let layout = chord(&font, &input(&notes, NoteValue::Quarter));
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
            let notes = [note(33, None)];
            let mut dotted = input(&notes, value);
            dotted.dots = 2;
            let layout = drawn(&font, &dotted);
            assert_eq!(
                glyphs(&layout)
                    .iter()
                    .filter(|glyph| **glyph == Glyph::AugmentationDot)
                    .count(),
                2
            );
        }
        Ok(())
    }

    #[test]
    fn rests_move_by_voice() {
        assert_eq!(rest_shift(NoteValue::Whole, Some(true)), -1.0);
        assert_eq!(rest_shift(NoteValue::Quarter, Some(false)), 1.5);
        assert_eq!(rest_shift(NoteValue::Quarter, None), 0.0);
    }

    #[test]
    fn grace_size_chord_and_slash() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let notes = [note(28, Some(-1))];
        let mut small = input(&notes, NoteValue::Eighth);
        small.scale = GRACE_SCALE;
        small.up = true;
        let mut layout = chord(&font, &small);
        let full = chord(&font, &input(&notes, NoteValue::Eighth));
        assert!(layout.right < full.right);
        assert!(layout.items.iter().any(|item| matches!(
            item,
            Item::Scaled {
                glyph: Glyph::NoteheadBlack,
                ..
            }
        )));
        let Some(stem) = layout.stem else {
            panic!("a grace eighth has a stem");
        };
        // A small stem doesn't stretch to the middle line.
        assert!(stem.tip > 2.0, "{}", stem.tip);
        draw_stem(&font, &stem, stem.tip, true, &mut layout.items);
        draw_slash(&font, &stem, stem.tip, &mut layout.items);
        assert!(glyphs(&layout).contains(&Glyph::Flag8thUp));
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
