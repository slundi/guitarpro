//! Guitar Pro lyrics ↔ the optimized model's lyric lines.
//!
//! Guitar Pro keeps lyrics in one of two forms:
//!
//! * **Per track** (GP6/GP7, GPIF): each track has up to 5 numbered lines of
//!   text with a start bar ([`LTrack::lyrics`]), and its beats carry the
//!   syllables, one per line ([`LBeat::lyrics`]). The song-level
//!   [`Lyrics`] is then a copy of the first lyric track's text
//!   ([`song_lyrics_from_tracks`]), for the GP3–5 writers.
//! * **Song level** (GP3–5): 5 lines of text with a start bar, bound to one
//!   track by its 1-based `track_choice`; no syllables on beats.
//!
//! Both become [`LyricLine`]s (`number` = the line, `raw_text`, `start`)
//! projected onto their track, with beats anchored to the syllables. What
//! the lines can't hold of the song-level form (the start bar of an empty
//! line, a `track_choice` naming no track) stays in misc keys:
//! `gp.lyrics.track_choice` (always, which also tells the reverse
//! conversion the lyrics are song-level), `gp.lyrics.{n}.start` and
//! `gp.lyrics.{n}.text`.

use std::collections::BTreeMap;

use crate::model::legacy::{
    beat::{Beat as LBeat, Voice as LVoice},
    enums::BeatStatus,
    lyric::Lyrics,
    song::Song,
    track::Track as LTrack,
};
use crate::model::optimized::{
    beat::{LyricAnchor, Voice},
    global::{
        LyricLine, LyricLineId, LyricProjection, LyricSyllable, MeasureIndex, Score, TrackId,
    },
    track::Track,
};

/// Lines in a Guitar Pro lyrics block.
pub(crate) const LINE_COUNT: usize = 5;

const TRACK_CHOICE_KEY: &str = "gp.lyrics.track_choice";

fn start_key(line: u8) -> String {
    format!("gp.lyrics.{line}.start")
}

fn text_key(line: u8) -> String {
    format!("gp.lyrics.{line}.text")
}

/// A 1-based start bar (0 = not given) as a measure index.
fn start_to_index(start: u16) -> Option<MeasureIndex> {
    start.checked_sub(1).map(MeasureIndex)
}

/// Inverse of [`start_to_index`].
fn index_to_start(index: Option<MeasureIndex>) -> u16 {
    index.map_or(0, |index| index.0.saturating_add(1))
}

/// A Guitar Pro syllable: a trailing `-` (after some text) marks a word
/// that goes on.
pub(crate) fn syllable_from_gp(text: &str) -> LyricSyllable {
    match text.strip_suffix('-') {
        Some(stem) if !stem.is_empty() => LyricSyllable {
            text: stem.to_string(),
            hyphen: true,
            ..Default::default()
        },
        _ => LyricSyllable {
            text: text.to_string(),
            ..Default::default()
        },
    }
}

/// Inverse of [`syllable_from_gp`].
pub(crate) fn syllable_to_gp(syllable: &LyricSyllable) -> String {
    if syllable.hyphen {
        format!("{}-", syllable.text)
    } else {
        syllable.text.clone()
    }
}

// --- Guitar Pro lyric text ---------------------------------------------------

/// Whether a word ends a syllable on a hyphen: text then `-`.
fn ends_on_hyphen(word: &str) -> bool {
    word.ends_with('-') && !word.trim_start_matches('-').is_empty()
}

/// A lyric line's text as Guitar Pro spreads it on beats: one entry per
/// sung beat, `""` for a beat left without a syllable.
///
/// The rules, checked against what Guitar Pro 6–7 placed on the beats of
/// 16 000 GPX files (96 % of their lines agree; the others' beats hold no
/// syllables or were edited by hand):
/// - each space separates two beats, two spaces leave one beat empty;
/// - each line break separates too, empty lines count for nothing, and a
///   line ending in a hyphenated syllable leaves one beat empty;
/// - a word is cut after each run of hyphens (`e-xam-ple` → `e-` `xam-`
///   `ple`), and a word's leading hyphens go to the beat before;
/// - `+` joins two syllables on one beat (shown as a space).
pub(crate) fn split_gp_syllables(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out: Vec<String> = Vec::new();
    for line in text.split('\n').filter(|line| !line.is_empty()) {
        for word in line.split(' ') {
            let rest = word.trim_start_matches('-');
            let lead = &word[..word.len() - rest.len()];
            if !lead.is_empty() {
                match out.last_mut() {
                    Some(last) => last.push_str(lead),
                    None => out.push(lead.to_string()),
                }
                if rest.is_empty() {
                    continue;
                }
            }
            let mut word = rest;
            while let Some(position) = word.find('-') {
                let after = word[position..].trim_start_matches('-');
                if after.is_empty() {
                    break;
                }
                let end = word.len() - after.len();
                out.push(word[..end].to_string());
                word = after;
            }
            out.push(word.to_string());
        }
        if out.last().is_some_and(|last| ends_on_hyphen(last)) {
            out.push(String::new());
        }
    }
    // A line's last hyphen leaves a beat empty only before more text.
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out.into_iter()
        .map(|token| token.replace('+', " "))
        .collect()
}

/// One beat's syllable as a Guitar Pro text word that
/// [`split_gp_syllables`] gives back as one beat: spaces become `+`, a
/// hyphen inside it goes (two syllables joined on one beat read as one
/// word), its leading hyphens too, and brackets (Guitar Pro's hidden text)
/// become parentheses. Only a hyphen at its end, where the word goes on,
/// stays.
fn gp_word(syllable: &str) -> String {
    let flat: String = syllable
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("+")
        .replace('[', "(")
        .replace(']', ")");
    let trailing = ends_on_hyphen(&flat);
    let mut word: String = flat.chars().filter(|&character| character != '-').collect();
    if trailing && !word.is_empty() {
        word.push('-');
    }
    word
}

/// The text Guitar Pro spreads as `syllables` (one per sung beat, `""` for
/// none): the inverse of [`split_gp_syllables`], one line.
pub(crate) fn join_gp_syllables(syllables: &[String]) -> String {
    let mut end = syllables.len();
    while end > 0 && gp_word(&syllables[end - 1]).is_empty() {
        end -= 1;
    }
    let words: Vec<String> = syllables[..end]
        .iter()
        .map(|syllable| gp_word(syllable))
        .collect();
    let mut text = String::new();
    for (index, word) in words.iter().enumerate() {
        // A word going on is written in one piece (`ex-am`); else a space
        // between beats.
        let goes_on = index > 0 && ends_on_hyphen(&words[index - 1]) && !word.is_empty();
        if index > 0 && !goes_on {
            text.push(' ');
        }
        text.push_str(word);
    }
    text
}

/// Whether Guitar Pro puts a syllable on `beat`: one that plays a note
/// (a rest or a filler beat takes none; a tied note takes one).
pub(crate) fn takes_syllable(beat: &LBeat) -> bool {
    beat.status == BeatStatus::Normal && !beat.notes.is_empty()
}

/// Where Guitar Pro places a lyric line of `track` starting at bar `start`
/// (1-based; 0 is bar 1): `(measure index, beat index in voice 1,
/// syllable)` for each syllable, along the beats that take one
/// ([`takes_syllable`]) from that bar on. Syllables past the last beat are
/// left out.
pub(crate) fn place_gp_line(track: &LTrack, start: u16, text: &str) -> Vec<(usize, usize, String)> {
    let mut syllables = split_gp_syllables(text).into_iter();
    let mut placed = Vec::new();
    let first = usize::from(start.max(1)) - 1;
    for (measure_index, measure) in track.measures.iter().enumerate().skip(first) {
        let Some(voice) = measure.voices.first() else {
            continue;
        };
        for (beat_index, beat) in voice.beats.iter().enumerate() {
            if !takes_syllable(beat) {
                continue;
            }
            let Some(syllable) = syllables.next() else {
                return placed;
            };
            if !syllable.trim().is_empty() {
                placed.push((measure_index, beat_index, syllable));
            }
        }
    }
    placed
}

fn track_beats(track: &LTrack) -> impl Iterator<Item = &LBeat> {
    track
        .measures
        .iter()
        .flat_map(|measure| &measure.voices)
        .flat_map(|voice| &voice.beats)
}

/// Whether the song's lyrics are per track (GP6/GP7): some track has text
/// or syllables of its own.
pub(crate) fn has_track_lyrics(song: &Song) -> bool {
    song.tracks.iter().any(|track| {
        !track.lyrics.is_empty() || track_beats(track).any(|beat| !beat.lyrics.is_empty())
    })
}

/// The song-level copy of per-track lyrics: the first track with text, as
/// `track_choice`, its 5 lines (empty ones starting at bar 1). `None` when
/// no track has text.
pub(crate) fn song_lyrics_from_tracks(tracks: &[LTrack]) -> Option<Lyrics> {
    let (index, track) = tracks
        .iter()
        .enumerate()
        .find(|(_, track)| !track.lyrics.is_empty())?;
    let lines = (0..LINE_COUNT as u8)
        .map(|line| {
            track
                .lyrics
                .iter()
                .find(|(number, ..)| *number == line)
                .cloned()
                .unwrap_or((line, 1, String::new()))
        })
        .collect();
    Some(Lyrics {
        track_choice: u8::try_from(index + 1).unwrap_or(u8::MAX),
        lines,
    })
}

/// The lyrics of a legacy song, for the optimized model.
#[derive(Default)]
pub(crate) struct OptimizedLyrics {
    pub lines: Vec<LyricLine>,
    pub projections: Vec<LyricProjection>,
    /// Misc keys for what the lines can't hold (song-level lyrics only).
    pub misc: Vec<(String, String)>,
}

impl OptimizedLyrics {
    /// A new line projected onto `track`; `None` past the 255 lines a
    /// [`LyricLineId`] can number.
    fn add_line(&mut self, track: TrackId, line: LyricLine) -> Option<LyricLineId> {
        let id = LyricLineId(u8::try_from(self.lines.len()).ok()?);
        self.lines.push(line);
        self.projections.push(LyricProjection {
            lyric_line_id: id,
            anchor_track: track,
            display_track: track,
        });
        Some(id)
    }
}

fn gp_line(number: u8, start: u16, text: Option<&str>) -> LyricLine {
    LyricLine {
        label: None,
        language: None,
        syllables: Vec::new(),
        number: Some(number),
        raw_text: text.map(str::to_string),
        start: text.and(start_to_index(start)),
    }
}

/// `song`'s lyrics as lyric lines, anchoring the beats of `tracks` (the
/// song's tracks converted, beat for beat) to their syllables.
pub(crate) fn lyrics_to_optimized(song: &Song, tracks: &mut [Track]) -> OptimizedLyrics {
    if has_track_lyrics(song) {
        track_lyrics_to_optimized(song, tracks)
    } else {
        song_lyrics_to_optimized(song, tracks)
    }
}

fn track_lyrics_to_optimized(song: &Song, tracks: &mut [Track]) -> OptimizedLyrics {
    let mut out = OptimizedLyrics::default();
    for (track_index, (legacy_track, track)) in
        song.tracks.iter().zip(tracks.iter_mut()).enumerate()
    {
        let Ok(track_id) = u8::try_from(track_index).map(TrackId) else {
            continue;
        };
        // The track's line numbers: those with text or a syllable.
        let mut numbers: Vec<u8> = legacy_track
            .lyrics
            .iter()
            .map(|(number, ..)| *number)
            .chain(track_beats(legacy_track).flat_map(|beat| {
                beat.lyrics
                    .iter()
                    .enumerate()
                    .filter(|(_, syllable)| !syllable.is_empty())
                    .filter_map(|(line, _)| u8::try_from(line).ok())
            }))
            .collect();
        numbers.sort_unstable();
        numbers.dedup();
        let mut ids: BTreeMap<u8, LyricLineId> = BTreeMap::new();
        for number in numbers {
            let text = legacy_track
                .lyrics
                .iter()
                .find(|(line, ..)| *line == number);
            let line = gp_line(
                number,
                text.map_or(0, |(_, start, _)| *start),
                text.map(|(.., text)| text.as_str()),
            );
            if let Some(id) = out.add_line(track_id, line) {
                ids.insert(number, id);
            }
        }
        for (measure_index, legacy_measure) in legacy_track.measures.iter().enumerate() {
            let Some(measure) = u16::try_from(measure_index)
                .ok()
                .and_then(|index| track.measures.get_mut(&MeasureIndex(index)))
            else {
                continue;
            };
            for (voice_index, legacy_voice) in legacy_measure.voices.iter().enumerate() {
                let Some(voice) = u8::try_from(voice_index)
                    .ok()
                    .and_then(|index| measure.voices.get_mut(&index))
                else {
                    continue;
                };
                anchor_voice(legacy_voice, voice, &ids, &mut out.lines);
            }
        }
    }
    out
}

/// Each syllable of `legacy_voice`'s beats appended to its line, and the
/// beat of `voice` (the same beat, converted) anchored to it.
fn anchor_voice(
    legacy_voice: &LVoice,
    voice: &mut Voice,
    ids: &BTreeMap<u8, LyricLineId>,
    lines: &mut [LyricLine],
) {
    for (legacy_beat, beat) in legacy_voice.beats.iter().zip(voice.beats.iter_mut()) {
        for (number, syllable) in legacy_beat.lyrics.iter().enumerate() {
            if syllable.is_empty() {
                continue;
            }
            let Some(&id) = u8::try_from(number)
                .ok()
                .and_then(|number| ids.get(&number))
            else {
                continue;
            };
            let line = &mut lines[usize::from(id.0)];
            let Ok(syllable_index) = u16::try_from(line.syllables.len()) else {
                continue;
            };
            line.syllables.push(syllable_from_gp(syllable));
            beat.lyrics.push(LyricAnchor {
                lyric_line_id: id,
                syllable_index,
            });
        }
    }
}

/// The song-level lyrics (GP3–5): each line with text projected onto the
/// `track_choice` track, its syllables on that track's beats as Guitar Pro
/// places them ([`place_gp_line`]), so they sing (MIDI) and show (other
/// formats) like a GP6–7 file's.
fn song_lyrics_to_optimized(song: &Song, tracks: &mut [Track]) -> OptimizedLyrics {
    let mut out = OptimizedLyrics::default();
    let lyrics = &song.lyrics;
    out.misc.push((
        TRACK_CHOICE_KEY.to_string(),
        lyrics.track_choice.to_string(),
    ));
    // `track_choice` is 1-based; 0 (or -1 read as 255) is no track.
    let track_index = usize::from(lyrics.track_choice)
        .checked_sub(1)
        .filter(|&index| index < song.tracks.len());
    let track = track_index
        .and_then(|index| u8::try_from(index).ok())
        .map(TrackId);
    for (number, start, text) in &lyrics.lines {
        let id = match track {
            Some(track) if !text.is_empty() => {
                out.add_line(track, gp_line(*number, *start, Some(text)))
            }
            _ => None,
        };
        if let (Some(id), Some(index)) = (id, track_index) {
            anchor_gp_line(
                &song.tracks[index],
                tracks.get_mut(index),
                id,
                &mut out.lines,
                (*start, text),
            );
            continue;
        }
        out.misc.push((start_key(*number), start.to_string()));
        if !text.is_empty() {
            out.misc.push((text_key(*number), text.clone()));
        }
    }
    out
}

/// The syllables of a song-level line (`(start, text)`) on `legacy_track`'s
/// beats, appended to line `id` and anchored on `track`'s (the same beats,
/// converted; voice 1).
fn anchor_gp_line(
    legacy_track: &LTrack,
    track: Option<&mut Track>,
    id: LyricLineId,
    lines: &mut [LyricLine],
    (start, text): (u16, &str),
) {
    let Some(track) = track else {
        return;
    };
    let line = &mut lines[usize::from(id.0)];
    for (measure_index, beat_index, syllable) in place_gp_line(legacy_track, start, text) {
        let beat = u16::try_from(measure_index)
            .ok()
            .and_then(|index| track.measures.get_mut(&MeasureIndex(index)))
            .and_then(|measure| measure.voices.get_mut(&0))
            .and_then(|voice| voice.beats.get_mut(beat_index));
        let (Some(beat), Ok(syllable_index)) = (beat, u16::try_from(line.syllables.len())) else {
            continue;
        };
        line.syllables.push(syllable_from_gp(&syllable));
        beat.lyrics.push(LyricAnchor {
            lyric_line_id: id,
            syllable_index,
        });
    }
}

/// Whether `misc` (from [`lyrics_to_optimized`]) says the lyrics are
/// song-level (GP3–5): their beats' syllables then aren't written back,
/// the song's text holds them.
pub(crate) fn song_level(misc: &[(String, String)]) -> bool {
    misc.iter().any(|(key, _)| key == TRACK_CHOICE_KEY)
}

/// Fill `song`'s lyrics (song-level and per track) from `score`'s lyric
/// lines and the misc keys. The beats' syllables are filled as they're
/// built ([`apply_beat_lyrics`]).
pub(crate) fn lyrics_to_legacy(score: &Score, misc: &[(String, String)], song: &mut Song) {
    let get = |key: &str| {
        misc.iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    song.lyrics.track_choice = 0;
    song.lyrics.lines = (0..LINE_COUNT as u8)
        .map(|line| (line, 0, String::new()))
        .collect();

    if let Some(track_choice) = get(TRACK_CHOICE_KEY) {
        // Song-level (GP3–5).
        song.lyrics.track_choice = track_choice.parse().unwrap_or(0);
        for (number, start, text) in &mut song.lyrics.lines {
            if let Some(value) = get(&start_key(*number)).and_then(|value| value.parse().ok()) {
                *start = value;
            }
            if let Some(value) = get(&text_key(*number)) {
                *text = value.to_string();
            }
        }
        for line in &score.lyric_lines {
            let (Some(number), Some(text)) = (line.number, &line.raw_text) else {
                continue;
            };
            if let Some(slot) = song.lyrics.lines.get_mut(usize::from(number)) {
                *slot = (number, index_to_start(line.start), text.clone());
            }
        }
        return;
    }

    // Per track (GP6/GP7).
    for projection in &score.lyric_projections {
        let Some(line) = score
            .lyric_lines
            .get(usize::from(projection.lyric_line_id.0))
        else {
            continue;
        };
        let (Some(number), Some(text)) = (line.number, &line.raw_text) else {
            continue;
        };
        if let Some(track) = song.tracks.get_mut(usize::from(projection.anchor_track.0)) {
            track
                .lyrics
                .push((number, index_to_start(line.start), text.clone()));
        }
    }
    for track in &mut song.tracks {
        track.lyrics.sort_by_key(|(number, ..)| *number);
    }
    if let Some(lyrics) = song_lyrics_from_tracks(&song.tracks) {
        song.lyrics = lyrics;
    }
}

/// The syllables of `voice`'s beats (by their anchors) onto `legacy_voice`'s
/// (the same beats, converted), one per line: at least [`LINE_COUNT`]
/// entries on a beat with any.
pub(crate) fn apply_beat_lyrics(voice: &Voice, legacy_voice: &mut LVoice, lines: &[LyricLine]) {
    for (beat, legacy_beat) in voice.beats.iter().zip(legacy_voice.beats.iter_mut()) {
        for anchor in &beat.lyrics {
            let Some(line) = lines.get(usize::from(anchor.lyric_line_id.0)) else {
                continue;
            };
            let (Some(number), Some(syllable)) = (
                line.number,
                line.syllables.get(usize::from(anchor.syllable_index)),
            ) else {
                continue;
            };
            let number = usize::from(number);
            let len = legacy_beat.lyrics.len().max(LINE_COUNT).max(number + 1);
            legacy_beat.lyrics.resize(len, String::new());
            legacy_beat.lyrics[number] = syllable_to_gp(syllable);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyphens_split_off_and_come_back() {
        for (gp, text, hyphen) in [
            ("bla", "bla", false),
            ("ex-", "ex", true),
            ("a--", "a-", true),
            ("--", "-", true),
            ("-", "-", false),
            ("", "", false),
        ] {
            let syllable = syllable_from_gp(gp);
            assert_eq!(
                (syllable.text.as_str(), syllable.hyphen),
                (text, hyphen),
                "{gp:?}"
            );
            assert_eq!(syllable_to_gp(&syllable), gp);
        }
    }

    fn split(text: &str) -> Vec<String> {
        split_gp_syllables(text)
    }

    fn owned(syllables: &[&str]) -> Vec<String> {
        syllables
            .iter()
            .map(|syllable| syllable.to_string())
            .collect()
    }

    #[test]
    fn a_text_splits_on_spaces_and_after_hyphens() {
        assert_eq!(
            split("hi here is an e-xam-ple of+lyrics"),
            owned(&["hi", "here", "is", "an", "e-", "xam-", "ple", "of lyrics"])
        );
        // Two spaces leave a beat empty; runs of hyphens stay together.
        assert_eq!(split("a  b"), owned(&["a", "", "b"]));
        assert_eq!(split("Cott-on--Eyed"), owned(&["Cott-", "on--", "Eyed"]));
        // A word's leading hyphen goes to the beat before.
        assert_eq!(split("a  -li-ty"), owned(&["a", "-", "li-", "ty"]));
        assert_eq!(split("-x"), owned(&["-", "x"]));
    }

    #[test]
    fn line_breaks_separate_and_a_hyphen_before_one_leaves_a_beat() {
        assert_eq!(split("one\ntwo"), owned(&["one", "two"]));
        assert_eq!(split("one\r\n\r\ntwo"), owned(&["one", "two"]));
        assert_eq!(
            split("lo-ne-ly-\nBa-by"),
            owned(&["lo-", "ne-", "ly-", "", "Ba-", "by"])
        );
        // Not after the last word.
        assert_eq!(split("gone-\n"), owned(&["gone-"]));
        assert!(split("").is_empty());
    }

    #[test]
    fn syllables_join_into_a_text_that_splits_back() {
        for syllables in [
            owned(&["hi", "e-", "xam-", "ple", "of lyrics"]),
            owned(&["", "a", "", "", "b"]),
            owned(&["ly-", "", "Ba-", "by"]),
        ] {
            let text = join_gp_syllables(&syllables);
            assert_eq!(split(&text), syllables, "{text:?}");
        }
        assert_eq!(
            join_gp_syllables(&owned(&["e-", "xam-", "ple"])),
            "e-xam-ple"
        );
        // Two syllables joined on one beat read as one word; trailing gaps go.
        let joined = owned(&["ex-am", "-", "[x]", "a b", "", ""]);
        assert_eq!(join_gp_syllables(&joined), "exam  (x) a+b");
        assert_eq!(
            split(&join_gp_syllables(&joined)),
            owned(&["exam", "", "(x)", "a b"])
        );
    }

    #[test]
    fn start_bars_and_indices() {
        assert_eq!(start_to_index(0), None);
        assert_eq!(start_to_index(1), Some(MeasureIndex(0)));
        assert_eq!(start_to_index(12), Some(MeasureIndex(11)));
        for start in [0, 1, 7, u16::MAX] {
            assert_eq!(index_to_start(start_to_index(start)), start);
        }
    }

    fn track_with_lyrics(lines: Vec<(u8, u16, String)>) -> LTrack {
        LTrack {
            lyrics: lines,
            ..Default::default()
        }
    }

    #[test]
    fn song_copy_takes_the_first_lyric_track() {
        let tracks = vec![
            LTrack::default(),
            track_with_lyrics(vec![(1, 3, "verse two".to_string())]),
            track_with_lyrics(vec![(0, 1, "other".to_string())]),
        ];
        let lyrics = song_lyrics_from_tracks(&tracks).expect("a copy");
        assert_eq!(lyrics.track_choice, 2);
        assert_eq!(
            lyrics.lines,
            vec![
                (0, 1, String::new()),
                (1, 3, "verse two".to_string()),
                (2, 1, String::new()),
                (3, 1, String::new()),
                (4, 1, String::new()),
            ]
        );
        assert!(song_lyrics_from_tracks(&[LTrack::default()]).is_none());
    }

    #[test]
    fn song_level_lyrics_keep_what_lines_cannot_hold() {
        let song = Song {
            tracks: vec![LTrack::default(), LTrack::default()],
            lyrics: Lyrics {
                track_choice: 2,
                lines: vec![
                    (0, 3, "hello".to_string()),
                    (1, 7, String::new()),
                    (2, 0, String::new()),
                    (3, 0, String::new()),
                    (4, 0, String::new()),
                ],
            },
            ..Default::default()
        };
        let out = lyrics_to_optimized(&song, &mut []);
        assert_eq!(out.lines.len(), 1);
        assert_eq!(out.lines[0].number, Some(0));
        assert_eq!(out.lines[0].raw_text.as_deref(), Some("hello"));
        assert_eq!(out.lines[0].start, Some(MeasureIndex(2)));
        assert_eq!(out.projections[0].anchor_track, TrackId(1));
        assert!(
            out.misc
                .contains(&(TRACK_CHOICE_KEY.to_string(), "2".to_string()))
        );
        assert!(out.misc.contains(&(start_key(1), "7".to_string())));
        assert!(!out.misc.iter().any(|(key, _)| key == &text_key(0)));
    }

    #[test]
    fn song_level_lyrics_without_a_track_stay_misc() {
        let song = Song {
            tracks: vec![LTrack::default()],
            lyrics: Lyrics {
                track_choice: 255,
                lines: vec![(0, 1, "orphan".to_string())],
            },
            ..Default::default()
        };
        let out = lyrics_to_optimized(&song, &mut []);
        assert!(out.lines.is_empty());
        assert!(out.misc.contains(&(text_key(0), "orphan".to_string())));
        assert!(out.misc.contains(&(start_key(0), "1".to_string())));
    }

    #[test]
    fn apply_beat_lyrics_places_syllables_by_line() {
        use crate::model::optimized::beat::Beat;
        let lines = vec![LyricLine {
            label: None,
            language: None,
            syllables: vec![syllable_from_gp("ex-")],
            number: Some(2),
            raw_text: None,
            start: None,
        }];
        let mut beat: Beat = serde_json::from_value(serde_json::json!({
            "tick_offset": 0,
            "duration": {"base": "Quarter", "dots": 0, "tuplet": null},
            "notes": [], "events": [], "dynamic": null, "slur": null,
            "lyrics": [], "beam_group": null, "tuplet": null, "beams": [],
            "grace_notes": [], "cue": false, "chord": null
        }))
        .expect("a beat");
        beat.lyrics.push(LyricAnchor {
            lyric_line_id: LyricLineId(0),
            syllable_index: 0,
        });
        let voice = Voice {
            voice_id: 0,
            beats: vec![beat],
        };
        let mut legacy_voice = LVoice {
            beats: vec![LBeat::default()],
            ..Default::default()
        };
        apply_beat_lyrics(&voice, &mut legacy_voice, &lines);
        assert_eq!(legacy_voice.beats[0].lyrics, vec!["", "", "ex-", "", ""]);
    }
}
