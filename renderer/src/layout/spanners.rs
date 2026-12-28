//! Slurs, octave lines, hairpins, dynamics, volta brackets and the lines
//! over runs of beats, once every system is laid out: each cut at the
//! system breaks and placed clear of what's drawn under it, from the
//! staff outward (a skyline per staff).

mod guitar;
mod necks;
mod texts;

use std::collections::HashMap;
use std::ops::Range;

use guitarpro::model::optimized::beat::Dynamic;
use guitarpro::model::optimized::effect::OctaveShiftKind;

pub(super) use guitar::bend_parts;
pub(super) use texts::row_widths;

use super::chord::StemPlace;
use super::ties::{Arc, PlacedHead, arc_shape};
use super::{SystemDraft, SystemPlan, TrackSetup};
use crate::prepare::{
    LineKind, NoteRef, PlanBeat, PlannedSlur, Position, SlurEnd, StaffPlan, Stretch,
};
use crate::scene::{Item, TextAnchor, TextStyle, text_width};
use crate::smufl::{Glyph, Point, SmuflFont};

/// The skyline's resolution.
const BIN: f32 = 0.25;
/// Room between a line's marks and what they're over.
const CLEARANCE: f32 = 0.5;
/// Room between a slur and what it's over, at its ends and between them.
const SLUR_GAP: f32 = 0.3;
/// How far apart two slurs' ends on one beat are, from its middle.
const SLUR_SIDE: f32 = 0.15;
/// The length of a slur with one end.
const SLUR_STUB: f32 = 2.5;
/// The most a slur is raised over what it covers.
const MAX_RAISE: f32 = 8.0;
/// Raising a slur moves its ends' surroundings little: beside them it may
/// touch a mark rather than go this many times higher (inverted).
const MIN_LEVERAGE: f32 = 0.6;
/// A slur is checked and added to the skyline at this many places.
const SLUR_STEPS: u8 = 16;
/// Font size of "let ring", "cresc." and the like, and of volta numbers.
const TEXT_SIZE: f32 = 1.7;
const DASH: f32 = 0.6;
const DASH_GAP: f32 = 0.45;
/// The hook ending a dashed line, and a volta bracket's.
const LINE_HOOK: f32 = 0.7;
const VOLTA_HOOK: f32 = 2.0;
/// Half a hairpin's opening.
const HAIRPIN_HALF: f32 = 0.6;
/// Dynamics' baseline, below the middle of the hairpins beside them.
const DYNAMIC_BASELINE: f32 = 0.5;
/// Marks closer than this share their height.
const CHAIN_GAP: f32 = 1.5;
/// Room between a system's end and the lines that go on past it.
const EDGE_GAP: f32 = 0.2;
/// A notehead's width.
pub(super) const HEAD_WIDTH: f32 = 1.18;

/// Where a drawn beat is.
#[derive(Copy, Clone, Debug)]
pub(super) struct BeatPlace {
    /// Its voice's index in the bar and id in the model.
    pub voice: usize,
    pub voice_id: u8,
    pub beat: usize,
    /// The side its voice keeps to, when the bar has several.
    pub voice_up: Option<bool>,
    pub stem_up: bool,
    /// Its heads' left and right edges.
    pub left: f32,
    pub right: f32,
    /// Its fret numbers' edges.
    pub tab: Option<(f32, f32)>,
    /// Its stems, on the staff and on the tab.
    pub stem: Option<StemPlace>,
    pub tab_stem: Option<StemPlace>,
}

/// Where a note's fret number is.
#[derive(Copy, Clone, Debug)]
pub(super) struct NumberPlace {
    pub note: NoteRef,
    /// Its string's line.
    pub y: f32,
    pub centre: f32,
    /// Half its width.
    pub half: f32,
    /// Drawn: not tied from a number in the same system.
    pub shown: bool,
}

/// Where a bar's times are.
#[derive(Clone, Debug, Default)]
pub(super) struct BarPlaces {
    /// Its left edge, its right barline's edges.
    pub start: f32,
    pub end: f32,
    pub right: f32,
    /// Where its music may start: after an opening repeat barline.
    pub content: f32,
    /// Its length in ticks.
    pub end_tick: u32,
    /// Its beat columns, in order.
    pub columns: Vec<(u32, f32)>,
    pub beats: Vec<BeatPlace>,
    pub numbers: Vec<NumberPlace>,
}

impl BarPlaces {
    /// Where a tick is: a column, or between two.
    fn x_at(&self, tick: u32) -> f32 {
        if tick >= self.end_tick {
            return self.end;
        }
        let next = self.columns.partition_point(|(onset, _)| *onset <= tick);
        let (from, left) = next
            .checked_sub(1)
            .and_then(|index| self.columns.get(index))
            .copied()
            .unwrap_or((0, self.start));
        let (to, right) = self
            .columns
            .get(next)
            .copied()
            .unwrap_or((self.end_tick, self.end));
        if to <= from {
            return left;
        }
        left + (right - left) * (tick - from) as f32 / (to - from) as f32
    }
}

/// How high and low the marks of a staff reach, along a system.
struct Skyline {
    top: Vec<f32>,
    bottom: Vec<f32>,
}

impl Skyline {
    fn new(width: f32) -> Self {
        let bins = (width.max(0.0) / BIN) as usize + 1;
        Skyline {
            top: vec![f32::INFINITY; bins],
            bottom: vec![f32::NEG_INFINITY; bins],
        }
    }

    /// The bins from `left` to `right`, one at least.
    fn bins(&self, left: f32, right: f32) -> Range<usize> {
        let last = self.top.len() - 1;
        let from = ((left / BIN).floor().max(0.0) as usize).min(last);
        let to = ((right / BIN).ceil().max(0.0) as usize).clamp(from + 1, last + 1);
        from..to
    }

    fn add(&mut self, (left, right): (f32, f32), (top, bottom): (f32, f32)) {
        let bins = self.bins(left, right);
        for slot in &mut self.top[bins.clone()] {
            *slot = slot.min(top);
        }
        for slot in &mut self.bottom[bins] {
            *slot = slot.max(bottom);
        }
    }

    /// The outermost mark on a side; `None` with nothing there.
    fn edge(&self, left: f32, right: f32, above: bool) -> Option<f32> {
        let bins = self.bins(left, right);
        let edge = if above {
            self.top[bins].iter().copied().fold(f32::INFINITY, f32::min)
        } else {
            self.bottom[bins]
                .iter()
                .copied()
                .fold(f32::NEG_INFINITY, f32::max)
        };
        edge.is_finite().then_some(edge)
    }
}

/// A staff of a system being drawn on.
struct Canvas {
    skyline: Skyline,
    /// Its bottom line (the top one is at 0).
    bottom: f32,
    /// What's drawn, with the bar (in the system) it goes in.
    items: Vec<(usize, Item)>,
}

impl Canvas {
    fn new<'items>(
        font: &SmuflFont,
        width: f32,
        bottom: f32,
        signs: &'items [Item],
        bars: impl Iterator<Item = &'items Item>,
    ) -> Self {
        let mut skyline = Skyline::new(width);
        // The staff's own lines are left out: slurs go within them.
        let signs = signs
            .iter()
            .filter(|item| !matches!(item, Item::Line { .. }));
        for bounds in signs.chain(bars).map(|item| item.bounds(font)) {
            skyline.add(
                (bounds.south_west.x, bounds.north_east.x),
                (bounds.south_west.y, bounds.north_east.y),
            );
        }
        Canvas {
            skyline,
            bottom,
            items: Vec::new(),
        }
    }

    /// The highest (or lowest) y from `left` to `right`, the staff's top
    /// (or bottom) line at least.
    fn edge(&self, left: f32, right: f32, above: bool) -> f32 {
        let edge = self.skyline.edge(left, right, above);
        if above {
            edge.unwrap_or(0.0).min(0.0)
        } else {
            edge.unwrap_or(self.bottom).max(self.bottom)
        }
    }

    fn draw(&mut self, font: &SmuflFont, bar: usize, item: Item) {
        let bounds = item.bounds(font);
        self.skyline.add(
            (bounds.south_west.x, bounds.north_east.x),
            (bounds.south_west.y, bounds.north_east.y),
        );
        self.items.push((bar, item));
    }

    fn text(&mut self, font: &SmuflFont, bar: usize, text: &str, at: Point, style: TextStyle) {
        self.draw(
            font,
            bar,
            Item::Text {
                text: text.to_string(),
                at,
                size: TEXT_SIZE,
                style,
                anchor: TextAnchor::Start,
            },
        );
    }

    fn line(&mut self, font: &SmuflFont, bar: usize, from: Point, to: Point, thickness: f32) {
        self.draw(
            font,
            bar,
            Item::Line {
                from,
                to,
                thickness,
            },
        );
    }

    /// A dashed line at `y`, ending with a whole dash at `right`; with a
    /// hook of `hook` (down when positive). Nothing when too short.
    fn dashes(
        &mut self,
        font: &SmuflFont,
        bar: usize,
        (left, right): (f32, f32),
        y: f32,
        hook: Option<f32>,
    ) {
        if right - left < DASH {
            return;
        }
        let thickness = font.engraving_defaults().octave_line_thickness;
        let gaps = ((right - left - DASH) / (DASH + DASH_GAP)).round();
        let step = if gaps > 0.0 {
            (right - left - DASH) / gaps
        } else {
            0.0
        };
        for dash in 0..=gaps as u32 {
            let from = left + step * dash as f32;
            self.line(
                font,
                bar,
                Point::new(from, y),
                Point::new(from + DASH, y),
                thickness,
            );
        }
        if let Some(hook) = hook {
            let x = right - thickness / 2.0;
            self.line(
                font,
                bar,
                Point::new(x, y),
                Point::new(x, y + hook),
                thickness,
            );
        }
    }
}

/// The part of a line in one system.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Piece {
    system: usize,
    /// The bar (in the system) that holds it: its first one.
    bar: usize,
    left: f32,
    right: f32,
    /// The left and right edges of its first bar, which words stay in: a
    /// barline may run through where they are.
    inside: (f32, f32),
    /// The line starts / ends here, not at a system break.
    begins: bool,
    ends: bool,
}

/// Where a line ends.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Until {
    /// Its last beat's notes.
    Notes,
    /// The end of its last beat.
    Time,
}

/// Every laid-out system of a track, to look places up.
struct Places<'a> {
    systems: &'a [SystemPlan],
    drafts: &'a [SystemDraft],
    track: usize,
}

impl Places<'_> {
    /// The system a plan bar is in.
    fn system(&self, bar: usize) -> usize {
        self.systems
            .partition_point(|system| system.bars.end <= bar)
            .min(self.systems.len().saturating_sub(1))
    }

    fn bar(&self, bar: usize) -> Option<&BarPlaces> {
        let system = self.system(bar);
        let offset = bar.checked_sub(self.systems.get(system)?.bars.start)?;
        self.drafts
            .get(system)?
            .tracks
            .get(self.track)?
            .bars
            .get(offset)
            .map(|bar| &bar.places)
    }

    fn beat(&self, at: PlanBeat) -> Option<BeatPlace> {
        self.bar(at.bar)?
            .beats
            .iter()
            .find(|place| place.voice == at.voice && place.beat == at.beat)
            .copied()
    }

    /// A line's pieces, system by system. `start` and `end` are a bar and
    /// an x in it, `None` outside the drawn bars.
    fn cut(&self, start: Option<(usize, f32)>, end: Option<(usize, f32)>) -> Vec<Piece> {
        let first = start.map_or(0, |(bar, _)| self.system(bar));
        let last = end.map_or(self.systems.len().saturating_sub(1), |(bar, _)| {
            self.system(bar)
        });
        (first..=last)
            .filter_map(|system| {
                let (plan, draft) = (self.systems.get(system)?, self.drafts.get(system)?);
                let start = start.filter(|_| system == first);
                let end = end.filter(|_| system == last);
                let bar = start.map_or(0, |(bar, _)| bar - plan.bars.start);
                let inside = self
                    .bar(plan.bars.start + bar)
                    .map_or((draft.music_start, draft.width), |bar| (bar.start, bar.end));
                Some(Piece {
                    system,
                    bar,
                    left: start.map_or(draft.music_start, |(_, x)| x),
                    right: end.map_or(draft.width - EDGE_GAP, |(_, x)| x),
                    inside,
                    begins: start.is_some(),
                    ends: end.is_some(),
                })
            })
            .collect()
    }

    fn stretch(&self, stretch: &Stretch, until: Until) -> Vec<Piece> {
        let x_at = |position: Position, tick: u32| {
            self.bar(position.bar)
                .map(|bar| (position.bar, bar.x_at(tick)))
        };
        let start = stretch.start.and_then(|at| x_at(at, at.tick));
        let end = stretch.last.and_then(|(at, end)| match until {
            Until::Notes => x_at(at, at.tick).map(|(bar, x)| (bar, x + HEAD_WIDTH)),
            Until::Time => x_at(at, end).map(|(bar, x)| (bar, x - CLEARANCE)),
        });
        self.cut(start, end)
    }

    /// The side a slur goes on: its voice's when the bar has several, else
    /// above, unless every stem it covers is up.
    fn slur_above(&self, plan: &StaffPlan, slur: &PlannedSlur) -> bool {
        let beat_of = |end: SlurEnd| match end {
            SlurEnd::At(beat) => Some(beat),
            SlurEnd::Outside | SlurEnd::Open => None,
        };
        let (start, end) = (beat_of(slur.start), beat_of(slur.end));
        let Some(known) = start.or(end) else {
            return true;
        };
        let Some(voice_id) = self.beat(known).map(|place| place.voice_id) else {
            return true;
        };
        let edge = |outside: bool, otherwise: usize| if outside { otherwise } else { known.bar };
        let first = start.map_or(edge(slur.start == SlurEnd::Outside, 0), |beat| beat.bar);
        let last = end.map_or(
            edge(slur.end == SlurEnd::Outside, plan.bars.len() - 1),
            |beat| beat.bar,
        );
        let mut covered = (first..=last)
            .filter_map(|bar| Some((bar, self.bar(bar)?)))
            .flat_map(|(bar, places)| places.beats.iter().map(move |place| (bar, place)))
            .filter(|(bar, place)| {
                place.voice_id == voice_id
                    && start.is_none_or(|start| (*bar, place.beat) >= (start.bar, start.beat))
                    && end.is_none_or(|end| (*bar, place.beat) <= (end.bar, end.beat))
            })
            .map(|(_, place)| place)
            .peekable();
        if let Some(up) = covered.peek().and_then(|place| place.voice_up) {
            return up;
        }
        // An open end covers its own beat only.
        if start.is_none() || end.is_none() {
            return !self.beat(known).is_some_and(|place| place.stem_up);
        }
        !covered.all(|place| place.stem_up)
    }

    /// The pieces of a slur, by its beats' places on a staff.
    fn slur(&self, slur: &PlannedSlur, tab: bool) -> Vec<Piece> {
        let place = |end: SlurEnd, side: f32| -> Option<Option<(usize, f32)>> {
            match end {
                SlurEnd::At(at) => {
                    let beat = self.beat(at)?;
                    let (left, right) = slur_edges(&beat, tab);
                    Some(Some((at.bar, (left + right) / 2.0 + side)))
                }
                SlurEnd::Outside | SlurEnd::Open => Some(None),
            }
        };
        let (Some(start), Some(end)) = (place(slur.start, SLUR_SIDE), place(slur.end, -SLUR_SIDE))
        else {
            return Vec::new();
        };
        match (slur.start, slur.end) {
            (SlurEnd::Open, _) => end.map_or(Vec::new(), |(bar, x)| {
                // Within its bar: the ending it goes into.
                let start = self.bar(bar).map_or(0.0, |bar| bar.start) + EDGE_GAP;
                self.cut(Some((bar, start.max(x - SLUR_STUB))), end)
            }),
            (_, SlurEnd::Open) => start.map_or(Vec::new(), |(bar, x)| {
                self.cut(start, Some((bar, x + SLUR_STUB)))
            }),
            _ => self.cut(start, end),
        }
    }
}

/// What a slur's end is over: the heads, or the fret numbers.
fn slur_edges(place: &BeatPlace, tab: bool) -> (f32, f32) {
    place
        .tab
        .filter(|_| tab)
        .unwrap_or((place.left, place.right))
}

/// Everything over a track's staves, cut in pieces.
struct Cut<'a> {
    /// Each slur's pieces on the standard staff and on the tab, and its
    /// side on the first.
    slurs: Vec<(Vec<Piece>, Vec<Piece>, bool)>,
    lines: Vec<(LineKind, Vec<Piece>)>,
    octaves: Vec<(OctaveShiftKind, Vec<Piece>)>,
    hairpins: Vec<Hairpin>,
    /// Each dynamic's system, bar in it, middle and time.
    dynamics: Vec<(usize, usize, f32, Position, &'a Dynamic)>,
    voltas: Vec<(&'a str, bool, Vec<Piece>)>,
}

struct Hairpin {
    crescendo: bool,
    line: bool,
    stretch: Stretch,
    pieces: Vec<Piece>,
}

impl<'a> Cut<'a> {
    fn new(font: &SmuflFont, places: &Places, plan: &'a StaffPlan, voltas: bool) -> Self {
        let spanners = &plan.spanners;
        let mut slurs: Vec<_> = spanners
            .slurs
            .iter()
            .map(|slur| {
                (
                    places.slur(slur, false),
                    places.slur(slur, true),
                    places.slur_above(plan, slur),
                )
            })
            .collect();
        // Shorter slurs first: longer ones go around them.
        slurs.sort_by(|(first, ..), (second, ..)| {
            let length = |pieces: &[Piece]| -> f32 {
                pieces.iter().map(|piece| piece.right - piece.left).sum()
            };
            length(first).total_cmp(&length(second))
        });
        Cut {
            slurs,
            lines: spanners
                .lines
                .iter()
                .map(|(kind, stretch)| {
                    let until = match kind {
                        LineKind::LetRing
                        | LineKind::PalmMute
                        | LineKind::Harmonic(_)
                        | LineKind::Rasgueado => Until::Notes,
                        LineKind::Vibrato { .. } | LineKind::Trill { .. } => Until::Time,
                    };
                    (*kind, places.stretch(stretch, until))
                })
                .collect(),
            octaves: spanners
                .octaves
                .iter()
                .map(|(kind, stretch)| (*kind, places.stretch(stretch, Until::Notes)))
                .collect(),
            hairpins: spanners
                .hairpins
                .iter()
                .map(|(shape, stretch)| Hairpin {
                    crescendo: shape.crescendo,
                    line: shape.line,
                    stretch: *stretch,
                    pieces: places.stretch(stretch, Until::Time),
                })
                .collect(),
            dynamics: spanners
                .dynamics
                .iter()
                .filter_map(|(at, dynamic)| {
                    let system = places.system(at.bar);
                    let offset = at.bar - places.systems.get(system)?.bars.start;
                    let bar = places.bar(at.bar)?;
                    let middle = bar.x_at(at.tick) + HEAD_WIDTH / 2.0;
                    // Clear of the barline before it, which may run down
                    // to a tab.
                    let half = dynamic_size(font, dynamic).0 / 2.0;
                    let barline = offset > 0 || bar.content > bar.start;
                    let least = if barline { bar.content + EDGE_GAP } else { 0.0 };
                    let x = middle.max(least + half);
                    Some((system, offset, x, *at, dynamic))
                })
                .collect(),
            voltas: spanners
                .voltas
                .iter()
                .filter(|_| voltas)
                .map(|volta| {
                    let start = places
                        .bar(volta.first)
                        .filter(|_| volta.starts)
                        .map(|bar| (volta.first, bar.start));
                    let end = places
                        .bar(volta.last)
                        .map(|bar| (volta.last, bar.right - EDGE_GAP));
                    (volta.text.as_str(), volta.closes, places.cut(start, end))
                })
                .collect(),
        }
    }
}

/// What a track's marks are drawn from.
pub(super) struct Drawing<'a> {
    pub font: &'a SmuflFont,
    pub setup: &'a TrackSetup,
    pub plan: &'a StaffPlan,
    pub systems: &'a [SystemPlan],
    pub heads: &'a HashMap<NoteRef, PlacedHead>,
    pub track: usize,
    /// "H" and "P" on the tab.
    pub letters: bool,
}

/// Draws everything over a track's staves into its bars; on the first
/// track the volta brackets, tempo marks, sections and jumps too.
pub(super) fn draw_spanners(drawing: &Drawing, drafts: &mut [SystemDraft]) {
    let Drawing {
        font,
        setup,
        plan,
        systems,
        track,
        ..
    } = *drawing;
    let voltas = track == 0;
    let cut = Cut::new(
        font,
        &Places {
            systems,
            drafts,
            track,
        },
        plan,
        voltas,
    );
    for (system, draft) in drafts.iter_mut().enumerate() {
        let width = draft.width;
        let Some(layer) = draft.tracks.get_mut(track) else {
            continue;
        };
        let mut score = setup.score.then(|| {
            let bars = layer.bars.iter().flat_map(|bar| &bar.score);
            Canvas::new(font, width, 4.0, &layer.items, bars)
        });
        let mut tab = setup.tab.as_ref().map(|geometry| {
            let bars = layer.bars.iter().flat_map(|bar| &bar.tab);
            Canvas::new(font, width, geometry.bottom(), &layer.tab_items, bars)
        });
        let stage = guitar::Stage::new(drawing, system, width, &layer.bars);
        let sketch = Sketch {
            font,
            cut: &cut,
            system,
            width,
        };
        if let Some(canvas) = &mut score {
            stage.on_staff(canvas);
        }
        if let Some(canvas) = &mut tab {
            stage.on_tab(canvas);
        }
        if let Some(canvas) = &mut score {
            sketch.slurs(canvas, false);
        }
        if let Some(canvas) = &mut tab {
            sketch.slurs(canvas, true);
        }
        if let Some(canvas) = &mut score {
            stage.beside_heads(canvas);
        }
        // How to play the notes, over the numbers when there are any.
        if let Some(canvas) = &mut tab {
            stage.over_notes(canvas, true);
        } else if let Some(canvas) = &mut score {
            stage.over_notes(canvas, false);
        }
        if let Some(canvas) = score.as_mut().or(tab.as_mut()) {
            stage.fingers(canvas);
        }
        // Trills are notation; how to pluck goes over the numbers.
        if let Some(canvas) = score.as_mut().or(tab.as_mut()) {
            sketch.lines(canvas, &[Row::Trill]);
        }
        if let Some(canvas) = tab.as_mut().or(score.as_mut()) {
            sketch.lines(canvas, &Row::PLAYING);
        }
        if let Some(canvas) = score.as_mut().or(tab.as_mut()) {
            stage.fermatas(canvas);
            sketch.octaves(canvas);
            stage.chords(canvas);
            stage.necks(canvas);
            stage.words(canvas);
            sketch.levels(canvas);
            stage.lyrics(canvas);
            sketch.voltas(canvas);
            if track == 0 {
                stage.headings(canvas);
            }
        }
        for (canvas, on_tab) in [(score, false), (tab, true)] {
            for (bar, item) in canvas.into_iter().flat_map(|canvas| canvas.items) {
                let Some(track_bar) = layer.bars.get_mut(bar) else {
                    continue;
                };
                if on_tab {
                    track_bar.tab.push(item);
                } else {
                    track_bar.score.push(item);
                }
            }
        }
    }
}

/// The lines over beats, by how far out they go.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Row {
    Harmonic,
    Rasgueado,
    Trill,
    Vibrato,
    PalmMute,
    LetRing,
}

impl Row {
    /// Those over the tab.
    const PLAYING: [Row; 5] = [
        Row::Harmonic,
        Row::Rasgueado,
        Row::Vibrato,
        Row::PalmMute,
        Row::LetRing,
    ];
}

fn row(kind: LineKind) -> Row {
    match kind {
        LineKind::Trill { .. } => Row::Trill,
        LineKind::Vibrato { .. } => Row::Vibrato,
        LineKind::PalmMute => Row::PalmMute,
        LineKind::LetRing => Row::LetRing,
        LineKind::Harmonic(_) => Row::Harmonic,
        LineKind::Rasgueado => Row::Rasgueado,
    }
}

/// A mark on the dynamics' line.
struct Level<'a> {
    bar: usize,
    left: f32,
    right: f32,
    /// How far above the line's middle it reaches.
    rise: f32,
    mark: LevelMark<'a>,
}

enum LevelMark<'a> {
    Dynamic(&'a Dynamic),
    /// A wedge open by these halves at its ends.
    Wedge(f32, f32),
    /// "cresc." or "dim.", and dashes.
    Words(String),
}

/// One system of a track, being drawn.
struct Sketch<'a> {
    font: &'a SmuflFont,
    cut: &'a Cut<'a>,
    system: usize,
    width: f32,
}

impl Sketch<'_> {
    fn here<'pieces>(&self, pieces: &'pieces [Piece]) -> Option<&'pieces Piece> {
        pieces.iter().find(|piece| piece.system == self.system)
    }

    fn slurs(&self, canvas: &mut Canvas, tab: bool) {
        for (on_score, on_tab, above) in &self.cut.slurs {
            // Over the numbers always.
            let (pieces, above) = if tab {
                (on_tab, true)
            } else {
                (on_score, *above)
            };
            if let Some(piece) = self.here(pieces) {
                self.slur(canvas, piece, above);
            }
        }
    }

    fn slur(&self, canvas: &mut Canvas, piece: &Piece, above: bool) {
        let direction = if above { -1.0 } else { 1.0 };
        let right = piece.right.min(self.width - EDGE_GAP);
        let left = piece.left.max(0.0).min(right - 1.0);
        let end_y = |x: f32| {
            let half = HEAD_WIDTH / 2.0;
            let edge = canvas.skyline.edge(x - half, x + half, above);
            edge.unwrap_or(if above { 0.0 } else { canvas.bottom }) + direction * SLUR_GAP
        };
        // At a system break the slur goes on level.
        let (start_y, stop_y) = match (piece.begins, piece.ends) {
            (true, true) => (end_y(left), end_y(right)),
            (true, false) => (end_y(left), end_y(left)),
            (false, true) => (end_y(right), end_y(right)),
            (false, false) => {
                let level = canvas.edge(left, right, above) + direction * SLUR_GAP;
                (level, level)
            }
        };
        let length = right - left;
        let mut arc = Arc {
            from: Point::new(left, start_y),
            to: Point::new(right, stop_y),
            height: direction * (0.4 + length * 0.07).clamp(0.6, 2.0),
        };
        let steps = f32::from(SLUR_STEPS);
        // Raised over what's between its ends.
        let mut raise: f32 = 0.0;
        for step in 1..SLUR_STEPS {
            let along = f32::from(step) / steps;
            let at = arc.at(along);
            let near = HEAD_WIDTH / 2.0 + BIN;
            if at.x - left < near || right - at.x < near {
                continue;
            }
            let Some(edge) = canvas.skyline.edge(at.x - BIN, at.x + BIN, above) else {
                continue;
            };
            let missing = (edge + direction * SLUR_GAP - at.y) * direction;
            if missing > 0.0 {
                raise = raise.max(missing / (4.0 * along * (1.0 - along)).max(MIN_LEVERAGE));
            }
        }
        arc.height += direction * raise.min(MAX_RAISE);
        let defaults = self.font.engraving_defaults();
        let item = arc_shape(
            &arc,
            defaults.slur_endpoint_thickness,
            defaults.slur_midpoint_thickness,
        );
        for step in 0..SLUR_STEPS {
            let from = arc.at(f32::from(step) / steps);
            let to = arc.at(f32::from(step + 1) / steps);
            canvas
                .skyline
                .add((from.x, to.x), (from.y.min(to.y), from.y.max(to.y)));
        }
        canvas.items.push((piece.bar, item));
    }

    fn lines(&self, canvas: &mut Canvas, rows: &[Row]) {
        for wanted in rows {
            for (kind, pieces) in &self.cut.lines {
                if row(*kind) != *wanted {
                    continue;
                }
                let Some(piece) = self.here(pieces) else {
                    continue;
                };
                match kind {
                    LineKind::LetRing => self.words(canvas, piece, "let ring"),
                    LineKind::PalmMute => self.words(canvas, piece, "P.M."),
                    LineKind::Harmonic(harmonic) => self.words(canvas, piece, harmonic.label()),
                    LineKind::Rasgueado => self.words(canvas, piece, "rasg."),
                    LineKind::Vibrato { wide } => {
                        let glyph = if *wide {
                            Glyph::GuitarWideVibratoStroke
                        } else {
                            Glyph::GuitarVibratoStroke
                        };
                        self.wave(canvas, piece, None, Some(glyph));
                    }
                    LineKind::Trill { mark, wavy } => self.wave(
                        canvas,
                        piece,
                        (*mark && piece.begins).then_some(Glyph::OrnamentTrill),
                        wavy.then_some(Glyph::WiggleTrill),
                    ),
                }
            }
        }
    }

    /// Words, then dashes to a hook when there's room; in parentheses
    /// where they go on from the system before.
    fn words(&self, canvas: &mut Canvas, piece: &Piece, words: &str) {
        let words = if piece.begins {
            words.to_string()
        } else {
            format!("({words})")
        };
        let width = text_width(&words, TEXT_SIZE, TextStyle::Italic);
        let (first, last) = piece.inside;
        let left = piece.left.min(last - EDGE_GAP - width).max(first);
        let right = piece.right.max(left + width);
        let baseline = canvas.edge(left, right, true) - CLEARANCE - 0.2 * TEXT_SIZE;
        canvas.text(
            self.font,
            piece.bar,
            &words,
            Point::new(left, baseline),
            TextStyle::Italic,
        );
        canvas.dashes(
            self.font,
            piece.bar,
            (left + width + DASH_GAP, right),
            baseline - 0.3 * TEXT_SIZE,
            piece.ends.then_some(LINE_HOOK),
        );
    }

    /// A sign, then strokes of a wavy line to the piece's end.
    fn wave(&self, canvas: &mut Canvas, piece: &Piece, sign: Option<Glyph>, stroke: Option<Glyph>) {
        let boxed = |glyph: Glyph| self.font.bbox(glyph).unwrap_or_default();
        let mut x = piece.left;
        let mut glyphs: Vec<(Glyph, f32)> = Vec::new();
        if let Some(sign) = sign {
            glyphs.push((sign, x));
            x += boxed(sign).north_east.x + BIN;
        }
        if let Some(stroke) = stroke {
            let step = self.font.advance_width(stroke).unwrap_or(1.0).max(0.1);
            let count = ((piece.right - x) / step).floor().max(2.0) as u32;
            for index in 0..count {
                glyphs.push((stroke, x + step * index as f32));
            }
            x += step * count as f32;
        }
        let drop = glyphs
            .iter()
            .map(|(glyph, _)| -boxed(*glyph).south_west.y)
            .fold(f32::NEG_INFINITY, f32::max);
        if !drop.is_finite() {
            return;
        }
        let y = canvas.edge(piece.left, x, true) - CLEARANCE - drop;
        // The strokes run through the middle of the "tr".
        let middle = |glyph: Glyph| {
            let bounds = boxed(glyph);
            (bounds.south_west.y + bounds.north_east.y) / 2.0
        };
        for (glyph, x) in glyphs {
            let raise = match (sign, stroke) {
                (Some(sign), Some(stroke)) if glyph == stroke => middle(stroke) - middle(sign),
                _ => 0.0,
            };
            canvas.draw(
                self.font,
                piece.bar,
                Item::Glyph {
                    glyph,
                    at: Point::new(x, y + raise),
                },
            );
        }
    }

    fn octaves(&self, canvas: &mut Canvas) {
        for (kind, pieces) in &self.cut.octaves {
            let (Some(piece), Some(glyph)) = (self.here(pieces), octave_glyph(*kind)) else {
                continue;
            };
            let above = kind.octaves() > 0;
            let bounds = self.font.bbox(glyph).unwrap_or_default();
            let left = piece.left.min(self.width - bounds.north_east.x);
            let right = piece.right.max(left + bounds.north_east.x);
            let edge = canvas.edge(left, right, above);
            let (y, line, hook) = if above {
                let y = edge - CLEARANCE + bounds.south_west.y;
                (y, y - bounds.north_east.y, LINE_HOOK)
            } else {
                let y = edge + CLEARANCE + bounds.north_east.y;
                (y, y - bounds.south_west.y, -LINE_HOOK)
            };
            canvas.draw(
                self.font,
                piece.bar,
                Item::Glyph {
                    glyph,
                    at: Point::new(left, y),
                },
            );
            let inset = self.font.engraving_defaults().octave_line_thickness / 2.0;
            let line = if above { line + inset } else { line - inset };
            canvas.dashes(
                self.font,
                piece.bar,
                (left + bounds.north_east.x + DASH_GAP, right),
                line,
                piece.ends.then_some(hook),
            );
        }
    }

    /// Dynamics and hairpins below the staff, those close together at the
    /// same height.
    fn levels(&self, canvas: &mut Canvas) {
        let mut levels: Vec<Level> = Vec::new();
        let mut marks: Vec<(Position, f32, f32)> = Vec::new();
        for (system, bar, x, at, dynamic) in &self.cut.dynamics {
            if *system != self.system {
                continue;
            }
            let (width, height) = dynamic_size(self.font, dynamic);
            let (left, right) = (x - width / 2.0, x + width / 2.0);
            marks.push((*at, left, right));
            levels.push(Level {
                bar: *bar,
                left,
                right,
                rise: height - DYNAMIC_BASELINE,
                mark: LevelMark::Dynamic(dynamic),
            });
        }
        for hairpin in &self.cut.hairpins {
            if let Some(level) = self.hairpin(hairpin, &marks) {
                levels.push(level);
            }
        }
        levels.sort_by(|first, second| first.left.total_cmp(&second.left));
        for chain in chains(&levels, |level| (level.left, level.right)) {
            let middle = chain
                .iter()
                .map(|level| canvas.edge(level.left, level.right, false) + CLEARANCE + level.rise)
                .fold(f32::NEG_INFINITY, f32::max);
            for level in chain {
                self.level(canvas, level, middle);
            }
        }
    }

    /// A hairpin's part in this system, short of the dynamics at its ends.
    fn hairpin<'a>(&self, hairpin: &Hairpin, marks: &[(Position, f32, f32)]) -> Option<Level<'a>> {
        let piece = self.here(&hairpin.pieces)?;
        let length = |pieces: &[Piece]| -> f32 {
            pieces
                .iter()
                .map(|piece| (piece.right - piece.left).max(0.0))
                .sum()
        };
        let before: Vec<Piece> = hairpin
            .pieces
            .iter()
            .filter(|piece| piece.system < self.system)
            .copied()
            .collect();
        let total = length(&hairpin.pieces).max(f32::EPSILON);
        let from = length(&before) / total;
        let to = (length(&before) + piece.right - piece.left) / total;
        let opening = |along: f32| {
            let along = if hairpin.crescendo {
                along
            } else {
                1.0 - along
            };
            HAIRPIN_HALF * along.clamp(0.0, 1.0)
        };
        let (mut left, mut right) = (piece.left, piece.right);
        for (at, mark_left, mark_right) in marks {
            if hairpin.stretch.start == Some(*at) {
                left = left.max(mark_right + 0.3);
            } else if hairpin.stretch.start.is_none_or(|start| *at > start)
                && hairpin.stretch.last.is_some_and(|(last, _)| *at >= last)
            {
                right = right.min(mark_left - 0.3);
            }
        }
        right = right.max(left + 1.0);
        let mark = if hairpin.line {
            let words = if hairpin.crescendo { "cresc." } else { "dim." };
            let words = if piece.begins {
                words.to_string()
            } else {
                format!("({words})")
            };
            right = right.max(left + text_width(&words, TEXT_SIZE, TextStyle::Italic));
            LevelMark::Words(words)
        } else {
            LevelMark::Wedge(opening(from), opening(to))
        };
        Some(Level {
            bar: piece.bar,
            left,
            right,
            rise: HAIRPIN_HALF,
            mark,
        })
    }

    fn level(&self, canvas: &mut Canvas, level: &Level, middle: f32) {
        let font = self.font;
        let baseline = middle + DYNAMIC_BASELINE;
        match &level.mark {
            LevelMark::Dynamic(dynamic) => {
                let glyphs = dynamic_glyphs(dynamic);
                if let (true, Dynamic::Other(text)) = (glyphs.is_empty(), dynamic) {
                    let at = Point::new(level.left, baseline);
                    canvas.text(font, level.bar, text, at, TextStyle::Italic);
                }
                let mut x = level.left;
                for glyph in glyphs {
                    let bounds = font.bbox(*glyph).unwrap_or_default();
                    let at = Point::new(x - bounds.south_west.x, baseline);
                    canvas.draw(font, level.bar, Item::Glyph { glyph: *glyph, at });
                    x += bounds.width();
                }
            }
            LevelMark::Wedge(from, to) => {
                let thickness = font.engraving_defaults().hairpin_thickness;
                for side in [-1.0, 1.0] {
                    canvas.line(
                        font,
                        level.bar,
                        Point::new(level.left, middle + side * from),
                        Point::new(level.right, middle + side * to),
                        thickness,
                    );
                }
            }
            LevelMark::Words(words) => {
                let at = Point::new(level.left, baseline);
                canvas.text(font, level.bar, words, at, TextStyle::Italic);
                let width = text_width(words, TEXT_SIZE, TextStyle::Italic);
                let dashes = (level.left + width + DASH_GAP, level.right);
                canvas.dashes(font, level.bar, dashes, baseline - 0.2 * TEXT_SIZE, None);
            }
        }
    }

    /// Volta brackets, those side by side at the same height.
    fn voltas(&self, canvas: &mut Canvas) {
        let thickness = self.font.engraving_defaults().repeat_ending_line_thickness;
        let brackets: Vec<(&str, bool, &Piece)> = self
            .cut
            .voltas
            .iter()
            .filter_map(|(text, closes, pieces)| Some((*text, *closes, self.here(pieces)?)))
            .collect();
        for chain in chains(&brackets, |(_, _, piece)| (piece.left, piece.right)) {
            let y = chain
                .iter()
                .map(|(_, _, piece)| canvas.edge(piece.left, piece.right, true))
                .fold(f32::INFINITY, f32::min)
                - CLEARANCE
                - VOLTA_HOOK;
            for (text, closes, piece) in chain {
                let bar = piece.bar;
                let mut line = |from: Point, to: Point| {
                    canvas.line(self.font, bar, from, to, thickness);
                };
                line(Point::new(piece.left, y), Point::new(piece.right, y));
                if piece.begins {
                    let x = piece.left + thickness / 2.0;
                    line(Point::new(x, y), Point::new(x, y + VOLTA_HOOK));
                }
                if piece.ends && *closes {
                    let x = piece.right - thickness / 2.0;
                    line(Point::new(x, y), Point::new(x, y + VOLTA_HOOK));
                }
                if piece.begins {
                    let at = Point::new(piece.left + CLEARANCE, y + 0.3 + TEXT_SIZE * 0.72);
                    canvas.text(self.font, bar, text, at, TextStyle::Upright);
                }
            }
        }
    }
}

/// Neighbours (sorted by left edge) less than [`CHAIN_GAP`] apart,
/// together.
fn chains<Element>(
    elements: &[Element],
    edges: impl Fn(&Element) -> (f32, f32),
) -> Vec<&[Element]> {
    let mut chains = Vec::new();
    let mut start = 0;
    let mut reach = f32::NEG_INFINITY;
    for (index, element) in elements.iter().enumerate() {
        let (left, right) = edges(element);
        if index > start && left > reach + CHAIN_GAP {
            chains.push(&elements[start..index]);
            start = index;
        }
        reach = reach.max(right);
    }
    if start < elements.len() {
        chains.push(&elements[start..]);
    }
    chains
}

fn octave_glyph(kind: OctaveShiftKind) -> Option<Glyph> {
    Some(match kind.octaves() {
        1 => Glyph::OttavaAlta,
        -1 => Glyph::OttavaBassaVb,
        2 => Glyph::QuindicesimaAlta,
        -2 => Glyph::QuindicesimaBassaMb,
        3 => Glyph::VentiduesimaAlta,
        -3 => Glyph::VentiduesimaBassaMb,
        _ => return None,
    })
}

/// A dynamic's letters; none for one only text can show.
fn dynamic_glyphs(dynamic: &Dynamic) -> &'static [Glyph] {
    match dynamic {
        Dynamic::PPPPPP => &[Glyph::DynamicPPPPPP],
        Dynamic::PPPPP => &[Glyph::DynamicPPPPP],
        Dynamic::PPPP => &[Glyph::DynamicPPPP],
        Dynamic::PPP => &[Glyph::DynamicPPP],
        Dynamic::PP => &[Glyph::DynamicPP],
        Dynamic::P => &[Glyph::DynamicPiano],
        Dynamic::MP => &[Glyph::DynamicMP],
        Dynamic::MF => &[Glyph::DynamicMF],
        Dynamic::F => &[Glyph::DynamicForte],
        Dynamic::FF => &[Glyph::DynamicFF],
        Dynamic::FFF => &[Glyph::DynamicFFF],
        Dynamic::FFFF => &[Glyph::DynamicFFFF],
        Dynamic::FFFFF => &[Glyph::DynamicFFFFF],
        Dynamic::FFFFFF => &[Glyph::DynamicFFFFFF],
        Dynamic::FP => &[Glyph::DynamicFortePiano],
        Dynamic::PF => &[Glyph::DynamicPF],
        Dynamic::SF => &[Glyph::DynamicSforzando1],
        Dynamic::SFP => &[Glyph::DynamicSforzandoPiano],
        Dynamic::SFPP => &[Glyph::DynamicSforzandoPianissimo],
        Dynamic::SFZ => &[Glyph::DynamicSforzato],
        // No ligature: "s", "ff".
        Dynamic::SFF => &[Glyph::DynamicSforzando, Glyph::DynamicFF],
        Dynamic::SFFZ => &[Glyph::DynamicSforzatoFF],
        Dynamic::SFZP => &[Glyph::DynamicSforzatoPiano],
        Dynamic::RF => &[Glyph::DynamicRinforzando1],
        Dynamic::RFZ => &[Glyph::DynamicRinforzando2],
        Dynamic::FZ => &[Glyph::DynamicForzando],
        Dynamic::N => &[Glyph::DynamicNiente],
        Dynamic::Other(_) => &[],
    }
}

/// A dynamic's width, and its height over the baseline.
fn dynamic_size(font: &SmuflFont, dynamic: &Dynamic) -> (f32, f32) {
    if let Dynamic::Other(text) = dynamic {
        let width = text_width(text, TEXT_SIZE, TextStyle::Italic);
        return (width, 0.72 * TEXT_SIZE);
    }
    dynamic_glyphs(dynamic)
        .iter()
        .filter_map(|glyph| font.bbox(*glyph))
        .fold((0.0, 0.0), |(width, height), bounds| {
            (width + bounds.width(), bounds.north_east.y.max(height))
        })
}

/// How wide the dynamics of a plan bar are, by time (the widest track's).
fn dynamic_widths(font: &SmuflFont, plans: &[StaffPlan], bar: usize) -> HashMap<u32, f32> {
    let mut widths = HashMap::new();
    for plan in plans {
        let dynamics = &plan.spanners.dynamics;
        let first = dynamics.partition_point(|(at, _)| at.bar < bar);
        for (at, dynamic) in dynamics[first..].iter().take_while(|(at, _)| at.bar == bar) {
            let (width, _) = dynamic_size(font, dynamic);
            let slot = widths.entry(at.tick).or_insert(0.0_f32);
            *slot = slot.max(width);
        }
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skylines_keep_the_outermost_marks() {
        let mut skyline = Skyline::new(10.0);
        assert_eq!(skyline.edge(0.0, 10.0, true), None);
        skyline.add((2.0, 3.0), (-1.0, 2.0));
        skyline.add((2.5, 5.0), (0.0, 6.0));
        assert_eq!(skyline.edge(0.0, 10.0, true), Some(-1.0));
        assert_eq!(skyline.edge(3.5, 4.0, true), Some(0.0));
        assert_eq!(skyline.edge(2.0, 2.25, false), Some(2.0));
        assert_eq!(skyline.edge(6.0, 9.0, false), None);
        // Past the edges: the last bins.
        skyline.add((-5.0, -4.0), (-9.0, 0.0));
        skyline.add((40.0, 50.0), (-8.0, 0.0));
        assert_eq!(skyline.edge(-1.0, 0.1, true), Some(-9.0));
        assert_eq!(skyline.edge(99.0, 98.0, true), Some(-8.0));
    }

    #[test]
    fn times_are_at_columns_or_between() {
        let bar = BarPlaces {
            start: 10.0,
            end: 30.0,
            right: 31.0,
            content: 10.0,
            end_tick: 400,
            columns: vec![(0, 12.0), (200, 20.0)],
            beats: Vec::new(),
            numbers: Vec::new(),
        };
        assert_eq!(bar.x_at(0), 12.0);
        assert_eq!(bar.x_at(100), 16.0);
        assert_eq!(bar.x_at(200), 20.0);
        assert_eq!(bar.x_at(300), 25.0);
        assert_eq!(bar.x_at(400), 30.0);
        assert_eq!(bar.x_at(999), 30.0);
        let empty = BarPlaces {
            columns: Vec::new(),
            ..bar
        };
        assert_eq!(empty.x_at(200), 20.0);
    }

    #[test]
    fn close_marks_make_a_chain() {
        let marks = [
            (0.0, 2.0),
            (3.0, 4.0),
            (9.0, 12.0),
            (10.0, 11.0),
            (13.0, 14.0),
        ];
        let chains = chains(&marks, |mark| *mark);
        let lengths: Vec<usize> = chains.iter().map(|chain| chain.len()).collect();
        assert_eq!(lengths, vec![2, 3]);
        assert!(super::chains(&[] as &[(f32, f32)], |mark| *mark).is_empty());
    }
}
