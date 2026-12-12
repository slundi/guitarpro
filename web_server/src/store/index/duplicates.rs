//! What the library-wide duplicate view reads of the index: every readable
//! file's notation fingerprint and song identity, its tracks' notation, and
//! (for the page shown, or the fuzzy comparison) names and histograms.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use guitarpro::analysis::notation::NOTATION_HASH_VERSION;
use rusqlite::{Connection, params};

use super::search::{GROUP_ARTIST_KEY, mb_joins};
use super::store::hash_from_sql;
use super::{IndexError, root_range};
use crate::store::fingerprint::{Fingerprint, note_hist_from_blob};

/// A readable file with a current notation fingerprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotationFile {
    pub id: i64,
    pub path: String,
    pub format: String,
    pub size: u64,
    pub title: String,
    pub artist: Option<String>,
    /// The music's author (`files.author`).
    pub author: Option<String>,
    pub tab_writer: Option<String>,
    pub notes_text: Option<String>,
    pub score_hash: u64,
    pub timeline_hash: u64,
    pub bytes_hash: u64,
    pub mixer_hash: u64,
    /// The song it's a version of, as the Search's songs: the artist (its
    /// MusicBrainz name first) and the title's keys; `None` without an
    /// artist or a title.
    pub song_key: Option<String>,
    /// Its sure MusicBrainz match's recording, and the names to show.
    pub mb_song: Option<String>,
    pub mb_artist_name: Option<String>,
    pub mb_song_title: Option<String>,
    /// Its tracks' notation, in the file's order: (hash, written).
    pub tracks: Vec<(u64, bool)>,
}

/// SQL of a file's song key (`files` as `f`, [`mb_joins`] joined).
fn song_key_sql() -> String {
    format!(
        "CASE WHEN {GROUP_ARTIST_KEY} = '' OR f.song_key IS NULL THEN NULL
              ELSE {GROUP_ARTIST_KEY} || char(31) || f.song_key END"
    )
}

/// The readable files under `root` with a current notation fingerprint,
/// with their tracks' notation.
pub fn notation_files(conn: &Connection, root: &Path) -> Result<Vec<NotationFile>, IndexError> {
    let (lower, upper) = root_range(root);
    let mut statement = conn.prepare(&format!(
        "SELECT f.id, f.path, f.format, f.size, f.title, f.artist, f.author,
                n.tab_writer, n.notes_text, n.score_hash, n.timeline_hash, n.bytes_hash,
                n.mixer_hash, {song_key}, fm.song_mbid, ma.name, ms.title
         FROM files f JOIN notation n ON n.file_id = f.id AND n.version = ?3
         {joins}
         WHERE f.error IS NULL AND f.path >= ?1 AND f.path < ?2
         ORDER BY f.id",
        song_key = song_key_sql(),
        joins = mb_joins(),
    ))?;
    let rows = statement.query_map(params![&lower, &upper, NOTATION_HASH_VERSION], |row| {
        let size: i64 = row.get(3)?;
        Ok(NotationFile {
            id: row.get(0)?,
            path: row.get(1)?,
            format: row.get(2)?,
            size: u64::try_from(size).unwrap_or(0),
            title: row.get(4)?,
            artist: row.get(5)?,
            author: row.get(6)?,
            tab_writer: row.get(7)?,
            notes_text: row.get(8)?,
            score_hash: hash_from_sql(row.get(9)?),
            timeline_hash: hash_from_sql(row.get(10)?),
            bytes_hash: hash_from_sql(row.get(11)?),
            mixer_hash: hash_from_sql(row.get(12)?),
            song_key: row.get(13)?,
            mb_song: row.get(14)?,
            mb_artist_name: row.get(15)?,
            mb_song_title: row.get(16)?,
            tracks: Vec::new(),
        })
    })?;
    let mut files: Vec<NotationFile> = rows.collect::<Result<_, _>>()?;

    // Tracks come ordered by file id like the files: walked side by side.
    let mut statement = conn.prepare(
        "SELECT t.file_id, coalesce(t.notation_hash, 0), coalesce(t.notation_written, 0)
         FROM tracks t
         JOIN notation n ON n.file_id = t.file_id AND n.version = ?3
         JOIN files f ON f.id = t.file_id
         WHERE f.error IS NULL AND f.path >= ?1 AND f.path < ?2
         ORDER BY t.file_id, t.idx",
    )?;
    let mut rows = statement.query(params![&lower, &upper, NOTATION_HASH_VERSION])?;
    let mut position = 0;
    while let Some(row) = rows.next()? {
        let file_id: i64 = row.get(0)?;
        while files.get(position).is_some_and(|file| file.id < file_id) {
            position += 1;
        }
        if let Some(file) = files.get_mut(position).filter(|file| file.id == file_id) {
            file.tracks.push((hash_from_sql(row.get(1)?), row.get(2)?));
        }
    }
    Ok(files)
}

/// What changes when the duplicate view's answer may: the files' rows
/// (added, removed, written again: their count, ids, latest write, sizes and
/// modification times), the MusicBrainz matches (songs, names) and the
/// files with a current notation fingerprint.
pub fn duplicates_signature(conn: &Connection) -> Result<[i64; 8], IndexError> {
    let (count, latest, ids, sizes): (i64, i64, i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(max(indexed_at), 0), CAST(total(id) AS INTEGER),
                CAST(total(size) + total(mtime / 1000000) AS INTEGER)
         FROM files",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    // Every match written (crawler or correction) sets `matched_at`; marking
    // one chosen by hand changes only `chosen_by`.
    let (matches, latest_match, weight): (i64, i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(max(matched_at), 0),
                CAST(total(confidence) + 1000 * total(chosen_by = 'user') AS INTEGER)
         FROM mb.file_match",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let hashed: i64 = conn.query_row(
        "SELECT count(*) FROM notation WHERE version = ?1",
        [NOTATION_HASH_VERSION],
        |row| row.get(0),
    )?;
    Ok([
        count,
        latest,
        ids,
        sizes,
        matches,
        latest_match,
        weight,
        hashed,
    ])
}

/// How many readable files under `root` have no current notation
/// fingerprint (indexed before it, or by another version).
pub fn not_hashed_count(conn: &Connection, root: &Path) -> Result<u64, IndexError> {
    let (lower, upper) = root_range(root);
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM files f LEFT JOIN notation n ON n.file_id = f.id
         WHERE f.error IS NULL AND f.path >= ?1 AND f.path < ?2
           AND coalesce(n.version, -1) != ?3",
        params![&lower, &upper, NOTATION_HASH_VERSION],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// The duplicate-scan fingerprints of the files `ids`, by id.
pub fn fingerprints_of(
    conn: &Connection,
    ids: &[i64],
) -> Result<HashMap<i64, Fingerprint>, IndexError> {
    let list = serde_json::to_string(ids).unwrap_or_else(|_| "[]".to_owned());
    let mut statement = conn.prepare(
        "SELECT f.id, f.path, p.content_hash, p.note_hist, p.measure_count, p.title_norm,
                p.artist_norm
         FROM files f JOIN fingerprints p ON p.file_id = f.id
         WHERE f.id IN (SELECT value FROM json_each(?1))",
    )?;
    let rows = statement.query_map([list], |row| {
        let blob: Vec<u8> = row.get(3)?;
        let measures: i64 = row.get(4)?;
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            hash_from_sql(row.get(2)?),
            blob,
            usize::try_from(measures).unwrap_or(0),
            row.get::<_, String>(5)?,
            row.get::<_, String>(6)?,
        ))
    })?;
    let mut found = HashMap::new();
    for row in rows {
        let (id, path, content_hash, blob, measure_count, title_norm, artist_norm) = row?;
        let Some(note_hist) = note_hist_from_blob(&blob) else {
            continue;
        };
        found.insert(
            id,
            Fingerprint {
                path: PathBuf::from(path),
                content_hash,
                note_hist,
                measure_count,
                title_norm,
                artist_norm,
            },
        );
    }
    Ok(found)
}

/// The track names of the files `ids`, each file's in its order.
pub fn track_names_of(
    conn: &Connection,
    ids: &[i64],
) -> Result<HashMap<i64, Vec<String>>, IndexError> {
    let list = serde_json::to_string(ids).unwrap_or_else(|_| "[]".to_owned());
    let mut statement = conn.prepare(
        "SELECT file_id, name FROM tracks WHERE file_id IN (SELECT value FROM json_each(?1))
         ORDER BY file_id, idx",
    )?;
    let rows = statement.query_map([list], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut names: HashMap<i64, Vec<String>> = HashMap::new();
    for row in rows {
        let (id, name) = row?;
        names.entry(id).or_default().push(name);
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::index::record::{TrackNotation, TrackRecord};
    use crate::store::index::search::attach_musicbrainz;
    use crate::store::index::store::tests::{entry, failed, memory_db, track};
    use crate::store::index::store::write_entry;

    /// An index with empty MusicBrainz tables attached, as every connection.
    fn db() -> Connection {
        let conn = memory_db();
        attach_musicbrainz(&conn, None).expect("musicbrainz");
        conn
    }

    fn noted(index: u8, name: &str, hash: u64) -> TrackRecord {
        TrackRecord {
            notation: TrackNotation {
                hash,
                written: true,
            },
            ..track(index, name, "Guitar")
        }
    }

    #[test]
    fn files_come_with_their_tracks_song_and_mb_names() -> Result<(), IndexError> {
        let conn = db();
        write_entry(
            &conn,
            &entry(
                "/m/a.gp5",
                "The Imperial March",
                "John Williams",
                vec![noted(0, "Lead", 1), noted(1, "Bass", u64::MAX)],
            ),
            1,
        )?;
        write_entry(
            &conn,
            &entry("/m/b.gp5", "Other", "", vec![noted(0, "Solo", 3)]),
            1,
        )?;
        write_entry(&conn, &failed("/m/c.gp5"), 1)?;
        write_entry(&conn, &entry("/elsewhere/d.gp5", "D", "X", vec![]), 1)?;
        conn.execute_batch(
            "INSERT INTO mb.mb_artist (mbid, name, name_key) VALUES ('a-jw', 'John Williams', 'johnwilliams');
             INSERT INTO mb.mb_song (mbid, title) VALUES ('s-im', 'The Imperial March');
             INSERT INTO mb.file_match (path, artist_mbid, song_mbid, confidence, chosen_by)
                 VALUES ('/m/a.gp5', 'a-jw', 's-im', 100, 'auto');",
        )?;
        let files = notation_files(&conn, Path::new("/m"))?;
        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["/m/a.gp5", "/m/b.gp5"]);
        let first = &files[0];
        assert_eq!(first.tracks, [(1, true), (u64::MAX, true)]);
        assert_eq!(first.score_hash, u64::MAX - 2);
        assert_eq!(
            first.song_key.as_deref(),
            Some("johnwilliams\u{1f}the imperial march")
        );
        assert_eq!(first.mb_song.as_deref(), Some("s-im"));
        assert_eq!(first.mb_artist_name.as_deref(), Some("John Williams"));
        assert_eq!(files[1].song_key, None, "no artist: a song of its own");
        assert_eq!(files[1].tracks, [(3, true)]);
        assert_eq!(not_hashed_count(&conn, Path::new("/m"))?, 0);

        conn.execute("DELETE FROM notation WHERE file_id = ?1", [first.id])?;
        assert_eq!(not_hashed_count(&conn, Path::new("/m"))?, 1);
        assert_eq!(notation_files(&conn, Path::new("/m"))?.len(), 1);
        Ok(())
    }

    #[test]
    fn names_and_fingerprints_by_id() -> Result<(), IndexError> {
        let conn = db();
        write_entry(
            &conn,
            &entry(
                "/m/a.gp5",
                "A",
                "X",
                vec![noted(0, "Lead", 1), noted(1, "Bass", 2)],
            ),
            1,
        )?;
        let id = notation_files(&conn, Path::new("/m"))?[0].id;
        assert_eq!(
            track_names_of(&conn, &[id])?.get(&id).cloned(),
            Some(vec!["Lead".to_owned(), "Bass".to_owned()])
        );
        let fingerprints = fingerprints_of(&conn, &[id, 999])?;
        assert_eq!(fingerprints.len(), 1);
        assert_eq!(fingerprints[&id].measure_count, 32);
        Ok(())
    }

    #[test]
    fn the_signature_moves_with_files_matches_and_notations() -> Result<(), IndexError> {
        let conn = db();
        let empty = duplicates_signature(&conn)?;
        assert_eq!(empty, [0; 8]);
        write_entry(
            &conn,
            &entry("/m/a.gp5", "A", "X", vec![noted(0, "Lead", 1)]),
            1,
        )?;
        let one = duplicates_signature(&conn)?;
        assert_ne!(one, empty);
        assert_eq!(duplicates_signature(&conn)?, one, "nothing changed");

        // Written again later (a re-index of a changed file).
        write_entry(
            &conn,
            &entry("/m/a.gp5", "A", "X", vec![noted(0, "Lead", 2)]),
            2,
        )?;
        let rewritten = duplicates_signature(&conn)?;
        assert_ne!(rewritten, one);

        conn.execute_batch(
            "INSERT INTO mb.file_match (path, artist_mbid, song_mbid, confidence, chosen_by,
                                       matched_at)
                 VALUES ('/m/a.gp5', 'a', 's', 100, 'auto', 5);",
        )?;
        let matched = duplicates_signature(&conn)?;
        assert_ne!(matched, rewritten);
        // A correction to another recording, written later.
        conn.execute(
            "UPDATE mb.file_match SET song_mbid = 't', matched_at = 6",
            [],
        )?;
        let corrected = duplicates_signature(&conn)?;
        assert_ne!(corrected, matched);
        // Marked chosen by hand.
        conn.execute("UPDATE mb.file_match SET chosen_by = 'user'", [])?;
        let chosen = duplicates_signature(&conn)?;
        assert_ne!(chosen, corrected);

        conn.execute("DELETE FROM notation", [])?;
        assert_ne!(duplicates_signature(&conn)?, chosen);
        Ok(())
    }
}
