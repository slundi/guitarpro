//! A fingerprint per bar, for finding the same bars in other scores
//! (Roadmap-web 20.5, "exact bars"): what is played in the bar, whatever
//! string or fret, voice, technique or format.
//!
//! Counted: every note struck or held over in the bar, all voices
//! together — where it starts in the bar and for how long (note values,
//! dots and tuplets, so rests count by the gaps they leave), its pitch and
//! whether it is tied over from before. The pitches are kept apart from
//! the rest: a bar's [`BarShape::shape`] hashes them relative to its
//! [`BarShape::base`] (its first note), so the same bar in another key has
//! the same shape and a base moved by as much.
//!
//! Left out: strings and frets, voices, techniques and effects, grace
//! notes, dynamics, lyrics and chord names, and the ticks a format counts
//! in (onsets come from the durations).

use std::hash::Hasher;

use twox_hash::XxHash3_64;

use crate::model::optimized::beat::Beat;
use crate::model::optimized::global::MeasureIndex;
use crate::model::optimized::note::TieType;
use crate::model::optimized::track::{MeasureData, MeasureRepeatKind, Track};

/// Bump whenever what is hashed (or how) changes: a shape stored with
/// another version must be computed again before it's compared.
///
/// Also when the readers find other notes in the same file: indexed files are
/// then read again, for all that is stored of them. 2: GP3 chords, GP 5.00
/// tempo changes, GP6 keyboards and drums.
pub const BAR_HASH_VERSION: u32 = 2;

/// Ticks per quarter the onsets and durations are counted in.
const DIVISIONS: u32 = 960;

/// One bar's fingerprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct BarShape {
    /// The bar's rhythm and pitches relative to `base`;
    /// [`BarShape::EMPTY`] for a bar without a note.
    pub shape: u32,
    /// The MIDI pitch of its first note (the lowest of those starting
    /// first); 0 for an empty bar.
    pub base: u8,
}

impl BarShape {
    /// The shape of a bar without a note (no other bar has it).
    pub const EMPTY: u32 = 0;

    pub fn is_empty(self) -> bool {
        self.shape == Self::EMPTY
    }
}

/// A note in a bar, as hashed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Sounding {
    onset: u32,
    pitch: i32,
    duration: u32,
    tied_in: bool,
}

/// The notes of a bar, every voice, in order of onset then pitch.
fn bar_notes(measure: &MeasureData) -> Vec<Sounding> {
    let mut notes = Vec::new();
    for voice in measure.voices.values() {
        let mut cursor: u32 = 0;
        for beat in &voice.beats {
            // Guitar Pro's filler beats and grace beats take no time.
            if beat.gp_empty || beat.is_grace_beat() {
                continue;
            }
            let duration = beat.duration.ticks(DIVISIONS);
            push_beat(&mut notes, beat, cursor, duration);
            cursor = cursor.saturating_add(duration);
        }
    }
    notes.sort_unstable();
    notes.dedup();
    notes
}

fn push_beat(notes: &mut Vec<Sounding>, beat: &Beat, onset: u32, duration: u32) {
    if beat.gp_rest {
        return;
    }
    for note in beat.notes.iter().filter(|note| !note.gp_is_rest) {
        let Some(pitch) = note.pitch else { continue };
        notes.push(Sounding {
            onset,
            pitch: pitch.midi(),
            duration,
            tied_in: matches!(note.tie, Some(TieType::End | TieType::Continue)),
        });
    }
}

/// The shape of a bar's notes (sorted, see [`bar_notes`]).
fn shape_of(notes: &[Sounding]) -> BarShape {
    let Some(first) = notes.first() else {
        return BarShape::default();
    };
    let base = first.pitch;
    let mut hasher = XxHash3_64::default();
    for note in notes {
        hasher.write(&note.onset.to_le_bytes());
        hasher.write(&(note.pitch - base).to_le_bytes());
        hasher.write(&note.duration.to_le_bytes());
        hasher.write(&[u8::from(note.tied_in)]);
    }
    let full = hasher.finish();
    // The low half, never the empty bar's.
    let shape = u32::try_from(full & u64::from(u32::MAX)).unwrap_or(1);
    BarShape {
        shape: if shape == BarShape::EMPTY { 1 } else { shape },
        base: u8::try_from(base.clamp(0, 127)).unwrap_or(0),
    }
}

/// How many bars back a measure repeat (`%`) plays; `None` for a beat
/// repeat (`/`), which isn't a bar.
fn repeated_back(kind: MeasureRepeatKind) -> Option<usize> {
    match kind {
        MeasureRepeatKind::Single => Some(1),
        MeasureRepeatKind::Double => Some(2),
        MeasureRepeatKind::Fourth => Some(4),
        MeasureRepeatKind::Slash => None,
    }
}

/// Each bar's shape, from the first bar to the last with a note; empty
/// for a track without a note. A measure repeat (`%`) has the shape of the
/// bar it repeats.
pub fn track_bars(track: &Track) -> Vec<BarShape> {
    let Some(last) = track.measures.keys().next_back() else {
        return Vec::new();
    };
    let mut bars: Vec<BarShape> = Vec::with_capacity(usize::from(last.0) + 1);
    for index in 0..=last.0 {
        let shape = match track.measures.get(&MeasureIndex(index)) {
            None => BarShape::default(),
            Some(measure) => match measure
                .repeat
                .as_ref()
                .and_then(|repeat| repeated_back(repeat.kind))
            {
                Some(back) => bars
                    .len()
                    .checked_sub(back)
                    .and_then(|from| bars.get(from).copied())
                    .unwrap_or_default(),
                None => shape_of(&bar_notes(measure)),
            },
        };
        bars.push(shape);
    }
    while bars.last().is_some_and(|bar| bar.is_empty()) {
        bars.pop();
    }
    bars
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::optimized::global::{InstrumentId, TrackId};
    use serde_json::{Value, json};

    /// A note: `midi` as octave + step C..B (naturals and sharps), `tie`,
    /// on `string`/`fret`.
    fn note(midi: i32, tie: Option<&str>, string: u8, fret: u8) -> Value {
        let steps = [
            ("C", 0),
            ("C", 1),
            ("D", 0),
            ("D", 1),
            ("E", 0),
            ("F", 0),
            ("F", 1),
            ("G", 0),
            ("G", 1),
            ("A", 0),
            ("A", 1),
            ("B", 0),
        ];
        let (step, alter) = steps[usize::try_from(midi % 12).unwrap_or(0)];
        json!({
            "pitch": {"step": step, "alter": alter, "octave": midi / 12 - 1},
            "string": string, "fret": fret, "tie": tie,
            "techniques": [], "ornaments": [], "articulations": [],
            "left_finger": null, "right_finger": null, "notehead": null,
            "stem": null, "accidental": null, "arpeggiate": null,
            "display_pitch": null, "gp_is_rest": false
        })
    }

    fn plain(midi: i32) -> Value {
        note(midi, None, 1, 0)
    }

    /// A beat of `base` ("Quarter", "Eighth", …) holding `notes`.
    fn beat(base: &str, notes: Vec<Value>) -> Value {
        json!({
            "tick_offset": 0,
            "duration": {"base": base, "dots": 0, "tuplet": null},
            "notes": notes, "events": [], "dynamic": null, "slur": null,
            "lyrics": [], "beam_group": null, "tuplet": null, "beams": [],
            "grace_notes": [], "cue": false, "chord": null, "gp_empty": false
        })
    }

    fn quarter(notes: Vec<Value>) -> Value {
        beat("Quarter", notes)
    }

    fn rest(base: &str) -> Value {
        let mut rest = beat(base, Vec::new());
        rest["gp_rest"] = json!(true);
        rest
    }

    fn measure(index: u16, voices: Vec<(u8, Vec<Value>)>) -> Value {
        let voices: serde_json::Map<String, Value> = voices
            .into_iter()
            .map(|(id, beats)| (id.to_string(), json!({"voice_id": id, "beats": beats})))
            .collect();
        json!({"measure_index": index, "track_id": 0, "repeat": null, "voices": voices})
    }

    fn repeat(index: u16, kind: &str) -> Value {
        json!({"measure_index": index, "track_id": 0, "repeat": {"kind": kind}, "voices": {}})
    }

    fn track(measures: Vec<Value>) -> Track {
        Track {
            id: TrackId(0),
            name: String::new(),
            instrument: InstrumentId(0),
            staves: Vec::new(),
            measures: measures
                .into_iter()
                .map(|value| {
                    let measure: MeasureData =
                        serde_json::from_value(value).unwrap_or_else(|err| panic!("{err}"));
                    (measure.measure_index, measure)
                })
                .collect(),
            gp_diagrams: Vec::new(),
        }
    }

    fn one_bar(voices: Vec<(u8, Vec<Value>)>) -> BarShape {
        track_bars(&track(vec![measure(0, voices)]))
            .first()
            .copied()
            .unwrap_or_default()
    }

    #[test]
    fn the_same_notes_elsewhere_on_the_neck_or_in_another_voice_are_the_same_bar() {
        let written = one_bar(vec![(
            0,
            vec![quarter(vec![plain(60)]), quarter(vec![plain(64)])],
        )]);
        let other_frets = one_bar(vec![(
            0,
            vec![
                quarter(vec![note(60, None, 3, 5)]),
                quarter(vec![note(64, None, 2, 5)]),
            ],
        )]);
        let two_voices = one_bar(vec![
            (0, vec![quarter(vec![plain(60)]), rest("Quarter")]),
            (1, vec![rest("Quarter"), quarter(vec![plain(64)])]),
        ]);
        assert!(!written.is_empty());
        assert_eq!(written, other_frets);
        assert_eq!(written, two_voices);
    }

    #[test]
    fn rhythm_pitch_and_ties_make_a_bar_differ() {
        let written = one_bar(vec![(
            0,
            vec![quarter(vec![plain(60)]), quarter(vec![plain(64)])],
        )]);
        // Another rhythm: a rest between, or longer notes.
        let gap = one_bar(vec![(
            0,
            vec![
                quarter(vec![plain(60)]),
                rest("Quarter"),
                quarter(vec![plain(64)]),
            ],
        )]);
        let longer = one_bar(vec![(
            0,
            vec![beat("Half", vec![plain(60)]), quarter(vec![plain(64)])],
        )]);
        let other_note = one_bar(vec![(
            0,
            vec![quarter(vec![plain(60)]), quarter(vec![plain(65)])],
        )]);
        let tied = one_bar(vec![(
            0,
            vec![
                quarter(vec![note(60, Some("End"), 1, 0)]),
                quarter(vec![plain(64)]),
            ],
        )]);
        for other in [gap, longer, other_note, tied] {
            assert_ne!(written.shape, other.shape);
        }
    }

    #[test]
    fn another_key_has_the_same_shape_and_a_moved_base() {
        let in_c = one_bar(vec![(
            0,
            vec![
                quarter(vec![plain(48), plain(60)]),
                quarter(vec![plain(64)]),
            ],
        )]);
        let in_d = one_bar(vec![(
            0,
            vec![
                quarter(vec![plain(50), plain(62)]),
                quarter(vec![plain(66)]),
            ],
        )]);
        assert_eq!(in_c.shape, in_d.shape);
        assert_eq!((in_c.base, in_d.base), (48, 50), "the lowest first note");
    }

    #[test]
    fn grace_notes_and_filler_beats_take_no_time() {
        let written = one_bar(vec![(
            0,
            vec![quarter(vec![plain(60)]), quarter(vec![plain(64)])],
        )]);
        let mut filler = quarter(vec![plain(67)]);
        filler["gp_empty"] = json!(true);
        let with_filler = one_bar(vec![(
            0,
            vec![quarter(vec![plain(60)]), filler, quarter(vec![plain(64)])],
        )]);
        assert_eq!(written, with_filler);
    }

    #[test]
    fn a_track_gives_a_shape_per_bar_up_to_its_last_note() {
        let bars = track_bars(&track(vec![
            measure(0, vec![(0, vec![rest("Whole")])]),
            measure(1, vec![(0, vec![quarter(vec![plain(60)])])]),
            repeat(2, "Single"),
            measure(3, vec![(0, vec![quarter(vec![plain(62)])])]),
            repeat(4, "Double"),
            measure(6, vec![(0, vec![rest("Whole")])]),
        ]));
        assert_eq!(bars.len(), 5, "trailing empty bars dropped");
        assert!(bars[0].is_empty());
        assert_eq!(bars[2], bars[1], "% repeats the bar before");
        assert_eq!(bars[4], bars[2], "%% the one two bars back");
        assert_ne!(bars[3].base, bars[1].base);
        assert!(track_bars(&track(vec![])).is_empty());
        assert!(track_bars(&track(vec![measure(0, vec![(0, vec![rest("Whole")])])])).is_empty());
    }
}
