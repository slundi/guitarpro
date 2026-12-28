use super::common::read_file;
use crate::analysis::mood::{Busy, MOOD_SLICES, Mood, mood_color, score_mood};
use crate::convert::abc::{abc_tune, decode};
use crate::convert::optimized::legacy::legacy_song_to_loaded_score;
use crate::model::legacy::song::Song;
use crate::model::optimized::LoadedScore;

fn abc(text: &str) -> LoadedScore {
    let (text, _) = decode(text.as_bytes());
    match abc_tune(&text, 0) {
        Ok(tune) => tune.score,
        Err(err) => panic!("{err}"),
    }
}

fn mood(text: &str, slices: usize) -> Mood {
    score_mood(&abc(text).score, slices)
}

#[test]
fn busier_and_higher_bars_are_more_intense_and_lighter() {
    // A low whole note, then high eighths.
    let mood = mood("X:1\nL:1/8\nK:C\nC,,8|c'd'e'f' g'a'b'c''|]\n", 2);
    let [calm, busy] = mood.slices[..] else {
        panic!("{:?}", mood.slices);
    };
    assert!(busy.energy > calm.energy, "{calm:?} {busy:?}");
    assert!(busy.register > calm.register, "{calm:?} {busy:?}");
    assert_eq!((calm.bar, busy.bar), (0, 1));
    assert_eq!(mood.tracks, [[Busy::Low, Busy::Medium]]);
}

#[test]
fn a_rest_is_silent() {
    let mood = mood("X:1\nL:1/4\nK:C\nCDEF|z4|CDEF|]\n", 3);
    assert_eq!(mood.slices[1].energy, 0);
    assert_eq!(mood.slices[1].register, 0);
    assert_eq!(mood.tracks[0][1], Busy::Silent);
    // Nothing changes between the two played bars.
    assert_eq!(mood.slices[0].energy, mood.slices[2].energy);
}

#[test]
fn repeats_are_played_out() {
    let mood = mood("X:1\nL:1/4\nQ:1/4=120\nK:C\n|:CDEF:|GABc|]\n", 3);
    assert!((mood.seconds - 6.0).abs() < 1e-3, "{}", mood.seconds);
    let played: Vec<(u16, u8)> = mood.slices.iter().map(|at| (at.bar, at.pass)).collect();
    assert_eq!(played, [(0, 1), (0, 2), (1, 1)]);
}

#[test]
fn a_held_note_still_plays() {
    let mood = mood("X:1\nL:1\nK:C\nC-|C|]\n", 2);
    assert_eq!(mood.tracks, [[Busy::Low, Busy::Low]]);
}

#[test]
fn a_score_without_a_note_has_no_slices() {
    let mood = mood("X:1\nL:1/4\nK:C\nz4|]\n", MOOD_SLICES);
    assert!(mood.slices.is_empty());
    assert!(mood.to_bytes().is_empty());
    assert_eq!(mood.tracks.len(), 1);
}

#[test]
fn a_whole_band_file_has_every_slice_and_track() {
    let mut song = Song::default();
    if let Err(err) = song.read_gp5(&read_file("Demo v5.gp5".to_owned())) {
        panic!("{err:?}");
    }
    let loaded = legacy_song_to_loaded_score(&song);
    let mood = score_mood(&loaded.score, MOOD_SLICES);
    assert_eq!(mood.slices.len(), MOOD_SLICES);
    assert_eq!(mood.to_bytes().len(), 2 * MOOD_SLICES);
    assert_eq!(mood.tracks.len(), loaded.score.tracks.len());
    let energies: Vec<u8> = mood.slices.iter().map(|slice| slice.energy).collect();
    assert!(
        energies.iter().max() > energies.iter().min(),
        "{energies:?}"
    );
}

#[test]
fn colours_go_from_dark_to_light() {
    assert_eq!(mood_color(255, 1), [110, 70, 190]);
    assert_eq!(mood_color(255, 255), [255, 145, 40]);
    assert_eq!(mood_color(255, 0), [150, 150, 150]);
    assert_eq!(mood_color(0, 0), [45, 45, 45]);
}
