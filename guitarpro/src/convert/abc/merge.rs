//! Puts the voices' bars on one timeline: each voice becomes a track, the
//! tempo, meter, key, repeats and endings are shared.

use super::{
    AbcWarning,
    body::{Bar, Item, ROUNDING, Slurs, VoiceBars, beats},
};
use crate::model::optimized::{
    beat::Beat,
    global::{LyricLine, LyricLineId, MeasureIndex},
    metadata::{ChordSymbol, KeySignature, TimeSignature},
    timeline::{
        Barline, BarlineStyle, DEFAULT_QUARTER, JumpKind, Marker, MarkerKind, MeasureDef,
        NavigationEvent, set_ending,
    },
    track::Clef,
};

pub(super) struct Merged {
    pub(super) timeline: Vec<MeasureDef>,
    /// Per voice, per bar: its beats and clef change.
    pub(super) voices: Vec<Vec<(Vec<Beat>, Option<Clef>)>>,
    pub(super) chords: Vec<ChordSymbol>,
    /// Every voice's lyric lines, each with its voice.
    pub(super) lyric_lines: Vec<(usize, LyricLine)>,
    pub(super) warnings: Vec<AbcWarning>,
}

/// What the voices say together about one bar.
#[derive(Default)]
struct Shared {
    time: Option<TimeSignature>,
    key: Option<KeySignature>,
    tempo: Option<f32>,
    marker: Option<String>,
    jumps: Vec<JumpKind>,
    repeat_open: bool,
    repeat_close: Option<u8>,
    style_left: Option<BarlineStyle>,
    style_right: Option<BarlineStyle>,
    volta: Vec<u8>,
    line: usize,
}

impl Shared {
    /// Adds what a voice's bar says; the first voice to say it wins.
    fn take(&mut self, bar: &Bar) {
        self.time = self.time.or(bar.time);
        self.key = self.key.or(bar.key);
        self.tempo = self.tempo.or(bar.tempo);
        self.marker = self.marker.take().or_else(|| bar.marker.clone());
        if self.jumps.is_empty() {
            self.jumps.clone_from(&bar.jumps);
        }
        self.repeat_open |= bar.repeat_open;
        self.repeat_close = self.repeat_close.or(bar.repeat_close);
        self.style_left = self.style_left.or(bar.style_left);
        self.style_right = self.style_right.or(bar.style_right);
        if self.volta.is_empty() {
            self.volta.clone_from(&bar.volta);
        }
        if self.line == 0 {
            self.line = bar.line;
        }
    }

    /// Ends a section: a repeat end or a double bar.
    fn ends_section(&self) -> bool {
        self.repeat_close.is_some() || self.style_right.is_some()
    }
}

fn written_length(beats: &[Beat]) -> u32 {
    beats.last().map_or(0, |beat| {
        beat.tick_offset
            .saturating_add(beat.duration.ticks(DEFAULT_QUARTER))
    })
}

pub(super) fn merge(
    voices: Vec<VoiceBars>,
    tempo: f32,
    time: Option<TimeSignature>,
    key: KeySignature,
) -> Merged {
    // A tune without a note is one bar of rest.
    let count = voices
        .iter()
        .map(|voice| voice.bars.len())
        .max()
        .unwrap_or(0)
        .max(1);
    let mut shared: Vec<Shared> = (0..count).map(|_| Shared::default()).collect();
    for voice in &voices {
        for (bar, shared) in voice.bars.iter().zip(&mut shared) {
            shared.take(bar);
        }
    }

    let mut chords = Vec::new();
    let mut lyric_lines = Vec::new();
    let mut warnings = Vec::new();
    let mut contents = Vec::with_capacity(voices.len());
    let mut lengths = vec![0; count];
    for (voice, mut found) in voices.into_iter().enumerate() {
        // The voice's lyric lines go after those of the voices before.
        let offset = u8::try_from(lyric_lines.len()).unwrap_or(u8::MAX);
        for item in found.bars.iter_mut().flat_map(|bar| &mut bar.items) {
            for anchor in &mut item.lyrics {
                anchor.lyric_line_id = LyricLineId(anchor.lyric_line_id.0.saturating_add(offset));
            }
        }
        lyric_lines.extend(found.lyric_lines.into_iter().map(|line| (voice, line)));
        chords.append(&mut found.chords);
        warnings.append(&mut found.warnings);

        let mut slurs = Slurs::default();
        let bars: Vec<(Vec<Beat>, Option<Clef>)> = found
            .bars
            .into_iter()
            .map(|bar| (beats(bar.items, &mut slurs), bar.clef))
            .collect();
        for ((beats, _), length) in bars.iter().zip(&mut lengths) {
            *length = written_length(beats).max(*length);
        }
        contents.push(bars);
    }

    let mut timeline = Vec::with_capacity(count);
    let mut time_now = time;
    let mut key_now = key;
    let mut tempo_now = tempo;
    for (position, length) in lengths.into_iter().enumerate() {
        let edge = {
            let bar = &shared[position];
            let next = shared.get(position + 1);
            let before = position.checked_sub(1).map(|i| &shared[i]);
            position == 0
                || position + 1 == count
                || bar.repeat_open
                || bar.ends_section()
                || !bar.volta.is_empty()
                || next.is_some_and(|next| next.repeat_open || !next.volta.is_empty())
                || before.is_some_and(Shared::ends_section)
        };
        let bar = &mut shared[position];
        let index = MeasureIndex(position as u16);
        let first = position == 0;
        let new_time = bar.time.filter(|&new| Some(new) != time_now);
        time_now = bar.time.or(time_now);
        let new_key = bar.key.filter(|&new| new != key_now);
        key_now = bar.key.unwrap_or(key_now);
        let new_tempo = bar.tempo.filter(|&new| new != tempo_now);
        tempo_now = bar.tempo.unwrap_or(tempo_now);

        let nominal = time_now
            .and_then(|time| time.measure_ticks(u64::from(DEFAULT_QUARTER)))
            .and_then(|ticks| u32::try_from(ticks).ok());
        let mut warn = |what: &str| {
            warnings.push(AbcWarning {
                line: bar.line,
                column: 1,
                message: format!("bar {} is {what} than the meter", position + 1),
            });
        };
        // A short bar is meant at the tune's ends and at repeats and double
        // bars (pickups, and the bars completing them).
        let duration_ticks = match nominal {
            Some(nominal) if length == 0 || length.abs_diff(nominal) <= ROUNDING => nominal,
            Some(nominal) if length < nominal && !edge => {
                warn("shorter");
                nominal
            }
            Some(nominal) if length > nominal => {
                warn("longer");
                length
            }
            _ => length,
        };

        let mut navigation = Vec::new();
        let mut jump = |kind, repeat_count| {
            navigation.push(NavigationEvent {
                measure_index: index,
                kind,
                repeat_count,
            });
        };
        if bar.repeat_open {
            jump(JumpKind::RepeatOpen, None);
        }
        if let Some(passes) = bar.repeat_close {
            jump(JumpKind::RepeatClose, Some(passes));
        }
        for &kind in &bar.jumps {
            jump(kind, None);
        }
        let barline = |style: Option<BarlineStyle>| {
            style.map(|style| Barline {
                style,
                ending: None,
            })
        };
        timeline.push(MeasureDef {
            index,
            tempo: if first { Some(tempo_now) } else { new_tempo },
            time_signature: if first { time_now } else { new_time },
            key_signature: if first { Some(key_now) } else { new_key },
            marker: bar.marker.take().map(|label| Marker {
                label,
                kind: MarkerKind::Custom,
                gp_color: None,
            }),
            navigation,
            tick_resolution: DEFAULT_QUARTER as u16,
            duration_ticks,
            barline_left: barline(bar.style_left),
            barline_right: barline(bar.style_right),
            gp_beams: None,
            gp_fermatas: Vec::new(),
            gp_free_time: false,
        });
    }
    for (first, last, numbers, closed) in endings(&shared) {
        set_ending(&mut timeline, first, last, &numbers, None, closed);
    }

    // A voice that stops early rests to the end.
    for bars in &mut contents {
        for measure in timeline.iter().skip(bars.len()) {
            let rest = Item {
                ticks: measure.duration_ticks,
                ..Item::default()
            };
            bars.push((beats(vec![rest], &mut Slurs::default()), None));
        }
    }

    Merged {
        timeline,
        voices: contents,
        chords,
        lyric_lines,
        warnings,
    }
}

/// The volta brackets as (first, last, passes, closed): each runs to the next
/// repeat end or double bar, or covers its first bar when none comes before
/// the next volta.
fn endings(bars: &[Shared]) -> Vec<(usize, usize, Vec<u8>, bool)> {
    let mut found = Vec::new();
    for (first, bar) in bars.iter().enumerate() {
        if bar.volta.is_empty() {
            continue;
        }
        let last = bars
            .iter()
            .enumerate()
            .skip(first)
            .take_while(|(index, bar)| *index == first || bar.volta.is_empty())
            .find(|(_, bar)| bar.ends_section())
            .map_or(first, |(index, _)| index);
        let closed = bars[last].repeat_close.is_some();
        found.push((first, last, bar.volta.clone(), closed));
    }
    found
}
