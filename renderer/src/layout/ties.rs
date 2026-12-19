//! Ties: a filled curve from a note to the next one of the same pitch,
//! split in two when that note is on the next system (to the system's end,
//! then from after its clef and key), a short stub when it isn't drawn.

use std::collections::HashMap;

use crate::prepare::{NoteRef, PlannedTie};
use crate::scene::{Item, SystemScene};
use crate::smufl::{Path, PathCommand, Point, SmuflFont};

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
    let tip = defaults.tie_endpoint_thickness;
    let middle = defaults.tie_midpoint_thickness;
    // A cubic's peak is ¾ of its control points' offset.
    let outer = direction * height / 0.75;
    let inner = direction * (height - middle + tip) / 0.75;
    let back = y - direction * tip;
    let quarter = length / 4.0;
    let mut path = Path::default();
    path.push(PathCommand::MoveTo(Point::new(start, y)));
    path.push(PathCommand::CurveTo {
        control1: Point::new(start + quarter, y + outer),
        control2: Point::new(end - quarter, y + outer),
        to: Point::new(end, y),
    });
    path.push(PathCommand::LineTo(Point::new(end, back)));
    path.push(PathCommand::CurveTo {
        control1: Point::new(end - quarter, back + inner),
        control2: Point::new(start + quarter, back + inner),
        to: Point::new(start, back),
    });
    path.push(PathCommand::Close);
    Item::Shape { path }
}

/// Draws every tie into the bars of `systems` (`per_system` bars each).
pub(crate) fn draw_ties(
    font: &SmuflFont,
    ties: &[PlannedTie],
    heads: &HashMap<NoteRef, PlacedHead>,
    systems: &mut [SystemScene],
    per_system: usize,
) {
    // (plan bar, tie item), put into the bars once all are drawn.
    let mut drawn: Vec<(usize, Item)> = Vec::new();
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
        let mut place = |bar: usize, item: Item| drawn.push((bar, item));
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
    let per_system = per_system.max(1);
    for (bar, item) in drawn {
        if let Some(scene) = systems
            .get_mut(bar / per_system)
            .and_then(|system| system.bars.get_mut(bar % per_system))
        {
            scene.items.push(item);
        }
    }
}

#[cfg(all(test, feature = "bravura"))]
mod tests {
    use super::*;
    use crate::scene::BarScene;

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

    fn system(width: f32, bars: usize) -> SystemScene {
        SystemScene {
            width,
            music_start: 5.0,
            bars: (0..bars)
                .map(|index| BarScene {
                    index: index as u16,
                    items: Vec::new(),
                })
                .collect(),
            ..SystemScene::default()
        }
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
        let mut systems = vec![system(20.0, 2), system(20.0, 2)];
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
        draw_ties(&font, &ties, &heads, &mut systems, 2);
        let counts: Vec<usize> = systems
            .iter()
            .flat_map(|system| system.bars.iter().map(|bar| bar.items.len()))
            .collect();
        assert_eq!(counts, vec![2, 1, 1, 1]);
        // The second half starts after the next system's clef and key.
        let bounds = systems[1].bars[0].items[0].bounds(&font);
        assert!((bounds.south_west.x - 5.3).abs() < 0.01, "{bounds:?}");
        // The first half runs to its system's end.
        let bounds = systems[0].bars[1].items[0].bounds(&font);
        assert!(bounds.north_east.x > 19.0, "{bounds:?}");
        Ok(())
    }
}
