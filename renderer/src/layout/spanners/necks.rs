//! Scales' neck diagrams over a system: a row of strings to the twelfth
//! fret, the scale's notes dotted and its roots ringed.

use super::Canvas;
use super::guitar::Stage;
use crate::prepare::{NECK_FRETS, Neck};
use crate::scene::{TextStyle, text_width};
use crate::smufl::{Glyph, Point};

const FRET_STEP: f32 = 2.0;
const STRING_STEP: f32 = 1.1;
const DOT_SIZE: f32 = 0.75;
const RING_SIZE: f32 = 1.25;
const LINE: f32 = 0.08;
const NUT: f32 = 0.25;
/// Room left of the nut for the open strings' dots.
const OPEN_ROOM: f32 = 1.3;
const TITLE_SIZE: f32 = 1.6;
const TITLE_ROOM: f32 = 2.2;
const NUMBER_SIZE: f32 = 1.2;
const NUMBER_ROOM: f32 = 1.7;
/// Between two diagrams, and between two rows of them.
const GAP: f32 = 2.0;
const ROW_GAP: f32 = 0.8;
/// Between the music and the diagrams under them.
const CLEARANCE: f32 = 0.6;

const WIDTH: f32 = OPEN_ROOM + NECK_FRETS as f32 * FRET_STEP;

fn height(neck: &Neck) -> f32 {
    TITLE_ROOM + f32::from(neck.strings.saturating_sub(1)) * STRING_STEP + NUMBER_ROOM
}

impl Stage<'_> {
    /// The diagrams of each beat that has some, side by side, wrapped to the
    /// system.
    pub(super) fn necks(&self, canvas: &mut Canvas) {
        for (offset, _, place, beat) in self.beats() {
            let necks = &beat.extras.necks;
            if necks.is_empty() {
                continue;
            }
            // How many fit side by side.
            let columns = (((self.width + GAP) / (WIDTH + GAP)) as usize).clamp(1, necks.len());
            let row_width = columns as f32 * (WIDTH + GAP) - GAP;
            let left = self.within(place.left, row_width);
            let row_height = necks.iter().map(height).fold(0.0, f32::max) + ROW_GAP;
            let rows = necks.len().div_ceil(columns);
            let bottom = canvas.edge(left, left + row_width, true) - CLEARANCE;
            let top = bottom - rows as f32 * row_height + ROW_GAP;
            for (index, neck) in necks.iter().enumerate() {
                let at = Point::new(
                    left + (index % columns) as f32 * (WIDTH + GAP),
                    top + (index / columns) as f32 * row_height,
                );
                self.neck(canvas, offset, neck, at);
            }
        }
    }

    /// One diagram, its top left corner `at`.
    fn neck(&self, canvas: &mut Canvas, bar: usize, neck: &Neck, at: Point) {
        let font = self.font;
        let nut = at.x + OPEN_ROOM;
        let end = nut + f32::from(NECK_FRETS) * FRET_STEP;
        let first = at.y + TITLE_ROOM;
        let strings = neck.strings.saturating_sub(1);
        let last = first + f32::from(strings) * STRING_STEP;
        // The lowest string at the bottom, as on the tab.
        let string_y = |string: u8| last - f32::from(string) * STRING_STEP;

        let title = (neck.title.as_str(), TITLE_SIZE, TextStyle::Upright);
        self.print(canvas, bar, title, Point::new(nut, at.y + TITLE_SIZE));
        for string in 0..neck.strings {
            let y = string_y(string);
            canvas.line(font, bar, Point::new(nut, y), Point::new(end, y), LINE);
        }
        for fret in 0..=NECK_FRETS {
            let x = nut + f32::from(fret) * FRET_STEP;
            let thickness = if fret == 0 { NUT } else { LINE };
            canvas.line(
                font,
                bar,
                Point::new(x, first),
                Point::new(x, last),
                thickness,
            );
        }
        for &(string, fret, root) in &neck.dots {
            let x = match fret {
                0 => nut - OPEN_ROOM / 2.0,
                fret => nut + (f32::from(fret) - 0.5) * FRET_STEP,
            };
            let centre = Point::new(x, string_y(string));
            let mut mark = |glyph: Glyph, size: f32| {
                let bounds = font.bbox(glyph).unwrap_or_default();
                let scale = size / bounds.width().max(0.1);
                canvas.draw(font, bar, self.centred(glyph, centre, scale));
            };
            mark(Glyph::FretboardFilledCircle, DOT_SIZE);
            if root {
                mark(Glyph::FretboardO, RING_SIZE);
            }
        }
        for fret in [3, 5, 7, 9, 12_u8] {
            let number = fret.to_string();
            let width = text_width(&number, NUMBER_SIZE, TextStyle::Digits);
            let x = nut + (f32::from(fret) - 0.5) * FRET_STEP - width / 2.0;
            let text = (number.as_str(), NUMBER_SIZE, TextStyle::Digits);
            self.print(canvas, bar, text, Point::new(x, last + NUMBER_ROOM));
        }
    }
}
