//! The GP3–5 readers must stop exactly where the file ends: a field read
//! with the wrong size shifts everything after it, mostly without an error.

use super::common::read_file;
use crate::model::legacy::beat::Beat;
use crate::model::legacy::song::Song;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn gp3_to_gp5_files_are_read_to_their_end() -> TestResult {
    let mut wrong = Vec::new();
    for folder in ["test", "test/edge_cases"] {
        for entry in std::fs::read_dir(format!("../{folder}"))? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            let path = format!("{folder}/{name}");
            let extension = name.rsplit('.').next().unwrap_or_default().to_string();
            if !matches!(extension.as_str(), "gp3" | "gp4" | "gp5") {
                continue;
            }
            let data = read_file(path.clone());
            // Guitar Pro 2 is another format, read as GP3 for its header only.
            if data.get(21) == Some(&b'2') {
                continue;
            }
            let mut song = Song::default();
            // By the version in the file: one is named wrong on purpose.
            let end = match data.get(21) {
                Some(b'3') => song.read_gp3_to_end(&data),
                Some(b'4') => song.read_gp4_to_end(&data),
                _ => song.read_gp5_to_end(&data),
            };
            match end {
                // Guitar Pro 3 and 4 often leave four more bytes, of no use.
                Ok(end) if end == data.len() || end + 4 == data.len() => {}
                end => wrong.push(format!("{path}: {end:?} of {}", data.len())),
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    Ok(())
}

/// `Song` read, written and read again.
fn read_twice(name: &str) -> Result<[Song; 2], Box<dyn std::error::Error>> {
    let mut song = Song::default();
    song.read_gp3(&read_file(format!("test/{name}")))?;
    let mut again = Song::default();
    again.read_gp3(&song.write(song.version.number, None)?)?;
    Ok([song, again])
}

fn beats(song: &Song) -> impl Iterator<Item = &Beat> {
    let measures = song.tracks.iter().flat_map(|track| &track.measures);
    let voices = measures.flat_map(|measure| &measure.voices);
    voices.flat_map(|voice| &voice.beats)
}

/// A beat's chord name, and its notes' strings and frets.
type ReadBeat = (Option<String>, Vec<(i8, i16)>);

#[test]
fn gp3_chords_and_the_notes_after_them_are_kept() -> TestResult {
    for name in ["Chords.gp3", "the-beatles-let_it_be.gp3"] {
        let read = |song: &Song| -> Vec<ReadBeat> {
            beats(song)
                .map(|beat| {
                    let chord = beat.effect.chord.as_ref().map(|chord| chord.name.clone());
                    let notes = beat.notes.iter().map(|note| (note.string, note.value));
                    (chord, notes.collect())
                })
                .collect()
        };
        let [song, again] = read_twice(name)?;
        let found = read(&song);
        assert_eq!(found, read(&again), "{name}");
        assert!(found.iter().any(|(chord, _)| chord.is_some()), "{name}");
        for (string, fret) in found.iter().flat_map(|(_, notes)| notes) {
            assert!((1..=6).contains(string), "{name}: string {string}");
            assert!((0..=24).contains(fret), "{name}: fret {fret}");
        }
    }
    Ok(())
}

#[test]
fn chords_without_a_diagram_have_a_name_only() -> TestResult {
    let [song, _] = read_twice("the-beatles-let_it_be.gp3")?;
    let names: Vec<&str> = beats(&song)
        .filter_map(|beat| beat.effect.chord.as_ref())
        .filter(|chord| chord.strings.is_empty())
        .map(|chord| chord.name.as_str())
        .collect();
    assert_eq!(names.get(..3), Some(["E", "B7", "C#m7"].as_slice()));
    Ok(())
}

/// Its tempo change shifted every bar after it.
#[test]
fn a_gp500_tempo_change_does_not_shift_the_bars_after_it() -> TestResult {
    let mut song = Song::default();
    song.read_gp5(&read_file("test/Demo v5.gp5".into()))?;
    let last_bars = song
        .tracks
        .iter()
        .flat_map(|track| track.measures.iter().skip(37));
    let voices = last_bars.flat_map(|measure| &measure.voices);
    let notes: Vec<_> = voices
        .flat_map(|voice| &voice.beats)
        .flat_map(|beat| &beat.notes)
        .collect();
    assert!(notes.len() > 50, "{} notes", notes.len());
    assert!(notes.iter().all(|note| (1..=7).contains(&note.string)));
    Ok(())
}
