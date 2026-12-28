//! The tab: its lines (broken around the fret numbers), its clef and time
//! signature, the fret numbers, and its rhythm when shown (stems below,
//! through or above it, flat beams, flags, dots, rests).
//!
//! Everything is drawn with the top string at y = 0; the layout moves it
//! under the standard staff once that staff's lowest item is known.

use guitarpro::model::optimized::note::{NoteValue, Notehead};

use super::beams::{TupletSpan, draw_flat_beams, draw_tuplets};
use super::chord::{self, StemPlace, draw_stem};
use super::signs::{self, glyph_width};
use crate::options::{RenderOptions, TAB_LINE_SPACING_RANGE, TabStems};
use crate::prepare::{PlannedNote, PlannedTuplet};
use crate::prepare::{TabPlan, flag_count};
use crate::scene::{
    Item, Rgb, StaffKind, StaffPlace, TEXT_CAP_HEIGHT, TextAnchor, TextStyle, glyph_item,
    text_width,
};
use crate::smufl::{Glyph, Point, SmuflFont};

/// Room on each side of a fret number, where its string line is broken.
const NUMBER_PAD: f32 = 0.12;
/// Space between the staff and the stems below (or above) it.
const STEM_GAP: f32 = 0.6;
/// A stem's length outside the staff.
const STEM_LENGTH: f32 = 2.5;
/// The TAB clef's height, of the staff's.
const CLEF_HEIGHT: f32 = 0.8;

/// The tab's shape and what it shows.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct TabGeometry {
    pub strings: u8,
    pub spacing: f32,
    /// The fret numbers' font size.
    pub size: f32,
    pub rhythm: bool,
    pub stems: TabStems,
}

impl TabGeometry {
    pub(crate) fn new(plan: &TabPlan, options: &RenderOptions) -> Self {
        let spacing = if options.tab_line_spacing.is_finite() {
            options.tab_line_spacing.clamp(
                *TAB_LINE_SPACING_RANGE.start(),
                *TAB_LINE_SPACING_RANGE.end(),
            )
        } else {
            crate::options::DEFAULT_TAB_LINE_SPACING
        };
        TabGeometry {
            strings: plan.strings.max(1),
            spacing,
            size: (spacing * 0.9).max(0.9),
            rhythm: plan.rhythm,
            stems: options.tab_stems,
        }
    }

    /// The y of a string's line (1 = the top one).
    pub(crate) fn string_y(&self, string: u8) -> f32 {
        f32::from(string.clamp(1, self.strings) - 1) * self.spacing
    }

    pub(crate) fn bottom(&self) -> f32 {
        self.string_y(self.strings)
    }

    pub(crate) fn middle(&self) -> f32 {
        self.bottom() / 2.0
    }

    /// The staff with its top line at `top`.
    pub(crate) fn place(&self, top: f32) -> StaffPlace {
        StaffPlace {
            track: 0,
            kind: StaffKind::Tab,
            top,
            lines: self.strings,
            spacing: self.spacing,
        }
    }
}

/// A piece of a string line left out behind a fret number.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct LineGap {
    pub string: u8,
    pub from: f32,
    pub to: f32,
}

/// The string lines from `from` to `to`, broken at `gaps`, moved down by
/// `top`.
pub(crate) fn string_lines(
    font: &SmuflFont,
    geometry: &TabGeometry,
    (from, to): (f32, f32),
    gaps: &[LineGap],
    top: f32,
    items: &mut Vec<Item>,
) {
    let thickness = font.engraving_defaults().staff_line_thickness;
    for string in 1..=geometry.strings {
        let y = top + geometry.string_y(string);
        let mut pieces: Vec<(f32, f32)> = gaps
            .iter()
            .filter(|gap| gap.string == string)
            .map(|gap| (gap.from, gap.to))
            .collect();
        pieces.sort_by(|first, second| first.0.total_cmp(&second.0));
        let mut cursor = from;
        for (gap_from, gap_to) in pieces {
            if gap_from > cursor {
                items.push(Item::Line {
                    from: Point::new(cursor, y),
                    to: Point::new(gap_from.min(to), y),
                    thickness,
                });
            }
            cursor = cursor.max(gap_to);
        }
        if cursor < to {
            items.push(Item::Line {
                from: Point::new(cursor, y),
                to: Point::new(to, y),
                thickness,
            });
        }
    }
}

/// The TAB clef, filling most of the staff's height.
pub(crate) fn clef(font: &SmuflFont, geometry: &TabGeometry, x: f32, items: &mut Vec<Item>) -> f32 {
    let glyph = if geometry.strings <= 4 {
        Glyph::N4stringTabClef
    } else {
        Glyph::N6stringTabClef
    };
    let height = font
        .bbox(glyph)
        .map_or(0.0, |bbox| bbox.north_east.y - bbox.south_west.y);
    let scale = if height > 0.0 && geometry.strings > 1 {
        (geometry.bottom() * CLEF_HEIGHT / height).clamp(0.4, 2.0)
    } else {
        1.0
    };
    items.push(glyph_item(glyph, Point::new(x, geometry.middle()), scale));
    glyph_width(font, glyph, 1.6) * scale
}

/// A time signature centred on the staff.
pub(crate) fn time(
    font: &SmuflFont,
    geometry: &TabGeometry,
    time: guitarpro::model::optimized::metadata::TimeSignature,
    x: f32,
    items: &mut Vec<Item>,
) -> f32 {
    signs::time_at(font, time, x, geometry.middle(), items)
}

/// A fret number to draw: its string and its text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Number {
    pub string: u8,
    pub text: String,
    pub color: Option<Rgb>,
}

impl From<(u8, String)> for Number {
    fn from((string, text): (u8, String)) -> Self {
        Number {
            string,
            text,
            color: None,
        }
    }
}

impl From<(u8, String, Option<Rgb>)> for Number {
    fn from((string, text, color): (u8, String, Option<Rgb>)) -> Self {
        Number {
            string,
            text,
            color,
        }
    }
}

/// A fret as the tab writes it: a dead note's cross, a harmonic in angle
/// brackets, a ghost or tied note in parentheses.
pub(crate) fn fret_text(note: &PlannedNote, fret: u8, tied: bool) -> String {
    let text = if note.head == Notehead::X {
        "x".to_string()
    } else if note.marks.harmonic.is_some() {
        format!("<{fret}>")
    } else {
        fret.to_string()
    };
    if tied || note.marks.ghost {
        format!("({text})")
    } else {
        text
    }
}

/// The fret numbers of a column, one per string (the first wins).
pub(crate) fn numbers(frets: impl IntoIterator<Item = impl Into<Number>>) -> Vec<Number> {
    let mut numbers: Vec<Number> = Vec::new();
    for new in frets.into_iter().map(Into::into) {
        if !numbers.iter().any(|number| number.string == new.string) {
            numbers.push(new);
        }
    }
    numbers
}

/// How far the numbers reach on each side of their centre.
pub(crate) fn numbers_half_width(geometry: &TabGeometry, numbers: &[Number]) -> f32 {
    numbers
        .iter()
        .map(|number| text_width(&number.text, geometry.size, TextStyle::Digits) / 2.0 + NUMBER_PAD)
        .fold(0.0_f32, f32::max)
}

/// Draws fret numbers centred on `x`, and notes where their lines break.
pub(crate) fn draw_numbers(
    geometry: &TabGeometry,
    numbers: &[Number],
    x: f32,
    items: &mut Vec<Item>,
    gaps: &mut Vec<LineGap>,
) {
    for number in numbers {
        let y = geometry.string_y(number.string);
        let half = text_width(&number.text, geometry.size, TextStyle::Digits) / 2.0;
        let text = Item::Text {
            text: number.text.clone(),
            at: Point::new(x, y + TEXT_CAP_HEIGHT * geometry.size / 2.0),
            size: geometry.size,
            style: TextStyle::Digits,
            anchor: TextAnchor::Middle,
        };
        items.push(text.colored(number.color));
        gaps.push(LineGap {
            string: number.string,
            from: x - half - NUMBER_PAD,
            to: x + half + NUMBER_PAD,
        });
    }
}

/// The y below (or above) which the lowest drawn number ends.
fn lowest_number(geometry: &TabGeometry, numbers: &[Number]) -> Option<f32> {
    numbers
        .iter()
        .map(|number| geometry.string_y(number.string))
        .reduce(f32::max)
        .map(|y| y + TEXT_CAP_HEIGHT * geometry.size / 2.0 + NUMBER_PAD)
}

/// Where a beat's stem starts and ends: up for stems above the staff.
/// Half notes have the outer half; whole notes none.
pub(crate) fn stem(
    font: &SmuflFont,
    geometry: &TabGeometry,
    value: NoteValue,
    x: f32,
    numbers: &[Number],
) -> Option<StemPlace> {
    if value == NoteValue::Whole {
        return None;
    }
    let up = geometry.stems == TabStems::Above;
    let (near, tip) = if up {
        let near = -STEM_GAP;
        (near, near - STEM_LENGTH)
    } else {
        let near = geometry.bottom() + STEM_GAP;
        (near, near + STEM_LENGTH)
    };
    let start = match (value, geometry.stems) {
        (NoteValue::Half, _) => (near + tip) / 2.0,
        (_, TabStems::Through) => lowest_number(geometry, numbers).map_or(near, |y| y.min(near)),
        _ => near,
    };
    Some(StemPlace {
        x,
        up,
        start,
        far: start,
        tip,
        flags: flag_count(value),
        thickness: font.engraving_defaults().stem_thickness,
        scale: 1.0,
    })
}

/// A beat of the tab's rhythm, placed.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct RhythmBeat {
    pub stem: Option<StemPlace>,
    pub dots: u8,
    /// Its horizontal extent, for tuplet brackets.
    pub left: f32,
    pub right: f32,
}

/// A rest centred on the staff at `x`, as the standard staff draws it
/// around its middle line.
pub(crate) fn rest(
    font: &SmuflFont,
    geometry: &TabGeometry,
    value: NoteValue,
    dots: u8,
) -> chord::ChordLayout {
    let mut layout = chord::rest(font, value, dots, 0.0);
    let hang = if value == NoteValue::Whole {
        // Hung from the line above the middle.
        geometry.string_y(geometry.strings.div_ceil(2)) - 1.0
    } else {
        geometry.middle() - 2.0
    };
    for item in &mut layout.items {
        item.shift(0.0, hang);
    }
    layout
}

/// Draws the rhythm of one voice: stems with flags and dots, flat beams over
/// `beams` (beat indices), tuplet numbers over `tuplets`.
pub(crate) fn draw_rhythm(
    font: &SmuflFont,
    geometry: &TabGeometry,
    beats: &[Option<RhythmBeat>],
    beams: &[Vec<usize>],
    tuplets: &[PlannedTuplet],
    items: &mut Vec<Item>,
) {
    let mut beamed = vec![false; beats.len()];
    for group in beams {
        let stems: Vec<StemPlace> = group
            .iter()
            .filter_map(|index| beats.get(*index).copied().flatten())
            .filter_map(|beat| beat.stem)
            .collect();
        let Some(first) = stems.first() else {
            continue;
        };
        draw_flat_beams(font, &stems, first.tip, items);
        for index in group {
            if let Some(slot) = beamed.get_mut(*index) {
                *slot = true;
            }
        }
    }
    let dot_step = glyph_width(font, Glyph::AugmentationDot, 0.4) + 0.25;
    for (beat, is_beamed) in beats.iter().zip(&beamed) {
        let Some(beat) = beat else {
            continue;
        };
        let Some(stem) = beat.stem else {
            continue;
        };
        if !is_beamed {
            draw_stem(font, &stem, stem.tip, true, items);
        }
        // Dots beside the stem, near its tip.
        let toward_start = if stem.up { 0.6 } else { -0.6 };
        for dot in 0..beat.dots {
            items.push(Item::Glyph {
                glyph: Glyph::AugmentationDot,
                at: Point::new(
                    stem.x + 0.3 + f32::from(dot) * dot_step,
                    stem.tip + toward_start,
                ),
            });
        }
    }
    let mut spans: Vec<Option<TupletSpan>> = beats
        .iter()
        .map(|beat| {
            beat.map(|beat| {
                let (top, bottom) = beat
                    .stem
                    .map_or((geometry.middle() - 1.0, geometry.middle() + 1.0), |stem| {
                        (stem.start.min(stem.tip), stem.start.max(stem.tip))
                    });
                TupletSpan {
                    left: beat.left,
                    right: beat.right,
                    top,
                    bottom,
                }
            })
        })
        .collect();
    let above = geometry.stems == TabStems::Above;
    draw_tuplets(font, tuplets, beams, &mut spans, &|_| above, items);
}

#[cfg(all(test, feature = "bravura"))]
mod tests {
    use super::*;

    fn geometry(stems: TabStems) -> TabGeometry {
        TabGeometry::new(
            &TabPlan {
                strings: 6,
                rhythm: true,
            },
            &RenderOptions {
                tab_stems: stems,
                ..RenderOptions::default()
            },
        )
    }

    #[test]
    fn strings_from_the_top() {
        let tab = geometry(TabStems::Below);
        assert_eq!(tab.string_y(1), 0.0);
        assert_eq!(tab.string_y(6), 7.5);
        assert_eq!(tab.string_y(9), 7.5);
        assert_eq!(tab.middle(), 3.75);
        assert_eq!(tab.place(10.0).bottom(), 17.5);
        // Spacing kept in its range.
        let wide = TabGeometry::new(
            &TabPlan {
                strings: 4,
                rhythm: false,
            },
            &RenderOptions {
                tab_line_spacing: 9.0,
                ..RenderOptions::default()
            },
        );
        assert_eq!(wide.spacing, 3.0);
        let broken = TabGeometry::new(
            &TabPlan {
                strings: 4,
                rhythm: false,
            },
            &RenderOptions {
                tab_line_spacing: f32::NAN,
                ..RenderOptions::default()
            },
        );
        assert_eq!(broken.spacing, 1.5);
    }

    #[test]
    fn numbers_one_per_string() {
        let numbers = numbers([
            (1, "3".to_string()),
            (1, "5".to_string()),
            (2, "(12)".to_string()),
        ]);
        assert_eq!(
            numbers,
            vec![
                Number {
                    string: 1,
                    text: "3".to_string(),
                    color: None,
                },
                Number {
                    string: 2,
                    text: "(12)".to_string(),
                    color: None,
                }
            ]
        );
        let tab = geometry(TabStems::Below);
        assert!(numbers_half_width(&tab, &numbers) > numbers_half_width(&tab, &numbers[..1]));
        let mut items = Vec::new();
        let mut gaps = Vec::new();
        draw_numbers(&tab, &numbers, 5.0, &mut items, &mut gaps);
        assert_eq!(items.len(), 2);
        assert_eq!(gaps.len(), 2);
        assert!(gaps[0].from < 5.0 && gaps[0].to > 5.0);
    }

    #[test]
    fn lines_break_at_gaps() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let tab = geometry(TabStems::Below);
        let gaps = [
            LineGap {
                string: 2,
                from: 3.0,
                to: 4.0,
            },
            LineGap {
                string: 2,
                from: 1.0,
                to: 2.0,
            },
            LineGap {
                string: 3,
                from: 9.0,
                to: 11.0,
            },
        ];
        let mut items = Vec::new();
        string_lines(&font, &tab, (0.0, 10.0), &gaps, 20.0, &mut items);
        // Strings 1, 4, 5, 6 whole; string 2 in three pieces; string 3 in one.
        assert_eq!(items.len(), 4 + 3 + 1);
        assert!(items.iter().all(|item| {
            let bounds = item.bounds(&font);
            bounds.south_west.y >= 19.9 && bounds.north_east.y <= 27.6
        }));
        Ok(())
    }

    #[test]
    fn stems_by_placement() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let numbers = vec![Number {
            string: 2,
            text: "5".to_string(),
            color: None,
        }];
        let below = geometry(TabStems::Below);
        let stem_below = stem(&font, &below, NoteValue::Quarter, 1.0, &numbers);
        assert!(stem_below.is_some_and(|stem| !stem.up && stem.start > 7.5 && stem.tip > 10.0));
        let half = stem(&font, &below, NoteValue::Half, 1.0, &numbers);
        assert!(half.is_some_and(|stem| stem.start > 8.1 + 1.0));
        assert_eq!(stem(&font, &below, NoteValue::Whole, 1.0, &numbers), None);
        let through = geometry(TabStems::Through);
        let stem_through = stem(&font, &through, NoteValue::Eighth, 1.0, &numbers);
        assert!(stem_through.is_some_and(|stem| stem.start < 3.0 && stem.flags == 1));
        // Without numbers (all tied): from the bottom line.
        let bare = stem(&font, &through, NoteValue::Eighth, 1.0, &[]);
        assert!(bare.is_some_and(|stem| stem.start > 7.5));
        let above = geometry(TabStems::Above);
        let stem_above = stem(&font, &above, NoteValue::Quarter, 1.0, &numbers);
        assert!(stem_above.is_some_and(|stem| stem.up && stem.tip < -2.0));
        Ok(())
    }

    #[test]
    fn rhythm_beams_flags_dots_tuplets() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let tab = geometry(TabStems::Below);
        let beat = |x: f32, value: NoteValue, dots: u8| {
            Some(RhythmBeat {
                stem: stem(&font, &tab, value, x, &[]),
                dots,
                left: x - 0.5,
                right: x + 0.5,
            })
        };
        let beats = vec![
            beat(0.0, NoteValue::Eighth, 0),
            beat(2.0, NoteValue::Eighth, 0),
            beat(4.0, NoteValue::Eighth, 0),
            beat(6.0, NoteValue::Eighth, 1),
            None,
        ];
        let mut items = Vec::new();
        draw_rhythm(
            &font,
            &tab,
            &beats,
            &[vec![0, 1, 2]],
            &[PlannedTuplet::plain(3, 2, vec![0, 1, 2])],
            &mut items,
        );
        let flags = items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Item::Glyph {
                        glyph: Glyph::Flag8thDown,
                        ..
                    }
                )
            })
            .count();
        let beams = items
            .iter()
            .filter(|item| matches!(item, Item::Shape { .. }))
            .count();
        let dots = items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Item::Glyph {
                        glyph: Glyph::AugmentationDot,
                        ..
                    }
                )
            })
            .count();
        let digits = items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Item::Glyph {
                        glyph: Glyph::Tuplet3,
                        ..
                    }
                )
            })
            .count();
        assert_eq!((flags, beams, dots, digits), (1, 1, 1, 1));
        Ok(())
    }

    #[test]
    fn clef_and_rests_fit_the_staff() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let tab = geometry(TabStems::Below);
        let mut items = Vec::new();
        assert!(clef(&font, &tab, 0.0, &mut items) > 1.0);
        let bounds = items[0].bounds(&font);
        assert!(bounds.south_west.y > 0.0 && bounds.north_east.y < 7.5);
        let four = TabGeometry { strings: 4, ..tab };
        items.clear();
        clef(&font, &four, 0.0, &mut items);
        assert!(matches!(
            items[0],
            Item::Scaled {
                glyph: Glyph::N4stringTabClef,
                ..
            }
        ));
        let quarter = rest(&font, &tab, NoteValue::Quarter, 0);
        let bounds = quarter.items[0].bounds(&font);
        assert!((bounds.south_west.y + bounds.north_east.y) / 2.0 - 3.75 < 0.5);
        let whole = rest(&font, &tab, NoteValue::Whole, 0);
        assert!(matches!(whole.items[0], Item::Glyph { at, .. } if at.y == 3.0));
        let mut time_items = Vec::new();
        let signature = guitarpro::model::optimized::metadata::TimeSignature {
            numerator: 3,
            denominator: 4,
        };
        assert!(time(&font, &tab, signature, 0.0, &mut time_items) > 0.0);
        assert!(matches!(time_items[0], Item::Glyph { at, .. } if at.y == 2.75));
        Ok(())
    }
}
