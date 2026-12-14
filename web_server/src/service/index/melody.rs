//! A track's melody line for the search by notes (the stored form is
//! `store::index::melody`): the top note of each beat, voice by voice, in
//! written order.

use guitarpro::model::optimized::beat::Beat;
use guitarpro::model::optimized::note::TieType;
use std::ops::RangeInclusive;

use guitarpro::model::optimized::track::Track;
use serde::Serialize;

use super::family::instrument_family;
use crate::service::score_file::LoadedFile;
use crate::service::track_info;
use crate::store::index::melody::{Melody, MelodyBuilder, SEPARATOR};

/// The MIDI pitch of a beat's top note, when that note starts there: rests,
/// unpitched (ghost) notes and Guitar Pro's empty filler beats have none,
/// nor does a beat whose top note is tied over from before. Grace notes
/// are left out.
fn top_note(beat: &Beat) -> Option<i32> {
    if beat.gp_empty {
        return None;
    }
    let (midi, tie) = beat
        .notes
        .iter()
        .filter(|note| !note.gp_is_rest)
        .filter_map(|note| note.pitch.map(|pitch| (pitch.midi(), note.tie)))
        .max_by_key(|(midi, _)| *midi)?;
    match tie {
        Some(TieType::End | TieType::Continue) => None,
        Some(TieType::Start) | None => Some(midi),
    }
}

/// `track`'s melody; `None` for drums and a track without notes. Each voice
/// is its own line; measure repeats (`%`) add nothing.
pub fn track_melody(track: &Track, is_percussion: bool) -> Option<Melody> {
    bars_melody(track, is_percussion, 0..=u16::MAX)
}

/// [`track_melody`] of the bars `bars` (0-based) only.
fn bars_melody(track: &Track, is_percussion: bool, bars: RangeInclusive<u16>) -> Option<Melody> {
    if is_percussion {
        return None;
    }
    let mut voice_ids: Vec<u8> = track
        .measures
        .values()
        .flat_map(|measure| measure.voices.keys().copied())
        .collect();
    voice_ids.sort_unstable();
    voice_ids.dedup();

    let mut builder = MelodyBuilder::default();
    for voice_id in voice_ids {
        for (index, measure) in track.measures.range(
            guitarpro::model::optimized::global::MeasureIndex(*bars.start())
                ..=guitarpro::model::optimized::global::MeasureIndex(*bars.end()),
        ) {
            let Some(voice) = measure.voices.get(&voice_id) else {
                continue;
            };
            for midi in voice.beats.iter().filter_map(top_note) {
                builder.push(midi, index.0);
            }
        }
        builder.end_voice();
    }
    builder.finish()
}

/// The melody of some bars of an open score's track, to search for
/// (Roadmap-web 20.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PassageMelody {
    /// One line per voice with notes: pitch letters (`a` = C … `l` = B),
    /// `|` between lines (the search's `passage`).
    pub passage: String,
    /// Notes in all the lines.
    pub notes: usize,
    /// The track's instrument family, as the index writes it.
    pub family: String,
}

/// The melody of bars `first_bar..=last_bar` (0-based) of `file`'s track
/// `track`, as the index reads melodies; `None` for a track the score
/// hasn't.
pub fn passage_melody(
    file: &LoadedFile,
    track: usize,
    first_bar: u16,
    last_bar: u16,
) -> Option<PassageMelody> {
    let score = &file.score.score;
    let scored = score.tracks.get(track)?;
    let facts = track_info::instrument_facts(score, scored);
    let program = score
        .instruments
        .get(usize::from(scored.instrument.0))
        .map_or(0, |instrument| instrument.midi_program);
    let family = instrument_family(program, facts.is_percussion).to_owned();
    let melody = bars_melody(scored, facts.is_percussion, first_bar..=last_bar);
    let passage = melody
        .map(|melody| melody.pitches.trim_end_matches(SEPARATOR).to_owned())
        .unwrap_or_default();
    let notes = passage
        .chars()
        .filter(|symbol| *symbol != SEPARATOR)
        .count();
    Some(PassageMelody {
        passage,
        notes,
        family,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use guitarpro::model::optimized::global::{InstrumentId, TrackId};
    use guitarpro::model::optimized::track::MeasureData;
    use serde_json::{Value, json};

    /// A note of `step` in octave 4 (`None`: unpitched).
    fn note(step: Option<&str>, tie: Option<&str>, rest: bool) -> Value {
        let pitch = step.map(|step| json!({"step": step, "alter": 0, "octave": 4}));
        json!({
            "pitch": pitch, "string": null, "fret": null, "tie": tie,
            "techniques": [], "ornaments": [], "articulations": [],
            "left_finger": null, "right_finger": null, "notehead": null,
            "stem": null, "accidental": null, "arpeggiate": null,
            "display_pitch": null, "gp_is_rest": rest
        })
    }

    fn plain(step: &str) -> Value {
        note(Some(step), None, false)
    }

    fn beat(notes: Vec<Value>) -> Value {
        json!({
            "tick_offset": 0,
            "duration": {"base": "Quarter", "dots": 0, "tuplet": null},
            "notes": notes, "events": [], "dynamic": null, "slur": null,
            "lyrics": [], "beam_group": null, "tuplet": null, "beams": [],
            "grace_notes": [], "cue": false, "chord": null, "gp_empty": false
        })
    }

    /// A measure with voices `(voice id, beats)`.
    fn measure(index: u16, voices: Vec<(u8, Vec<Value>)>) -> MeasureData {
        let voices: serde_json::Map<String, Value> = voices
            .into_iter()
            .map(|(id, beats)| (id.to_string(), json!({"voice_id": id, "beats": beats})))
            .collect();
        serde_json::from_value(json!({
            "measure_index": index,
            "track_id": 0,
            "repeat": null,
            "voices": voices,
        }))
        .expect("a measure")
    }

    fn track(measures: Vec<MeasureData>) -> Track {
        Track {
            id: TrackId(0),
            name: String::new(),
            instrument: InstrumentId(0),
            staves: Vec::new(),
            measures: measures
                .into_iter()
                .map(|measure| (measure.measure_index, measure))
                .collect(),
            gp_diagrams: Vec::new(),
        }
    }

    #[test]
    fn some_bars_give_their_own_notes_only() {
        let song = track(vec![
            measure(0, vec![(0, vec![beat(vec![plain("C")])])]),
            measure(
                1,
                vec![
                    (0, vec![beat(vec![plain("D")]), beat(vec![plain("E")])]),
                    (1, vec![beat(vec![plain("G")])]),
                ],
            ),
            measure(2, vec![(0, vec![beat(vec![plain("F")])])]),
        ]);
        let middle = bars_melody(&song, false, 1..=1).expect("notes");
        assert_eq!(middle.pitches, "ce|h|");
        assert_eq!(
            bars_melody(&song, false, 1..=2).expect("notes").pitches,
            "cef|h|"
        );
        assert_eq!(bars_melody(&song, false, 5..=9), None);
        assert_eq!(bars_melody(&song, true, 0..=2), None);
    }

    #[test]
    fn the_top_note_of_each_beat_makes_the_line() {
        let song = track(vec![
            measure(
                0,
                vec![(
                    0,
                    vec![
                        // A C major chord counts as its top note, G.
                        beat(vec![plain("C"), plain("G"), plain("E")]),
                        beat(vec![]),
                        beat(vec![note(None, None, true)]),
                        beat(vec![note(None, None, false)]),
                        beat(vec![plain("A")]),
                    ],
                )],
            ),
            measure(
                1,
                vec![(
                    0,
                    vec![
                        // Tied over: not a new note.
                        beat(vec![note(Some("A"), Some("End"), false)]),
                        beat(vec![note(Some("B"), Some("Start"), false)]),
                    ],
                )],
            ),
        ]);
        let melody = track_melody(&song, false).expect("notes");
        // G, A, B: rests, an unpitched note and the tie's end left out.
        assert_eq!(melody.pitches, "hjl|");
        assert_eq!(melody.bar_marks.len(), 2);
        assert_eq!(melody.bar_marks[1].offset, 2);
        assert_eq!(melody.bar_marks[1].bar, 1);
    }

    #[test]
    fn each_voice_is_its_own_line_across_measures() {
        let song = track(vec![
            measure(
                0,
                vec![
                    (1, vec![beat(vec![plain("C")])]),
                    (0, vec![beat(vec![plain("E")])]),
                ],
            ),
            measure(
                1,
                vec![
                    (0, vec![beat(vec![plain("G")])]),
                    (1, vec![beat(vec![plain("D")])]),
                ],
            ),
        ]);
        let melody = track_melody(&song, false).expect("notes");
        assert_eq!(melody.pitches, "eh|ac|");
    }

    #[test]
    fn drums_and_empty_tracks_have_no_melody() {
        let song = track(vec![measure(0, vec![(0, vec![beat(vec![plain("C")])])])]);
        assert_eq!(track_melody(&song, true), None);
        let silent = track(vec![measure(0, vec![(0, vec![beat(vec![])])])]);
        assert_eq!(track_melody(&silent, false), None);
        assert_eq!(track_melody(&track(vec![]), false), None);
    }
}
