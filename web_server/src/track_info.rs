//! Per-track content indicators (roadmap 10.1), shared by
//! `GET /api/score/:id/info` and the library index: what a track holds
//! (lyrics, chords, tab, drums), how much of the song it plays, and its
//! tuning by name.

use guitarpro::model::optimized::{
    global::{InstrumentKind, Score},
    track::{MeasureData, Track},
};

/// Whether lyrics are read from files with extension `ext`: the MuseScore
/// import doesn't map them yet, so a `.mscz` session can't tell.
pub fn lyrics_detected(ext: &str) -> bool {
    !ext.eq_ignore_ascii_case("mscz")
}

/// Whether the track at `track_index` carries lyrics: a lyric line anchored
/// to it with text or a syllable.
pub fn track_has_lyrics(score: &Score, track_index: usize) -> bool {
    score
        .lyric_projections
        .iter()
        .filter(|projection| usize::from(projection.anchor_track.0) == track_index)
        .filter_map(|projection| {
            score
                .lyric_lines
                .get(usize::from(projection.lyric_line_id.0))
        })
        .any(|line| {
            line.raw_text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
                || line
                    .syllables
                    .iter()
                    .any(|syllable| !syllable.text.trim().is_empty())
        })
}

/// Whether any beat of `track` shows a chord: a chord symbol or a Guitar
/// Pro chord diagram.
pub fn track_has_chords(track: &Track) -> bool {
    track
        .measures
        .values()
        .flat_map(|measure| measure.voices.values())
        .flat_map(|voice| &voice.beats)
        .any(|beat| beat.chord.is_some() || beat.gp_chord.is_some())
}

/// Whether the track sounds in `measure`: a measure repeat (`%`), or a beat
/// with a note that isn't a rest (a note tied over from the bar before
/// counts). Rests and Guitar Pro's empty filler beats don't.
pub fn measure_is_filled(measure: &MeasureData) -> bool {
    measure.repeat.is_some()
        || measure
            .voices
            .values()
            .flat_map(|voice| &voice.beats)
            .filter(|beat| !beat.gp_empty)
            .any(|beat| beat.notes.iter().any(|note| !note.gp_is_rest))
}

/// How much of a song a track plays.
#[derive(Debug, Clone, PartialEq)]
pub struct Occupancy {
    pub filled_measures: u16,
    /// `filled_measures` over the song's measures; 0 for a song without any.
    pub fill_ratio: f32,
    /// The filled measures as inclusive 1-based ranges, in order.
    pub ranges: Vec<[u16; 2]>,
}

/// `track`'s [`Occupancy`] over the song's `measure_count` measures (a
/// measure the track has no data for is unfilled).
pub fn occupancy(track: &Track, measure_count: u16) -> Occupancy {
    let mut ranges: Vec<[u16; 2]> = Vec::new();
    let mut filled_measures: u16 = 0;
    for (index, measure) in &track.measures {
        if index.0 >= measure_count || !measure_is_filled(measure) {
            continue;
        }
        filled_measures += 1;
        let number = index.0 + 1;
        match ranges.last_mut() {
            Some(range) if range[1] + 1 == number => range[1] = number,
            _ => ranges.push([number, number]),
        }
    }
    let fill_ratio = if measure_count == 0 {
        0.0
    } else {
        f32::from(filled_measures) / f32::from(measure_count)
    };
    Occupancy {
        filled_measures,
        fill_ratio,
        ranges,
    }
}

/// A tuning (MIDI pitches) with its lowest string first: the GP3–5 and GP7
/// imports list the highest first, GP6's the lowest.
pub fn low_to_high(mut tuning: Vec<i16>) -> Vec<i16> {
    if tuning.first() > tuning.last() {
        tuning.reverse();
    }
    tuning
}

/// Named tunings (MIDI pitches, lowest string first).
const TUNINGS: &[(&str, &[i16])] = &[
    ("Standard", &[40, 45, 50, 55, 59, 64]),
    ("Drop D", &[38, 45, 50, 55, 59, 64]),
    ("Eb Standard", &[39, 44, 49, 54, 58, 63]),
    ("D Standard", &[38, 43, 48, 53, 57, 62]),
    ("Drop C", &[36, 43, 48, 53, 57, 62]),
    ("DADGAD", &[38, 45, 50, 55, 57, 62]),
    ("Open G", &[38, 43, 50, 55, 59, 62]),
    ("Open D", &[38, 45, 50, 54, 57, 62]),
    ("Open E", &[40, 47, 52, 56, 59, 64]),
    // 7-string guitar.
    ("Standard", &[35, 40, 45, 50, 55, 59, 64]),
    // 4- and 5-string bass.
    ("Standard", &[28, 33, 38, 43]),
    ("Standard", &[23, 28, 33, 38, 43]),
];

/// The name of a tuning given lowest string first, if it's a known one.
pub fn tuning_name(low_to_high: &[i16]) -> Option<&'static str> {
    TUNINGS
        .iter()
        .find(|(_, pitches)| *pitches == low_to_high)
        .map(|(name, _)| *name)
}

/// What a track's instrument says about it.
#[derive(Debug, Clone, PartialEq)]
pub struct InstrumentFacts {
    pub string_count: u8,
    /// MIDI pitches, lowest string first; empty when not stringed.
    pub tuning: Vec<i16>,
    pub tuning_name: Option<&'static str>,
    pub capo: u8,
    pub is_percussion: bool,
    /// Stringed (and so written as tablature too).
    pub has_tab: bool,
}

pub fn instrument_facts(score: &Score, track: &Track) -> InstrumentFacts {
    let kind = score
        .instruments
        .get(usize::from(track.instrument.0))
        .map(|instrument| &instrument.kind);
    match kind {
        Some(InstrumentKind::Stringed {
            tuning,
            string_count,
            capo,
        }) => {
            let tuning = low_to_high(tuning.iter().map(|pitch| pitch.midi() as i16).collect());
            InstrumentFacts {
                string_count: *string_count,
                tuning_name: tuning_name(&tuning),
                tuning,
                capo: *capo,
                is_percussion: false,
                has_tab: *string_count > 0,
            }
        }
        other => InstrumentFacts {
            string_count: 0,
            tuning: Vec::new(),
            tuning_name: None,
            capo: 0,
            is_percussion: matches!(other, Some(InstrumentKind::Percussion)),
            has_tab: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tunings_are_put_lowest_string_first() {
        assert_eq!(
            low_to_high(vec![64, 59, 55, 50, 45, 40]),
            vec![40, 45, 50, 55, 59, 64]
        );
        assert_eq!(low_to_high(vec![28, 33, 38, 43]), vec![28, 33, 38, 43]);
        assert_eq!(low_to_high(Vec::new()), Vec::<i16>::new());
        assert_eq!(low_to_high(vec![50]), vec![50]);
    }

    #[test]
    fn known_tunings_are_named() {
        for (name, pitches) in [
            ("Standard", vec![40, 45, 50, 55, 59, 64]),
            ("Drop D", vec![38, 45, 50, 55, 59, 64]),
            ("Eb Standard", vec![39, 44, 49, 54, 58, 63]),
            ("D Standard", vec![38, 43, 48, 53, 57, 62]),
            ("Drop C", vec![36, 43, 48, 53, 57, 62]),
            ("DADGAD", vec![38, 45, 50, 55, 57, 62]),
            ("Open G", vec![38, 43, 50, 55, 59, 62]),
            ("Open D", vec![38, 45, 50, 54, 57, 62]),
            ("Open E", vec![40, 47, 52, 56, 59, 64]),
            ("Standard", vec![35, 40, 45, 50, 55, 59, 64]),
            ("Standard", vec![28, 33, 38, 43]),
            ("Standard", vec![23, 28, 33, 38, 43]),
        ] {
            assert_eq!(tuning_name(&pitches), Some(name), "{pitches:?}");
        }
    }

    #[test]
    fn unknown_or_reversed_tunings_have_no_name() {
        assert_eq!(tuning_name(&[20, 26, 27, 34, 119]), None);
        assert_eq!(
            tuning_name(&[64, 59, 55, 50, 45, 40]),
            None,
            "must be low first"
        );
        assert_eq!(tuning_name(&[]), None);
    }

    #[test]
    fn mscz_lyrics_are_not_detected() {
        assert!(!lyrics_detected("mscz"));
        assert!(!lyrics_detected("MSCZ"));
        for ext in ["gp3", "gp4", "gp5", "gp", "gpx"] {
            assert!(lyrics_detected(ext), "{ext}");
        }
    }
}

#[cfg(test)]
mod measure_tests {
    use super::*;
    use guitarpro::model::optimized::global::{InstrumentId, MeasureIndex, TrackId};
    use serde_json::{Value, json};

    fn note(tie: Option<&str>, rest: bool) -> Value {
        json!({
            "pitch": null, "string": 1, "fret": 0, "tie": tie,
            "techniques": [], "ornaments": [], "articulations": [],
            "left_finger": null, "right_finger": null, "notehead": null,
            "stem": null, "accidental": null, "arpeggiate": null,
            "display_pitch": null, "gp_is_rest": rest
        })
    }

    fn beat(notes: Vec<Value>, gp_empty: bool) -> Value {
        json!({
            "tick_offset": 0,
            "duration": {"base": "Whole", "dots": 0, "tuplet": null},
            "notes": notes, "events": [], "dynamic": null, "slur": null,
            "lyrics": [], "beam_group": null, "tuplet": null, "beams": [],
            "grace_notes": [], "cue": false, "chord": null, "gp_empty": gp_empty
        })
    }

    fn measure(index: u16, beats: Vec<Value>, repeat: bool) -> MeasureData {
        serde_json::from_value(json!({
            "measure_index": index,
            "track_id": 0,
            "repeat": if repeat { json!({"kind": "Single"}) } else { Value::Null },
            "voices": {"0": {"voice_id": 0, "beats": beats}},
        }))
        .expect("a measure")
    }

    #[test]
    fn what_fills_a_measure() {
        assert!(measure_is_filled(&measure(
            0,
            vec![beat(vec![note(None, false)], false)],
            false
        )));
        assert!(
            measure_is_filled(&measure(
                0,
                vec![beat(vec![note(Some("End"), false)], false)],
                false
            )),
            "a note tied over from the bar before sounds"
        );
        assert!(
            measure_is_filled(&measure(0, vec![], true)),
            "a % repeat sounds"
        );
        assert!(
            !measure_is_filled(&measure(0, vec![beat(vec![], false)], false)),
            "a rest"
        );
        assert!(!measure_is_filled(&measure(
            0,
            vec![beat(vec![note(None, true)], false)],
            false
        )));
        assert!(
            !measure_is_filled(&measure(
                0,
                vec![beat(vec![note(None, false)], true)],
                false
            )),
            "a GP empty filler beat"
        );
        assert!(!measure_is_filled(&measure(0, vec![], false)), "no beats");
    }

    fn track(filled: &[u16], total: u16) -> Track {
        Track {
            id: TrackId(0),
            name: String::new(),
            instrument: InstrumentId(0),
            staves: Vec::new(),
            measures: (0..total)
                .map(|index| {
                    let beats = if filled.contains(&index) {
                        vec![beat(vec![note(None, false)], false)]
                    } else {
                        vec![beat(vec![], false)]
                    };
                    (MeasureIndex(index), measure(index, beats, false))
                })
                .collect(),
            gp_diagrams: Vec::new(),
        }
    }

    #[test]
    fn occupancy_merges_neighbouring_measures() {
        let result = occupancy(&track(&[0, 1, 2, 5, 7, 8], 10), 10);
        assert_eq!(result.filled_measures, 6);
        assert!((result.fill_ratio - 0.6).abs() < 1e-6);
        assert_eq!(result.ranges, vec![[1, 3], [6, 6], [8, 9]]);
    }

    #[test]
    fn occupancy_of_empty_and_measureless_tracks() {
        let silent = occupancy(&track(&[], 4), 4);
        assert_eq!((silent.filled_measures, silent.ranges.len()), (0, 0));
        assert_eq!(silent.fill_ratio, 0.0);
        assert_eq!(occupancy(&track(&[], 0), 0).fill_ratio, 0.0);
    }

    #[test]
    fn occupancy_ignores_measures_past_the_song() {
        let result = occupancy(&track(&[0, 3], 4), 2);
        assert_eq!(result.ranges, vec![[1, 1]]);
        assert!((result.fill_ratio - 0.5).abs() < 1e-6);
    }
}
