//! Library index (Roadmap-web 10.3): a SQLite database of the scores under
//! `--root` — metadata, the 10.1 track indicators and duplicate-scan
//! fingerprints — searched by full text and filters without parsing the
//! files again.
//!
//! Every use opens its own connection (WAL mode), so searches run while an
//! index run writes. Indexing only happens on request
//! (`POST /api/index/rebuild`) and from the duplicate scan.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::Connection;
use serde::Serialize;
use thiserror::Error;

use crate::app_dirs::{Kind, app_dir};

pub mod melody;
pub mod record;
pub mod schema;
pub mod search;
pub mod store;

const DB_FILE: &str = "index.db";
/// How long a connection waits for another's write before giving up.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Error, Debug)]
pub enum IndexError {
    #[error("index database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("index: {0}")]
    Io(#[from] std::io::Error),
}

/// `index` in `score_server.toml`: `false`, or a database path (`true`
/// means the default location, so it reads as no setting).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexSetting {
    Disabled,
    Path(PathBuf),
}

/// Where the index lives, from the CLI flags and the config file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexLocation {
    Disabled,
    /// Asked for by path: failing to open it is a startup error.
    Explicit(PathBuf),
    /// The user cache folder: failing to open it only disables the index.
    Default,
}

/// `--no-index` wins, then `--index <path>`, then the config file, then the
/// default location.
pub fn choose_location(
    no_index: bool,
    cli_path: Option<PathBuf>,
    config: Option<IndexSetting>,
) -> IndexLocation {
    if no_index {
        return IndexLocation::Disabled;
    }
    if let Some(path) = cli_path {
        return IndexLocation::Explicit(path);
    }
    match config {
        Some(IndexSetting::Disabled) => IndexLocation::Disabled,
        Some(IndexSetting::Path(path)) => IndexLocation::Explicit(path),
        None => IndexLocation::Default,
    }
}

/// `guitar-io/index.db` in the user cache folder (`$XDG_CACHE_HOME` or
/// `~/.cache`; `%LOCALAPPDATA%` on Windows, see [`crate::app_dirs`]);
/// `None` when there's no home to put it in.
pub fn default_db_path() -> Option<PathBuf> {
    app_dir(Kind::Cache).map(|dir| dir.join(DB_FILE))
}

/// Where a run is at, for `GET /api/index/status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RunProgress {
    pub current: usize,
    pub total: usize,
}

/// The library index: its database and whether a run is going on.
#[derive(Debug)]
pub struct LibraryIndex {
    db_path: PathBuf,
    running: AtomicBool,
    progress: Mutex<Option<RunProgress>>,
}

impl LibraryIndex {
    /// Open (creating it and its folder if needed) the database at
    /// `db_path`, rebuilding its tables if they're from another schema.
    pub fn open(db_path: &Path) -> Result<Self, IndexError> {
        if let Some(parent) = db_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        let index = Self {
            db_path: db_path.to_path_buf(),
            running: AtomicBool::new(false),
            progress: Mutex::new(None),
        };
        schema::prepare(&index.connect()?)?;
        Ok(index)
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// A new connection, with foreign keys on and a busy timeout.
    ///
    /// `synchronous = NORMAL`: in WAL mode, commits skip the fsync (only a
    /// checkpoint does one), so an index run doesn't fsync once per batch.
    /// A power cut can lose the last commits but never corrupts the file —
    /// and the index can always be rebuilt from the scores.
    pub fn connect(&self) -> Result<Connection, IndexError> {
        let conn = Connection::open(&self.db_path)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        search::register_functions(&conn)?;
        Ok(conn)
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    /// Mark a run as started; `None` if one already is. The run ends when
    /// the guard is dropped.
    pub fn try_start(self: &Arc<Self>) -> Option<RunGuard> {
        self.running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| RunGuard {
                index: Arc::clone(self),
            })
    }

    pub fn progress(&self) -> Option<RunProgress> {
        self.progress.lock().ok().and_then(|progress| *progress)
    }

    fn set_progress(&self, value: Option<RunProgress>) {
        if let Ok(mut progress) = self.progress.lock() {
            *progress = value;
        }
    }
}

/// Holds the index's single run slot; frees it (and clears the progress)
/// when dropped, even if the run panics.
#[derive(Debug)]
pub struct RunGuard {
    index: Arc<LibraryIndex>,
}

impl RunGuard {
    pub fn index(&self) -> &LibraryIndex {
        &self.index
    }

    pub fn report(&self, progress: RunProgress) {
        self.index.set_progress(Some(progress));
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        self.index.set_progress(None);
        self.index.running.store(false, Ordering::Release);
    }
}

/// `root` as a path prefix: with a trailing separator, so `/music` doesn't
/// match `/musicals`.
pub fn root_prefix(root: &Path) -> String {
    let text = root.to_string_lossy();
    if text.ends_with(std::path::MAIN_SEPARATOR) {
        text.into_owned()
    } else {
        format!("{text}{}", std::path::MAIN_SEPARATOR)
    }
}

/// The paths under `root` as a half-open range, for SQL
/// `path >= ?1 AND path < ?2`: unlike `substr(path, …) = ?`, a range can use
/// the `UNIQUE(path)` B-tree index. The upper bound is the prefix with its
/// last character (the separator, `/` or `\`) bumped to the next one; with
/// SQLite's default BINARY collation, every path starting with the prefix
/// sorts inside the range and no other path does.
pub fn root_range(root: &Path) -> (String, String) {
    let lower = root_prefix(root);
    let mut upper = lower.clone();
    // The prefix always ends with an ASCII separator, so the bump stays a
    // single valid character.
    if let Some(last) = upper.pop() {
        upper.push(char::from_u32(u32::from(last) + 1).unwrap_or(char::MAX));
    }
    (lower, upper)
}

/// Now, in seconds since the Unix epoch.
pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_index_wins_over_everything() {
        let location = choose_location(
            true,
            Some(PathBuf::from("/cli.db")),
            Some(IndexSetting::Path(PathBuf::from("/config.db"))),
        );
        assert_eq!(location, IndexLocation::Disabled);
    }

    #[test]
    fn the_cli_path_wins_over_the_config() {
        for config in [
            None,
            Some(IndexSetting::Disabled),
            Some(IndexSetting::Path(PathBuf::from("/config.db"))),
        ] {
            assert_eq!(
                choose_location(false, Some(PathBuf::from("/cli.db")), config),
                IndexLocation::Explicit(PathBuf::from("/cli.db"))
            );
        }
    }

    #[test]
    fn the_config_decides_without_flags() {
        assert_eq!(
            choose_location(false, None, Some(IndexSetting::Disabled)),
            IndexLocation::Disabled
        );
        assert_eq!(
            choose_location(
                false,
                None,
                Some(IndexSetting::Path(PathBuf::from("/c.db")))
            ),
            IndexLocation::Explicit(PathBuf::from("/c.db"))
        );
        assert_eq!(choose_location(false, None, None), IndexLocation::Default);
    }

    #[test]
    fn the_default_path_is_in_the_guitar_io_cache() {
        if let Some(path) = default_db_path() {
            assert!(path.ends_with("guitar-io/index.db"), "{}", path.display());
        }
    }

    #[test]
    fn open_creates_the_folder_and_one_run_at_a_time() -> Result<(), IndexError> {
        let dir = tempfile::tempdir()?;
        let index = Arc::new(LibraryIndex::open(&dir.path().join("deep/er/index.db"))?);
        assert!(index.db_path().is_file());
        assert!(!index.is_running());

        let guard = index.try_start();
        assert!(guard.is_some());
        assert!(index.is_running());
        assert!(index.try_start().is_none(), "a second run must be refused");
        if let Some(guard) = &guard {
            guard.report(RunProgress {
                current: 1,
                total: 3,
            });
        }
        assert_eq!(
            index.progress(),
            Some(RunProgress {
                current: 1,
                total: 3
            })
        );
        drop(guard);
        assert!(!index.is_running());
        assert_eq!(index.progress(), None);
        assert!(index.try_start().is_some());
        Ok(())
    }

    #[test]
    fn root_prefix_ends_with_one_separator() {
        assert_eq!(root_prefix(Path::new("/music")), "/music/");
        assert_eq!(root_prefix(Path::new("/music/")), "/music/");
        assert_eq!(root_prefix(Path::new("/")), "/");
    }

    #[cfg(unix)]
    #[test]
    fn root_range_is_the_prefix_up_to_the_next_character() {
        assert_eq!(
            root_range(Path::new("/music")),
            ("/music/".to_owned(), "/music0".to_owned())
        );
        assert_eq!(root_range(Path::new("/")), ("/".to_owned(), "0".to_owned()));
    }

    /// The range selects exactly the paths under the root, through the
    /// `UNIQUE(path)` index.
    #[test]
    fn root_range_selects_the_root_and_uses_the_index() -> rusqlite::Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "CREATE TABLE files (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE)",
        )?;
        let sep = std::path::MAIN_SEPARATOR;
        let paths = [
            format!("{sep}music{sep}a.gp5"),
            format!("{sep}music{sep}sub{sep}b.gp"),
            format!("{sep}musicals{sep}c.gp5"),
            format!("{sep}music"),
            format!("{sep}music0x"),
        ];
        for path in &paths {
            conn.execute("INSERT INTO files (path) VALUES (?1)", [path])?;
        }
        let (lower, upper) = root_range(Path::new(&format!("{sep}music")));
        let mut statement =
            conn.prepare("SELECT path FROM files WHERE path >= ?1 AND path < ?2 ORDER BY path")?;
        let found: Vec<String> = statement
            .query_map([&lower, &upper], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        assert_eq!(found, paths[..2]);

        let plan: String = conn.query_row(
            "EXPLAIN QUERY PLAN SELECT path FROM files WHERE path >= ?1 AND path < ?2",
            [&lower, &upper],
            |row| row.get(3),
        )?;
        assert!(plan.starts_with("SEARCH"), "{plan}");
        Ok(())
    }
}
