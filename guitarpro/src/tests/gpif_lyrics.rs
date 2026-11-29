//! Lyrics: GPIF (GP6/GP7) per-track text and beat syllables, GP3–5
//! song-level lines, and both through the optimized model's lyric lines.

use super::common::{read_file, read_gp7};
use crate::convert::{
    legacy::loaded_score_to_legacy_song, optimized::legacy::legacy_song_to_loaded_score,
};
use crate::model::legacy::song::Song;
use crate::model::optimized::global::{MeasureIndex, Score, TrackId};

fn read_gp5(filename: &str) -> Song {
    let mut song = Song::default();
    song.read_gp5(&read_file(String::from(filename)))
        .expect("read GP5");
    song
}

/// Every beat's syllables of `track` that has any, in order.
fn beat_syllables(song: &Song, track: usize) -> Vec<Vec<String>> {
    song.tracks[track]
        .measures
        .iter()
        .flat_map(|measure| &measure.voices)
        .flat_map(|voice| &voice.beats)
        .filter(|beat| !beat.lyrics.is_empty())
        .map(|beat| beat.lyrics.clone())
        .collect()
}

fn texts(lines: &[(u8, u16, String)]) -> Vec<(u8, u16, &str)> {
    lines
        .iter()
        .map(|(number, start, text)| (*number, *start, text.trim()))
        .collect()
}

fn non_empty(lines: &[(u8, u16, String)]) -> Vec<(u8, u16, String)> {
    lines
        .iter()
        .filter(|(.., text)| !text.is_empty())
        .cloned()
        .collect()
}

fn reread_gp(song: &Song) -> Song {
    let mut back = Song::default();
    back.read_gp(&song.write_gp().expect("write .gp"))
        .expect("read back .gp");
    back
}

fn reread_gpx(song: &Song) -> Song {
    let mut back = Song::default();
    back.read_gpx(&song.write_gpx().expect("write .gpx"))
        .expect("read back .gpx");
    back
}

#[test]
fn gp7_track_lyrics_match_the_gp5_copy() {
    let gp7 = read_gp7("test/test.gp");
    let gp5 = read_gp5("test/test.gp5");
    // GP5 pads its text with a trailing space; the lines and bars agree.
    assert_eq!(
        texts(&gp7.tracks[0].lyrics),
        texts(&non_empty(&gp5.lyrics.lines))
    );
}

#[test]
fn gp7_song_lyrics_copy_the_first_lyric_track() {
    let song = read_gp7("test/test.gp");
    assert_eq!(song.lyrics.track_choice, 1);
    assert_eq!(song.lyrics.lines.len(), 5);
    assert_eq!(non_empty(&song.lyrics.lines), song.tracks[0].lyrics);
}

#[test]
fn gp7_beat_syllables_are_read_per_line() {
    let song = read_gp7("test/test.gp");
    let syllables = beat_syllables(&song, 0);
    assert!(!syllables.is_empty());
    assert!(syllables.iter().all(|lines| lines.len() == 5));
    assert_eq!(syllables[0], ["bla", "", "", "", ""]);
    // A syllable on the second line only.
    assert!(
        syllables
            .iter()
            .any(|lines| lines[0].is_empty() && lines[1] == "bla")
    );
}

#[test]
fn files_with_blank_lyrics_read_none() {
    // `wah.gp` has an empty `<Lyrics>` block (5 blank lines).
    let song = read_gp7("test/wah.gp");
    assert!(song.tracks[0].lyrics.is_empty());
    assert!(beat_syllables(&song, 0).is_empty());
    assert_eq!(song.lyrics.track_choice, 0);
}

#[test]
fn gp7_lyrics_survive_export() {
    let song = read_gp7("test/test.gp");
    for back in [reread_gp(&song), reread_gpx(&song)] {
        assert_eq!(back.tracks[0].lyrics, song.tracks[0].lyrics);
        assert_eq!(beat_syllables(&back, 0), beat_syllables(&song, 0));
        assert_eq!(back.lyrics, song.lyrics);
    }
}

#[test]
fn gp5_lyrics_are_written_on_the_track_choice_track() {
    let gp5 = read_gp5("test/test.gp5");
    let back = reread_gpx(&gp5);
    assert_eq!(back.tracks[0].lyrics, non_empty(&gp5.lyrics.lines));
    assert_eq!(back.lyrics.track_choice, gp5.lyrics.track_choice);
}

#[test]
fn gp5_lyrics_of_a_later_track_stay_on_it() {
    // Demo v5: lyrics bound to track 3 (1-based), "Melody".
    let gp5 = read_gp5("test/Demo v5.gp5");
    assert_eq!(gp5.lyrics.track_choice, 3);
    let back = reread_gpx(&gp5);
    assert!(back.tracks[0].lyrics.is_empty());
    assert_eq!(back.tracks[2].lyrics, non_empty(&gp5.lyrics.lines));
    assert_eq!(back.lyrics.track_choice, 3);
}

#[test]
fn gp7_lyrics_become_semantic_lines() {
    let song = read_gp7("test/test.gp");
    let score = legacy_song_to_loaded_score(&song).score;
    let first = score
        .lyric_lines
        .iter()
        .find(|line| line.number == Some(0))
        .expect("line 0");
    assert_eq!(first.raw_text.as_deref(), Some("bla bla 1"));
    assert_eq!(first.start, Some(MeasureIndex(0)));
    assert_eq!(first.syllables[0].text, "bla");
    assert!(
        score
            .lyric_projections
            .iter()
            .all(|projection| projection.anchor_track == TrackId(0)
                && projection.display_track == TrackId(0))
    );
    let anchored = score.tracks[0]
        .measures
        .values()
        .flat_map(|measure| measure.voices.values())
        .flat_map(|voice| &voice.beats)
        .filter(|beat| !beat.lyrics.is_empty())
        .count();
    assert_eq!(anchored, beat_syllables(&song, 0).len());
    assert!(
        !misc_keys(&score)
            .iter()
            .any(|key| key.starts_with("gp.lyrics.")),
        "per-track lyrics need no misc keys"
    );
}

#[test]
fn gp7_lyrics_come_back_from_the_optimized_model() {
    let song = read_gp7("test/test.gp");
    let back = loaded_score_to_legacy_song(&legacy_song_to_loaded_score(&song));
    assert_eq!(back.tracks[0].lyrics, song.tracks[0].lyrics);
    assert_eq!(beat_syllables(&back, 0), beat_syllables(&song, 0));
    assert_eq!(back.lyrics, song.lyrics);
}

fn misc_keys(score: &Score) -> Vec<String> {
    score
        .metadata
        .identification
        .as_ref()
        .map(|id| {
            id.miscellaneous
                .iter()
                .map(|(key, _)| key.clone())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn gp5_lyrics_become_semantic_lines_projected_on_their_track() {
    let song = read_gp5("test/Demo v5.gp5");
    let score = legacy_song_to_loaded_score(&song).score;
    let texts: Vec<(Option<u8>, Option<String>)> = score
        .lyric_lines
        .iter()
        .map(|line| (line.number, line.raw_text.clone()))
        .collect();
    let expected: Vec<(Option<u8>, Option<String>)> = non_empty(&song.lyrics.lines)
        .into_iter()
        .map(|(number, _, text)| (Some(number), Some(text)))
        .collect();
    assert_eq!(texts, expected);
    assert!(
        score
            .lyric_projections
            .iter()
            .all(|projection| projection.anchor_track == TrackId(2))
    );
    let keys = misc_keys(&score);
    assert!(keys.contains(&"gp.lyrics.track_choice".to_string()));
    assert!(
        !keys.iter().any(|key| key.ends_with(".text")),
        "text on a valid track goes to the lines"
    );
}

#[test]
fn gp5_lyrics_come_back_from_the_optimized_model() {
    for fixture in ["test/test.gp5", "test/Demo v5.gp5"] {
        let song = read_gp5(fixture);
        let back = loaded_score_to_legacy_song(&legacy_song_to_loaded_score(&song));
        assert_eq!(back.lyrics, song.lyrics, "{fixture}");
        assert!(back.tracks.iter().all(|track| track.lyrics.is_empty()));
    }
}

#[test]
fn hyphenated_syllables_are_split_in_the_optimized_model() {
    let mut song = read_gp7("test/test.gp");
    let beat = song.tracks[0]
        .measures
        .iter_mut()
        .flat_map(|measure| &mut measure.voices)
        .flat_map(|voice| &mut voice.beats)
        .find(|beat| !beat.lyrics.is_empty())
        .expect("a beat with a syllable");
    beat.lyrics[0] = "ex-".to_string();
    let loaded = legacy_song_to_loaded_score(&song);
    let syllable = &loaded.score.lyric_lines[0].syllables[0];
    assert_eq!((syllable.text.as_str(), syllable.hyphen), ("ex", true));
    let back = loaded_score_to_legacy_song(&loaded);
    assert_eq!(beat_syllables(&back, 0)[0][0], "ex-");
}

#[test]
fn format_3_saves_with_a_single_lyric_anchor_still_load() {
    let loaded = legacy_song_to_loaded_score(&read_gp7("test/test.gp"));
    let mut json = serde_json::to_value(&loaded.score).expect("save");
    json["format_version"] = serde_json::json!(3);
    // Rewrite every beat's `lyrics` list as format 3's single `lyric`.
    let mut rewritten = 0;
    for track in json["tracks"].as_array_mut().expect("tracks") {
        for (_, measure) in track["measures"].as_object_mut().expect("measures") {
            for (_, voice) in measure["voices"].as_object_mut().expect("voices") {
                for beat in voice["beats"].as_array_mut().expect("beats") {
                    let beat = beat.as_object_mut().expect("beat");
                    let lyrics = beat.remove("lyrics").expect("lyrics");
                    let single = lyrics.as_array().and_then(|list| list.first()).cloned();
                    if single.is_some() {
                        rewritten += 1;
                    }
                    beat.insert(
                        "lyric".to_string(),
                        single.unwrap_or(serde_json::Value::Null),
                    );
                }
            }
        }
    }
    assert!(rewritten > 0);
    // Format 3 lines had no number, raw text or start.
    for line in json["lyric_lines"].as_array_mut().expect("lines") {
        let line = line.as_object_mut().expect("line");
        line.remove("number");
        line.remove("raw_text");
        line.remove("start");
    }
    let score: Score = serde_json::from_value(json).expect("a format 3 save loads");
    assert_eq!(
        score.format_version,
        crate::model::optimized::global::SCORE_FORMAT_VERSION
    );
    let anchored = score.tracks[0]
        .measures
        .values()
        .flat_map(|measure| measure.voices.values())
        .flat_map(|voice| &voice.beats)
        .filter(|beat| beat.lyrics.len() == 1)
        .count();
    assert_eq!(anchored, rewritten);
    assert!(score.lyric_lines.iter().all(|line| line.number.is_none()));
}

#[test]
fn lyrics_survive_a_json_save() {
    let loaded = legacy_song_to_loaded_score(&read_gp7("test/test.gp"));
    let json = serde_json::to_string(&loaded.score).expect("save");
    let score: Score = serde_json::from_str(&json).expect("load");
    assert_eq!(score.lyric_lines, loaded.score.lyric_lines);
    assert_eq!(score.lyric_projections, loaded.score.lyric_projections);
}
