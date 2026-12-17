//! A track's lyrics put on another track (Roadmap-web 10.2): the vocal
//! line's syllables on the guitar you practise, synced by bar and by place
//! in the bar. The viewer does it on its own model (`src/lyrics.ts` of the
//! web frontend); this is the same projection on a [`Song`], for exports.
//!
//! The rules are the viewer's:
//! - voice 1 of each track; every line (verse) goes to the same line;
//! - each syllable goes to the latest beat of the target starting at or
//!   before it in the same bar, rests included (the lyrics follow the bar
//!   even where the target doesn't play); one before every beat goes to the
//!   first; a bar where the target has no beat drops it;
//! - syllables meeting on one beat are joined: in one word after its hyphen
//!   (`ex-` + `am` → `ex-am`), else with a space;
//! - the target's own lyrics are replaced.
//!
//! A source's syllables are its own (a song-level GP3–5 text is placed on
//! its beats as Guitar Pro does), even when it's itself a target.
//!
//! [`project_tracks`] writes the projection as GP6–7 keep lyrics (per
//! track, a syllable on each beat); [`song_lyrics_from_track`] turns a
//! track's into the one song-level text GP3–5 hold.

use thiserror::Error;

use crate::convert::gp_lyrics::{
    LINE_COUNT, has_track_lyrics, join_gp_syllables, place_gp_line, takes_syllable,
};
use crate::model::legacy::beat::Beat;
use crate::model::legacy::enums::BeatStatus;
use crate::model::legacy::measure::Measure;
use crate::model::legacy::song::Song;
use crate::model::legacy::track::Track;

/// The part of a beat the projection reads.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LyricBeat {
    /// Start within its bar, in ticks.
    pub start: u32,
    /// Whether it's drawn: Guitar Pro's empty filler beats aren't.
    pub drawn: bool,
    /// Its syllable on each line (`""` for none); empty when it has none.
    pub lyrics: Vec<String>,
}

/// Lyrics for each beat of each bar: one entry per line, empty for none.
pub type BarLyrics = Vec<Vec<Vec<String>>>;

/// What a projection did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProjectionStats {
    /// Syllables placed on a target beat (merged ones included).
    pub copied: u32,
    /// Placed syllables joined to one already on their target beat.
    pub merged: u32,
    /// Syllables in a bar where the target has no beat.
    pub dropped: u32,
}

/// The target's new lyrics, and what was done.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Projection {
    pub lyrics: BarLyrics,
    pub stats: ProjectionStats,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LyricsError {
    #[error("there is no track {0}")]
    NoTrack(usize),
    #[error("track {0} can't show its own lyrics")]
    SameTrack(usize),
    #[error("track {0} is a drum track")]
    Percussion(usize),
    #[error("track {0} is given lyrics twice")]
    TargetTwice(usize),
    #[error("track {0} has no lyrics to remove")]
    NoLyrics(usize),
}

/// Two syllables on one beat: after a split word's hyphen they stay joined
/// (`ex-` + `am` → `ex-am`), else they're separate words.
pub fn join_syllables(previous: &str, next: &str) -> String {
    if previous.is_empty() {
        return next.to_string();
    }
    if next.is_empty() {
        return previous.to_string();
    }
    if previous.ends_with('-') {
        format!("{previous}{next}")
    } else {
        format!("{previous} {next}")
    }
}

/// The target beat (its index in the bar) a syllable starting at `start`
/// goes to: the latest drawn beat starting at or before it, rests too. One
/// before every beat goes to the first; `None` when the bar has no drawn
/// beat.
pub fn target_beat_index(bar: &[LyricBeat], start: u32) -> Option<usize> {
    let drawn = || bar.iter().enumerate().filter(|(_, beat)| beat.drawn);
    let first = drawn().next().map(|(index, _)| index);
    drawn()
        .rev()
        .find(|(_, beat)| beat.start <= start)
        .map(|(index, _)| index)
        .or(first)
}

/// The lyrics `target` shows with `source`'s syllables, bar by bar: each
/// line of each syllable goes to its target beat. Every beat with lyrics has
/// all the lines (`""` where it has none of one).
pub fn project_lyrics(source: &[Vec<LyricBeat>], target: &[Vec<LyricBeat>]) -> Projection {
    let mut stats = ProjectionStats::default();
    let mut lyrics: BarLyrics = target
        .iter()
        .map(|bar| vec![Vec::new(); bar.len()])
        .collect();
    let mut line_count = 0;
    for (bar_index, source_bar) in source.iter().enumerate() {
        let target_bar = target.get(bar_index).map_or(&[][..], Vec::as_slice);
        for source_beat in source_bar {
            for (line, raw) in source_beat.lyrics.iter().enumerate() {
                let syllable = raw.trim();
                if syllable.is_empty() {
                    continue;
                }
                let Some(beat_index) = target_beat_index(target_bar, source_beat.start) else {
                    stats.dropped += 1;
                    continue;
                };
                let lines = &mut lyrics[bar_index][beat_index];
                if lines.len() <= line {
                    lines.resize(line + 1, String::new());
                }
                if !lines[line].is_empty() {
                    stats.merged += 1;
                }
                lines[line] = join_syllables(&lines[line], syllable);
                stats.copied += 1;
                line_count = line_count.max(line + 1);
            }
        }
    }
    for lines in lyrics.iter_mut().flatten() {
        if !lines.is_empty() && lines.len() < line_count {
            lines.resize(line_count, String::new());
        }
    }
    Projection { lyrics, stats }
}

/// Whether Guitar Pro skips `beat` in time: an empty filler beat.
fn is_filler(beat: &Beat) -> bool {
    beat.status == BeatStatus::Empty
}

/// A track's beats (voice 1), bar by bar, with their starts in the bar and
/// the track's own syllables: on its beats when the song's lyrics are per
/// track (GP6–7), else from the song-level text when they're sung on this
/// track (GP3–5); text with no syllable on the beats (GP6 lines, GP3–5) is
/// placed as Guitar Pro does.
pub fn track_lyric_bars(song: &Song, track_index: usize) -> Vec<Vec<LyricBeat>> {
    let Some(track) = song.tracks.get(track_index) else {
        return Vec::new();
    };
    let per_track = has_track_lyrics(song);
    let mut bars: Vec<Vec<LyricBeat>> = track
        .measures
        .iter()
        .map(|measure| {
            let mut start = 0u32;
            let beats = measure.voices.first().map_or(&[][..], |voice| &voice.beats);
            beats
                .iter()
                .map(|beat| {
                    let lyric_beat = LyricBeat {
                        start,
                        drawn: !is_filler(beat),
                        lyrics: if per_track {
                            beat.lyrics.clone()
                        } else {
                            Vec::new()
                        },
                    };
                    if !is_filler(beat) {
                        start = start.saturating_add(beat.duration.time().unwrap_or(0));
                    }
                    lyric_beat
                })
                .collect()
        })
        .collect();
    for (number, start, text) in text_lines(song, track_index) {
        for (measure, beat, syllable) in place_gp_line(track, start, text) {
            set_syllable(
                &mut bars[measure][beat].lyrics,
                usize::from(number),
                syllable,
            );
        }
    }
    bars
}

/// The lyric lines of a track known by their text only, to place on its
/// beats as Guitar Pro does: the song-level text sung on it (GP3–5), or
/// the track's own lines with no syllable on its beats (GP6 keeps only
/// the text).
fn text_lines(song: &Song, track_index: usize) -> Vec<(u8, u16, &str)> {
    let Some(track) = song.tracks.get(track_index) else {
        return Vec::new();
    };
    let lines = if has_track_lyrics(song) {
        &track.lyrics
    } else if usize::from(song.lyrics.track_choice) == track_index + 1 {
        &song.lyrics.lines
    } else {
        return Vec::new();
    };
    let on_beats = |number: u8| {
        track.measures.iter().flat_map(voice_beats).any(|beat| {
            beat.lyrics
                .get(usize::from(number))
                .is_some_and(|syllable| !syllable.trim().is_empty())
        })
    };
    lines
        .iter()
        .filter(|(number, _, text)| !text.trim().is_empty() && !on_beats(*number))
        .map(|(number, start, text)| (*number, *start, text.as_str()))
        .collect()
}

/// `syllable` as line `line` of a beat's lyrics (at least [`LINE_COUNT`]
/// lines, as Guitar Pro keeps them).
fn set_syllable(lyrics: &mut Vec<String>, line: usize, syllable: String) {
    let len = lyrics.len().max(LINE_COUNT).max(line + 1);
    lyrics.resize(len, String::new());
    lyrics[line] = syllable;
}

/// Song-level lyrics (GP3–5) moved to their track as GP6–7 keep them: the
/// lines' text on the track, their syllables on its beats. Nothing changes
/// when the lyrics are per track already, or sung on no track. The song's
/// own text stays (the GP3–5 writers use it).
pub fn to_track_lyrics(song: &mut Song) {
    if has_track_lyrics(song) {
        return;
    }
    let Some(index) = usize::from(song.lyrics.track_choice)
        .checked_sub(1)
        .filter(|&index| index < song.tracks.len())
    else {
        return;
    };
    let lines: Vec<(u8, u16, String)> = song
        .lyrics
        .lines
        .iter()
        .filter(|(.., text)| !text.trim().is_empty())
        .cloned()
        .collect();
    let track = &mut song.tracks[index];
    for (number, start, text) in lines {
        for (measure, beat, syllable) in place_gp_line(track, start, &text) {
            if let Some(beat) = track.measures[measure]
                .voices
                .first_mut()
                .and_then(|voice| voice.beats.get_mut(beat))
            {
                set_syllable(&mut beat.lyrics, usize::from(number), syllable);
            }
        }
        track.lyrics.push((number, start.max(1), text));
    }
}

/// A track's lyrics removed: its lines and its beats' syllables.
pub fn clear_track_lyrics(song: &mut Song, track_index: usize) {
    let Some(track) = song.tracks.get_mut(track_index) else {
        return;
    };
    track.lyrics.clear();
    for beat in track
        .measures
        .iter_mut()
        .flat_map(|measure| &mut measure.voices)
        .flat_map(|voice| &mut voice.beats)
    {
        beat.lyrics.clear();
    }
}

/// Removes track `track_index`'s lyrics: line `line` (0-based) only, or
/// every line. Both forms go: the track's own (GP6–7: its lines' text and
/// its beats' syllables) and the song's text when it's on this track (GP3–5,
/// and the copy GPX readers keep, which a GPIF writer falls back to when no
/// track has lyrics of its own).
pub fn remove_lyrics(
    song: &mut Song,
    track_index: usize,
    line: Option<usize>,
) -> Result<(), LyricsError> {
    check_track(song, track_index)?;
    let wanted = |number: usize| line.is_none_or(|line| line == number);
    let mut removed = false;

    let track = &mut song.tracks[track_index];
    let before = track.lyrics.len();
    track
        .lyrics
        .retain(|(number, ..)| !wanted(usize::from(*number)));
    removed |= track.lyrics.len() != before;
    for beat in track
        .measures
        .iter_mut()
        .flat_map(|measure| &mut measure.voices)
        .flat_map(|voice| &mut voice.beats)
    {
        for (number, syllable) in beat.lyrics.iter_mut().enumerate() {
            if wanted(number) && !syllable.is_empty() {
                syllable.clear();
                removed = true;
            }
        }
        if beat.lyrics.iter().all(String::is_empty) {
            beat.lyrics.clear();
        }
    }

    if usize::from(song.lyrics.track_choice) == track_index + 1 {
        for (number, _, text) in &mut song.lyrics.lines {
            if wanted(usize::from(*number)) && !text.trim().is_empty() {
                text.clear();
                removed = true;
            }
        }
        if song
            .lyrics
            .lines
            .iter()
            .all(|(.., text)| text.trim().is_empty())
        {
            song.lyrics.lines.clear();
            song.lyrics.track_choice = 0;
        }
    }
    if removed {
        Ok(())
    } else {
        Err(LyricsError::NoLyrics(track_index))
    }
}

fn check_track(song: &Song, index: usize) -> Result<&Track, LyricsError> {
    song.tracks.get(index).ok_or(LyricsError::NoTrack(index))
}

/// Each `(target, source)` of `pairs` projected: the target's beats (its
/// first voice) get the source's own syllables, and its lyric lines' text
/// follows ([`line_text`]). The song is put in per-track form first
/// ([`to_track_lyrics`]). The stats are in the order of `pairs`.
pub fn project_tracks(
    song: &mut Song,
    pairs: &[(usize, usize)],
) -> Result<Vec<ProjectionStats>, LyricsError> {
    for (position, &(target, source)) in pairs.iter().enumerate() {
        check_track(song, source)?;
        if check_track(song, target)?.percussion_track {
            return Err(LyricsError::Percussion(target));
        }
        if target == source {
            return Err(LyricsError::SameTrack(target));
        }
        if pairs[..position]
            .iter()
            .any(|&(earlier, _)| earlier == target)
        {
            return Err(LyricsError::TargetTwice(target));
        }
    }
    // Every source's own syllables, before any target's change.
    let sources: Vec<Vec<Vec<LyricBeat>>> = pairs
        .iter()
        .map(|&(_, source)| track_lyric_bars(song, source))
        .collect();
    to_track_lyrics(song);
    let mut all_stats = Vec::with_capacity(pairs.len());
    for (&(target, _), source) in pairs.iter().zip(&sources) {
        let projection = project_lyrics(source, &track_lyric_bars(song, target));
        let track = &mut song.tracks[target];
        for (measure, bar) in track.measures.iter_mut().zip(projection.lyrics) {
            let Some(voice) = measure.voices.first_mut() else {
                continue;
            };
            for (beat, lines) in voice.beats.iter_mut().zip(bar) {
                beat.lyrics.clear();
                if !lines.is_empty() {
                    let len = lines.len().max(LINE_COUNT);
                    beat.lyrics = lines;
                    beat.lyrics.resize(len, String::new());
                }
            }
        }
        track.lyrics = (0..LINE_COUNT)
            .filter_map(|line| {
                let text = line_text(track, line)?;
                Some((u8::try_from(line).ok()?, text.start, text.text))
            })
            .collect();
        all_stats.push(projection.stats);
    }
    Ok(all_stats)
}

/// The beats of a bar's voice 1.
fn voice_beats(measure: &Measure) -> &[Beat] {
    measure
        .voices
        .first()
        .map_or(&[][..], |voice| voice.beats.as_slice())
}

/// A track's lyric line as Guitar Pro text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineText {
    /// The bar it starts at (1-based): the first with a syllable of it.
    pub start: u16,
    pub text: String,
    /// Syllables on beats Guitar Pro gives none to (rests): joined to the
    /// next beat that takes one, or left out after the last.
    pub moved: u32,
}

/// Line `line` of `track`'s syllables (voice 1) as the text Guitar Pro
/// places back on the same beats ([`place_gp_line`]); `None` when it has
/// no syllable. A syllable on a rest goes to the next beat that takes one.
pub fn line_text(track: &Track, line: usize) -> Option<LineText> {
    let syllable_of = |beat: &Beat| -> String {
        beat.lyrics
            .get(line)
            .map(|syllable| syllable.trim().to_string())
            .unwrap_or_default()
    };
    let first = track.measures.iter().position(|measure| {
        voice_beats(measure)
            .iter()
            .any(|beat| !syllable_of(beat).is_empty())
    })?;
    let mut words = Vec::new();
    let mut carried = String::new();
    let mut moved = 0;
    for measure in &track.measures[first..] {
        for beat in voice_beats(measure) {
            let syllable = syllable_of(beat);
            if !takes_syllable(beat) {
                if !syllable.is_empty() {
                    carried = join_syllables(&carried, &syllable);
                    moved += 1;
                }
                continue;
            }
            words.push(join_syllables(&std::mem::take(&mut carried), &syllable));
        }
    }
    Some(LineText {
        start: u16::try_from(first + 1).unwrap_or(u16::MAX),
        text: join_gp_syllables(&words),
        moved,
    })
}

/// The song-level lyrics (the one lyric track of GP3–5) made from `track`'s
/// syllables ([`line_text`] of each line), bound to it. Returns how many
/// syllables moved off rests.
pub fn song_lyrics_from_track(song: &mut Song, track_index: usize) -> Result<u32, LyricsError> {
    let track = check_track(song, track_index)?;
    let mut moved = 0;
    let mut lines = Vec::with_capacity(LINE_COUNT);
    for line in 0..LINE_COUNT {
        let number = u8::try_from(line).unwrap_or(u8::MAX);
        match line_text(track, line) {
            Some(text) => {
                moved += text.moved;
                lines.push((number, text.start, text.text));
            }
            None => lines.push((number, 1, String::new())),
        }
    }
    song.lyrics.lines = lines;
    song.lyrics.track_choice =
        u8::try_from(track_index + 1).map_err(|_| LyricsError::NoTrack(track_index))?;
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beat(start: u32, lyrics: &[&str]) -> LyricBeat {
        LyricBeat {
            start,
            drawn: true,
            lyrics: lyrics.iter().map(|syllable| syllable.to_string()).collect(),
        }
    }

    fn filler(start: u32) -> LyricBeat {
        LyricBeat {
            drawn: false,
            ..beat(start, &[])
        }
    }

    #[test]
    fn syllables_join_in_a_word_after_its_hyphen() {
        assert_eq!(join_syllables("ex-", "am"), "ex-am");
        assert_eq!(join_syllables("one", "two"), "one two");
        assert_eq!(join_syllables("", "two"), "two");
        assert_eq!(join_syllables("one", ""), "one");
    }

    #[test]
    fn a_syllable_goes_to_the_latest_drawn_beat_at_or_before_it() {
        let bar = [filler(0), beat(0, &[]), beat(480, &[]), beat(960, &[])];
        assert_eq!(target_beat_index(&bar, 0), Some(1));
        assert_eq!(target_beat_index(&bar, 700), Some(2));
        assert_eq!(target_beat_index(&bar, 5000), Some(3));
        // Before every beat: the first drawn one.
        let late = [filler(0), beat(480, &[])];
        assert_eq!(target_beat_index(&late, 0), Some(1));
        assert_eq!(target_beat_index(&[filler(0)], 0), None);
        assert_eq!(target_beat_index(&[], 0), None);
    }

    #[test]
    fn a_projection_copies_merges_and_drops() {
        let source = vec![
            vec![
                beat(0, &["ex-"]),
                beat(240, &["am", "two"]),
                beat(960, &["ple"]),
            ],
            vec![beat(0, &["gone"])],
        ];
        // The target plays half notes in bar 1 and has no beat in bar 2.
        let target = vec![vec![beat(0, &["own"]), beat(960, &[])], vec![filler(0)]];
        let projection = project_lyrics(&source, &target);
        assert_eq!(
            projection.lyrics,
            vec![
                vec![
                    vec!["ex-am".to_string(), "two".to_string()],
                    vec!["ple".to_string(), String::new()],
                ],
                vec![Vec::new()],
            ]
        );
        assert_eq!(
            projection.stats,
            ProjectionStats {
                copied: 4,
                merged: 1,
                dropped: 1
            }
        );
    }

    #[test]
    fn blank_syllables_are_not_copied() {
        let source = vec![vec![beat(0, &["  ", ""])]];
        let target = vec![vec![beat(0, &[])]];
        let projection = project_lyrics(&source, &target);
        assert_eq!(projection.lyrics, vec![vec![Vec::<String>::new()]]);
        assert_eq!(projection.stats, ProjectionStats::default());
    }
}
