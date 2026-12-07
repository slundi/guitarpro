//! Editing a score's metadata in the file itself (Roadmap-web Part 15).
//!
//! Only the bytes that hold the metadata change (`guitarpro`'s
//! `metadata_patch`); the edited file must parse and keep its notes before
//! it replaces the original, whose first version is kept as `<name>.bak`.
//! Optionally the file is renamed from a pattern (`{artist} - {title}`).
//! Then what the server knows of it follows: the index row, the user's
//! favorites/recents/licks/setups, the MusicBrainz match (an automatic one is
//! looked up again, one chosen by hand is kept) and the open sessions.
//!
//! Off unless the server runs with `--allow-edit` (`allow_edit`).

pub mod rename;
pub(crate) mod write;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bytes::Bytes;
use guitarpro::io::metadata_patch::{MetadataError, patch_metadata, read_metadata};
pub use guitarpro::io::metadata_patch::{MetadataField, MetadataValues, PatchFormat};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use super::blocking;
use super::error::ServiceError;
use super::favorites::favorite_info;
use super::fingerprint::Fingerprint;
use super::index::record::build_entry;
use super::index::walk::Candidate;
use super::musicbrainz::{FileToLookUp, MusicBrainzService, PRIORITY_OPENED};
use super::paths::RootedPath;
use super::score_file::{load_file_from_disk, read_score_file, session_from_bytes};
use super::sessions::SessionStore;
use super::settings::SettingsService;
use crate::store::index::store::{remove_paths, write_entry};
use crate::store::index::{LibraryIndex, unix_now};
use crate::store::musicbrainz::MusicBrainzDb;
use crate::store::musicbrainz::data::{file_match, forget_auto_match, match_details, move_file};
use crate::store::userdata::UserLibrary;
use crate::store::userdata::edits::follow_file;

/// Most files one request reads or saves.
pub const MAX_FILES: usize = 2000;
/// Longest value accepted (each format has its own, smaller limits).
const MAX_VALUE_CHARS: usize = 2000;

pub(crate) const EDITING_OFF: &str =
    "Editing files is off on this server (start it with --allow-edit)";
const NO_SURE_MATCH: &str = "No sure MusicBrainz match: its names are kept";

/// Why one file couldn't be read or saved.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    /// Missing, or not readable.
    NotFound,
    OutsideRoot,
    NotAScore,
    /// Changed on disk since it was read (its stamp differs).
    Conflict,
    /// A value the format can't hold (a character, a length).
    CannotStore,
    /// The metadata can't be found in it.
    Malformed,
    /// The edited file didn't parse, or its notes changed: nothing written.
    CheckFailed,
    /// The disk refused (permissions, space…).
    Io,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct FileFailure {
    pub kind: FailureKind,
    pub detail: String,
}

impl FileFailure {
    fn new(kind: FailureKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }

    fn io(path: &Path, err: &std::io::Error) -> Self {
        Self::new(FailureKind::Io, format!("{}: {err}", path.display()))
    }
}

impl From<MetadataError> for FileFailure {
    fn from(err: MetadataError) -> Self {
        let kind = match err {
            MetadataError::UnencodableCharacter { .. } | MetadataError::TooLong { .. } => {
                FailureKind::CannotStore
            }
            _ => FailureKind::Malformed,
        };
        Self::new(kind, err.to_string())
    }
}

/// A score's metadata as it is on disk.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct FileMetadata {
    pub format: PatchFormat,
    /// The fields the format can store, in display order.
    pub fields: Vec<MetadataField>,
    pub values: MetadataValues,
    /// What the file was when read (opaque): sent back with a save, a file
    /// changed since is refused instead of overwritten.
    pub stamp: String,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ReadItem {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<FileMetadata>,
    /// The names of its sure MusicBrainz match ("Use MusicBrainz names").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub musicbrainz: Option<MusicBrainzNames>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<FileFailure>,
}

/// What to change in which files.
#[derive(Deserialize, Debug, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct SaveRequest {
    pub paths: Vec<String>,
    /// The fields to set; the others are kept. A field a file's format can't
    /// store is skipped for that file (listed in its result).
    #[serde(default)]
    pub set: MetadataValues,
    /// Rename each file from the rename pattern too.
    #[serde(default)]
    pub rename: bool,
    /// Path → the stamp it was read with ([`FileMetadata::stamp`]).
    #[serde(default)]
    pub stamps: HashMap<String, String>,
    /// Each file's artist, album and title from its sure MusicBrainz match
    /// (over `set`); a file without one keeps its own (with a warning).
    #[serde(default)]
    pub musicbrainz_names: bool,
    /// Only tell what would change (values, new names): nothing written.
    #[serde(default)]
    pub dry_run: bool,
}

/// What a file's sure MusicBrainz match calls it.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct MusicBrainzNames {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
}

impl MusicBrainzNames {
    fn from_values(values: &MetadataValues) -> Self {
        let get = |field| values.get(&field).cloned();
        Self {
            artist: get(MetadataField::Artist),
            album: get(MetadataField::Album),
            title: get(MetadataField::Title),
        }
    }
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SaveStatus {
    Saved,
    /// Already as asked: nothing written.
    Unchanged,
    Failed,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct SaveItem {
    /// The path as sent.
    pub path: String,
    pub status: SaveStatus,
    /// Where the file is now, when it was renamed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_path: Option<String>,
    /// Fields asked for that its format can't store.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<MetadataField>,
    /// The metadata after the save.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<FileMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<FileFailure>,
    /// Saved, but something after it didn't follow (a rename, the index…).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl SaveItem {
    fn failed(path: String, failure: FileFailure) -> Self {
        Self {
            path,
            status: SaveStatus::Failed,
            new_path: None,
            skipped: Vec::new(),
            metadata: None,
            error: Some(failure),
            warnings: Vec::new(),
        }
    }
}

/// A file written (or renamed): what must follow it.
struct Applied {
    old: PathBuf,
    new: PathBuf,
    /// The artist, album or title changed: MusicBrainz looks it up again.
    names_changed: bool,
    values: MetadataValues,
}

pub struct MetadataService {
    allow_edit: bool,
    root: PathBuf,
    sessions: Arc<SessionStore>,
    index: Option<Arc<LibraryIndex>>,
    userdata: Option<Arc<UserLibrary>>,
    musicbrainz_db: Option<Arc<MusicBrainzDb>>,
    musicbrainz: Arc<MusicBrainzService>,
    settings: Arc<SettingsService>,
    /// One save at a time (two batches touching one file would race).
    edits: Mutex<()>,
}

/// The shared resources a [`MetadataService`] works with.
pub struct MetadataResources {
    pub allow_edit: bool,
    pub root: PathBuf,
    pub sessions: Arc<SessionStore>,
    pub index: Option<Arc<LibraryIndex>>,
    pub userdata: Option<Arc<UserLibrary>>,
    pub musicbrainz_db: Option<Arc<MusicBrainzDb>>,
    pub musicbrainz: Arc<MusicBrainzService>,
    pub settings: Arc<SettingsService>,
}

impl MetadataService {
    pub fn new(resources: MetadataResources) -> Self {
        Self {
            allow_edit: resources.allow_edit,
            root: resources.root,
            sessions: resources.sessions,
            index: resources.index,
            userdata: resources.userdata,
            musicbrainz_db: resources.musicbrainz_db,
            musicbrainz: resources.musicbrainz,
            settings: resources.settings,
            edits: Mutex::new(()),
        }
    }

    /// Whether files may be edited on this server.
    pub fn allow_edit(&self) -> bool {
        self.allow_edit
    }

    /// Each file's metadata (or why it can't be read).
    pub async fn read(&self, paths: Vec<String>) -> Result<Vec<ReadItem>, ServiceError> {
        check_count(paths.len())?;
        let root = self.root.clone();
        let musicbrainz_db = self.musicbrainz_db.clone();
        blocking(move || {
            // Without the MusicBrainz database (or when it fails) the files
            // are read all the same.
            let conn = musicbrainz_db.and_then(|db| db.connect().ok());
            Ok(paths
                .into_iter()
                .map(|raw| {
                    let located = locate(&root, &raw);
                    let musicbrainz = match (&conn, &located) {
                        (Some(conn), Ok(path)) => musicbrainz_names(conn, path)
                            .map(|names| MusicBrainzNames::from_values(&names)),
                        _ => None,
                    };
                    match located.and_then(|path| current(&path)) {
                        Ok((metadata, _)) => ReadItem {
                            path: raw,
                            metadata: Some(metadata),
                            musicbrainz,
                            error: None,
                        },
                        Err(failure) => ReadItem {
                            path: raw,
                            metadata: None,
                            musicbrainz: None,
                            error: Some(failure),
                        },
                    }
                })
                .collect())
        })
        .await
    }

    /// Set the fields of `request.set` in every file (and rename them if
    /// asked); a result per file, in order.
    pub async fn save(&self, request: SaveRequest) -> Result<Vec<SaveItem>, ServiceError> {
        if !self.allow_edit {
            return Err(ServiceError::Forbidden(EDITING_OFF.to_owned()));
        }
        check_count(request.paths.len())?;
        let set = normalize(request.set)?;
        if set.is_empty() && !request.rename && !request.musicbrainz_names {
            return Err(ServiceError::invalid(
                "Nothing to save",
                "Give fields to set, or ask for a rename",
            ));
        }
        let musicbrainz_db = match (request.musicbrainz_names, &self.musicbrainz_db) {
            (false, _) => None,
            (true, Some(db)) => Some(Arc::clone(db)),
            (true, None) => {
                return Err(ServiceError::Unavailable(
                    "MusicBrainz is off on this server".to_owned(),
                ));
            }
        };
        let pattern = if request.rename {
            Some(self.settings.rename_pattern().await)
        } else {
            None
        };

        // A dry run writes nothing: it needn't wait for a save.
        let _one_at_a_time = if request.dry_run {
            None
        } else {
            Some(self.edits.lock().await)
        };
        let root = self.root.clone();
        let paths = request.paths;
        let stamps = request.stamps;
        let dry_run = request.dry_run;
        let outcomes = blocking(move || {
            let conn = musicbrainz_db.map(|db| db.connect()).transpose()?;
            let plan = Plan {
                root: &root,
                set: &set,
                pattern: pattern.as_deref(),
                dry_run,
                musicbrainz: conn.as_ref(),
            };
            let mut taken = HashSet::new();
            Ok(paths
                .into_iter()
                .map(|raw| {
                    let stamp = stamps.get(&raw).map(String::as_str);
                    save_file(&plan, raw, stamp, &mut taken)
                })
                .collect::<Vec<_>>())
        })
        .await?;

        let mut items = Vec::with_capacity(outcomes.len());
        for (mut item, applied) in outcomes {
            if let Some(applied) = applied {
                item.warnings.extend(self.follow(applied).await);
            }
            items.push(item);
        }
        Ok(items)
    }

    /// Wait for the saves and moves before: one change to files at a time.
    pub(crate) async fn edit_lock(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.edits.lock().await
    }

    /// A file moved (the organizer): what the server knows of it follows,
    /// as after a rename; what didn't, as warnings.
    pub(crate) async fn follow_move(&self, old: PathBuf, new: PathBuf) -> Vec<String> {
        self.follow(Applied {
            old,
            new,
            names_changed: false,
            values: MetadataValues::default(),
        })
        .await
    }

    /// Bring what the server knows of an edited file up to date; what
    /// didn't follow, as warnings (the file itself is saved).
    async fn follow(&self, applied: Applied) -> Vec<String> {
        let index = self.index.clone();
        let userdata = self.userdata.clone();
        let musicbrainz_db = self.musicbrainz_db.clone();
        let (old, new) = (applied.old.clone(), applied.new.clone());
        let names_changed = applied.names_changed;
        let stored = blocking(move || {
            let mut warnings = Vec::new();
            let (Some(old_text), Some(new_text)) = (old.to_str(), new.to_str()) else {
                return Ok((warnings, false));
            };
            if let Some(index) = index
                && let Err(err) = refresh_index(&index, old_text, &new)
            {
                warnings.push(format!("The search index wasn't updated: {err}"));
            }
            if let Some(userdata) = userdata {
                let info = favorite_info(&new);
                let followed = userdata
                    .connect()
                    .and_then(|mut conn| follow_file(&mut conn, old_text, new_text, &info));
                if let Err(err) = followed {
                    warnings.push(format!("Favorites and recent files weren't updated: {err}"));
                }
            }
            let mut look_up = false;
            if let Some(db) = musicbrainz_db {
                let matched = db.connect().and_then(|mut conn| {
                    if old_text != new_text {
                        move_file(&mut conn, old_text, new_text)?;
                    }
                    if names_changed {
                        forget_auto_match(&conn, new_text)?;
                    }
                    Ok(file_match(&conn, new_text)?.is_some())
                });
                match matched {
                    Ok(still_matched) => look_up = names_changed && !still_matched,
                    Err(err) => warnings.push(format!("MusicBrainz wasn't updated: {err}")),
                }
            }
            Ok((warnings, look_up))
        })
        .await;
        let (mut warnings, look_up) = match stored {
            Ok(done) => done,
            Err(err) => (
                vec![format!("The server's data wasn't updated: {err}")],
                false,
            ),
        };

        if look_up {
            let value = |field| {
                applied
                    .values
                    .get(&field)
                    .map(|value: &String| value.trim().to_owned())
                    .filter(|value| !value.is_empty())
            };
            let file = FileToLookUp {
                path: applied.new.clone(),
                artist: value(MetadataField::Artist),
                album: value(MetadataField::Album),
                title: value(MetadataField::Title),
            };
            if let Err(err) = self.musicbrainz.enqueue(PRIORITY_OPENED, vec![file]).await {
                warnings.push(format!("MusicBrainz lookup not queued: {err}"));
            }
        }

        for id in self.sessions.opened_from(&applied.old).await {
            let path = applied.new.clone();
            let reloaded = blocking(move || {
                load_file_from_disk(&path).map(|file| file.with_source_path(path))
            })
            .await;
            match reloaded {
                Ok(file) => {
                    self.sessions.replace(id, file).await;
                }
                Err(err) => warnings.push(format!("An open tab couldn't reload the file: {err}")),
            }
        }
        warnings
    }
}

fn check_count(count: usize) -> Result<(), ServiceError> {
    if count == 0 {
        return Err(ServiceError::invalid("No files", "Give at least one path"));
    }
    if count > MAX_FILES {
        return Err(ServiceError::invalid(
            "Too many files",
            format!("{count} files; at most {MAX_FILES} at once"),
        ));
    }
    Ok(())
}

/// The values as written: single-line fields trimmed (a line break is
/// refused), the notice's lines with `\n` only.
fn normalize(set: MetadataValues) -> Result<MetadataValues, ServiceError> {
    set.into_iter()
        .map(|(field, value)| {
            if value.chars().count() > MAX_VALUE_CHARS {
                return Err(ServiceError::invalid(
                    "Value too long",
                    format!("The {field} is longer than {MAX_VALUE_CHARS} characters"),
                ));
            }
            let value = if field == MetadataField::Notice {
                value.replace("\r\n", "\n").trim().to_owned()
            } else {
                if value.chars().any(char::is_control) {
                    return Err(ServiceError::invalid(
                        "Invalid value",
                        format!("The {field} can't hold line breaks or control characters"),
                    ));
                }
                value.trim().to_owned()
            };
            Ok((field, value))
        })
        .collect()
}

/// The score file at `raw` under the root.
fn locate(root: &Path, raw: &str) -> Result<PathBuf, FileFailure> {
    RootedPath::score_file(root, raw)
        .map(RootedPath::into_path_buf)
        .map_err(|err| {
            let kind = match err {
                ServiceError::OutsideRoot => FailureKind::OutsideRoot,
                ServiceError::NotAScore(_) | ServiceError::UnsupportedFormat(_) => {
                    FailureKind::NotAScore
                }
                _ => FailureKind::NotFound,
            };
            FileFailure::new(kind, err.to_string())
        })
}

fn format_of(path: &Path) -> Result<PatchFormat, FileFailure> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .and_then(PatchFormat::from_extension)
        .ok_or_else(|| {
            FileFailure::new(
                FailureKind::NotAScore,
                format!("{} can't be edited", path.display()),
            )
        })
}

/// What a file is now (size and modification time): a file whose stamp
/// changed since it was read is refused instead of overwritten.
pub(crate) fn stamp_of(candidate: &Candidate) -> String {
    format!("{}:{}", candidate.size, candidate.mtime)
}

/// The metadata values in the file at `path` (a format the patchers know);
/// `None` when it can't be read.
pub(crate) fn file_values(path: &Path) -> Option<MetadataValues> {
    current(path).ok().map(|(metadata, _)| metadata.values)
}

fn read_failure(err: ServiceError) -> FileFailure {
    match err {
        ServiceError::Read { path, source } => FileFailure::io(&path, &source),
        ServiceError::TooLarge { .. } => FileFailure::new(FailureKind::Malformed, err.to_string()),
        other => FileFailure::new(FailureKind::NotFound, other.to_string()),
    }
}

/// The file's metadata now, and its bytes.
fn current(path: &Path) -> Result<(FileMetadata, Bytes), FileFailure> {
    let format = format_of(path)?;
    let candidate = Candidate::stat(path).map_err(|err| FileFailure::io(path, &err))?;
    let (_, bytes) = read_score_file(path).map_err(read_failure)?;
    let values = read_metadata(format, &bytes)?;
    Ok((
        FileMetadata {
            format,
            fields: format.supported_fields().to_vec(),
            values,
            stamp: stamp_of(&candidate),
        },
        bytes,
    ))
}

/// What one save request does to each file.
struct Plan<'a> {
    root: &'a Path,
    set: &'a MetadataValues,
    pattern: Option<&'a str>,
    /// Only tell what would change: nothing written.
    dry_run: bool,
    /// Artist, album and title from each file's sure MusicBrainz match.
    musicbrainz: Option<&'a rusqlite::Connection>,
}

/// Save one file; its result, and what must follow when it was written.
/// `taken`: the names a dry run gave already (two files of a batch can't
/// both take one).
fn save_file(
    plan: &Plan<'_>,
    raw: String,
    stamp: Option<&str>,
    taken: &mut HashSet<PathBuf>,
) -> (SaveItem, Option<Applied>) {
    match try_save_file(plan, &raw, stamp, taken) {
        Ok(done) => done,
        Err(failure) => (SaveItem::failed(raw, failure), None),
    }
}

fn try_save_file(
    plan: &Plan<'_>,
    raw: &str,
    stamp: Option<&str>,
    taken: &mut HashSet<PathBuf>,
) -> Result<(SaveItem, Option<Applied>), FileFailure> {
    let path = locate(plan.root, raw)?;
    let (before, bytes) = current(&path)?;
    if let Some(stamp) = stamp
        && stamp != before.stamp
    {
        return Err(FileFailure::new(
            FailureKind::Conflict,
            format!(
                "{} changed on disk since it was read: reload it",
                path.display()
            ),
        ));
    }
    let mut warnings = Vec::new();
    let mut set = plan.set.clone();
    if let Some(conn) = plan.musicbrainz {
        match musicbrainz_names(conn, &path) {
            Some(names) => set.extend(names),
            None => warnings.push(NO_SURE_MATCH.to_owned()),
        }
    }
    let format = before.format;
    let (changes, skipped): (MetadataValues, MetadataValues) = set
        .into_iter()
        .partition(|(field, _)| format.supports(*field));
    let skipped: Vec<MetadataField> = skipped.into_keys().collect();

    let patched = patch_metadata(format, &bytes, &changes)?;
    let rewritten = patched != bytes.as_ref();
    let values = if rewritten {
        read_metadata(format, &patched)?
    } else {
        before.values.clone()
    };
    let target = match plan.pattern {
        Some(pattern) => target_path(&path, pattern, &values, taken),
        None => path.clone(),
    };
    if !rewritten && target == path {
        let item = SaveItem {
            path: raw.to_owned(),
            status: SaveStatus::Unchanged,
            new_path: None,
            skipped,
            metadata: Some(before),
            error: None,
            warnings,
        };
        return Ok((item, None));
    }
    if plan.dry_run {
        if target != path {
            taken.insert(target.clone());
        }
        let item = SaveItem {
            path: raw.to_owned(),
            status: SaveStatus::Saved,
            new_path: (target != path).then(|| target.to_string_lossy().into_owned()),
            skipped,
            metadata: Some(FileMetadata { values, ..before }),
            error: None,
            warnings,
        };
        return Ok((item, None));
    }

    if rewritten {
        check_notes_kept(&path, &bytes, &patched)?;
        write::make_backup(&path, &bytes).map_err(|err| FileFailure::io(&path, &err))?;
        write::replace_contents(&path, &patched).map_err(|err| FileFailure::io(&path, &err))?;
    }
    let mut final_path = path.clone();
    if target != path {
        match write::rename_with_backup(&path, &target) {
            Ok(()) => final_path = target,
            Err(err) => warnings.push(format!("Saved, but not renamed: {err}")),
        }
    }
    let metadata = current(&final_path).ok().map(|(metadata, _)| metadata);
    let names_changed = [
        MetadataField::Artist,
        MetadataField::Album,
        MetadataField::Title,
    ]
    .iter()
    .any(|field| before.values.get(field) != values.get(field));
    let item = SaveItem {
        path: raw.to_owned(),
        status: SaveStatus::Saved,
        new_path: (final_path != path).then(|| final_path.to_string_lossy().into_owned()),
        skipped,
        metadata,
        error: None,
        warnings,
    };
    let applied = Applied {
        old: path,
        new: final_path,
        names_changed,
        values,
    };
    Ok((item, Some(applied)))
}

/// Where the file goes for `pattern`: a free name in its folder, or where
/// it is when the values give no name.
fn target_path(
    path: &Path,
    pattern: &str,
    values: &MetadataValues,
    taken: &HashSet<PathBuf>,
) -> PathBuf {
    let value = |field| values.get(&field).map_or("", String::as_str);
    let names = rename::NameValues {
        artist: value(MetadataField::Artist),
        title: value(MetadataField::Title),
        album: value(MetadataField::Album),
    };
    match rename::file_stem(pattern, &names) {
        Some(stem) => rename::free_path(path, &stem, taken),
        None => path.to_path_buf(),
    }
}

/// Artist, album and title of the file's sure MusicBrainz match (those it
/// has); `None` without a sure match.
fn musicbrainz_names(conn: &rusqlite::Connection, path: &Path) -> Option<MetadataValues> {
    let key = path.to_str()?;
    let found = match_details(conn, "main", &[key]).ok()?.remove(key)?;
    let names: MetadataValues = [
        (MetadataField::Artist, found.artist),
        (MetadataField::Album, found.album),
        (MetadataField::Title, found.title),
    ]
    .into_iter()
    .filter_map(|(field, value)| {
        value
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .map(|value| (field, value))
    })
    .collect();
    Some(names)
}

/// The edited bytes parse as the same score: same notes (the duplicate
/// scan's content hash). Refused otherwise, before anything is written.
fn check_notes_kept(path: &Path, original: &Bytes, patched: &[u8]) -> Result<(), FileFailure> {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let failed = |detail: String| {
        FileFailure::new(
            FailureKind::CheckFailed,
            format!("{detail}; nothing was written"),
        )
    };
    let before = session_from_bytes(original.clone(), file_name.clone())
        .map_err(|err| failed(format!("the file doesn't parse: {err}")))?;
    let after = session_from_bytes(Bytes::copy_from_slice(patched), file_name)
        .map_err(|err| failed(format!("the edited file wouldn't parse: {err}")))?;
    let notes = |song| Fingerprint::from_song(path, song).content_hash;
    if notes(&before.song) != notes(&after.song) {
        return Err(failed("the edited file's notes differ".to_owned()));
    }
    Ok(())
}

/// The index row of a file follows its edit (keeping its id when renamed);
/// a file that wasn't indexed stays out (the index is never filled behind
/// the user's back).
fn refresh_index(
    index: &LibraryIndex,
    old: &str,
    new: &Path,
) -> Result<(), crate::store::index::IndexError> {
    let mut conn = index.connect()?;
    let indexed: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM files WHERE path = ?1)",
        [old],
        |row| row.get(0),
    )?;
    if !indexed {
        return Ok(());
    }
    let candidate = Candidate::stat(new)?;
    let entry = build_entry(candidate);
    let tx = conn.transaction()?;
    if let Some(new_text) = new.to_str()
        && new_text != old
    {
        remove_paths(&tx, &[new_text.to_owned()])?;
        tx.execute(
            "UPDATE files SET path = ?2 WHERE path = ?1",
            [old, new_text],
        )?;
    }
    write_entry(&tx, &entry, unix_now())?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppState;
    use crate::store::musicbrainz::data::{Match, is_queued, put_auto_match};

    fn copy_demo(root: &Path, name: &str) -> std::io::Result<PathBuf> {
        let path = root.join(name);
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5"),
            &path,
        )?;
        Ok(path)
    }

    fn set(pairs: &[(MetadataField, &str)]) -> MetadataValues {
        pairs
            .iter()
            .map(|(field, value)| (*field, (*value).to_owned()))
            .collect()
    }

    #[tokio::test]
    async fn a_new_artist_forgets_an_automatic_match_but_not_a_chosen_one()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let (auto, chosen, renamed_only) = (
            copy_demo(&root, "auto.gp5")?,
            copy_demo(&root, "chosen.gp5")?,
            copy_demo(&root, "moved.gp5")?,
        );
        let db = MusicBrainzDb::open(&root.join("musicbrainz.db"))?;
        let found = Match {
            artist_mbid: Some("a1".to_owned()),
            confidence: 90,
            ..Match::default()
        };
        {
            let conn = db.connect()?;
            for path in [&auto, &chosen, &renamed_only] {
                put_auto_match(&conn, &path.to_string_lossy(), &found, 1)?;
            }
            conn.execute(
                "UPDATE file_match SET chosen_by = 'user' WHERE path = ?1",
                [chosen.to_string_lossy()],
            )?;
        }
        let state = AppState::new(root.clone())
            .with_musicbrainz(Some(db))
            .with_allow_edit(true);

        let items = state
            .metadata
            .save(SaveRequest {
                paths: vec![
                    auto.to_string_lossy().into_owned(),
                    chosen.to_string_lossy().into_owned(),
                ],
                set: set(&[(MetadataField::Artist, "Another Band")]),
                ..SaveRequest::default()
            })
            .await?;
        assert!(
            items
                .iter()
                .all(|item| item.status == SaveStatus::Saved && item.warnings.is_empty()),
            "{items:?}"
        );
        let db = state.musicbrainz_db.clone().ok_or("no database")?;
        let conn = db.connect()?;
        let auto_text = auto.to_string_lossy();
        assert!(file_match(&conn, &auto_text)?.is_none(), "looked up again");
        assert!(is_queued(&conn, &auto_text)?);
        let chosen_text = chosen.to_string_lossy();
        assert!(
            file_match(&conn, &chosen_text)?.is_some(),
            "a hand choice stays"
        );
        assert!(!is_queued(&conn, &chosen_text)?);

        // Renamed with the same names: the match follows the file.
        let items = state
            .metadata
            .save(SaveRequest {
                paths: vec![renamed_only.to_string_lossy().into_owned()],
                rename: true,
                ..SaveRequest::default()
            })
            .await?;
        let new_path = items[0].new_path.clone().ok_or("not renamed")?;
        assert!(file_match(&conn, &new_path)?.is_some(), "{items:?}");
        assert!(file_match(&conn, &renamed_only.to_string_lossy())?.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn a_dry_run_tells_the_names_and_writes_nothing() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let (first, second) = (copy_demo(&root, "a.gp5")?, copy_demo(&root, "b.gp5")?);
        let original = std::fs::read(&first)?;
        let state = AppState::new(root.clone()).with_allow_edit(true);
        let items = state
            .metadata
            .save(SaveRequest {
                paths: vec![
                    first.to_string_lossy().into_owned(),
                    second.to_string_lossy().into_owned(),
                ],
                set: set(&[
                    (MetadataField::Artist, "Band"),
                    (MetadataField::Title, "Song"),
                ]),
                rename: true,
                dry_run: true,
                ..SaveRequest::default()
            })
            .await?;
        let names: Vec<Option<String>> = items.iter().map(|item| item.new_path.clone()).collect();
        let planned = |name: &str| Some(root.join(name).to_string_lossy().into_owned());
        assert_eq!(
            names,
            [planned("Band - Song.gp5"), planned("Band - Song (2).gp5")],
            "two files of a batch don't share a name"
        );
        assert_eq!(items[0].status, SaveStatus::Saved);
        let values = &items[0].metadata.as_ref().ok_or("no metadata")?.values;
        assert_eq!(
            values.get(&MetadataField::Title).map(String::as_str),
            Some("Song")
        );
        assert_eq!(std::fs::read(&first)?, original, "nothing written");
        assert!(!root.join("Band - Song.gp5").exists());
        assert!(!root.join("a.gp5.bak").exists());

        // Without the MusicBrainz database its names can't be used.
        let refused = state
            .metadata
            .save(SaveRequest {
                paths: vec![first.to_string_lossy().into_owned()],
                musicbrainz_names: true,
                ..SaveRequest::default()
            })
            .await;
        assert!(matches!(refused, Err(ServiceError::Unavailable(_))));
        Ok(())
    }

    #[tokio::test]
    async fn musicbrainz_names_come_from_each_files_sure_match()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::store::musicbrainz::data::{
            Album, Artist, Song, Source, put_album, put_artist, put_song,
        };
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let (matched, unmatched) = (copy_demo(&root, "a.gp5")?, copy_demo(&root, "b.gp5")?);
        let db = MusicBrainzDb::open(&root.join("musicbrainz.db"))?;
        {
            let mut conn = db.connect()?;
            let artist = Artist {
                mbid: "a1".to_owned(),
                name: "The Real Band".to_owned(),
                sort_name: "Real Band, The".to_owned(),
                ..Artist::default()
            };
            put_artist(&mut conn, &artist, Source::Api, 1)?;
            let album = Album {
                mbid: "r1".to_owned(),
                artist_mbid: "a1".to_owned(),
                title: "The Album".to_owned(),
                ..Album::default()
            };
            put_album(&conn, &album, Source::Api, 1)?;
            let song = Song {
                mbid: "s1".to_owned(),
                artist_mbid: "a1".to_owned(),
                title: "The Song".to_owned(),
                ..Song::default()
            };
            put_song(&conn, &song, Source::Api, 1)?;
            let found = Match {
                artist_mbid: Some("a1".to_owned()),
                album_mbid: Some("r1".to_owned()),
                song_mbid: Some("s1".to_owned()),
                confidence: 100,
            };
            put_auto_match(&conn, &matched.to_string_lossy(), &found, 1)?;
        }
        let state = AppState::new(root.clone())
            .with_musicbrainz(Some(db))
            .with_allow_edit(true);
        let paths = vec![
            matched.to_string_lossy().into_owned(),
            unmatched.to_string_lossy().into_owned(),
        ];

        let read = state.metadata.read(paths.clone()).await?;
        let names = read[0].musicbrainz.clone().ok_or("no names")?;
        assert_eq!(names.title.as_deref(), Some("The Song"));
        assert_eq!(names.artist.as_deref(), Some("The Real Band"));
        assert!(read[1].musicbrainz.is_none());

        let items = state
            .metadata
            .save(SaveRequest {
                paths,
                musicbrainz_names: true,
                ..SaveRequest::default()
            })
            .await?;
        let values = &items[0].metadata.as_ref().ok_or("no metadata")?.values;
        assert_eq!(
            values.get(&MetadataField::Album).map(String::as_str),
            Some("The Album")
        );
        assert_eq!(
            values.get(&MetadataField::Title).map(String::as_str),
            Some("The Song")
        );
        assert_eq!(items[1].status, SaveStatus::Unchanged);
        assert_eq!(items[1].warnings, [NO_SURE_MATCH]);
        Ok(())
    }

    #[tokio::test]
    async fn too_many_files_are_refused() {
        let dir = tempfile::tempdir().map(|dir| dir.path().to_path_buf());
        let state = AppState::new(dir.unwrap_or_default());
        let paths = vec!["a.gp5".to_owned(); MAX_FILES + 1];
        assert!(matches!(
            state.metadata.read(paths).await,
            Err(ServiceError::Invalid { .. })
        ));
    }

    #[test]
    fn metadata_errors_become_failure_kinds() {
        let too_long = MetadataError::TooLong {
            format: PatchFormat::Gp5,
            field: MetadataField::Title,
            length: 300,
            max: 255,
        };
        assert_eq!(FileFailure::from(too_long).kind, FailureKind::CannotStore);
        let malformed = MetadataError::Malformed {
            format: PatchFormat::Gp5,
            detail: "short".to_owned(),
        };
        assert_eq!(FileFailure::from(malformed).kind, FailureKind::Malformed);
    }
}
