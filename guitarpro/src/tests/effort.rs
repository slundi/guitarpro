//! Fretting-hand effort (`analysis::effort`) on real files.

use super::common::{read_file, read_gp7, read_gpx};
use crate::analysis::effort::{TrackEffort, track_effort};
use crate::convert::optimized::legacy::legacy_song_to_loaded_score;
use crate::model::legacy::song::Song;
use crate::model::optimized::LoadedScore;

fn gp5(name: &str) -> LoadedScore {
    let mut song = Song::default();
    if let Err(err) = song.read_gp5(&read_file(name.to_owned())) {
        panic!("{name}: {err:?}");
    }
    legacy_song_to_loaded_score(&song)
}

fn effort_of(loaded: &LoadedScore, track: usize) -> TrackEffort {
    match track_effort(&loaded.score, &loaded.score.tracks[track]) {
        Some(effort) => effort,
        None => panic!("track {track} has no effort"),
    }
}

#[test]
fn a_track_without_tab_has_no_effort() {
    let loaded = gp5("all-percussion.gp5");
    assert!(track_effort(&loaded.score, &loaded.score.tracks[0]).is_none());
}

#[test]
fn the_same_piece_as_gp5_gp7_and_gpx_is_as_hard() {
    // GP3–5 count strings from the top, GP6–7 from the bottom with every
    // tick offset 0 and grace notes as beats of their own.
    for name in ["keysig", "dotted-tuplets", "grace", "brush"] {
        let five = effort_of(&gp5(&format!("{name}.gp5")), 0);
        for other in [
            legacy_song_to_loaded_score(&read_gp7(&format!("{name}.gp"))),
            legacy_song_to_loaded_score(&read_gpx(&format!("{name}.gpx"))),
        ] {
            let effort = effort_of(&other, 0);
            assert!((effort.score - five.score).abs() < 1e-4, "{name}");
            assert_eq!(effort.hardest_bar, five.hardest_bar, "{name}");
            assert_eq!(effort.bars.len(), five.bars.len(), "{name}");
        }
    }
}

#[test]
fn a_bass_line_is_easier_than_the_rhythm_guitar() {
    let demo = gp5("Demo v5.gp5");
    let names: Vec<&str> = demo
        .score
        .tracks
        .iter()
        .map(|track| track.name.as_str())
        .collect();
    let rhythm = names.iter().position(|name| *name == "Rhythm Guitar");
    let bass = names.iter().position(|name| *name == "Bass");
    let (Some(rhythm), Some(bass)) = (rhythm, bass) else {
        panic!("tracks: {names:?}");
    };
    let (rhythm, bass) = (effort_of(&demo, rhythm), effort_of(&demo, bass));
    assert!(
        bass.score < rhythm.score,
        "{} vs {}",
        bass.score,
        rhythm.score
    );
    assert!(rhythm.drivers.barre_share > 0.0);
    assert_eq!(bass.drivers.barre_share, 0.0);
}

#[test]
fn barre_chords_are_harder_than_a_melody() {
    let chords = effort_of(&gp5("Chords.gp5"), 0);
    let melody = effort_of(&gp5("keysig.gp5"), 0);
    assert!(chords.score > melody.score);
    assert!(chords.drivers.widest_span_frets > melody.drivers.widest_span_frets);
}

#[test]
fn bars_beats_and_the_score_agree() {
    let effort = effort_of(&gp5("Demo v5.gp5"), 0);
    assert!(!effort.bars.is_empty());
    assert!(effort.bars.windows(2).all(|pair| pair[0].bar < pair[1].bar));
    let beats: u16 = effort.bars.iter().map(|bar| bar.beats).sum();
    assert_eq!(usize::from(beats), effort.beats.len());
    assert!(effort.score > 0.0 && effort.score <= effort.hardest);
    let hardest = effort
        .bars
        .iter()
        .find(|bar| Some(bar.bar) == effort.hardest_bar)
        .map(|bar| bar.mean);
    assert_eq!(hardest, Some(effort.hardest));
    assert!(effort.bars.iter().all(|bar| bar.peak >= bar.mean));
    assert!(effort.drivers.peak_notes_per_second > 0.0);
}
