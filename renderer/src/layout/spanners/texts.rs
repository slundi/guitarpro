//! Words around a system: chords and their diagrams, texts, lyrics, tempo
//! marks, sections and jumps.

use std::collections::HashMap;

use guitarpro::model::optimized::timeline::JumpKind;

use super::guitar::Stage;
use super::{CLEARANCE, Canvas, EDGE_GAP, HEAD_WIDTH, dynamic_widths};
use crate::prepare::{Diagram, LineKind, PlannedChord, Position, StaffPlan, Syllable};
use crate::scene::{Item, TEXT_CAP_HEIGHT, TextAnchor, TextStyle, glyph_item, text_width};
use crate::smufl::{Glyph, Point, SmuflFont};

const CHORD_SIZE: f32 = 1.9;
const WORDS_SIZE: f32 = 1.7;
const LYRIC_SIZE: f32 = 1.7;
const TEMPO_SIZE: f32 = 1.7;
const SECTION_SIZE: f32 = 1.8;
/// Room around a section's name in its box.
const SECTION_PAD: f32 = 0.35;
/// The size of a tempo mark's note.
const TEMPO_NOTE_SCALE: f32 = 0.6;
/// Between verses, from baseline to baseline.
const VERSE_STEP: f32 = 2.0;
/// The farthest apart two hyphens of a word are.
const HYPHEN_STEP: f32 = 8.0;
const HYPHEN_LENGTH: f32 = 0.6;
/// A chord diagram: between strings, between frets, its dots.
const STRING_STEP: f32 = 0.6;
const FRET_STEP: f32 = 0.75;
const FRETS_SHOWN: u8 = 4;
const DOT_SIZE: f32 = 0.5;
const LINE: f32 = 0.08;
const NUT: f32 = 0.25;
const FRET_NUMBER_SIZE: f32 = 1.1;

impl Diagram {
    fn width(&self) -> f32 {
        (self.frets.len().saturating_sub(1)) as f32 * STRING_STEP
    }

    /// How many frets it shows.
    fn rows(&self) -> u8 {
        let highest = self.frets.iter().flatten().copied().max().unwrap_or(0);
        (highest + 1).saturating_sub(self.first).max(FRETS_SHOWN)
    }

    /// The number of its first fret, when it isn't the nut.
    fn label(&self) -> Option<String> {
        (self.first > 1).then(|| self.first.to_string())
    }
}

fn chord_width(chord: &PlannedChord) -> f32 {
    let name = text_width(&chord.name, CHORD_SIZE, TextStyle::Upright);
    let diagram = chord.diagram.as_ref().map_or(0.0, |diagram| {
        let label = diagram.label().map_or(0.0, |label| {
            text_width(&label, FRET_NUMBER_SIZE, TextStyle::Digits) + 0.4
        });
        // The number's room on both sides: it's centred.
        diagram.width() + DOT_SIZE + 2.0 * label
    });
    name.max(diagram)
}

/// How wide the marks of a plan bar are, by time, for each row of marks
/// centred on their beats: dynamics, and each track's chords, harmonics and
/// verses.
pub(in crate::layout) fn row_widths(
    font: &SmuflFont,
    plans: &[StaffPlan],
    bar: usize,
) -> Vec<HashMap<u32, f32>> {
    use crate::prepare::BarContent;
    let mut rows = vec![dynamic_widths(font, plans, bar)];
    for plan in plans {
        let mut chords: HashMap<u32, f32> = HashMap::new();
        if let Some(BarContent::Voices(voices)) = plan.bars.get(bar).map(|bar| &bar.content) {
            for beat in voices.iter().flat_map(|voice| &voice.beats) {
                if let Some(chord) = &beat.extras.chord {
                    let slot = chords.entry(beat.onset).or_default();
                    *slot = slot.max(chord_width(chord));
                }
            }
        }
        rows.push(chords);
        // "N.H." and the like, where they start.
        let labels = plan.spanners.lines.iter().filter_map(|(kind, stretch)| {
            let LineKind::Harmonic(harmonic) = kind else {
                return None;
            };
            let at = stretch.start.filter(|at| at.bar == bar)?;
            let width = text_width(harmonic.label(), super::TEXT_SIZE, TextStyle::Italic);
            Some((at.tick, width))
        });
        rows.push(labels.collect());
        for verse in &plan.lyrics {
            let first = verse.partition_point(|syllable| syllable.at.bar < bar);
            let here = verse[first..]
                .iter()
                .take_while(|syllable| syllable.at.bar == bar);
            rows.push(
                here.map(|syllable| (syllable.at.tick, syllable_width(syllable)))
                    .collect(),
            );
        }
    }
    rows.retain(|row| !row.is_empty());
    rows
}

fn syllable_width(syllable: &Syllable) -> f32 {
    let hyphen = if syllable.hyphen { HYPHEN_LENGTH } else { 0.0 };
    text_width(&syllable.text, LYRIC_SIZE, TextStyle::Upright) + hyphen
}

impl Stage<'_> {
    /// Where a time is in the system: the bar in it, and the x of a
    /// notehead's left edge.
    fn at(&self, at: Position) -> Option<(usize, f32)> {
        let offset = at.bar.checked_sub(self.first)?;
        Some((offset, self.bars.get(offset)?.x_at(at.tick)))
    }

    /// A text's left edge, kept in the system.
    pub(super) fn within(&self, left: f32, width: f32) -> f32 {
        left.min(self.width - width).max(0.0)
    }

    pub(super) fn print(
        &self,
        canvas: &mut Canvas,
        bar: usize,
        (text, size, style): (&str, f32, TextStyle),
        at: Point,
    ) {
        let item = Item::Text {
            text: text.to_string(),
            at,
            size,
            style,
            anchor: TextAnchor::Start,
        };
        canvas.draw(self.font, bar, item);
    }

    /// Chord names, all as high in a system, each over its diagram.
    pub(super) fn chords(&self, canvas: &mut Canvas) {
        let mut chords: Vec<(usize, f32, &PlannedChord)> = Vec::new();
        for (offset, _, place, beat) in self.beats() {
            if let Some(chord) = &beat.extras.chord {
                let middle =
                    place.left.min(place.tab.map_or(place.left, |tab| tab.0)) + HEAD_WIDTH / 2.0;
                chords.push((offset, middle, chord));
            }
        }
        // The diagrams' lowest line, as high as the highest needs.
        let bottom = chords
            .iter()
            .map(|(_, middle, chord)| {
                let half = chord_width(chord) / 2.0;
                canvas.edge(middle - half, middle + half, true)
            })
            .fold(f32::INFINITY, f32::min)
            - CLEARANCE;
        let tallest = chords
            .iter()
            .filter_map(|(_, _, chord)| chord.diagram.as_ref())
            .map(|diagram| f32::from(diagram.rows()) * FRET_STEP + 1.0)
            .fold(0.0, f32::max);
        for (offset, middle, chord) in chords {
            if let Some(diagram) = &chord.diagram {
                self.diagram(canvas, offset, diagram, middle, bottom - tallest + 1.0);
            }
            let width = text_width(&chord.name, CHORD_SIZE, TextStyle::Upright);
            let left = self.within(middle - width / 2.0, width);
            let gap = if tallest > 0.0 { 0.3 } else { 0.0 };
            let at = Point::new(left, bottom - tallest - gap);
            let text = (chord.name.as_str(), CHORD_SIZE, TextStyle::Upright);
            self.print(canvas, offset, text, at);
        }
    }

    /// A chord's grid, its nut at `top`, centred on `middle`.
    fn diagram(&self, canvas: &mut Canvas, bar: usize, diagram: &Diagram, middle: f32, top: f32) {
        let font = self.font;
        let width = diagram.width();
        let left = self
            .within(middle - width / 2.0, width + DOT_SIZE)
            .max(DOT_SIZE);
        let rows = diagram.rows();
        let bottom = top + f32::from(rows) * FRET_STEP;
        let string_x = |string: usize| left + string as f32 * STRING_STEP;
        for string in 0..diagram.frets.len() {
            let x = string_x(string);
            canvas.line(font, bar, Point::new(x, top), Point::new(x, bottom), LINE);
        }
        for row in 0..=rows {
            let y = top + f32::from(row) * FRET_STEP;
            let thickness = if row == 0 && diagram.first == 1 {
                NUT
            } else {
                LINE
            };
            let (from, to) = (left - LINE / 2.0, left + width + LINE / 2.0);
            canvas.line(font, bar, Point::new(from, y), Point::new(to, y), thickness);
        }
        let fret_y = |fret: u8| top + (f32::from(fret - diagram.first) + 0.5) * FRET_STEP;
        for (fret, from, to) in &diagram.barres {
            if *fret >= diagram.first && *to < diagram.frets.len() {
                let y = fret_y(*fret);
                let (from, to) = (string_x(*from), string_x(*to));
                canvas.line(font, bar, Point::new(from, y), Point::new(to, y), 0.3);
            }
        }
        for (string, fret) in diagram.frets.iter().enumerate() {
            let x = string_x(string);
            let (glyph, y, size) = match fret {
                None => (Glyph::FretboardX, top - 0.5, 0.42),
                Some(0) => (Glyph::FretboardO, top - 0.5, 0.42),
                Some(fret) if *fret >= diagram.first => {
                    (Glyph::FretboardFilledCircle, fret_y(*fret), DOT_SIZE)
                }
                Some(_) => continue,
            };
            let bounds = font.bbox(glyph).unwrap_or_default();
            let scale = size / bounds.width().max(0.1);
            canvas.draw(font, bar, self.centred(glyph, Point::new(x, y), scale));
        }
        if let Some(label) = diagram.label() {
            let at = Point::new(
                left + width + 0.4,
                fret_y(diagram.first) + TEXT_CAP_HEIGHT * FRET_NUMBER_SIZE / 2.0,
            );
            let text = (label.as_str(), FRET_NUMBER_SIZE, TextStyle::Digits);
            self.print(canvas, bar, text, at);
        }
    }

    /// The beats' texts, over the staff and under it.
    pub(super) fn words(&self, canvas: &mut Canvas) {
        for (offset, _, place, beat) in self.beats() {
            for (texts, above) in [(&beat.extras.above, true), (&beat.extras.below, false)] {
                for text in texts {
                    let width = text_width(text, WORDS_SIZE, TextStyle::Italic);
                    let left = self.within(place.left, width);
                    let edge = canvas.edge(left, left + width, above);
                    let y = if above {
                        edge - CLEARANCE - 0.2 * WORDS_SIZE
                    } else {
                        edge + CLEARANCE + TEXT_CAP_HEIGHT * WORDS_SIZE
                    };
                    let text = (text.as_str(), WORDS_SIZE, TextStyle::Italic);
                    self.print(canvas, offset, text, Point::new(left, y));
                }
            }
        }
    }

    /// The verses under the staff, one under the other.
    pub(super) fn lyrics(&self, canvas: &mut Canvas) {
        /// A syllable's bar, edges and itself.
        type Sung<'verse> = (usize, f32, f32, &'verse Syllable);
        let mut baseline: Option<f32> = None;
        for verse in &self.plan.lyrics {
            let sung: Vec<Sung> = verse
                .iter()
                .filter_map(|syllable| {
                    let (bar, x) = self.at(syllable.at)?;
                    let width = text_width(&syllable.text, LYRIC_SIZE, TextStyle::Upright);
                    let left = self.within(x + (HEAD_WIDTH - width) / 2.0, width);
                    Some((bar, left, left + width, syllable))
                })
                .collect();
            let edge = sung
                .iter()
                .map(|(_, left, right, _)| canvas.edge(*left, *right, false))
                .fold(f32::NEG_INFINITY, f32::max);
            if !edge.is_finite() {
                // Not in this system: its place stays free.
                baseline = baseline.map(|above| above + VERSE_STEP);
                continue;
            }
            let own = edge + CLEARANCE + TEXT_CAP_HEIGHT * LYRIC_SIZE;
            let y = baseline.map_or(own, |above| own.max(above + VERSE_STEP));
            baseline = Some(y);
            for (index, (bar, left, right, syllable)) in sung.iter().enumerate() {
                let text = (syllable.text.as_str(), LYRIC_SIZE, TextStyle::Upright);
                self.print(canvas, *bar, text, Point::new(*left, y));
                let next = sung
                    .get(index + 1)
                    .map_or(self.width, |(_, left, ..)| *left);
                if syllable.hyphen {
                    self.hyphens(canvas, *bar, (*right, next), y - 0.25 * LYRIC_SIZE);
                } else if syllable.extend {
                    let end = match sung.get(index + 1) {
                        Some(_) => next - 0.5,
                        None => self.bars.get(*bar).map_or(next, |bar| bar.end - EDGE_GAP),
                    };
                    let from = right + 0.2;
                    if end > from + 0.5 {
                        let (from, to) = (Point::new(from, y), Point::new(end, y));
                        canvas.line(self.font, *bar, from, to, LINE);
                    }
                }
            }
        }
    }

    /// Hyphens evenly between two syllables.
    fn hyphens(&self, canvas: &mut Canvas, bar: usize, (from, to): (f32, f32), y: f32) {
        let room = to - from;
        if room < 0.3 {
            return;
        }
        let count = (room / HYPHEN_STEP).ceil().max(1.0) as u32;
        let length = HYPHEN_LENGTH.min(room * 0.8);
        for index in 0..count {
            let x = from + room * (index as f32 + 0.5) / count as f32;
            let (left, right) = (x - length / 2.0, x + length / 2.0);
            canvas.line(
                self.font,
                bar,
                Point::new(left, y),
                Point::new(right, y),
                0.12,
            );
        }
    }

    /// Tempo marks, segno and coda signs, jumps and section names, from the
    /// staff outwards.
    pub(super) fn headings(&self, canvas: &mut Canvas) {
        let headings = &self.plan.headings;
        for tempo in &headings.tempos {
            if let Some((bar, x)) = self.at(tempo.at) {
                self.tempo(canvas, bar, x, tempo);
            }
        }
        for (bar, kind) in &headings.signs {
            let Some(offset) = bar.checked_sub(self.first) else {
                continue;
            };
            let Some(places) = self.bars.get(offset) else {
                continue;
            };
            let glyph = if *kind == JumpKind::Segno {
                Glyph::Segno
            } else {
                Glyph::Coda
            };
            let bounds = self.font.bbox(glyph).unwrap_or_default();
            let x = places.start + bounds.width() / 2.0;
            self.stack(canvas, offset, glyph, x, true);
        }
        for (bar, text) in &headings.jumps {
            let Some(offset) = bar.checked_sub(self.first) else {
                continue;
            };
            let Some(places) = self.bars.get(offset) else {
                continue;
            };
            let width = text_width(text, WORDS_SIZE, TextStyle::Italic);
            let left = (places.end - width).max(0.0);
            let y = canvas.edge(left, left + width, true) - CLEARANCE;
            let text = (*text, WORDS_SIZE, TextStyle::Italic);
            self.print(canvas, offset, text, Point::new(left, y));
        }
        for (at, name) in &headings.sections {
            if let Some((bar, x)) = self.at(*at) {
                // A bar's section starts with the bar.
                let start = self.bars.get(bar).map_or(x, |bar| bar.start);
                self.section(canvas, bar, if at.tick == 0 { start } else { x }, name);
            }
        }
    }

    /// "♩ = 120".
    fn tempo(&self, canvas: &mut Canvas, bar: usize, x: f32, tempo: &crate::prepare::TempoMark) {
        let glyph = Self::beat_unit(tempo.unit);
        let bounds = self.font.bbox(glyph).unwrap_or_default();
        let bpm = (tempo.bpm * 100.0).round() / 100.0;
        let text = format!("= {bpm}");
        let note = bounds.north_east.x * TEMPO_NOTE_SCALE;
        let dot = 0.45;
        let dots = f32::from(tempo.dots) * dot;
        let words = text_width(&text, TEMPO_SIZE, TextStyle::Upright);
        let width = note + dots + 0.4 + words;
        let left = self.within(x, width);
        let drop = (-bounds.south_west.y * TEMPO_NOTE_SCALE).max(0.0);
        let y = canvas.edge(left, left + width, true) - CLEARANCE - drop;
        let at = Point::new(left, y);
        canvas.draw(self.font, bar, glyph_item(glyph, at, TEMPO_NOTE_SCALE));
        for index in 0..tempo.dots {
            let at = Point::new(left + note + 0.15 + f32::from(index) * dot, y);
            let item = glyph_item(Glyph::MetAugmentationDot, at, TEMPO_NOTE_SCALE);
            canvas.draw(self.font, bar, item);
        }
        let at = Point::new(left + note + dots + 0.4, y);
        self.print(canvas, bar, (&text, TEMPO_SIZE, TextStyle::Upright), at);
    }

    /// A section's name in a box.
    fn section(&self, canvas: &mut Canvas, bar: usize, x: f32, name: &str) {
        let width = text_width(name, SECTION_SIZE, TextStyle::Upright) + 2.0 * SECTION_PAD;
        let left = self.within(x, width);
        let right = left + width;
        let bottom = canvas.edge(left, right, true) - CLEARANCE;
        let baseline = bottom - SECTION_PAD - 0.15 * SECTION_SIZE;
        let top = baseline - TEXT_CAP_HEIGHT * SECTION_SIZE - SECTION_PAD;
        let corners = [
            Point::new(left, top),
            Point::new(right, top),
            Point::new(right, bottom),
            Point::new(left, bottom),
        ];
        for (index, from) in corners.iter().enumerate() {
            let to = corners[(index + 1) % corners.len()];
            canvas.line(self.font, bar, *from, to, 0.13);
        }
        let at = Point::new(left + SECTION_PAD, baseline);
        self.print(canvas, bar, (name, SECTION_SIZE, TextStyle::Upright), at);
    }
}
