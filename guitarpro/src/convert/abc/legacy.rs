//! An ABC score as a Guitar Pro [`Song`], for the viewer and the GP writers.
//!
//! The general conversion keeps the pitches and rhythms; what it only takes
//! from Guitar Pro's own fields (chords, grace notes, trills, ornaments) is
//! added here. ABC has no tab, so strings and frets only serve to hold the
//! pitches.

use crate::{
    convert::legacy::loaded_score_to_legacy_song,
    edit::chords::{ChordSpec, build_chord},
    model::{
        legacy::{
            beat::Beat as LegacyBeat,
            chord::Chord,
            effects::{GraceEffect, TrillEffect},
            key_signature::Duration as LegacyDuration,
            song::Song,
            track::Track as LegacyTrack,
        },
        optimized::{
            LoadedScore,
            beat::{Beat, GraceNote},
            global::{InstrumentId, MeasureIndex},
            metadata::ChordSymbol,
            note::Ornament,
            timeline::DEFAULT_QUARTER,
        },
    },
};

/// A guitar's open strings, the first (highest) one first.
const GUITAR: [i32; 6] = [64, 59, 55, 50, 45, 40];
/// The frets of the strings the notes are written on.
const FRETS: i32 = 24;

/// The score as a song. `score` is only changed while converting.
pub fn to_legacy_song(score: &mut LoadedScore) -> Song {
    let tuned = tune_to_range(score);
    let mut song = loaded_score_to_legacy_song(score);
    add_what_gp_fields_hold(score, &mut song);
    for id in tuned {
        if let Some(instrument) = score.score.instruments.get_mut(usize::from(id.0)) {
            instrument.gp_strings.clear();
        }
    }

    let metadata = &score.score.metadata;
    song.tempo_name.clear();
    song.subtitle = metadata
        .credits
        .first()
        .map(|credit| credit.text.clone())
        .unwrap_or_default();
    if let Some(identification) = &metadata.identification {
        song.transcriber = identification
            .creators
            .iter()
            .find(|creator| creator.role == "transcriber")
            .map(|creator| creator.name.clone())
            .unwrap_or_default();
    }
    song.anacrusis = starts_with_a_pickup(score);
    song
}

fn starts_with_a_pickup(score: &LoadedScore) -> bool {
    let timeline = &score.score.timeline;
    timeline.len() > 1
        && timeline.first().is_some_and(|measure| {
            measure
                .time_signature
                .and_then(|time| time.measure_ticks(u64::from(DEFAULT_QUARTER)))
                .is_some_and(|full| u64::from(measure.duration_ticks) < full)
        })
}

/// Moves the strings of the tracks whose notes a guitar can't hold by whole
/// octaves; returns their instruments.
fn tune_to_range(score: &mut LoadedScore) -> Vec<InstrumentId> {
    let mut tuned = Vec::new();
    for track in &score.score.tracks {
        let pitches = track
            .measures
            .values()
            .flat_map(|measure| measure.voices.values())
            .flat_map(|voice| &voice.beats)
            .flat_map(|beat| {
                let graces = beat.grace_notes.iter().map(|grace| &grace.note);
                beat.notes.iter().chain(graces)
            })
            .filter_map(|note| note.pitch.map(|pitch| pitch.midi()));
        let (low, high) = pitches.fold((i32::MAX, i32::MIN), |(low, high), midi| {
            (low.min(midi), high.max(midi))
        });
        if low > high {
            continue;
        }
        let (bottom, top) = (GUITAR[5], GUITAR[0] + FRETS);
        let mut shift = 0;
        while low < bottom + shift && shift > -36 {
            shift -= 12;
        }
        while high > top + shift && low >= bottom + shift + 12 {
            shift += 12;
        }
        if shift == 0 {
            continue;
        }
        if let Some(instrument) = score
            .score
            .instruments
            .get_mut(usize::from(track.instrument.0))
        {
            instrument.gp_strings = GUITAR
                .iter()
                .filter_map(|open| i8::try_from(open + shift).ok())
                .collect();
            tuned.push(track.instrument);
        }
    }
    tuned
}

fn add_what_gp_fields_hold(score: &LoadedScore, song: &mut Song) {
    for (track, legacy_track) in score.score.tracks.iter().zip(&mut song.tracks) {
        // Chords are built against the track's strings.
        let strings = LegacyTrack {
            strings: legacy_track.strings.clone(),
            ..LegacyTrack::default()
        };
        for (position, measure) in legacy_track.measures.iter_mut().enumerate() {
            let Ok(position) = u16::try_from(position) else {
                break;
            };
            // An ABC track holds one voice, whose beats map one to one.
            let Some(beats) = track
                .measures
                .get(&MeasureIndex(position))
                .and_then(|data| data.voices.get(&0))
            else {
                continue;
            };
            let Some(voice) = measure.voices.first_mut() else {
                continue;
            };
            for (beat, legacy_beat) in beats.beats.iter().zip(&mut voice.beats) {
                add_to_beat(beat, legacy_beat, &strings);
            }
        }
    }
}

fn add_to_beat(beat: &Beat, legacy: &mut LegacyBeat, track: &LegacyTrack) {
    if let Some(symbol) = &beat.chord {
        legacy.effect.chord = chord(symbol, track);
    }
    if legacy.text.is_empty() {
        let texts: Vec<&str> = beat
            .staff_texts
            .iter()
            .map(|text| text.text.as_str())
            .collect();
        legacy.text = texts.join(" ");
    }
    for note in &beat.notes {
        let Some(midi) = note.pitch.map(|pitch| pitch.midi()) else {
            continue;
        };
        let strings = &track.strings;
        let Some(legacy_note) = legacy
            .notes
            .iter_mut()
            .find(|found| sounding(strings, found.string, i32::from(found.value)) == Some(midi))
        else {
            continue;
        };
        for ornament in &note.ornaments {
            let name = match ornament {
                Ornament::Turn => "Turn",
                Ornament::InvertedTurn => "InvertedTurn",
                Ornament::Mordent => "LowerMordent",
                Ornament::InvertedMordent { .. } => "UpperMordent",
                Ornament::Trill => {
                    legacy_note.effect.trill =
                        i8::try_from(legacy_note.value + 2)
                            .ok()
                            .map(|fret| TrillEffect {
                                fret,
                                duration: LegacyDuration {
                                    value: 16,
                                    ..LegacyDuration::default()
                                },
                            });
                    continue;
                }
                _ => continue,
            };
            legacy_note.effect.ornament = Some(name.to_string());
        }
    }
    // GP holds one grace note per note: the one just before the beat.
    if let Some(grace) = beat.grace_notes.iter().rfind(|grace| !grace.after) {
        add_grace(grace, legacy, &track.strings);
    }
}

fn sounding(strings: &[(i8, i8)], string: i8, fret: i32) -> Option<i32> {
    let (_, open) = strings.iter().find(|&&(number, _)| number == string)?;
    Some(i32::from(*open) + fret)
}

/// Puts `grace` on the beat's highest note, moving that note to a lower
/// string when its own can't reach the grace note.
fn add_grace(grace: &GraceNote, legacy: &mut LegacyBeat, strings: &[(i8, i8)]) {
    let Some(grace_midi) = grace.note.pitch.map(|pitch| pitch.midi()) else {
        return;
    };
    let taken: Vec<i8> = legacy.notes.iter().map(|note| note.string).collect();
    let Some((note, midi)) = legacy
        .notes
        .iter_mut()
        .filter_map(|note| {
            let midi = sounding(strings, note.string, i32::from(note.value))?;
            Some((note, midi))
        })
        .max_by_key(|&(_, midi)| midi)
    else {
        return;
    };
    let fits = |open: i32| {
        (0..=FRETS).contains(&(grace_midi - open)) && (0..=FRETS).contains(&(midi - open))
    };
    let own = note.string;
    let string = strings
        .iter()
        .filter(|&&(number, _)| number == own || !taken.contains(&number))
        .filter(|&&(_, open)| fits(i32::from(open)))
        // Its own string, else the one needing the fewest frets.
        .max_by_key(|&&(number, open)| (number == own, open));
    let Some(&(number, open)) = string else {
        return;
    };
    let (Ok(value), Ok(fret)) = (
        i16::try_from(midi - i32::from(open)),
        i8::try_from(grace_midi - i32::from(open)),
    ) else {
        return;
    };
    note.string = number;
    note.value = value;
    note.effect.grace = Some(GraceEffect {
        fret,
        ..GraceEffect::default()
    });
}

/// The chord without a diagram: ABC only names it.
fn chord(symbol: &ChordSymbol, track: &LegacyTrack) -> Option<Chord> {
    let name = symbol.name().replace('♭', "b").replace('♯', "#");
    if let Ok(spec) = ChordSpec::parse(&name) {
        return build_chord(&spec, track, None).ok();
    }
    // A kind the chord names don't have: its root, under its own name.
    let root_length = match name.as_bytes().get(1) {
        Some(b'b' | b'#') => 2,
        _ => 1,
    };
    let spec = ChordSpec::parse(name.get(..root_length)?).ok()?;
    let mut built = build_chord(&spec, track, None).ok()?;
    built.name = name;
    Some(built)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::abc::abc_to_loaded_score;

    fn converted(text: &str) -> (LoadedScore, Song) {
        let mut tunes = match abc_to_loaded_score(text) {
            Ok(tunes) => tunes,
            Err(error) => panic!("{error}"),
        };
        let mut score = tunes.remove(0).score;
        let song = to_legacy_song(&mut score);
        (score, song)
    }

    fn beats(song: &Song, bar: usize) -> &[LegacyBeat] {
        &song.tracks[0].measures[bar].voices[0].beats
    }

    fn midis(song: &Song, beat: &LegacyBeat) -> Vec<i32> {
        beat.notes
            .iter()
            .filter_map(|note| {
                sounding(&song.tracks[0].strings, note.string, i32::from(note.value))
            })
            .collect()
    }

    #[test]
    fn chords_grace_notes_and_ornaments_are_kept() {
        let (_, song) =
            converted("X:1\nL:1/4\nK:C\n\"Gm7\"G {cd}e !trill!c !turn!d |\"Csus4add9\"c4|]\n");
        let bar = beats(&song, 0);
        let chord = bar[0].effect.chord.as_ref().map(|c| c.name.as_str());
        assert_eq!(chord, Some("Gm7"));
        let grace = bar[1].notes[0].effect.grace.clone();
        let string = bar[1].notes[0].string;
        // The last grace note: the d above middle C.
        assert_eq!(
            grace.and_then(|grace| sounding(
                &song.tracks[0].strings,
                string,
                i32::from(grace.fret)
            )),
            Some(74)
        );
        assert_eq!(midis(&song, &bar[1]), [76]);
        assert!(bar[2].notes[0].effect.trill.is_some());
        assert_eq!(bar[3].notes[0].effect.ornament.as_deref(), Some("Turn"));
        let unknown = beats(&song, 1)[0].effect.chord.as_ref();
        assert!(unknown.is_some_and(|chord| chord.name.starts_with('C')));
    }

    #[test]
    fn notes_outside_a_guitar_keep_their_pitch() {
        let (score, song) = converted("X:1\nL:1/4\nK:C\nC,, G,, C E |]\n");
        let found: Vec<i32> = beats(&song, 0)
            .iter()
            .flat_map(|beat| midis(&song, beat))
            .collect();
        assert_eq!(found, [36, 43, 60, 64]);
        assert!(score.score.instruments[0].gp_strings.is_empty());

        let (_, high) = converted("X:1\nL:1/4\nK:C\nc''' e c e |]\n");
        assert_eq!(midis(&high, &beats(&high, 0)[0]), [108]);
    }

    #[test]
    fn a_pickup_is_marked() {
        let (_, pickup) = converted("X:1\nM:4/4\nL:1/4\nK:C\nG|c4|]\n");
        assert!(pickup.anacrusis);
        let (_, full) = converted("X:1\nM:4/4\nL:1/4\nK:C\nc4|c4|]\n");
        assert!(!full.anacrusis);
    }
}
