//! Reading and writing index rows.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

use super::bars::{bars_to_blob, write_bar_index};
use super::effort::{EffortDrivers, TrackEffort, effort_stale_sql};
use super::melody::bar_marks_to_blob;
use super::record::{IndexEntry, PlayingStyle};
use super::search::{album_group_key, artist_group_key, song_group_key};
use super::text::{OwnText, file_name_text, remove_text, write_text};
use super::{IndexError, root_range};
use crate::store::fingerprint::{Fingerprint, note_hist_from_blob, note_hist_to_blob};
use guitarpro::analysis::bars::BAR_HASH_VERSION;
use guitarpro::analysis::effort::EFFORT_VERSION;
use guitarpro::analysis::mood::MOOD_VERSION;
use guitarpro::analysis::notation::NOTATION_HASH_VERSION;
use serde::Serialize;

const LAST_RUN: &str = "last_run";

/// What the index knows of a file on disk, to tell whether it changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Known {
    pub size: u64,
    pub mtime: i64,
}

/// What an index run needs to know of an indexed file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexedFile {
    pub known: Known,
    /// A readable file indexed without its notation fingerprint or its
    /// bars, or with ones of another version: read again, even unchanged.
    pub stale: bool,
}

fn size_to_sql(size: u64) -> i64 {
    i64::try_from(size).unwrap_or(i64::MAX)
}

/// A `u64` hash as SQLite keeps it: an `i64`, bit for bit.
pub fn hash_to_sql(hash: u64) -> i64 {
    i64::from_ne_bytes(hash.to_ne_bytes())
}

/// A hash as [`hash_to_sql`] stored it.
pub fn hash_from_sql(stored: i64) -> u64 {
    u64::from_ne_bytes(stored.to_ne_bytes())
}

/// What [`known_under`] and [`known_of`] read, `WHERE` `condition`
/// (`?1` the notation version; the bars' and the efforts' are written in).
fn known_sql(condition: &str) -> String {
    format!(
        "SELECT f.path, f.size, f.mtime, f.error IS NULL
           AND (coalesce(n.version, -1) != ?1 OR coalesce(n.bars_version, -1) != {BAR_HASH_VERSION}
                OR coalesce(n.mood_version, -1) != {MOOD_VERSION}
                OR {})
         FROM files f LEFT JOIN notation n ON n.file_id = f.id WHERE {condition}",
        effort_stale_sql()
    )
}

/// The indexed files under `root`, by path.
pub fn known_under(
    conn: &Connection,
    root: &Path,
) -> Result<HashMap<String, IndexedFile>, IndexError> {
    let (lower, upper) = root_range(root);
    known_where(
        conn,
        "f.path >= ?2 AND f.path < ?3",
        params![NOTATION_HASH_VERSION, &lower, &upper],
    )
}

/// The indexed files among `paths`, by path.
pub fn known_of(
    conn: &Connection,
    paths: &[&str],
) -> Result<HashMap<String, IndexedFile>, IndexError> {
    if paths.is_empty() {
        return Ok(HashMap::new());
    }
    let list = serde_json::to_string(paths).unwrap_or_else(|_| "[]".to_owned());
    known_where(
        conn,
        "f.path IN (SELECT value FROM json_each(?2))",
        params![NOTATION_HASH_VERSION, list],
    )
}

/// The indexed tunes of the file at `path` (`book.abc#3`), by path.
pub fn known_tunes(
    conn: &Connection,
    path: &Path,
) -> Result<HashMap<String, IndexedFile>, IndexError> {
    let file = path.to_string_lossy();
    // `$` follows `#`: every name starting `file#`.
    known_where(
        conn,
        "f.path >= ?2 AND f.path < ?3",
        params![
            NOTATION_HASH_VERSION,
            format!("{file}#"),
            format!("{file}$")
        ],
    )
}

fn known_where(
    conn: &Connection,
    condition: &str,
    values: impl rusqlite::Params,
) -> Result<HashMap<String, IndexedFile>, IndexError> {
    let mut statement = conn.prepare(&known_sql(condition))?;
    let rows = statement.query_map(values, |row| {
        let size: i64 = row.get(1)?;
        Ok((
            row.get::<_, String>(0)?,
            IndexedFile {
                known: Known {
                    size: u64::try_from(size).unwrap_or(0),
                    mtime: row.get(2)?,
                },
                stale: row.get(3)?,
            },
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Add or replace a file's rows (in the caller's transaction), a new file
/// added `now`. A file that couldn't be read keeps only its `files` row,
/// with the error.
pub fn write_entry(conn: &Connection, entry: &IndexEntry, now: i64) -> Result<(), IndexError> {
    write_entry_added(conn, entry, now, now)
}

/// [`write_entry`], a new file dated `added` (seconds since the Unix
/// epoch); a file already indexed keeps its date.
pub fn write_entry_added(
    conn: &Connection,
    entry: &IndexEntry,
    now: i64,
    added: i64,
) -> Result<(), IndexError> {
    let Some(path) = entry.candidate.path_text() else {
        return Ok(());
    };
    let record = entry.outcome.as_ref().ok();
    let error = entry.outcome.as_ref().err();
    let file_id: i64 = conn.query_row(
        "INSERT INTO files (path, size, mtime, title, artist, album, author, tempo,
                            measure_count, format, indexed_at, error, year,
                            artist_key, album_key, song_key, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
         ON CONFLICT(path) DO UPDATE SET
            size = excluded.size, mtime = excluded.mtime, title = excluded.title,
            artist = excluded.artist, album = excluded.album, author = excluded.author,
            tempo = excluded.tempo, measure_count = excluded.measure_count,
            format = excluded.format, indexed_at = excluded.indexed_at, error = excluded.error,
            year = excluded.year, artist_key = excluded.artist_key,
            album_key = excluded.album_key, song_key = excluded.song_key
         RETURNING id",
        params![
            path,
            size_to_sql(entry.candidate.size),
            entry.candidate.mtime,
            record.map_or("", |record| record.title.as_str()),
            record.and_then(|record| record.artist.as_deref()),
            record.and_then(|record| record.album.as_deref()),
            record.and_then(|record| record.author.as_deref()),
            record.map(|record| f64::from(record.tempo)),
            record.map(|record| record.measure_count),
            entry.format,
            now,
            error,
            record.and_then(|record| record.year),
            record
                .and_then(|record| record.artist.as_deref())
                .and_then(artist_group_key),
            record
                .and_then(|record| record.album.as_deref())
                .and_then(album_group_key),
            record.and_then(|record| song_group_key(&record.title)),
            added,
        ],
        |row| row.get(0),
    )?;
    conn.execute("DELETE FROM tracks WHERE file_id = ?1", [file_id])?;
    conn.execute("DELETE FROM fingerprints WHERE file_id = ?1", [file_id])?;
    conn.execute("DELETE FROM notation WHERE file_id = ?1", [file_id])?;
    conn.execute("DELETE FROM bar_index WHERE file_id = ?1", [file_id])?;
    remove_text(conn, file_id)?;
    let Some(record) = record else {
        return Ok(());
    };

    let mut insert_track = conn.prepare_cached(
        "INSERT INTO tracks (file_id, idx, name, instrument, family, tuning_name, string_count,
                             capo, is_percussion, has_tab, has_lyrics, has_chords, fill_ratio,
                             melody_pitches, melody_intervals, melody_bars,
                             single_ratio, chord_ratio, arpeggio_ratio, thumb_bass_ratio,
                             strings_used, pitch_low, pitch_high,
                             effort_score, effort_bars, effort_hard_bar, effort_hardest,
                             effort_span_mm, effort_span_frets, effort_shifts, effort_barres,
                             effort_nps, effort_impossible, notation_hash, notation_written,
                             bars, effort_skips)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                 ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30,
                 ?31, ?32, ?33, ?34, ?35, ?36, ?37)",
    )?;
    for track in &record.tracks {
        let melody = track.melody.as_ref();
        let style = track.style.as_ref();
        let effort = track.effort.as_ref();
        let drivers = effort.map(|effort| &effort.drivers);
        insert_track.execute(params![
            file_id,
            track.index,
            track.name,
            track.instrument,
            track.family,
            track.tuning_name,
            track.string_count,
            track.capo,
            track.is_percussion,
            track.has_tab,
            track.has_lyrics,
            track.has_chords,
            f64::from(track.fill_ratio),
            melody.map(|melody| melody.pitches.as_str()),
            melody.map(|melody| melody.intervals.as_str()),
            melody.map(|melody| bar_marks_to_blob(&melody.bar_marks)),
            style.map(|style| f64::from(style.single)),
            style.map(|style| f64::from(style.chords)),
            style.map(|style| f64::from(style.arpeggios)),
            style.map(|style| f64::from(style.thumb_bass)),
            track.strings_used,
            track.pitch_low,
            track.pitch_high,
            effort.map(|effort| f64::from(effort.score)),
            effort.map(|effort| effort.bars),
            effort.and_then(|effort| effort.hardest_bar),
            effort.map(|effort| f64::from(effort.hardest)),
            drivers.map(|drivers| f64::from(drivers.widest_span_mm)),
            drivers.map(|drivers| drivers.widest_span_frets),
            drivers.map(|drivers| f64::from(drivers.shifts_per_minute)),
            drivers.map(|drivers| f64::from(drivers.barre_share)),
            drivers.map(|drivers| f64::from(drivers.peak_notes_per_second)),
            drivers.map(|drivers| drivers.impossible_shapes),
            hash_to_sql(track.notation.hash),
            track.notation.written,
            (!track.bars.is_empty()).then(|| bars_to_blob(&track.bars)),
            drivers.map(|drivers| f64::from(drivers.skips_per_minute)),
        ])?;
        write_bar_index(conn, file_id, track.index, &track.bars)?;
    }

    let fingerprint = &record.fingerprint;
    conn.execute(
        "INSERT INTO fingerprints (file_id, content_hash, note_hist, measure_count, title_norm, artist_norm)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            file_id,
            i64::from_ne_bytes(fingerprint.content_hash.to_ne_bytes()),
            note_hist_to_blob(&fingerprint.note_hist),
            i64::try_from(fingerprint.measure_count).unwrap_or(i64::MAX),
            fingerprint.title_norm,
            fingerprint.artist_norm,
        ],
    )?;

    let notation = &record.notation;
    conn.execute(
        "INSERT INTO notation (file_id, version, score_hash, timeline_hash, bytes_hash, mixer_hash,
                               tab_writer, notes_text, bars_version, effort_version,
                               mood, mood_version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            file_id,
            notation.version,
            hash_to_sql(notation.score_hash),
            hash_to_sql(notation.timeline_hash),
            hash_to_sql(notation.bytes_hash),
            hash_to_sql(notation.mixer_hash),
            notation.tab_writer,
            notation.notes_text,
            BAR_HASH_VERSION,
            EFFORT_VERSION,
            record.mood,
            MOOD_VERSION,
        ],
    )?;

    let track_text: Vec<String> = record
        .tracks
        .iter()
        .map(|track| format!("{} {}", track.name, track.instrument))
        .collect();
    let tracks = track_text.join(" \n ");
    let file_name = file_name_text(path, &record.title);
    write_text(
        conn,
        file_id,
        &OwnText {
            title: &record.title,
            artist: record.artist.as_deref().unwrap_or(""),
            album: record.album.as_deref().unwrap_or(""),
            author: record.author.as_deref().unwrap_or(""),
            tracks: &tracks,
            file_name: &file_name,
        },
    )
}

/// What the MusicBrainz crawler needs of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryEntry {
    pub path: String,
    pub artist: String,
    pub album: Option<String>,
    pub title: String,
}

/// The readable files under `root` with an artist (the others can't be
/// matched), by artist, album and title.
pub fn library_entries(conn: &Connection, root: &Path) -> Result<Vec<LibraryEntry>, IndexError> {
    let (lower, upper) = root_range(root);
    let mut statement = conn.prepare(
        "SELECT path, artist, album, title FROM files
         WHERE error IS NULL AND path >= ?1 AND path < ?2 AND trim(coalesce(artist, '')) != ''
         ORDER BY lower(artist), lower(coalesce(album, '')), lower(title), path",
    )?;
    let rows = statement.query_map([lower, upper], |row| {
        Ok(LibraryEntry {
            path: row.get(0)?,
            artist: row.get(1)?,
            album: row.get(2)?,
            title: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// What a file's metadata says (the index's).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileMetadata {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
}

/// The metadata of the readable indexed files among `paths`, by path.
pub fn file_metadata(
    conn: &Connection,
    paths: &[&str],
) -> Result<HashMap<String, FileMetadata>, IndexError> {
    let list = serde_json::to_string(paths).unwrap_or_else(|_| "[]".to_owned());
    let mut statement = conn.prepare(
        "SELECT path, title, artist, album FROM files
         WHERE error IS NULL AND path IN (SELECT value FROM json_each(?1))",
    )?;
    let rows = statement.query_map([list], |row| {
        Ok((
            row.get::<_, String>(0)?,
            FileMetadata {
                title: row.get(1)?,
                artist: row.get(2)?,
                album: row.get(3)?,
            },
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The album and year of the readable indexed files among `paths`, by
/// path (one query, the paths as a JSON array).
pub fn album_and_year(
    conn: &Connection,
    paths: &[&str],
) -> Result<HashMap<String, AlbumYear>, IndexError> {
    let list = serde_json::to_string(paths).unwrap_or_else(|_| "[]".to_owned());
    let mut statement = conn.prepare(
        "SELECT path, album, year FROM files
         WHERE error IS NULL AND path IN (SELECT value FROM json_each(?1))",
    )?;
    let rows = statement.query_map([list], |row| {
        Ok((
            row.get::<_, String>(0)?,
            AlbumYear {
                album: row.get(1)?,
                year: row.get(2)?,
            },
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// What [`album_and_year`] tells of a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlbumYear {
    pub album: Option<String>,
    pub year: Option<u16>,
}

/// Remove files (and, by cascade, their tracks and fingerprints).
pub fn remove_paths(conn: &Connection, paths: &[String]) -> Result<(), IndexError> {
    let mut find = conn.prepare_cached("SELECT id FROM files WHERE path = ?1")?;
    for path in paths {
        let id: Option<i64> = find.query_row([path], |row| row.get(0)).optional()?;
        if let Some(id) = id {
            remove_text(conn, id)?;
            conn.execute("DELETE FROM files WHERE id = ?1", [id])?;
        }
    }
    Ok(())
}

/// When the readable files among `paths` were added, by content hash (the
/// earliest of the same content): a file moved keeps its date.
pub fn added_dates(conn: &Connection, paths: &[String]) -> Result<HashMap<u64, i64>, IndexError> {
    if paths.is_empty() {
        return Ok(HashMap::new());
    }
    let list = serde_json::to_string(paths).unwrap_or_else(|_| "[]".to_owned());
    let mut statement = conn.prepare(
        "SELECT p.content_hash, min(f.added_at)
         FROM files f JOIN fingerprints p ON p.file_id = f.id
         WHERE f.path IN (SELECT value FROM json_each(?1)) AND f.added_at IS NOT NULL
         GROUP BY p.content_hash",
    )?;
    let rows = statement.query_map([list], |row| {
        Ok((hash_from_sql(row.get(0)?), row.get::<_, i64>(1)?))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Whether any file under `root` is indexed (none: the first run).
pub fn has_files_under(conn: &Connection, root: &Path) -> Result<bool, IndexError> {
    let (lower, upper) = root_range(root);
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM files WHERE path >= ?1 AND path < ?2)",
        [&lower, &upper],
        |row| row.get(0),
    )?)
}

/// The stored fingerprint of `path`, if the index has it at this size and
/// modification time (an older one would be stale).
pub fn stored_fingerprint(
    conn: &Connection,
    path: &Path,
    size: u64,
    mtime: i64,
) -> Result<Option<Fingerprint>, IndexError> {
    let Some(text) = path.to_str() else {
        return Ok(None);
    };
    let row = conn
        .query_row(
            "SELECT p.content_hash, p.note_hist, p.measure_count, p.title_norm, p.artist_norm
             FROM files f JOIN fingerprints p ON p.file_id = f.id
             WHERE f.path = ?1 AND f.size = ?2 AND f.mtime = ?3 AND f.error IS NULL",
            params![text, size_to_sql(size), mtime],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    Ok(
        row.and_then(|(hash, blob, measure_count, title_norm, artist_norm)| {
            Some(Fingerprint {
                path: PathBuf::from(text),
                content_hash: u64::from_ne_bytes(hash.to_ne_bytes()),
                note_hist: note_hist_from_blob(&blob)?,
                measure_count: usize::try_from(measure_count).unwrap_or(0),
                title_norm,
                artist_norm,
            })
        }),
    )
}

/// An indexed file with its fingerprint, to find a moved favorite.
#[derive(Debug, Clone, PartialEq)]
pub struct IndexedFingerprint {
    pub title: String,
    pub artist: Option<String>,
    pub fingerprint: Fingerprint,
}

/// Every readable indexed file under `root`, with its fingerprint.
pub fn fingerprints_under(
    conn: &Connection,
    root: &Path,
) -> Result<Vec<IndexedFingerprint>, IndexError> {
    let (lower, upper) = root_range(root);
    fingerprints_where(
        conn,
        "f.path >= ?1 AND f.path < ?2",
        params![&lower, &upper],
    )
}

/// The readable indexed files among `paths`, with their fingerprints.
pub fn fingerprints_of(
    conn: &Connection,
    paths: &[&str],
) -> Result<Vec<IndexedFingerprint>, IndexError> {
    let list = serde_json::to_string(paths).unwrap_or_else(|_| "[]".to_owned());
    fingerprints_where(
        conn,
        "f.path IN (SELECT value FROM json_each(?1))",
        params![list],
    )
}

/// The readable indexed files under `root` with exactly the notes of one of
/// `hashes` ([`Fingerprint::content_hash`]).
pub fn fingerprints_with(
    conn: &Connection,
    root: &Path,
    hashes: &[u64],
) -> Result<Vec<IndexedFingerprint>, IndexError> {
    let (lower, upper) = root_range(root);
    let hashes: Vec<i64> = hashes.iter().copied().map(hash_to_sql).collect();
    let list = serde_json::to_string(&hashes).unwrap_or_else(|_| "[]".to_owned());
    fingerprints_where(
        conn,
        "f.path >= ?1 AND f.path < ?2
         AND p.content_hash IN (SELECT value FROM json_each(?3))",
        params![&lower, &upper, list],
    )
}

fn fingerprints_where(
    conn: &Connection,
    condition: &str,
    values: impl rusqlite::Params,
) -> Result<Vec<IndexedFingerprint>, IndexError> {
    let mut statement = conn.prepare(&format!(
        "SELECT f.path, f.title, f.artist, p.content_hash, p.note_hist, p.measure_count,
                p.title_norm, p.artist_norm
         FROM files f JOIN fingerprints p ON p.file_id = f.id
         WHERE f.error IS NULL AND {condition}
         ORDER BY f.path",
    ))?;
    let rows = statement.query_map(values, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, Vec<u8>>(4)?,
            row.get::<_, i64>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, String>(7)?,
        ))
    })?;
    let mut found = Vec::new();
    for row in rows {
        let (path, title, artist, hash, blob, measure_count, title_norm, artist_norm) = row?;
        let Some(note_hist) = note_hist_from_blob(&blob) else {
            continue;
        };
        found.push(IndexedFingerprint {
            title,
            artist,
            fingerprint: Fingerprint {
                path: PathBuf::from(path),
                content_hash: u64::from_ne_bytes(hash.to_ne_bytes()),
                note_hist,
                measure_count: usize::try_from(measure_count).unwrap_or(0),
                title_norm,
                artist_norm,
            },
        });
    }
    Ok(found)
}

/// The moodbars of the files `file_ids`, by file id (those having one).
pub fn moods_of(conn: &Connection, file_ids: &[i64]) -> Result<HashMap<i64, Vec<u8>>, IndexError> {
    let ids = serde_json::to_string(file_ids).unwrap_or_else(|_| "[]".to_owned());
    let mut statement = conn.prepare_cached(
        "SELECT file_id, mood FROM notation
         WHERE file_id IN (SELECT value FROM json_each(?1)) AND length(mood) > 0",
    )?;
    let rows = statement.query_map([ids], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The effort columns of `tracks`, in the order [`effort_from_row`] reads.
pub const EFFORT_COLUMNS: &str = "effort_score, effort_bars, effort_hard_bar, effort_hardest,
     effort_span_mm, effort_span_frets, effort_shifts, effort_barres, effort_nps,
     effort_impossible, effort_skips";

/// The effort of a track of `family` in the 11 [`EFFORT_COLUMNS`] from
/// `first`, its level derived; `None` when they're NULL.
pub fn effort_from_row(
    row: &rusqlite::Row<'_>,
    first: usize,
    family: &str,
) -> rusqlite::Result<Option<TrackEffort>> {
    let real = |offset: usize| -> rusqlite::Result<f32> {
        Ok(row.get::<_, Option<f64>>(first + offset)?.unwrap_or(0.0) as f32)
    };
    let (Some(score), Some(bars)) = (
        row.get::<_, Option<f64>>(first)?,
        row.get::<_, Option<u16>>(first + 1)?,
    ) else {
        return Ok(None);
    };
    let drivers = EffortDrivers {
        widest_span_mm: real(4)?,
        widest_span_frets: row.get::<_, Option<u8>>(first + 5)?.unwrap_or(0),
        shifts_per_minute: real(6)?,
        skips_per_minute: real(10)?,
        barre_share: real(7)?,
        peak_notes_per_second: real(8)?,
        impossible_shapes: row.get::<_, Option<u32>>(first + 9)?.unwrap_or(0),
    };
    Ok(TrackEffort::new(
        family,
        score as f32,
        bars,
        row.get(first + 2)?,
        real(3)?,
        drivers,
    ))
}

/// The playing style in the 4 columns from `first` (single, chord,
/// arpeggio, thumb bass ratios); `None` when they're NULL.
pub fn style_from_row(
    row: &rusqlite::Row<'_>,
    first: usize,
) -> rusqlite::Result<Option<PlayingStyle>> {
    let ratio = |offset: usize| -> rusqlite::Result<Option<f32>> {
        Ok(row
            .get::<_, Option<f64>>(first + offset)?
            .map(|ratio| ratio as f32))
    };
    Ok(match (ratio(0)?, ratio(1)?, ratio(2)?, ratio(3)?) {
        (Some(single), Some(chords), Some(arpeggios), Some(thumb_bass)) => Some(PlayingStyle {
            single,
            chords,
            arpeggios,
            thumb_bass,
        }),
        _ => None,
    })
}

/// A track's playing style, as the folder listing shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrackStyle {
    pub index: u8,
    pub name: String,
    pub style: PlayingStyle,
}

/// What the index knows of a listed file: when it was read, and the styles
/// of its tracks (drums and silent tracks left out).
#[derive(Debug, Clone, PartialEq)]
pub struct IndexedStyles {
    pub known: Known,
    pub tracks: Vec<TrackStyle>,
}

/// The indexed, readable files among `paths`, with their tracks' styles.
pub fn styles_of(
    conn: &Connection,
    paths: &[&str],
) -> Result<HashMap<String, IndexedStyles>, IndexError> {
    let mut found: HashMap<String, IndexedStyles> = HashMap::new();
    if paths.is_empty() {
        return Ok(found);
    }
    let list = serde_json::to_string(paths).unwrap_or_else(|_| "[]".to_owned());
    let mut statement = conn.prepare(
        "SELECT f.path, f.size, f.mtime, t.idx, t.name,
                t.single_ratio, t.chord_ratio, t.arpeggio_ratio, t.thumb_bass_ratio
         FROM files f LEFT JOIN tracks t ON t.file_id = f.id
         WHERE f.path IN (SELECT value FROM json_each(?1)) AND f.error IS NULL
         ORDER BY f.path, t.idx",
    )?;
    let rows = statement.query_map([list], |row| {
        let index: Option<u8> = row.get(3)?;
        let name: Option<String> = row.get(4)?;
        let track = match (index, style_from_row(row, 5)?) {
            (Some(index), Some(style)) => Some(TrackStyle {
                index,
                name: name.unwrap_or_default(),
                style,
            }),
            _ => None,
        };
        let size: i64 = row.get(1)?;
        Ok((
            row.get::<_, String>(0)?,
            Known {
                size: u64::try_from(size).unwrap_or(0),
                mtime: row.get(2)?,
            },
            track,
        ))
    })?;
    for row in rows {
        let (path, known, track) = row?;
        let entry = found.entry(path).or_insert_with(|| IndexedStyles {
            known,
            tracks: Vec::new(),
        });
        entry.tracks.extend(track);
    }
    Ok(found)
}

/// Readable and failed files under `root`.
pub fn counts_under(conn: &Connection, root: &Path) -> Result<(u64, u64), IndexError> {
    let (lower, upper) = root_range(root);
    let (files, failed): (i64, i64) = conn.query_row(
        "SELECT count(*), count(error) FROM files WHERE path >= ?1 AND path < ?2",
        [&lower, &upper],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let failed = u64::try_from(failed).unwrap_or(0);
    Ok((
        u64::try_from(files).unwrap_or(0).saturating_sub(failed),
        failed,
    ))
}

/// When the last run ended (seconds since the Unix epoch).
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
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![LAST_RUN, when.to_string()],
    )?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::store::index::record::{
        Candidate, FileNotation, FileRecord, TrackNotation, TrackRecord,
    };
    use crate::store::index::schema;

    pub(crate) fn memory_db() -> Connection {
        let conn = Connection::open_in_memory().expect("in-memory database");
        conn.pragma_update(None, "foreign_keys", true)
            .expect("foreign keys");
        schema::prepare(&conn).expect("schema");
        crate::store::index::search::register_functions(&conn).expect("functions");
        conn
    }

    pub(crate) fn track(index: u8, name: &str, family: &str) -> TrackRecord {
        TrackRecord {
            index,
            name: name.to_owned(),
            instrument: format!("{family} instrument"),
            family: family.to_owned(),
            tuning_name: Some("Standard".to_owned()),
            string_count: 6,
            capo: 0,
            is_percussion: false,
            has_tab: true,
            has_lyrics: Some(false),
            has_chords: Some(false),
            fill_ratio: 1.0,
            strings_used: Some(6),
            pitch_low: Some(40),
            pitch_high: Some(76),
            style: None,
            effort: None,
            melody: None,
            notation: TrackNotation::default(),
            bars: Vec::new(),
        }
    }

    /// `track` of `family` with an effort of `score` on `bars` bars, its
    /// hardest bar the 3rd.
    pub(crate) fn effortful(index: u8, family: &str, score: f32, bars: u16) -> TrackRecord {
        let drivers = crate::store::index::effort::EffortDrivers {
            widest_span_mm: 80.0,
            widest_span_frets: 4,
            shifts_per_minute: 30.0,
            skips_per_minute: 12.0,
            barre_share: 0.25,
            peak_notes_per_second: 9.5,
            impossible_shapes: 1,
        };
        TrackRecord {
            effort: crate::store::index::effort::TrackEffort::new(
                family,
                score,
                bars,
                Some(2),
                score * 1.5,
                drivers,
            ),
            ..track(index, &format!("{family} {index}"), family)
        }
    }

    /// `track` with a melody of `notes` (MIDI), one bar each.
    pub(crate) fn melodic(index: u8, name: &str, notes: &[i32]) -> TrackRecord {
        let mut builder = crate::store::index::melody::MelodyBuilder::default();
        for (bar, note) in (0u16..).zip(notes) {
            builder.push(*note, bar);
        }
        TrackRecord {
            melody: builder.finish(),
            ..track(index, name, "Guitar")
        }
    }

    /// `track` with bars of `(shape, base)` (shape 0: an empty bar).
    pub(crate) fn barred(index: u8, name: &str, family: &str, bars: &[(u32, u8)]) -> TrackRecord {
        TrackRecord {
            bars: bars
                .iter()
                .map(|(shape, base)| guitarpro::analysis::bars::BarShape {
                    shape: *shape,
                    base: *base,
                })
                .collect(),
            ..track(index, name, family)
        }
    }

    /// A readable entry for `path`, by `artist`, with `tracks`.
    pub(crate) fn entry(
        path: &str,
        title: &str,
        artist: &str,
        tracks: Vec<TrackRecord>,
    ) -> IndexEntry {
        let mut note_hist = [0u32; 128];
        note_hist[60] = u32::try_from(title.len()).unwrap_or(1);
        IndexEntry {
            candidate: Candidate {
                path: PathBuf::from(path),
                size: 100,
                mtime: 5,
                tune_text: None,
            },
            format: "gp5".to_owned(),
            outcome: Ok(FileRecord {
                title: title.to_owned(),
                artist: Some(artist.to_owned()),
                album: Some(format!("{artist} album")),
                author: None,
                year: None,
                tempo: 120.0,
                measure_count: 32,
                tracks,
                mood: vec![200, 100, 0, 0],
                fingerprint: Fingerprint {
                    path: PathBuf::from(path),
                    content_hash: u64::MAX - 1,
                    note_hist,
                    measure_count: 32,
                    title_norm: title.to_lowercase(),
                    artist_norm: artist.to_lowercase(),
                },
                notation: FileNotation {
                    version: NOTATION_HASH_VERSION,
                    score_hash: u64::MAX - 2,
                    timeline_hash: 7,
                    bytes_hash: 9,
                    mixer_hash: 11,
                    tab_writer: None,
                    notes_text: None,
                },
            }),
        }
    }

    pub(crate) fn failed(path: &str) -> IndexEntry {
        IndexEntry {
            candidate: Candidate {
                path: PathBuf::from(path),
                size: 1,
                mtime: 1,
                tune_text: None,
            },
            format: "gp5".to_owned(),
            outcome: Err("bad header".to_owned()),
        }
    }

    fn count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .expect("count")
    }

    #[test]
    fn an_entry_writes_every_table() -> Result<(), IndexError> {
        let conn = memory_db();
        let tracks = vec![track(0, "Lead", "Guitar"), track(1, "Bass", "Bass")];
        write_entry(&conn, &entry("/m/a.gp5", "Song", "Band", tracks), 10)?;
        assert_eq!(count(&conn, "files"), 1);
        assert_eq!(count(&conn, "tracks"), 2);
        assert_eq!(count(&conn, "fingerprints"), 1);
        assert_eq!(count(&conn, "files_text"), 1);
        Ok(())
    }

    #[test]
    fn rewriting_replaces_instead_of_adding() -> Result<(), IndexError> {
        let conn = memory_db();
        write_entry(
            &conn,
            &entry(
                "/m/a.gp5",
                "Song",
                "Band",
                vec![track(0, "A", "Guitar"), track(1, "B", "Bass")],
            ),
            10,
        )?;
        write_entry(
            &conn,
            &entry("/m/a.gp5", "Song 2", "Band", vec![track(0, "A", "Guitar")]),
            11,
        )?;
        assert_eq!(count(&conn, "files"), 1);
        assert_eq!(count(&conn, "tracks"), 1);
        assert_eq!(count(&conn, "files_text"), 1);
        let title: String = conn.query_row("SELECT title FROM files", [], |row| row.get(0))?;
        assert_eq!(title, "Song 2");
        Ok(())
    }

    fn added_at(conn: &Connection, path: &str) -> rusqlite::Result<Option<i64>> {
        conn.query_row(
            "SELECT added_at FROM files WHERE path = ?1",
            [path],
            |row| row.get(0),
        )
    }

    #[test]
    fn a_file_keeps_its_added_date_when_written_again() -> Result<(), IndexError> {
        let conn = memory_db();
        write_entry(&conn, &entry("/m/a.gp5", "Song", "Band", vec![]), 10)?;
        write_entry_added(&conn, &entry("/m/b.gp5", "B", "Band", vec![]), 10, 3)?;
        assert_eq!(added_at(&conn, "/m/a.gp5")?, Some(10), "new: now");
        assert_eq!(added_at(&conn, "/m/b.gp5")?, Some(3), "new: the date given");
        write_entry(&conn, &entry("/m/a.gp5", "Song 2", "Band", vec![]), 20)?;
        write_entry(&conn, &failed("/m/b.gp5"), 20)?;
        assert_eq!(added_at(&conn, "/m/a.gp5")?, Some(10));
        assert_eq!(added_at(&conn, "/m/b.gp5")?, Some(3), "even unreadable now");
        Ok(())
    }

    #[test]
    fn added_dates_go_by_content_the_earliest_first() -> Result<(), IndexError> {
        let conn = memory_db();
        // `entry` hashes every file alike: the same content.
        write_entry(&conn, &entry("/m/a.gp5", "A", "X", vec![]), 30)?;
        write_entry(&conn, &entry("/m/b.gp5", "B", "X", vec![]), 20)?;
        write_entry(&conn, &failed("/m/c.gp5"), 10)?;
        let paths = ["/m/a.gp5", "/m/b.gp5", "/m/c.gp5", "/m/none.gp5"].map(str::to_owned);
        let dates = added_dates(&conn, &paths)?;
        assert_eq!(
            dates,
            HashMap::from([(u64::MAX - 1, 20)]),
            "not the unreadable"
        );
        assert!(added_dates(&conn, &[])?.is_empty());
        Ok(())
    }

    #[test]
    fn known_of_reads_the_paths_given() -> Result<(), IndexError> {
        let conn = memory_db();
        write_entry(&conn, &entry("/m/a.gp5", "A", "X", vec![]), 1)?;
        write_entry(&conn, &entry("/m/b.gp5", "B", "X", vec![]), 1)?;
        let known = known_of(&conn, &["/m/a.gp5", "/m/none.gp5"])?;
        assert_eq!(known.keys().collect::<Vec<_>>(), ["/m/a.gp5"]);
        assert_eq!(known["/m/a.gp5"].known.size, 100);
        assert!(known_of(&conn, &[])?.is_empty());
        assert!(has_files_under(&conn, Path::new("/m"))?);
        assert!(!has_files_under(&conn, Path::new("/other"))?);
        Ok(())
    }

    #[test]
    fn a_failed_file_keeps_only_its_error() -> Result<(), IndexError> {
        let conn = memory_db();
        write_entry(
            &conn,
            &entry("/m/a.gp5", "Song", "Band", vec![track(0, "A", "Guitar")]),
            10,
        )?;
        write_entry(&conn, &failed("/m/a.gp5"), 11)?;
        let error: Option<String> =
            conn.query_row("SELECT error FROM files", [], |row| row.get(0))?;
        assert_eq!(error.as_deref(), Some("bad header"));
        assert_eq!(count(&conn, "tracks"), 0);
        assert_eq!(count(&conn, "fingerprints"), 0);
        assert_eq!(count(&conn, "files_text"), 0);
        Ok(())
    }

    #[test]
    fn a_file_without_a_current_notation_is_stale() -> Result<(), IndexError> {
        let conn = memory_db();
        write_entry(&conn, &entry("/music/a.gp5", "A", "X", vec![]), 1)?;
        write_entry(&conn, &entry("/music/b.gp5", "B", "X", vec![]), 1)?;
        let stale = |conn: &Connection, path: &str| -> Result<bool, IndexError> {
            Ok(known_under(conn, Path::new("/music"))?[path].stale)
        };
        assert!(!stale(&conn, "/music/a.gp5")?);
        // Indexed before the notation existed, or by another version.
        conn.execute(
            "DELETE FROM notation WHERE file_id = (SELECT id FROM files WHERE path = '/music/a.gp5')",
            [],
        )?;
        conn.execute(
            "UPDATE notation SET version = version + 1
             WHERE file_id = (SELECT id FROM files WHERE path = '/music/b.gp5')",
            [],
        )?;
        assert!(stale(&conn, "/music/a.gp5")?);
        assert!(stale(&conn, "/music/b.gp5")?);
        // Written again: current.
        write_entry(&conn, &entry("/music/a.gp5", "A", "X", vec![]), 2)?;
        assert!(!stale(&conn, "/music/a.gp5")?);
        assert_eq!(count(&conn, "notation"), 2);
        Ok(())
    }

    #[test]
    fn bars_are_stored_with_their_distinct_shapes() -> Result<(), IndexError> {
        let conn = memory_db();
        let lead = barred(0, "Lead", "Guitar", &[(5, 60), (0, 0), (5, 62), (7, 60)]);
        let silent = track(1, "Silent", "Guitar");
        write_entry(
            &conn,
            &entry("/music/a.gp5", "A", "X", vec![lead, silent]),
            1,
        )?;
        let blobs: Vec<Option<Vec<u8>>> = {
            let mut statement = conn.prepare("SELECT bars FROM tracks ORDER BY idx")?;
            let rows = statement.query_map([], |row| row.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        assert_eq!(blobs[0].as_ref().map(Vec::len), Some(20), "5 bytes a bar");
        assert_eq!(blobs[1], None, "no bars");
        let shapes: Vec<(i64, i64)> = {
            let mut statement = conn.prepare("SELECT shape, idx FROM bar_index ORDER BY shape")?;
            let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        assert_eq!(shapes, [(5, 0), (7, 0)], "distinct, no empty bar");
        // Written again with other bars, then removed: no row left behind.
        let other = barred(0, "Lead", "Guitar", &[(9, 60)]);
        write_entry(&conn, &entry("/music/a.gp5", "A", "X", vec![other]), 2)?;
        assert_eq!(count(&conn, "bar_index"), 1);
        remove_paths(&conn, &["/music/a.gp5".to_owned()])?;
        assert_eq!(count(&conn, "bar_index"), 0);
        Ok(())
    }

    #[test]
    fn a_file_without_current_bars_is_stale_and_pending() -> Result<(), IndexError> {
        let conn = memory_db();
        write_entry(&conn, &entry("/music/a.gp5", "A", "X", vec![]), 1)?;
        write_entry(&conn, &failed("/music/b.gp5"), 1)?;
        assert!(!known_under(&conn, Path::new("/music"))?["/music/a.gp5"].stale);
        assert_eq!(
            crate::store::index::bars::bars_pending(&conn, Path::new("/music"))?,
            0
        );
        // Indexed before the bars existed: read again, counted as pending
        // (an unreadable file never is).
        conn.execute("UPDATE notation SET bars_version = NULL", [])?;
        assert!(known_under(&conn, Path::new("/music"))?["/music/a.gp5"].stale);
        assert!(!known_under(&conn, Path::new("/music"))?["/music/b.gp5"].stale);
        assert_eq!(
            crate::store::index::bars::bars_pending(&conn, Path::new("/music"))?,
            1
        );
        Ok(())
    }

    #[test]
    fn a_file_with_efforts_of_another_model_is_stale_and_pending() -> Result<(), IndexError> {
        use crate::store::index::effort::effort_pending;
        let conn = memory_db();
        let rated = vec![effortful(0, "Guitar", 3.0, 20)];
        write_entry(&conn, &entry("/music/a.gp5", "A", "X", rated), 1)?;
        write_entry(
            &conn,
            &entry("/music/b.gp5", "B", "X", vec![track(0, "Keys", "Keys")]),
            1,
        )?;
        // Opened from elsewhere: no run under the root reads it again.
        let elsewhere = vec![effortful(0, "Bass", 1.0, 20)];
        write_entry(&conn, &entry("/elsewhere/c.gp5", "C", "X", elsewhere), 1)?;
        let known = known_under(&conn, Path::new("/music"))?;
        assert!(!known["/music/a.gp5"].stale && !known["/music/b.gp5"].stale);
        assert_eq!(effort_pending(&conn, Path::new("/music"))?, 0);
        let skips: f64 = conn.query_row(
            "SELECT effort_skips FROM tracks t JOIN files f ON f.id = t.file_id WHERE f.path = '/music/a.gp5'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(skips, 12.0);
        // Rated by the model before: only the file with an effort is read
        // again.
        conn.execute("UPDATE notation SET effort_version = NULL", [])?;
        let known = known_under(&conn, Path::new("/music"))?;
        assert!(known["/music/a.gp5"].stale);
        assert!(!known["/music/b.gp5"].stale);
        assert_eq!(effort_pending(&conn, Path::new("/music"))?, 1);
        Ok(())
    }

    #[test]
    fn a_file_without_a_current_moodbar_is_read_again() -> Result<(), IndexError> {
        let conn = memory_db();
        write_entry(&conn, &entry("/music/a.gp5", "A", "X", vec![]), 1)?;
        assert!(!known_under(&conn, Path::new("/music"))?["/music/a.gp5"].stale);
        let file_id: i64 = conn.query_row("SELECT id FROM files", [], |row| row.get(0))?;
        assert_eq!(moods_of(&conn, &[file_id])?[&file_id], [200, 100, 0, 0]);
        conn.execute("UPDATE notation SET mood_version = NULL, mood = NULL", [])?;
        assert!(known_under(&conn, Path::new("/music"))?["/music/a.gp5"].stale);
        assert!(moods_of(&conn, &[file_id])?.is_empty());
        Ok(())
    }

    #[test]
    fn known_and_counts_stay_under_the_root() -> Result<(), IndexError> {
        let conn = memory_db();
        write_entry(&conn, &entry("/music/a.gp5", "A", "X", vec![]), 1)?;
        write_entry(&conn, &failed("/music/sub/b.gp5"), 1)?;
        write_entry(&conn, &entry("/musicals/c.gp5", "C", "X", vec![]), 1)?;
        let known = known_under(&conn, Path::new("/music"))?;
        let mut paths: Vec<&String> = known.keys().collect();
        paths.sort();
        assert_eq!(paths, ["/music/a.gp5", "/music/sub/b.gp5"]);
        assert_eq!(
            known["/music/a.gp5"],
            IndexedFile {
                known: Known {
                    size: 100,
                    mtime: 5
                },
                stale: false,
            }
        );
        assert!(!known["/music/sub/b.gp5"].stale, "unreadable");
        assert_eq!(counts_under(&conn, Path::new("/music"))?, (1, 1));
        assert_eq!(counts_under(&conn, Path::new("/"))?, (2, 1));
        Ok(())
    }

    #[test]
    fn removing_cascades() -> Result<(), IndexError> {
        let conn = memory_db();
        write_entry(
            &conn,
            &entry("/m/a.gp5", "A", "X", vec![track(0, "T", "Guitar")]),
            1,
        )?;
        write_entry(&conn, &entry("/m/b.gp5", "B", "X", vec![]), 1)?;
        remove_paths(&conn, &["/m/a.gp5".to_owned(), "/m/missing.gp5".to_owned()])?;
        assert_eq!(count(&conn, "files"), 1);
        assert_eq!(count(&conn, "tracks"), 0);
        assert_eq!(count(&conn, "fingerprints"), 1);
        assert_eq!(count(&conn, "files_text"), 1);
        Ok(())
    }

    #[test]
    fn fingerprints_come_back_only_when_unchanged() -> Result<(), IndexError> {
        let conn = memory_db();
        let written = entry("/m/a.gp5", "Song", "Band", vec![]);
        write_entry(&conn, &written, 1)?;
        let expected = written
            .outcome
            .as_ref()
            .map(|record| record.fingerprint.clone())
            .ok();
        let path = Path::new("/m/a.gp5");
        assert_eq!(stored_fingerprint(&conn, path, 100, 5)?, expected);
        assert_eq!(stored_fingerprint(&conn, path, 101, 5)?, None);
        assert_eq!(stored_fingerprint(&conn, path, 100, 6)?, None);
        assert_eq!(
            stored_fingerprint(&conn, Path::new("/m/other.gp5"), 100, 5)?,
            None
        );
        Ok(())
    }

    #[test]
    fn fingerprints_under_the_root_only_and_readable() -> Result<(), IndexError> {
        let conn = memory_db();
        write_entry(&conn, &entry("/music/a.gp5", "A", "X", vec![]), 1)?;
        write_entry(&conn, &failed("/music/b.gp5"), 1)?;
        write_entry(&conn, &entry("/other/c.gp5", "C", "Y", vec![]), 1)?;
        let found = fingerprints_under(&conn, Path::new("/music"))?;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "A");
        assert_eq!(found[0].artist.as_deref(), Some("X"));
        assert_eq!(found[0].fingerprint.path, PathBuf::from("/music/a.gp5"));
        assert_eq!(found[0].fingerprint.content_hash, u64::MAX - 1);
        assert_eq!(
            fingerprints_of(&conn, &["/music/a.gp5", "/music/b.gp5", "/music/z.gp5"])?,
            found
        );
        let with = |hash| fingerprints_with(&conn, Path::new("/music"), &[1, hash]);
        assert_eq!(with(u64::MAX - 1)?, found, "not /other/c.gp5");
        assert!(with(2)?.is_empty());
        Ok(())
    }

    #[test]
    fn styles_come_back_by_path_with_when_they_were_read() -> Result<(), IndexError> {
        let conn = memory_db();
        let style = PlayingStyle {
            single: 0.5,
            chords: 0.25,
            arpeggios: 0.125,
            thumb_bass: 1.0,
        };
        let styled = TrackRecord {
            style: Some(style),
            ..track(0, "Lead", "Guitar")
        };
        // The drums (no style) are left out.
        let tracks = vec![styled, track(1, "Drums", "Drums")];
        write_entry(&conn, &entry("/m/a.gp5", "A", "X", tracks), 1)?;
        write_entry(&conn, &entry("/m/silent.gp5", "S", "X", vec![]), 1)?;
        write_entry(&conn, &failed("/m/broken.gp5"), 1)?;
        let found = styles_of(
            &conn,
            &[
                "/m/a.gp5",
                "/m/silent.gp5",
                "/m/broken.gp5",
                "/m/unknown.gp5",
            ],
        )?;
        let mut paths: Vec<&String> = found.keys().collect();
        paths.sort();
        assert_eq!(paths, ["/m/a.gp5", "/m/silent.gp5"]);
        let styled = &found["/m/a.gp5"];
        assert_eq!(
            styled.known,
            Known {
                size: 100,
                mtime: 5
            }
        );
        assert_eq!(
            styled.tracks,
            [TrackStyle {
                index: 0,
                name: "Lead".to_owned(),
                style
            }]
        );
        assert!(found["/m/silent.gp5"].tracks.is_empty());
        assert!(styles_of(&conn, &[])?.is_empty());
        Ok(())
    }

    #[test]
    fn last_run_round_trips() -> Result<(), IndexError> {
        let conn = memory_db();
        assert_eq!(last_run(&conn)?, None);
        set_last_run(&conn, 1_700_000_000)?;
        set_last_run(&conn, 1_800_000_000)?;
        assert_eq!(last_run(&conn)?, Some(1_800_000_000));
        Ok(())
    }

    #[test]
    fn library_entries_have_an_artist_and_sit_under_the_root() -> Result<(), IndexError> {
        let conn = memory_db();
        write_entry(&conn, &entry("/music/b.gp5", "B", "Zappa", vec![]), 1)?;
        write_entry(&conn, &entry("/music/a.gp5", "A", "ABBA", vec![]), 1)?;
        write_entry(&conn, &entry("/music/none.gp5", "N", " ", vec![]), 1)?;
        write_entry(&conn, &entry("/elsewhere/c.gp5", "C", "Queen", vec![]), 1)?;
        write_entry(&conn, &failed("/music/broken.gp5"), 1)?;
        let entries = library_entries(&conn, Path::new("/music"))?;
        let paths: Vec<&str> = entries.iter().map(|entry| entry.path.as_str()).collect();
        assert_eq!(paths, ["/music/a.gp5", "/music/b.gp5"]);
        assert_eq!(entries[0].album.as_deref(), Some("ABBA album"));
        Ok(())
    }

    #[test]
    fn album_and_year_are_read_by_path() -> Result<(), IndexError> {
        let conn = memory_db();
        write_entry(&conn, &entry("/music/a.gp5", "A", "Band", vec![]), 1)?;
        write_entry(&conn, &failed("/music/broken.gp5"), 1)?;
        conn.execute(
            "UPDATE files SET year = 1999 WHERE path = '/music/a.gp5'",
            [],
        )?;
        let found = album_and_year(
            &conn,
            &["/music/a.gp5", "/music/broken.gp5", "/nowhere.gp5"],
        )?;
        assert_eq!(found.len(), 1, "not the failed file, nor an unknown one");
        assert_eq!(
            found.get("/music/a.gp5"),
            Some(&AlbumYear {
                album: Some("Band album".to_owned()),
                year: Some(1999)
            })
        );
        Ok(())
    }
}
