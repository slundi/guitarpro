//! The files under the root: the Files dialog's folder listing, MSCZ
//! thumbnails read from disk, and the duplicate scan (the scan itself is
//! [`super::duplicates`]).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use guitarpro::io::mscz::read_container;
use serde::Serialize;
use tokio::sync::{Semaphore, mpsc};

use super::blocking;
use super::duplicates::{self, DupGroup, ScanOptions};
use super::paths::RootedPath;
use super::score_file::{is_score_file, read_score_file};
use super::tune_path;
use crate::service::error::ServiceError;
use crate::store::index::LibraryIndex;
use crate::store::index::store::{Known, TrackStyle, styles_of};

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
    /// Seconds since the Unix epoch.
    pub modified: u64,
    pub is_dir: bool,
    /// Nanoseconds since the Unix epoch, to tell whether the index is
    /// up to date with the file.
    #[serde(skip)]
    pub mtime_nanos: i64,
    /// The playing style of each track (drums and silent ones left out),
    /// from the index; absent when the file isn't indexed as it is now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracks: Option<Vec<TrackStyle>>,
    /// Of an ABC file holding several tunes: each of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tunes: Option<Vec<TuneEntry>>,
}

/// One tune of a listed file.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct TuneEntry {
    /// What opens, stars and tags it (see [`tune_path`]).
    pub path: String,
    /// Its `X:` number, as written.
    pub number: String,
    /// `""` without a `T:`.
    pub title: String,
}

/// The tunes of the file at `file`, listed as `listed`, when it holds
/// several.
fn tunes_of(file: &Path, listed: &Path) -> Option<Vec<TuneEntry>> {
    let heads = tune_path::heads_of(file).filter(|heads| heads.len() > 1)?;
    let ids = tune_path::ids(&heads);
    Some(
        ids.into_iter()
            .zip(heads)
            .map(|(id, head)| TuneEntry {
                path: tune_path::join(listed, id).to_string_lossy().into_owned(),
                number: head.number,
                title: head.title,
            })
            .collect(),
    )
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Listing {
    pub current: String,
    pub entries: Vec<FileEntry>,
}

/// What a duplicate scan reports, in order: progress per file, then the
/// result or the error.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ScanEvent {
    Progress {
        file: String,
        current: usize,
        total: usize,
    },
    Result {
        groups: Vec<DupGroup>,
    },
    Error {
        message: String,
    },
}

/// Events a scan can queue before it waits for the client to read them.
const SCAN_EVENT_BUFFER: usize = 64;

pub struct FileService {
    root: PathBuf,
    index: Option<Arc<LibraryIndex>>,
    /// The duplicate scan's single slot.
    dup_scan: Arc<Semaphore>,
}

impl FileService {
    pub fn new(root: PathBuf, index: Option<Arc<LibraryIndex>>) -> Self {
        Self {
            root,
            index,
            dup_scan: Arc::new(Semaphore::new(1)),
        }
    }

    /// The folder `path` (the root when absent or empty): folders first,
    /// then scores, each sorted by name; hidden entries left out. A `stat`
    /// per entry, slow on network mounts: off the async workers.
    pub async fn list(&self, path: Option<String>) -> Result<Listing, ServiceError> {
        let root = self.root.clone();
        let index = self.index.clone();
        blocking(move || {
            let mut listing = list_dir(&root, path.as_deref())?;
            if let Some(index) = index {
                add_styles(&index, &mut listing.entries);
            }
            Ok(listing)
        })
        .await
    }

    /// The PNG thumbnail embedded in the MSCZ file at `path` (under the
    /// root).
    pub async fn thumbnail(&self, path: String) -> Result<Vec<u8>, ServiceError> {
        let root = self.root.clone();
        blocking(move || mscz_thumbnail(&root, &path)).await
    }

    /// Start scanning the folder `dir` (under the root) for duplicates; its
    /// events arrive on the returned channel. One scan at a time (each
    /// parses a whole folder): a second one is a conflict. Dropping the
    /// receiver (the client went away) stops the scan.
    pub fn scan_duplicates(
        &self,
        dir: &str,
        options: ScanOptions,
    ) -> Result<mpsc::Receiver<ScanEvent>, ServiceError> {
        let dir = RootedPath::directory(&self.root, dir)?;
        let permit = Arc::clone(&self.dup_scan)
            .try_acquire_owned()
            .map_err(|_| {
                ServiceError::Conflict("A duplicate scan is already in progress".to_owned())
            })?;
        let index = self.index.clone();
        let (tx, rx) = mpsc::channel(SCAN_EVENT_BUFFER);

        tokio::task::spawn_blocking(move || {
            let outcome =
                duplicates::scan(&dir, options, index.as_deref(), |file, current, total| {
                    tx.blocking_send(ScanEvent::Progress {
                        file: file.to_string_lossy().into_owned(),
                        current,
                        total,
                    })
                    .is_ok()
                });
            // The slot is freed before the last event, so a client that
            // reacts to it can start another scan.
            drop(permit);
            let last = match outcome {
                Ok(Some(groups)) => ScanEvent::Result { groups },
                Ok(None) => return,
                Err(err) => ScanEvent::Error {
                    message: err.to_string(),
                },
            };
            let _ = tx.blocking_send(last);
        });
        Ok(rx)
    }
}

fn list_dir(root: &Path, path: Option<&str>) -> Result<Listing, ServiceError> {
    let base = match path {
        Some(path) if !path.is_empty() => RootedPath::directory(root, path)?,
        _ => RootedPath::directory(root, root)?,
    };

    let mut dirs: Vec<FileEntry> = Vec::new();
    let mut files: Vec<FileEntry> = Vec::new();

    let read_dir = fs::read_dir(&base).map_err(|source| ServiceError::Read {
        path: base.to_path_buf(),
        source,
    })?;

    for entry in read_dir.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Some((metadata, resolved)) = resolve_entry(&entry, root) else {
            continue;
        };

        let elapsed = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
        let file_entry = FileEntry {
            name,
            path: entry.path().to_string_lossy().into_owned(),
            size: metadata.len(),
            modified: elapsed.map_or(0, |elapsed| elapsed.as_secs()),
            is_dir: metadata.is_dir(),
            mtime_nanos: elapsed
                .and_then(|elapsed| i64::try_from(elapsed.as_nanos()).ok())
                .unwrap_or(0),
            tracks: None,
            tunes: None,
        };
        if file_entry.is_dir {
            dirs.push(file_entry);
        } else if is_score_file(&resolved) {
            let mut file_entry = file_entry;
            file_entry.tunes = tunes_of(&resolved, Path::new(&file_entry.path));
            files.push(file_entry);
        }
    }

    dirs.sort_by(|left, right| left.name.cmp(&right.name));
    files.sort_by(|left, right| left.name.cmp(&right.name));
    dirs.extend(files);

    Ok(Listing {
        current: base.to_string_lossy().into_owned(),
        entries: dirs,
    })
}

/// Give the listed scores the index knows as they are now (same size and
/// modification time) their tracks' playing styles. The index is a
/// convenience: failing to read it only leaves the styles out.
fn add_styles(index: &LibraryIndex, entries: &mut [FileEntry]) {
    let paths: Vec<&str> = entries
        .iter()
        .filter(|entry| !entry.is_dir)
        .map(|entry| entry.path.as_str())
        .collect();
    let found = match index.connect().and_then(|conn| styles_of(&conn, &paths)) {
        Ok(found) => found,
        Err(err) => {
            tracing::warn!("reading track styles for the listing failed: {err}");
            return;
        }
    };
    for entry in entries.iter_mut().filter(|entry| !entry.is_dir) {
        let current = Known {
            size: entry.size,
            mtime: entry.mtime_nanos,
        };
        entry.tracks = found
            .get(&entry.path)
            .filter(|indexed| indexed.known == current)
            .map(|indexed| indexed.tracks.clone());
    }
}

/// A listed entry's metadata and the path it stands for. A symlink is
/// followed (its target's metadata and path); one whose target is missing or
/// outside `root` gives `None`, since opening it would be refused.
fn resolve_entry(entry: &fs::DirEntry, root: &Path) -> Option<(fs::Metadata, PathBuf)> {
    if !entry.file_type().ok()?.is_symlink() {
        return Some((entry.metadata().ok()?, entry.path()));
    }
    let target = RootedPath::resolve(root, entry.path()).ok()?;
    Some((fs::metadata(&target).ok()?, target.into_path_buf()))
}

fn mscz_thumbnail(root: &Path, path: &str) -> Result<Vec<u8>, ServiceError> {
    let file = RootedPath::resolve(root, path)?;
    let is_mscz = file
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mscz"));
    if !is_mscz {
        return Err(ServiceError::NotFound(
            "Thumbnail preview only available for MSCZ files".to_owned(),
        ));
    }

    // Size-capped and checked before reading, like every score read.
    let (_, bytes) = read_score_file(&file)?;
    let archive = read_container(&bytes)
        .map_err(|err| ServiceError::invalid("MSCZ error", err.to_string()))?;

    archive
        .thumbnail_entry()
        .map(|entry| entry.data.clone())
        .ok_or_else(|| ServiceError::NotFound("Archive has no embedded thumbnail".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canonical_tempdir() -> std::io::Result<(tempfile::TempDir, PathBuf)> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        Ok((dir, root))
    }

    #[test]
    fn the_listing_puts_folders_first_and_skips_the_rest() -> Result<(), Box<dyn std::error::Error>>
    {
        let (_dir, root) = canonical_tempdir()?;
        fs::create_dir_all(root.join("b-folder"))?;
        fs::create_dir_all(root.join(".git"))?;
        fs::write(root.join("song.GP5"), b"x")?;
        fs::write(root.join("a.mscz"), b"x")?;
        fs::write(root.join("notes.txt"), b"x")?;
        fs::write(root.join(".hidden.gp5"), b"x")?;

        let listing = list_dir(&root, None)?;
        let names: Vec<(&str, bool)> = listing
            .entries
            .iter()
            .map(|entry| (entry.name.as_str(), entry.is_dir))
            .collect();
        assert_eq!(
            names,
            [("b-folder", true), ("a.mscz", false), ("song.GP5", false)]
        );
        assert_eq!(listing.current, root.to_string_lossy());
        // An empty path is the root too.
        assert_eq!(list_dir(&root, Some(""))?.entries.len(), 3);
        Ok(())
    }

    #[test]
    fn the_listing_refuses_files_and_paths_outside_the_root() -> std::io::Result<()> {
        let (dir, base) = canonical_tempdir()?;
        let root = base.join("root");
        fs::create_dir_all(&root)?;
        fs::write(root.join("song.gp5"), b"x")?;
        let listed = |path: &Path| list_dir(&root, path.to_str());
        assert!(matches!(
            listed(&root.join("song.gp5")),
            Err(ServiceError::NotADirectory)
        ));
        assert!(matches!(listed(dir.path()), Err(ServiceError::OutsideRoot)));
        assert!(matches!(
            listed(&root.join("missing")),
            Err(ServiceError::InvalidPath(_))
        ));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_listed_only_when_their_target_is_under_the_root()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::symlink;
        let (_dir, base) = canonical_tempdir()?;
        let root = base.join("root");
        fs::create_dir_all(root.join("real"))?;
        fs::write(root.join("real/song.gp5"), b"x")?;
        fs::write(root.join("data.bin"), b"x")?;
        fs::write(base.join("outside.gp5"), b"x")?;
        symlink(root.join("real"), root.join("linked-folder"))?;
        symlink(root.join("real/song.gp5"), root.join("linked.gp5"))?;
        symlink(base.join("outside.gp5"), root.join("escape.gp5"))?;
        // Named like a score, but the target isn't one.
        symlink(root.join("data.bin"), root.join("fake.gp5"))?;
        symlink(root.join("gone"), root.join("dangling.gp5"))?;

        let listing = list_dir(&root, None)?;
        let names: Vec<&str> = listing
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, ["linked-folder", "real", "linked.gp5"]);
        Ok(())
    }

    #[test]
    fn a_thumbnail_needs_an_mscz_with_one() -> std::io::Result<()> {
        let (_dir, root) = canonical_tempdir()?;
        fs::write(root.join("song.gp5"), b"x")?;
        fs::write(root.join("broken.mscz"), b"not a zip")?;
        let thumbnail = |name: &str| mscz_thumbnail(&root, &root.join(name).to_string_lossy());
        assert!(matches!(
            thumbnail("song.gp5"),
            Err(ServiceError::NotFound(_))
        ));
        assert!(matches!(
            thumbnail("broken.mscz"),
            Err(ServiceError::Invalid { title, .. }) if title == "MSCZ error"
        ));
        assert!(matches!(
            thumbnail("missing.mscz"),
            Err(ServiceError::InvalidPath(_))
        ));
        // Over the MSCZ cap: refused from its size, never read (sparse file).
        fs::File::create(root.join("huge.mscz"))?.set_len(1 << 32)?;
        assert!(matches!(
            thumbnail("huge.mscz"),
            Err(ServiceError::TooLarge { .. })
        ));
        Ok(())
    }

    #[test]
    fn scan_events_are_tagged_json() -> Result<(), serde_json::Error> {
        let progress = serde_json::to_value(ScanEvent::Progress {
            file: "a.gp5".to_owned(),
            current: 1,
            total: 2,
        })?;
        assert_eq!(progress["type"], "progress");
        assert_eq!(progress["current"], 1);
        let error = serde_json::to_value(ScanEvent::Error {
            message: "nope".to_owned(),
        })?;
        assert_eq!(error["type"], "error");
        let result = serde_json::to_value(ScanEvent::Result { groups: vec![] })?;
        assert_eq!(result["type"], "result");
        assert!(result["groups"].is_array());
        Ok(())
    }

    const FLAT: ScanOptions = ScanOptions {
        threshold: 0.85,
        recursive: false,
    };

    #[tokio::test]
    async fn a_second_duplicate_scan_is_refused_while_one_runs() -> std::io::Result<()> {
        let (_dir, root) = canonical_tempdir()?;
        let files = FileService::new(root.clone(), None);
        let dir = root.to_string_lossy().into_owned();

        // A scan in progress holds the slot.
        let running = Arc::clone(&files.dup_scan).try_acquire_owned();
        assert!(running.is_ok());
        assert!(matches!(
            files.scan_duplicates(&dir, FLAT),
            Err(ServiceError::Conflict(_))
        ));
        // Once it's over, a new scan starts and reports its result.
        drop(running);
        let mut events = files
            .scan_duplicates(&dir, FLAT)
            .map_err(std::io::Error::other)?;
        assert_eq!(
            events.recv().await,
            Some(ScanEvent::Result { groups: vec![] })
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_duplicate_scan_needs_a_folder_under_the_root() -> std::io::Result<()> {
        let (dir, base) = canonical_tempdir()?;
        let root = base.join("root");
        fs::create_dir_all(&root)?;
        let files = FileService::new(root.clone(), None);
        let scan = |path: &Path| files.scan_duplicates(&path.to_string_lossy(), FLAT);
        assert!(matches!(scan(dir.path()), Err(ServiceError::OutsideRoot)));
        assert!(matches!(
            scan(&root.join("missing")),
            Err(ServiceError::InvalidPath(_))
        ));
        // A refused request leaves the slot free.
        assert!(files.dup_scan.try_acquire().is_ok());
        Ok(())
    }

    #[tokio::test]
    async fn a_scan_reports_progress_then_the_result() -> std::io::Result<()> {
        let (_dir, root) = canonical_tempdir()?;
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        fs::copy(&demo, root.join("a.gp5"))?;
        fs::copy(&demo, root.join("b.gp5"))?;
        let files = FileService::new(root.clone(), None);
        let mut events = files
            .scan_duplicates(&root.to_string_lossy(), FLAT)
            .map_err(std::io::Error::other)?;
        let mut seen = Vec::new();
        while let Some(event) = events.recv().await {
            seen.push(event);
        }
        assert_eq!(seen.len(), 3, "{seen:?}");
        assert!(matches!(
            &seen[0],
            ScanEvent::Progress {
                current: 1,
                total: 2,
                ..
            }
        ));
        assert!(matches!(&seen[2], ScanEvent::Result { groups } if groups.len() == 1));
        Ok(())
    }

    #[test]
    fn a_book_of_tunes_lists_each() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        fs::write(root.join("one.abc"), "X:1\nT:Solo\nK:C\nC|\n")?;
        fs::write(
            root.join("two.abc"),
            "X:4\nT:First\nK:C\nC|\n\nX:9\nK:C\nD|\n",
        )?;
        let listing = list_dir(&root, None)?;
        let tunes: Vec<Option<Vec<(String, String)>>> = listing
            .entries
            .iter()
            .map(|entry| {
                entry.tunes.as_ref().map(|tunes| {
                    tunes
                        .iter()
                        .map(|tune| (tune.path.clone(), tune.title.clone()))
                        .collect()
                })
            })
            .collect();
        let book = root.join("two.abc").to_string_lossy().into_owned();
        assert_eq!(
            tunes,
            [
                None,
                Some(vec![
                    (format!("{book}#4"), "First".to_owned()),
                    (format!("{book}#9"), String::new()),
                ])
            ]
        );
        Ok(())
    }
}
