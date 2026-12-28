//! Lyrics as the viewer shows them, in exports (Roadmap-web 10.2): the
//! tab's "🎤 from [track]" choices applied to the song a download or an
//! extract writes (`guitarpro::edit::lyrics`, the viewer's rules).
//!
//! The user's choices (2026-12-15):
//! - **GPX**: each target gets its source's syllables; the source keeps its
//!   own.
//! - **GP5** keeps one lyric track per file: a target takes the file's
//!   lyrics only when its source isn't written (the guitar extracted
//!   alone); else the source keeps them, and the client is told. Syllables
//!   the target has on rests (Guitar Pro gives rests none) move to its next
//!   note.
//! - **MIDI**: the lyric events go on the target only, so a karaoke player
//!   shows each syllable once.
//! - **MSCZ** writes no lyrics at all.

use guitarpro::Song;
use guitarpro::edit::lyrics::{
    LyricsError, ProjectionStats, clear_track_lyrics, project_tracks, song_lyrics_from_track,
};
use serde::{Deserialize, Serialize};

use super::error::ServiceError;
use super::score_file::ExportFormat;

/// One choice: `target` shows `source`'s lyrics (0-based track indexes).
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LyricsFrom {
    pub target: usize,
    pub source: usize,
}

/// What became of the choices in an export, for the client's notice.
#[derive(Serialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LyricsNotice {
    /// Syllables written on targets (merged ones included).
    pub copied: u32,
    /// Syllables joined to another on one target beat.
    pub merged: u32,
    /// Syllables in bars where the target has no beat.
    pub dropped: u32,
    /// GP5: syllables moved off the target's rests to its next note.
    pub moved: u32,
    /// GP5: a target was left without, its source keeping the file's one
    /// lyric track.
    pub kept_source: bool,
    /// The format writes no lyrics (MSCZ).
    pub unsupported: bool,
}

impl LyricsNotice {
    fn add(&mut self, stats: &ProjectionStats) {
        self.copied += stats.copied;
        self.merged += stats.merged;
        self.dropped += stats.dropped;
    }
}

/// `target:source` pairs, comma-separated (`2:0,3:0`): the download
/// link's `lyrics_from`. Empty for none.
pub fn parse_pairs(text: &str) -> Result<Vec<LyricsFrom>, ServiceError> {
    text.split(',')
        .map(str::trim)
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let parsed = pair.split_once(':').and_then(|(target, source)| {
                Some(LyricsFrom {
                    target: target.trim().parse().ok()?,
                    source: source.trim().parse().ok()?,
                })
            });
            parsed.ok_or_else(|| {
                ServiceError::invalid(
                    "Invalid lyrics choice",
                    format!("{pair:?} isn't target:source (two track numbers)"),
                )
            })
        })
        .collect()
}

fn refused(err: LyricsError) -> ServiceError {
    ServiceError::invalid("Invalid lyrics choice", err.to_string())
}

/// The pairs whose target is written (`kept`), checked against the song.
fn written(
    song: &Song,
    pairs: &[LyricsFrom],
    kept: impl Fn(usize) -> bool,
) -> Result<Vec<(usize, usize)>, ServiceError> {
    let total = song.tracks.len();
    if let Some(pair) = pairs
        .iter()
        .find(|pair| pair.target >= total || pair.source >= total)
    {
        return Err(refused(LyricsError::NoTrack(pair.target.max(pair.source))));
    }
    Ok(pairs
        .iter()
        .filter(|pair| kept(pair.target))
        .map(|pair| (pair.target, pair.source))
        .collect())
}

/// Apply `pairs` to `song` before it's written as `format` with the tracks
/// `keep` flags (by original index, before they're dropped). MIDI, PDF
/// and LilyPond exports use [`midi_song`] instead.
pub fn apply_to_song(
    song: &mut Song,
    pairs: &[LyricsFrom],
    keep: &[bool],
    format: ExportFormat,
) -> Result<LyricsNotice, ServiceError> {
    let mut notice = LyricsNotice::default();
    let kept = |index: usize| keep.get(index).copied().unwrap_or(false);
    let pairs = written(song, pairs, kept)?;
    if pairs.is_empty() {
        return Ok(notice);
    }
    match format {
        // MIDI, PDF and LilyPond take [`midi_song`]'s way.
        ExportFormat::Mscz | ExportFormat::Mid | ExportFormat::Pdf | ExportFormat::Ly => {
            notice.unsupported = true;
        }
        ExportFormat::Gpx => {
            for stats in project_tracks(song, &pairs).map_err(refused)? {
                notice.add(&stats);
            }
        }
        ExportFormat::Gp5 => {
            // The one lyric track: the first target whose source isn't
            // written; the others keep the file's.
            let taken = pairs.iter().copied().find(|&(_, source)| !kept(source));
            notice.kept_source = pairs.len() > usize::from(taken.is_some());
            if let Some(pair) = taken {
                for stats in project_tracks(song, &[pair]).map_err(refused)? {
                    notice.add(&stats);
                }
                notice.moved = song_lyrics_from_track(song, pair.0).map_err(refused)?;
            }
        }
    }
    Ok(notice)
}

/// A copy of `song` to write as MIDI (or PDF, or for LilyPond) with the tracks `picked`: `pairs`
/// applied, and the lyrics of a source whose target is picked taken off it
/// (unless it shows another track's itself), so each syllable sings once.
pub fn midi_song(
    song: &Song,
    pairs: &[LyricsFrom],
    picked: &[usize],
) -> Result<(Song, LyricsNotice), ServiceError> {
    let mut notice = LyricsNotice::default();
    let pairs = written(song, pairs, |index| picked.contains(&index))?;
    let mut song = song.clone();
    for stats in project_tracks(&mut song, &pairs).map_err(refused)? {
        notice.add(&stats);
    }
    for &(_, source) in &pairs {
        if !pairs.iter().any(|&(target, _)| target == source) {
            clear_track_lyrics(&mut song, source);
        }
    }
    Ok((song, notice))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::score_file::{encode, load_file_from_disk, session_from_bytes};
    use crate::service::track_info::track_has_lyrics;
    use std::path::Path;

    /// `Demo v5.gp5`: lyrics on track 3 (Melody), drums on track 5.
    const RHYTHM: usize = 0;
    const MELODY: usize = 2;
    const BASS: usize = 3;

    fn demo() -> Song {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        match load_file_from_disk(&path) {
            Ok(loaded) => loaded.song,
            Err(err) => panic!("Demo v5.gp5: {err}"),
        }
    }

    fn from(target: usize, source: usize) -> LyricsFrom {
        LyricsFrom { target, source }
    }

    fn all(count: usize) -> Vec<bool> {
        vec![true; count]
    }

    fn only(indices: &[usize], count: usize) -> Vec<bool> {
        (0..count).map(|index| indices.contains(&index)).collect()
    }

    /// Which tracks of `bytes` (a file named `name`) carry lyrics.
    fn singing(bytes: Vec<u8>, name: &str) -> Result<Vec<bool>, ServiceError> {
        let file = session_from_bytes(bytes.into(), name.to_owned())?;
        Ok((0..file.score.score.tracks.len())
            .map(|index| track_has_lyrics(&file.score.score, index))
            .collect())
    }

    #[test]
    fn pairs_parse_from_the_link() -> Result<(), ServiceError> {
        assert_eq!(parse_pairs("2:0, 3:0")?, vec![from(2, 0), from(3, 0)]);
        assert_eq!(parse_pairs("")?, Vec::new());
        assert!(matches!(
            parse_pairs("2-0"),
            Err(ServiceError::Invalid { .. })
        ));
        assert!(matches!(
            parse_pairs("a:1"),
            Err(ServiceError::Invalid { .. })
        ));
        Ok(())
    }

    #[test]
    fn a_gpx_gives_both_tracks_the_lyrics() -> Result<(), ServiceError> {
        let mut song = demo();
        let notice = apply_to_song(
            &mut song,
            &[from(RHYTHM, MELODY)],
            &all(5),
            ExportFormat::Gpx,
        )?;
        assert_eq!((notice.copied, notice.kept_source), (9, false));
        let tracks = singing(encode(&song, ExportFormat::Gpx)?, "out.gpx")?;
        assert_eq!(tracks, [true, false, true, false, false]);
        Ok(())
    }

    #[test]
    fn a_gp5_with_the_source_keeps_its_lyrics_there() -> Result<(), ServiceError> {
        let mut song = demo();
        let notice = apply_to_song(
            &mut song,
            &[from(RHYTHM, MELODY)],
            &all(5),
            ExportFormat::Gp5,
        )?;
        assert!(notice.kept_source);
        assert_eq!(notice.copied, 0);
        assert_eq!(song.lyrics, demo().lyrics);
        Ok(())
    }

    #[test]
    fn a_gp5_without_the_source_gives_the_target_the_lyrics() -> Result<(), ServiceError> {
        let mut song = demo();
        let keep = only(&[RHYTHM, BASS], 5);
        let notice = apply_to_song(&mut song, &[from(RHYTHM, MELODY)], &keep, ExportFormat::Gp5)?;
        assert_eq!(
            (notice.copied, notice.moved, notice.kept_source),
            (9, 0, false)
        );
        assert_eq!(song.lyrics.track_choice, 1);
        let bytes = encode(&song, ExportFormat::Gp5)?;
        let reread = session_from_bytes(bytes.into(), "out.gp5".to_owned())?;
        assert_eq!(reread.song.lyrics.track_choice, 1);
        assert!(track_has_lyrics(&reread.score.score, RHYTHM));
        Ok(())
    }

    #[test]
    fn a_dropped_target_is_left_alone() -> Result<(), ServiceError> {
        let mut song = demo();
        let keep = only(&[MELODY], 5);
        let notice = apply_to_song(&mut song, &[from(RHYTHM, MELODY)], &keep, ExportFormat::Gpx)?;
        assert_eq!(notice, LyricsNotice::default());
        assert!(song.tracks[RHYTHM].lyrics.is_empty());
        Ok(())
    }

    #[test]
    fn mscz_writes_none() -> Result<(), ServiceError> {
        let mut song = demo();
        let notice = apply_to_song(
            &mut song,
            &[from(RHYTHM, MELODY)],
            &all(5),
            ExportFormat::Mscz,
        )?;
        assert!(notice.unsupported);
        Ok(())
    }

    #[test]
    fn bad_choices_are_refused() {
        let mut song = demo();
        for pairs in [
            [from(9, MELODY)],
            [from(RHYTHM, 9)],
            [from(MELODY, MELODY)],
            [from(4, MELODY)],
        ] {
            let result = apply_to_song(&mut song, &pairs, &all(5), ExportFormat::Gpx);
            assert!(
                matches!(result, Err(ServiceError::Invalid { .. })),
                "{pairs:?}"
            );
        }
    }

    #[test]
    fn midi_sings_on_the_target_only() -> Result<(), ServiceError> {
        let song = demo();
        let (midi, notice) = midi_song(&song, &[from(RHYTHM, MELODY)], &[RHYTHM, MELODY])?;
        assert_eq!(notice.copied, 9);
        assert!(!midi.tracks[RHYTHM].lyrics.is_empty());
        assert!(midi.tracks[MELODY].lyrics.is_empty());
        // A target not picked: nothing changes.
        let (unchanged, notice) = midi_song(&song, &[from(RHYTHM, MELODY)], &[MELODY])?;
        assert_eq!(notice.copied, 0);
        assert_eq!(unchanged.lyrics, song.lyrics);
        Ok(())
    }

    #[test]
    fn a_source_shown_elsewhere_that_is_a_target_too_keeps_its_new_lyrics()
    -> Result<(), ServiceError> {
        let song = demo();
        // Melody → rhythm, rhythm → bass: the rhythm sings the melody's.
        let pairs = [from(RHYTHM, MELODY), from(BASS, RHYTHM)];
        let (midi, _) = midi_song(&song, &pairs, &[RHYTHM, MELODY, BASS])?;
        assert!(!midi.tracks[RHYTHM].lyrics.is_empty());
        assert!(midi.tracks[MELODY].lyrics.is_empty());
        // The rhythm's own (none) went to the bass.
        assert!(midi.tracks[BASS].lyrics.is_empty());
        Ok(())
    }
}
