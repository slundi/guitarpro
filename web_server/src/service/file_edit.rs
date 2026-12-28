//! Writing an edit into the score file itself (Roadmap-web 22.0): the steps
//! every file edit shares (merge tracks, and later remove, reorder, lyrics,
//! chords).
//!
//! An edit changes a clone of the session's song ([`FileEdit::apply`]);
//! the song is written in the file's own format and **read back** before
//! anything touches the disk. The read back is checked twice: by the edit
//! itself ([`FileEdit::verify`]: its new track is there…), and by the
//! notation of every track the edit says it left alone, which must be the
//! same as before, bar by bar (`analysis::notation`). A writer that can't
//! keep everything of a file (some GP3 fingerings, some MuseScore voices)
//! changes such tracks anyway: a [`check`] lists them, the user confirms,
//! and the [`save`] refuses whatever the user didn't accept.
//!
//! A save needs `--allow-edit` and a file on disk that didn't change since
//! it was opened (409). It takes the edit lock, keeps the file's first
//! version as `<name>.bak`, replaces the file, then what the server knows
//! of it follows (index row, favorites, open sessions).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bytes::Bytes;
use guitarpro::Song;
use guitarpro::analysis::notation::{TrackDiff, timeline_hash, track_diff};
use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::io::gpx::{read_gp, read_gpx};
use serde::{Deserialize, Serialize};

use super::blocking;
use super::error::ServiceError;
use super::metadata::write::{backup_path, make_backup, replace_contents};
use super::metadata::{EDITING_OFF, MetadataService};
use super::paths::RootedPath;
use super::score_file::{ExportFormat, LoadedFile, encode, read_score_file, session_from_bytes};
use crate::store::userdata::UserLibrary;
use crate::store::userdata::track_remap::{
    DroppedRows, TrackUserData, remap_tracks, track_user_data,
};

/// Whether writing a file of extension `ext` again loses what our writers
/// don't keep (GP7 layout and assets, MuseScore styles).
pub fn rewrite_is_lossy(ext: &str) -> bool {
    matches!(ext, "gp" | "mscz")
}

/// `song` written in the format of extension `ext`.
pub fn encode_as(song: &Song, ext: &str) -> Result<Vec<u8>, ServiceError> {
    match ext {
        "gp3" | "gp4" | "gp5" => song
            .write(song.version.number, None)
            .map_err(|err| ServiceError::Encode(err.to_string())),
        "gp" => song
            .write_gp()
            .map_err(|err| ServiceError::Encode(err.to_string())),
        "gpx" => encode(song, ExportFormat::Gpx),
        "mscz" => encode(song, ExportFormat::Mscz),
        other => Err(ServiceError::UnsupportedFormat(other.to_owned())),
    }
}

/// What an edit made of the song.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edited<T> {
    pub outcome: T,
    /// For each track of the edited song, the file's track it is,
    /// untouched; `None` for one the edit made or changed. Untouched tracks
    /// are checked against the file read back.
    pub origins: Vec<Option<usize>>,
    /// The edit moved or removed tracks (22.1): for each of the file's
    /// tracks, its index after (`None`: removed). The user's data kept by
    /// track index follows it once the file is saved.
    pub remap: Option<Vec<Option<usize>>>,
    /// Bars (0-based) the edit rewrites in tracks it otherwise leaves alone,
    /// by the track's index after: the edit checks them itself, the rest of
    /// the track is checked against the file read back.
    pub edited_bars: BTreeMap<usize, BTreeSet<usize>>,
    /// The edit changes the bars' timeline (repeat barlines): the file read
    /// back is checked against the edited song's, not the file's.
    pub edits_timeline: bool,
}

impl<T> Edited<T> {
    /// The file's `file_tracks` tracks kept in place, untouched but for
    /// `changed`; the song's tracks after them are new.
    pub fn keeping(outcome: T, file_tracks: usize, song: &Song, changed: &[usize]) -> Self {
        let origins = (0..song.tracks.len())
            .map(|index| (index < file_tracks && !changed.contains(&index)).then_some(index))
            .collect();
        Self {
            outcome,
            origins,
            remap: None,
            edited_bars: BTreeMap::new(),
            edits_timeline: false,
        }
    }

    /// The file's tracks moved or removed as `remap` says (for each, its
    /// index after), untouched otherwise; the song's tracks no file track
    /// went to are new.
    pub fn moving(outcome: T, song: &Song, remap: Vec<Option<usize>>) -> Self {
        let mut origins = vec![None; song.tracks.len()];
        for (old, new) in remap.iter().enumerate() {
            if let Some(origin) = new.and_then(|new| origins.get_mut(new)) {
                *origin = Some(old);
            }
        }
        Self {
            outcome,
            origins,
            remap: Some(remap),
            edited_bars: BTreeMap::new(),
            edits_timeline: false,
        }
    }
}

/// One edit of a file.
pub trait FileEdit: Send + 'static {
    /// What the client is told (flattened into the check and the save).
    type Outcome: Serialize + Send + 'static;

    /// Change `song` (a clone of the session's, from a file of extension
    /// `ext`).
    fn apply(&self, song: &mut Song, ext: &str) -> Result<Edited<Self::Outcome>, ServiceError>;

    /// What the edit expects of the file read back, besides untouched
    /// tracks being the same; the reason when it isn't so.
    fn verify(&self, _outcome: &Self::Outcome, _reread: &LoadedFile) -> Result<(), String> {
        Ok(())
    }
}

/// Bars `first..=last`, 0-based.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarRange {
    pub first: u32,
    pub last: u32,
}

/// A track the edit leaves alone that the file's rewrite changes anyway.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct TrackChange {
    /// Its index in the file as it is.
    pub track: usize,
    pub name: String,
    /// Its tuning, capo or kind of instrument.
    pub setup: bool,
    pub bars: Vec<BarRange>,
    pub lyrics: bool,
}

/// What a save would do, from a trial run of the edit.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct EditCheck<T> {
    #[serde(flatten)]
    pub outcome: T,
    /// The file's extension, written again in that format.
    pub format: String,
    /// Writing it again loses layout, assets or styles.
    pub lossy: bool,
    /// A `.bak` would be made (the file's first edit).
    pub backup: bool,
    /// Tracks the edit leaves alone that change all the same.
    pub changed: Vec<TrackChange>,
    /// Bars, time or key signatures, tempos, markers or repeats change.
    pub timeline_changed: bool,
    /// What the user keeps on the tracks the edit removes, deleted by the
    /// save (tracks with none left out).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed_data: Vec<RemovedTrackData>,
}

/// What the user keeps on a track the edit removes.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct RemovedTrackData {
    pub name: String,
    #[serde(flatten)]
    pub data: TrackUserData,
}

/// The changes of a [`check`] the user agreed to.
#[derive(Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Accepted {
    /// Indexes of [`TrackChange::track`].
    #[serde(default)]
    pub tracks: Vec<usize>,
    #[serde(default)]
    pub timeline: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct EditSaved<T> {
    #[serde(flatten)]
    pub outcome: T,
    /// A `.bak` was made (the file's first edit).
    pub backup: bool,
    /// The user's data deleted with removed tracks.
    #[serde(skip_serializing_if = "DroppedRows::is_empty")]
    pub dropped: DroppedRows,
    /// What the server couldn't bring up to date (the file is saved).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// The file an edit is written to: editing on, a file on disk.
fn target_path(
    metadata: &MetadataService,
    root: &Path,
    file: &LoadedFile,
) -> Result<PathBuf, ServiceError> {
    if !metadata.allow_edit() {
        return Err(ServiceError::Forbidden(EDITING_OFF.to_owned()));
    }
    let Some(source) = &file.source_path else {
        return Err(ServiceError::invalid(
            "Not a file on disk",
            "An uploaded score has no file to write to: download it instead",
        ));
    };
    Ok(RootedPath::score_file(root, source)?.into_path_buf())
}

/// A trial run: the edit applied, written, read back and checked.
struct Trial<T> {
    outcome: T,
    data: Vec<u8>,
    on_disk: Vec<u8>,
    changed: Vec<TrackChange>,
    timeline_changed: bool,
    /// The edit's track remap, with the tracks' names after.
    remap: Option<Remap>,
}

/// Where the file's tracks went (22.1), and the names of the tracks after.
struct Remap {
    tracks: Vec<Option<usize>>,
    names: Vec<String>,
}

impl Remap {
    /// The file's tracks the edit removes.
    fn removed(&self) -> Vec<usize> {
        self.tracks
            .iter()
            .enumerate()
            .filter_map(|(old, new)| new.is_none().then_some(old))
            .collect()
    }
}

/// What the user keeps on the tracks of `file` that `remap` removes.
fn removed_data(
    userdata: Option<&UserLibrary>,
    path: &Path,
    file: &LoadedFile,
    remap: &Remap,
) -> Result<Vec<RemovedTrackData>, ServiceError> {
    let removed = remap.removed();
    let (Some(userdata), false, Some(path)) = (userdata, removed.is_empty(), path.to_str()) else {
        return Ok(Vec::new());
    };
    let found = userdata
        .connect()
        .and_then(|conn| track_user_data(&conn, path, &removed))
        .map_err(|err| {
            ServiceError::Internal(format!("reading the tracks' user data failed: {err}"))
        })?;
    Ok(found
        .into_iter()
        .map(|data| RemovedTrackData {
            name: track_name(&file.song, data.track),
            data,
        })
        .collect())
}

/// The user's data on the file at `path` follows its tracks; what was
/// deleted, else a warning.
fn follow_tracks(
    userdata: Option<&UserLibrary>,
    path: &Path,
    remap: &Remap,
) -> Result<DroppedRows, String> {
    let (Some(userdata), Some(path)) = (userdata, path.to_str()) else {
        return Ok(DroppedRows::default());
    };
    userdata
        .connect()
        .and_then(|mut conn| remap_tracks(&mut conn, path, &remap.tracks, &remap.names))
        .map_err(|err| {
            format!("The licks, setups and players of the tracks weren't updated: {err}")
        })
}

/// Consecutive bars as ranges.
pub(crate) fn bar_ranges(bars: &[u32]) -> Vec<BarRange> {
    let mut ranges: Vec<BarRange> = Vec::new();
    for &bar in bars {
        match ranges.last_mut() {
            Some(range) if range.last + 1 == bar => range.last = bar,
            _ => ranges.push(BarRange {
                first: bar,
                last: bar,
            }),
        }
    }
    ranges
}

fn track_name(song: &Song, index: usize) -> String {
    song.tracks
        .get(index)
        .map(|track| track.name.trim())
        .filter(|name| !name.is_empty())
        .map_or_else(|| format!("Track {}", index + 1), str::to_owned)
}

/// The untouched tracks of `origins` that read back with another notation
/// than the session's song has.
fn changed_tracks(
    file: &LoadedFile,
    origins: &[Option<usize>],
    edited_bars: &BTreeMap<usize, BTreeSet<usize>>,
    edited_timeline: Option<&Song>,
    reread: &LoadedFile,
) -> (Vec<TrackChange>, bool) {
    // The session's song as the edit sees it: what its writer can say of
    // it, not what the file's reader made of the file (an MSCZ goes through
    // the song on its way to the writer).
    let before = legacy_song_to_loaded_score(&file.song).score;
    let after = &reread.score.score;
    let mut changed: Vec<TrackChange> = origins
        .iter()
        .enumerate()
        .filter_map(|(new, old)| Some((new, (*old)?)))
        .filter_map(|(new, old)| {
            let mut diff = match (before.tracks.get(old), after.tracks.get(new)) {
                (Some(was), Some(is)) => track_diff(&before, was, after, is),
                _ => TrackDiff {
                    setup: true,
                    ..TrackDiff::default()
                },
            };
            if let Some(edited) = edited_bars.get(&new) {
                diff.bars.retain(|&bar| !edited.contains(&(bar as usize)));
            }
            (!diff.is_empty()).then(|| TrackChange {
                track: old,
                name: track_name(&file.song, old),
                setup: diff.setup,
                bars: bar_ranges(&diff.bars),
                lyrics: diff.lyrics,
            })
        })
        .collect();
    changed.sort_by_key(|change| change.track);
    let timeline = edited_timeline.map_or_else(
        || timeline_hash(&before),
        |song| timeline_hash(&legacy_song_to_loaded_score(song).score),
    );
    (changed, timeline != timeline_hash(after))
}

/// Whether `file` has a track of several staves, which the song keeps only
/// the first of: written from it, the others would be gone, and the check of
/// untouched tracks (song against song) wouldn't see it.
fn has_several_staves(file: &LoadedFile) -> Result<bool, ServiceError> {
    let gpif = match file.ext.as_str() {
        "gp" => read_gp(&file.bytes),
        "gpx" => read_gpx(&file.bytes),
        // Its score is read from the file, not from the song.
        "mscz" => {
            let tracks = &file.score.score.tracks;
            return Ok(tracks.iter().any(|track| track.staves.len() > 1));
        }
        _ => return Ok(false),
    };
    let gpif = gpif.map_err(|err| ServiceError::Parse(err.to_string()))?;
    Ok(gpif.has_several_staves())
}

fn trial<E: FileEdit>(
    file: &LoadedFile,
    path: &Path,
    edit: &E,
) -> Result<Trial<E::Outcome>, ServiceError> {
    let (_, on_disk) = read_score_file(path)?;
    if on_disk != file.bytes {
        return Err(ServiceError::Conflict(format!(
            "{} changed on disk since it was opened: reload it",
            path.display()
        )));
    }
    if has_several_staves(file)? {
        return Err(ServiceError::invalid(
            "This file can't be written",
            "A track has two staves (a piano, for example), and only the first would be kept",
        ));
    }
    let mut song = file.song.clone();
    let edited = edit.apply(&mut song, &file.ext)?;
    if edited.origins.len() != song.tracks.len() {
        return Err(ServiceError::Internal(format!(
            "the edit tells of {} tracks, the song has {}",
            edited.origins.len(),
            song.tracks.len()
        )));
    }
    let remap = match edited.remap {
        Some(tracks) if tracks.len() != file.song.tracks.len() => {
            return Err(ServiceError::Internal(format!(
                "the edit moves {} tracks, the file has {}",
                tracks.len(),
                file.song.tracks.len()
            )));
        }
        Some(tracks) => Some(Remap {
            tracks,
            names: (0..song.tracks.len())
                .map(|index| song.tracks[index].name.trim().to_owned())
                .collect(),
        }),
        None => None,
    };
    let data = encode_as(&song, &file.ext)?;
    // Never write a file that doesn't read back as edited.
    let reread = session_from_bytes(Bytes::from(data.clone()), file.file_name.clone())
        .map_err(|err| ServiceError::Encode(format!("the edited file doesn't read back: {err}")))?;
    if reread.song.tracks.len() != song.tracks.len() {
        return Err(ServiceError::Encode(format!(
            "the edited file reads back with {} tracks instead of {}",
            reread.song.tracks.len(),
            song.tracks.len()
        )));
    }
    edit.verify(&edited.outcome, &reread).map_err(|reason| {
        ServiceError::Encode(format!("the edited file reads back wrong: {reason}"))
    })?;
    let (changed, timeline_changed) = changed_tracks(
        file,
        &edited.origins,
        &edited.edited_bars,
        edited.edits_timeline.then_some(&song),
        &reread,
    );
    Ok(Trial {
        outcome: edited.outcome,
        data,
        on_disk: on_disk.to_vec(),
        changed,
        timeline_changed,
        remap,
    })
}

/// What saving `edit` would do, without writing anything.
pub async fn check<E: FileEdit>(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    edit: E,
) -> Result<EditCheck<E::Outcome>, ServiceError> {
    let path = target_path(metadata, root, &file)?;
    let userdata = metadata.userdata();
    blocking(move || {
        let trial = trial(&file, &path, &edit)?;
        let removed_data = match &trial.remap {
            Some(remap) => removed_data(userdata.as_deref(), &path, &file, remap)?,
            None => Vec::new(),
        };
        Ok(EditCheck {
            outcome: trial.outcome,
            format: file.ext.clone(),
            lossy: rewrite_is_lossy(&file.ext),
            backup: !backup_path(&path).exists(),
            changed: trial.changed,
            timeline_changed: trial.timeline_changed,
            removed_data,
        })
    })
    .await
}

/// What of `trial` the user didn't agree to, as a refusal.
fn unaccepted<T>(trial: &Trial<T>, accepted: &Accepted) -> Option<ServiceError> {
    let names: Vec<&str> = trial
        .changed
        .iter()
        .filter(|change| !accepted.tracks.contains(&change.track))
        .map(|change| change.name.as_str())
        .collect();
    let timeline = trial.timeline_changed && !accepted.timeline;
    if names.is_empty() && !timeline {
        return None;
    }
    let mut what = names.join(", ");
    if timeline {
        if !what.is_empty() {
            what.push_str(", ");
        }
        what.push_str("the bars' timeline");
    }
    Some(ServiceError::invalid(
        "Other tracks would change",
        format!("Writing the file again would also change: {what}. Check the edit again"),
    ))
}

/// Write `edit` into the session's file, over it.
pub async fn save<E: FileEdit>(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    accepted: Accepted,
    edit: E,
) -> Result<EditSaved<E::Outcome>, ServiceError> {
    let path = target_path(metadata, root, &file)?;
    // One change to files at a time (metadata edits, moves, file edits).
    let _one_at_a_time = metadata.edit_lock().await;
    let target = path.clone();
    let saved = blocking(move || {
        let trial = trial(&file, &target, &edit)?;
        if let Some(refused) = unaccepted(&trial, &accepted) {
            return Err(refused);
        }
        let failed = |err: std::io::Error| {
            ServiceError::Internal(format!("writing {} failed: {err}", target.display()))
        };
        let backup = make_backup(&target, &trial.on_disk).map_err(failed)?;
        replace_contents(&target, &trial.data).map_err(failed)?;
        Ok((
            EditSaved {
                outcome: trial.outcome,
                backup,
                dropped: DroppedRows::default(),
                warnings: Vec::new(),
            },
            trial.remap,
        ))
    })
    .await?;
    let (saved, remap) = saved;
    let mut warnings = metadata.follow_move(path.clone(), path.clone()).await;
    let mut dropped = DroppedRows::default();
    if let Some(remap) = remap {
        let userdata = metadata.userdata();
        let followed =
            blocking(move || Ok(follow_tracks(userdata.as_deref(), &path, &remap))).await?;
        match followed {
            Ok(rows) => dropped = rows,
            Err(warning) => warnings.push(warning),
        }
    }
    Ok(EditSaved {
        dropped,
        warnings,
        ..saved
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::metadata::MetadataResources;
    use crate::service::musicbrainz::{MusicBrainzConfig, MusicBrainzService};
    use crate::service::score_file::load_file_from_disk;
    use crate::service::sessions::SessionStore;
    use crate::service::settings::SettingsService;
    use guitarpro::model::legacy::enums::BeatStatus;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name)
    }

    /// A copy of `name` in a temporary root.
    struct Setup {
        _dir: tempfile::TempDir,
        root: PathBuf,
        path: PathBuf,
        file: Arc<LoadedFile>,
        metadata: MetadataService,
    }

    fn setup(name: &str, allow_edit: bool) -> Result<Setup, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let path = root.join(name);
        std::fs::copy(fixture(name), &path)?;
        let file = Arc::new(load_file_from_disk(&path)?.with_source_path(path.clone()));
        let metadata = MetadataService::new(MetadataResources {
            allow_edit,
            root: root.clone(),
            sessions: Arc::new(SessionStore::default()),
            index: None,
            userdata: None,
            musicbrainz_db: None,
            musicbrainz: Arc::new(MusicBrainzService::new(
                None,
                None,
                None,
                root.clone(),
                MusicBrainzConfig::default(),
            )),
            settings: Arc::new(SettingsService::new(None)),
        });
        Ok(Setup {
            _dir: dir,
            root,
            path,
            file,
            metadata,
        })
    }

    /// Renames a track (left out of the notation: nothing else changes),
    /// and, when asked, turns the notes of some bars of another track into
    /// rests behind the check's back.
    struct Rename {
        track: usize,
        /// `(track, bars)` silenced, while the edit says it left them alone.
        sneak: Option<(usize, Vec<usize>)>,
    }

    impl FileEdit for Rename {
        type Outcome = String;

        fn apply(&self, song: &mut Song, _ext: &str) -> Result<Edited<String>, ServiceError> {
            let track = song
                .tracks
                .get_mut(self.track)
                .ok_or_else(|| ServiceError::invalid("No track", "none"))?;
            track.name = "Renamed".to_owned();
            if let Some((other, bars)) = &self.sneak {
                for &bar in bars {
                    for beat in song.tracks[*other].measures[bar]
                        .voices
                        .iter_mut()
                        .flat_map(|voice| voice.beats.iter_mut())
                    {
                        beat.status = BeatStatus::Rest;
                        beat.notes.clear();
                    }
                }
            }
            Ok(Edited::keeping(
                "Renamed".to_owned(),
                song.tracks.len(),
                song,
                &[self.track],
            ))
        }

        fn verify(&self, outcome: &String, reread: &LoadedFile) -> Result<(), String> {
            (reread.song.tracks.get(self.track).map(|track| &track.name) == Some(outcome))
                .then_some(())
                .ok_or_else(|| "the name didn't stick".to_owned())
        }
    }

    fn rename(track: usize) -> Rename {
        Rename { track, sneak: None }
    }

    #[test]
    fn consecutive_bars_make_one_range() {
        assert_eq!(
            bar_ranges(&[0, 1, 2, 5, 7, 8]),
            [
                BarRange { first: 0, last: 2 },
                BarRange { first: 5, last: 5 },
                BarRange { first: 7, last: 8 }
            ]
        );
        assert!(bar_ranges(&[]).is_empty());
    }

    #[test]
    fn origins_keep_every_track_but_the_changed_ones() {
        let song = Song {
            tracks: vec![Default::default(); 4],
            ..Song::default()
        };
        // Three in the file, the fourth added.
        let edited = Edited::keeping((), 3, &song, &[1]);
        assert_eq!(edited.origins, [Some(0), None, Some(2), None]);
        assert_eq!(edited.remap, None);
    }

    #[test]
    fn origins_of_moved_tracks_point_back() {
        let song = Song {
            tracks: vec![Default::default(); 3],
            ..Song::default()
        };
        // Four in the file: the second removed, the last moved first.
        let remap = vec![Some(1), None, Some(2), Some(0)];
        let edited = Edited::moving((), &song, remap.clone());
        assert_eq!(edited.origins, [Some(3), Some(0), Some(2)]);
        assert_eq!(edited.remap, Some(remap));
    }

    #[tokio::test]
    async fn a_check_writes_nothing_and_tells_what_a_save_does()
    -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup("Demo v5.gp5", true)?;
        let original = std::fs::read(&setup.path)?;
        let check = check(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            rename(1),
        )
        .await?;
        assert_eq!(check.outcome, "Renamed");
        assert_eq!(
            (check.format.as_str(), check.lossy, check.backup),
            ("gp5", false, true)
        );
        assert!(
            check.changed.is_empty() && !check.timeline_changed,
            "{check:?}"
        );
        assert_eq!(std::fs::read(&setup.path)?, original);
        assert!(!backup_path(&setup.path).exists());

        let saved = save(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            Accepted::default(),
            rename(1),
        )
        .await?;
        assert!(saved.backup);
        assert_eq!(std::fs::read(backup_path(&setup.path))?, original);
        assert_eq!(
            load_file_from_disk(&setup.path)?.song.tracks[1].name,
            "Renamed"
        );
        Ok(())
    }

    #[tokio::test]
    async fn an_untouched_track_that_changes_is_shown_and_must_be_accepted()
    -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup("Demo v5.gp5", true)?;
        let sneaky = || Rename {
            track: 1,
            sneak: Some((0, vec![3, 4, 6])),
        };
        let check = check(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            sneaky(),
        )
        .await?;
        assert_eq!(check.changed.len(), 1, "{check:?}");
        let change = &check.changed[0];
        assert_eq!(
            (change.track, change.setup, change.lyrics),
            (0, false, false)
        );
        assert_eq!(
            change.bars,
            [
                BarRange { first: 3, last: 4 },
                BarRange { first: 6, last: 6 }
            ]
        );
        assert_eq!(change.name, setup.file.song.tracks[0].name.trim());

        let original = std::fs::read(&setup.path)?;
        let refused = save(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            Accepted::default(),
            sneaky(),
        )
        .await;
        assert!(
            matches!(refused, Err(ServiceError::Invalid { .. })),
            "{refused:?}"
        );
        assert_eq!(std::fs::read(&setup.path)?, original);

        let accepted = Accepted {
            tracks: vec![0],
            timeline: false,
        };
        save(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            accepted,
            sneaky(),
        )
        .await?;
        assert_ne!(std::fs::read(&setup.path)?, original);
        Ok(())
    }

    #[tokio::test]
    async fn the_edit_s_own_check_stops_a_save() -> Result<(), Box<dyn std::error::Error>> {
        struct Lies;
        impl FileEdit for Lies {
            type Outcome = ();
            fn apply(&self, song: &mut Song, _ext: &str) -> Result<Edited<()>, ServiceError> {
                Ok(Edited::keeping((), song.tracks.len(), song, &[]))
            }
            fn verify(&self, _outcome: &(), _reread: &LoadedFile) -> Result<(), String> {
                Err("no".to_owned())
            }
        }
        let setup = setup("Demo v5.gp5", true)?;
        let result = save(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            Accepted::default(),
            Lies,
        )
        .await;
        assert!(matches!(result, Err(ServiceError::Encode(_))), "{result:?}");
        assert!(!backup_path(&setup.path).exists());
        Ok(())
    }

    #[tokio::test]
    async fn refused_without_editing_an_unchanged_file_or_a_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let off = setup("Demo v5.gp5", false)?;
        let result = check(&off.metadata, &off.root, Arc::clone(&off.file), rename(0)).await;
        assert!(matches!(result, Err(ServiceError::Forbidden(_))));

        let changed = setup("Demo v5.gp5", true)?;
        std::fs::write(&changed.path, b"changed")?;
        let result = check(
            &changed.metadata,
            &changed.root,
            Arc::clone(&changed.file),
            rename(0),
        )
        .await;
        assert!(
            matches!(result, Err(ServiceError::Conflict(_))),
            "{result:?}"
        );

        let upload = setup("Demo v5.gp5", true)?;
        let bytes = std::fs::read(&upload.path)?;
        let file = Arc::new(session_from_bytes(bytes.into(), "Demo v5.gp5".to_owned())?);
        let result = check(&upload.metadata, &upload.root, file, rename(0)).await;
        assert!(matches!(result, Err(ServiceError::Invalid { .. })));
        Ok(())
    }

    /// Every format, a rename of the first track: the others come back the
    /// same (the fixtures a plain rewrite keeps whole).
    #[tokio::test]
    async fn each_format_rewrites_untouched_tracks_unchanged()
    -> Result<(), Box<dyn std::error::Error>> {
        for name in [
            "Chords.gp3",
            "Effects.gp4",
            "Demo v5.gp5",
            "directions.gpx",
            "fret-diagram_2instruments.gp",
        ] {
            let setup = setup(name, true)?;
            let check = check(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                rename(0),
            )
            .await?;
            assert!(
                check.changed.is_empty() && !check.timeline_changed,
                "{name}: {check:?}"
            );
            assert_eq!(check.lossy, name.ends_with(".gp"), "{name}");
        }
        Ok(())
    }

    #[test]
    fn lossy_formats() {
        assert!(rewrite_is_lossy("gp") && rewrite_is_lossy("mscz"));
        assert!(!rewrite_is_lossy("gp5") && !rewrite_is_lossy("gpx"));
    }
}
