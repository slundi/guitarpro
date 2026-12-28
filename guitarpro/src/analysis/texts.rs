//! Words over and under the staves: tempo marks, section names, jumps and
//! lyrics.

use std::collections::BTreeMap;

use crate::model::optimized::beat::Beat;
use crate::model::optimized::effect::BeatEvent;
use crate::model::optimized::global::{LyricLineId, Score, TrackId};
use crate::model::optimized::note::NoteValue;
use crate::model::optimized::timeline::{JumpKind, MeasureDef};
use crate::model::optimized::track::Track;

/// A time in the drawn bars: a bar's position in the plan and a tick in it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    pub bar: usize,
    pub tick: u32,
}

/// A tempo mark: "♩ = 120".
#[derive(Clone, Debug, PartialEq)]
pub struct TempoMark {
    pub at: Position,
    pub unit: NoteValue,
    pub dots: u8,
    pub bpm: f32,
}

/// What goes over a system's first staff.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Directions {
    pub tempos: Vec<TempoMark>,
    pub sections: Vec<(Position, String)>,
    /// Segno and coda signs, at the start of their bar.
    pub signs: Vec<(usize, JumpKind)>,
    /// "D.C.", "Fine"…, at the end of their bar.
    pub jumps: Vec<(usize, &'static str)>,
}

/// A syllable under its beat.
#[derive(Clone, Debug, PartialEq)]
pub struct Syllable {
    pub at: Position,
    pub text: String,
    /// The word goes on in the next one.
    pub hyphen: bool,
    /// Held: a line to the next one.
    pub extend: bool,
}

pub(crate) fn jump_text(kind: JumpKind) -> Option<&'static str> {
    Some(match kind {
        JumpKind::DaCapo => "D.C.",
        JumpKind::DalSegno => "D.S.",
        JumpKind::DaCapoAlCoda => "D.C. al Coda",
        JumpKind::DalSegnoAlCoda => "D.S. al Coda",
        JumpKind::DaCapoAlFine => "D.C. al Fine",
        JumpKind::DalSegnoAlFine => "D.S. al Fine",
        JumpKind::Fine => "Fine",
        JumpKind::ToCoda => "To Coda",
        JumpKind::RepeatOpen | JumpKind::RepeatClose | JumpKind::Segno | JumpKind::Coda => {
            return None;
        }
    })
}

/// A beat's tempo: beats per minute, the beat's value and dots.
fn beat_tempo(beat: &Beat) -> Option<(f32, NoteValue, u8)> {
    let marks = beat.events.iter().find_map(|event| match event {
        BeatEvent::Metronome(mark) => Some((mark.bpm, mark.beat_unit, mark.beat_unit_dots)),
        _ => None,
    });
    let events = beat.events.iter().find_map(|event| match event {
        BeatEvent::Tempo(tempo) => Some((tempo.bpm, NoteValue::Quarter, 0)),
        _ => None,
    });
    let mix = beat
        .gp_mix_table
        .as_ref()
        .and_then(|mix| mix.tempo.as_ref())
        .map(|tempo| (f32::from(tempo.value), NoteValue::Quarter, 0));
    marks.or(events).or(mix).filter(|(bpm, ..)| *bpm > 0.0)
}

/// Every beat of a track in the `count` bars from `first`, with its time.
fn timed_beats<'score>(
    score: &'score Score,
    track: &'score Track,
    first: usize,
    count: usize,
) -> impl Iterator<Item = (Position, &'score Beat)> {
    (0..count).flat_map(move |bar| {
        let measure = score.timeline.get(first + bar);
        let data = measure.and_then(|measure| track.measures.get(&measure.index));
        let quarter = measure.map_or(0, MeasureDef::quarter);
        data.into_iter()
            .flat_map(|data| data.voices.values())
            .flat_map(move |voice| {
                let starts = voice.beat_starts(quarter);
                voice.beats.iter().zip(starts)
            })
            .map(move |(beat, tick)| (Position { bar, tick }, beat))
    })
}

/// The directions of the `count` bars from `first`: the tempo in effect at
/// the first one, then its changes.
pub fn directions(score: &Score, first: usize, count: usize) -> Directions {
    let mut directions = Directions::default();
    let mut tempos: BTreeMap<Position, (f32, NoteValue, u8)> = BTreeMap::new();
    let start = Position { bar: 0, tick: 0 };
    let mut before = score
        .timeline
        .iter()
        .take(first + 1)
        .filter_map(|measure| measure.tempo);
    if let Some(bpm) = before.next_back() {
        tempos.insert(start, (bpm, NoteValue::Quarter, 0));
    }
    for (bar, measure) in score.timeline.iter().skip(first).take(count).enumerate() {
        let at = Position { bar, tick: 0 };
        if let Some(bpm) = measure.tempo {
            tempos.insert(at, (bpm, NoteValue::Quarter, 0));
        }
        if let Some(marker) = &measure.marker {
            directions.sections.push((at, marker.label.clone()));
        }
        for event in &measure.navigation {
            match event.kind {
                JumpKind::Segno | JumpKind::Coda => directions.signs.push((bar, event.kind)),
                kind => directions
                    .jumps
                    .extend(jump_text(kind).map(|text| (bar, text))),
            }
        }
    }
    for track in &score.tracks {
        for (at, beat) in timed_beats(score, track, first, count) {
            if let Some(tempo) = beat_tempo(beat) {
                tempos.insert(at, tempo);
            }
            for event in &beat.events {
                if let BeatEvent::Rehearsal(mark) = event {
                    directions.sections.push((at, mark.label.clone()));
                }
            }
        }
    }
    let mut last = None;
    for (at, (bpm, unit, dots)) in tempos {
        if bpm > 0.0 && last.replace((bpm, unit, dots)) != Some((bpm, unit, dots)) {
            directions.tempos.push(TempoMark {
                at,
                unit,
                dots,
                bpm,
            });
        }
    }
    directions
        .sections
        .retain(|(_, label)| !label.trim().is_empty());
    directions.sections.sort_by_key(|(at, _)| *at);
    directions.sections.dedup();
    directions
}

/// The lyrics shown with a track, one row per verse: its own, but those
/// shown with another track, and other tracks' shown with it.
pub fn lyrics(score: &Score, track_index: usize, first: usize, count: usize) -> Vec<Vec<Syllable>> {
    let shown_on = |line: LyricLineId, anchor: usize| -> Vec<usize> {
        let displays: Vec<usize> = score
            .lyric_projections
            .iter()
            .filter(|projection| {
                projection.lyric_line_id == line
                    && projection.anchor_track == TrackId(u8::try_from(anchor).unwrap_or(u8::MAX))
            })
            .map(|projection| usize::from(projection.display_track.0))
            .collect();
        if displays.is_empty() {
            vec![anchor]
        } else {
            displays
        }
    };
    let mut rows: BTreeMap<(u8, usize, u8), BTreeMap<Position, Syllable>> = BTreeMap::new();
    for (anchor, track) in score.tracks.iter().enumerate() {
        for (at, beat) in timed_beats(score, track, first, count) {
            for lyric in &beat.lyrics {
                let id = lyric.lyric_line_id;
                let Some(line) = score.lyric_lines.get(usize::from(id.0)) else {
                    continue;
                };
                let Some(syllable) = line
                    .syllables
                    .get(usize::from(lyric.syllable_index))
                    .filter(|syllable| !syllable.text.trim().is_empty())
                else {
                    continue;
                };
                if !shown_on(id, anchor).contains(&track_index) {
                    continue;
                }
                rows.entry((line.number.unwrap_or(0), anchor, id.0))
                    .or_default()
                    .entry(at)
                    .or_insert_with(|| Syllable {
                        at,
                        text: syllable.text.trim().to_string(),
                        hyphen: syllable.hyphen,
                        extend: syllable.extend,
                    });
            }
        }
    }
    rows.into_values()
        .map(|row| row.into_values().collect())
        .collect()
}
