//! Notation fingerprints (`analysis::notation`) on real files: what a save
//! in another format, metadata, the mixer or the track order change, and
//! what they don't.

use super::common::read_file;
use crate::analysis::notation::{
    ScoreNotation, TrackDiff, notation_trace, score_notation, track_diff,
};
use crate::convert::optimized::legacy::legacy_song_to_loaded_score;
use crate::model::legacy::song::Song;

const GP3_FIXTURES: [&str; 8] = [
    "the-beatles-let_it_be.gp3",
    "tempo.gp3",
    "Effects.gp3",
    "Duration.gp3",
    "Harmonics.gp3",
    "volta.gp3",
    "capo-fret.gp3",
    "Chords.gp3",
];

fn read(name: &str) -> Song {
    let data = read_file(name.to_owned());
    let mut song = Song::default();
    let parsed = match name.rsplit('.').next() {
        Some("gp3") => song.read_gp3(&data),
        Some("gp4") => song.read_gp4(&data),
        Some("gp5") => song.read_gp5(&data),
        Some("gpx") => song.read_gpx(&data),
        _ => song.read_gp(&data),
    };
    if let Err(err) = parsed {
        panic!("{name}: {err:?}");
    }
    song
}

fn notation(song: &Song) -> ScoreNotation {
    score_notation(&legacy_song_to_loaded_score(song).score)
}

/// The first line where two traces differ, with its line number.
fn first_difference(left: &str, right: &str) -> Option<String> {
    let mut right_lines = right.lines();
    let left_lines: Vec<&str> = left.lines().collect();
    for (number, line) in left_lines.iter().enumerate() {
        match right_lines.next() {
            Some(other) if other == *line => {}
            other => {
                let before = left_lines[number.saturating_sub(6)..number].join(" | ");
                let after = left_lines[number + 1..(number + 4).min(left_lines.len())].join(" | ");
                return Some(format!(
                    "line {number}: {line:?} ≠ {other:?} after {before}, then {after}"
                ));
            }
        }
    }
    right_lines
        .next()
        .map(|extra| format!("right goes on: {extra:?}"))
}

/// Panics, saying where, unless `saved` has `original`'s notation.
fn assert_same_notation(what: &str, original: &Song, saved: &Song) {
    if notation(original) == notation(saved) {
        return;
    }
    let (timeline, tracks) = notation_trace(&legacy_song_to_loaded_score(original).score);
    let (saved_timeline, saved_tracks) = notation_trace(&legacy_song_to_loaded_score(saved).score);
    if let Some(difference) = first_difference(&timeline, &saved_timeline) {
        panic!("{what}: timeline {difference}");
    }
    assert_eq!(tracks.len(), saved_tracks.len(), "{what}: track count");
    for (index, (track, saved_track)) in tracks.iter().zip(&saved_tracks).enumerate() {
        if let Some(difference) = first_difference(track, saved_track) {
            panic!("{what}: track {index} {difference}");
        }
    }
    panic!("{what}: hashes differ, traces don't");
}

/// `song` written in a GP3–5 `version`, then read back.
fn resaved(song: &Song, version: (u8, u8, u8)) -> Song {
    let bytes = match song.write(version, None) {
        Ok(bytes) => bytes,
        Err(err) => panic!("writing {version:?}: {err:?}"),
    };
    let mut back = Song::default();
    let parsed = match version.0 {
        3 => back.read_gp3(&bytes),
        4 => back.read_gp4(&bytes),
        _ => back.read_gp5(&bytes),
    };
    if let Err(err) = parsed {
        panic!("reading back {version:?}: {err:?}");
    }
    back
}

#[test]
fn a_gp3_saved_as_gp4_or_gp5_keeps_its_notation() {
    for name in GP3_FIXTURES {
        let song = read(name);
        let original = notation(&song);
        assert!(original.tracks.iter().any(|track| track.written), "{name}");
        for version in [(4, 0, 0), (5, 1, 0)] {
            assert_same_notation(
                &format!("{name} as {version:?}"),
                &song,
                &resaved(&song, version),
            );
        }
    }
}

/// `song` written as GPX, then read back.
fn as_gpx(name: &str, song: &Song) -> Song {
    let bytes = match song.write_gpx() {
        Ok(bytes) => bytes,
        Err(err) => panic!("{name}: {err:?}"),
    };
    let mut back = Song::default();
    if let Err(err) = back.read_gpx(&bytes) {
        panic!("{name} back: {err:?}");
    }
    back
}

#[test]
fn a_gp3_saved_as_gpx_keeps_its_notation() {
    // A rest note, and a mix table's tempo change.
    for name in ["the-beatles-let_it_be.gp3", "tempo.gp3"] {
        let song = read(name);
        assert_same_notation(&format!("{name} as GPX"), &song, &as_gpx(name, &song));
    }
}

#[test]
fn a_gp5_saved_as_gpx_keeps_its_timeline() {
    // Its tempo changes (a GP5 mix table's, then a bar's after the GPX
    // read), markers and repeats. Not its tracks: the GPX writer has no
    // tremolo picking yet.
    let song = read("Demo v5.gp5");
    let back = as_gpx("Demo v5.gp5", &song);
    assert_eq!(notation(&back).timeline, notation(&song).timeline);
}

#[test]
fn the_same_file_gives_the_same_hashes() {
    let song = read("Demo v5.gp5");
    assert_eq!(notation(&song), notation(&read("Demo v5.gp5")));
}

#[test]
fn track_order_changes_only_the_order_of_the_track_hashes() {
    let song = read("Demo v5.gp5");
    let original = notation(&song);
    assert!(original.tracks.len() >= 3);
    let mut swapped = song.clone();
    swapped.tracks.swap(0, 2);
    // The song's lyrics name their track by number (1-based), as Guitar
    // Pro keeps up when tracks move.
    swapped.lyrics.track_choice = match swapped.lyrics.track_choice {
        1 => 3,
        3 => 1,
        other => other,
    };
    let reordered = notation(&swapped);
    assert_eq!(reordered.score_hash(), original.score_hash());
    assert_eq!(reordered.tracks[0], original.tracks[2]);
    assert_eq!(reordered.tracks[2], original.tracks[0]);
    assert_eq!(reordered.timeline, original.timeline);
}

#[test]
fn metadata_names_mixer_and_beat_text_are_not_notation() {
    let song = read("Demo v5.gp5");
    let original = notation(&song);
    let mut edited = song.clone();
    edited.name = "Another title".to_owned();
    edited.artist = "Somebody else".to_owned();
    edited.writer = "tabbed by www.example.com".to_owned();
    edited.comments = "Visit our site".to_owned();
    edited.notice = vec!["Bass-tab by somebody".to_owned()];
    for track in &mut edited.tracks {
        track.name = format!("{} (renamed)", track.name);
        track.color = 0x00ff00;
        track.solo = !track.solo;
    }
    for channel in &mut edited.channels {
        channel.volume = channel.volume.saturating_sub(20);
        channel.balance = 10;
        channel.reverb = 50;
        channel.instrument = (channel.instrument + 1) % 128;
    }
    edited.tracks[0].measures[0].voices[0].beats[0].text = "www.tabs.example".to_owned();
    assert_eq!(notation(&edited), original);
}

/// The first beat of track `track` holding a note: (measure, beat).
fn first_played_beat(song: &Song, track: usize) -> (usize, usize) {
    for (measure_index, measure) in song.tracks[track].measures.iter().enumerate() {
        if let Some(beat_index) = measure.voices[0]
            .beats
            .iter()
            .position(|beat| !beat.notes.is_empty())
        {
            return (measure_index, beat_index);
        }
    }
    panic!("track {track} has no note");
}

#[test]
fn a_rhythm_or_fret_change_changes_only_that_track() {
    let song = read("Demo v5.gp5");
    let original = notation(&song);
    let (measure, beat) = first_played_beat(&song, 0);

    let mut rhythm = song.clone();
    let duration = &mut rhythm.tracks[0].measures[measure].voices[0].beats[beat].duration;
    duration.dotted = !duration.dotted;
    let changed = notation(&rhythm);
    assert_ne!(changed.tracks[0].hash, original.tracks[0].hash);
    assert_eq!(changed.tracks[1..], original.tracks[1..]);
    assert_ne!(changed.score_hash(), original.score_hash());

    let mut fret = song.clone();
    let note = &mut fret.tracks[0].measures[measure].voices[0].beats[beat].notes[0];
    note.value += 1;
    let changed = notation(&fret);
    assert_ne!(changed.tracks[0].hash, original.tracks[0].hash);
    assert_eq!(changed.tracks[1..], original.tracks[1..]);
}

#[test]
fn a_track_diff_tells_the_bars_the_setup_and_the_lyrics() {
    let song = read("Demo v5.gp5");
    let before = legacy_song_to_loaded_score(&song).score;
    let diff = |edited: &Song, track: usize| {
        let after = legacy_song_to_loaded_score(edited).score;
        track_diff(&before, &before.tracks[track], &after, &after.tracks[track])
    };
    assert!(diff(&song, 0).is_empty());

    let (measure, beat) = first_played_beat(&song, 0);
    let mut fret = song.clone();
    fret.tracks[0].measures[measure].voices[0].beats[beat].notes[0].value += 1;
    fret.tracks[0].measures[measure + 2].voices[0].beats[0].notes[0].value += 1;
    let bars = u32::try_from(measure).unwrap_or_default();
    assert_eq!(
        diff(&fret, 0),
        TrackDiff {
            bars: vec![bars, bars + 2],
            ..TrackDiff::default()
        }
    );
    // Its hash changes with it; another track's doesn't.
    assert_ne!(notation(&fret).tracks[0], notation(&song).tracks[0]);
    assert!(diff(&fret, 1).is_empty());

    let mut tuning = song.clone();
    tuning.tracks[0].strings[0].1 -= 2;
    let changed = diff(&tuning, 0);
    assert!(changed.setup && !changed.lyrics, "{changed:?}");

    // GP5 lyrics are sung on their track (the melody, track 3).
    let mut lyrics = song.clone();
    lyrics.lyrics.lines[0].2.push_str(" more");
    let changed = diff(&lyrics, 2);
    assert!(changed.lyrics && !changed.setup, "{changed:?}");
    assert!(diff(&lyrics, 0).is_empty());
}

#[test]
fn tempo_and_markers_are_in_the_timeline() {
    let song = read("Demo v5.gp5");
    let original = notation(&song);

    let mut tempo = song.clone();
    tempo.tempo += 10;
    let changed = notation(&tempo);
    assert_ne!(changed.timeline, original.timeline);
    assert_eq!(changed.tracks, original.tracks);

    let mut marker = song.clone();
    let header = &mut marker.measure_headers[0];
    let mut named = header.marker.clone().unwrap_or_default();
    named.title = format!("{} and more", named.title);
    header.marker = Some(named);
    assert_ne!(notation(&marker).timeline, original.timeline);
}

#[test]
fn lyrics_are_notation() {
    let song = read("Demo v5.gp5");
    let original = notation(&song);
    let mut sung = song.clone();
    let line = sung
        .lyrics
        .lines
        .iter_mut()
        .find(|(_, _, text)| !text.trim().is_empty())
        .expect("Demo v5 has lyrics");
    line.2 = format!("Different {}", line.2);
    let changed = notation(&sung);
    assert_ne!(changed.score_hash(), original.score_hash());
    assert_eq!(changed.timeline, original.timeline);
}

#[test]
fn an_empty_track_does_not_count_in_the_score_hash() {
    let song = read("Demo v5.gp5");
    let original = notation(&song);
    let mut padded = original.clone();
    padded
        .tracks
        .push(crate::analysis::notation::TrackNotation {
            hash: 42,
            written: false,
        });
    assert_eq!(padded.score_hash(), original.score_hash());
    assert_eq!(padded.written_tracks(), original.written_tracks());
}

/// The mix table changes of track 1, as (bar, tempo).
fn mix_tempos(song: &Song) -> Vec<(usize, Option<u8>)> {
    song.tracks[0]
        .measures
        .iter()
        .enumerate()
        .flat_map(|(bar, measure)| {
            measure.voices[0].beats.iter().filter_map(move |beat| {
                let change = beat.effect.mix_table_change.as_ref()?;
                Some((bar, change.tempo.as_ref().map(|item| item.value)))
            })
        })
        .collect()
}

#[test]
fn a_gp3_mix_table_change_survives_a_gp3_or_gp4_save() {
    let song = read("tempo.gp3");
    assert_eq!(mix_tempos(&song), [(2, Some(80))]);
    for version in [(3, 0, 0), (4, 0, 0), (5, 1, 0)] {
        assert_eq!(
            mix_tempos(&resaved(&song, version)),
            [(2, Some(80))],
            "{version:?}"
        );
    }
}

#[test]
fn hairpins_and_octave_lines_are_not_notation() {
    // GP3–5 keep no hairpin: a GP7 file and its GP5 save stay the same
    // score.
    for name in ["crescendo-diminuendo.gp", "ottava1.gp"] {
        let song = read(name);
        assert_same_notation(name, &song, &resaved(&song, (5, 1, 0)));
    }
}
