//! Ties: a filled curve from a note to the next one of the same pitch,
//! split in two when that note is on the next system (to the system's end,
//! then from after its clef and key), a short stub when it isn't drawn.

use std::collections::HashMap;

use crate::prepare::{NoteRef, PlannedTie};
use crate::scene::Item;
use crate::smufl::{Path, PathCommand, Point, SmuflFont};

/// A tie's or slur's curve.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Arc {
    pub from: Point,
    pub to: Point,
    /// How far its middle is from the line between its ends (up when
    /// negative).
    pub height: f32,
}

impl Arc {
    /// Its control points: a cubic's peak is ¾ of their offset.
    fn controls(&self, height: f32) -> (Point, Point) {
        let quarter = Point::new(
            (self.to.x - self.from.x) / 4.0,
            (self.to.y - self.from.y) / 4.0,
        );
        let offset = height / 0.75;
        (
            Point::new(self.from.x + quarter.x, self.from.y + quarter.y + offset),
            Point::new(self.to.x - quarter.x, self.to.y - quarter.y + offset),
        )
    }

    /// The point `along` it (0 to 1).
    pub(crate) fn at(&self, along: f32) -> Point {
        let (first, second) = self.controls(self.height);
        let back = 1.0 - along;
        let blend = |start: f32, one: f32, two: f32, end: f32| {
            back.powi(3) * start
                + 3.0 * back * back * along * one
                + 3.0 * back * along * along * two
                + along.powi(3) * end
        };
        Point::new(
            blend(self.from.x, first.x, second.x, self.to.x),
            blend(self.from.y, first.y, second.y, self.to.y),
        )
    }
}

/// An arc drawn `tip` thick at its ends and `middle` in between, `arc`
/// its outer edge.
pub(crate) fn arc_shape(arc: &Arc, tip: f32, middle: f32) -> Item {
    let direction = if arc.height < 0.0 { -1.0 } else { 1.0 };
    let (outer_first, outer_second) = arc.controls(arc.height);
    let back = Arc {
        from: Point::new(arc.from.x, arc.from.y - direction * tip),
        to: Point::new(arc.to.x, arc.to.y - direction * tip),
        height: arc.height,
    };
    let (inner_first, inner_second) = back.controls(arc.height - direction * (middle - tip));
    let mut path = Path::default();
    path.push(PathCommand::MoveTo(arc.from));
    path.push(PathCommand::CurveTo {
        control1: outer_first,
        control2: outer_second,
        to: arc.to,
    });
    path.push(PathCommand::LineTo(back.to));
    path.push(PathCommand::CurveTo {
        control1: inner_second,
        control2: inner_first,
        to: back.from,
    });
    path.push(PathCommand::Close);
    Item::Shape { path }
}

/// Where a drawn notehead is, and which side its tie curves to.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct PlacedHead {
    pub system: usize,
    pub left: f32,
    pub right: f32,
    pub y: f32,
    pub above: bool,
}

/// Room between a head and its tie's end.
const HEAD_GAP: f32 = 0.12;
/// How far a tie's ends sit from the head's middle, toward its curve.
const END_OFFSET: f32 = 0.3;
/// The length of an open tie.
const STUB: f32 = 1.6;
/// The shortest tie.
const MIN_LENGTH: f32 = 0.6;

/// Which side a note's tie curves to: the voice's stem side when the bar
/// has several voices; else away from the stem for a lone note (or a
/// chord's middle one), and up for a chord's upper half, down for its
/// lower one.
pub(crate) fn tie_above(index: usize, count: usize, stem_up: bool, voice_up: Option<bool>) -> bool {
    if let Some(up) = voice_up {
        return up;
    }
    if count <= 1 || index * 2 + 1 == count {
        return !stem_up;
    }
    index * 2 >= count
}

/// The tie from x `start` to `end` at `y`, curving up when `above`.
pub(crate) fn tie_shape(font: &SmuflFont, start: f32, end: f32, y: f32, above: bool) -> Item {
    let defaults = font.engraving_defaults();
    let (mut start, mut end) = (start, end);
    if end - start < MIN_LENGTH {
        let middle = (start + end) / 2.0;
        start = middle - MIN_LENGTH / 2.0;
        end = middle + MIN_LENGTH / 2.0;
    }
    let length = end - start;
    let height = (0.2 + length * 0.08).clamp(0.35, 0.9);
    let direction = if above { -1.0 } else { 1.0 };
    arc_shape(
        &Arc {
            from: Point::new(start, y),
            to: Point::new(end, y),
            height: direction * height,
        },
        defaults.tie_endpoint_thickness,
        defaults.tie_midpoint_thickness,
    )
}

/// A system's width and where its music starts (after the clef and key).
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct SystemFrame {
    pub width: f32,
    pub music_start: f32,
}

/// Draws every tie of a track; `place` puts each piece into a bar, by its
/// position in the plan.
pub(crate) fn draw_ties(
    font: &SmuflFont,
    ties: &[PlannedTie],
    heads: &HashMap<NoteRef, PlacedHead>,
    systems: &[SystemFrame],
    place: &mut dyn FnMut(usize, Item),
) {
    for tie in ties {
        let Some(start) = heads.get(&tie.start) else {
            continue;
        };
        let direction = if start.above { -1.0 } else { 1.0 };
        let start_y = start.y + direction * END_OFFSET;
        let from = start.right + HEAD_GAP;
        let Some(start_system) = systems.get(start.system) else {
            continue;
        };
        let system_end = start_system.width - 0.2;
        let end = tie
            .end
            .and_then(|end| heads.get(&end).map(|head| (end, head)));
        match end {
            Some((_, head)) if head.system == start.system => {
                let item = tie_shape(font, from, head.left - HEAD_GAP, start_y, start.above);
                place(tie.start.bar, item);
            }
            Some((end_ref, head)) => {
                place(
                    tie.start.bar,
                    tie_shape(
                        font,
                        from,
                        system_end.max(from + MIN_LENGTH),
                        start_y,
                        start.above,
                    ),
                );
                let music_start = systems
                    .get(head.system)
                    .map_or(0.0, |system| system.music_start);
                let to = head.left - HEAD_GAP;
                let begin = (music_start + 0.3).min(to - 1.0);
                place(
                    end_ref.bar,
                    tie_shape(
                        font,
                        begin,
                        to,
                        head.y + direction * END_OFFSET,
                        start.above,
                    ),
                );
            }
            None => {
                let to = (from + STUB).min(system_end.max(from + MIN_LENGTH));
                place(
                    tie.start.bar,
                    tie_shape(font, from, to, start_y, start.above),
                );
            }
        }
    }
}

/// Draws a stub into each note tied from before its volta ending, from its
/// bar's start (`bar_starts`, by plan position) at most.
pub(crate) fn draw_tie_ins(
    font: &SmuflFont,
    notes: &[NoteRef],
    heads: &HashMap<NoteRef, PlacedHead>,
    bar_starts: &[f32],
    place: &mut dyn FnMut(usize, Item),
) {
    for note in notes {
        if let Some(head) = heads.get(note) {
            let direction = if head.above { -1.0 } else { 1.0 };
            let end = head.left - HEAD_GAP;
            let y = head.y + direction * END_OFFSET;
            let bar_start = bar_starts.get(note.bar).copied().unwrap_or(0.0);
            let start = (bar_start + HEAD_GAP).max(end - STUB);
            place(note.bar, tie_shape(font, start, end, y, head.above));
        }
    }
}

#[cfg(all(test, feature = "bravura"))]
mod tests {
    use super::*;

    #[test]
    fn tie_sides() {
        // A lone note: away from its stem.
        assert!(tie_above(0, 1, false, None));
        assert!(!tie_above(0, 1, true, None));
        // A chord: upper half up, lower half down, the middle one away.
        assert!(!tie_above(0, 3, true, None));
        assert!(!tie_above(1, 3, true, None));
        assert!(tie_above(2, 3, true, None));
        assert!(tie_above(1, 2, true, None));
        // Several voices: the voice's side.
        assert!(tie_above(0, 1, true, Some(true)));
        assert!(!tie_above(0, 1, false, Some(false)));
    }

    #[test]
    fn shape_curves_and_has_thickness() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let above = tie_shape(&font, 0.0, 4.0, 3.0, true).bounds(&font);
        assert!(above.south_west.y < 2.6, "{above:?}");
        // The ends are as thick as the font says.
        assert!(
            above.north_east.y <= 3.0 + font.engraving_defaults().tie_endpoint_thickness + 0.001
        );
        let below = tie_shape(&font, 0.0, 4.0, 3.0, false).bounds(&font);
        assert!(below.north_east.y > 3.4);
        // Too short: widened around its middle.
        let short = tie_shape(&font, 1.0, 1.1, 0.0, true).bounds(&font);
        assert!(short.width() >= MIN_LENGTH - 0.001);
        Ok(())
    }

    fn note(bar: usize, beat: usize) -> NoteRef {
        NoteRef {
            bar,
            voice: 0,
            beat,
            note: 0,
        }
    }

    fn head(system: usize, left: f32) -> PlacedHead {
        PlacedHead {
            system,
            left,
            right: left + 1.2,
            y: 3.0,
            above: false,
        }
    }

    #[test]
    fn ties_split_at_a_system_break() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let frame = SystemFrame {
            width: 20.0,
            music_start: 5.0,
        };
        let systems = [frame, frame];
        let heads: HashMap<NoteRef, PlacedHead> = [
            (note(0, 0), head(0, 6.0)),
            (note(0, 1), head(0, 9.0)),
            (note(1, 0), head(0, 15.0)),
            (note(2, 0), head(1, 8.0)),
            (note(3, 0), head(1, 12.0)),
        ]
        .into_iter()
        .collect();
        let ties = [
            // Within a bar, across a barline, across systems, open.
            PlannedTie {
                start: note(0, 0),
                end: Some(note(0, 1)),
            },
            PlannedTie {
                start: note(0, 1),
                end: Some(note(1, 0)),
            },
            PlannedTie {
                start: note(1, 0),
                end: Some(note(2, 0)),
            },
            PlannedTie {
                start: note(3, 0),
                end: None,
            },
            // A note not drawn: nothing.
            PlannedTie {
                start: note(9, 0),
                end: None,
            },
        ];
        // Items per plan bar.
        let mut bars: Vec<Vec<Item>> = vec![Vec::new(); 4];
        draw_ties(&font, &ties, &heads, &systems, &mut |bar, item| {
            if let Some(items) = bars.get_mut(bar) {
                items.push(item);
            }
        });
        let counts: Vec<usize> = bars.iter().map(Vec::len).collect();
        assert_eq!(counts, vec![2, 1, 1, 1]);
        // The second half starts after the next system's clef and key.
        let bounds = bars[2][0].bounds(&font);
        assert!((bounds.south_west.x - 5.3).abs() < 0.01, "{bounds:?}");
        // The first half runs to its system's end.
        let bounds = bars[1][0].bounds(&font);
        assert!(bounds.north_east.x > 19.0, "{bounds:?}");
        Ok(())
    }
}
