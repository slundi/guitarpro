//! Lyrics written into an open score's file (Roadmap-web 22.5), through the
//! file edit pipeline (`file_edit`): the lyrics a track shows from another
//! (10.2) saved as its own, or a track's lyrics (one line or all) removed.
//!
//! The user's choices (2026-12-17):
//! - **GPX / GP**: the target gets the source's syllables; the source keeps
//!   its own.
//! - **GP4–5** keep one lyric track per file: the lyrics move to the target
//!   and the source loses them; the confirmation says so (and how many
//!   syllables on the target's rests move to its next note), the client
//!   offers a GPX copy instead.
//! - **MSCZ** and **GP3** are refused: our MuseScore writer writes no
//!   lyrics, GP3 has none.
//!
//! Saving is off unless the server runs with `--allow-edit`.

use std::path::Path;
use std::sync::Arc;

use guitarpro::Song;
use guitarpro::edit::lyrics::{
    LyricsError, project_tracks, remove_lyrics, song_lyrics_from_track, track_lyric_bars,
};
use serde::{Deserialize, Serialize};

use super::error::ServiceError;
use super::file_edit::{self, Accepted, EditCheck, EditSaved, Edited, FileEdit};
use super::metadata::MetadataService;
use super::score_file::LoadedFile;
use super::track_info::track_has_lyrics;

/// The formats that keep one lyric track per file.
fn one_lyric_track(ext: &str) -> bool {
    matches!(ext, "gp4" | "gp5")
}

/// Files written without lyrics: GP3 has none, our MuseScore writer
/// writes none.
fn refuse_without_lyrics(ext: &str) -> Result<(), ServiceError> {
    let detail = match ext {
        "gp3" => "Guitar Pro 3 files have no lyrics",
        "mscz" => "MuseScore files are written without lyrics",
        _ => return Ok(()),
    };
    Err(ServiceError::invalid(
        "Lyrics can't be saved in this file",
        detail,
    ))
}

fn refused(title: &str, err: LyricsError) -> ServiceError {
    ServiceError::invalid(title, err.to_string())
}

fn name(song: &Song, track: usize) -> String {
    song.tracks
        .get(track)
        .map(|track| track.name.trim().to_owned())
        .unwrap_or_default()
}

/// Whether `song`'s track has a syllable (on line `line`, or any): its own,
/// or the song's text sung on it (GP4–5).
fn has_lyrics(song: &Song, track: usize, line: Option<usize>) -> bool {
    track_lyric_bars(song, track)
        .iter()
        .flatten()
        .flat_map(|beat| beat.lyrics.iter().enumerate())
        .any(|(number, syllable)| {
            line.is_none_or(|line| line == number) && !syllable.trim().is_empty()
        })
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProjectRequest {
    /// The track that shows the lyrics (0-based).
    pub target: usize,
    /// The track whose lyrics it shows.
    pub source: usize,
    /// The other tracks' changes the user agreed to, from a check.
    #[serde(default)]
    pub accept: Accepted,
}

/// What saving a projection makes (in the check and the save).
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Projected {
    pub target: usize,
    pub source: usize,
    pub target_name: String,
    pub source_name: String,
    /// The target had lyrics of its own, replaced.
    pub replaced: bool,
    /// Syllables written on the target (merged ones included).
    pub copied: u32,
    /// Syllables joined to another on one target beat.
    pub merged: u32,
    /// Syllables in bars where the target has no beat.
    pub dropped: u32,
    /// GP4–5: the file keeps one lyric track, the source loses its lyrics.
    pub source_loses: bool,
    /// GP4–5: syllables on the target's rests, moved to its next note.
    pub moved: u32,
}

pub type ProjectSaved = EditSaved<Projected>;

struct ProjectEdit {
    target: usize,
    source: usize,
}

impl FileEdit for ProjectEdit {
    type Outcome = Projected;

    fn apply(&self, song: &mut Song, ext: &str) -> Result<Edited<Projected>, ServiceError> {
        refuse_without_lyrics(ext)?;
        let title = "Can't save these lyrics";
        if !has_lyrics(song, self.source, None) {
            return Err(refused(title, LyricsError::NoLyrics(self.source)));
        }
        let replaced = has_lyrics(song, self.target, None);
        let file_tracks = song.tracks.len();
        let stats = project_tracks(song, &[(self.target, self.source)])
            .map_err(|err| refused(title, err))?;
        let stats = stats.first().copied().unwrap_or_default();
        let mut outcome = Projected {
            target: self.target,
            source: self.source,
            target_name: name(song, self.target),
            source_name: name(song, self.source),
            replaced,
            copied: stats.copied,
            merged: stats.merged,
            dropped: stats.dropped,
            source_loses: false,
            moved: 0,
        };
        let mut changed = vec![self.target];
        if one_lyric_track(ext) {
            outcome.moved =
                song_lyrics_from_track(song, self.target).map_err(|err| refused(title, err))?;
            outcome.source_loses = true;
            changed.push(self.source);
        }
        Ok(Edited::keeping(outcome, file_tracks, song, &changed))
    }

    fn verify(&self, outcome: &Projected, reread: &LoadedFile) -> Result<(), String> {
        if !track_has_lyrics(&reread.score.score, outcome.target) {
            return Err(format!("{} read back without lyrics", outcome.target_name));
        }
        if outcome.source_loses && track_has_lyrics(&reread.score.score, outcome.source) {
            return Err(format!("{} read back with lyrics", outcome.source_name));
        }
        Ok(())
    }
}

/// What saving `target`'s shown lyrics into the session's file would do,
/// without writing.
pub async fn check_project(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: ProjectRequest,
) -> Result<EditCheck<Projected>, ServiceError> {
    let edit = ProjectEdit {
        target: request.target,
        source: request.source,
    };
    file_edit::check(metadata, root, file, edit).await
}

/// Save `target`'s shown lyrics into the session's file, written over it.
pub async fn save_project(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: ProjectRequest,
) -> Result<ProjectSaved, ServiceError> {
    let edit = ProjectEdit {
        target: request.target,
        source: request.source,
    };
    file_edit::save(metadata, root, file, request.accept, edit).await
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ClearRequest {
    pub track: usize,
    /// One line (0-based); all of them when absent.
    #[serde(default)]
    pub line: Option<usize>,
    /// The other tracks' changes the user agreed to, from a check.
    #[serde(default)]
    pub accept: Accepted,
}

/// What removing lyrics makes (in the check and the save).
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Cleared {
    pub track: usize,
    pub name: String,
    pub line: Option<usize>,
}

pub type ClearSaved = EditSaved<Cleared>;

struct ClearEdit {
    track: usize,
    line: Option<usize>,
}

impl FileEdit for ClearEdit {
    type Outcome = Cleared;

    fn apply(&self, song: &mut Song, ext: &str) -> Result<Edited<Cleared>, ServiceError> {
        refuse_without_lyrics(ext)?;
        remove_lyrics(song, self.track, self.line)
            .map_err(|err| refused("Can't remove these lyrics", err))?;
        let outcome = Cleared {
            track: self.track,
            name: name(song, self.track),
            line: self.line,
        };
        Ok(Edited::keeping(
            outcome,
            song.tracks.len(),
            song,
            &[self.track],
        ))
    }

    fn verify(&self, outcome: &Cleared, reread: &LoadedFile) -> Result<(), String> {
        if has_lyrics(&reread.song, outcome.track, outcome.line) {
            Err(format!("{} read back with these lyrics", outcome.name))
        } else {
            Ok(())
        }
    }
}

/// What removing a track's lyrics from the session's file would do,
/// without writing.
pub async fn check_clear(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: ClearRequest,
) -> Result<EditCheck<Cleared>, ServiceError> {
    let edit = ClearEdit {
        track: request.track,
        line: request.line,
    };
    file_edit::check(metadata, root, file, edit).await
}

/// Remove a track's lyrics from the session's file, written over it.
pub async fn save_clear(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: ClearRequest,
) -> Result<ClearSaved, ServiceError> {
    let edit = ClearEdit {
        track: request.track,
        line: request.line,
    };
    file_edit::save(metadata, root, file, request.accept, edit).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::edit_fixtures::{Setup, TestResult, setup, setup_written};
    use crate::service::score_file::load_file_from_disk;
    use guitarpro::edit::lyrics::line_text;

    /// `Demo v5.gp5`: lyrics on track 3 (Melody), drums on track 5.
    const RHYTHM: usize = 0;
    const BASS: usize = 3;
    const MELODY: usize = 2;
    const DRUMS: usize = 4;

    fn project(target: usize, source: usize) -> ProjectRequest {
        ProjectRequest {
            target,
            source,
            accept: Accepted::default(),
        }
    }

    fn clear(track: usize, line: Option<usize>) -> ClearRequest {
        ClearRequest {
            track,
            line,
            accept: Accepted::default(),
        }
    }

    /// What the check says changes on the other tracks, agreed to.
    fn agreed<T>(check: &EditCheck<T>) -> Accepted {
        Accepted {
            tracks: check.changed.iter().map(|change| change.track).collect(),
            timeline: check.timeline_changed,
        }
    }

    fn singing(setup: &Setup) -> TestResult<Vec<bool>> {
        let reread = load_file_from_disk(&setup.path)?;
        Ok((0..reread.song.tracks.len())
            .map(|track| track_has_lyrics(&reread.score.score, track))
            .collect())
    }

    fn is_invalid<T: std::fmt::Debug>(result: Result<T, ServiceError>) -> bool {
        matches!(result, Err(ServiceError::Invalid { .. }))
    }

    #[tokio::test]
    async fn each_format_saves_the_shown_lyrics() -> TestResult {
        for ext in ["gp4", "gp5", "gpx", "gp"] {
            let setup = setup_written(ext)?;
            let file = || Arc::clone(&setup.file);
            let check = check_project(
                &setup.metadata,
                &setup.root,
                file(),
                project(RHYTHM, MELODY),
            )
            .await?;
            let legacy = matches!(ext, "gp4" | "gp5");
            assert_eq!(check.outcome.source_loses, legacy, "{ext}");
            assert!(!check.outcome.replaced, "{ext}");
            assert!(check.outcome.copied > 0, "{ext}");
            assert_eq!(check.outcome.target_name, "Rhythm Guitar", "{ext}");
            let accept = agreed(&check);
            let saved = save_project(
                &setup.metadata,
                &setup.root,
                file(),
                ProjectRequest {
                    accept,
                    ..project(RHYTHM, MELODY)
                },
            )
            .await?;
            assert_eq!(saved.outcome, check.outcome, "{ext}");
            let mut expected = vec![false; 5];
            expected[RHYTHM] = true;
            expected[MELODY] = !legacy;
            assert_eq!(singing(&setup)?, expected, "{ext}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn gp5_lyrics_move_to_the_target() -> TestResult {
        let setup = setup("Demo v5.gp5")?;
        save_project(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            project(BASS, MELODY),
        )
        .await?;
        let reread = load_file_from_disk(&setup.path)?;
        assert_eq!(usize::from(reread.song.lyrics.track_choice), BASS + 1);
        Ok(())
    }

    #[tokio::test]
    async fn refusals() -> TestResult {
        let setup = setup("Demo v5.gp5")?;
        let file = || Arc::clone(&setup.file);
        let (metadata, root) = (&setup.metadata, &setup.root);
        // No lyrics on the source, drums, the same track, no such track.
        for (target, source) in [
            (MELODY, RHYTHM),
            (DRUMS, MELODY),
            (MELODY, MELODY),
            (9, MELODY),
        ] {
            let result = check_project(metadata, root, file(), project(target, source)).await;
            assert!(is_invalid(result), "{target} from {source}");
        }
        // No lyrics there, no such line.
        for (track, line) in [(RHYTHM, None), (MELODY, Some(3)), (9, None)] {
            let result = check_clear(metadata, root, file(), clear(track, line)).await;
            assert!(is_invalid(result), "{track} line {line:?}");
        }

        let mscz = setup_written("mscz")?;
        let file = Arc::clone(&mscz.file);
        let result = check_clear(&mscz.metadata, &mscz.root, file, clear(MELODY, None)).await;
        // Our MuseScore writer writes none: nothing to remove read back.
        assert!(is_invalid(result));
        let file = Arc::clone(&mscz.file);
        let result = ProjectEdit {
            target: RHYTHM,
            source: MELODY,
        }
        .apply(&mut file.song.clone(), "mscz");
        assert!(is_invalid(result));
        let result = ClearEdit {
            track: MELODY,
            line: None,
        }
        .apply(&mut setup.file.song.clone(), "mscz");
        assert!(is_invalid(result));
        Ok(())
    }

    #[tokio::test]
    async fn each_format_removes_all_lyrics() -> TestResult {
        for ext in ["gp4", "gp5", "gpx", "gp"] {
            let setup = setup_written(ext)?;
            let file = || Arc::clone(&setup.file);
            let check =
                check_clear(&setup.metadata, &setup.root, file(), clear(MELODY, None)).await?;
            assert_eq!(check.outcome.name, "Melody", "{ext}");
            let request = ClearRequest {
                accept: agreed(&check),
                ..clear(MELODY, None)
            };
            save_clear(&setup.metadata, &setup.root, file(), request).await?;
            assert_eq!(singing(&setup)?, vec![false; 5], "{ext}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn one_line_removed() -> TestResult {
        let setup = setup("test.gp")?;
        let file = || Arc::clone(&setup.file);
        let check = check_clear(&setup.metadata, &setup.root, file(), clear(0, Some(1))).await?;
        let request = ClearRequest {
            accept: agreed(&check),
            ..clear(0, Some(1))
        };
        save_clear(&setup.metadata, &setup.root, file(), request).await?;
        let reread = load_file_from_disk(&setup.path)?;
        let track = &reread.song.tracks[0];
        assert!(line_text(track, 1).is_none());
        for line in [0, 2] {
            assert_eq!(
                line_text(track, line).map(|text| text.text),
                line_text(&setup.file.song.tracks[0], line).map(|text| text.text),
                "line {line}"
            );
        }
        Ok(())
    }
}
