//! A staff plan → a scene: a fixed number of bars per system, the beats of
//! every voice in columns by onset at fixed spacing by duration, beams,
//! tuplets, grace notes and ties; systems stacked without overlapping.

mod beams;
mod chord;
mod grace;
mod signs;
mod ties;

use std::collections::{BTreeMap, HashMap};

use guitarpro::model::optimized::note::{NoteValue, StemDirection};
use guitarpro::model::optimized::track::MeasureRepeatKind;

use self::beams::{TupletSpan, draw_beams, draw_tuplet};
use self::chord::{ChordInput, ChordLayout, StemPlace, draw_stem, rest_shift, stem_up};
use self::ties::{PlacedHead, draw_ties, tie_above};
use crate::prepare::{BarContent, NoteRef, PlannedBar, PlannedBeat, PlannedVoice, StaffPlan};
use crate::scene::{BarScene, Item, Scene, SystemScene};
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

pub(crate) fn layout(plan: &StaffPlan, font: &SmuflFont, bars_per_system: u16) -> Scene {
    let per_system = usize::from(bars_per_system.max(1));
    let mut heads: HashMap<NoteRef, PlacedHead> = HashMap::new();
    let mut systems: Vec<SystemScene> = plan
        .bars
        .chunks(per_system)
        .enumerate()
        .map(|(system, bars)| {
            let place = SystemPlace {
                system,
                first_bar: system * per_system,
            };
            layout_system(bars, place, font, &mut heads)
        })
        .collect();
    draw_ties(font, &plan.ties, &heads, &mut systems, per_system);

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

/// Which system is laid out, and the plan index of its first bar.
#[derive(Copy, Clone)]
struct SystemPlace {
    system: usize,
    first_bar: usize,
}

fn layout_system(
    bars: &[PlannedBar],
    place: SystemPlace,
    font: &SmuflFont,
    heads: &mut HashMap<NoteRef, PlacedHead>,
) -> SystemScene {
    let mut system = SystemScene::default();
    let Some(first) = bars.first() else {
        return system;
    };
    let mut x = CLEF_MARGIN;
    x += signs::clef(font, first.clef, false, x, &mut system.items) + SIGN_GAP;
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
    if first.time_changed {
        x += signs::time(font, first.time, x, &mut system.items) + SIGN_GAP;
    }
    system.music_start = x;

    for (offset, bar) in bars.iter().enumerate() {
        let mut scene = BarScene {
            index: bar.index,
            items: Vec::new(),
        };
        let context = BarContext {
            font,
            bar,
            position: place.first_bar + offset,
            system: place.system,
        };
        x = layout_bar(&context, offset == 0, x, &mut scene.items, heads);
        system.bars.push(scene);
    }

    let thickness = font.engraving_defaults().staff_line_thickness;
    for line in 0..5 {
        let y = line as f32;
        system.items.insert(
            0,
            Item::Line {
                from: Point::new(0.0, y),
                to: Point::new(x, y),
                thickness,
            },
        );
    }
    system.width = x;
    system
}

/// A bar being laid out: the font, the bar, its index in the plan, and its
/// system.
struct BarContext<'a> {
    font: &'a SmuflFont,
    bar: &'a PlannedBar,
    position: usize,
    system: usize,
}

/// Lays a bar out from `x` (just after the previous barline, or the
/// system's start signs); returns the x after its right barline.
fn layout_bar(
    context: &BarContext,
    opens_system: bool,
    start: f32,
    items: &mut Vec<Item>,
    heads: &mut HashMap<NoteRef, PlacedHead>,
) -> f32 {
    let (font, bar) = (context.font, context.bar);
    let mut x = start;
    if !opens_system {
        if bar.clef_changed {
            x += signs::clef(font, bar.clef, true, x + CHANGE_MARGIN, items)
                + CHANGE_MARGIN
                + SIGN_GAP;
        }
        if bar.key_changed {
            let key = signs::key_change(
                font,
                bar.clef,
                bar.previous_key,
                bar.key_fifths,
                x + CHANGE_MARGIN,
                items,
            );
            if key > 0.0 {
                x += key + CHANGE_MARGIN + SIGN_GAP;
            }
        }
        if bar.time_changed {
            x += signs::time(font, bar.time, x + CHANGE_MARGIN, items) + CHANGE_MARGIN + SIGN_GAP;
        }
    }
    if bar.repeat_open {
        x += signs::repeat_open(font, x, items);
    }
    let content_start = x;
    x += if opens_system { 0.0 } else { BAR_PADDING };

    match &bar.content {
        BarContent::Voices(voices) => {
            x = layout_voices(context, voices, content_start, x, items, heads);
        }
        BarContent::Rest => {
            let end = content_start + MIN_BAR_WIDTH;
            centred(font, Glyph::RestWhole, 1.0, content_start, end, items);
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
            centred(font, glyph, 2.0, content_start, end, items);
            x = end;
        }
    }
    x + signs::barline(
        font,
        bar.right_barline,
        bar.repeat_close,
        bar.last,
        x,
        items,
    )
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

/// The voices of a bar in columns by onset from `x`; returns the x where
/// the barline goes.
fn layout_voices(
    context: &BarContext,
    voices: &[PlannedVoice],
    content_start: f32,
    start: f32,
    items: &mut Vec<Item>,
    heads: &mut HashMap<NoteRef, PlacedHead>,
) -> f32 {
    let (font, bar) = (context.font, context.bar);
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

    let mut placed: Vec<Vec<Option<PlacedBeat>>> = voices
        .iter()
        .map(|voice| vec![None; voice.beats.len()])
        .collect();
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
                    layout: layout_beat(
                        context,
                        voice,
                        beat,
                        up,
                        beamed[*voice_index][*beat_index],
                    ),
                })
            })
            .collect();
        separate_voices(font, voices, &mut entries);
        let left = entries
            .iter()
            .map(|entry| entry.layout.left)
            .fold(0.0_f32, f32::max);
        let right = entries
            .iter()
            .map(|entry| entry.layout.right)
            .fold(0.0_f32, f32::max);
        x += left;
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
            items.append(&mut entry.layout.items);
        }
        let next = onsets.get(column + 1).copied().unwrap_or(bar_end);
        x += chord::spacing(next.saturating_sub(*onset), bar.quarter).max(right + 0.4);
    }
    x += BAR_END_PADDING;
    x = x.max(content_start + MIN_BAR_WIDTH);

    for voice in voices.iter().filter(|voice| voice.whole_rest) {
        let y = 1.0 + rest_shift(NoteValue::Whole, voice.stem_up);
        centred(font, Glyph::RestWhole, y, content_start, x, items);
    }

    for (voice_index, voice) in voices.iter().enumerate() {
        for group in &voice.beams {
            let stems: Vec<StemPlace> = group
                .iter()
                .filter_map(|index| placed[voice_index].get(*index).copied().flatten())
                .filter_map(|beat| beat.stem)
                .collect();
            let tips = draw_beams(font, &stems, items);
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
            draw_tuplet(font, tuplet.actual, &spans, above, bracket, items);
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
