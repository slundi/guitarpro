//! A staff plan → a scene: a fixed number of bars per system; per system
//! the standard staff and/or the tab, sharing their beat columns (every
//! voice by onset, spacing by duration) and barlines; beams, tuplets, grace
//! notes and ties; fret numbers and the tab's rhythm; systems stacked
//! without overlapping.

mod beams;
mod chord;
mod grace;
mod signs;
mod tab;
mod ties;

use std::collections::{BTreeMap, HashMap, HashSet};

use guitarpro::model::optimized::note::{NoteValue, StemDirection};
use guitarpro::model::optimized::timeline::BarlineStyle;
use guitarpro::model::optimized::track::MeasureRepeatKind;

use self::beams::{TupletSpan, draw_beams, draw_tuplet};
use self::chord::{ChordInput, ChordLayout, StemPlace, draw_stem, rest_shift, stem_up};
use self::tab::{LineGap, RhythmBeat, TabGeometry};
use self::ties::{PlacedHead, draw_ties, tie_above};
use crate::options::RenderOptions;
use crate::prepare::{BarContent, NoteRef, PlannedBar, PlannedBeat, PlannedVoice, StaffPlan};
use crate::scene::{BarScene, Item, Scene, StaffPlace, SystemScene};
use crate::smufl::{Glyph, Point, SmuflFont};

/// Space around the music, in staff spaces.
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
/// The least distance from the standard staff's bottom line to the tab's
/// top line.
const STAFF_DISTANCE: f32 = 3.0;
/// The least space between the standard staff's lowest item and the tab's
/// highest.
const STAFF_ITEM_GAP: f32 = 1.0;

pub(crate) fn layout(plan: &StaffPlan, font: &SmuflFont, options: &RenderOptions) -> Scene {
    let per_system = usize::from(options.bars_per_system.max(1));
    let setup = Setup {
        font,
        score: plan.score,
        tab: plan.tab.as_ref().map(|tab| TabGeometry::new(tab, options)),
        hidden_ties: plan
            .ties
            .iter()
            .filter_map(|tie| {
                tie.end
                    .filter(|end| end.bar / per_system == tie.start.bar / per_system)
            })
            .collect(),
    };
    let mut heads: HashMap<NoteRef, PlacedHead> = HashMap::new();
    let (mut systems, pieces): (Vec<SystemScene>, Vec<SystemPieces>) = plan
        .bars
        .chunks(per_system)
        .enumerate()
        .map(|(system, bars)| {
            let place = SystemPlace {
                system,
                first_bar: system * per_system,
            };
            layout_system(bars, place, &setup, &mut heads)
        })
        .unzip();
    draw_ties(font, &plan.ties, &heads, &mut systems, per_system);
    for (system, pieces) in systems.iter_mut().zip(pieces) {
        place_staves(&setup, system, pieces);
    }

    let mut scene = Scene::default();
    let mut cursor_y = PAGE_MARGIN;
    for mut system in systems {
        let (top, bottom) = system.vertical_extent(font);
        system.origin = Point::new(PAGE_MARGIN, cursor_y - top);
        cursor_y = system.origin.y + bottom + SYSTEM_GAP;
        scene.width = scene.width.max(system.width + 2.0 * PAGE_MARGIN);
        scene.systems.push(system);
    }
    scene.height = cursor_y - SYSTEM_GAP + PAGE_MARGIN;
    scene
}

/// What every system is drawn with.
struct Setup<'a> {
    font: &'a SmuflFont,
    /// The standard staff is drawn.
    score: bool,
    tab: Option<TabGeometry>,
    /// Tied-to notes whose tie starts in the same system: not on the tab.
    hidden_ties: HashSet<NoteRef>,
}

/// Which system is laid out, and the plan index of its first bar.
#[derive(Copy, Clone)]
struct SystemPlace {
    system: usize,
    first_bar: usize,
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
    /// The bar, in its system, and where in its items the barline goes.
    bar: usize,
    index: usize,
    x: f32,
    kind: BarlineKind,
}

/// What a system draws on its tab, the tab's top string at y = 0.
#[derive(Default)]
struct TabLayer {
    items: Vec<Item>,
    bars: Vec<Vec<Item>>,
    gaps: Vec<LineGap>,
}

/// A system's parts that wait until its staves are placed.
struct SystemPieces {
    staff_left: f32,
    tab: TabLayer,
    barlines: Vec<PendingBarline>,
}

fn layout_system(
    bars: &[PlannedBar],
    place: SystemPlace,
    setup: &Setup,
    heads: &mut HashMap<NoteRef, PlacedHead>,
) -> (SystemScene, SystemPieces) {
    let font = setup.font;
    let mut system = SystemScene::default();
    let staff_left = if setup.score && setup.tab.is_some() {
        BRACKET_ROOM
    } else {
        0.0
    };
    let mut pieces = SystemPieces {
        staff_left,
        tab: TabLayer::default(),
        barlines: Vec::new(),
    };
    let Some(first) = bars.first() else {
        return (system, pieces);
    };
    let mut x = staff_left + CLEF_MARGIN;
    let mut clef_width: f32 = 0.0;
    if setup.score {
        clef_width = signs::clef(font, first.clef, false, x, &mut system.items);
    }
    if let Some(geometry) = &setup.tab {
        clef_width = clef_width.max(tab::clef(font, geometry, x, &mut pieces.tab.items));
    }
    x += clef_width + SIGN_GAP;
    if setup.score {
        let key = if first.key_changed {
            signs::key_change(
                font,
                first.clef,
                first.previous_key,
                first.key_fifths,
                x,
                &mut system.items,
            )
        } else {
            signs::key(font, first.clef, first.key_fifths, x, &mut system.items)
        };
        if key > 0.0 {
            x += key + SIGN_GAP;
        }
    }
    if first.time_changed {
        let mut width: f32 = 0.0;
        if setup.score {
            width = signs::time(font, first.time, x, &mut system.items);
        }
        if let Some(geometry) = &setup.tab {
            width = width.max(tab::time(
                font,
                geometry,
                first.time,
                x,
                &mut pieces.tab.items,
            ));
        }
        x += width + SIGN_GAP;
    }
    system.music_start = x;

    for (offset, bar) in bars.iter().enumerate() {
        let mut scene = BarScene {
            index: bar.index,
            items: Vec::new(),
        };
        let mut tab_items = Vec::new();
        let context = BarContext {
            font,
            setup,
            bar,
            position: place.first_bar + offset,
            system: place.system,
            offset,
        };
        let mut out = BarOutput {
            score: &mut scene.items,
            tab: &mut tab_items,
            gaps: &mut pieces.tab.gaps,
            barlines: &mut pieces.barlines,
        };
        x = layout_bar(&context, offset == 0, x, &mut out, heads);
        system.bars.push(scene);
        pieces.tab.bars.push(tab_items);
    }

    if setup.score {
        let thickness = font.engraving_defaults().staff_line_thickness;
        for line in 0..5 {
            let y = line as f32;
            system.items.insert(
                0,
                Item::Line {
                    from: Point::new(staff_left, y),
                    to: Point::new(x, y),
                    thickness,
                },
            );
        }
    }
    system.width = x;
    (system, pieces)
}

/// Puts the tab under the standard staff (clear of its lowest item), draws
/// the tab's lines, the bracket and the barlines across the staves.
fn place_staves(setup: &Setup, system: &mut SystemScene, pieces: SystemPieces) {
    let font = setup.font;
    let mut staves: Vec<StaffPlace> = Vec::new();
    if setup.score {
        staves.push(signs::SCORE_STAFF);
    }
    if let Some(geometry) = &setup.tab {
        let SystemPieces { tab: layer, .. } = &pieces;
        let top = if setup.score {
            let (_, score_bottom) = system.vertical_extent(font);
            let (tab_top, _) = vertical_span(
                font,
                &layer
                    .items
                    .iter()
                    .chain(layer.bars.iter().flatten())
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            (4.0 + STAFF_DISTANCE).max(score_bottom + STAFF_ITEM_GAP - tab_top.min(0.0))
        } else {
            0.0
        };
        tab::string_lines(
            font,
            geometry,
            (pieces.staff_left, system.width),
            &layer.gaps,
            top,
            &mut system.items,
        );
        for item in &layer.items {
            let mut item = item.clone();
            item.shift(0.0, top);
            system.items.push(item);
        }
        for (scene, items) in system.bars.iter_mut().zip(&layer.bars) {
            for item in items {
                let mut item = item.clone();
                item.shift(0.0, top);
                scene.items.push(item);
            }
        }
        staves.push(geometry.place(top));
    }
    if let (true, Some(first), Some(last)) = (staves.len() > 1, staves.first(), staves.last()) {
        bracket(
            font,
            pieces.staff_left,
            first.top,
            last.bottom(),
            &mut system.items,
        );
    }
    for pending in pieces.barlines.iter().rev() {
        let Some(scene) = system.bars.get_mut(pending.bar) else {
            continue;
        };
        let mut drawn = Vec::new();
        match pending.kind {
            BarlineKind::RepeatOpen => {
                signs::repeat_open(font, pending.x, &staves, &mut drawn);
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
                    pending.x,
                    &staves,
                    &mut drawn,
                );
            }
        }
        let index = pending.index.min(scene.items.len());
        scene.items.splice(index..index, drawn);
    }
    system.staves = staves;
}

/// The bracket joining the staves from `top` to `bottom`, left of `left`
/// where a thin line joins them.
fn bracket(font: &SmuflFont, left: f32, top: f32, bottom: f32, items: &mut Vec<Item>) {
    let defaults = font.engraving_defaults();
    let thickness = defaults.bracket_thickness;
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
    let thin = defaults.thin_barline_thickness;
    items.push(Item::Line {
        from: Point::new(left + thin / 2.0, top),
        to: Point::new(left + thin / 2.0, bottom),
        thickness: thin,
    });
}

/// A bar being laid out: the font, the setup, the bar, its index in the
/// plan and in its system, and its system.
struct BarContext<'a> {
    font: &'a SmuflFont,
    setup: &'a Setup<'a>,
    bar: &'a PlannedBar,
    position: usize,
    system: usize,
    offset: usize,
}

/// Where a bar draws: its standard-staff items, its tab items (top string
/// at y = 0), the tab's line gaps and the barlines to draw.
struct BarOutput<'a> {
    score: &'a mut Vec<Item>,
    tab: &'a mut Vec<Item>,
    gaps: &'a mut Vec<LineGap>,
    barlines: &'a mut Vec<PendingBarline>,
}

/// Lays a bar out from `x` (just after the previous barline, or the
/// system's start signs); returns the x after its right barline.
fn layout_bar(
    context: &BarContext,
    opens_system: bool,
    start: f32,
    out: &mut BarOutput,
    heads: &mut HashMap<NoteRef, PlacedHead>,
) -> f32 {
    let (font, bar, setup) = (context.font, context.bar, context.setup);
    let mut x = start;
    if !opens_system {
        if bar.clef_changed && setup.score {
            x += signs::clef(font, bar.clef, true, x + CHANGE_MARGIN, out.score)
                + CHANGE_MARGIN
                + SIGN_GAP;
        }
        if bar.key_changed && setup.score {
            let key = signs::key_change(
                font,
                bar.clef,
                bar.previous_key,
                bar.key_fifths,
                x + CHANGE_MARGIN,
                out.score,
            );
            if key > 0.0 {
                x += key + CHANGE_MARGIN + SIGN_GAP;
            }
        }
        if bar.time_changed {
            let mut width: f32 = 0.0;
            if setup.score {
                width = signs::time(font, bar.time, x + CHANGE_MARGIN, out.score);
            }
            if let Some(geometry) = &setup.tab {
                width = width.max(tab::time(
                    font,
                    geometry,
                    bar.time,
                    x + CHANGE_MARGIN,
                    out.tab,
                ));
            }
            x += width + CHANGE_MARGIN + SIGN_GAP;
        }
    }
    if bar.repeat_open {
        out.barlines.push(PendingBarline {
            bar: context.offset,
            index: out.score.len(),
            x,
            kind: BarlineKind::RepeatOpen,
        });
        x += signs::repeat_open(font, x, &[], &mut Vec::new());
    }
    let content_start = x;
    x += if opens_system { 0.0 } else { BAR_PADDING };

    match &bar.content {
        BarContent::Voices(voices) => {
            x = layout_voices(context, voices, content_start, x, out, heads);
        }
        BarContent::Rest => {
            let end = content_start + MIN_BAR_WIDTH;
            if setup.score {
                centred(font, Glyph::RestWhole, 1.0, content_start, end, out.score);
            }
            if let Some(geometry) = setup.tab.as_ref().filter(|geometry| geometry.rhythm) {
                tab_whole_rest(font, geometry, content_start, end, out.tab);
            }
            x = end;
        }
        BarContent::Repeat(kind) => {
            let glyph = match kind {
                MeasureRepeatKind::Single => Glyph::Repeat1Bar,
                MeasureRepeatKind::Double => Glyph::Repeat2Bars,
                MeasureRepeatKind::Fourth => Glyph::Repeat4Bars,
                MeasureRepeatKind::Slash => Glyph::RepeatBarSlash,
            };
            let end = content_start + MIN_BAR_WIDTH;
            if setup.score {
                centred(font, glyph, 2.0, content_start, end, out.score);
            }
            if let Some(geometry) = &setup.tab {
                centred(font, glyph, geometry.middle(), content_start, end, out.tab);
            }
            x = end;
        }
    }
    out.barlines.push(PendingBarline {
        bar: context.offset,
        index: out.score.len(),
        x,
        kind: BarlineKind::Right {
            style: bar.right_barline,
            repeat_close: bar.repeat_close,
            last: bar.last,
        },
    });
    x + signs::barline(
        font,
        bar.right_barline,
        bar.repeat_close,
        bar.last,
        x,
        &[],
        &mut Vec::new(),
    )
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

/// Each beat's stem direction: the model's, else the voice's when the bar
/// has several, else by its notes (a beam group's together).
fn stem_directions(voice: &PlannedVoice, bar: &PlannedBar) -> Vec<bool> {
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
    for group in &voice.beams {
        let Some(first) = group.first().and_then(|index| voice.beats.get(*index)) else {
            continue;
        };
        let all: Vec<f32> = group
            .iter()
            .filter_map(|index| voice.beats.get(*index))
            .flat_map(ys)
            .collect();
        let up = explicit_up(first.stem)
            .or(voice.stem_up)
            .unwrap_or_else(|| stem_up(None, &all));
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
    context: &BarContext,
    voice: &PlannedVoice,
    beat: &PlannedBeat,
    up: bool,
    beamed: bool,
) -> ChordLayout {
    let font = context.font;
    let clef = context.bar.clef;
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
    if !beamed && let Some(stem) = layout.stem {
        let reach = draw_stem(font, &stem, stem.tip, true, &mut layout.items);
        layout.right = layout.right.max(reach);
    }
    let grace_up = voice.stem_up.unwrap_or(true);
    let before: Vec<_> = beat.graces.iter().filter(|grace| !grace.after).collect();
    if !before.is_empty() {
        let mut graces = grace::graces(font, &before, clef, grace_up);
        let shift = -(layout.left + GRACE_GAP + graces.width);
        for item in &mut graces.items {
            item.shift_x(shift);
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

/// Keeps the voices of a column apart: a rest moves (by whole spaces) past
/// the other voices' notes on its side; two chords clash when the lower
/// voice's top head is within a second of the upper voice's bottom one,
/// and the lower voice moves right by a head, unless both have the same
/// heads, which they share.
fn separate_voices(font: &SmuflFont, voices: &[PlannedVoice], entries: &mut [Entry]) {
    let side = |entry: &Entry| voices.get(entry.voice).and_then(|voice| voice.stem_up);
    let head_ys: Vec<f32> = entries
        .iter()
        .flat_map(|entry| entry.layout.heads.iter().map(|head| head.y))
        .collect();
    for entry in entries.iter_mut() {
        let Some(up) = side(entry) else {
            continue;
        };
        if !entry.layout.heads.is_empty() || head_ys.is_empty() {
            continue;
        }
        let (top, bottom) = vertical_span(font, &entry.layout.items);
        let overlap = if up {
            let highest = head_ys.iter().copied().fold(f32::INFINITY, f32::min);
            bottom - (highest - 0.5)
        } else {
            let lowest = head_ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            (lowest + 0.5) - top
        };
        if overlap > 0.0 {
            let distance = overlap.ceil() * if up { -1.0 } else { 1.0 };
            for item in &mut entry.layout.items {
                item.shift(0.0, distance);
            }
        }
    }

    let Some(upper) = entries
        .iter()
        .position(|entry| side(entry) == Some(true) && !entry.layout.heads.is_empty())
    else {
        return;
    };
    let Some(lower) = entries
        .iter()
        .position(|entry| side(entry) == Some(false) && !entry.layout.heads.is_empty())
    else {
        return;
    };
    let beat_of = |entry: &Entry| {
        voices
            .get(entry.voice)
            .and_then(|voice| voice.beats.get(entry.beat))
    };
    let same_heads =
        match (beat_of(&entries[upper]), beat_of(&entries[lower])) {
            (Some(high), Some(low)) => {
                let class = |value: NoteValue| match value {
                    NoteValue::Whole => 0,
                    NoteValue::Half => 1,
                    _ => 2,
                };
                class(high.value) == class(low.value)
                    && high.dots == low.dots
                    && high.notes.len() == low.notes.len()
                    && high.notes.iter().zip(&low.notes).all(|(first, second)| {
                        first.line == second.line && first.head == second.head
                    })
            }
            _ => false,
        };
    if same_heads {
        return;
    }
    let upper_heads = &entries[upper].layout.heads;
    let upper_bottom = upper_heads
        .iter()
        .map(|head| head.y)
        .fold(f32::NEG_INFINITY, f32::max);
    let width = upper_heads
        .iter()
        .map(|head| head.right - head.left)
        .fold(0.0_f32, f32::max);
    let lower_top = entries[lower]
        .layout
        .heads
        .iter()
        .map(|head| head.y)
        .fold(f32::INFINITY, f32::min);
    if lower_top <= upper_bottom + 0.51 {
        let layout = &mut entries[lower].layout;
        layout.shift_x(width);
        layout.left -= width;
        layout.right += width;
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
}

/// The fret numbers of a column's beats: tied-to notes hidden, or in
/// parentheses when their tie starts in an earlier system (or before the
/// drawn bars).
fn tab_cell(
    context: &BarContext,
    geometry: &TabGeometry,
    voices: &[PlannedVoice],
    members: &[(usize, usize)],
) -> TabCell {
    let frets_of = |voice_index: usize, beat_index: usize| -> Vec<(u8, u8, bool)> {
        let Some(beat) = voices
            .get(voice_index)
            .and_then(|voice| voice.beats.get(beat_index))
        else {
            return Vec::new();
        };
        beat.notes
            .iter()
            .enumerate()
            .filter_map(|(note_index, note)| {
                let (string, fret) = (note.string?, note.fret?);
                if !note.tie_end {
                    return Some((string, fret, false));
                }
                let note_ref = NoteRef {
                    bar: context.position,
                    voice: voice_index,
                    beat: beat_index,
                    note: note_index,
                };
                (!context.setup.hidden_ties.contains(&note_ref)).then_some((string, fret, true))
            })
            .collect()
    };
    let numbers = tab::numbers(
        members
            .iter()
            .flat_map(|(voice_index, beat_index)| frets_of(*voice_index, *beat_index)),
    );
    let rhythm_member = geometry
        .rhythm
        .then(|| members.iter().find(|(voice_index, _)| *voice_index == 0))
        .flatten();
    let rhythm = rhythm_member.map(|(voice_index, beat_index)| {
        (
            *beat_index,
            tab::numbers(frets_of(*voice_index, *beat_index)),
        )
    });
    let rest = rhythm_member
        .and_then(|(voice_index, beat_index)| {
            voices
                .get(*voice_index)
                .and_then(|voice| voice.beats.get(*beat_index))
        })
        .filter(|beat| beat.notes.is_empty())
        .map(|beat| tab::rest(context.font, geometry, beat.value, beat.dots));
    TabCell {
        numbers,
        rhythm,
        rest,
    }
}

/// The voices of a bar in columns by onset from `x`; returns the x where
/// the barline goes.
fn layout_voices(
    context: &BarContext,
    voices: &[PlannedVoice],
    content_start: f32,
    start: f32,
    out: &mut BarOutput,
    heads: &mut HashMap<NoteRef, PlacedHead>,
) -> f32 {
    let (font, bar, setup) = (context.font, context.bar, context.setup);
    let directions: Vec<Vec<bool>> = voices
        .iter()
        .map(|voice| stem_directions(voice, bar))
        .collect();
    let beamed: Vec<Vec<bool>> = voices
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
        .collect();

    let mut columns: BTreeMap<u32, Vec<(usize, usize)>> = BTreeMap::new();
    let mut bar_end = bar.length;
    for (voice_index, voice) in voices.iter().enumerate() {
        if voice.whole_rest {
            continue;
        }
        for (beat_index, beat) in voice.beats.iter().enumerate() {
            columns
                .entry(beat.onset)
                .or_default()
                .push((voice_index, beat_index));
            bar_end = bar_end.max(beat.onset + beat.ticks);
        }
    }

    // A fret number's centre, from a column's x: a notehead's middle.
    let number_centre = signs::glyph_width(font, Glyph::NoteheadBlack, 1.18) / 2.0;
    let mut placed: Vec<Vec<Option<PlacedBeat>>> = voices
        .iter()
        .map(|voice| vec![None; voice.beats.len()])
        .collect();
    let mut rhythm: Vec<Option<RhythmBeat>> =
        vec![None; voices.first().map_or(0, |voice| voice.beats.len())];
    let onsets: Vec<u32> = columns.keys().copied().collect();
    let mut x = start;
    for (column, (onset, members)) in columns.iter().enumerate() {
        let mut entries: Vec<Entry> = members
            .iter()
            .filter_map(|(voice_index, beat_index)| {
                let voice = voices.get(*voice_index)?;
                let beat = voice.beats.get(*beat_index)?;
                let up = directions[*voice_index][*beat_index];
                Some(Entry {
                    voice: *voice_index,
                    beat: *beat_index,
                    layout: if setup.score {
                        layout_beat(context, voice, beat, up, beamed[*voice_index][*beat_index])
                    } else {
                        empty_layout()
                    },
                })
            })
            .collect();
        separate_voices(font, voices, &mut entries);
        let mut left = entries
            .iter()
            .map(|entry| entry.layout.left)
            .fold(0.0_f32, f32::max);
        let mut right = entries
            .iter()
            .map(|entry| entry.layout.right)
            .fold(0.0_f32, f32::max);
        let cell = setup
            .tab
            .as_ref()
            .map(|geometry| (geometry, tab_cell(context, geometry, voices, members)));
        if let Some((geometry, cell)) = &cell {
            let half = tab::numbers_half_width(geometry, &cell.numbers);
            left = left.max(half - number_centre);
            right = right.max(number_centre + half);
            if let Some(rest) = &cell.rest {
                left = left.max(rest.right / 2.0 - number_centre);
                right = right.max(number_centre + rest.right / 2.0);
            }
        }
        x += left;
        if let Some((geometry, cell)) = cell {
            let centre = x + number_centre;
            tab::draw_numbers(geometry, &cell.numbers, centre, out.tab, out.gaps);
            if let Some(rest) = cell.rest {
                for mut item in rest.items {
                    item.shift_x(centre - rest.right / 2.0);
                    out.tab.push(item);
                }
            }
            if let Some((beat_index, own)) = cell.rhythm
                && let Some(beat) = voices.first().and_then(|voice| voice.beats.get(beat_index))
                && let Some(slot) = rhythm.get_mut(beat_index)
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
            let voice = &voices[entry.voice];
            let up = directions[entry.voice][entry.beat];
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
            let first_head = entry.layout.heads.first().map_or(x, |head| head.left);
            placed[entry.voice][entry.beat] = Some(PlacedBeat {
                stem: entry.layout.stem,
                span: TupletSpan {
                    left: entry
                        .layout
                        .heads
                        .iter()
                        .map(|head| head.left)
                        .fold(first_head, f32::min),
                    right: entry
                        .layout
                        .heads
                        .iter()
                        .map(|head| head.right)
                        .fold(x + 1.0, f32::max),
                    top,
                    bottom,
                },
            });
            out.score.append(&mut entry.layout.items);
        }
        let next = onsets.get(column + 1).copied().unwrap_or(bar_end);
        x += chord::spacing(next.saturating_sub(*onset), bar.quarter).max(right + 0.4);
    }
    x += BAR_END_PADDING;
    x = x.max(content_start + MIN_BAR_WIDTH);

    if let Some(geometry) = setup.tab.as_ref().filter(|geometry| geometry.rhythm)
        && let Some(voice) = voices.first()
    {
        if voice.whole_rest {
            tab_whole_rest(font, geometry, content_start, x, out.tab);
        } else {
            let tuplets: Vec<(u8, Vec<usize>)> = voice
                .tuplets
                .iter()
                .map(|tuplet| (tuplet.actual, tuplet.beats.clone()))
                .collect();
            tab::draw_rhythm(font, geometry, &rhythm, &voice.beams, &tuplets, out.tab);
        }
    }
    if !setup.score {
        return x;
    }

    for voice in voices.iter().filter(|voice| voice.whole_rest) {
        let y = 1.0 + rest_shift(NoteValue::Whole, voice.stem_up);
        centred(font, Glyph::RestWhole, y, content_start, x, out.score);
    }

    for (voice_index, voice) in voices.iter().enumerate() {
        for group in &voice.beams {
            let stems: Vec<StemPlace> = group
                .iter()
                .filter_map(|index| placed[voice_index].get(*index).copied().flatten())
                .filter_map(|beat| beat.stem)
                .collect();
            let tips = draw_beams(font, &stems, out.score);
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
        for tuplet in &voice.tuplets {
            let spans: Vec<TupletSpan> = tuplet
                .beats
                .iter()
                .filter_map(|index| placed[voice_index].get(*index).copied().flatten())
                .map(|beat| beat.span)
                .collect();
            let stems: Vec<bool> = tuplet
                .beats
                .iter()
                .filter_map(|index| placed[voice_index].get(*index).copied().flatten())
                .filter_map(|beat| beat.stem.map(|stem| stem.up))
                .collect();
            let above = voice
                .stem_up
                .unwrap_or_else(|| stems.iter().filter(|up| **up).count() * 2 >= stems.len());
            let bracket = !voice.beams.contains(&tuplet.beats);
            draw_tuplet(font, tuplet.actual, &spans, above, bracket, out.score);
        }
    }
    x
}

/// The highest and lowest y of some items.
fn vertical_span(font: &SmuflFont, items: &[Item]) -> (f32, f32) {
    items.iter().map(|item| item.bounds(font)).fold(
        (f32::INFINITY, f32::NEG_INFINITY),
        |(top, bottom), bounds| {
            (
                top.min(bounds.south_west.y),
                bottom.max(bounds.north_east.y),
            )
        },
    )
}

fn centred(font: &SmuflFont, glyph: Glyph, y: f32, start: f32, end: f32, items: &mut Vec<Item>) {
    let width = signs::glyph_width(font, glyph, 1.0);
    items.push(Item::Glyph {
        glyph,
        at: Point::new((start + end - width) / 2.0, y),
    });
}
