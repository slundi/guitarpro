//! Staff plans → a scene. Bars are measured and broken into systems
//! (greedily by width, at the layout file's breaks, or a fixed number per
//! system), then justified: every beat column's duration space is
//! stretched by one factor, never below its content (springs). A system
//! stacks the shown tracks, each a standard staff and/or a tab; all of
//! them share the beat columns (every voice of every track, by onset) and
//! the barlines run through each track's own staves. Beams, tuplets, grace
//! notes and ties; slurs, lines and dynamics around them; fret numbers and the tab's rhythm. Systems go on pages,
//! or one under the other.

mod beams;
mod chord;
mod grace;
mod signs;
mod spanners;
mod strokes;
mod tab;
mod ties;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

use guitarpro::model::optimized::note::{NoteValue, StemDirection};
use guitarpro::model::optimized::timeline::BarlineStyle;
use guitarpro::model::optimized::track::MeasureRepeatKind;

use self::beams::{BeamReach, TupletSpan, draw_beams, draw_beams_reaching, draw_tuplets};
use self::chord::{ChordInput, ChordLayout, StemPlace, draw_stem, rest_shift, stem_up};
use self::spanners::{
    BarPlaces, BeatPlace, Drawing, HEAD_WIDTH, NumberPlace, draw_spanners, row_widths,
};
use self::tab::{LineGap, RhythmBeat, TabGeometry};
use self::ties::{Arc, PlacedHead, SystemFrame, arc_shape, draw_tie_ins, draw_ties, tie_above};
use crate::heading::Headings;
use crate::options::RenderOptions;
use crate::prepare::{
    BarContent, BreakKind, Join, NoteRef, PlannedBar, PlannedBeat, PlannedGrace, PlannedNote,
    PlannedTuplet, PlannedVoice, RepeatSign, Roll, StaffPlan, repeat_span,
};
use crate::scene::{
    BarScene, Item, NotePlace, Page, Rgb, Scene, StaffKind, StaffPlace, SystemScene,
};
use crate::smufl::{Glyph, Point, SmuflFont};

/// Space around the music in a continuous layout, in staff spaces.
const PAGE_MARGIN: f32 = 1.0;
/// Space between one system's lowest item and the next one's highest.
const SYSTEM_GAP: f32 = 2.5;
/// Space before a system's clef.
const CLEF_MARGIN: f32 = 0.5;
/// Space after the clef, the key and the time signature.
const SIGN_GAP: f32 = 0.8;
/// Space after a barline before the bar's first beat.
const BAR_PADDING: f32 = 1.0;
/// Space a bar's last beat keeps before the barline.
const BAR_END_PADDING: f32 = 0.5;
/// Space between a barline and a clef, key or time change after it.
const CHANGE_MARGIN: f32 = 0.6;
/// The narrowest bar (whole-bar rests and repeat signs are centred in it).
const MIN_BAR_WIDTH: f32 = 5.0;
/// Space between grace notes and their beat.
const GRACE_GAP: f32 = 0.3;
/// Room left of the staves for the bracket joining a score and its tab.
const BRACKET_ROOM: f32 = 1.0;
/// Where the number over a sign of two or four bars goes.
const REPEAT_NUMBER_Y: f32 = -1.5;
/// The least distance from the standard staff's bottom line to the tab's
/// top line.
const STAFF_DISTANCE: f32 = 3.0;
/// The least space between the standard staff's lowest item and the tab's
/// highest.
const STAFF_ITEM_GAP: f32 = 1.0;
/// The least distance from a track's bottom line to the next track's top
/// line.
const TRACK_DISTANCE: f32 = 6.0;
/// The least space between a track's lowest item and the next track's
/// highest.
const TRACK_ITEM_GAP: f32 = 1.5;
/// The least distance from a system's bottom line to the next one's top
/// line when they hold several tracks (farther than tracks in a system).
const SYSTEM_DISTANCE: f32 = TRACK_DISTANCE + 2.0;
/// The last system is stretched to the full width when its natural width
/// is at least this share of it.
const LAST_SYSTEM_FILL: f32 = 0.3;
/// Space between two marks of a row: dynamics, chords, syllables.
const MARK_GAP: f32 = 0.5;
/// Room for a slide into or out of a note, or to the next one.
const SLIDE_ROOM: f32 = 1.2;
/// Room for each part of a bend.
const BEND_ROOM: f32 = 1.0;
/// The tab's grace notes, of its fret numbers' size.
const TAB_GRACE_SCALE: f32 = 0.7;
/// The most a system's duration spaces are stretched.
const MAX_STRETCH: f32 = 1024.0;

/// Where the systems go.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum Frame {
    Pages(PageFrame),
    /// No pages, systems wrapped to this width (margins included).
    Wrapped(f32),
    /// No pages, every bar on one system (unless a fixed number per
    /// system is asked).
    Line,
}

/// A page and its margins, in staff spaces.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct PageFrame {
    pub width: f32,
    pub height: f32,
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    /// Millimetres per staff space.
    pub millimetres: f32,
}

impl Frame {
    /// The width systems are broken and justified to.
    fn line_width(&self) -> Option<f32> {
        match self {
            Frame::Pages(page) => Some(page.width - page.left - page.right),
            Frame::Wrapped(width) => Some(width - 2.0 * PAGE_MARGIN),
            Frame::Line => None,
        }
    }
}

pub(crate) fn layout(
    plans: &[StaffPlan],
    font: &SmuflFont,
    options: &RenderOptions,
    frame: &Frame,
    breaks: &BTreeMap<usize, BreakKind>,
    headings: &Headings,
) -> Scene {
    let indent = frame
        .line_width()
        .map_or(0.0, |width| headings.indent(width));
    let setup = Setup::new(font, plans, options);
    let bar_count = plans.first().map_or(0, |plan| plan.bars.len());
    let systems = break_systems(
        &setup,
        plans,
        frame,
        options.bars_per_system,
        breaks,
        bar_count,
        indent,
    );
    let line_width = frame.line_width();
    let mut heads: Vec<HashMap<NoteRef, PlacedHead>> = vec![HashMap::new(); plans.len()];
    let last = systems.len().saturating_sub(1);
    let mut drafts: Vec<SystemDraft> = Vec::with_capacity(systems.len());
    for (index, planned) in systems.iter().enumerate() {
        let mut springs = Vec::new();
        let mut draft = layout_system(&setup, plans, planned, index, 1.0, &mut heads, &mut springs);
        let room = if index == 0 { indent } else { 0.0 };
        if let Some(target) = line_width.map(|width| width - room) {
            let natural = draft.width;
            if natural < target && (index < last || natural >= LAST_SYSTEM_FILL * target) {
                let stretch = stretch_for(&springs, natural, target);
                draft = layout_system(
                    &setup,
                    plans,
                    planned,
                    index,
                    stretch,
                    &mut heads,
                    &mut Vec::new(),
                );
            }
        }
        drafts.push(draft);
    }

    for track in 0..plans.len() {
        draw_cross_beams(font, &mut drafts, track);
    }

    let frames: Vec<SystemFrame> = drafts
        .iter()
        .map(|draft| SystemFrame {
            width: draft.width,
            music_start: draft.music_start,
        })
        .collect();
    // Each plan bar's system and place in it.
    let mut places: Vec<(usize, usize)> = vec![(0, 0); bar_count];
    for (system, planned) in systems.iter().enumerate() {
        for (offset, position) in planned.bars.clone().enumerate() {
            if let Some(slot) = places.get_mut(position) {
                *slot = (system, offset);
            }
        }
    }
    let bar_starts: Vec<f32> = drafts
        .iter()
        .filter_map(|draft| draft.tracks.first())
        .flat_map(|layer| layer.bars.iter().map(|bar| bar.places.start))
        .collect();
    for (track, plan) in plans.iter().enumerate() {
        let Some(track_heads) = heads.get(track) else {
            continue;
        };
        let mut place = |bar: usize, item: Item| {
            if let Some((system, offset)) = places.get(bar)
                && let Some(track_bar) = drafts
                    .get_mut(*system)
                    .and_then(|draft| draft.tracks.get_mut(track))
                    .and_then(|layer| layer.bars.get_mut(*offset))
            {
                track_bar.score.push(item);
            }
        };
        draw_ties(font, &plan.ties, track_heads, &frames, &mut place);
        draw_tie_ins(font, &plan.tie_ins, track_heads, &bar_starts, &mut place);
    }
    for (track, (plan, track_setup)) in plans.iter().zip(&setup.tracks).enumerate() {
        let Some(track_heads) = heads.get(track) else {
            continue;
        };
        draw_spanners(
            &Drawing {
                font,
                setup: track_setup,
                plan,
                systems: &systems,
                heads: track_heads,
                track,
                letters: options.hammer_letters,
            },
            &mut drafts,
        );
    }

    let mut scenes: Vec<SystemScene> = drafts
        .into_iter()
        .zip(&systems)
        .map(|(draft, planned)| place_system(&setup, plans, &heads, planned.bars.start, draft))
        .collect();
    for (scene, planned) in scenes.iter_mut().zip(&systems) {
        scene.new_page = planned.new_page;
        headings.number_bars(scene, font);
    }
    if let Some(first) = scenes.first_mut() {
        let tracks: Vec<usize> = plans.iter().map(|plan| plan.track).collect();
        headings.name_tracks(first, &tracks, indent);
    }
    let new_pages: Vec<bool> = systems.iter().map(|planned| planned.new_page).collect();
    arrange(
        font,
        frame,
        scenes,
        &new_pages,
        plans.len() > 1,
        headings,
        indent,
    )
}

/// A run of a beam across barlines within one system.
struct BeamSegment {
    system: usize,
    /// The bar (in the system) it starts in, which draws it.
    bar: usize,
    stems: Vec<StemPlace>,
    /// It comes from the system before / goes on to the next.
    from_left: bool,
    to_right: bool,
}

/// Beams across barlines, once every system is laid out: the pieces the
/// bars left (`TrackBar::beam_parts`) joined in score order, by voice.
/// One beam within a system; split by a system break, it runs to the
/// system's end and on from the next system's music start, each piece
/// sloped on its own.
fn draw_cross_beams(font: &SmuflFont, drafts: &mut [SystemDraft], track: usize) {
    let mut open: BTreeMap<u8, Vec<BeamSegment>> = BTreeMap::new();
    let mut finished: Vec<BeamSegment> = Vec::new();
    for (system, draft) in drafts.iter_mut().enumerate() {
        let Some(layer) = draft.tracks.get_mut(track) else {
            continue;
        };
        for (bar, track_bar) in layer.bars.iter_mut().enumerate() {
            for part in std::mem::take(&mut track_bar.beam_parts) {
                let mut segments = match open.remove(&part.voice) {
                    Some(segments) if part.head => segments,
                    Some(segments) => {
                        finished.extend(segments);
                        Vec::new()
                    }
                    None => Vec::new(),
                };
                match segments.last_mut() {
                    Some(segment) if segment.system == system => segment.stems.extend(part.stems),
                    Some(segment) => {
                        segment.to_right = true;
                        segments.push(BeamSegment {
                            system,
                            bar,
                            stems: part.stems,
                            from_left: true,
                            to_right: false,
                        });
                    }
                    None => segments.push(BeamSegment {
                        system,
                        bar,
                        stems: part.stems,
                        from_left: false,
                        to_right: false,
                    }),
                }
                if part.tail {
                    open.insert(part.voice, segments);
                } else {
                    finished.extend(segments);
                }
            }
        }
    }
    finished.extend(open.into_values().flatten());
    for segment in finished {
        let Some(draft) = drafts.get_mut(segment.system) else {
            continue;
        };
        let reach = BeamReach {
            left: segment.from_left.then_some(draft.music_start),
            right: segment.to_right.then_some(draft.width),
        };
        if let Some(track_bar) = draft
            .tracks
            .get_mut(track)
            .and_then(|layer| layer.bars.get_mut(segment.bar))
        {
            draw_beams_reaching(font, &segment.stems, reach, &mut track_bar.score);
        }
    }
}

/// Systems one under the other: each below the previous one's lowest item
/// by [`SYSTEM_GAP`], and with several tracks its top line at least
/// [`SYSTEM_DISTANCE`] below the previous one's bottom line.
struct Stack {
    /// The highest the next system's items may go.
    cursor: f32,
    /// The previous system's bottom line.
    line: Option<f32>,
    several: bool,
}

impl Stack {
    fn new(top: f32, several: bool) -> Self {
        Stack {
            cursor: top,
            line: None,
            several,
        }
    }

    /// The origin y of `system`, whose items start at `top`.
    fn origin_y(&self, system: &SystemScene, top: f32) -> f32 {
        let y = self.cursor - top;
        match (self.several, self.line, system.staves.first()) {
            (true, Some(line), Some(first)) => y.max(line + SYSTEM_DISTANCE - first.top),
            _ => y,
        }
    }

    /// Puts `system` at `y`, its items reaching `bottom` below its origin.
    fn place(&mut self, system: &mut SystemScene, x: f32, y: f32, bottom: f32) {
        system.origin = Point::new(x, y);
        self.cursor = y + bottom + SYSTEM_GAP;
        self.line = system.staves.last().map(|staff| y + staff.bottom());
    }
}

/// The systems on pages, or one under the other.
fn arrange(
    font: &SmuflFont,
    frame: &Frame,
    systems: Vec<SystemScene>,
    new_pages: &[bool],
    several: bool,
    headings: &Headings,
    indent: f32,
) -> Scene {
    let mut scene = Scene::default();
    match frame {
        Frame::Pages(page) => {
            scene.millimetres_per_space = Some(page.millimetres);
            let limit = headings.limit(page);
            let (mut items, top_of_music) = headings.top(page);
            let mut stack = Stack::new(top_of_music, several);
            let mut first = 0;
            for (index, mut system) in systems.into_iter().enumerate() {
                let (top, bottom) = system.vertical_extent(font);
                let new_page = new_pages.get(index).copied().unwrap_or(false);
                let mut y = stack.origin_y(&system, top);
                if index > first && (new_page || y + bottom > limit) {
                    scene.pages.push(Page {
                        width: page.width,
                        height: page.height,
                        systems: first..index,
                        items: std::mem::take(&mut items),
                    });
                    first = index;
                    stack = Stack::new(page.top, several);
                    y = stack.origin_y(&system, top);
                }
                let left = page.left + if index == 0 { indent } else { 0.0 };
                stack.place(&mut system, left, y, bottom);
                scene.systems.push(system);
            }
            scene.pages.push(Page {
                width: page.width,
                height: page.height,
                systems: first..scene.systems.len(),
                items,
            });
            headings.bottom(&mut scene.pages, page);
        }
        Frame::Wrapped(_) | Frame::Line => {
            let mut width: f32 = match frame {
                Frame::Wrapped(width) => *width,
                _ => 0.0,
            };
            let mut stack = Stack::new(PAGE_MARGIN, several);
            for mut system in systems {
                let (top, bottom) = system.vertical_extent(font);
                let y = stack.origin_y(&system, top);
                stack.place(&mut system, PAGE_MARGIN, y, bottom);
                width = width.max(system.width + 2.0 * PAGE_MARGIN);
                scene.systems.push(system);
            }
            scene.pages.push(Page {
                width,
                height: stack.cursor - SYSTEM_GAP + PAGE_MARGIN,
                systems: 0..scene.systems.len(),
                items: Vec::new(),
            });
        }
    }
    scene
}

/// A system to lay out: its bars (positions in the plans), and whether it
/// starts a new page.
#[derive(Clone, Debug, PartialEq)]
struct SystemPlan {
    bars: Range<usize>,
    new_page: bool,
}

/// The systems: a fixed number of bars each (restarting at a break hint),
/// every bar on one line, or as many bars as fit the line width (breaking
/// at the hints too).
fn break_systems(
    setup: &Setup,
    plans: &[StaffPlan],
    frame: &Frame,
    fixed: Option<u16>,
    breaks: &BTreeMap<usize, BreakKind>,
    bar_count: usize,
    indent: f32,
) -> Vec<SystemPlan> {
    let pages = matches!(frame, Frame::Pages(_));
    let mut systems = Vec::new();
    let mut push = |bars: Range<usize>| {
        let new_page = pages && breaks.get(&bars.start) == Some(&BreakKind::Page);
        systems.push(SystemPlan { bars, new_page });
    };
    match (fixed, frame.line_width()) {
        (None, None) => push(0..bar_count),
        (Some(per), _) => {
            let per = usize::from(per.max(1));
            let mut start = 0;
            for position in 1..bar_count {
                if breaks.contains_key(&position) {
                    push(start..position);
                    start = position;
                } else if position - start >= per {
                    let at = break_before(plans, start, position);
                    push(start..at);
                    start = at;
                }
            }
            push(start..bar_count);
        }
        (None, Some(line)) => {
            let opener = |position: usize| {
                start_width(setup, plans, position) + measure_bar(setup, plans, position, true)
            };
            let mut start = 0;
            let mut width = opener(0);
            for position in 1..bar_count {
                let more = measure_bar(setup, plans, position, false);
                if breaks.contains_key(&position) {
                    push(start..position);
                    start = position;
                    width = opener(position);
                } else if width + more > line - if start == 0 { indent } else { 0.0 } {
                    let at = break_before(plans, start, position);
                    push(start..at);
                    start = at;
                    width = opener(at)
                        + (at + 1..=position)
                            .map(|carried| measure_bar(setup, plans, carried, false))
                            .sum::<f32>();
                } else {
                    width += more;
                }
            }
            push(start..bar_count);
        }
    }
    systems
}

/// Where to end the system starting at `start` that is full before
/// `position`: there, or earlier so a repeat sign's bars stay together.
fn break_before(plans: &[StaffPlan], start: usize, position: usize) -> usize {
    let joined = |at: usize| {
        plans.iter().any(|plan| {
            matches!(
                plan.bars.get(at).map(|bar| &bar.content),
                Some(BarContent::Repeat(RepeatSign {
                    place: Some(1..),
                    ..
                }))
            )
        })
    };
    (start + 1..=position)
        .rev()
        .find(|&at| !joined(at))
        .unwrap_or(position)
}

/// The width of the signs opening a system at `position` (with the space
/// before them): where its music starts.
fn start_width(setup: &Setup, plans: &[StaffPlan], position: usize) -> f32 {
    let mut layers: Vec<TrackLayer> = plans.iter().map(|_| TrackLayer::default()).collect();
    start_signs(setup, plans, position, &mut layers)
}

/// The natural width of the bar at `position`, opening a system or not.
fn measure_bar(setup: &Setup, plans: &[StaffPlan], position: usize, opens: bool) -> f32 {
    let context = BarContext {
        font: setup.font,
        setup,
        plans,
        position,
        system: 0,
        system_start: if opens { position } else { 0 },
        system_end: position + 1,
        stretch: 1.0,
    };
    let mut bars: Vec<TrackBar> = plans.iter().map(|_| TrackBar::default()).collect();
    let mut gaps: Vec<Vec<LineGap>> = vec![Vec::new(); plans.len()];
    let mut heads: Vec<HashMap<NoteRef, PlacedHead>> = vec![HashMap::new(); plans.len()];
    let mut springs = BarSprings::default();
    layout_bar(
        &context,
        opens,
        0.0,
        &mut BarOutput {
            bars: &mut bars,
            gaps: &mut gaps,
            heads: &mut heads,
            springs: &mut springs,
        },
    )
}

/// A beat column's horizontal room: `fixed` (its content left of the beat)
/// plus its duration space `ideal` (times the stretch), at least `min`.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Spring {
    fixed: f32,
    ideal: f32,
    min: f32,
}

impl Spring {
    /// From its beat to where the next column starts.
    fn advance(&self, stretch: f32) -> f32 {
        (self.ideal * stretch).max(self.min)
    }
}

/// A bar's content width as a function of the stretch: `lead` before its
/// columns, `tail` after them, at least `floor`.
#[derive(Clone, Debug, Default, PartialEq)]
struct BarSprings {
    lead: f32,
    columns: Vec<Spring>,
    tail: f32,
    floor: f32,
}

impl BarSprings {
    /// A bar with no beat (whole-bar rests, repeat signs): stretches as
    /// one column of [`MIN_BAR_WIDTH`].
    fn whole_bar() -> Self {
        BarSprings {
            lead: 0.0,
            columns: vec![Spring {
                fixed: 0.0,
                ideal: MIN_BAR_WIDTH,
                min: MIN_BAR_WIDTH,
            }],
            tail: 0.0,
            floor: 0.0,
        }
    }

    /// Makes the last column at least `missing` wider than it is at
    /// stretch 1; returns how much wider that makes it at `stretch`.
    fn widen(&mut self, missing: f32, stretch: f32) -> f32 {
        let Some(spring) = self.columns.last_mut() else {
            return 0.0;
        };
        let before = spring.advance(stretch);
        spring.min = spring.ideal.max(spring.min) + missing;
        spring.advance(stretch) - before
    }

    fn width(&self, stretch: f32) -> f32 {
        let columns: f32 = self
            .columns
            .iter()
            .map(|spring| spring.fixed + spring.advance(stretch))
            .sum();
        (self.lead + columns + self.tail).max(self.floor)
    }
}

/// The stretch that makes a system of `natural` width (at stretch 1) as
/// wide as `target`: 1 when it already is, [`MAX_STRETCH`] at most.
fn stretch_for(springs: &[BarSprings], natural: f32, target: f32) -> f32 {
    let base: f32 = springs.iter().map(|bar| bar.width(1.0)).sum();
    let width = |stretch: f32| -> f32 {
        natural - base + springs.iter().map(|bar| bar.width(stretch)).sum::<f32>()
    };
    if width(1.0) >= target {
        return 1.0;
    }
    let mut high = 2.0;
    while width(high) < target {
        if high >= MAX_STRETCH {
            return MAX_STRETCH;
        }
        high *= 2.0;
    }
    let mut low = 1.0;
    for _ in 0..50 {
        let middle = (low + high) / 2.0;
        if width(middle) < target {
            low = middle;
        } else {
            high = middle;
        }
    }
    high
}

/// A track as every system draws it.
struct TrackSetup {
    /// The standard staff is drawn.
    score: bool,
    tab: Option<TabGeometry>,
    /// Each tied-to note's tie start (to hide it on the tab when both are
    /// in the same system).
    tie_starts: HashMap<NoteRef, NoteRef>,
}

/// What every system is drawn with.
struct Setup<'a> {
    font: &'a SmuflFont,
    tracks: Vec<TrackSetup>,
    /// Where the staves start (after the bracket's room when a track shows
    /// a score and its tab).
    staff_left: f32,
}

impl<'a> Setup<'a> {
    fn new(font: &'a SmuflFont, plans: &[StaffPlan], options: &RenderOptions) -> Self {
        let tracks: Vec<TrackSetup> = plans
            .iter()
            .map(|plan| TrackSetup {
                score: plan.score,
                tab: plan.tab.as_ref().map(|tab| TabGeometry::new(tab, options)),
                tie_starts: plan
                    .ties
                    .iter()
                    .filter_map(|tie| tie.end.map(|end| (end, tie.start)))
                    .collect(),
            })
            .collect();
        let staff_left = if tracks
            .iter()
            .any(|track| track.score && track.tab.is_some())
        {
            BRACKET_ROOM
        } else {
            0.0
        };
        Setup {
            font,
            tracks,
            staff_left,
        }
    }
}

/// A barline, drawn once the staves are placed.
#[derive(Copy, Clone, Debug)]
enum BarlineKind {
    RepeatOpen,
    Right {
        style: BarlineStyle,
        repeat_close: bool,
        last: bool,
    },
}

#[derive(Copy, Clone, Debug)]
struct PendingBarline {
    /// Where in the bar's standard-staff items the barline goes.
    index: usize,
    x: f32,
    kind: BarlineKind,
}

/// What a bar draws for one track: on its standard staff (y = 0 its top
/// line), on its tab (top string at y = 0), and its barlines to draw.
#[derive(Default)]
struct TrackBar {
    score: Vec<Item>,
    tab: Vec<Item>,
    barlines: Vec<PendingBarline>,
    /// Pieces of beams across its barlines, drawn once every system is
    /// laid out ([`draw_cross_beams`]).
    beam_parts: Vec<BeamPart>,
    /// Where its times and beats are, for what goes over them.
    places: BarPlaces,
}

/// A bar's piece of a beam across a barline: its voice, the stems.
struct BeamPart {
    voice: u8,
    /// It goes on from the bar before, and into the next one.
    head: bool,
    tail: bool,
    stems: Vec<StemPlace>,
}

/// What a system draws for one track before the staves are placed.
#[derive(Default)]
struct TrackLayer {
    /// Staff lines, clef, key and time at the start (standard staff).
    items: Vec<Item>,
    /// The tab's clef and time at the start.
    tab_items: Vec<Item>,
    gaps: Vec<LineGap>,
    bars: Vec<TrackBar>,
}

/// A laid-out system before its tracks are stacked.
struct SystemDraft {
    width: f32,
    music_start: f32,
    /// Its bars' indices in the score.
    indices: Vec<u16>,
    tracks: Vec<TrackLayer>,
}

/// The signs opening a system at `position` on each track: clef (and the
/// TAB clef), key, time signature when it changes; returns where the
/// music starts.
fn start_signs(
    setup: &Setup,
    plans: &[StaffPlan],
    position: usize,
    layers: &mut [TrackLayer],
) -> f32 {
    let font = setup.font;
    let mut x = setup.staff_left + CLEF_MARGIN;
    let mut clef_width: f32 = 0.0;
    for ((track, plan), layer) in setup.tracks.iter().zip(plans).zip(layers.iter_mut()) {
        let Some(bar) = plan.bars.get(position) else {
            continue;
        };
        if track.score {
            clef_width = clef_width.max(signs::clef(font, bar.clef, false, x, &mut layer.items));
        }
        if let Some(geometry) = &track.tab {
            clef_width = clef_width.max(tab::clef(font, geometry, x, &mut layer.tab_items));
        }
    }
    x += clef_width + SIGN_GAP;
    let mut key_width: f32 = 0.0;
    for ((track, plan), layer) in setup.tracks.iter().zip(plans).zip(layers.iter_mut()) {
        let Some(bar) = plan.bars.get(position).filter(|_| track.score) else {
            continue;
        };
        let width = if bar.key_changed {
            signs::key_change(
                font,
                bar.clef,
                bar.previous_key,
                bar.key_fifths,
                x,
                &mut layer.items,
            )
        } else {
            signs::key(font, bar.clef, bar.key_fifths, x, &mut layer.items)
        };
        key_width = key_width.max(width);
    }
    if key_width > 0.0 {
        x += key_width + SIGN_GAP;
    }
    let time_changed = plans
        .first()
        .and_then(|plan| plan.bars.get(position))
        .filter(|bar| bar.time_changed)
        .map(|bar| bar.time);
    if let Some(time) = time_changed {
        let mut width: f32 = 0.0;
        for (track, layer) in setup.tracks.iter().zip(layers.iter_mut()) {
            if track.score {
                width = width.max(signs::time(font, time, x, &mut layer.items));
            }
            if let Some(geometry) = &track.tab {
                width = width.max(tab::time(font, geometry, time, x, &mut layer.tab_items));
            }
        }
        x += width + SIGN_GAP;
    }
    x
}

fn layout_system(
    setup: &Setup,
    plans: &[StaffPlan],
    planned: &SystemPlan,
    system: usize,
    stretch: f32,
    heads: &mut [HashMap<NoteRef, PlacedHead>],
    springs: &mut Vec<BarSprings>,
) -> SystemDraft {
    let font = setup.font;
    let mut layers: Vec<TrackLayer> = plans.iter().map(|_| TrackLayer::default()).collect();
    let first = planned.bars.start;
    let mut x = start_signs(setup, plans, first, &mut layers);
    let music_start = x;
    let mut gaps: Vec<Vec<LineGap>> = vec![Vec::new(); plans.len()];
    let mut indices = Vec::with_capacity(planned.bars.len());
    for position in planned.bars.clone() {
        let context = BarContext {
            font,
            setup,
            plans,
            position,
            system,
            system_start: first,
            system_end: planned.bars.end,
            stretch,
        };
        let mut bars: Vec<TrackBar> = plans.iter().map(|_| TrackBar::default()).collect();
        let mut bar_springs = BarSprings::default();
        x = layout_bar(
            &context,
            position == first,
            x,
            &mut BarOutput {
                bars: &mut bars,
                gaps: &mut gaps,
                heads,
                springs: &mut bar_springs,
            },
        );
        springs.push(bar_springs);
        for (layer, bar) in layers.iter_mut().zip(bars) {
            layer.bars.push(bar);
        }
        if let Some(bar) = plans.first().and_then(|plan| plan.bars.get(position)) {
            indices.push(bar.index);
        }
    }

    let thickness = font.engraving_defaults().staff_line_thickness;
    for ((track, layer), track_gaps) in setup.tracks.iter().zip(layers.iter_mut()).zip(gaps) {
        layer.gaps = track_gaps;
        if !track.score {
            continue;
        }
        for line in 0..5 {
            let y = line as f32;
            layer.items.insert(
                0,
                Item::Line {
                    from: Point::new(setup.staff_left, y),
                    to: Point::new(x, y),
                    thickness,
                },
            );
        }
    }
    SystemDraft {
        width: x,
        music_start,
        indices,
        tracks: layers,
    }
}

/// The highest and lowest y of some items, and of `staves` (top line,
/// bottom line) when given.
fn items_extent<'a>(
    font: &SmuflFont,
    items: impl IntoIterator<Item = &'a Item>,
    staves: (f32, f32),
) -> (f32, f32) {
    items
        .into_iter()
        .map(|item| item.bounds(font))
        .fold(staves, |(top, bottom), bounds| {
            (
                top.min(bounds.south_west.y),
                bottom.max(bounds.north_east.y),
            )
        })
}

/// Stacks a system's tracks: in each, the tab under the standard staff
/// (clear of its lowest item), its lines, bracket and barlines; each track
/// under the one before (clear of its lowest item); a line joining every
/// staff at the system's start.
fn place_system(
    setup: &Setup,
    plans: &[StaffPlan],
    heads: &[HashMap<NoteRef, PlacedHead>],
    first_bar: usize,
    draft: SystemDraft,
) -> SystemScene {
    let font = setup.font;
    let mut system = SystemScene {
        width: draft.width,
        music_start: draft.music_start,
        bars: draft
            .indices
            .iter()
            .map(|index| BarScene {
                index: *index,
                ..BarScene::default()
            })
            .collect(),
        ..SystemScene::default()
    };
    if let (Some(plan), Some(layer)) = (plans.first(), draft.tracks.first()) {
        let bars = plan.bars.iter().skip(first_bar).zip(&layer.bars);
        for (scene, (bar, drawn)) in system.bars.iter_mut().zip(bars) {
            scene.left = drawn.places.start;
            scene.right = drawn.places.right;
            scene.columns = drawn
                .places
                .columns
                .iter()
                .map(|(tick, x)| (common_tick(*tick, bar.quarter), x + HEAD_WIDTH / 2.0))
                .collect();
        }
    }
    for (offset, scene) in system.bars.iter_mut().enumerate() {
        scene.repeats = plans
            .iter()
            .filter(|plan| {
                plan.bars
                    .get(first_bar + offset)
                    .is_some_and(|bar| matches!(bar.content, BarContent::Repeat(_)))
            })
            .map(|plan| plan.track)
            .collect();
    }
    // The previous track's bottom line and lowest item.
    let mut previous: Option<(f32, f32)> = None;
    for (((track, plan), track_heads), layer) in
        setup.tracks.iter().zip(plans).zip(heads).zip(draft.tracks)
    {
        let TrackLayer {
            mut items,
            tab_items,
            gaps,
            bars,
        } = layer;
        let mut bar_scores: Vec<Vec<Item>> = Vec::with_capacity(bars.len());
        let mut bar_tabs: Vec<Vec<Item>> = Vec::with_capacity(bars.len());
        let mut barlines: Vec<Vec<PendingBarline>> = Vec::with_capacity(bars.len());
        let mut numbers: Vec<Vec<NumberPlace>> = Vec::with_capacity(bars.len());
        for bar in bars {
            bar_scores.push(bar.score);
            bar_tabs.push(bar.tab);
            barlines.push(bar.barlines);
            numbers.push(bar.places.numbers);
        }
        let mut staves: Vec<StaffPlace> = Vec::new();
        if track.score {
            staves.push(signs::SCORE_STAFF);
        }
        if let Some(geometry) = &track.tab {
            let top = if track.score {
                let (_, score_bottom) = items_extent(
                    font,
                    items.iter().chain(bar_scores.iter().flatten()),
                    (0.0, 4.0),
                );
                let (tab_top, _) = items_extent(
                    font,
                    tab_items.iter().chain(bar_tabs.iter().flatten()),
                    (f32::INFINITY, f32::NEG_INFINITY),
                );
                (4.0 + STAFF_DISTANCE).max(score_bottom + STAFF_ITEM_GAP - tab_top.min(0.0))
            } else {
                0.0
            };
            tab::string_lines(
                font,
                geometry,
                (setup.staff_left, draft.width),
                &gaps,
                top,
                &mut items,
            );
            for mut item in tab_items {
                item.shift(0.0, top);
                items.push(item);
            }
            for item in bar_tabs.iter_mut().flatten() {
                item.shift(0.0, top);
            }
            staves.push(geometry.place(top));
        }
        let (Some(first_staff), Some(last_staff)) = (staves.first(), staves.last()) else {
            continue;
        };
        let offset = match previous {
            None => 0.0,
            Some((bottom_line, lowest)) => {
                let (own_top, _) = items_extent(
                    font,
                    items
                        .iter()
                        .chain(bar_scores.iter().flatten())
                        .chain(bar_tabs.iter().flatten()),
                    (first_staff.top, last_staff.bottom()),
                );
                (bottom_line + TRACK_DISTANCE).max(lowest + TRACK_ITEM_GAP - own_top)
            }
        };
        if offset != 0.0 {
            for item in items
                .iter_mut()
                .chain(bar_scores.iter_mut().flatten())
                .chain(bar_tabs.iter_mut().flatten())
            {
                item.shift(0.0, offset);
            }
            for staff in &mut staves {
                staff.top += offset;
            }
        }
        if let (true, Some(first), Some(last)) = (staves.len() > 1, staves.first(), staves.last()) {
            bracket(font, setup.staff_left, first.top, last.bottom(), &mut items);
        }
        for (score, pending) in bar_scores.iter_mut().zip(&barlines) {
            for barline in pending.iter().rev() {
                let mut drawn = Vec::new();
                match barline.kind {
                    BarlineKind::RepeatOpen => {
                        signs::repeat_open(font, barline.x, &staves, &mut drawn);
                    }
                    BarlineKind::Right {
                        style,
                        repeat_close,
                        last,
                    } => {
                        signs::barline(
                            font,
                            style,
                            repeat_close,
                            last,
                            barline.x,
                            &staves,
                            &mut drawn,
                        );
                    }
                }
                let index = barline.index.min(score.len());
                score.splice(index..index, drawn);
            }
        }
        let (_, lowest) = items_extent(
            font,
            items
                .iter()
                .chain(bar_scores.iter().flatten())
                .chain(bar_tabs.iter().flatten()),
            (
                staves.first().map_or(0.0, |staff| staff.top),
                staves.last().map_or(0.0, StaffPlace::bottom),
            ),
        );
        for staff in &mut staves {
            staff.track = plan.track;
        }
        for (position, (scene, bar_numbers)) in system.bars.iter_mut().zip(&numbers).enumerate() {
            note_places(
                plan,
                first_bar + position,
                track_heads,
                bar_numbers,
                &staves,
                &mut scene.notes,
            );
        }
        previous = Some((staves.last().map_or(0.0, StaffPlace::bottom), lowest));
        system.items.append(&mut items);
        for ((scene, score), tab) in system.bars.iter_mut().zip(bar_scores).zip(bar_tabs) {
            scene.items.extend(score);
            scene.items.extend(tab);
        }
        system.staves.append(&mut staves);
    }
    if let (true, Some(first), Some(last)) = (
        system.staves.len() > 1,
        system.staves.first(),
        system.staves.last(),
    ) {
        let (top, bottom) = (first.top, last.bottom());
        system_line(font, setup.staff_left, top, bottom, &mut system.items);
    }
    system
}

/// `tick` where a quarter note is `quarter` ticks, at 960 a quarter.
fn common_tick(tick: u32, quarter: u32) -> u32 {
    let scaled = u64::from(tick) * 960 / u64::from(quarter.max(1));
    u32::try_from(scaled).unwrap_or(u32::MAX)
}

/// Where a track's notes of a bar are, on each of its placed `staves`:
/// its heads, and its fret numbers (not the hidden tied ones).
fn note_places(
    plan: &StaffPlan,
    position: usize,
    heads: &HashMap<NoteRef, PlacedHead>,
    numbers: &[NumberPlace],
    staves: &[StaffPlace],
    places: &mut Vec<NotePlace>,
) {
    let Some(bar) = plan.bars.get(position) else {
        return;
    };
    let BarContent::Voices(voices) = &bar.content else {
        return;
    };
    let planned = |note: NoteRef| {
        let voice = voices.get(note.voice)?;
        let beat = voice.beats.get(note.beat)?;
        Some((voice.id, beat.onset, beat.notes.get(note.note)?))
    };
    for staff in staves {
        let mut add = |note: NoteRef, (left, right): (f32, f32), y: f32, half: f32| {
            let Some((voice, onset, planned)) = planned(note) else {
                return;
            };
            places.push(NotePlace {
                track: plan.track,
                staff: staff.kind,
                voice,
                tick: common_tick(onset, bar.quarter),
                string: planned.string,
                fret: planned.fret,
                midi: planned.midi,
                left,
                right,
                top: staff.top + y - half,
                bottom: staff.top + y + half,
            });
        };
        if staff.kind == StaffKind::Tab {
            for number in numbers.iter().filter(|number| number.shown) {
                let across = (number.centre - number.half, number.centre + number.half);
                add(number.note, across, number.y, staff.spacing / 2.0);
            }
            continue;
        }
        for (voice_index, voice) in voices.iter().enumerate() {
            for (beat_index, beat) in voice.beats.iter().enumerate() {
                for note_index in 0..beat.notes.len() {
                    let note = NoteRef {
                        bar: position,
                        voice: voice_index,
                        beat: beat_index,
                        note: note_index,
                    };
                    if let Some(head) = heads.get(&note) {
                        add(note, (head.left, head.right), head.y, 0.5);
                    }
                }
            }
        }
    }
}

/// The bracket joining a score and its tab from `top` to `bottom`, left
/// of `left`.
fn bracket(font: &SmuflFont, left: f32, top: f32, bottom: f32, items: &mut Vec<Item>) {
    let thickness = font.engraving_defaults().bracket_thickness;
    let x = left - BRACKET_ROOM;
    items.push(Item::Line {
        from: Point::new(x + thickness / 2.0, top),
        to: Point::new(x + thickness / 2.0, bottom),
        thickness,
    });
    items.push(Item::Glyph {
        glyph: Glyph::BracketTop,
        at: Point::new(x, top),
    });
    items.push(Item::Glyph {
        glyph: Glyph::BracketBottom,
        at: Point::new(x, bottom),
    });
}

/// The thin line joining every staff of a system at its start.
fn system_line(font: &SmuflFont, left: f32, top: f32, bottom: f32, items: &mut Vec<Item>) {
    let thin = font.engraving_defaults().thin_barline_thickness;
    items.push(Item::Line {
        from: Point::new(left + thin / 2.0, top),
        to: Point::new(left + thin / 2.0, bottom),
        thickness: thin,
    });
}

/// A bar being laid out: the font, the setup, the tracks' plans, the bar's
/// position in them, its system and where that system starts, and the
/// system's stretch.
struct BarContext<'a> {
    font: &'a SmuflFont,
    setup: &'a Setup<'a>,
    plans: &'a [StaffPlan],
    position: usize,
    system: usize,
    /// The plan position of the system's first bar, and of the one after its
    /// last.
    system_start: usize,
    system_end: usize,
    stretch: f32,
}

impl BarContext<'_> {
    /// The bar in a track's plan.
    fn bar(&self, track: usize) -> Option<&PlannedBar> {
        self.plans
            .get(track)
            .and_then(|plan| plan.bars.get(self.position))
    }
}

/// Where a bar draws, per track: its items, the tab's line gaps, the
/// placed noteheads; and its springs.
struct BarOutput<'a> {
    bars: &'a mut [TrackBar],
    gaps: &'a mut [Vec<LineGap>],
    heads: &'a mut [HashMap<NoteRef, PlacedHead>],
    springs: &'a mut BarSprings,
}

/// Lays a bar out on every track from `x` (just after the previous
/// barline, or the system's start signs); returns the x after its right
/// barline.
fn layout_bar(context: &BarContext, opens_system: bool, start: f32, out: &mut BarOutput) -> f32 {
    let (font, setup) = (context.font, context.setup);
    let Some(shared) = context.bar(0) else {
        return start;
    };
    let mut x = start;
    if !opens_system {
        let mut clef_width: Option<f32> = None;
        for (index, track) in setup.tracks.iter().enumerate() {
            let (Some(bar), Some(track_bar)) = (context.bar(index), out.bars.get_mut(index)) else {
                continue;
            };
            if bar.clef_changed && track.score {
                let width = signs::clef(
                    font,
                    bar.clef,
                    true,
                    x + CHANGE_MARGIN,
                    &mut track_bar.score,
                );
                clef_width = Some(clef_width.unwrap_or(0.0).max(width));
            }
        }
        if let Some(width) = clef_width {
            x += width + CHANGE_MARGIN + SIGN_GAP;
        }
        if shared.key_changed {
            let mut key_width: f32 = 0.0;
            for (index, track) in setup.tracks.iter().enumerate() {
                let (Some(bar), Some(track_bar)) = (context.bar(index), out.bars.get_mut(index))
                else {
                    continue;
                };
                if track.score {
                    key_width = key_width.max(signs::key_change(
                        font,
                        bar.clef,
                        bar.previous_key,
                        bar.key_fifths,
                        x + CHANGE_MARGIN,
                        &mut track_bar.score,
                    ));
                }
            }
            if key_width > 0.0 {
                x += key_width + CHANGE_MARGIN + SIGN_GAP;
            }
        }
        if shared.time_changed {
            let mut width: f32 = 0.0;
            for (track, track_bar) in setup.tracks.iter().zip(out.bars.iter_mut()) {
                if track.score {
                    width = width.max(signs::time(
                        font,
                        shared.time,
                        x + CHANGE_MARGIN,
                        &mut track_bar.score,
                    ));
                }
                if let Some(geometry) = &track.tab {
                    width = width.max(tab::time(
                        font,
                        geometry,
                        shared.time,
                        x + CHANGE_MARGIN,
                        &mut track_bar.tab,
                    ));
                }
            }
            x += width + CHANGE_MARGIN + SIGN_GAP;
        }
    }
    if shared.repeat_open {
        for track_bar in out.bars.iter_mut() {
            track_bar.barlines.push(PendingBarline {
                index: track_bar.score.len(),
                x,
                kind: BarlineKind::RepeatOpen,
            });
        }
        x += signs::repeat_open(font, x, &[], &mut Vec::new());
    }
    let content_start = x;
    x += if opens_system { 0.0 } else { BAR_PADDING };

    let has_voices = (0..setup.tracks.len()).any(|track| {
        context
            .bar(track)
            .is_some_and(|bar| matches!(bar.content, BarContent::Voices(_)))
    });
    if has_voices {
        x = layout_columns(context, content_start, x, out);
    } else {
        *out.springs = BarSprings::whole_bar();
        x = content_start + out.springs.width(context.stretch);
    }

    let mut barline_width: f32 = 0.0;
    for (index, track) in setup.tracks.iter().enumerate() {
        let (Some(bar), Some(track_bar)) = (context.bar(index), out.bars.get_mut(index)) else {
            continue;
        };
        match &bar.content {
            BarContent::Voices(_) => {}
            BarContent::Rest => {
                if track.score {
                    centred(
                        font,
                        Glyph::RestWhole,
                        1.0,
                        content_start,
                        x,
                        &mut track_bar.score,
                    );
                }
                if let Some(geometry) = track.tab.as_ref().filter(|geometry| geometry.rhythm) {
                    tab_whole_rest(font, geometry, content_start, x, &mut track_bar.tab);
                }
            }
            BarContent::Repeat(sign) => {
                repeat_sign(context, *sign, track, content_start, x, track_bar)
            }
        }
        track_bar.barlines.push(PendingBarline {
            index: track_bar.score.len(),
            x,
            kind: BarlineKind::Right {
                style: bar.right_barline,
                repeat_close: bar.repeat_close,
                last: bar.last,
            },
        });
        barline_width = barline_width.max(signs::barline(
            font,
            bar.right_barline,
            bar.repeat_close,
            bar.last,
            x,
            &[],
            &mut Vec::new(),
        ));
    }
    for track_bar in out.bars.iter_mut() {
        let places = &mut track_bar.places;
        places.start = start;
        places.end = x;
        places.content = content_start;
        places.right = x + barline_width;
        places.end_tick = places.end_tick.max(shared.length);
    }
    x + barline_width
}

/// A whole-bar rest on the tab, centred between `start` and `end`.
fn tab_whole_rest(
    font: &SmuflFont,
    geometry: &TabGeometry,
    start: f32,
    end: f32,
    items: &mut Vec<Item>,
) {
    let rest = tab::rest(font, geometry, NoteValue::Whole, 0);
    let shift = (start + end - rest.right) / 2.0;
    for mut item in rest.items {
        item.shift_x(shift);
        items.push(item);
    }
}

fn explicit_up(stem: Option<StemDirection>) -> Option<bool> {
    match stem {
        Some(StemDirection::Up) => Some(true),
        Some(StemDirection::Down) => Some(false),
        _ => None,
    }
}

/// The stem direction of a beam across the barline after the bar at
/// `position`, the same in both bars: its first beat's, else the voice's
/// in either bar, else away from the note farthest from the middle line
/// in both bars' groups.
fn cross_beam_up(plan: &StaffPlan, position: usize, voice_id: u8) -> Option<bool> {
    let voice_in = |position: usize| -> Option<(&PlannedBar, &PlannedVoice)> {
        let bar = plan.bars.get(position)?;
        let BarContent::Voices(voices) = &bar.content else {
            return None;
        };
        Some((bar, voices.iter().find(|voice| voice.id == voice_id)?))
    };
    let (tail_bar, tail) = voice_in(position)?;
    let (head_bar, head) = voice_in(position + 1)?;
    let tail_group = tail.beams.last()?;
    let head_group = head.beams.first()?;
    let ys = |bar: &PlannedBar, voice: &PlannedVoice, group: &[usize]| -> Vec<f32> {
        group
            .iter()
            .filter_map(|index| voice.beats.get(*index))
            .flat_map(|beat| {
                beat.notes
                    .iter()
                    .map(|note| signs::line_y(bar.clef, note.line))
            })
            .collect()
    };
    let mut all = ys(tail_bar, tail, tail_group);
    all.extend(ys(head_bar, head, head_group));
    let first = tail_group.first().and_then(|index| tail.beats.get(*index));
    Some(
        first
            .and_then(|beat| explicit_up(beat.stem))
            .or(tail.stem_up)
            .or(head.stem_up)
            .unwrap_or_else(|| stem_up(None, &all)),
    )
}

/// Each beat's stem direction: the model's, else the voice's when the bar
/// has several, else by its notes (a beam group's together; one across a
/// barline as [`cross_beam_up`] says, from the track's `plan`).
fn stem_directions(
    voice: &PlannedVoice,
    bar: &PlannedBar,
    plan: Option<&StaffPlan>,
    position: usize,
) -> Vec<bool> {
    let ys = |beat: &PlannedBeat| -> Vec<f32> {
        beat.notes
            .iter()
            .map(|note| signs::line_y(bar.clef, note.line))
            .collect()
    };
    let mut ups: Vec<bool> = voice
        .beats
        .iter()
        .map(|beat| {
            explicit_up(beat.stem)
                .or(voice.stem_up)
                .unwrap_or_else(|| stem_up(None, &ys(beat)))
        })
        .collect();
    let groups = voice.beams.len();
    for (group_index, group) in voice.beams.iter().enumerate() {
        let Some(first) = group.first().and_then(|index| voice.beats.get(*index)) else {
            continue;
        };
        let joint = plan.and_then(|plan| {
            if group_index + 1 == groups && voice.beam_to_next {
                cross_beam_up(plan, position, voice.id)
            } else if group_index == 0 && voice.beam_from_previous {
                position
                    .checked_sub(1)
                    .and_then(|previous| cross_beam_up(plan, previous, voice.id))
            } else {
                None
            }
        });
        let all: Vec<f32> = group
            .iter()
            .filter_map(|index| voice.beats.get(*index))
            .flat_map(ys)
            .collect();
        let up = joint.unwrap_or_else(|| {
            explicit_up(first.stem)
                .or(voice.stem_up)
                .unwrap_or_else(|| stem_up(None, &all))
        });
        for index in group {
            if let Some(slot) = ups.get_mut(*index) {
                *slot = up;
            }
        }
    }
    ups
}

/// A beat placed in its bar: its stem (for beams) and what it covers.
#[derive(Copy, Clone)]
struct PlacedBeat {
    stem: Option<StemPlace>,
    span: TupletSpan,
}

/// One beat of a column while it's laid out.
struct Entry {
    voice: usize,
    beat: usize,
    layout: ChordLayout,
}

/// Lays out one beat around x = 0: rest or chord, its own stem when not
/// beamed, its grace notes.
fn layout_beat(
    font: &SmuflFont,
    bar: &PlannedBar,
    voice: &PlannedVoice,
    beat: &PlannedBeat,
    up: bool,
    beamed: bool,
    alone: bool,
) -> ChordLayout {
    let clef = bar.clef;
    let mut layout = if beat.notes.is_empty() {
        chord::rest(
            font,
            beat.value,
            beat.dots,
            rest_shift(beat.value, voice.stem_up),
        )
    } else {
        chord::chord(
            font,
            &ChordInput {
                notes: &beat.notes,
                value: beat.value,
                dots: beat.dots,
                up,
                has_stem: beat.value != NoteValue::Whole && beat.stem != Some(StemDirection::None),
                clef,
                scale: 1.0,
            },
        )
    };
    if beat.extras.tremolo > 0
        && let Some(stem) = &mut layout.stem
    {
        // Room for the slashes, past the flag too.
        let more = 0.75 * f32::from(beat.extras.tremolo.saturating_sub(2))
            + if beamed || stem.flags == 0 { 0.0 } else { 0.75 };
        stem.tip += if stem.up { -more } else { more };
    }
    if !beamed && let Some(stem) = layout.stem {
        let reach = draw_stem(font, &stem, stem.tip, true, &mut layout.items);
        layout.right = layout.right.max(reach);
    }
    let head_edges = layout.heads.first().map(|head| (head.left, head.y));
    let (slide_in, after) = note_room(&beat.notes, alone);
    layout.left += slide_in;
    layout.right += after;
    // Strokes go on the tab when there's one.
    let roll = beat
        .extras
        .roll
        .filter(|roll| alone || matches!(roll, Roll::Arpeggio(_)));
    if let (Some(roll), Some(low), Some(high)) = (roll, layout.heads.first(), layout.heads.last()) {
        let along = (high.y, low.y);
        strokes::roll(roll, -layout.left, along, &mut layout.items);
        layout.left += strokes::ROLL_ROOM;
    }
    let grace_up = voice.stem_up.unwrap_or(true);
    let before: Vec<_> = beat.graces.iter().filter(|grace| !grace.after).collect();
    if !before.is_empty() {
        let mut graces = grace::graces(font, &before, clef, grace_up);
        let shift = -(layout.left + GRACE_GAP + graces.width);
        for item in &mut graces.items {
            item.shift_x(shift);
        }
        let join = before.last().and_then(|grace| join_of(&grace.notes));
        if let (Some(join), Some(last), Some((x, y))) = (join, graces.last, head_edges) {
            // Under the notes: grace stems go up.
            let from = Point::new((last.left + last.right) / 2.0 + shift, last.y + 0.5);
            grace_join(
                font,
                join,
                from,
                Point::new(x, y + 0.6),
                0.6,
                &mut layout.items,
            );
        }
        layout.items.append(&mut graces.items);
        layout.left += GRACE_GAP + graces.width;
    }
    let after: Vec<_> = beat.graces.iter().filter(|grace| grace.after).collect();
    if !after.is_empty() {
        let mut graces = grace::graces(font, &after, clef, grace_up);
        let shift = layout.right + GRACE_GAP;
        for item in &mut graces.items {
            item.shift_x(shift);
        }
        layout.items.append(&mut graces.items);
        layout.right += GRACE_GAP + graces.width;
    }
    layout
}

/// The room notes' slides and bends take before and after them; bends only
/// on the staff they're drawn on.
fn note_room(notes: &[PlannedNote], bends: bool) -> (f32, f32) {
    let slides_in = notes.iter().any(|note| note.marks.slide_in.is_some());
    let slides_on = notes.iter().any(|note| {
        let marks = &note.marks;
        marks.slide_out.is_some() || marks.join.is_some_and(|join| join != Join::Hammer)
    });
    let bend = notes
        .iter()
        .filter(|_| bends)
        .map(|note| spanners::bend_parts(&note.marks.bend) as f32 * BEND_ROOM)
        .fold(0.0, f32::max);
    let slide = |on: bool| if on { SLIDE_ROOM } else { 0.0 };
    (slide(slides_in), slide(slides_on).max(bend))
}

/// How a grace chord goes on to the next one.
fn join_of(notes: &[PlannedNote]) -> Option<Join> {
    notes.iter().find_map(|note| note.marks.join)
}

/// A small slur (its middle `height` off, up when negative) or slide from a
/// grace note to its main one.
fn grace_join(
    font: &SmuflFont,
    join: Join,
    from: Point,
    to: Point,
    height: f32,
    items: &mut Vec<Item>,
) {
    match join {
        Join::Hammer | Join::Legato => {
            let defaults = font.engraving_defaults();
            items.push(arc_shape(
                &Arc { from, to, height },
                defaults.slur_endpoint_thickness,
                defaults.slur_midpoint_thickness,
            ));
        }
        Join::Shift | Join::Wavy => strokes::slide(from, to, items),
    }
}

/// Gap between the heads of two voices with stems on the same side.
const SAME_SIDE_GAP: f32 = 0.2;

/// Whether two beats of a column have the same heads, which they share:
/// the same lines and heads, and black, half or whole alike.
fn same_heads(first: &PlannedBeat, second: &PlannedBeat) -> bool {
    let class = |value: NoteValue| match value {
        NoteValue::Whole => 0,
        NoteValue::Half => 1,
        _ => 2,
    };
    class(first.value) == class(second.value)
        && first.dots == second.dots
        && first.notes.len() == second.notes.len()
        && first
            .notes
            .iter()
            .zip(&second.notes)
            .all(|(one, other)| one.line == other.line && one.head == other.head)
}

/// Moves a laid-out beat right by `distance`, its extents with it.
fn move_right(layout: &mut ChordLayout, distance: f32) {
    layout.shift_x(distance);
    layout.left -= distance;
    layout.right += distance;
}

/// Keeps the voices of a column apart.
///
/// - A rest moves (by whole spaces) past the other voices' notes on its
///   side and past the rests of earlier voices there: a third voice's rest
///   goes further out than the first's.
/// - Two voices with stems on the same side: the later one moves right of
///   the earlier one's heads (and stem) by a gap, unless both have the
///   same heads, which they share.
/// - The stems-down voices then move right of a stems-up voice they clash
///   with (a down voice's top head within a second of the up voice's
///   bottom one, or above it) by its head, unless both have the same
///   heads.
fn separate_voices(font: &SmuflFont, voices: &[PlannedVoice], entries: &mut [Entry]) {
    let side = |entry: &Entry| voices.get(entry.voice).and_then(|voice| voice.stem_up);
    let beat_of = |entry: &Entry| {
        voices
            .get(entry.voice)
            .and_then(|voice| voice.beats.get(entry.beat))
    };
    let shared = |one: &Entry, other: &Entry| match (beat_of(one), beat_of(other)) {
        (Some(first), Some(second)) => same_heads(first, second),
        _ => false,
    };
    let head_ys: Vec<f32> = entries
        .iter()
        .flat_map(|entry| entry.layout.heads.iter().map(|head| head.y))
        .collect();
    let highest = head_ys.iter().copied().fold(f32::INFINITY, f32::min);
    let lowest = head_ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    // The rests placed so far: the top of those above, the bottom of those
    // below.
    let mut rests_top = f32::INFINITY;
    let mut rests_bottom = f32::NEG_INFINITY;
    for entry in entries.iter_mut() {
        let Some(up) = side(entry) else {
            continue;
        };
        if !entry.layout.heads.is_empty() {
            continue;
        }
        let (top, bottom) = vertical_span(font, &entry.layout.items);
        let overlap = if up {
            bottom - (highest - 0.5).min(rests_top)
        } else {
            (lowest + 0.5).max(rests_bottom) - top
        };
        let distance = if overlap > 0.0 && overlap.is_finite() {
            overlap.ceil() * if up { -1.0 } else { 1.0 }
        } else {
            0.0
        };
        for item in &mut entry.layout.items {
            item.shift(0.0, distance);
        }
        if up {
            rests_top = rests_top.min(top + distance);
        } else {
            rests_bottom = rests_bottom.max(bottom + distance);
        }
    }

    // Each chord's distance from the column, by entry.
    let mut offsets = vec![0.0_f32; entries.len()];
    let with_heads = |entries: &[Entry], up: bool| -> Vec<usize> {
        (0..entries.len())
            .filter(|index| {
                side(&entries[*index]) == Some(up) && !entries[*index].layout.heads.is_empty()
            })
            .collect()
    };
    for up in [true, false] {
        let members = with_heads(entries, up);
        let mut placed: Vec<usize> = Vec::new();
        for index in members {
            let distance = if let Some(twin) = placed
                .iter()
                .find(|other| shared(&entries[**other], &entries[index]))
            {
                offsets[*twin]
            } else if placed.is_empty() {
                0.0
            } else {
                let reach = placed
                    .iter()
                    .flat_map(|other| {
                        let layout = &entries[*other].layout;
                        layout
                            .heads
                            .iter()
                            .map(|head| head.right)
                            .chain(layout.stem.map(|stem| stem.x + stem.thickness / 2.0))
                    })
                    .fold(f32::NEG_INFINITY, f32::max);
                let start = entries[index]
                    .layout
                    .heads
                    .iter()
                    .map(|head| head.left)
                    .fold(f32::INFINITY, f32::min);
                (reach + SAME_SIDE_GAP - start).max(0.0)
            };
            if distance > 0.0 {
                move_right(&mut entries[index].layout, distance);
            }
            offsets[index] = distance;
            placed.push(index);
        }
    }

    let ups = with_heads(entries, true);
    let downs = with_heads(entries, false);
    let mut shift: f32 = 0.0;
    for up in &ups {
        let heads = &entries[*up].layout.heads;
        let bottom = heads
            .iter()
            .map(|head| head.y)
            .fold(f32::NEG_INFINITY, f32::max);
        let width = heads
            .iter()
            .map(|head| head.right - head.left)
            .fold(0.0_f32, f32::max);
        for down in &downs {
            if shared(&entries[*up], &entries[*down]) {
                continue;
            }
            let top = entries[*down]
                .layout
                .heads
                .iter()
                .map(|head| head.y)
                .fold(f32::INFINITY, f32::min);
            if top <= bottom + 0.51 {
                shift = shift.max(offsets[*up] + width - offsets[*down]);
            }
        }
    }
    if shift > 0.0 {
        for down in downs {
            move_right(&mut entries[down].layout, shift);
        }
    }
}

/// A chord layout with nothing in it (a beat not drawn on the standard
/// staff).
fn empty_layout() -> ChordLayout {
    ChordLayout {
        items: Vec::new(),
        left: 0.0,
        right: 0.0,
        heads: Vec::new(),
        stem: None,
    }
}

/// The tab's part of a column: its fret numbers, and the rhythm voice's
/// rest when it has one there.
struct TabCell {
    numbers: Vec<tab::Number>,
    /// The rhythm voice's beat in this column and its own numbers (for a
    /// stem through the staff).
    rhythm: Option<(usize, Vec<tab::Number>)>,
    rest: Option<ChordLayout>,
    /// Each note's voice, beat and index, string, and whether its number
    /// is drawn.
    notes: Vec<(NoteRef, u8, bool)>,
    /// Grace notes, slides' room and strokes, around x = 0 (the numbers'
    /// centre).
    items: Vec<Item>,
    gaps: Vec<LineGap>,
    /// How far everything reaches.
    left: f32,
    right: f32,
}

/// The fret numbers of a track's beats in a column: tied-to notes hidden
/// when their tie starts in the same system, else in parentheses (also
/// when it starts before the drawn bars).
fn tab_cell(
    context: &BarContext,
    track: &TrackSetup,
    geometry: &TabGeometry,
    voices: &[PlannedVoice],
    members: &[(usize, usize)],
) -> TabCell {
    let beat_at = |voice_index: usize, beat_index: usize| {
        voices
            .get(voice_index)
            .and_then(|voice| voice.beats.get(beat_index))
    };
    let mut notes: Vec<(NoteRef, u8, bool)> = Vec::new();
    let mut texts: Vec<(usize, u8, String, Option<Rgb>)> = Vec::new();
    for (voice, beat) in members.iter().copied() {
        let planned = beat_at(voice, beat)
            .into_iter()
            .flat_map(|beat| &beat.notes);
        for (note, planned) in planned.enumerate() {
            let (Some(string), Some(fret)) = (planned.string, planned.fret) else {
                continue;
            };
            let at = NoteRef {
                bar: context.position,
                voice,
                beat,
                note,
            };
            let hidden = planned.tie_end
                && track
                    .tie_starts
                    .get(&at)
                    .is_some_and(|start| start.bar >= context.system_start);
            notes.push((at, string, !hidden));
            if !hidden {
                texts.push((
                    voice,
                    string,
                    tab::fret_text(planned, fret, planned.tie_end),
                    planned.marks.color,
                ));
            }
        }
    }
    let numbers_of = |only: Option<usize>| {
        tab::numbers(
            texts
                .iter()
                .filter(|(voice, ..)| only.is_none_or(|only| *voice == only))
                .map(|(_, string, text, color)| (*string, text.clone(), *color)),
        )
    };
    let numbers = numbers_of(None);
    let rhythm_member = geometry
        .rhythm
        .then(|| members.iter().find(|(voice_index, _)| *voice_index == 0))
        .flatten();
    let rhythm = rhythm_member
        .map(|(voice_index, beat_index)| (*beat_index, numbers_of(Some(*voice_index))));
    let rest = rhythm_member
        .and_then(|(voice_index, beat_index)| beat_at(*voice_index, *beat_index))
        .filter(|beat| beat.notes.is_empty())
        .map(|beat| tab::rest(context.font, geometry, beat.value, beat.dots));
    let half = tab::numbers_half_width(geometry, &numbers);
    let mut cell = TabCell {
        numbers,
        rhythm,
        rest,
        notes,
        items: Vec::new(),
        gaps: Vec::new(),
        left: half,
        right: half,
    };
    let beats: Vec<&PlannedBeat> = members
        .iter()
        .filter_map(|(voice, beat)| beat_at(*voice, *beat))
        .collect();
    cell.strokes(geometry, &beats);
    cell.graces(context.font, geometry, &beats);
    cell
}

impl TabCell {
    /// Room for slides and bends, and the line of a rolled chord.
    fn strokes(&mut self, geometry: &TabGeometry, beats: &[&PlannedBeat]) {
        let (mut before, mut after) = (0.0_f32, 0.0_f32);
        for beat in beats {
            let (left, right) = note_room(&beat.notes, true);
            before = before.max(left);
            after = after.max(right);
        }
        self.left += before;
        self.right += after;
        let roll = beats
            .iter()
            .find_map(|beat| Some((beat, beat.extras.roll?)));
        let Some((beat, roll)) = roll else {
            return;
        };
        let strings = || beat.notes.iter().filter_map(|note| note.string);
        if let (Some(top), Some(bottom)) = (strings().min(), strings().max()) {
            let along = (geometry.string_y(top), geometry.string_y(bottom));
            strokes::roll(roll, -self.left, along, &mut self.items);
            self.left += strokes::ROLL_ROOM;
        }
    }

    /// Small fret numbers before (or after) the beat.
    fn graces(&mut self, font: &SmuflFont, geometry: &TabGeometry, beats: &[&PlannedBeat]) {
        let small = TabGeometry {
            size: geometry.size * TAB_GRACE_SCALE,
            ..*geometry
        };
        let numbers_of = |grace: &PlannedGrace| {
            tab::numbers(grace.notes.iter().filter_map(|note| {
                let fret = note.fret?;
                let text = tab::fret_text(note, fret, false);
                Some((note.string?, text, note.marks.color))
            }))
        };
        for beat in beats {
            // From the beat outwards, each joined to the one after it.
            let mut next = 0.0;
            for grace in beat.graces.iter().rev().filter(|grace| !grace.after) {
                let numbers = numbers_of(grace);
                if numbers.is_empty() {
                    continue;
                }
                let half = tab::numbers_half_width(&small, &numbers);
                let joined = join_of(&grace.notes);
                let slide = matches!(joined, Some(Join::Shift | Join::Wavy));
                let gap = if slide { SLIDE_ROOM * 0.7 } else { GRACE_GAP };
                let edge = -self.left;
                let x = edge - gap - half;
                tab::draw_numbers(&small, &numbers, x, &mut self.items, &mut self.gaps);
                if let (Some(join), Some(number)) = (joined, numbers.first()) {
                    let y = geometry.string_y(number.string);
                    let (from, to) = if slide {
                        (Point::new(x + half, y + 0.3), Point::new(edge, y - 0.3))
                    } else {
                        let y = y - geometry.size / 2.0;
                        (Point::new(x, y), Point::new(next, y))
                    };
                    grace_join(font, join, from, to, -0.5, &mut self.items);
                }
                self.left += gap + 2.0 * half;
                next = x;
            }
            for grace in beat.graces.iter().filter(|grace| grace.after) {
                let numbers = numbers_of(grace);
                let half = tab::numbers_half_width(&small, &numbers);
                let x = self.right + GRACE_GAP + half;
                tab::draw_numbers(&small, &numbers, x, &mut self.items, &mut self.gaps);
                self.right += GRACE_GAP + 2.0 * half;
            }
        }
    }
}

/// A track's beats in a bar, by onset column, while they're laid out.
struct TrackColumns<'a> {
    track: usize,
    bar: &'a PlannedBar,
    voices: &'a [PlannedVoice],
    directions: Vec<Vec<bool>>,
    beamed: Vec<Vec<bool>>,
    columns: BTreeMap<u32, Vec<(usize, usize)>>,
    placed: Vec<Vec<Option<PlacedBeat>>>,
    rhythm: Vec<Option<RhythmBeat>>,
}

impl<'a> TrackColumns<'a> {
    fn new(
        track: usize,
        bar: &'a PlannedBar,
        voices: &'a [PlannedVoice],
        plan: Option<&StaffPlan>,
        position: usize,
    ) -> Self {
        let mut columns: BTreeMap<u32, Vec<(usize, usize)>> = BTreeMap::new();
        for (voice_index, voice) in voices.iter().enumerate() {
            if voice.whole_rest {
                continue;
            }
            for (beat_index, beat) in voice.beats.iter().enumerate() {
                columns
                    .entry(beat.onset)
                    .or_default()
                    .push((voice_index, beat_index));
            }
        }
        TrackColumns {
            track,
            bar,
            voices,
            directions: voices
                .iter()
                .map(|voice| stem_directions(voice, bar, plan, position))
                .collect(),
            beamed: voices
                .iter()
                .map(|voice| {
                    let mut flags = vec![false; voice.beats.len()];
                    for index in voice.beams.iter().flatten() {
                        if let Some(flag) = flags.get_mut(*index) {
                            *flag = true;
                        }
                    }
                    flags
                })
                .collect(),
            columns,
            placed: voices
                .iter()
                .map(|voice| vec![None; voice.beats.len()])
                .collect(),
            rhythm: vec![None; voices.first().map_or(0, |voice| voice.beats.len())],
        }
    }

    /// Where its last beat ends, at least the bar's length.
    fn end(&self) -> u32 {
        self.voices
            .iter()
            .filter(|voice| !voice.whole_rest)
            .flat_map(|voice| &voice.beats)
            .map(|beat| beat.onset + beat.ticks)
            .fold(self.bar.length, u32::max)
    }
}

/// The voices of every track of a bar in shared columns by onset from `x`;
/// returns the x where the barline goes.
fn layout_columns(
    context: &BarContext,
    content_start: f32,
    start: f32,
    out: &mut BarOutput,
) -> f32 {
    let (font, setup) = (context.font, context.setup);
    let mut parts: Vec<TrackColumns> = Vec::new();
    for index in 0..setup.tracks.len() {
        let Some(bar) = context.bar(index) else {
            continue;
        };
        if let BarContent::Voices(voices) = &bar.content {
            parts.push(TrackColumns::new(
                index,
                bar,
                voices,
                context.plans.get(index),
                context.position,
            ));
        }
    }
    let quarter = context.bar(0).map_or(960, |bar| bar.quarter);
    let bar_end = parts
        .iter()
        .map(TrackColumns::end)
        .chain((0..setup.tracks.len()).filter_map(|track| context.bar(track).map(|bar| bar.length)))
        .max()
        .unwrap_or(0);
    let onsets: Vec<u32> = parts
        .iter()
        .flat_map(|part| part.columns.keys().copied())
        .collect::<BTreeSet<u32>>()
        .into_iter()
        .collect();

    // A fret number's centre, from a column's x: a notehead's middle.
    let number_centre = signs::glyph_width(font, Glyph::NoteheadBlack, 1.18) / 2.0;
    // Marks side by side in a row need room.
    let rows = row_widths(font, context.plans, context.position);
    // Each row's last mark: its column's least distance from the first
    // one's start, and half its width.
    let mut row_ends: Vec<Option<(f32, f32)>> = vec![None; rows.len()];
    let mut reached: f32 = 0.0;
    out.springs.lead = start - content_start;
    let mut x = start;
    for (column, onset) in onsets.iter().enumerate() {
        let mut left: f32 = 0.0;
        let mut right: f32 = 0.0;
        let mut cells: Vec<(Vec<Entry>, Option<TabCell>)> = Vec::with_capacity(parts.len());
        for part in &parts {
            let Some(track) = setup.tracks.get(part.track) else {
                cells.push((Vec::new(), None));
                continue;
            };
            let Some(members) = part.columns.get(onset) else {
                cells.push((Vec::new(), None));
                continue;
            };
            let mut entries: Vec<Entry> = members
                .iter()
                .filter_map(|(voice_index, beat_index)| {
                    let voice = part.voices.get(*voice_index)?;
                    let beat = voice.beats.get(*beat_index)?;
                    let up = part.directions[*voice_index][*beat_index];
                    Some(Entry {
                        voice: *voice_index,
                        beat: *beat_index,
                        layout: if track.score {
                            layout_beat(
                                font,
                                part.bar,
                                voice,
                                beat,
                                up,
                                part.beamed[*voice_index][*beat_index],
                                track.tab.is_none(),
                            )
                        } else {
                            empty_layout()
                        },
                    })
                })
                .collect();
            separate_voices(font, part.voices, &mut entries);
            left = entries
                .iter()
                .map(|entry| entry.layout.left)
                .fold(left, f32::max);
            right = entries
                .iter()
                .map(|entry| entry.layout.right)
                .fold(right, f32::max);
            let cell = track
                .tab
                .as_ref()
                .map(|geometry| tab_cell(context, track, geometry, part.voices, members));
            if let Some(cell) = &cell {
                left = left.max(cell.left - number_centre);
                right = right.max(number_centre + cell.right);
                if let Some(rest) = &cell.rest {
                    left = left.max(rest.right / 2.0 - number_centre);
                    right = right.max(number_centre + rest.right / 2.0);
                }
            }
            cells.push((entries, cell));
        }
        for (row, end) in rows.iter().zip(&mut row_ends) {
            let Some(half) = row.get(onset).map(|width| width / 2.0) else {
                continue;
            };
            // Clear of the row's last mark, or of the barline.
            match end {
                Some((last, last_half)) => {
                    let missing = *last + *last_half + half + MARK_GAP - reached - left;
                    if missing > 0.0 {
                        x += out.springs.widen(missing, context.stretch);
                        reached += missing;
                    }
                }
                None if column == 0 => left = left.max(half - number_centre - BAR_PADDING),
                None => {}
            }
            *end = Some((reached, half));
        }
        // Where the column is, now its room on the left is known.
        for (_, end) in rows
            .iter()
            .zip(&mut row_ends)
            .filter(|(row, _)| row.contains_key(onset))
        {
            if let Some((last, _)) = end {
                *last = reached + left;
            }
        }
        reached += left;
        x += left;
        for track_bar in out.bars.iter_mut() {
            track_bar.places.columns.push((*onset, x));
            track_bar.places.end_tick = bar_end;
        }
        for (part, (entries, cell)) in parts.iter_mut().zip(cells) {
            let (Some(track), Some(track_bar), Some(gaps), Some(heads)) = (
                setup.tracks.get(part.track),
                out.bars.get_mut(part.track),
                out.gaps.get_mut(part.track),
                out.heads.get_mut(part.track),
            ) else {
                continue;
            };
            let mut numbers: Option<(f32, f32)> = None;
            if let (Some(geometry), Some(cell)) = (&track.tab, cell) {
                let centre = x + number_centre;
                let half = tab::numbers_half_width(geometry, &cell.numbers);
                if !cell.numbers.is_empty() {
                    numbers = Some((centre - half, centre + half));
                }
                for (note, string, shown) in cell.notes {
                    let text = cell.numbers.iter().find(|number| number.string == string);
                    let half = text.map_or(0.0, |number| {
                        tab::numbers_half_width(geometry, std::slice::from_ref(number))
                    });
                    track_bar.places.numbers.push(NumberPlace {
                        note,
                        y: geometry.string_y(string),
                        centre,
                        half,
                        shown,
                    });
                }
                for mut item in cell.items {
                    item.shift_x(centre);
                    track_bar.tab.push(item);
                }
                gaps.extend(cell.gaps.into_iter().map(|gap| LineGap {
                    from: gap.from + centre,
                    to: gap.to + centre,
                    ..gap
                }));
                tab::draw_numbers(geometry, &cell.numbers, centre, &mut track_bar.tab, gaps);
                if let Some(rest) = cell.rest {
                    for mut item in rest.items {
                        item.shift_x(centre - rest.right / 2.0);
                        track_bar.tab.push(item);
                    }
                }
                if let Some((beat_index, own)) = cell.rhythm
                    && let Some(beat) = part
                        .voices
                        .first()
                        .and_then(|voice| voice.beats.get(beat_index))
                    && let Some(slot) = part.rhythm.get_mut(beat_index)
                {
                    *slot = Some(RhythmBeat {
                        stem: if beat.notes.is_empty() {
                            None
                        } else {
                            tab::stem(font, geometry, beat.value, centre, &own)
                        },
                        dots: beat.dots,
                        left: centre - number_centre,
                        right: centre + number_centre,
                    });
                }
            }
            for mut entry in entries {
                entry.layout.shift_x(x);
                let voice = &part.voices[entry.voice];
                let up = part.directions[entry.voice][entry.beat];
                let count = entry.layout.heads.len();
                for (note, head) in entry.layout.heads.iter().enumerate() {
                    heads.insert(
                        NoteRef {
                            bar: context.position,
                            voice: entry.voice,
                            beat: entry.beat,
                            note,
                        },
                        PlacedHead {
                            system: context.system,
                            left: head.left,
                            right: head.right,
                            y: head.y,
                            above: tie_above(note, count, up, voice.stem_up),
                        },
                    );
                }
                let (top, bottom) = vertical_span(font, &entry.layout.items);
                let place = BeatPlace {
                    voice: entry.voice,
                    voice_id: voice.id,
                    beat: entry.beat,
                    voice_up: voice.stem_up,
                    stem_up: up,
                    left: entry
                        .layout
                        .heads
                        .iter()
                        .map(|head| head.left)
                        .reduce(f32::min)
                        .unwrap_or(x),
                    right: entry
                        .layout
                        .heads
                        .iter()
                        .map(|head| head.right)
                        .fold(x + 1.0, f32::max),
                    tab: numbers,
                    stem: entry.layout.stem,
                    tab_stem: part
                        .rhythm
                        .get(entry.beat)
                        .copied()
                        .flatten()
                        .and_then(|rhythm| rhythm.stem)
                        .filter(|_| entry.voice == 0),
                };
                part.placed[entry.voice][entry.beat] = Some(PlacedBeat {
                    stem: entry.layout.stem,
                    span: TupletSpan {
                        left: place.left,
                        right: place.right,
                        top,
                        bottom,
                    },
                });
                track_bar.places.beats.push(place);
                track_bar.score.append(&mut entry.layout.items);
            }
        }
        let next = onsets.get(column + 1).copied().unwrap_or(bar_end);
        let spring = Spring {
            fixed: left,
            ideal: chord::spacing(next.saturating_sub(*onset), quarter),
            min: right + 0.4,
        };
        out.springs.columns.push(spring);
        x += spring.advance(context.stretch);
        reached += spring.ideal.max(spring.min);
    }
    for (last, half) in row_ends.into_iter().flatten() {
        let missing = last + number_centre + half - reached - BAR_END_PADDING;
        if missing > 0.0 {
            x += out.springs.widen(missing, context.stretch);
            reached += missing;
        }
    }
    x += BAR_END_PADDING;
    out.springs.tail = BAR_END_PADDING;
    out.springs.floor = MIN_BAR_WIDTH;
    x = x.max(content_start + MIN_BAR_WIDTH);

    for part in &parts {
        let (Some(track), Some(track_bar)) =
            (setup.tracks.get(part.track), out.bars.get_mut(part.track))
        else {
            continue;
        };
        draw_track_groups(font, track, part, content_start, x, track_bar);
    }
    x
}

/// A track's bar-wide drawing once its columns are placed: the tab's
/// rhythm, whole-bar rests of single voices, beams and tuplets.
fn draw_track_groups(
    font: &SmuflFont,
    track: &TrackSetup,
    part: &TrackColumns,
    content_start: f32,
    end: f32,
    out: &mut TrackBar,
) {
    if let Some(geometry) = track.tab.as_ref().filter(|geometry| geometry.rhythm)
        && let Some(voice) = part.voices.first()
    {
        if voice.whole_rest {
            tab_whole_rest(font, geometry, content_start, end, &mut out.tab);
        } else {
            tab::draw_rhythm(
                font,
                geometry,
                &part.rhythm,
                &voice.beams,
                &voice.tuplets,
                &mut out.tab,
            );
        }
    }
    if !track.score {
        return;
    }

    // Whole-bar rests; a later voice's goes further out (two spaces) than
    // an earlier one's on its side.
    let (mut above, mut below) = (0.0_f32, 0.0_f32);
    for voice in part.voices.iter().filter(|voice| voice.whole_rest) {
        let further = match voice.stem_up {
            Some(true) => {
                above -= 2.0;
                above + 2.0
            }
            Some(false) => {
                below += 2.0;
                below - 2.0
            }
            None => 0.0,
        };
        let y = 1.0 + rest_shift(NoteValue::Whole, voice.stem_up) + further;
        centred(
            font,
            Glyph::RestWhole,
            y,
            content_start,
            end,
            &mut out.score,
        );
    }

    let mut placed = part.placed.clone();
    for (voice_index, voice) in part.voices.iter().enumerate() {
        let groups = voice.beams.len();
        for (group_index, group) in voice.beams.iter().enumerate() {
            let stems: Vec<StemPlace> = group
                .iter()
                .filter_map(|index| placed[voice_index].get(*index).copied().flatten())
                .filter_map(|beat| beat.stem)
                .collect();
            let head = group_index == 0 && voice.beam_from_previous;
            let tail = group_index + 1 == groups && voice.beam_to_next;
            if head || tail {
                out.beam_parts.push(BeamPart {
                    voice: voice.id,
                    head,
                    tail,
                    stems,
                });
                continue;
            }
            let tips = draw_beams(font, &stems, &mut out.score);
            let mut tip = tips.iter();
            for index in group {
                let Some(Some(beat)) = placed[voice_index].get_mut(*index) else {
                    continue;
                };
                if beat.stem.is_some()
                    && let Some(tip) = tip.next()
                {
                    beat.span.top = beat.span.top.min(*tip);
                    beat.span.bottom = beat.span.bottom.max(*tip);
                }
            }
        }
        let mut spans: Vec<Option<TupletSpan>> = placed[voice_index]
            .iter()
            .map(|beat| beat.map(|beat| beat.span))
            .collect();
        let stems = &placed[voice_index];
        let above = |tuplet: &PlannedTuplet| {
            voice.stem_up.unwrap_or_else(|| {
                let ups: Vec<bool> = tuplet
                    .beats
                    .iter()
                    .filter_map(|index| stems.get(*index).copied().flatten())
                    .filter_map(|beat| beat.stem.map(|stem| stem.up))
                    .collect();
                ups.iter().filter(|up| **up).count() * 2 >= ups.len()
            })
        };
        draw_tuplets(
            font,
            &voice.tuplets,
            &voice.beams,
            &mut spans,
            &above,
            &mut out.score,
        );
    }
}

/// The highest and lowest y of some items.
fn vertical_span(font: &SmuflFont, items: &[Item]) -> (f32, f32) {
    items_extent(font, items, (f32::INFINITY, f32::NEG_INFINITY))
}

/// A measure-repeat sign on a track's staves, in the bar between `start` and
/// `end`. The sign of two or four bars goes once, on the barline in their
/// middle; bars split between systems draw one each.
fn repeat_sign(
    context: &BarContext,
    sign: RepeatSign,
    track: &TrackSetup,
    start: f32,
    end: f32,
    track_bar: &mut TrackBar,
) {
    let glyph = match sign.kind {
        MeasureRepeatKind::Single => Glyph::Repeat1Bar,
        MeasureRepeatKind::Double => Glyph::Repeat2Bars,
        MeasureRepeatKind::Fourth => Glyph::Repeat4Bars,
        MeasureRepeatKind::Slash => Glyph::RepeatBarSlash,
    };
    let length = repeat_span(sign.kind);
    let whole = sign.place.map(usize::from).filter(|place| {
        context.position.checked_sub(*place).is_some_and(|first| {
            first >= context.system_start && first + length <= context.system_end
        })
    });
    let (start, end) = match whole {
        Some(place) if place + 1 == length / 2 => (end, end),
        Some(_) => return,
        None => (start, end),
    };
    let font = context.font;
    if track.score {
        centred(font, glyph, 2.0, start, end, &mut track_bar.score);
    }
    if let Some(geometry) = &track.tab {
        centred(
            font,
            glyph,
            geometry.middle(),
            start,
            end,
            &mut track_bar.tab,
        );
    }
    // How many bars, over the top staff.
    let number = match sign.kind {
        MeasureRepeatKind::Double => Glyph::TimeSig2,
        MeasureRepeatKind::Fourth => Glyph::TimeSig4,
        MeasureRepeatKind::Single | MeasureRepeatKind::Slash => return,
    };
    let items = if track.score {
        &mut track_bar.score
    } else {
        &mut track_bar.tab
    };
    centred(font, number, REPEAT_NUMBER_Y, start, end, items);
}

fn centred(font: &SmuflFont, glyph: Glyph, y: f32, start: f32, end: f32, items: &mut Vec<Item>) {
    let width = signs::glyph_width(font, glyph, 1.0);
    items.push(Item::Glyph {
        glyph,
        at: Point::new((start + end - width) / 2.0, y),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spring(fixed: f32, ideal: f32, min: f32) -> Spring {
        Spring { fixed, ideal, min }
    }

    #[test]
    fn springs_stretch_their_ideal_space() {
        let bar = BarSprings {
            lead: 1.0,
            columns: vec![spring(0.5, 2.0, 1.0), spring(0.0, 1.0, 3.0)],
            tail: 0.5,
            floor: 5.0,
        };
        // 1 + (0.5 + 2) + 3 + 0.5: the second column keeps its content.
        assert_eq!(bar.width(1.0), 7.0);
        // Doubled: 1 + (0.5 + 4) + 3 + 0.5.
        assert_eq!(bar.width(2.0), 9.0);
        let narrow = BarSprings {
            floor: 5.0,
            ..BarSprings::default()
        };
        assert_eq!(narrow.width(3.0), 5.0);
        assert_eq!(BarSprings::whole_bar().width(1.0), MIN_BAR_WIDTH);
        assert_eq!(BarSprings::whole_bar().width(2.0), 2.0 * MIN_BAR_WIDTH);
    }

    #[test]
    fn stretch_reaches_the_target_width() {
        let bars = vec![
            BarSprings {
                columns: vec![spring(0.0, 2.0, 1.0), spring(0.0, 2.0, 1.0)],
                ..BarSprings::default()
            },
            BarSprings::whole_bar(),
        ];
        // Natural: 4 spaces of columns + 5 of rest bar + 3 of signs.
        let natural = 3.0 + bars.iter().map(|bar| bar.width(1.0)).sum::<f32>();
        assert_eq!(natural, 12.0);
        let stretch = stretch_for(&bars, natural, 21.0);
        // 3 + 4k + 5k = 21.
        assert!((stretch - 2.0).abs() < 0.001, "{stretch}");
        assert_eq!(stretch_for(&bars, natural, 10.0), 1.0);
        // Nothing to stretch: the most there is.
        let rigid = vec![BarSprings {
            floor: 2.0,
            ..BarSprings::default()
        }];
        assert_eq!(stretch_for(&rigid, 2.0, 50.0), MAX_STRETCH);
    }

    #[test]
    fn frames_give_their_line_width() {
        let page = PageFrame {
            width: 100.0,
            height: 150.0,
            top: 8.0,
            bottom: 5.0,
            left: 6.0,
            right: 4.0,
            millimetres: 2.0,
        };
        assert_eq!(Frame::Pages(page).line_width(), Some(90.0));
        assert_eq!(Frame::Wrapped(50.0).line_width(), Some(48.0));
        assert_eq!(Frame::Line.line_width(), None);
    }
}
