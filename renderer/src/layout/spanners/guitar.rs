//! What a system's notes are played with: slides, bends, tremolo slashes,
//! articulations, fingers, strokes and the whammy bar.

use std::collections::HashMap;

use guitarpro::model::optimized::note::{Articulation, NoteValue, Ornament};

use super::{BarPlaces, BeatPlace, CLEARANCE, Canvas, Drawing, EDGE_GAP, HEAD_WIDTH, NumberPlace};
use crate::layout::TrackBar;
use crate::layout::chord::StemPlace;
use crate::layout::strokes::{self, STROKE};
use crate::layout::ties::PlacedHead;
use crate::prepare::{BarContent, BendStep, Join, Link, NoteRef, PlannedBeat, StaffPlan};
use crate::scene::{Item, TEXT_CAP_HEIGHT, TextAnchor, TextStyle, glyph_item, text_width};
use crate::smufl::{Glyph, Point, SmuflFont};

/// Font size of a bend's amount and of the letters over the notes.
const LETTER_SIZE: f32 = 1.5;
const AMOUNT_SIZE: f32 = 1.3;
const FINGER_SIZE: f32 = 1.25;
/// Room between a mark and what it's over.
const MARK_CLEARANCE: f32 = 0.35;
/// How far over the staff a bend goes at least.
const BEND_RISE: f32 = 1.4;
/// The least width of a bend's part.
const BEND_STEP: f32 = 0.9;
/// How far a slide out of (or into) a note goes, and half its height.
const SLIDE_LENGTH: f32 = 1.0;
const SLIDE_HALF: f32 = 0.35;
/// Between a slide and its notes.
const SLIDE_GAP: f32 = 0.1;
/// An augmentation dot's room.
const DOT_ROOM: f32 = 0.65;
/// The whammy bar's graph: its height, and its numbers' size.
const WHAMMY_HEIGHT: f32 = 1.8;
/// The most a tremolo's slashes are from the note's head.
const TREMOLO_REACH: f32 = 1.75;

/// How many parts a bend's drawing has beside each other.
pub(in crate::layout) fn bend_parts(steps: &[BendStep]) -> usize {
    steps
        .windows(2)
        .filter(|pair| pair[0].amount != pair[1].amount)
        .count()
}

/// A bend's amount, in quarters of a whole tone: "full", "½", "1½".
pub(super) fn amount_text(quarters: i32) -> String {
    let sign = if quarters < 0 { "−" } else { "" };
    let quarters = quarters.abs();
    let part = ["", "¼", "½", "¾"][(quarters % 4) as usize];
    match (quarters / 4, part) {
        (1, "") if sign.is_empty() => "full".to_string(),
        (0, "") => "0".to_string(),
        (0, part) => format!("{sign}{part}"),
        (whole, part) => format!("{sign}{whole}{part}"),
    }
}

/// A track's system: its bars and their beats.
pub(super) struct Stage<'a> {
    pub font: &'a SmuflFont,
    pub plan: &'a StaffPlan,
    pub heads: &'a HashMap<NoteRef, PlacedHead>,
    pub letters: bool,
    pub system: usize,
    /// Its first bar in the plan.
    pub first: usize,
    pub width: f32,
    pub bars: Vec<BarPlaces>,
}

/// A beat, its place, and its bar's: in the system, and its places.
pub(super) type Placed<'stage> = (
    usize,
    &'stage BarPlaces,
    &'stage BeatPlace,
    &'stage PlannedBeat,
);

impl<'a> Stage<'a> {
    pub(super) fn new(drawing: &Drawing<'a>, system: usize, width: f32, bars: &[TrackBar]) -> Self {
        Stage {
            font: drawing.font,
            plan: drawing.plan,
            heads: drawing.heads,
            letters: drawing.letters,
            system,
            first: drawing
                .systems
                .get(system)
                .map_or(0, |plan| plan.bars.start),
            width,
            bars: bars.iter().map(|bar| bar.places.clone()).collect(),
        }
    }

    /// The system's beats, in order.
    pub(super) fn beats(&self) -> impl Iterator<Item = Placed<'_>> {
        self.bars
            .iter()
            .enumerate()
            .flat_map(move |(offset, places)| {
                places.beats.iter().filter_map(move |place| {
                    let bar = self.plan.bars.get(self.first + offset)?;
                    let BarContent::Voices(voices) = &bar.content else {
                        return None;
                    };
                    let beat = voices.get(place.voice)?.beats.get(place.beat)?;
                    Some((offset, places, place, beat))
                })
            })
    }

    fn beat_of(&self, note: NoteRef) -> Option<&PlannedBeat> {
        let BarContent::Voices(voices) = &self.plan.bars.get(note.bar)?.content else {
            return None;
        };
        voices.get(note.voice)?.beats.get(note.beat)
    }

    fn number(&self, note: NoteRef) -> Option<&NumberPlace> {
        let bar = self.bars.get(note.bar.checked_sub(self.first)?)?;
        bar.numbers.iter().find(|number| number.note == note)
    }

    fn head(&self, note: NoteRef) -> Option<&PlacedHead> {
        self.heads
            .get(&note)
            .filter(|head| head.system == self.system)
    }

    fn note(&self, offset: usize, place: &BeatPlace, note: usize) -> NoteRef {
        NoteRef {
            bar: self.first + offset,
            voice: place.voice,
            beat: place.beat,
            note,
        }
    }

    /// A note's left edge, right edge and height on the tab or the staff.
    fn edges(&self, note: NoteRef, tab: bool) -> Option<(f32, f32, f32)> {
        if tab {
            self.number(note).map(|number| {
                let half = number.half.max(0.3);
                (number.centre - half, number.centre + half, number.y)
            })
        } else {
            self.head(note)
                .map(|head| (head.left - SLIDE_GAP, head.right + SLIDE_GAP, head.y))
        }
    }

    /// Where a beat ends: before the next one's mark.
    fn end_x(places: &BarPlaces, beat: &PlannedBeat) -> f32 {
        places.x_at(beat.onset + beat.ticks) - EDGE_GAP
    }

    /// Draws a glyph past what's drawn around `x`, its middle there.
    pub(super) fn stack(&self, canvas: &mut Canvas, bar: usize, glyph: Glyph, x: f32, above: bool) {
        let bounds = self.font.bbox(glyph).unwrap_or_default();
        let half = bounds.width() / 2.0;
        let edge = canvas.edge(x - half, x + half, above);
        let y = if above {
            edge - MARK_CLEARANCE + bounds.south_west.y
        } else {
            edge + MARK_CLEARANCE + bounds.north_east.y
        };
        let at = Point::new(x - half - bounds.south_west.x, y);
        canvas.draw(self.font, bar, Item::Glyph { glyph, at });
    }

    /// [`Stage::stack`] for a word.
    fn stack_text(
        &self,
        canvas: &mut Canvas,
        bar: usize,
        (text, size, style): (&str, f32, TextStyle),
        x: f32,
        above: bool,
    ) {
        // Clear of the stem beside it too.
        let half = (text_width(text, size, style) / 2.0).max(HEAD_WIDTH / 2.0 + 0.1);
        let edge = canvas.edge(x - half, x + half, above);
        let y = if above {
            edge - MARK_CLEARANCE
        } else {
            edge + MARK_CLEARANCE + TEXT_CAP_HEIGHT * size
        };
        let item = Item::Text {
            text: text.to_string(),
            at: Point::new(x, y),
            size,
            style,
            anchor: TextAnchor::Middle,
        };
        canvas.draw(self.font, bar, item);
    }

    /// Within the standard staff: slides, tremolo slashes, the marks next
    /// to the heads.
    pub(super) fn on_staff(&self, canvas: &mut Canvas) {
        self.slides(canvas, false);
        for (offset, _, place, beat) in self.beats() {
            if beat.notes.is_empty() {
                continue;
            }
            let middle = (place.left + place.right) / 2.0;
            let tip = self.top_or_bottom(offset, place, beat);
            self.tremolo(canvas, offset, beat, place.stem, (middle, tip));
            self.near_marks(canvas, offset, place, beat);
        }
    }

    /// The y of a beat's head at the far side from its stem.
    fn top_or_bottom(&self, offset: usize, place: &BeatPlace, beat: &PlannedBeat) -> f32 {
        let note = if place.stem_up {
            0
        } else {
            beat.notes.len().saturating_sub(1)
        };
        self.head(self.note(offset, place, note))
            .map_or(2.0, |head| head.y)
    }

    /// Within the tab: slides and tremolo slashes.
    pub(super) fn on_tab(&self, canvas: &mut Canvas) {
        self.slides(canvas, true);
        for (offset, _, place, beat) in self.beats() {
            if place.tab_stem.is_some() {
                self.tremolo(canvas, offset, beat, place.tab_stem, (0.0, 0.0));
            }
        }
    }

    /// Slashes over the middle of the stem, or over a whole note's head.
    fn tremolo(
        &self,
        canvas: &mut Canvas,
        offset: usize,
        beat: &PlannedBeat,
        stem: Option<StemPlace>,
        (x, head): (f32, f32),
    ) {
        let glyph = match beat.extras.tremolo {
            0 => return,
            1 => Glyph::Tremolo1,
            2 => Glyph::Tremolo2,
            3 => Glyph::Tremolo3,
            4 => Glyph::Tremolo4,
            _ => Glyph::Tremolo5,
        };
        let at = match stem {
            Some(stem) => {
                // Off the head, and no farther than need be.
                let farthest = TREMOLO_REACH.max(1.0 + 0.375 * f32::from(beat.extras.tremolo));
                let reach = (stem.tip - stem.far) / 2.0;
                Point::new(stem.x, stem.far + reach.clamp(-farthest, farthest))
            }
            None => Point::new(x, head - 2.0),
        };
        // Centred on its origin.
        canvas.draw(self.font, offset, Item::Glyph { glyph, at });
    }

    /// Staccato dots and tenuto lines, in the space next to the head.
    fn near_marks(
        &self,
        canvas: &mut Canvas,
        offset: usize,
        place: &BeatPlace,
        beat: &PlannedBeat,
    ) {
        let marks = &beat.extras.articulations;
        // On the stem's side when voices share the staff: past the stem.
        let above = place.voice_up.unwrap_or(!place.stem_up);
        let x = (place.left + place.right) / 2.0;
        let toward = if above { -1.0 } else { 1.0 };
        for (wanted, over, under) in [
            (
                Articulation::Staccato,
                Glyph::ArticStaccatoAbove,
                Glyph::ArticStaccatoBelow,
            ),
            (
                Articulation::Tenuto,
                Glyph::ArticTenutoAbove,
                Glyph::ArticTenutoBelow,
            ),
        ] {
            let both = marks.contains(&Articulation::DetachedLegato);
            if !both && !marks.contains(&wanted) {
                continue;
            }
            let glyph = if above { over } else { under };
            let note = if above {
                beat.notes.len().saturating_sub(1)
            } else {
                0
            };
            let head = self.head(self.note(offset, place, note)).map(|head| head.y);
            let free = place.voice_up.is_none() || place.stem.is_none();
            let Some(head) = head.filter(|_| free) else {
                self.stack(canvas, offset, glyph, x, above);
                continue;
            };
            let bounds = self.font.bbox(glyph).unwrap_or_default();
            let middle = (bounds.south_west.y + bounds.north_east.y) / 2.0;
            let half = bounds.width() / 2.0;
            // The middle of the next space, past an earlier mark.
            let mut y = head + toward;
            if (0.0..=4.0).contains(&y) && y.fract().abs() < 0.01 {
                y += toward * 0.5;
            }
            if let Some(edge) = canvas.skyline.edge(x - half, x + half, above)
                && (y - edge) * toward < 0.4
            {
                y = edge + toward * 0.5;
            }
            let at = Point::new(x - half - bounds.south_west.x, y + middle);
            canvas.draw(self.font, offset, Item::Glyph { glyph, at });
        }
    }

    /// Accents and other articulations outside the staff, ornaments.
    pub(super) fn beside_heads(&self, canvas: &mut Canvas) {
        self.articulations(canvas, false);
    }

    fn articulations(&self, canvas: &mut Canvas, near: bool) {
        for (offset, _, place, beat) in self.beats() {
            let above = near || place.voice_up.unwrap_or(!place.stem_up);
            let x = (place.left + place.right) / 2.0;
            for mark in &beat.extras.articulations {
                if let Some((over, under)) = articulation_glyphs(mark, near) {
                    // A marcato is written above.
                    let above = above || *mark == Articulation::Marcato && place.voice_up.is_none();
                    let glyph = if above { over } else { under };
                    self.stack(canvas, offset, glyph, x, above);
                }
            }
            for ornament in &beat.extras.ornaments {
                if let Some(glyph) = ornament_glyph(ornament) {
                    self.stack(canvas, offset, glyph, x, place.voice_up.unwrap_or(true));
                }
            }
        }
    }

    pub(super) fn fermatas(&self, canvas: &mut Canvas) {
        for (offset, _, place, beat) in self.beats() {
            if beat.extras.fermata {
                let above = place.voice_up.unwrap_or(true);
                let glyph = if above {
                    Glyph::FermataAbove
                } else {
                    Glyph::FermataBelow
                };
                let x = (place.left + place.right) / 2.0;
                self.stack(canvas, offset, glyph, x, above);
            }
        }
    }

    /// Left-hand fingers above, right-hand ones below; from the note
    /// nearest the staff.
    pub(super) fn fingers(&self, canvas: &mut Canvas) {
        for (offset, _, place, beat) in self.beats() {
            let x = (place.left + place.right) / 2.0;
            let above = place.voice_up.unwrap_or(true);
            let mut stack = |texts: Vec<&String>, style: TextStyle, above: bool| {
                for text in texts {
                    self.stack_text(canvas, offset, (text, FINGER_SIZE, style), x, above);
                }
            };
            let left = beat.notes.iter().flat_map(|note| &note.marks.left);
            let right = beat.notes.iter().flat_map(|note| &note.marks.right);
            let ordered = |texts: Vec<&'_ String>, above: bool| -> Vec<String> {
                let mut texts: Vec<String> = texts.into_iter().cloned().collect();
                if !above {
                    texts.reverse();
                }
                texts
            };
            let (left, right) = (
                ordered(left.collect(), above),
                ordered(right.collect(), false),
            );
            stack(left.iter().collect(), TextStyle::Upright, above);
            stack(right.iter().collect(), TextStyle::Italic, false);
        }
    }

    /// Slides between, into and out of the notes.
    fn slides(&self, canvas: &mut Canvas, tab: bool) {
        for link in &self.plan.links {
            if link.join != Join::Hammer {
                self.slide(canvas, link, tab);
            }
        }
        for (offset, _, place, beat) in self.beats() {
            for (index, note) in beat.notes.iter().enumerate() {
                let marks = &note.marks;
                let Some((left, right, y)) = self.edges(self.note(offset, place, index), tab)
                else {
                    continue;
                };
                let mut draw = |x: f32, up: bool| {
                    let rise = if up { SLIDE_HALF } else { -SLIDE_HALF };
                    let from = Point::new(x, y + rise);
                    let to = Point::new(x + SLIDE_LENGTH, y - rise);
                    self.stroke(canvas, offset, from, to);
                };
                if let Some(from_above) = marks.slide_in {
                    draw(left - SLIDE_LENGTH, !from_above);
                }
                if let Some(up) = marks.slide_out {
                    draw(right, up);
                }
            }
        }
    }

    fn slide(&self, canvas: &mut Canvas, link: &Link, tab: bool) {
        let Some(offset) = link.from.bar.checked_sub(self.first) else {
            return;
        };
        let Some((_, left, from)) = self.edges(link.from, tab) else {
            return;
        };
        let (right, to) = match self.edges(link.to, tab) {
            Some((right, _, to)) => (right, to),
            // Into the next system.
            None => (self.width - EDGE_GAP, from),
        };
        let (left, right) = if tab {
            (left, right)
        } else {
            // Past the dots, short of the next note's accidental.
            let dots = self.beat_of(link.from).map_or(0, |beat| beat.dots);
            let accidental = self
                .beat_of(link.to)
                .and_then(|beat| beat.notes.get(link.to.note))
                .is_some_and(|note| note.accidental.is_some());
            let dots = if dots > 0 {
                0.3 + f32::from(dots) * DOT_ROOM
            } else {
                0.0
            };
            (left + dots, right - if accidental { 1.2 } else { 0.0 })
        };
        let right = right.max(left + 0.5);
        // Level ends (the same string) tilt towards the second note.
        let tilt = if (from - to).abs() < 0.1 {
            if link.up { SLIDE_HALF } else { -SLIDE_HALF }
        } else {
            0.0
        };
        let (from, to) = (Point::new(left, from + tilt), Point::new(right, to - tilt));
        if link.join == Join::Wavy {
            self.wavy(canvas, offset, from, to);
        } else {
            self.stroke(canvas, offset, from, to);
        }
    }

    /// A zigzag between two points.
    fn wavy(&self, canvas: &mut Canvas, offset: usize, from: Point, to: Point) {
        let count = ((to.x - from.x) / 0.4).round().max(2.0) as u32;
        let at = |index: u32| {
            let along = index as f32 / count as f32;
            let side = if index == 0 || index == count {
                0.0
            } else if index.is_multiple_of(2) {
                0.18
            } else {
                -0.18
            };
            Point::new(
                from.x + (to.x - from.x) * along,
                from.y + (to.y - from.y) * along + side,
            )
        };
        for index in 0..count {
            self.stroke(canvas, offset, at(index), at(index + 1));
        }
    }

    fn stroke(&self, canvas: &mut Canvas, offset: usize, from: Point, to: Point) {
        let mut items = Vec::new();
        strokes::slide(from, to, &mut items);
        for item in items {
            canvas.draw(self.font, offset, item);
        }
    }

    /// Over the notes, on the tab or (without one) the staff: "H" and "P",
    /// bends, the whammy bar, strokes, tapping and slapping.
    pub(super) fn over_notes(&self, canvas: &mut Canvas, tab: bool) {
        if tab {
            if self.letters {
                self.hammer_letters(canvas);
            }
            if !self.plan.score {
                self.articulations(canvas, true);
            }
        }
        let mut whammy_end: Option<i32> = None;
        // Each voice's last bend's height, which a tied one goes on from.
        let mut heights: HashMap<u8, f32> = HashMap::new();
        for (offset, places, place, beat) in self.beats() {
            let before = heights.remove(&place.voice_id);
            let height = self.bends(canvas, (offset, places, place, beat), tab, before);
            heights.extend(height.map(|height| (place.voice_id, height)));
            let steps = &beat.extras.whammy;
            if !steps.is_empty() {
                let from = self.middle(place);
                let to = Self::end_x(places, beat).max(from + BEND_STEP);
                self.whammy(canvas, offset, steps, (from, to), whammy_end);
            }
            whammy_end = steps.last().map(|step| step.amount);
        }
        for (offset, places, place, beat) in self.beats() {
            let x = self.middle(place);
            let extras = &beat.extras;
            // A whole-tab tremolo without stems.
            if tab && !self.plan.score && place.tab_stem.is_none() {
                let top = canvas.edge(x - 0.6, x + 0.6, true) + 1.0;
                self.tremolo(canvas, offset, beat, None, (x, top));
            }
            if let Some(letter) = extras.hit {
                let text = (letter, LETTER_SIZE, TextStyle::Upright);
                self.stack_text(canvas, offset, text, x, true);
            }
            if let Some(up) = extras.pick_up {
                let glyph = if up {
                    Glyph::StringsUpBow
                } else {
                    Glyph::StringsDownBow
                };
                self.stack(canvas, offset, glyph, x, true);
            }
            if extras.fade_in {
                self.fade_in(canvas, offset, x, Self::end_x(places, beat));
            }
        }
    }

    /// A beat's middle: its numbers' or its heads'.
    fn middle(&self, place: &BeatPlace) -> f32 {
        let (left, right) = match place.tab {
            Some(edges) => edges,
            None => (place.left, place.left + HEAD_WIDTH),
        };
        (left + right) / 2.0
    }

    /// "H" or "P" over each pair of joined numbers.
    fn hammer_letters(&self, canvas: &mut Canvas) {
        let mut drawn: Vec<(f32, bool)> = Vec::new();
        for link in &self.plan.links {
            if link.join != Join::Hammer {
                continue;
            }
            let (Some(from), Some(offset)) = (
                self.number(link.from),
                link.from.bar.checked_sub(self.first),
            ) else {
                continue;
            };
            let to = self
                .number(link.to)
                .map_or(self.width - EDGE_GAP, |to| to.centre);
            let x = (from.centre + to) / 2.0;
            // One for a chord's notes going the same way.
            if drawn.contains(&(x, link.up)) {
                continue;
            }
            drawn.push((x, link.up));
            let letter = if link.up { "H" } else { "P" };
            let text = (letter, AMOUNT_SIZE, TextStyle::Upright);
            self.stack_text(canvas, offset, text, x, true);
        }
    }

    /// The bends of a beat's notes, all as high: as `before` when they go
    /// on from the last beat's. Returns their height.
    fn bends(
        &self,
        canvas: &mut Canvas,
        (offset, places, place, beat): Placed,
        tab: bool,
        before: Option<f32>,
    ) -> Option<f32> {
        let bent: Vec<(f32, f32, f32, bool, &[BendStep])> = beat
            .notes
            .iter()
            .enumerate()
            .filter(|(_, note)| note.marks.bend.iter().any(|step| step.amount != 0))
            .filter_map(|(index, note)| {
                let at = self.note(offset, place, index);
                let steps = note.marks.bend.as_slice();
                if tab {
                    let number = self.number(at)?;
                    let right = number.centre + number.half;
                    Some((number.centre, right, number.y, number.shown, steps))
                } else {
                    let head = self.head(at)?;
                    // An arrow straight up keeps off the stem.
                    let straight =
                        place.stem_up && steps.first().is_some_and(|step| step.amount != 0);
                    let part = if straight { 0.15 } else { 0.5 };
                    let middle = head.left + (head.right - head.left) * part;
                    Some((middle, head.right + SLIDE_GAP, head.y, !note.tie_end, steps))
                }
            })
            .collect();
        let left = bent.iter().map(|(middle, ..)| *middle).reduce(f32::min)?;
        let end = Self::end_x(places, beat);
        let parts = bent
            .iter()
            .map(|(.., steps)| bend_parts(steps) as f32 * BEND_STEP)
            .fold(0.0, f32::max);
        // Clear of this beat's marks; the stems are the staff's.
        let top = canvas
            .edge(left - 0.5, (left + parts + 0.5).min(end.max(left)), true)
            .min(0.0)
            - BEND_RISE;
        let tied = bent.iter().all(|(.., shown, _)| !shown);
        let top = before.filter(|_| tied).unwrap_or(top);
        let mut labels: Vec<(f32, f32, String)> = Vec::new();
        for (middle, right, y, shown, steps) in bent {
            let bend = Bend {
                middle,
                right,
                base: y,
                top,
                end,
                shown,
            };
            let mut items = Vec::new();
            bend.draw(steps, &mut items, &mut labels);
            for item in items {
                canvas.draw(self.font, offset, item);
            }
        }
        for (x, y, text) in labels {
            let item = Item::Text {
                text,
                at: Point::new(x, y - 0.25),
                size: AMOUNT_SIZE,
                style: TextStyle::Upright,
                anchor: TextAnchor::Middle,
            };
            canvas.draw(self.font, offset, item);
        }
        Some(top)
    }

    /// The whammy bar's way: a line down (or up) from its rest.
    fn whammy(
        &self,
        canvas: &mut Canvas,
        offset: usize,
        steps: &[BendStep],
        (from, to): (f32, f32),
        before: Option<i32>,
    ) {
        let highest = steps
            .iter()
            .map(|step| step.amount)
            .max()
            .unwrap_or(0)
            .max(0);
        let lowest = steps
            .iter()
            .map(|step| step.amount)
            .min()
            .unwrap_or(0)
            .min(0);
        let scale = WHAMMY_HEIGHT / (highest - lowest).max(1) as f32;
        let edge = canvas.edge(from, to, true);
        let rest = edge - CLEARANCE + lowest as f32 * scale;
        let place = |step: &BendStep| {
            Point::new(
                from + (to - from) * step.at.clamp(0.0, 1.0),
                rest - step.amount as f32 * scale,
            )
        };
        for pair in steps.windows(2) {
            canvas.line(self.font, offset, place(&pair[0]), place(&pair[1]), STROKE);
        }
        let top = rest - highest as f32 * scale;
        let mut last = before.unwrap_or(0);
        for (index, step) in steps.iter().enumerate() {
            let next = steps.get(index + 1).map(|next| next.amount);
            // Where it turns or stops, not on its way.
            let passing = next.is_some_and(|next| {
                (next - step.amount).signum() == (step.amount - last).signum()
                    && next != step.amount
            });
            if step.amount != last && step.amount != 0 && !passing {
                let item = Item::Text {
                    text: amount_text(step.amount),
                    at: Point::new(place(step).x, top - 0.25),
                    size: AMOUNT_SIZE,
                    style: TextStyle::Upright,
                    anchor: TextAnchor::Middle,
                };
                canvas.draw(self.font, offset, item);
            }
            last = step.amount;
        }
    }

    /// A wedge opening over the beat.
    fn fade_in(&self, canvas: &mut Canvas, offset: usize, from: f32, to: f32) {
        let to = to.max(from + 1.5);
        let half = 0.5;
        let y = canvas.edge(from, to, true) - CLEARANCE - half;
        let thickness = self.font.engraving_defaults().hairpin_thickness;
        for side in [-half, half] {
            let end = Point::new(to, y + side);
            canvas.line(self.font, offset, Point::new(from, y), end, thickness);
        }
    }

    /// A glyph scaled, its box centred on `at`.
    pub(super) fn centred(&self, glyph: Glyph, at: Point, scale: f32) -> Item {
        let bounds = self.font.bbox(glyph).unwrap_or_default();
        let x = (bounds.south_west.x + bounds.north_east.x) / 2.0;
        let y = (bounds.south_west.y + bounds.north_east.y) / 2.0;
        glyph_item(glyph, Point::new(at.x - x * scale, at.y + y * scale), scale)
    }

    /// A metronome mark's note.
    pub(super) fn beat_unit(unit: NoteValue) -> Glyph {
        match unit {
            NoteValue::Whole => Glyph::MetNoteWhole,
            NoteValue::Half => Glyph::MetNoteHalfUp,
            NoteValue::Eighth => Glyph::MetNote8thUp,
            NoteValue::Sixteenth => Glyph::MetNote16thUp,
            NoteValue::ThirtySecond => Glyph::MetNote32ndUp,
            _ => Glyph::MetNoteQuarterUp,
        }
    }
}

/// Where a bend is drawn.
struct Bend {
    /// Its number's middle and right edge, its string's line.
    middle: f32,
    right: f32,
    base: f32,
    /// Where its farthest point goes.
    top: f32,
    /// The end of its beat.
    end: f32,
    /// Its number is drawn: not one tied from before.
    shown: bool,
}

impl Bend {
    fn draw(
        &self,
        steps: &[BendStep],
        items: &mut Vec<Item>,
        labels: &mut Vec<(f32, f32, String)>,
    ) {
        let peak = steps.iter().map(|step| step.amount).max().unwrap_or(0);
        if peak <= 0 {
            return;
        }
        let height =
            |amount: i32| self.base + (self.top - self.base) * amount.max(0) as f32 / peak as f32;
        let mut label = |x: f32, amount: i32| {
            let entry = (x, height(amount), amount_text(amount));
            if !labels.contains(&entry) {
                labels.push(entry);
            }
        };
        let Some(first) = steps.first() else {
            return;
        };
        let last_change = steps
            .windows(2)
            .rposition(|pair| pair[0].amount != pair[1].amount)
            .map_or(0, |index| index + 1);
        let mut at = Point::new(self.right, self.base);
        let mut amount = first.amount;
        if amount > 0 {
            at = Point::new(self.middle, height(amount));
            if self.shown {
                strokes::arrow(at.x, self.base - 0.6, at.y, items);
                label(at.x, amount);
            }
        }
        for (index, step) in steps.iter().enumerate().skip(1) {
            let along = self.middle + (self.end - self.middle) * step.at.clamp(0.0, 1.0);
            if step.amount == amount {
                // Held until the next change.
                if index < last_change && along > at.x {
                    let to = Point::new(along, at.y);
                    strokes::slide(at, to, items);
                    at = to;
                }
                continue;
            }
            let to = Point::new(along.max(at.x + BEND_STEP), height(step.amount));
            strokes::bend_curve(at, to, items);
            // How far, unless back to where it started.
            if step.amount > 0 {
                label(to.x, step.amount);
            }
            at = to;
            amount = step.amount;
        }
    }
}

/// An articulation outside the staff, above and below; also those next to
/// the heads when `near` (on a tab).
fn articulation_glyphs(mark: &Articulation, near: bool) -> Option<(Glyph, Glyph)> {
    Some(match mark {
        Articulation::Accent => (Glyph::ArticAccentAbove, Glyph::ArticAccentBelow),
        Articulation::Marcato => (Glyph::ArticMarcatoAbove, Glyph::ArticMarcatoBelow),
        Articulation::Staccatissimo => (
            Glyph::ArticStaccatissimoAbove,
            Glyph::ArticStaccatissimoBelow,
        ),
        Articulation::Spiccato => (
            Glyph::ArticStaccatissimoWedgeAbove,
            Glyph::ArticStaccatissimoWedgeBelow,
        ),
        Articulation::Stress => (Glyph::ArticStressAbove, Glyph::ArticStressBelow),
        Articulation::Unstress => (Glyph::ArticUnstressAbove, Glyph::ArticUnstressBelow),
        Articulation::SoftAccent => (Glyph::ArticSoftAccentAbove, Glyph::ArticSoftAccentBelow),
        Articulation::Staccato if near => (Glyph::ArticStaccatoAbove, Glyph::ArticStaccatoBelow),
        Articulation::Tenuto if near => (Glyph::ArticTenutoAbove, Glyph::ArticTenutoBelow),
        Articulation::DetachedLegato if near => (
            Glyph::ArticTenutoStaccatoAbove,
            Glyph::ArticTenutoStaccatoBelow,
        ),
        _ => return None,
    })
}

fn ornament_glyph(ornament: &Ornament) -> Option<Glyph> {
    Some(match ornament {
        Ornament::Turn | Ornament::DelayedTurn => Glyph::OrnamentTurn,
        Ornament::InvertedTurn | Ornament::DelayedInvertedTurn => Glyph::OrnamentTurnInverted,
        Ornament::Mordent => Glyph::OrnamentMordent,
        Ornament::InvertedMordent { long: false } => Glyph::OrnamentShortTrill,
        Ornament::InvertedMordent { long: true } | Ornament::Shake => Glyph::OrnamentTremblement,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_are_in_whole_tones() {
        let texts: Vec<String> = [4, 2, 1, 6, 8, -4, -2, -10, 0]
            .into_iter()
            .map(amount_text)
            .collect();
        assert_eq!(texts, ["full", "½", "¼", "1½", "2", "−1", "−½", "−2½", "0"]);
    }

    #[test]
    fn a_bends_parts_are_its_changes() {
        let step = |at, amount| BendStep { at, amount };
        assert_eq!(bend_parts(&[step(0.0, 0), step(0.5, 4), step(1.0, 4)]), 1);
        assert_eq!(bend_parts(&[step(0.0, 4), step(1.0, 0)]), 1);
        assert_eq!(bend_parts(&[]), 0);
    }
}
