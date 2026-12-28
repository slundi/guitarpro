//! Laid-out elements, in staff spaces with y pointing down (SVG's way).
//! Each system's origin is the left end of its first staff's top line.

use crate::smufl::{BBox, Glyph, Path, Point, SmuflFont};

/// A color of its own, where the rest is the current color.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// An item in a color.
    Colored { color: Rgb, item: Box<Item> },
    /// A glyph with its origin at `at`.
    Glyph { glyph: Glyph, at: Point },
    /// A glyph drawn at `scale` (grace notes), its origin at `at`.
    Scaled { glyph: Glyph, at: Point, scale: f32 },
    /// A straight line of `thickness`, butt ends.
    Line {
        from: Point,
        to: Point,
        thickness: f32,
    },
    /// A filled outline (ties, beams), in the scene's y-down space.
    Shape { path: Path },
    /// Text whose baseline goes through `at`, its middle or its start
    /// (`anchor`); `size` is the font size.
    Text {
        text: String,
        at: Point,
        size: f32,
        style: TextStyle,
        anchor: TextAnchor,
    },
}

/// The font a text is in.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextStyle {
    /// Sans-serif: the tab's fret numbers.
    Digits,
    /// Serif: volta numbers.
    Upright,
    /// Serif italic: "let ring", "P.M.", "cresc.".
    Italic,
}

/// Which point of a text is its position.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextAnchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BarScene {
    /// The bar's 0-based index in the score.
    pub index: u16,
    /// Where it is in its system: from its left edge to its right barline.
    pub left: f32,
    pub right: f32,
    /// Where its times are: ticks from its start (960 a quarter note) and
    /// the middle of a notehead there, in order.
    pub columns: Vec<(u32, f32)>,
    /// Its notes, track by track.
    pub notes: Vec<NotePlace>,
    pub items: Vec<Item>,
    /// The tracks (by index) that show it as a measure-repeat sign: their
    /// notes here aren't drawn.
    pub repeats: Vec<usize>,
}

/// What a staff shows.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StaffKind {
    Score,
    Tab,
}

/// A drawn note: a head on the standard staff, or a number on the tab.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct NotePlace {
    /// Its track's index in the score.
    pub track: usize,
    pub staff: StaffKind,
    /// Its voice's id in the model.
    pub voice: u8,
    /// When its beat starts: ticks from the bar's start, 960 a quarter.
    pub tick: u32,
    /// Its string (1 = the highest) and fret, when it has them.
    pub string: Option<u8>,
    pub fret: Option<u8>,
    /// Its written pitch, as a MIDI number.
    pub midi: i32,
    /// Its box in the system, y down.
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

/// A staff of a system: where its lines are.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct StaffPlace {
    /// Its track's index in the score.
    pub track: usize,
    pub kind: StaffKind,
    /// Its top line's y in the system.
    pub top: f32,
    pub lines: u8,
    /// Distance between its lines.
    pub spacing: f32,
}

impl StaffPlace {
    /// Its bottom line's y in the system.
    pub fn bottom(&self) -> f32 {
        self.top + f32::from(self.lines.saturating_sub(1)) * self.spacing
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SystemScene {
    /// The layout file starts a page with it.
    pub new_page: bool,
    /// Where the system's origin is on the page.
    pub origin: Point,
    pub width: f32,
    /// Where its first bar starts, after the clef, key and time signature.
    pub music_start: f32,
    /// Its staves from the top (a standard staff above a tab).
    pub staves: Vec<StaffPlace>,
    /// Staff lines, bracket, clef, key and time at the start.
    pub items: Vec<Item>,
    pub bars: Vec<BarScene>,
}

/// A page (the whole drawing in a continuous layout).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    /// Its systems, by index in [`Scene::systems`].
    pub systems: std::ops::Range<usize>,
    /// What it says around them: title, credits, page number.
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    /// One page in a continuous layout.
    pub pages: Vec<Page>,
    /// Every system, its origin on its page.
    pub systems: Vec<SystemScene>,
    /// Millimetres per staff space on pages; `None` in a continuous layout
    /// (sized in pixels).
    pub millimetres_per_space: Option<f32>,
}

/// A glyph at full size, or scaled.
pub(crate) fn glyph_item(glyph: Glyph, at: Point, scale: f32) -> Item {
    if (scale - 1.0).abs() < f32::EPSILON {
        Item::Glyph { glyph, at }
    } else {
        Item::Scaled { glyph, at, scale }
    }
}

impl Item {
    /// The item in `color`, when there is one.
    pub(crate) fn colored(self, color: Option<Rgb>) -> Item {
        match color {
            Some(color) => Item::Colored {
                color,
                item: Box::new(self),
            },
            None => self,
        }
    }

    /// The item without its color.
    pub fn plain(&self) -> &Item {
        match self {
            Item::Colored { item, .. } => item.plain(),
            other => other,
        }
    }

    /// Moves the item right by `dx`.
    pub fn shift_x(&mut self, dx: f32) {
        self.shift(dx, 0.0);
    }

    /// Moves the item by (`dx`, `dy`).
    pub fn shift(&mut self, dx: f32, dy: f32) {
        match self {
            Item::Colored { item, .. } => item.shift(dx, dy),
            Item::Glyph { at, .. } | Item::Scaled { at, .. } => {
                at.x += dx;
                at.y += dy;
            }
            Item::Line { from, to, .. } => {
                from.x += dx;
                from.y += dy;
                to.x += dx;
                to.y += dy;
            }
            Item::Shape { path } => path.translate(dx, dy),
            Item::Text { at, .. } => {
                at.x += dx;
                at.y += dy;
            }
        }
    }

    /// The box the item covers, y down: `south_west` holds the smallest x
    /// and y, `north_east` the largest. A glyph without a metadata box
    /// counts as its origin.
    pub fn bounds(&self, font: &SmuflFont) -> BBox {
        let point = |at: Point| BBox {
            south_west: at,
            north_east: at,
        };
        let glyph_box = |glyph: Glyph, at: Point, scale: f32| match font.bbox(glyph) {
            Some(bbox) => BBox {
                south_west: Point::new(
                    at.x + bbox.south_west.x * scale,
                    at.y - bbox.north_east.y * scale,
                ),
                north_east: Point::new(
                    at.x + bbox.north_east.x * scale,
                    at.y - bbox.south_west.y * scale,
                ),
            },
            None => point(at),
        };
        match self {
            Item::Colored { item, .. } => item.bounds(font),
            Item::Glyph { glyph, at } => glyph_box(*glyph, *at, 1.0),
            Item::Scaled { glyph, at, scale } => glyph_box(*glyph, *at, *scale),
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
            Item::Shape { path } => path.bounds().unwrap_or_default(),
            Item::Text {
                text,
                at,
                size,
                style,
                anchor,
            } => {
                let width = text_width(text, *size, *style);
                let left = match anchor {
                    TextAnchor::Start => at.x,
                    TextAnchor::Middle => at.x - width / 2.0,
                    TextAnchor::End => at.x - width,
                };
                let descent = match style {
                    TextStyle::Digits => 0.0,
                    TextStyle::Upright | TextStyle::Italic => TEXT_DESCENT * size,
                };
                BBox {
                    south_west: Point::new(left, at.y - TEXT_CAP_HEIGHT * size),
                    north_east: Point::new(left + width, at.y + descent),
                }
            }
        }
    }
}

/// The height of a digit in a sans-serif font, per unit of font size.
pub(crate) const TEXT_CAP_HEIGHT: f32 = 0.72;

/// How far a serif font's `g` goes below the baseline, per unit of size.
const TEXT_DESCENT: f32 = 0.22;

/// The width of `text` in a font of `size`, estimated. Sans-serif digits
/// are 0.556 of the size in most such fonts (Arial, Helvetica, DejaVu Sans
/// within a few percent), parentheses 0.333; serif letters are Times's,
/// a little wider: "serif" is another font on many systems.
pub(crate) fn text_width(text: &str, size: f32, style: TextStyle) -> f32 {
    let wider = match style {
        TextStyle::Digits => 1.0,
        TextStyle::Upright | TextStyle::Italic => 1.2,
    };
    text.chars()
        .map(|character| match (style, character) {
            (_, control) if control.is_control() => 0.0,
            (TextStyle::Digits, '0'..='9') => 0.556,
            (_, '(' | ')') => 0.333,
            (TextStyle::Digits, _) => 0.6,
            (_, 'i' | 'l' | 't') => 0.278,
            (_, ' ' | '.' | ',') => 0.25,
            (_, 'r' | 's') => 0.39,
            (_, 'm') => 0.722,
            (_, 'P') => 0.611,
            (_, 'M' | 'W') => 0.833,
            (_, 'I') => 0.333,
            (_, 'A'..='Z') => 0.68,
            _ => 0.5,
        })
        .sum::<f32>()
        * size
        * wider
}

impl SystemScene {
    /// The highest and lowest y any of its items reaches (its staves at
    /// least).
    pub fn vertical_extent(&self, font: &SmuflFont) -> (f32, f32) {
        let staves = (
            self.staves.first().map_or(0.0, |staff| staff.top),
            self.staves.last().map_or(4.0, StaffPlace::bottom),
        );
        self.items
            .iter()
            .chain(self.bars.iter().flat_map(|bar| &bar.items))
            .map(|item| item.bounds(font))
            .fold(staves, |(top, bottom), bounds| {
                (
                    top.min(bounds.south_west.y),
                    bottom.max(bounds.north_east.y),
                )
            })
    }
}

#[cfg(all(test, feature = "bravura"))]
mod tests {
    use super::*;
    use crate::smufl::PathCommand;

    #[test]
    fn scaled_glyphs_and_shapes() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let at = Point::new(1.0, 2.0);
        assert_eq!(
            glyph_item(Glyph::NoteheadBlack, at, 1.0),
            Item::Glyph {
                glyph: Glyph::NoteheadBlack,
                at
            }
        );
        let mut small = glyph_item(Glyph::NoteheadBlack, at, 0.5);
        let full = glyph_item(Glyph::NoteheadBlack, at, 1.0).bounds(&font);
        assert!((small.bounds(&font).width() * 2.0 - full.width()).abs() < 0.01);
        small.shift_x(1.0);
        assert!(matches!(small, Item::Scaled { at, .. } if at.x == 2.0));

        let mut path = Path::default();
        path.push(PathCommand::MoveTo(Point::new(0.0, 0.0)));
        path.push(PathCommand::LineTo(Point::new(2.0, 1.0)));
        path.push(PathCommand::Close);
        let mut shape = Item::Shape { path };
        shape.shift_x(3.0);
        let bounds = shape.bounds(&font);
        assert_eq!(bounds.south_west, Point::new(3.0, 0.0));
        assert_eq!(bounds.north_east, Point::new(5.0, 1.0));
        Ok(())
    }
}
