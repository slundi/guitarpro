//! A track's lyrics on another (`edit::lyrics`), and GP3–5 song-level lyrics
//! placed on their track's beats, on real files.
//!
//! `Demo v5.gp5`: lyrics "hi here is an e-xam-ple ple of+lyrics" from bar 1
//! on track 3 (Melody), which rests in bars 1–2 then plays five eighths, an
//! eighth rest and a quarter in bar 3. Track 1 (Rhythm Guitar) plays eighths
//! throughout; track 2 (Solo Guitar) rests in bars 1–3; track 5 is drums.

use super::common::{read_file, read_gp7};
use crate::convert::gp_lyrics::place_gp_line;
use crate::convert::legacy::loaded_score_to_legacy_song;
use crate::convert::optimized::legacy::legacy_song_to_loaded_score;
use crate::edit::lyrics::{
    LyricsError, clear_track_lyrics, line_text, project_tracks, remove_lyrics,
    song_lyrics_from_track, to_track_lyrics, track_lyric_bars,
};
use crate::model::legacy::song::Song;

const RHYTHM: usize = 0;
const SOLO: usize = 1;
const MELODY: usize = 2;
const DRUMS: usize = 4;

fn demo() -> Song {
    let mut song = Song::default();
    song.read_gp5(&read_file("test/Demo v5.gp5".to_string()))
        .expect("read Demo v5.gp5");
    song
}

/// `(bar index, beat index, syllable)` of every syllable on line `line` of
/// `track`'s voice 1.
fn syllables(song: &Song, track: usize, line: usize) -> Vec<(usize, usize, String)> {
    song.tracks[track]
        .measures
        .iter()
        .enumerate()
        .flat_map(|(bar, measure)| {
            measure.voices.first().into_iter().flat_map(move |voice| {
                voice.beats.iter().enumerate().filter_map(move |(beat, b)| {
                    let syllable = b.lyrics.get(line)?;
                    (!syllable.is_empty()).then(|| (bar, beat, syllable.clone()))
                })
            })
        })
        .collect()
}

fn texts(placed: &[(usize, usize, String)]) -> Vec<&str> {
    placed.iter().map(|(.., text)| text.as_str()).collect()
}

const DEMO_SYLLABLES: [&str; 9] = [
    "hi",
    "here",
    "is",
    "an",
    "e-",
    "xam-",
    "ple",
    "ple",
    "of lyrics",
];

#[test]
fn gp5_lyrics_are_placed_on_the_notes_from_their_start_bar() {
    let song = demo();
    let (_, start, text) = &song.lyrics.lines[0];
    let placed = place_gp_line(&song.tracks[MELODY], *start, text);
    assert_eq!(texts(&placed), DEMO_SYLLABLES);
    // Bars 1–2 rest; in bar 3 the eighth rest (beat 6) is skipped.
    let where_: Vec<(usize, usize)> = placed[..6]
        .iter()
        .map(|(bar, beat, _)| (*bar, *beat))
        .collect();
    assert_eq!(where_, [(2, 0), (2, 1), (2, 2), (2, 3), (2, 4), (2, 6)]);
}

#[test]
fn gp5_lyrics_are_anchored_in_the_optimized_model_but_not_written_back() {
    let song = demo();
    let loaded = legacy_song_to_loaded_score(&song);
    let line = &loaded.score.lyric_lines[0];
    assert_eq!(
        line.raw_text.as_deref(),
        Some(song.lyrics.lines[0].2.as_str())
    );
    let anchored = loaded.score.tracks[MELODY]
        .measures
        .values()
        .flat_map(|data| data.voices.values())
        .flat_map(|voice| &voice.beats)
        .filter(|beat| !beat.lyrics.is_empty())
        .count();
    assert_eq!(
        (line.syllables.len(), anchored),
        (DEMO_SYLLABLES.len(), DEMO_SYLLABLES.len())
    );
    assert!(line.syllables[4].hyphen && line.syllables[4].text == "e");

    // Back to a GP3–5 song: the text holds them, the beats don't.
    let back = loaded_score_to_legacy_song(&loaded);
    assert_eq!(back.lyrics, song.lyrics);
    assert!(syllables(&back, MELODY, 0).is_empty());
}

#[test]
fn song_level_lyrics_move_onto_their_track() {
    let mut song = demo();
    to_track_lyrics(&mut song);
    assert_eq!(
        song.tracks[MELODY].lyrics,
        vec![(0, 1, song.lyrics.lines[0].2.clone())]
    );
    assert_eq!(texts(&syllables(&song, MELODY, 0)), DEMO_SYLLABLES);
    // Beats keep 5 lines, as Guitar Pro does.
    let first = song.tracks[MELODY].measures[2].voices[0].beats[0]
        .lyrics
        .len();
    assert_eq!(first, 5);
    // Done once.
    let again = song.clone();
    to_track_lyrics(&mut song);
    assert_eq!(song.tracks[MELODY].lyrics, again.tracks[MELODY].lyrics);
}

#[test]
fn a_source_gives_its_own_syllables_from_the_song_text() {
    let song = demo();
    let bars = track_lyric_bars(&song, MELODY);
    assert_eq!(bars.len(), song.tracks[MELODY].measures.len());
    let bar = &bars[2];
    let starts: Vec<u32> = bar.iter().map(|beat| beat.start).collect();
    assert_eq!(starts, [0, 480, 960, 1440, 1920, 2400, 2880]);
    assert_eq!(bar[0].lyrics[0], "hi");
    assert!(bar[5].lyrics.is_empty());
    // Another track has none of them.
    assert!(
        track_lyric_bars(&song, RHYTHM)
            .iter()
            .flatten()
            .all(|beat| beat.lyrics.is_empty())
    );
}

#[test]
fn the_melody_lands_on_the_rhythm_guitar_by_place_in_the_bar() -> Result<(), LyricsError> {
    let mut song = demo();
    let stats = project_tracks(&mut song, &[(RHYTHM, MELODY)])?;
    assert_eq!(
        (stats[0].copied, stats[0].merged, stats[0].dropped),
        (9, 0, 0)
    );
    let placed = syllables(&song, RHYTHM, 0);
    assert_eq!(texts(&placed), DEMO_SYLLABLES);
    // Eighths at the same places, so the same beats; xam- on the 7th.
    assert_eq!(
        &placed[..6]
            .iter()
            .map(|(bar, beat, _)| (*bar, *beat))
            .collect::<Vec<_>>(),
        &[(2, 0), (2, 1), (2, 2), (2, 3), (2, 4), (2, 6)]
    );
    // The source keeps its own; the target's text follows its syllables.
    assert_eq!(texts(&syllables(&song, MELODY, 0)), DEMO_SYLLABLES);
    // Beats of the guitar without a syllable leave gaps (two spaces).
    let (number, start, text) = &song.tracks[RHYTHM].lyrics[0];
    assert_eq!((*number, *start), (0, 3));
    assert_eq!(text, "hi here is an e-  xam-  ple        ple    of+lyrics");
    Ok(())
}

#[test]
fn a_projected_gpx_reads_back_with_lyrics_on_both_tracks() -> Result<(), Box<dyn std::error::Error>>
{
    let mut song = demo();
    project_tracks(&mut song, &[(RHYTHM, MELODY)])?;
    let mut back = Song::default();
    back.read_gpx(&song.write_gpx()?)?;
    assert_eq!(texts(&syllables(&back, RHYTHM, 0)), DEMO_SYLLABLES);
    assert_eq!(texts(&syllables(&back, MELODY, 0)), DEMO_SYLLABLES);
    Ok(())
}

#[test]
fn on_rests_syllables_join_and_move_to_the_next_note_in_gp5()
-> Result<(), Box<dyn std::error::Error>> {
    let mut song = demo();
    let stats = project_tracks(&mut song, &[(SOLO, MELODY)])?;
    // The solo guitar rests through bar 3 (one whole rest): six syllables meet.
    assert_eq!(stats[0].merged, 5);
    let placed = syllables(&song, SOLO, 0);
    assert_eq!(placed[0], (2, 0, "hi here is an e-xam-".to_string()));

    // As the one song-level text of a GP5: they go to the next note (bar 4's
    // whole note, after its own "ple"), the one on bar 5's rest to bar 9's.
    let moved = song_lyrics_from_track(&mut song, SOLO)?;
    assert_eq!(moved, 2);
    assert_eq!(song.lyrics.track_choice, 2);
    let mut back = Song::default();
    back.read_gp5(&song.write((5, 1, 0), None)?)?;
    let (_, start, text) = &back.lyrics.lines[0];
    assert_eq!(*start, 3);
    let placed = place_gp_line(&back.tracks[SOLO], *start, text);
    assert_eq!(placed[0], (3, 0, "hi here is an example".to_string()));
    assert_eq!(placed[1], (4, 0, "ple".to_string()));
    assert_eq!(placed[2].2, "of lyrics");
    assert!(placed[2].0 > 4, "after the rest: {placed:?}");
    Ok(())
}

#[test]
fn a_gp5_text_of_a_track_that_plays_every_beat_places_back_the_same() -> Result<(), LyricsError> {
    let mut song = demo();
    project_tracks(&mut song, &[(RHYTHM, MELODY)])?;
    let before = syllables(&song, RHYTHM, 0);
    assert_eq!(song_lyrics_from_track(&mut song, RHYTHM)?, 0);
    let (_, start, text) = &song.lyrics.lines[0];
    assert_eq!(place_gp_line(&song.tracks[RHYTHM], *start, text), before);
    Ok(())
}

#[test]
fn every_line_goes_to_the_same_line() -> Result<(), LyricsError> {
    let mut song = read_gp7("test/test.gp");
    let mut copy = song.tracks[0].clone();
    copy.lyrics.clear();
    song.tracks.push(copy);
    clear_track_lyrics(&mut song, 1);
    project_tracks(&mut song, &[(1, 0)])?;
    for line in 0..5 {
        assert_eq!(
            syllables(&song, 1, line),
            syllables(&song, 0, line),
            "line {line}"
        );
    }
    let numbers: Vec<u8> = song.tracks[1]
        .lyrics
        .iter()
        .map(|(number, ..)| *number)
        .collect();
    assert_eq!(numbers, [0, 1, 2, 3, 4]);
    assert_eq!(
        line_text(&song.tracks[1], 1).map(|text| text.start),
        Some(2)
    );
    Ok(())
}

#[test]
fn bad_pairs_are_refused() {
    let mut song = demo();
    assert_eq!(
        project_tracks(&mut song, &[(MELODY, MELODY)]),
        Err(LyricsError::SameTrack(MELODY))
    );
    assert_eq!(
        project_tracks(&mut song, &[(DRUMS, MELODY)]),
        Err(LyricsError::Percussion(DRUMS))
    );
    assert_eq!(
        project_tracks(&mut song, &[(RHYTHM, 9)]),
        Err(LyricsError::NoTrack(9))
    );
    assert_eq!(
        project_tracks(&mut song, &[(RHYTHM, MELODY), (RHYTHM, SOLO)]),
        Err(LyricsError::TargetTwice(RHYTHM))
    );
    // Nothing was changed.
    assert_eq!(song.lyrics, demo().lyrics);
    assert!(song.tracks.iter().all(|track| track.lyrics.is_empty()));
}

#[test]
fn a_cleared_track_has_no_lyrics_left() {
    let mut song = read_gp7("test/test.gp");
    clear_track_lyrics(&mut song, 0);
    assert!(song.tracks[0].lyrics.is_empty());
    assert!((0..5).all(|line| syllables(&song, 0, line).is_empty()));
}

#[test]
fn removing_gp5_lyrics_clears_the_song_text() -> Result<(), LyricsError> {
    let mut song = demo();
    // Not the lyric track: nothing to remove.
    assert_eq!(
        remove_lyrics(&mut song, RHYTHM, None),
        Err(LyricsError::NoLyrics(RHYTHM))
    );
    assert_eq!(
        remove_lyrics(&mut song, MELODY, Some(1)),
        Err(LyricsError::NoLyrics(MELODY))
    );
    remove_lyrics(&mut song, MELODY, None)?;
    assert!(song.lyrics.lines.is_empty());
    assert_eq!(song.lyrics.track_choice, 0);
    Ok(())
}

#[test]
fn removing_one_line_keeps_the_others() -> Result<(), LyricsError> {
    let mut song = demo();
    // Melody's line 1 on the rhythm guitar too, as lines 1 and 2.
    project_tracks(&mut song, &[(RHYTHM, MELODY)])?;
    let first: Vec<String> = song.tracks[RHYTHM]
        .measures
        .iter_mut()
        .flat_map(|measure| measure.voices.first_mut())
        .flat_map(|voice| voice.beats.iter_mut())
        .filter(|beat| !beat.lyrics.is_empty())
        .map(|beat| {
            let syllable = beat.lyrics[0].clone();
            beat.lyrics[1] = syllable.clone();
            syllable
        })
        .collect();
    song.tracks[RHYTHM].lyrics.push((1, 1, "copy".to_owned()));
    remove_lyrics(&mut song, RHYTHM, Some(0))?;
    assert!(syllables(&song, RHYTHM, 0).is_empty());
    assert_eq!(texts(&syllables(&song, RHYTHM, 1)), first);
    assert!(
        song.tracks[RHYTHM]
            .lyrics
            .iter()
            .all(|(number, ..)| *number == 1)
    );
    // The melody keeps its own.
    assert!(!syllables(&song, MELODY, 0).is_empty());
    Ok(())
}

#[test]
fn a_gpx_track_cleared_of_all_lyrics_doesn_t_get_the_song_copy_back() -> Result<(), LyricsError> {
    // GPX-like: per-track lyrics, and the song-level copy on the same track.
    let mut song = demo();
    to_track_lyrics(&mut song);
    assert_eq!(usize::from(song.lyrics.track_choice), MELODY + 1);
    remove_lyrics(&mut song, MELODY, None)?;
    assert!(song.tracks.iter().all(|track| track.lyrics.is_empty()));
    assert!((0..5).all(|line| syllables(&song, MELODY, line).is_empty()));
    assert_eq!(song.lyrics.track_choice, 0);
    assert_eq!(
        remove_lyrics(&mut song, 99, None),
        Err(LyricsError::NoTrack(99))
    );
    Ok(())
}

#[test]
fn track_lines_known_by_text_only_are_placed() {
    // GP6 keeps a track's lines as text, no syllable on the beats.
    let song = demo();
    let placed = track_lyric_bars(&song, MELODY);
    let mut per_track = demo();
    to_track_lyrics(&mut per_track);
    for beat in per_track.tracks[MELODY]
        .measures
        .iter_mut()
        .flat_map(|measure| &mut measure.voices)
        .flat_map(|voice| &mut voice.beats)
    {
        beat.lyrics.clear();
    }
    assert!(!per_track.tracks[MELODY].lyrics.is_empty());
    assert_eq!(track_lyric_bars(&per_track, MELODY), placed);
    assert!(
        placed
            .iter()
            .flatten()
            .any(|beat| beat.lyrics.iter().any(|syllable| !syllable.is_empty()))
    );
}
