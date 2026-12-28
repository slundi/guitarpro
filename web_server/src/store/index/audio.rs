//! The audio files of the audio folders (Roadmap-audio-sync phase 1): a
//! table of the index database, so as rebuildable as the rest of it.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::search::fold_words;
use super::{IndexError, root_range};

/// Created where missing: an index from before it keeps its rows.
pub(super) const CREATE_AUDIO: &str = "
CREATE TABLE IF NOT EXISTS audio_files (
    id             INTEGER PRIMARY KEY,
    path           TEXT    NOT NULL UNIQUE,
    size           INTEGER NOT NULL,
    -- Modification time, nanoseconds since the Unix epoch.
    mtime          INTEGER NOT NULL,
    duration_ms    INTEGER,
    title          TEXT,
    artist         TEXT,
    album          TEXT,
    recording_mbid TEXT,
    artist_mbid    TEXT,
    -- As `files.artist_key` and `files.song_key`, so they meet.
    artist_key     TEXT,
    title_key      TEXT,
    -- An mp3 whose bitrate varies: browsers can't seek it as it is.
    vbr            INTEGER NOT NULL DEFAULT 0,
    -- Folded artist, title, album and file name.
    search_text    TEXT    NOT NULL,
    -- Why the file couldn't be read; NULL when it was.
    error          TEXT
);
CREATE INDEX IF NOT EXISTS audio_keys ON audio_files(artist_key, title_key);
CREATE INDEX IF NOT EXISTS audio_recording ON audio_files(recording_mbid);
";

const LAST_RUN: &str = "audio_last_run";

/// What a scan read of one file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioRecord {
    pub path: String,
    pub size: i64,
    pub mtime: i64,
    pub duration_ms: Option<u32>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub recording_mbid: Option<String>,
    pub artist_mbid: Option<String>,
    pub artist_key: Option<String>,
    pub title_key: Option<String>,
    pub vbr: bool,
    pub error: Option<String>,
}

impl AudioRecord {
    fn search_text(&self) -> String {
        let name = Path::new(&self.path)
            .file_stem()
            .and_then(|name| name.to_str());
        let parts = [
            self.artist.as_deref(),
            self.title.as_deref(),
            self.album.as_deref(),
            name,
        ];
        fold_words(&parts.into_iter().flatten().collect::<Vec<_>>().join(" "))
    }
}

/// A search result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AudioRow {
    pub id: i64,
    pub path: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u32>,
    pub recording_mbid: Option<String>,
    pub vbr: bool,
}

/// Every indexed file's size and modification time, to skip the unchanged.
pub fn known(conn: &Connection) -> Result<HashMap<String, (i64, i64)>, IndexError> {
    let mut statement = conn.prepare("SELECT path, size, mtime FROM audio_files")?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Add or update `record`; a file keeps its id.
pub fn write(conn: &Connection, record: &AudioRecord) -> Result<(), IndexError> {
    conn.prepare_cached(
        "INSERT INTO audio_files (path, size, mtime, duration_ms, title, artist, album,
             recording_mbid, artist_mbid, artist_key, title_key, vbr, search_text, error)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
         ON CONFLICT (path) DO UPDATE SET size = ?2, mtime = ?3, duration_ms = ?4,
             title = ?5, artist = ?6, album = ?7, recording_mbid = ?8, artist_mbid = ?9,
             artist_key = ?10, title_key = ?11, vbr = ?12, search_text = ?13, error = ?14",
    )?
    .execute(params![
        record.path,
        record.size,
        record.mtime,
        record.duration_ms,
        record.title,
        record.artist,
        record.album,
        record.recording_mbid,
        record.artist_mbid,
        record.artist_key,
        record.title_key,
        record.vbr,
        record.search_text(),
        record.error,
    ])?;
    Ok(())
}

pub fn remove(conn: &Connection, paths: &[String]) -> Result<(), IndexError> {
    let mut statement = conn.prepare("DELETE FROM audio_files WHERE path = ?1")?;
    for path in paths {
        statement.execute([path])?;
    }
    Ok(())
}

/// How many files are indexed under `roots`, and how many of them couldn't
/// be read. A file under two of them counts once.
pub fn counts(conn: &Connection, roots: &[impl AsRef<Path>]) -> Result<(u64, u64), IndexError> {
    let (filter, bounds) = under(roots, 1);
    let (files, failed): (i64, i64) = conn.query_row(
        &format!("SELECT count(*), count(error) FROM audio_files WHERE {filter}"),
        rusqlite::params_from_iter(bounds),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    // Counts are never negative.
    Ok((files.unsigned_abs(), failed.unsigned_abs()))
}

/// `path` under one of `roots`, its parameters numbered from `first`.
fn under(roots: &[impl AsRef<Path>], first: usize) -> (String, Vec<String>) {
    let mut clauses = Vec::with_capacity(roots.len());
    let mut bounds = Vec::with_capacity(roots.len() * 2);
    for root in roots {
        let number = first + bounds.len();
        clauses.push(format!("(path >= ?{number} AND path < ?{})", number + 1));
        let (lower, upper) = root_range(root.as_ref());
        bounds.extend([lower, upper]);
    }
    if clauses.is_empty() {
        return ("0".to_owned(), bounds);
    }
    (format!("({})", clauses.join(" OR ")), bounds)
}

/// The readable files under `roots` having every word of `query` (anywhere
/// in artist, title, album or file name), by artist then title.
pub fn search(
    conn: &Connection,
    roots: &[impl AsRef<Path>],
    query: &str,
    limit: usize,
) -> Result<Vec<AudioRow>, IndexError> {
    let (filter, mut values) = under(roots, 1);
    let mut clauses = vec![filter, "error IS NULL".to_owned()];
    // Folded words are letters and digits only: nothing to escape.
    for word in fold_words(query).split_whitespace() {
        values.push(format!("%{word}%"));
        clauses.push(format!("search_text LIKE ?{}", values.len()));
    }
    let mut statement = conn.prepare(&format!(
        "SELECT id, path, title, artist, album, duration_ms, recording_mbid, vbr
         FROM audio_files WHERE {}
         ORDER BY artist_key, title_key, path LIMIT {limit}",
        clauses.join(" AND ")
    ))?;
    let rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
        Ok(AudioRow {
            id: row.get(0)?,
            path: row.get(1)?,
            title: row.get(2)?,
            artist: row.get(3)?,
            album: row.get(4)?,
            duration_ms: row.get(5)?,
            recording_mbid: row.get(6)?,
            vbr: row.get(7)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// When the last scan ended (seconds since the Unix epoch).
pub fn last_run(conn: &Connection) -> Result<Option<i64>, IndexError> {
    let value: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [LAST_RUN], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(value.and_then(|value| value.parse().ok()))
}

pub fn set_last_run(conn: &Connection, when: i64) -> Result<(), IndexError> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = ?2",
        params![LAST_RUN, when.to_string()],
    )?;
    Ok(())
}
