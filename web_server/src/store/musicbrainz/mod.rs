//! MusicBrainz metadata (docs/Roadmap-musicbrainz.md): artists, albums
//! (release groups) and songs (recordings) fetched from the MusicBrainz API
//! or imported from its JSON dumps, which file matches which, the crawler's
//! queue and the covers — in `guitar-io/musicbrainz.db` in the user *data*
//! folder (`%APPDATA%` on Windows, see [`crate::app_dirs`]).
//!
//! User data, not a cache: filling it takes hours of requests, so it's
//! migrated, never emptied, and it survives an index rebuild.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use thiserror::Error;

use crate::app_dirs::{Kind, app_dir};
use crate::store::index::root_range;

pub mod data;
pub mod keys;
pub mod stage;

const DB_FILE: &str = "musicbrainz.db";
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// An automatic match below this confidence (0–100) is "unsure": not shown
/// as fact, offered for correction.
pub const UNSURE_BELOW: i64 = 60;

/// Each step brings the schema from version `i` to `i + 1`; append only,
/// never edit a released step.
const MIGRATIONS: &[&str] = &[
    "
-- Keys (`*_key`) come from `keys.rs`: folded, decorations removed, letters
-- and digits only. JSON lists: genres as names, most voted first; links as
-- [{\"type\": \"discogs\", \"url\": \"…\"}]. `source`: 'api' or 'dump'.
-- Times in milliseconds since the Unix epoch.
CREATE TABLE mb_artist (
    mbid        TEXT    PRIMARY KEY,
    name        TEXT    NOT NULL,
    sort_name   TEXT    NOT NULL DEFAULT '',
    name_key    TEXT    NOT NULL,
    -- Person, Group, Orchestra, Choir, Character, Other.
    type        TEXT,
    -- ISO 3166-1 code.
    country     TEXT,
    area        TEXT,
    genres      TEXT    NOT NULL DEFAULT '[]',
    links       TEXT    NOT NULL DEFAULT '[]',
    source      TEXT    NOT NULL CHECK (source IN ('api', 'dump')),
    fetched_at  INTEGER NOT NULL
);
CREATE INDEX mb_artist_key ON mb_artist(name_key);

CREATE TABLE mb_artist_alias (
    artist_mbid TEXT NOT NULL,
    alias_key   TEXT NOT NULL,
    PRIMARY KEY (artist_mbid, alias_key)
);
CREATE INDEX mb_artist_alias_key ON mb_artist_alias(alias_key);

-- A release group.
CREATE TABLE mb_album (
    mbid               TEXT    PRIMARY KEY,
    artist_mbid        TEXT    NOT NULL,
    title              TEXT    NOT NULL,
    title_key          TEXT    NOT NULL,
    -- Album, Single, EP, Broadcast, Other.
    primary_type       TEXT,
    year               INTEGER,
    genres             TEXT    NOT NULL DEFAULT '[]',
    links              TEXT    NOT NULL DEFAULT '[]',
    -- A release of it with a front cover in the Cover Art Archive.
    cover_release_mbid TEXT,
    source             TEXT    NOT NULL CHECK (source IN ('api', 'dump')),
    fetched_at         INTEGER NOT NULL
);
CREATE INDEX mb_album_artist ON mb_album(artist_mbid, title_key);

-- A recording.
CREATE TABLE mb_song (
    mbid        TEXT    PRIMARY KEY,
    artist_mbid TEXT    NOT NULL,
    title       TEXT    NOT NULL,
    title_key   TEXT    NOT NULL,
    length_ms   INTEGER,
    -- The year it was first released (its earliest release group).
    year        INTEGER,
    genres      TEXT    NOT NULL DEFAULT '[]',
    -- The release group of that first release.
    album_mbid  TEXT,
    source      TEXT    NOT NULL CHECK (source IN ('api', 'dump')),
    fetched_at  INTEGER NOT NULL
);
CREATE INDEX mb_song_artist ON mb_song(artist_mbid, title_key);

-- Every question asked, answered or not, so none is asked twice. `key`:
-- the artist key; for an album or a song, the artist key, U+001F, then the
-- title key. No match (`result_mbid` NULL) is asked again after a while.
CREATE TABLE lookup (
    kind         TEXT    NOT NULL CHECK (kind IN ('artist', 'album', 'song')),
    key          TEXT    NOT NULL,
    result_mbid  TEXT,
    -- MusicBrainz's search score (0–100) of the result.
    score        INTEGER,
    looked_up_at INTEGER NOT NULL,
    PRIMARY KEY (kind, key)
);

-- What a score file is. A choice by hand (`chosen_by` 'user') is never
-- overwritten.
CREATE TABLE file_match (
    path        TEXT    PRIMARY KEY,
    artist_mbid TEXT,
    album_mbid  TEXT,
    song_mbid   TEXT,
    confidence  INTEGER NOT NULL CHECK (confidence BETWEEN 0 AND 100),
    chosen_by   TEXT    NOT NULL CHECK (chosen_by IN ('auto', 'user')),
    matched_at  INTEGER NOT NULL
);

-- The crawler's queue (higher priority first): survives a restart.
CREATE TABLE job (
    path      TEXT    PRIMARY KEY,
    priority  INTEGER NOT NULL,
    queued_at INTEGER NOT NULL
);
CREATE INDEX job_order ON job(priority DESC, queued_at);

-- A release group's cover, a thumbnail in the user cache folder; `missing`
-- when the Cover Art Archive has none.
CREATE TABLE cover (
    album_mbid TEXT    PRIMARY KEY,
    file       TEXT,
    missing    INTEGER NOT NULL DEFAULT 0,
    fetched_at INTEGER NOT NULL
);

-- `dump_folder` (e.g. 20261202-001001) and `dump_imported_at` once a dump
-- is imported.
CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
",
    "
-- The crawler needs each file's metadata (it may not be indexed: an
-- opened file, a favorite).
ALTER TABLE job ADD COLUMN artist TEXT;
ALTER TABLE job ADD COLUMN album TEXT;
ALTER TABLE job ADD COLUMN title TEXT;
-- Recording genres cost a request each and are rarely set: only fetched
-- for opened and starred scores. 0 until then.
ALTER TABLE mb_song ADD COLUMN genres_fetched INTEGER NOT NULL DEFAULT 0;
",
    "
-- The covers' size, to keep the cache under its cap.
ALTER TABLE cover ADD COLUMN bytes INTEGER NOT NULL DEFAULT 0;
CREATE INDEX cover_age ON cover(fetched_at);
",
    "
-- A dump import writes its passes here (keys as in mb_*), then swaps them
-- in once all succeeded; a failed import leaves mb_* as they were.
CREATE TABLE stage_artist (
    mbid      TEXT PRIMARY KEY,
    name      TEXT NOT NULL,
    sort_name TEXT NOT NULL DEFAULT '',
    name_key  TEXT NOT NULL,
    type      TEXT,
    country   TEXT,
    area      TEXT,
    genres    TEXT NOT NULL DEFAULT '[]',
    links     TEXT NOT NULL DEFAULT '[]'
);
CREATE TABLE stage_artist_alias (
    artist_mbid TEXT NOT NULL,
    alias_key   TEXT NOT NULL,
    PRIMARY KEY (artist_mbid, alias_key)
);
CREATE TABLE stage_album (
    mbid               TEXT PRIMARY KEY,
    artist_mbid        TEXT NOT NULL,
    title              TEXT NOT NULL,
    title_key          TEXT NOT NULL,
    primary_type       TEXT,
    year               INTEGER,
    genres             TEXT NOT NULL DEFAULT '[]',
    links              TEXT NOT NULL DEFAULT '[]',
    cover_release_mbid TEXT
);
CREATE TABLE stage_song (
    mbid        TEXT PRIMARY KEY,
    artist_mbid TEXT NOT NULL,
    title       TEXT NOT NULL,
    title_key   TEXT NOT NULL,
    length_ms   INTEGER,
    year        INTEGER,
    genres      TEXT NOT NULL DEFAULT '[]',
    album_mbid  TEXT
);
",
    "
-- Search finds files by their matched artist's or album's names.
CREATE INDEX file_match_artist ON file_match(artist_mbid);
CREATE INDEX file_match_album ON file_match(album_mbid);
",
    "
-- Correcting a match lists the songs with the file's title, any artist.
CREATE INDEX mb_song_title ON mb_song(title_key);
",
];

#[derive(Error, Debug)]
pub enum MusicBrainzError {
    #[error("musicbrainz database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("musicbrainz database: {0}")]
    Io(#[from] std::io::Error),
    #[error("musicbrainz database is version {found}, newer than this server knows ({known})")]
    TooNew { found: i32, known: i32 },
}

/// `guitar-io/musicbrainz.db` in the user data folder; `None` when there's
/// no home to put it in.
pub fn default_db_path() -> Option<PathBuf> {
    app_dir(Kind::Data).map(|dir| dir.join(DB_FILE))
}

/// The MusicBrainz metadata database.
#[derive(Debug)]
pub struct MusicBrainzDb {
    db_path: PathBuf,
}

impl MusicBrainzDb {
    /// Open (creating it and its folder if needed) the database at
    /// `db_path`, migrating it to this version. One from a newer server is
    /// refused rather than touched.
    pub fn open(db_path: &Path) -> Result<Self, MusicBrainzError> {
        if let Some(parent) = db_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        let db = Self {
            db_path: db_path.to_path_buf(),
        };
        let mut conn = db.connect()?;
        // The crawler writes while searches read.
        let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        migrate(&mut conn)?;
        Ok(db)
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn connect(&self) -> Result<Connection, MusicBrainzError> {
        let conn = Connection::open(&self.db_path)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        Ok(conn)
    }
}

/// The schema version this server writes.
pub fn schema_version() -> i32 {
    i32::try_from(MIGRATIONS.len()).unwrap_or(i32::MAX)
}

/// Apply the migrations the database hasn't had yet, in one transaction.
pub fn migrate(conn: &mut Connection) -> Result<(), MusicBrainzError> {
    let found: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let known = schema_version();
    if found > known {
        return Err(MusicBrainzError::TooNew { found, known });
    }
    let start = usize::try_from(found).unwrap_or(0);
    if start == MIGRATIONS.len() {
        return Ok(());
    }
    let tx = conn.transaction()?;
    for step in &MIGRATIONS[start..] {
        tx.execute_batch(step)?;
    }
    tx.execute_batch(&format!("PRAGMA user_version = {known}"))?;
    tx.commit()?;
    Ok(())
}

/// How full the database is, for `GET /api/musicbrainz/status`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub artists: u64,
    pub albums: u64,
    pub songs: u64,
    /// Score files under the root with a match.
    pub files_matched: u64,
    /// Of those, automatic matches below [`UNSURE_BELOW`].
    pub unsure: u64,
    /// Files waiting in the crawler's queue.
    pub queued: u64,
    /// The dump imported last, if any.
    pub dump: Option<DumpInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DumpInfo {
    /// Its folder on data.metabrainz.org (`20261202-001001`).
    pub folder: String,
    /// When it was imported (milliseconds since the Unix epoch).
    pub imported_at: Option<i64>,
}

/// The counts, files counted under `root` only.
pub fn counts(conn: &Connection, root: &Path) -> Result<Counts, MusicBrainzError> {
    let count = |sql: &str| -> Result<u64, MusicBrainzError> {
        let value: i64 = conn.query_row(sql, [], |row| row.get(0))?;
        Ok(u64::try_from(value).unwrap_or(0))
    };
    let (lower, upper) = root_range(root);
    let (files_matched, unsure): (i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(sum(chosen_by = 'auto' AND confidence < ?3), 0)
         FROM file_match WHERE path >= ?1 AND path < ?2",
        rusqlite::params![lower, upper, UNSURE_BELOW],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let meta = |key: &str| -> Result<Option<String>, MusicBrainzError> {
        Ok(conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    };
    let dump = meta("dump_folder")?.map(|folder| DumpInfo {
        folder,
        imported_at: meta("dump_imported_at")
            .ok()
            .flatten()
            .and_then(|value| value.parse().ok()),
    });
    Ok(Counts {
        artists: count("SELECT count(*) FROM mb_artist")?,
        albums: count("SELECT count(*) FROM mb_album")?,
        songs: count("SELECT count(*) FROM mb_song")?,
        files_matched: u64::try_from(files_matched).unwrap_or(0),
        unsure: u64::try_from(unsure).unwrap_or(0),
        queued: count("SELECT count(*) FROM job")?,
        dump,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn memory_db() -> Connection {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        migrate(&mut conn).expect("migrate");
        conn
    }

    const TABLES: [&str; 13] = [
        "stage_artist",
        "stage_artist_alias",
        "stage_album",
        "stage_song",
        "mb_artist",
        "mb_artist_alias",
        "mb_album",
        "mb_song",
        "lookup",
        "file_match",
        "job",
        "cover",
        "meta",
    ];

    #[test]
    fn a_new_database_has_every_table_at_the_latest_version() -> Result<(), MusicBrainzError> {
        let conn = memory_db();
        let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, schema_version());
        for table in TABLES {
            let rows: i64 =
                conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })?;
            assert_eq!(rows, 0, "{table}");
        }
        Ok(())
    }

    #[test]
    fn migrating_again_keeps_the_rows() -> Result<(), MusicBrainzError> {
        let mut conn = memory_db();
        conn.execute("INSERT INTO meta (key, value) VALUES ('k', 'v')", [])?;
        migrate(&mut conn)?;
        let rows: i64 = conn.query_row("SELECT count(*) FROM meta", [], |row| row.get(0))?;
        assert_eq!(rows, 1);
        Ok(())
    }

    #[test]
    fn a_newer_database_is_refused() -> Result<(), MusicBrainzError> {
        let mut conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA user_version = 99")?;
        assert!(matches!(
            migrate(&mut conn),
            Err(MusicBrainzError::TooNew { found: 99, .. })
        ));
        Ok(())
    }

    #[test]
    fn the_checks_refuse_bad_values() {
        let conn = memory_db();
        let bad_source = conn.execute(
            "INSERT INTO mb_artist (mbid, name, name_key, source, fetched_at) VALUES ('a', 'A', 'a', 'web', 1)",
            [],
        );
        assert!(bad_source.is_err());
        let bad_confidence = conn.execute(
            "INSERT INTO file_match (path, confidence, chosen_by, matched_at) VALUES ('/m/a.gp5', 101, 'auto', 1)",
            [],
        );
        assert!(bad_confidence.is_err());
    }

    #[test]
    fn counts_cover_the_root_and_the_unsure_matches() -> Result<(), MusicBrainzError> {
        let conn = memory_db();
        assert_eq!(counts(&conn, Path::new("/music"))?, Counts::default());
        conn.execute_batch(
            "INSERT INTO mb_artist (mbid, name, name_key, source, fetched_at)
                 VALUES ('a1', 'Queen', 'queen', 'api', 1);
             INSERT INTO mb_album (mbid, artist_mbid, title, title_key, source, fetched_at)
                 VALUES ('g1', 'a1', 'Innuendo', 'innuendo', 'dump', 1);
             INSERT INTO mb_song (mbid, artist_mbid, title, title_key, source, fetched_at)
                 VALUES ('r1', 'a1', 'Innuendo', 'innuendo', 'dump', 1),
                        ('r2', 'a1', 'Headlong', 'headlong', 'dump', 1);
             INSERT INTO file_match (path, confidence, chosen_by, matched_at)
                 VALUES ('/music/a.gp5', 95, 'auto', 1),
                        ('/music/b.gp5', 40, 'auto', 1),
                        ('/music/c.gp5', 40, 'user', 1),
                        ('/elsewhere/d.gp5', 10, 'auto', 1);
             INSERT INTO job (path, priority, queued_at) VALUES ('/music/e.gp5', 1, 1);
             INSERT INTO meta (key, value) VALUES ('dump_folder', '20261202-001001'),
                                                  ('dump_imported_at', '1764900000000');",
        )?;
        assert_eq!(
            counts(&conn, Path::new("/music"))?,
            Counts {
                artists: 1,
                albums: 1,
                songs: 2,
                files_matched: 3,
                unsure: 1,
                queued: 1,
                dump: Some(DumpInfo {
                    folder: "20261202-001001".to_owned(),
                    imported_at: Some(1_764_900_000_000),
                }),
            }
        );
        Ok(())
    }

    #[test]
    fn open_creates_the_folder_in_wal_mode() -> Result<(), MusicBrainzError> {
        let dir = tempfile::tempdir()?;
        let db = MusicBrainzDb::open(&dir.path().join("deep/musicbrainz.db"))?;
        assert!(db.db_path().is_file());
        let mode: String = db
            .connect()?
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        assert_eq!(mode, "wal");
        // Opening again keeps it as it is.
        MusicBrainzDb::open(db.db_path())?;
        Ok(())
    }

    #[test]
    fn the_default_path_is_in_the_guitar_io_data_folder() {
        if let Some(path) = default_db_path() {
            assert!(
                path.ends_with("guitar-io/musicbrainz.db"),
                "{}",
                path.display()
            );
        }
    }
}
