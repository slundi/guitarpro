//! Merging two tracks of an open score into a new one written into the
//! file (Roadmap-web Part 13 › Merge tracks; the merge itself is
//! `guitarpro::edit::merge_tracks`).
//!
//! The preview reads the session: what each bar of the two tracks holds. A
//! save merges the session's song, writes it in the file's own format over
//! the file (its first version kept as `<name>.bak`, as metadata edits do),
//! then what the server knows of the file follows (index row, favorites,
//! open sessions). A file changed on disk since it was opened is refused.
//! Unlike a metadata edit the whole file is written again: a GP7 (`.gp`) or
//! MuseScore file loses what the writers don't keep (layout, assets,
//! styles), which the preview tells (`lossy`) so the client can warn.
//!
//! Off unless the server runs with `--allow-edit`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use bytes::Bytes;
use guitarpro::Song;
use guitarpro::edit::merge_tracks::{BarTake, MergeError, MergeRequest, merge_tracks, plan_merge};
use serde::{Deserialize, Serialize};

use super::blocking;
use super::error::ServiceError;
use super::metadata::write::{make_backup, replace_contents};
use super::metadata::{EDITING_OFF, MetadataService};
use super::paths::RootedPath;
use super::score_file::{ExportFormat, LoadedFile, encode, read_score_file, session_from_bytes};

/// Longest name the new track may have.
const MAX_NAME_CHARS: usize = 100;
/// GP3–5 store a track name in 40 bytes.
const LEGACY_NAME_CHARS: usize = 40;

/// The most voices a bar holds in a file of extension `ext` (as written by
/// this server's writers).
pub fn voice_limit(ext: &str) -> usize {
    match ext {
        "gp3" | "gp4" => 1,
        "gp5" => 2,
        _ => 4,
    }
}

/// Whether writing a file of extension `ext` again loses what our writers
/// don't keep (GP7 layout and assets, MuseScore styles).
pub fn rewrite_is_lossy(ext: &str) -> bool {
    matches!(ext, "gp" | "mscz")
}

/// One bar of the preview.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewBar {
    pub first: bool,
    pub second: bool,
    /// Both tracks fit as voices of one bar (the format's limit).
    pub both_fit: bool,
    /// The second track's notes no string of the first's instrument plays.
    pub out_of_range: u16,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct MergePreview {
    pub bars: Vec<PreviewBar>,
    /// The second track's notes move to the first track's strings.
    pub refret: bool,
    pub voice_limit: usize,
    /// The file's extension, written again in that format.
    pub format: String,
    /// Writing it again loses layout, assets or styles.
    pub lossy: bool,
    /// The new track's name unless one is given.
    pub name: String,
}

/// A bar's take, as the client sends it.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Take {
    First,
    Second,
    Both,
}

impl From<Take> for BarTake {
    fn from(take: Take) -> Self {
        match take {
            Take::First => BarTake::First,
            Take::Second => BarTake::Second,
            Take::Both => BarTake::Both,
        }
    }
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BarChoice {
    /// 0-based.
    pub bar: usize,
    pub take: Take,
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SaveMerge {
    /// 0-based track indexes: the first's instrument is the new track's.
    pub first: usize,
    pub second: usize,
    /// The bars that don't take their default (the first track where both
    /// play).
    #[serde(default)]
    pub takes: Vec<BarChoice>,
    /// Blank: "First + Second".
    #[serde(default)]
    pub name: String,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct MergeSaved {
    /// The new track's index (the file's last track).
    pub track: usize,
    /// Its name as saved.
    pub name: String,
    pub dropped_notes: usize,
    pub untied_notes: usize,
    /// It shares the first track's MIDI channel (none was free).
    pub shared_channel: bool,
    /// A `.bak` was made (the file's first edit).
    pub backup: bool,
    /// What the server couldn't bring up to date (the file is saved).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

fn refused(err: MergeError) -> ServiceError {
    ServiceError::invalid("Can't merge these tracks", err.to_string())
}

fn track_name(song: &Song, index: usize) -> String {
    song.tracks
        .get(index)
        .map(|track| track.name.trim())
        .filter(|name| !name.is_empty())
        .map_or_else(|| format!("Track {}", index + 1), str::to_owned)
}

/// "Lead + Solo".
fn default_name(song: &Song, first: usize, second: usize) -> String {
    format!("{} + {}", track_name(song, first), track_name(song, second))
}

/// The new track's name: `wanted` (else the default), one line, as long as
/// the format stores.
fn checked_name(
    song: &Song,
    ext: &str,
    first: usize,
    second: usize,
    wanted: &str,
) -> Result<String, ServiceError> {
    let wanted = wanted.trim();
    if wanted.chars().any(char::is_control) {
        return Err(ServiceError::invalid(
            "Invalid name",
            "A track name can't hold line breaks or control characters",
        ));
    }
    if wanted.chars().count() > MAX_NAME_CHARS {
        return Err(ServiceError::invalid(
            "Name too long",
            format!("A track name holds at most {MAX_NAME_CHARS} characters"),
        ));
    }
    let name = if wanted.is_empty() {
        default_name(song, first, second)
    } else {
        wanted.to_owned()
    };
    Ok(if voice_limit(ext) <= 2 {
        name.chars().take(LEGACY_NAME_CHARS).collect()
    } else {
        name
    })
}

/// What each bar of tracks `first` and `second` of the session holds.
pub async fn preview(
    file: Arc<LoadedFile>,
    first: usize,
    second: usize,
) -> Result<MergePreview, ServiceError> {
    blocking(move || {
        let limit = voice_limit(&file.ext);
        let plan = plan_merge(&file.song, first, second, limit).map_err(refused)?;
        Ok(MergePreview {
            bars: plan
                .bars
                .iter()
                .map(|bar| PreviewBar {
                    first: bar.first_plays,
                    second: bar.second_plays,
                    both_fit: bar.both_fit,
                    out_of_range: bar.out_of_range,
                })
                .collect(),
            refret: plan.refret,
            voice_limit: limit,
            format: file.ext.clone(),
            lossy: rewrite_is_lossy(&file.ext),
            name: checked_name(&file.song, &file.ext, first, second, "")?,
        })
    })
    .await
}

/// `song` written in the format of extension `ext`.
fn encode_as(song: &Song, ext: &str) -> Result<Vec<u8>, ServiceError> {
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

/// Merge tracks of the session's file and write it over the file.
pub async fn save(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: SaveMerge,
) -> Result<MergeSaved, ServiceError> {
    if !metadata.allow_edit() {
        return Err(ServiceError::Forbidden(EDITING_OFF.to_owned()));
    }
    let Some(source) = file.source_path.clone() else {
        return Err(ServiceError::invalid(
            "Not a file on disk",
            "An uploaded score has no file to write to: download it instead",
        ));
    };
    let path = RootedPath::score_file(root, &source)?.into_path_buf();
    let mut takes = BTreeMap::new();
    for choice in &request.takes {
        if takes
            .insert(choice.bar, BarTake::from(choice.take))
            .is_some()
        {
            return Err(ServiceError::invalid(
                "Bar chosen twice",
                format!("Bar {} has two takes", choice.bar + 1),
            ));
        }
    }

    // One change to files at a time (metadata edits, moves, merges).
    let _one_at_a_time = metadata.edit_lock().await;
    let target = path.clone();
    let saved = blocking(move || {
        let (_, on_disk) = read_score_file(&target)?;
        if on_disk != file.bytes {
            return Err(ServiceError::Conflict(format!(
                "{} changed on disk since it was opened: reload it",
                target.display()
            )));
        }
        let name = checked_name(
            &file.song,
            &file.ext,
            request.first,
            request.second,
            &request.name,
        )?;
        let mut song = file.song.clone();
        let merge = MergeRequest {
            first: request.first,
            second: request.second,
            takes,
            name: name.clone(),
            voice_limit: voice_limit(&file.ext),
        };
        let outcome = merge_tracks(&mut song, &merge).map_err(refused)?;
        let data = encode_as(&song, &file.ext)?;
        // Never write a file that doesn't read back with its new track.
        let reread = session_from_bytes(Bytes::from(data.clone()), file.file_name.clone())
            .map_err(|err| {
                ServiceError::Encode(format!("the merged file doesn't read back: {err}"))
            })?;
        if reread.song.tracks.len() != song.tracks.len() {
            return Err(ServiceError::Encode(format!(
                "the merged file reads back with {} tracks instead of {}",
                reread.song.tracks.len(),
                song.tracks.len()
            )));
        }
        let failed = |err: std::io::Error| {
            ServiceError::Internal(format!("writing {} failed: {err}", target.display()))
        };
        let backup = make_backup(&target, &on_disk).map_err(failed)?;
        replace_contents(&target, &data).map_err(failed)?;
        Ok(MergeSaved {
            track: outcome.track,
            name,
            dropped_notes: outcome.dropped_notes,
            untied_notes: outcome.untied_notes,
            shared_channel: outcome.shared_channel,
            backup,
            warnings: Vec::new(),
        })
    })
    .await?;
    let warnings = metadata.follow_move(path.clone(), path).await;
    Ok(MergeSaved { warnings, ..saved })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::metadata::MetadataResources;
    use crate::service::metadata::write::backup_path;
    use crate::service::musicbrainz::{MusicBrainzConfig, MusicBrainzService};
    use crate::service::score_file::load_file_from_disk;
    use crate::service::sessions::SessionStore;
    use crate::service::settings::SettingsService;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name)
    }

    /// A copy of `name` in a temporary root, opened as a session there.
    struct Setup {
        _dir: tempfile::TempDir,
        root: PathBuf,
        path: PathBuf,
        sessions: Arc<SessionStore>,
        id: Uuid,
    }

    async fn setup(name: &str) -> Result<Setup, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let path = root.join(name);
        std::fs::copy(fixture(name), &path)?;
        let sessions = Arc::new(SessionStore::default());
        let id = Uuid::new_v4();
        sessions
            .insert(
                id,
                load_file_from_disk(&path)?.with_source_path(path.clone()),
            )
            .await;
        Ok(Setup {
            _dir: dir,
            root,
            path,
            sessions,
            id,
        })
    }

    fn editor(setup: &Setup, allow_edit: bool) -> MetadataService {
        let settings = Arc::new(SettingsService::new(None));
        MetadataService::new(MetadataResources {
            allow_edit,
            root: setup.root.clone(),
            sessions: Arc::clone(&setup.sessions),
            index: None,
            userdata: None,
            musicbrainz_db: None,
            musicbrainz: Arc::new(MusicBrainzService::new(
                None,
                None,
                None,
                setup.root.clone(),
                MusicBrainzConfig::default(),
            )),
            settings,
        })
    }

    fn lead_and_rhythm() -> SaveMerge {
        SaveMerge {
            first: 0,
            second: 1,
            takes: Vec::new(),
            name: String::new(),
        }
    }

    async fn session(setup: &Setup) -> Result<Arc<LoadedFile>, ServiceError> {
        setup
            .sessions
            .get(setup.id)
            .await
            .ok_or_else(|| ServiceError::NotFound("session".to_owned()))
    }

    #[test]
    fn voice_limits_and_lossy_formats() {
        assert_eq!(
            ["gp3", "gp4", "gp5", "gpx", "gp", "mscz"].map(voice_limit),
            [1, 1, 2, 4, 4, 4]
        );
        assert!(rewrite_is_lossy("gp") && rewrite_is_lossy("mscz"));
        assert!(!rewrite_is_lossy("gp5") && !rewrite_is_lossy("gpx"));
    }

    #[tokio::test]
    async fn the_preview_tells_each_bar_and_the_default_name()
    -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup("Demo v5.gp5").await?;
        let file = session(&setup).await?;
        let preview = preview(Arc::clone(&file), 0, 1).await?;
        assert_eq!(preview.bars.len(), 49);
        assert_eq!(preview.voice_limit, 2);
        assert_eq!(preview.format, "gp5");
        assert!(!preview.lossy);
        assert_eq!(
            preview.name,
            format!(
                "{} + {}",
                file.song.tracks[0].name, file.song.tracks[1].name
            )
        );
        assert!(matches!(
            super::preview(file, 0, 0).await,
            Err(ServiceError::Invalid { .. })
        ));
        Ok(())
    }

    #[tokio::test]
    async fn a_save_writes_the_new_track_and_keeps_a_backup()
    -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup("Demo v5.gp5").await?;
        let original = std::fs::read(&setup.path)?;
        let metadata = editor(&setup, true);
        let request = SaveMerge {
            name: "  Lead line  ".to_owned(),
            ..lead_and_rhythm()
        };
        let saved = save(&metadata, &setup.root, session(&setup).await?, request).await?;
        assert_eq!((saved.track, saved.name.as_str()), (5, "Lead line"));
        assert!(saved.backup && !saved.shared_channel);
        assert_eq!(std::fs::read(backup_path(&setup.path))?, original);

        // The file and the open session have the new track.
        let reread = load_file_from_disk(&setup.path)?;
        assert_eq!(reread.song.tracks.len(), 6);
        assert_eq!(reread.song.tracks[5].name, "Lead line");
        let reloaded = session(&setup).await?;
        assert_eq!(reloaded.song.tracks.len(), 6);

        // A second merge keeps the first backup.
        let again = save(&metadata, &setup.root, reloaded, lead_and_rhythm()).await?;
        assert!(!again.backup);
        assert_eq!(std::fs::read(backup_path(&setup.path))?, original);
        Ok(())
    }

    #[tokio::test]
    async fn a_file_changed_on_disk_is_not_overwritten() -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup("Demo v5.gp5").await?;
        let file = session(&setup).await?;
        std::fs::write(&setup.path, b"changed")?;
        let result = save(&editor(&setup, true), &setup.root, file, lead_and_rhythm()).await;
        assert!(
            matches!(result, Err(ServiceError::Conflict(_))),
            "{result:?}"
        );
        assert_eq!(std::fs::read(&setup.path)?, b"changed");
        assert!(!backup_path(&setup.path).exists());
        Ok(())
    }

    #[tokio::test]
    async fn saves_are_refused_without_editing_or_a_file() -> Result<(), Box<dyn std::error::Error>>
    {
        let setup = setup("Demo v5.gp5").await?;
        let file = session(&setup).await?;
        let off = save(
            &editor(&setup, false),
            &setup.root,
            Arc::clone(&file),
            lead_and_rhythm(),
        )
        .await;
        assert!(matches!(off, Err(ServiceError::Forbidden(_))));

        let bytes = std::fs::read(&setup.path)?;
        let upload = Arc::new(session_from_bytes(bytes.into(), "Demo v5.gp5".to_owned())?);
        let no_file = save(
            &editor(&setup, true),
            &setup.root,
            upload,
            lead_and_rhythm(),
        )
        .await;
        assert!(matches!(no_file, Err(ServiceError::Invalid { .. })));

        let twice = SaveMerge {
            takes: vec![
                BarChoice {
                    bar: 0,
                    take: Take::Second,
                },
                BarChoice {
                    bar: 0,
                    take: Take::First,
                },
            ],
            ..lead_and_rhythm()
        };
        let refused = save(&editor(&setup, true), &setup.root, file, twice).await;
        assert!(matches!(refused, Err(ServiceError::Invalid { .. })));
        Ok(())
    }

    #[tokio::test]
    async fn a_gp7_file_takes_both_tracks_as_voices() -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup("fret-diagram_2instruments.gp").await?;
        let file = session(&setup).await?;
        let preview = preview(Arc::clone(&file), 0, 1).await?;
        assert!(preview.lossy);
        let takes: Vec<BarChoice> = preview
            .bars
            .iter()
            .enumerate()
            .filter(|(_, bar)| bar.first && bar.second && bar.both_fit)
            .map(|(bar, _)| BarChoice {
                bar,
                take: Take::Both,
            })
            .collect();
        assert!(!takes.is_empty());
        let request = SaveMerge {
            takes,
            ..lead_and_rhythm()
        };
        let saved = save(&editor(&setup, true), &setup.root, file, request).await?;
        let reread = load_file_from_disk(&setup.path)?;
        assert_eq!(reread.song.tracks.len(), saved.track + 1);
        Ok(())
    }

    #[test]
    fn long_names_fit_the_format() {
        let song = Song::default();
        let long = "x".repeat(60);
        let name = |ext: &str| checked_name(&song, ext, 0, 1, &long).map(|name| name.len());
        assert_eq!(name("gp5").ok(), Some(40));
        assert_eq!(name("gpx").ok(), Some(60));
        assert!(checked_name(&song, "gp5", 0, 1, &"x".repeat(101)).is_err());
        assert!(checked_name(&song, "gp5", 0, 1, "a\nb").is_err());
    }
}
