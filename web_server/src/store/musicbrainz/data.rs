//! Reads and writes of the MusicBrainz database: the crawler's queue, the
//! lookup cache, the artists, albums and songs, and the files' matches.

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::MusicBrainzError;
use super::keys::{artist_key, title_key};

/// Queue priorities, highest first: a score opened, starred, shown in a
/// search page, then the whole library run.
pub const PRIORITY_OPENED: i64 = 40;
pub const PRIORITY_FAVORITE: i64 = 30;
pub const PRIORITY_SEARCH: i64 = 20;
pub const PRIORITY_LIBRARY: i64 = 10;

/// A "no match" is asked again after 90 days (MusicBrainz grows).
pub const NO_MATCH_RETRY_MS: i64 = 90 * 24 * 60 * 60 * 1000;

type Result<T> = std::result::Result<T, MusicBrainzError>;

/// Where a row came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Api,
    Dump,
}

impl Source {
    fn as_str(self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Dump => "dump",
        }
    }
}

// ── The crawler's queue ──────────────────────────────────────────────────────

/// A file to look up, with what its metadata says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub path: String,
    pub priority: i64,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
}

/// Queue `jobs` in their order (one transaction). A file already queued
/// keeps the higher priority (and moves up the queue when raised); its
/// metadata is refreshed. How many were written.
pub fn enqueue(conn: &mut Connection, jobs: &[Job], now: i64) -> Result<usize> {
    let tx = conn.transaction()?;
    {
        let mut insert = tx.prepare_cached(
            "INSERT INTO job (path, priority, queued_at, artist, album, title)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(path) DO UPDATE SET
                queued_at = CASE WHEN excluded.priority > job.priority
                                 THEN excluded.queued_at ELSE job.queued_at END,
                priority = max(job.priority, excluded.priority),
                artist = excluded.artist, album = excluded.album, title = excluded.title",
        )?;
        // One millisecond apart: a batch keeps its order.
        for (offset, job) in (0_i64..).zip(jobs) {
            insert.execute(params![
                job.path,
                job.priority,
                now + offset,
                job.artist,
                job.album,
                job.title
            ])?;
        }
    }
    tx.commit()?;
    Ok(jobs.len())
}

/// The next job: highest priority, then queued first.
pub fn next_job(conn: &Connection) -> Result<Option<Job>> {
    Ok(conn
        .query_row(
            "SELECT path, priority, artist, album, title FROM job
             ORDER BY priority DESC, queued_at LIMIT 1",
            [],
            |row| {
                Ok(Job {
                    path: row.get(0)?,
                    priority: row.get(1)?,
                    artist: row.get(2)?,
                    album: row.get(3)?,
                    title: row.get(4)?,
                })
            },
        )
        .optional()?)
}

pub fn remove_job(conn: &Connection, path: &str) -> Result<()> {
    conn.execute("DELETE FROM job WHERE path = ?1", [path])?;
    Ok(())
}

/// Forget the jobs of one priority (stopping the library run); how many.
pub fn remove_jobs_at(conn: &Connection, priority: i64) -> Result<usize> {
    Ok(conn.execute("DELETE FROM job WHERE priority = ?1", [priority])?)
}

/// How many jobs of one priority wait.
pub fn jobs_at(conn: &Connection, priority: i64) -> Result<u64> {
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM job WHERE priority = ?1",
        [priority],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// Which of `paths` have a match (one query, the paths as a JSON array).
pub fn matched_paths(conn: &Connection, paths: &[&str]) -> Result<HashSet<String>> {
    let list = serde_json::to_string(paths).unwrap_or_else(|_| "[]".to_owned());
    let mut statement = conn
        .prepare("SELECT path FROM file_match WHERE path IN (SELECT value FROM json_each(?1))")?;
    let rows = statement.query_map([list], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Every file with a match.
pub fn all_matched_paths(conn: &Connection) -> Result<HashSet<String>> {
    let mut statement = conn.prepare("SELECT path FROM file_match")?;
    let rows = statement.query_map([], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// ── The lookup cache ─────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookupKind {
    Artist,
    Album,
    Song,
}

impl LookupKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Artist => "artist",
            Self::Album => "album",
            Self::Song => "song",
        }
    }
}

/// A question asked before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookup {
    /// `None`: no match.
    pub result_mbid: Option<String>,
    pub score: Option<i64>,
    pub looked_up_at: i64,
}

impl Lookup {
    /// A "no match" old enough to ask again.
    pub fn is_stale(&self, now: i64) -> bool {
        self.result_mbid.is_none() && now - self.looked_up_at > NO_MATCH_RETRY_MS
    }
}

pub fn lookup(conn: &Connection, kind: LookupKind, key: &str) -> Result<Option<Lookup>> {
    Ok(conn
        .query_row(
            "SELECT result_mbid, score, looked_up_at FROM lookup WHERE kind = ?1 AND key = ?2",
            params![kind.as_str(), key],
            |row| {
                Ok(Lookup {
                    result_mbid: row.get(0)?,
                    score: row.get(1)?,
                    looked_up_at: row.get(2)?,
                })
            },
        )
        .optional()?)
}

pub fn put_lookup(
    conn: &Connection,
    kind: LookupKind,
    key: &str,
    result_mbid: Option<&str>,
    score: Option<i64>,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO lookup (kind, key, result_mbid, score, looked_up_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(kind, key) DO UPDATE SET result_mbid = excluded.result_mbid,
            score = excluded.score, looked_up_at = excluded.looked_up_at",
        params![kind.as_str(), key, result_mbid, score, now],
    )?;
    Ok(())
}

// ── Artists, albums, songs ───────────────────────────────────────────────────

/// An external link (Discogs, Wikidata, the official homepage…).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    #[serde(rename = "type")]
    pub link_type: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Artist {
    pub mbid: String,
    pub name: String,
    pub sort_name: String,
    /// Person, Group, Orchestra, Choir, Character, Other.
    pub artist_type: Option<String>,
    pub country: Option<String>,
    pub area: Option<String>,
    /// Most voted first.
    pub genres: Vec<String>,
    pub links: Vec<Link>,
    /// Other names ("Guns and Roses", "クイーン").
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Album {
    pub mbid: String,
    pub artist_mbid: String,
    pub title: String,
    pub primary_type: Option<String>,
    pub year: Option<i64>,
    pub genres: Vec<String>,
    pub links: Vec<Link>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Song {
    pub mbid: String,
    pub artist_mbid: String,
    pub title: String,
    pub length_ms: Option<i64>,
    /// The year it was first released.
    pub year: Option<i64>,
    /// The release group of that first release (or the file's album).
    pub album_mbid: Option<String>,
    /// `None`: not fetched (a written song keeps the genres it had).
    pub genres: Option<Vec<String>>,
}

fn to_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "[]".to_owned())
}

/// Write an artist and its alias keys (its name and sort name count as
/// aliases too: "Beatles, The").
pub fn put_artist(conn: &mut Connection, artist: &Artist, source: Source, now: i64) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO mb_artist (mbid, name, sort_name, name_key, type, country, area, genres,
                                links, source, fetched_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(mbid) DO UPDATE SET name = excluded.name, sort_name = excluded.sort_name,
            name_key = excluded.name_key, type = excluded.type, country = excluded.country,
            area = excluded.area, genres = excluded.genres, links = excluded.links,
            source = excluded.source, fetched_at = excluded.fetched_at",
        params![
            artist.mbid,
            artist.name,
            artist.sort_name,
            artist_key(&artist.name),
            artist.artist_type,
            artist.country,
            artist.area,
            to_json(&artist.genres),
            to_json(&artist.links),
            source.as_str(),
            now
        ],
    )?;
    tx.execute(
        "DELETE FROM mb_artist_alias WHERE artist_mbid = ?1",
        [&artist.mbid],
    )?;
    {
        let mut alias = tx.prepare_cached(
            "INSERT OR IGNORE INTO mb_artist_alias (artist_mbid, alias_key) VALUES (?1, ?2)",
        )?;
        let names = std::iter::once(&artist.sort_name).chain(&artist.aliases);
        for key in names.map(|name| artist_key(name)) {
            if !key.is_empty() {
                alias.execute(params![artist.mbid, key])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn has_artist(conn: &Connection, mbid: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM mb_artist WHERE mbid = ?1",
            [mbid],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// The artists whose name or an alias has `key`.
pub fn artists_by_key(conn: &Connection, key: &str) -> Result<Vec<String>> {
    let mut statement = conn.prepare(
        "SELECT mbid FROM mb_artist WHERE name_key = ?1
         UNION SELECT artist_mbid FROM mb_artist_alias WHERE alias_key = ?1",
    )?;
    let rows = statement.query_map([key], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn put_album(conn: &Connection, album: &Album, source: Source, now: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO mb_album (mbid, artist_mbid, title, title_key, primary_type, year, genres,
                               links, source, fetched_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(mbid) DO UPDATE SET artist_mbid = excluded.artist_mbid,
            title = excluded.title, title_key = excluded.title_key,
            primary_type = excluded.primary_type, year = excluded.year,
            genres = excluded.genres, links = excluded.links, source = excluded.source,
            fetched_at = excluded.fetched_at",
        params![
            album.mbid,
            album.artist_mbid,
            album.title,
            title_key(&album.title),
            album.primary_type,
            album.year,
            to_json(&album.genres),
            to_json(&album.links),
            source.as_str(),
            now
        ],
    )?;
    Ok(())
}

pub fn has_album(conn: &Connection, mbid: &str) -> Result<bool> {
    Ok(conn
        .query_row("SELECT 1 FROM mb_album WHERE mbid = ?1", [mbid], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Write a song. Without genres (`None`), one already written keeps its
/// genres.
pub fn put_song(conn: &Connection, song: &Song, source: Source, now: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO mb_song (mbid, artist_mbid, title, title_key, length_ms, year, genres,
                              album_mbid, source, fetched_at, genres_fetched)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, coalesce(?7, '[]'), ?8, ?9, ?10, ?11)
         ON CONFLICT(mbid) DO UPDATE SET artist_mbid = excluded.artist_mbid,
            title = excluded.title, title_key = excluded.title_key,
            length_ms = excluded.length_ms, year = excluded.year,
            genres = CASE WHEN ?7 IS NULL THEN mb_song.genres ELSE excluded.genres END,
            genres_fetched = max(mb_song.genres_fetched, excluded.genres_fetched),
            album_mbid = excluded.album_mbid, source = excluded.source,
            fetched_at = excluded.fetched_at",
        params![
            song.mbid,
            song.artist_mbid,
            song.title,
            title_key(&song.title),
            song.length_ms,
            song.year,
            song.genres.as_ref().map(to_json),
            song.album_mbid,
            source.as_str(),
            now,
            song.genres.is_some()
        ],
    )?;
    Ok(())
}

pub fn song(conn: &Connection, mbid: &str) -> Result<Option<Song>> {
    Ok(conn
        .query_row(
            "SELECT mbid, artist_mbid, title, length_ms, year, album_mbid, genres, genres_fetched
             FROM mb_song WHERE mbid = ?1",
            [mbid],
            |row| {
                let genres: String = row.get(6)?;
                let fetched: bool = row.get(7)?;
                Ok(Song {
                    mbid: row.get(0)?,
                    artist_mbid: row.get(1)?,
                    title: row.get(2)?,
                    length_ms: row.get(3)?,
                    year: row.get(4)?,
                    album_mbid: row.get(5)?,
                    genres: fetched.then(|| serde_json::from_str(&genres).unwrap_or_default()),
                })
            },
        )
        .optional()?)
}

fn json_list<T: serde::de::DeserializeOwned>(text: &str) -> Vec<T> {
    serde_json::from_str(text).unwrap_or_default()
}

pub fn artist(conn: &Connection, mbid: &str) -> Result<Option<Artist>> {
    Ok(conn
        .query_row(
            "SELECT mbid, name, sort_name, type, country, area, genres, links
             FROM mb_artist WHERE mbid = ?1",
            [mbid],
            |row| {
                Ok(Artist {
                    mbid: row.get(0)?,
                    name: row.get(1)?,
                    sort_name: row.get(2)?,
                    artist_type: row.get(3)?,
                    country: row.get(4)?,
                    area: row.get(5)?,
                    genres: json_list(&row.get::<_, String>(6)?),
                    links: json_list(&row.get::<_, String>(7)?),
                    aliases: Vec::new(),
                })
            },
        )
        .optional()?)
}

/// An album, and a release of it with a front cover (dump imports know it).
pub fn album(conn: &Connection, mbid: &str) -> Result<Option<(Album, Option<String>)>> {
    Ok(conn
        .query_row(
            "SELECT mbid, artist_mbid, title, primary_type, year, genres, links, cover_release_mbid
             FROM mb_album WHERE mbid = ?1",
            [mbid],
            |row| {
                Ok((
                    Album {
                        mbid: row.get(0)?,
                        artist_mbid: row.get(1)?,
                        title: row.get(2)?,
                        primary_type: row.get(3)?,
                        year: row.get(4)?,
                        genres: json_list(&row.get::<_, String>(5)?),
                        links: json_list(&row.get::<_, String>(6)?),
                    },
                    row.get(7)?,
                ))
            },
        )
        .optional()?)
}

// ── Matching from what the database knows (after a dump import) ──────────────

fn json_array(values: &[String]) -> String {
    serde_json::to_string(values).unwrap_or_else(|_| "[]".to_owned())
}

/// The earliest released song called `title_key` by one of `artists`: its
/// id, artist and album.
pub fn song_by_title(
    conn: &Connection,
    artists: &[String],
    title_key: &str,
) -> Result<Option<(String, String, Option<String>)>> {
    Ok(conn
        .query_row(
            "SELECT mbid, artist_mbid, album_mbid FROM mb_song
             WHERE title_key = ?1 AND artist_mbid IN (SELECT value FROM json_each(?2))
             ORDER BY year IS NULL, year, mbid LIMIT 1",
            params![title_key, json_array(artists)],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?)
}

/// Of `artists` (namesakes), the one with most albums; `None` when none has
/// any (too unsure to choose).
pub fn artist_with_most_albums(conn: &Connection, artists: &[String]) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT artist_mbid FROM mb_album WHERE artist_mbid IN (SELECT value FROM json_each(?1))
             GROUP BY artist_mbid ORDER BY count(*) DESC, artist_mbid LIMIT 1",
            [json_array(artists)],
            |row| row.get(0),
        )
        .optional()?)
}

/// The artist's album called `title_key`: a studio album first, then the
/// earliest.
pub fn album_by_title(
    conn: &Connection,
    artist_mbid: &str,
    title_key: &str,
) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT mbid FROM mb_album WHERE artist_mbid = ?1 AND title_key = ?2
             ORDER BY primary_type IS NOT 'Album', year IS NULL, year, mbid LIMIT 1",
            params![artist_mbid, title_key],
            |row| row.get(0),
        )
        .optional()?)
}

// ── Covers ───────────────────────────────────────────────────────────────────

/// What is known of an album's cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    /// The file in the covers folder; `None` when there's no cover.
    pub file: Option<String>,
    pub fetched_at: i64,
}

impl Cover {
    /// A "no cover" old enough to ask again.
    pub fn is_stale(&self, now: i64) -> bool {
        self.file.is_none() && now - self.fetched_at > NO_MATCH_RETRY_MS
    }
}

pub fn cover(conn: &Connection, album_mbid: &str) -> Result<Option<Cover>> {
    Ok(conn
        .query_row(
            "SELECT file, fetched_at FROM cover WHERE album_mbid = ?1",
            [album_mbid],
            |row| {
                Ok(Cover {
                    file: row.get(0)?,
                    fetched_at: row.get(1)?,
                })
            },
        )
        .optional()?)
}

/// Record a cover saved as `file` (`bytes` long), or that there's none.
pub fn put_cover(
    conn: &Connection,
    album_mbid: &str,
    file: Option<&str>,
    bytes: u64,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO cover (album_mbid, file, missing, bytes, fetched_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(album_mbid) DO UPDATE SET file = excluded.file, missing = excluded.missing,
            bytes = excluded.bytes, fetched_at = excluded.fetched_at",
        params![
            album_mbid,
            file,
            file.is_none(),
            i64::try_from(bytes).unwrap_or(i64::MAX),
            now
        ],
    )?;
    Ok(())
}

/// The covers to drop to bring the cache under `cap` bytes, oldest fetched
/// first (but never `keep`): their album and file. Their rows are deleted.
pub fn evict_covers(conn: &mut Connection, cap: u64, keep: &str) -> Result<Vec<(String, String)>> {
    let tx = conn.transaction()?;
    let total: i64 = tx.query_row("SELECT coalesce(sum(bytes), 0) FROM cover", [], |row| {
        row.get(0)
    })?;
    let mut over = u64::try_from(total).unwrap_or(0).saturating_sub(cap);
    let mut dropped = Vec::new();
    if over > 0 {
        let mut oldest = tx.prepare(
            "SELECT album_mbid, file, bytes FROM cover
             WHERE file IS NOT NULL AND album_mbid != ?1 ORDER BY fetched_at, album_mbid",
        )?;
        let rows = oldest.query_map([keep], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (album_mbid, file, bytes) = row?;
            dropped.push((album_mbid, file));
            over = over.saturating_sub(u64::try_from(bytes).unwrap_or(0));
            if over == 0 {
                break;
            }
        }
        drop(oldest);
        let mut delete = tx.prepare("DELETE FROM cover WHERE album_mbid = ?1")?;
        for (album_mbid, _) in &dropped {
            delete.execute([album_mbid])?;
        }
    }
    tx.commit()?;
    Ok(dropped)
}

/// The album of each of `paths` whose cover may be shown (an album is
/// known, and isn't known to have no cover), by path.
pub fn cover_albums(
    conn: &Connection,
    paths: &[&str],
) -> Result<std::collections::HashMap<String, String>> {
    let list = serde_json::to_string(paths).unwrap_or_else(|_| "[]".to_owned());
    let mut statement = conn.prepare(
        "SELECT m.path, m.album_mbid FROM file_match m
         JOIN mb_album a ON a.mbid = m.album_mbid
         LEFT JOIN cover c ON c.album_mbid = m.album_mbid
         WHERE m.path IN (SELECT value FROM json_each(?1)) AND coalesce(c.missing, 0) = 0",
    )?;
    let rows = statement.query_map([list], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// SQL: the `file_match` row `alias` counts as fact, chosen by hand or
/// automatic at [`super::UNSURE_BELOW`] or above (an unsure match is
/// treated as none by search and grouping).
pub fn sure_match_sql(alias: &str) -> String {
    format!(
        "({alias}.chosen_by = 'user' OR {alias}.confidence >= {})",
        super::UNSURE_BELOW
    )
}

/// What a file's sure match tells the rows (search, favorites, licks).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MatchDetails {
    /// The MusicBrainz artist's name and album's title (the groups'
    /// names).
    pub artist: Option<String>,
    /// The artist's MBID (what pins it).
    pub artist_mbid: Option<String>,
    pub album: Option<String>,
    /// The song's first release year.
    pub year: Option<u16>,
    pub length_ms: Option<i64>,
    /// The song's title (what "Use MusicBrainz names" writes).
    pub title: Option<String>,
}

/// The sure matches' details of `paths`, by path. `schema` is where the
/// tables are: `main` on a MusicBrainz connection, `mb` when attached to
/// the index's.
pub fn match_details(
    conn: &Connection,
    schema: &str,
    paths: &[&str],
) -> rusqlite::Result<std::collections::HashMap<String, MatchDetails>> {
    if paths.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let list = serde_json::to_string(paths).unwrap_or_else(|_| "[]".to_owned());
    let mut statement = conn.prepare(&format!(
        "SELECT fm.path, ma.name, mal.title, ms.year, ms.length_ms, ma.mbid, ms.title
         FROM {schema}.file_match fm
         LEFT JOIN {schema}.mb_artist ma ON ma.mbid = fm.artist_mbid
         LEFT JOIN {schema}.mb_album mal ON mal.mbid = fm.album_mbid
         LEFT JOIN {schema}.mb_song ms ON ms.mbid = fm.song_mbid
         WHERE fm.path IN (SELECT value FROM json_each(?1)) AND {}",
        sure_match_sql("fm")
    ))?;
    let rows = statement.query_map([list], |row| {
        Ok((
            row.get::<_, String>(0)?,
            MatchDetails {
                artist: row.get(1)?,
                album: row.get(2)?,
                year: row
                    .get::<_, Option<i64>>(3)?
                    .and_then(|year| u16::try_from(year).ok()),
                length_ms: row.get(4)?,
                artist_mbid: row.get(5)?,
                title: row.get(6)?,
            },
        ))
    })?;
    rows.collect()
}

/// Whether a job for `path` waits.
pub fn is_queued(conn: &Connection, path: &str) -> Result<bool> {
    Ok(conn
        .query_row("SELECT 1 FROM job WHERE path = ?1", [path], |_| Ok(()))
        .optional()?
        .is_some())
}

// ── Matches ──────────────────────────────────────────────────────────────────

/// What a file is (any part may be unknown).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Match {
    pub artist_mbid: Option<String>,
    pub album_mbid: Option<String>,
    pub song_mbid: Option<String>,
    /// 0–100.
    pub confidence: i64,
}

/// Write an automatic match; a choice made by hand is kept. Whether it was
/// written.
pub fn put_auto_match(conn: &Connection, path: &str, found: &Match, now: i64) -> Result<bool> {
    let written = conn.execute(
        "INSERT INTO file_match (path, artist_mbid, album_mbid, song_mbid, confidence, chosen_by,
                                 matched_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'auto', ?6)
         ON CONFLICT(path) DO UPDATE SET artist_mbid = excluded.artist_mbid,
            album_mbid = excluded.album_mbid, song_mbid = excluded.song_mbid,
            confidence = excluded.confidence, matched_at = excluded.matched_at
         WHERE file_match.chosen_by = 'auto'",
        params![
            path,
            found.artist_mbid,
            found.album_mbid,
            found.song_mbid,
            found.confidence.clamp(0, 100),
            now
        ],
    )?;
    Ok(written > 0)
}

/// The file at `from` was renamed to `to`: its match and its queued lookup
/// follow it (replacing any left at `to`).
pub fn move_file(conn: &mut Connection, from: &str, to: &str) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE OR REPLACE file_match SET path = ?2 WHERE path = ?1",
        params![from, to],
    )?;
    tx.execute(
        "UPDATE OR REPLACE job SET path = ?2 WHERE path = ?1",
        params![from, to],
    )?;
    tx.commit()?;
    Ok(())
}

/// Forget a file's automatic match (its metadata changed, so it is looked up
/// again); one chosen by hand is kept. Whether one was forgotten.
pub fn forget_auto_match(conn: &Connection, path: &str) -> Result<bool> {
    Ok(conn.execute(
        "DELETE FROM file_match WHERE path = ?1 AND chosen_by = 'auto'",
        [path],
    )? > 0)
}

/// A file's match and whether it was chosen by hand.
pub fn file_match(conn: &Connection, path: &str) -> Result<Option<(Match, bool)>> {
    Ok(conn
        .query_row(
            "SELECT artist_mbid, album_mbid, song_mbid, confidence, chosen_by = 'user'
             FROM file_match WHERE path = ?1",
            [path],
            |row| {
                Ok((
                    Match {
                        artist_mbid: row.get(0)?,
                        album_mbid: row.get(1)?,
                        song_mbid: row.get(2)?,
                        confidence: row.get(3)?,
                    },
                    row.get(4)?,
                ))
            },
        )
        .optional()?)
}

// ── Corrections ──────────────────────────────────────────────────────────────

/// An album as a correction offers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlbumBrief {
    pub mbid: String,
    pub title: String,
    #[serde(rename = "type")]
    pub primary_type: Option<String>,
    pub year: Option<i64>,
}

/// A known song with its artist's name and its album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongRow {
    pub song: Song,
    pub artist_name: Option<String>,
    pub album: Option<AlbumBrief>,
}

/// The known songs called `title_key` (any artist), the earliest first.
pub fn songs_titled(conn: &Connection, title_key: &str, limit: u32) -> Result<Vec<SongRow>> {
    let mut statement = conn.prepare(
        "SELECT s.mbid, s.artist_mbid, s.title, s.length_ms, s.year, s.album_mbid, a.name,
                al.title, al.primary_type, al.year
         FROM mb_song s
         LEFT JOIN mb_artist a ON a.mbid = s.artist_mbid
         LEFT JOIN mb_album al ON al.mbid = s.album_mbid
         WHERE s.title_key = ?1
         ORDER BY s.year IS NULL, s.year, s.mbid LIMIT ?2",
    )?;
    let rows = statement.query_map(params![title_key, limit], |row| {
        let album_mbid: Option<String> = row.get(5)?;
        let album_title: Option<String> = row.get(7)?;
        Ok(SongRow {
            song: Song {
                mbid: row.get(0)?,
                artist_mbid: row.get(1)?,
                title: row.get(2)?,
                length_ms: row.get(3)?,
                year: row.get(4)?,
                album_mbid: album_mbid.clone(),
                genres: None,
            },
            artist_name: row.get(6)?,
            album: match (album_mbid, album_title) {
                (Some(mbid), Some(title)) => Some(AlbumBrief {
                    mbid,
                    title,
                    primary_type: row.get(8)?,
                    year: row.get(9)?,
                }),
                _ => None,
            },
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// An artist as a correction offers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArtistBrief {
    pub mbid: String,
    pub name: String,
    #[serde(rename = "type")]
    pub artist_type: Option<String>,
    pub country: Option<String>,
    pub area: Option<String>,
    /// Its albums known here.
    pub albums: u64,
}

/// The known artists among `mbids`, with the most albums first.
pub fn artist_briefs(conn: &Connection, mbids: &[String]) -> Result<Vec<ArtistBrief>> {
    let mut statement = conn.prepare(
        "SELECT a.mbid, a.name, a.type, a.country, a.area,
                (SELECT count(*) FROM mb_album al WHERE al.artist_mbid = a.mbid)
         FROM mb_artist a WHERE a.mbid IN (SELECT value FROM json_each(?1))
         ORDER BY 6 DESC, a.name, a.mbid",
    )?;
    let rows = statement.query_map([json_array(mbids)], |row| {
        Ok(ArtistBrief {
            mbid: row.get(0)?,
            name: row.get(1)?,
            artist_type: row.get(2)?,
            country: row.get(3)?,
            area: row.get(4)?,
            albums: u64::try_from(row.get::<_, i64>(5)?).unwrap_or(0),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The artist's known albums: studio albums first, then by year.
pub fn artist_albums(conn: &Connection, artist_mbid: &str) -> Result<Vec<AlbumBrief>> {
    let mut statement = conn.prepare(
        "SELECT mbid, title, primary_type, year FROM mb_album WHERE artist_mbid = ?1
         ORDER BY primary_type IS NOT 'Album', year IS NULL, year, title, mbid",
    )?;
    let rows = statement.query_map([artist_mbid], |row| {
        Ok(AlbumBrief {
            mbid: row.get(0)?,
            title: row.get(1)?,
            primary_type: row.get(2)?,
            year: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Of `paths`, those whose match was chosen by hand, with it.
pub fn chosen_by_hand(
    conn: &Connection,
    paths: &[&str],
) -> Result<std::collections::HashMap<String, Match>> {
    let mut statement = conn.prepare(
        "SELECT path, artist_mbid, album_mbid, song_mbid, confidence FROM file_match
         WHERE chosen_by = 'user' AND path IN (SELECT value FROM json_each(?1))",
    )?;
    let rows = statement.query_map([to_json(&paths)], |row| {
        Ok((
            row.get(0)?,
            Match {
                artist_mbid: row.get(1)?,
                album_mbid: row.get(2)?,
                song_mbid: row.get(3)?,
                confidence: row.get(4)?,
            },
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Write a match chosen by hand for each of `paths` (one transaction): it
/// replaces any other and is never overwritten by the crawler. All its
/// parts `None`: the file isn't on MusicBrainz. How many were written.
pub fn put_user_match(
    conn: &mut Connection,
    paths: &[String],
    found: &Match,
    now: i64,
) -> Result<usize> {
    let tx = conn.transaction()?;
    {
        let mut statement = tx.prepare(
            "INSERT INTO file_match (path, artist_mbid, album_mbid, song_mbid, confidence,
                                     chosen_by, matched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'user', ?6)
             ON CONFLICT(path) DO UPDATE SET artist_mbid = excluded.artist_mbid,
                album_mbid = excluded.album_mbid, song_mbid = excluded.song_mbid,
                confidence = excluded.confidence, chosen_by = 'user',
                matched_at = excluded.matched_at",
        )?;
        for path in paths {
            statement.execute(params![
                path,
                found.artist_mbid,
                found.album_mbid,
                found.song_mbid,
                found.confidence.clamp(0, 100),
                now
            ])?;
            tx.execute("DELETE FROM job WHERE path = ?1", [path])?;
        }
    }
    tx.commit()?;
    Ok(paths.len())
}

/// An unsure automatic match, with what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsureMatch {
    pub path: String,
    pub confidence: i64,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_mbid: Option<String>,
    pub song: Option<String>,
    pub year: Option<i64>,
}

/// A page of the unsure automatic matches of files in [lower, upper) (the
/// root's range), least sure first; and how many there are.
pub fn unsure_page(
    conn: &Connection,
    (lower, upper): (&str, &str),
    limit: u32,
    offset: u32,
) -> Result<(u64, Vec<UnsureMatch>)> {
    const UNSURE: &str = "fm.chosen_by = 'auto' AND fm.confidence < ?3
                          AND fm.path >= ?1 AND fm.path < ?2";
    let total: i64 = conn.query_row(
        &format!("SELECT count(*) FROM file_match fm WHERE {UNSURE}"),
        params![lower, upper, super::UNSURE_BELOW],
        |row| row.get(0),
    )?;
    let mut statement = conn.prepare(&format!(
        "SELECT fm.path, fm.confidence, a.name, al.title, fm.album_mbid, s.title, s.year
         FROM file_match fm
         LEFT JOIN mb_artist a ON a.mbid = fm.artist_mbid
         LEFT JOIN mb_album al ON al.mbid = fm.album_mbid
         LEFT JOIN mb_song s ON s.mbid = fm.song_mbid
         WHERE {UNSURE}
         ORDER BY fm.confidence, fm.path LIMIT ?4 OFFSET ?5"
    ))?;
    let rows = statement.query_map(
        params![lower, upper, super::UNSURE_BELOW, limit, offset],
        |row| {
            Ok(UnsureMatch {
                path: row.get(0)?,
                confidence: row.get(1)?,
                artist: row.get(2)?,
                album: row.get(3)?,
                album_mbid: row.get(4)?,
                song: row.get(5)?,
                year: row.get(6)?,
            })
        },
    )?;
    Ok((
        u64::try_from(total).unwrap_or(0),
        rows.collect::<rusqlite::Result<_>>()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::musicbrainz::tests::memory_db;

    fn job(path: &str, priority: i64) -> Job {
        Job {
            path: path.to_owned(),
            priority,
            artist: Some("Queen".to_owned()),
            album: None,
            title: Some(path.to_owned()),
        }
    }

    #[test]
    fn the_queue_serves_the_highest_priority_then_the_oldest() -> Result<()> {
        let mut conn = memory_db();
        assert_eq!(next_job(&conn)?, None);
        enqueue(
            &mut conn,
            &[job("/a", PRIORITY_LIBRARY), job("/b", PRIORITY_LIBRARY)],
            100,
        )?;
        enqueue(&mut conn, &[job("/c", PRIORITY_SEARCH)], 200)?;
        assert_eq!(next_job(&conn)?.map(|job| job.path), Some("/c".to_owned()));
        remove_job(&conn, "/c")?;
        assert_eq!(next_job(&conn)?.map(|job| job.path), Some("/a".to_owned()));
        Ok(())
    }

    #[test]
    fn queuing_again_keeps_the_higher_priority() -> Result<()> {
        let mut conn = memory_db();
        enqueue(
            &mut conn,
            &[job("/a", PRIORITY_LIBRARY), job("/b", PRIORITY_LIBRARY)],
            100,
        )?;
        // Raised: moves up and gets the new metadata.
        let mut raised = job("/b", PRIORITY_OPENED);
        raised.album = Some("Innuendo".to_owned());
        enqueue(&mut conn, &[raised], 300)?;
        let next = next_job(&conn)?;
        assert_eq!(next.as_ref().map(|job| job.priority), Some(PRIORITY_OPENED));
        assert_eq!(next.and_then(|job| job.album), Some("Innuendo".to_owned()));
        // Lowered: stays where it was.
        enqueue(&mut conn, &[job("/b", PRIORITY_SEARCH)], 400)?;
        assert_eq!(
            next_job(&conn)?.map(|job| job.priority),
            Some(PRIORITY_OPENED)
        );
        assert_eq!(jobs_at(&conn, PRIORITY_LIBRARY)?, 1);
        assert_eq!(remove_jobs_at(&conn, PRIORITY_LIBRARY)?, 1);
        assert_eq!(jobs_at(&conn, PRIORITY_LIBRARY)?, 0);
        Ok(())
    }

    #[test]
    fn lookups_remember_answers_and_no_matches() -> Result<()> {
        let conn = memory_db();
        assert_eq!(
            lookup(&conn, LookupKind::Song, "queen\u{1f}innuendo")?,
            None
        );
        put_lookup(
            &conn,
            LookupKind::Song,
            "queen\u{1f}innuendo",
            Some("r1"),
            Some(100),
            5,
        )?;
        put_lookup(&conn, LookupKind::Artist, "nobody", None, None, 5)?;
        let found = lookup(&conn, LookupKind::Song, "queen\u{1f}innuendo")?;
        assert_eq!(
            found.as_ref().and_then(|hit| hit.result_mbid.as_deref()),
            Some("r1")
        );
        let none = lookup(&conn, LookupKind::Artist, "nobody")?.expect("asked");
        assert!(!none.is_stale(5 + NO_MATCH_RETRY_MS));
        assert!(none.is_stale(6 + NO_MATCH_RETRY_MS));
        assert!(
            found.is_some_and(|hit| !hit.is_stale(i64::MAX)),
            "an answer never goes stale"
        );
        Ok(())
    }

    #[test]
    fn artists_are_found_by_name_sort_name_or_alias() -> Result<()> {
        let mut conn = memory_db();
        let beatles = Artist {
            mbid: "b1".to_owned(),
            name: "The Beatles".to_owned(),
            sort_name: "Beatles, The".to_owned(),
            aliases: vec!["Fab Four".to_owned()],
            genres: vec!["rock".to_owned()],
            links: vec![Link {
                link_type: "discogs".to_owned(),
                url: "https://www.discogs.com/artist/82730".to_owned(),
            }],
            ..Artist::default()
        };
        put_artist(&mut conn, &beatles, Source::Api, 1)?;
        assert!(has_artist(&conn, "b1")?);
        assert_eq!(artists_by_key(&conn, "beatles")?, ["b1"]);
        assert_eq!(artists_by_key(&conn, "fabfour")?, ["b1"]);
        assert!(artists_by_key(&conn, "stones")?.is_empty());
        // Written again: the old aliases go.
        put_artist(
            &mut conn,
            &Artist {
                aliases: vec![],
                ..beatles
            },
            Source::Api,
            2,
        )?;
        assert!(artists_by_key(&conn, "fabfour")?.is_empty());
        let links: String =
            conn.query_row("SELECT links FROM mb_artist WHERE mbid = 'b1'", [], |row| {
                row.get(0)
            })?;
        assert_eq!(
            links,
            r#"[{"type":"discogs","url":"https://www.discogs.com/artist/82730"}]"#
        );
        Ok(())
    }

    #[test]
    fn a_song_keeps_its_genres_when_written_without() -> Result<()> {
        let conn = memory_db();
        let innuendo = Song {
            mbid: "r1".to_owned(),
            artist_mbid: "a1".to_owned(),
            title: "Innuendo".to_owned(),
            length_ms: Some(392_000),
            year: Some(1991),
            album_mbid: Some("g1".to_owned()),
            genres: None,
        };
        put_song(&conn, &innuendo, Source::Api, 1)?;
        assert_eq!(song(&conn, "r1")?.and_then(|song| song.genres), None);
        put_song(
            &conn,
            &Song {
                genres: Some(vec!["art rock".to_owned()]),
                ..innuendo.clone()
            },
            Source::Api,
            2,
        )?;
        put_song(&conn, &innuendo, Source::Api, 3)?;
        assert_eq!(
            song(&conn, "r1")?.and_then(|song| song.genres),
            Some(vec!["art rock".to_owned()])
        );
        put_album(
            &conn,
            &Album {
                mbid: "g1".to_owned(),
                artist_mbid: "a1".to_owned(),
                title: "Innuendo".to_owned(),
                year: Some(1991),
                ..Album::default()
            },
            Source::Api,
            1,
        )?;
        assert!(has_album(&conn, "g1")?);
        assert!(!has_album(&conn, "g2")?);
        Ok(())
    }

    #[test]
    fn artists_and_albums_read_back_with_their_lists() -> Result<()> {
        let mut conn = memory_db();
        assert_eq!(artist(&conn, "a1")?, None);
        let queen = Artist {
            mbid: "a1".to_owned(),
            name: "Queen".to_owned(),
            sort_name: "Queen".to_owned(),
            artist_type: Some("Group".to_owned()),
            country: Some("GB".to_owned()),
            area: Some("United Kingdom".to_owned()),
            genres: vec!["rock".to_owned()],
            links: vec![Link {
                link_type: "wikidata".to_owned(),
                url: "https://www.wikidata.org/wiki/Q15862".to_owned(),
            }],
            aliases: vec!["クイーン".to_owned()],
        };
        put_artist(&mut conn, &queen, Source::Api, 1)?;
        assert_eq!(
            artist(&conn, "a1")?,
            Some(Artist {
                aliases: vec![],
                ..queen
            })
        );
        let innuendo = Album {
            mbid: "g1".to_owned(),
            artist_mbid: "a1".to_owned(),
            title: "Innuendo".to_owned(),
            primary_type: Some("Album".to_owned()),
            year: Some(1991),
            genres: vec!["art rock".to_owned()],
            links: vec![],
        };
        put_album(&conn, &innuendo, Source::Api, 1)?;
        assert_eq!(album(&conn, "g1")?, Some((innuendo, None)));
        Ok(())
    }

    #[test]
    fn covers_remember_files_and_absences_and_stay_under_the_cap() -> Result<()> {
        let mut conn = memory_db();
        assert_eq!(cover(&conn, "g1")?, None);
        put_cover(&conn, "g1", Some("g1.jpg"), 600, 1)?;
        put_cover(&conn, "g2", Some("g2.jpg"), 600, 2)?;
        put_cover(&conn, "g3", None, 0, 3)?;
        let none = cover(&conn, "g3")?.expect("known");
        assert!(!none.is_stale(3 + NO_MATCH_RETRY_MS));
        assert!(none.is_stale(4 + NO_MATCH_RETRY_MS));
        assert!(!cover(&conn, "g1")?.expect("known").is_stale(i64::MAX));
        // 1200 bytes, cap 1000: the oldest goes, never the one kept.
        assert_eq!(
            evict_covers(&mut conn, 1000, "g2")?,
            [("g1".to_owned(), "g1.jpg".to_owned())]
        );
        assert_eq!(cover(&conn, "g1")?, None);
        assert!(evict_covers(&mut conn, 1000, "g2")?.is_empty());
        assert!(
            evict_covers(&mut conn, 0, "g2")?.is_empty(),
            "the kept one stays"
        );
        Ok(())
    }

    #[test]
    fn rows_get_the_cover_of_their_album_unless_it_has_none() -> Result<()> {
        let conn = memory_db();
        for (album, title) in [("g1", "Innuendo"), ("g2", "Jazz")] {
            put_album(
                &conn,
                &Album {
                    mbid: album.to_owned(),
                    artist_mbid: "a1".to_owned(),
                    title: title.to_owned(),
                    ..Album::default()
                },
                Source::Api,
                1,
            )?;
        }
        for (path, album) in [
            ("/m/a.gp5", Some("g1")),
            ("/m/b.gp5", Some("g2")),
            ("/m/c.gp5", None),
        ] {
            let found = Match {
                album_mbid: album.map(str::to_owned),
                confidence: 90,
                ..Match::default()
            };
            put_auto_match(&conn, path, &found, 1)?;
        }
        put_cover(&conn, "g2", None, 0, 1)?;
        let covers = cover_albums(&conn, &["/m/a.gp5", "/m/b.gp5", "/m/c.gp5", "/m/d.gp5"])?;
        assert_eq!(covers.len(), 1);
        assert_eq!(covers.get("/m/a.gp5").map(String::as_str), Some("g1"));
        assert!(!is_queued(&conn, "/m/a.gp5")?);
        Ok(())
    }

    #[test]
    fn songs_albums_and_namesakes_are_found_by_key() -> Result<()> {
        let conn = memory_db();
        let album = |mbid: &str, artist: &str, title: &str, kind: &str, year: i64| Album {
            mbid: mbid.to_owned(),
            artist_mbid: artist.to_owned(),
            title: title.to_owned(),
            primary_type: Some(kind.to_owned()),
            year: Some(year),
            ..Album::default()
        };
        for row in [
            album("single", "queen", "Innuendo", "Single", 1990),
            album("studio", "queen", "Innuendo", "Album", 1991),
            album("other", "queen", "Jazz", "Album", 1978),
            album("namesake", "other-queen", "Demo", "EP", 2001),
        ] {
            put_album(&conn, &row, Source::Dump, 1)?;
        }
        assert_eq!(
            album_by_title(&conn, "queen", "innuendo")?.as_deref(),
            Some("studio")
        );
        assert_eq!(album_by_title(&conn, "queen", "hotspace")?, None);
        let namesakes = ["other-queen".to_owned(), "queen".to_owned()];
        assert_eq!(
            artist_with_most_albums(&conn, &namesakes)?.as_deref(),
            Some("queen")
        );
        assert_eq!(
            artist_with_most_albums(&conn, &["nobody".to_owned()])?,
            None
        );
        for (mbid, year) in [("late", 2011), ("early", 1991)] {
            put_song(
                &conn,
                &Song {
                    mbid: mbid.to_owned(),
                    artist_mbid: "queen".to_owned(),
                    title: "Innuendo".to_owned(),
                    year: Some(year),
                    album_mbid: Some("studio".to_owned()),
                    ..Song::default()
                },
                Source::Dump,
                1,
            )?;
        }
        assert_eq!(
            song_by_title(&conn, &namesakes, "innuendo")?,
            Some((
                "early".to_owned(),
                "queen".to_owned(),
                Some("studio".to_owned())
            ))
        );
        assert_eq!(
            song_by_title(&conn, &["other-queen".to_owned()], "innuendo")?,
            None
        );
        Ok(())
    }

    #[test]
    fn a_match_by_hand_is_never_overwritten() -> Result<()> {
        let conn = memory_db();
        let auto = Match {
            artist_mbid: Some("a1".to_owned()),
            confidence: 120,
            ..Match::default()
        };
        assert!(put_auto_match(&conn, "/m/a.gp5", &auto, 1)?);
        assert_eq!(
            file_match(&conn, "/m/a.gp5")?,
            Some((
                Match {
                    confidence: 100,
                    ..auto.clone()
                },
                false
            ))
        );
        conn.execute(
            "UPDATE file_match SET chosen_by = 'user', artist_mbid = 'mine' WHERE path = '/m/a.gp5'",
            [],
        )?;
        assert!(!put_auto_match(&conn, "/m/a.gp5", &auto, 2)?);
        let (kept, by_hand) = file_match(&conn, "/m/a.gp5")?.expect("match");
        assert!(by_hand);
        assert_eq!(kept.artist_mbid.as_deref(), Some("mine"));
        assert_eq!(
            matched_paths(&conn, &["/m/a.gp5", "/m/b.gp5"])?,
            HashSet::from(["/m/a.gp5".to_owned()])
        );
        assert_eq!(all_matched_paths(&conn)?.len(), 1);
        Ok(())
    }

    #[test]
    fn an_edited_file_moves_and_forgets_only_automatic_matches() -> Result<()> {
        let mut conn = memory_db();
        let found = Match {
            artist_mbid: Some("a1".to_owned()),
            confidence: 90,
            ..Match::default()
        };
        put_auto_match(&conn, "/m/a.gp5", &found, 1)?;
        put_auto_match(&conn, "/m/stale.gp5", &found, 1)?;
        let job = |path: &str| Job {
            path: path.to_owned(),
            priority: PRIORITY_SEARCH,
            artist: Some("Queen".to_owned()),
            album: None,
            title: None,
        };
        enqueue(&mut conn, &[job("/m/a.gp5")], 1)?;

        move_file(&mut conn, "/m/a.gp5", "/m/stale.gp5")?;
        assert!(file_match(&conn, "/m/a.gp5")?.is_none());
        assert!(file_match(&conn, "/m/stale.gp5")?.is_some());
        assert_eq!(all_matched_paths(&conn)?.len(), 1, "the stale one replaced");
        assert!(is_queued(&conn, "/m/stale.gp5")?);
        assert!(!is_queued(&conn, "/m/a.gp5")?);

        assert!(forget_auto_match(&conn, "/m/stale.gp5")?);
        assert!(file_match(&conn, "/m/stale.gp5")?.is_none());

        put_auto_match(&conn, "/m/b.gp5", &found, 1)?;
        conn.execute(
            "UPDATE file_match SET chosen_by = 'user' WHERE path = '/m/b.gp5'",
            [],
        )?;
        assert!(!forget_auto_match(&conn, "/m/b.gp5")?);
        assert!(
            file_match(&conn, "/m/b.gp5")?.is_some(),
            "a hand choice stays"
        );
        Ok(())
    }
}
