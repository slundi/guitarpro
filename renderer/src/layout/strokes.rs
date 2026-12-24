//! Lines with a shape: arrows, bend curves, the wave of a rolled chord.

use crate::prepare::Roll;
use crate::scene::Item;
use crate::smufl::{Path, PathCommand, Point};

/// How thick bends, arrows and slides are.
pub(crate) const STROKE: f32 = 0.13;
/// An arrow's head.
const HEAD_LENGTH: f32 = 0.7;
const HEAD_HALF: f32 = 0.3;
/// Room for a rolled chord's line, and where its middle is from its notes.
pub(crate) const ROLL_ROOM: f32 = 1.0;
const ROLL_MIDDLE: f32 = 0.6;
/// Half a wave's height and its width.
const WAVE_HALF: f32 = 0.5;
const WAVE_SIDE: f32 = 0.35;
const WAVE_THICKNESS: f32 = 0.18;

fn line(from: Point, to: Point) -> Item {
    Item::Line {
        from,
        to,
        thickness: STROKE,
    }
}

/// An arrow's head, its tip at `tip`.
fn arrow_head(tip: Point, up: bool) -> Item {
    let base = tip.y + if up { HEAD_LENGTH } else { -HEAD_LENGTH };
    let mut path = Path::default();
    path.push(PathCommand::MoveTo(tip));
    path.push(PathCommand::LineTo(Point::new(tip.x + HEAD_HALF, base)));
    path.push(PathCommand::LineTo(Point::new(tip.x - HEAD_HALF, base)));
    path.push(PathCommand::Close);
    Item::Shape { path }
}

/// Where the line under an arrow's head ends.
fn under_head(from: f32, to: f32) -> f32 {
    to + (from - to).clamp(-HEAD_LENGTH, HEAD_LENGTH)
}

/// A vertical arrow from `from` to `to`.
pub(crate) fn arrow(x: f32, from: f32, to: f32, items: &mut Vec<Item>) {
    items.push(line(
        Point::new(x, from),
        Point::new(x, under_head(from, to)),
    ));
    items.push(arrow_head(Point::new(x, to), to < from));
}

/// A bend's curve, level at `from` and upright at the arrow on `to`.
pub(crate) fn bend_curve(from: Point, to: Point, items: &mut Vec<Item>) {
    let end = under_head(from.y, to.y);
    let half = STROKE / 2.0;
    let rise = if to.y < from.y { -half } else { half };
    let width = to.x - from.x;
    let controls = |x: f32, y: f32| {
        (
            Point::new(from.x + 0.6 * width, from.y + y),
            Point::new(to.x + x, from.y + (end - from.y) * 0.4),
        )
    };
    let (inner_first, inner_second) = controls(-half, rise);
    let (outer_first, outer_second) = controls(half, -rise);
    let mut path = Path::default();
    path.push(PathCommand::MoveTo(Point::new(from.x, from.y + rise)));
    path.push(PathCommand::CurveTo {
        control1: inner_first,
        control2: inner_second,
        to: Point::new(to.x - half, end),
    });
    path.push(PathCommand::LineTo(Point::new(to.x + half, end)));
    path.push(PathCommand::CurveTo {
        control1: outer_second,
        control2: outer_first,
        to: Point::new(from.x, from.y - rise),
    });
    path.push(PathCommand::Close);
    items.push(Item::Shape { path });
    items.push(arrow_head(to, to.y < from.y));
}

/// A vertical wave from `top` to `bottom`.
fn wave(x: f32, top: f32, bottom: f32) -> Item {
    let count = ((bottom - top) / WAVE_HALF).round().max(2.0) as u32;
    let step = (bottom - top) / count as f32;
    let half = WAVE_THICKNESS / 2.0;
    let mut path = Path::default();
    path.push(PathCommand::MoveTo(Point::new(x - half, top)));
    let bulge = |path: &mut Path, index: u32, x: f32, from: f32, to: f32| {
        let side = if index.is_multiple_of(2) {
            WAVE_SIDE
        } else {
            -WAVE_SIDE
        };
        path.push(PathCommand::CurveTo {
            control1: Point::new(x + side, from + (to - from) / 3.0),
            control2: Point::new(x + side, from + (to - from) * 2.0 / 3.0),
            to: Point::new(x, to),
        });
    };
    let at = |index: u32| top + step * index as f32;
    for index in 0..count {
        bulge(&mut path, index, x - half, at(index), at(index + 1));
    }
    path.push(PathCommand::LineTo(Point::new(x + half, bottom)));
    for index in (0..count).rev() {
        bulge(&mut path, index, x + half, at(index + 1), at(index));
    }
    path.push(PathCommand::Close);
    Item::Shape { path }
}

/// A rolled chord's wave or arrow left of `right`, along `top` to `bottom`.
pub(crate) fn roll(roll: Roll, right: f32, (top, bottom): (f32, f32), items: &mut Vec<Item>) {
    let x = right - ROLL_MIDDLE;
    let (top, bottom) = (top - 0.5, bottom + 0.5);
    match roll {
        Roll::Brush(true) => arrow(x, bottom, top, items),
        Roll::Brush(false) => arrow(x, top, bottom, items),
        Roll::Arpeggio(None) => items.push(wave(x, top, bottom)),
        Roll::Arpeggio(Some(true)) => {
            items.push(wave(x, top + HEAD_LENGTH, bottom));
            items.push(arrow_head(Point::new(x, top), true));
        }
        Roll::Arpeggio(Some(false)) => {
            items.push(wave(x, top, bottom - HEAD_LENGTH));
            items.push(arrow_head(Point::new(x, bottom), false));
        }
    }
}

/// A slide's line from one height to another.
pub(crate) fn slide(from: Point, to: Point, items: &mut Vec<Item>) {
    items.push(line(from, to));
}

#[cfg(all(test, feature = "bravura"))]
mod tests {
    use super::*;
    use crate::SmuflFont;

    #[test]
    fn arrows_and_curves_reach_their_ends() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        for to in [-3.0, 3.0] {
            let mut items = Vec::new();
            bend_curve(Point::new(0.0, 0.0), Point::new(2.0, to), &mut items);
            arrow(5.0, 0.0, to, &mut items);
            assert_eq!(items.len(), 4);
            let ends: Vec<f32> = items
                .iter()
                .map(|item| {
                    let bounds = item.bounds(&font);
                    if to < 0.0 {
                        bounds.south_west.y
                    } else {
                        bounds.north_east.y
                    }
                })
                .collect();
            assert!((ends[1] - to).abs() < 0.01, "{ends:?}");
            assert!((ends[3] - to).abs() < 0.01, "{ends:?}");
        }
        Ok(())
    }

    #[test]
    fn rolls_cover_their_notes() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        for kind in [
            Roll::Brush(true),
            Roll::Brush(false),
            Roll::Arpeggio(None),
            Roll::Arpeggio(Some(true)),
            Roll::Arpeggio(Some(false)),
        ] {
            let mut items = Vec::new();
            roll(kind, 0.0, (1.0, 4.0), &mut items);
            let boxes: Vec<_> = items.iter().map(|item| item.bounds(&font)).collect();
            let top = boxes.iter().map(|item| item.south_west.y);
            let bottom = boxes.iter().map(|item| item.north_east.y);
            assert!((top.fold(9.0, f32::min) - 0.5).abs() < 0.1, "{kind:?}");
            assert!((bottom.fold(0.0, f32::max) - 4.5).abs() < 0.1, "{kind:?}");
            assert!(boxes.iter().all(|item| item.north_east.x < 0.0));
            assert!(boxes.iter().all(|item| item.south_west.x > -ROLL_ROOM));
        }
        Ok(())
    }
}
