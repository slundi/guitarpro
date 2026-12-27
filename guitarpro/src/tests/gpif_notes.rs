//! GP6 notes without a string and a fret: keyboards and drums.

use super::common::read_file;
use crate::io::gpif_notes::{drum_properties, place_pitches};
use crate::model::legacy::beat::{Beat, Voice};
use crate::model::legacy::enums::NoteType;
use crate::model::legacy::measure::Measure;
use crate::model::legacy::note::Note;
use crate::model::legacy::song::Song;
use crate::model::legacy::track::Track;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn read_gpx(name: &str) -> Result<Song, Box<dyn std::error::Error>> {
    let mut song = Song::default();
    song.read_gpx(&read_file(format!("test/{name}.gpx")))?;
    Ok(song)
}

fn notes(track: &Track) -> Vec<&Note> {
    let measures = track.measures.iter();
    let voices = measures.flat_map(|measure| &measure.voices);
    let beats = voices.flat_map(|voice| &voice.beats);
    beats.flat_map(|beat| &beat.notes).collect()
}

/// MIDI pitch of each note, by its string and fret.
fn pitches(track: &Track) -> Vec<i32> {
    let open = |string: i8| {
        let found = track.strings.iter().find(|&&(number, _)| number == string);
        found.map_or(-1000, |&(_, pitch)| i32::from(pitch))
    };
    let on_strings = notes(track).into_iter();
    on_strings
        .map(|note| open(note.string) + i32::from(note.value))
        .collect()
}

/// A track of one bar whose beats hold these pitches, not on strings yet.
fn unplaced(chords: &[&[i16]]) -> Track {
    let beat = |chord: &&[i16]| Beat {
        notes: chord
            .iter()
            .map(|&value| Note {
                value,
                string: -1,
                ..Note::default()
            })
            .collect(),
        ..Beat::default()
    };
    let voice = Voice {
        beats: chords.iter().map(beat).collect(),
        ..Voice::default()
    };
    Track {
        measures: vec![Measure {
            voices: vec![voice],
            ..Measure::default()
        }],
        ..Track::default()
    }
}

#[test]
fn keyboard_notes_keep_their_pitch() -> TestResult {
    let keyboard = read_gpx("chordnames_keyboard")?;
    assert_eq!(pitches(&keyboard.tracks[0]), [67, 69, 71, 72]);
    let clefs = read_gpx("clefs")?;
    let mut found = pitches(&clefs.tracks[0]);
    found.sort_unstable();
    assert_eq!(found, [47, 53, 55, 57, 67, 79, 91]);
    Ok(())
}

#[test]
fn drum_notes_are_their_general_midi_note() -> TestResult {
    let song = read_gpx("all-percussion")?;
    let mut found: Vec<i16> = song
        .tracks
        .iter()
        .flat_map(notes)
        .map(|note| note.value)
        .collect();
    assert!(found.len() >= 55, "{} notes", found.len());
    found.sort_unstable();
    found.dedup();
    // From the kit's elements, and from the notes' own MIDI number.
    for midi in [28, 35, 37, 38, 42, 46, 49, 53, 57, 39, 54, 87] {
        assert!(found.contains(&midi), "no {midi} in {found:?}");
    }
    Ok(())
}

#[test]
fn keyboards_and_drums_write_back_the_same() -> TestResult {
    for name in ["chordnames_keyboard", "clefs", "all-percussion"] {
        let song = read_gpx(name)?;
        let mut from_gpx = Song::default();
        from_gpx.read_gpx(&song.write_gpx()?)?;
        let mut from_gp = Song::default();
        from_gp.read_gp(&song.write_gp()?)?;
        for back in [from_gpx, from_gp] {
            for (track, again) in song.tracks.iter().zip(&back.tracks) {
                assert_eq!(pitches(track), pitches(again), "{name}: {}", track.name);
            }
        }
    }
    Ok(())
}

#[test]
fn strings_are_added_only_for_notes_that_need_them() {
    let mut guitar_range = unplaced(&[&[40, 47, 52, 91]]);
    place_pitches(&mut guitar_range, false);
    assert_eq!(guitar_range.strings.len(), 6);
    assert_eq!(pitches(&guitar_range), [40, 47, 52, 91]);

    // The whole keyboard, and a chord of close low notes.
    let mut piano = unplaced(&[&[21], &[108], &[36, 38, 40, 41]]);
    place_pitches(&mut piano, false);
    assert_eq!(pitches(&piano), [21, 108, 36, 38, 40, 41]);
    assert!(piano.strings.len() > 6);
}

#[test]
fn a_tied_note_stays_on_its_string() {
    let mut track = unplaced(&[&[64], &[60, 64]]);
    track.measures[0].voices[0].beats[1].notes[1].kind = NoteType::Tie;
    place_pitches(&mut track, false);
    let placed = notes(&track);
    assert_eq!(placed[0].string, placed[2].string);
    assert_ne!(placed[1].string, placed[2].string);
}

#[test]
fn a_tuned_track_keeps_its_strings_and_leaves_out_the_rest() {
    let mut track = unplaced(&[&[64], &[20]]);
    track.strings = vec![(1, 60)];
    place_pitches(&mut track, true);
    assert_eq!(track.strings, [(1, 60)]);
    assert_eq!(pitches(&track), [64]);
}

#[test]
fn drum_sounds_out_of_the_kit_are_written_with_their_midi_note() {
    assert!(drum_properties(46).contains("<Element>10</Element>"));
    assert!(drum_properties(46).contains("<Variation>2</Variation>"));
    assert!(!drum_properties(46).contains("Midi"));
    assert!(drum_properties(70).contains("<Number>70</Number>"));
}
