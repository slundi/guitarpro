//! Laid-out elements, in staff spaces with y pointing down (SVG's way).
//! Each system's origin is the left end of its staff's top line.

use crate::smufl::{BBox, Glyph, Point, SmuflFont};

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A glyph with its origin at `at`.
    Glyph { glyph: Glyph, at: Point },
    /// A straight line of `thickness`, butt ends.
    Line {
        from: Point,
        to: Point,
        thickness: f32,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BarScene {
    /// The bar's 0-based index in the score.
    pub index: u16,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SystemScene {
    /// Where the system's origin is on the page.
    pub origin: Point,
    pub width: f32,
    /// Staff lines, clef, key and time at the start.
    pub items: Vec<Item>,
    pub bars: Vec<BarScene>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub width: f32,
    pub height: f32,
    pub systems: Vec<SystemScene>,
}

impl Item {
    /// Moves the item right by `dx`.
    pub fn shift_x(&mut self, dx: f32) {
        match self {
            Item::Glyph { at, .. } => at.x += dx,
            Item::Line { from, to, .. } => {
                from.x += dx;
                to.x += dx;
            }
        }
    }

    /// The box the item covers, y down: `south_west` holds the smallest x
    /// and y, `north_east` the largest. A glyph without a metadata box
    /// counts as its origin.
    pub fn bounds(&self, font: &SmuflFont) -> BBox {
        match self {
            Item::Glyph { glyph, at } => match font.bbox(*glyph) {
                Some(bbox) => BBox {
                    south_west: Point::new(at.x + bbox.south_west.x, at.y - bbox.north_east.y),
                    north_east: Point::new(at.x + bbox.north_east.x, at.y - bbox.south_west.y),
                },
                None => BBox {
                    south_west: *at,
                    north_east: *at,
                },
            },
            Item::Line {
                from,
                to,
                thickness,
            } => {
                let half = thickness / 2.0;
                BBox {
                    south_west: Point::new(from.x.min(to.x) - half, from.y.min(to.y) - half),
                    north_east: Point::new(from.x.max(to.x) + half, from.y.max(to.y) + half),
                }
            }
        }
    }
}

impl SystemScene {
    /// The highest and lowest y any of its items reaches (the staff at least).
    pub fn vertical_extent(&self, font: &SmuflFont) -> (f32, f32) {
        self.items
            .iter()
            .chain(self.bars.iter().flat_map(|bar| &bar.items))
            .map(|item| item.bounds(font))
            .fold((0.0_f32, 4.0_f32), |(top, bottom), bounds| {
                (
                    top.min(bounds.south_west.y),
                    bottom.max(bounds.north_east.y),
                )
            })
    }
}
