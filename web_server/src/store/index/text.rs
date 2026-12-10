//! The text index (Roadmap-web 17.2): one FTS5 table, `files_text`, with
//! each file's own text next to its sure MusicBrainz match's names, so one
//! `MATCH` finds a file by either.
//!
//! Own text: title, artist, album, author, track names and instruments,
//! and the file name (its stem) when the title is empty. Names: the matched
//! artist's name, its keys (name and aliases, matched whole: "gnr",
//! "acdc"), the album's and the song's titles. The names need the
//! MusicBrainz database attached as `mb` ([`super::search::attach_musicbrainz`]);
//! without it they stay empty.
//!
//! Kept current: the index run writes a file's row with its names
//! ([`write_text`]); every match written, corrected, cleared or moved, and
//! a dump import, rewrites the names ([`refresh_names`]); so does a check
//! at startup, for changes made while the server was off.

use std::path::Path;

use rusqlite::{Connection, params};

use super::IndexError;
use super::search::register_functions;
use crate::store::musicbrainz::data::sure_match_sql;

/// The table, with its own text columns first (the snippets come from them)
/// and the names after.
///
/// `prefix = '1 2'` keeps the one and two letter prefixes of every word:
/// the first keystrokes of a search (`"b"*`) then read one list instead of
/// merging thousands. On 180k files: the ranked page 25–50 % faster, the
/// count about 3×, for 14 % more file (`'1 2 3'` added size, no speed).
pub const CREATE_TEXT: &str = "
CREATE VIRTUAL TABLE files_text USING fts5(
    title, artist, album, author, tracks, file_name,
    mb_artist, mb_keys, mb_album, mb_song,
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '1 2'
);";

/// How many own text columns come first.
pub const OWN_COLUMNS: usize = 6;

/// The columns a typed word starts a word of (all but the keys, matched
/// whole).
pub const WORD_COLUMNS: &str =
    "title artist album author tracks file_name mb_artist mb_album mb_song";

/// The bm25 weights, column by column: a file found by its own text ranks
/// before one found only by its match's names.
pub const RANK: &str = "bm25(files_text, 1, 1, 1, 1, 1, 1, 0.01, 0.01, 0.01, 0.01)";

/// A file's own text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnText<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub author: &'a str,
    /// Each track's name and instrument.
    pub tracks: &'a str,
    /// [`file_name_text`].
    pub file_name: &'a str,
}

/// The file name searched for a file: its stem (no folders, no extension)
/// when its title is empty, else nothing (it mostly repeats the metadata).
pub fn file_name_text(path: &str, title: &str) -> String {
    if !title.trim().is_empty() {
        return String::new();
    }
    Path::new(path)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The joins after `files f` giving each file's sure match's names
/// ([`NAMES`]).
fn names_joins() -> String {
    format!(
        " LEFT JOIN mb.file_match fm ON fm.path = f.path AND {}
          LEFT JOIN mb.mb_artist ma ON ma.mbid = fm.artist_mbid
          LEFT JOIN mb.mb_album mal ON mal.mbid = fm.album_mbid
          LEFT JOIN mb.mb_song ms ON ms.mbid = fm.song_mbid",
        sure_match_sql("fm")
    )
}

/// The names columns, with [`names_joins`]: artist, keys, album, song
/// (empty without a sure match).
const NAMES: &str = "coalesce(ma.name, ''),
    trim(coalesce(ma.name_key, '') || ' ' || coalesce((SELECT group_concat(al.alias_key, ' ')
        FROM mb.mb_artist_alias al WHERE al.artist_mbid = ma.mbid), '')),
    coalesce(mal.title, ''), coalesce(ms.title, '')";

/// Whether the MusicBrainz database is attached as `mb`.
pub fn musicbrainz_attached(conn: &Connection) -> Result<bool, IndexError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_database_list WHERE name = 'mb')",
        [],
        |row| row.get(0),
    )?)
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool, IndexError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |row| row.get(0),
    )?)
}

/// Write the text row of the file `file_id` (its old one removed first),
/// with its names when MusicBrainz is attached. In the caller's
/// transaction.
pub fn write_text(conn: &Connection, file_id: i64, own: &OwnText<'_>) -> Result<(), IndexError> {
    let values = params![
        file_id,
        own.title,
        own.artist,
        own.album,
        own.author,
        own.tracks,
        own.file_name
    ];
    let sql = if musicbrainz_attached(conn)? {
        format!(
            "INSERT INTO files_text (rowid, title, artist, album, author, tracks, file_name,
                                     mb_artist, mb_keys, mb_album, mb_song)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, {NAMES} FROM files f{} WHERE f.id = ?1",
            names_joins()
        )
    } else {
        "INSERT INTO files_text (rowid, title, artist, album, author, tracks, file_name,
                                 mb_artist, mb_keys, mb_album, mb_song)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, '', '', '', '')"
            .to_owned()
    };
    remove_text(conn, file_id)?;
    conn.prepare_cached(&sql)?.execute(values)?;
    Ok(())
}

/// Remove the text row of the file `file_id`, if any.
pub fn remove_text(conn: &Connection, file_id: i64) -> Result<(), IndexError> {
    conn.prepare_cached("DELETE FROM files_text WHERE rowid = ?1")?
        .execute([file_id])?;
    Ok(())
}

/// Give a database from before the text index its table, in place: the own
/// text from `files_fts` (no file is read again), the names from the
/// attached MusicBrainz database, then `files_fts` goes. Whether it did.
pub fn migrate(conn: &Connection) -> Result<bool, IndexError> {
    if table_exists(conn, "files_text")? {
        return Ok(false);
    }
    // `file_name_text()` in SQL.
    register_functions(conn)?;
    let names = if musicbrainz_attached(conn)? {
        (NAMES.to_owned(), names_joins())
    } else {
        ("'', '', '', ''".to_owned(), String::new())
    };
    let transaction = conn.unchecked_transaction()?;
    transaction.execute_batch(CREATE_TEXT)?;
    if table_exists(&transaction, "files_fts")? {
        let copied = transaction.execute(
            &format!(
                "INSERT INTO files_text (rowid, title, artist, album, author, tracks, file_name,
                                         mb_artist, mb_keys, mb_album, mb_song)
                 SELECT old.rowid, old.title, old.artist, old.album, old.author, old.tracks,
                        file_name_text(f.path, old.title), {}
                 FROM files_fts old JOIN files f ON f.id = old.rowid{}",
                names.0, names.1
            ),
            [],
        )?;
        transaction.execute_batch("DROP TABLE files_fts")?;
        tracing::info!(files = copied, "library index: text index built in place");
    }
    transaction.commit()?;
    Ok(true)
}

/// Whose names [`refresh_names`] rewrites.
#[derive(Debug, Clone, Copy)]
pub enum NamesOf<'a> {
    /// Every file (a dump import, the check at startup).
    All,
    /// The files at these paths (their matches changed).
    Paths(&'a [String]),
}

/// Rewrite the names of the files `which` from their sure matches now: only
/// the rows whose names changed are written. Nothing without MusicBrainz
/// attached. How many rows changed.
pub fn refresh_names(conn: &Connection, which: NamesOf<'_>) -> Result<usize, IndexError> {
    if !musicbrainz_attached(conn)? {
        return Ok(0);
    }
    type Names = [String; 4];
    let (filter, paths) = match which {
        NamesOf::All => ("", None),
        NamesOf::Paths([]) => return Ok(0),
        NamesOf::Paths(paths) => (
            " WHERE f.path IN (SELECT value FROM json_each(?1))",
            Some(serde_json::to_string(paths).unwrap_or_else(|_| "[]".to_owned())),
        ),
    };
    let changed: Vec<(i64, Names)> = {
        let mut statement = conn.prepare(&format!(
            "SELECT t.rowid, t.mb_artist, t.mb_keys, t.mb_album, t.mb_song, {NAMES}
             FROM files f JOIN files_text t ON t.rowid = f.id{}{filter}",
            names_joins()
        ))?;
        let read = |row: &rusqlite::Row<'_>| -> rusqlite::Result<(i64, Names, Names)> {
            let names = |first: usize| -> rusqlite::Result<Names> {
                Ok([
                    row.get::<_, Option<String>>(first)?.unwrap_or_default(),
                    row.get::<_, Option<String>>(first + 1)?.unwrap_or_default(),
                    row.get::<_, Option<String>>(first + 2)?.unwrap_or_default(),
                    row.get::<_, Option<String>>(first + 3)?.unwrap_or_default(),
                ])
            };
            Ok((row.get(0)?, names(1)?, names(5)?))
        };
        let rows = match &paths {
            Some(list) => statement.query_map([list], read)?,
            None => statement.query_map([], read)?,
        };
        let mut changed = Vec::new();
        for row in rows {
            let (rowid, stored, now) = row?;
            if stored != now {
                changed.push((rowid, now));
            }
        }
        changed
    };
    if changed.is_empty() {
        return Ok(0);
    }
    let write = |conn: &Connection| -> Result<(), IndexError> {
        let mut update = conn.prepare_cached(
            "UPDATE files_text SET mb_artist = ?2, mb_keys = ?3, mb_album = ?4, mb_song = ?5
             WHERE rowid = ?1",
        )?;
        for (rowid, [artist, keys, album, song]) in &changed {
            update.execute(params![rowid, artist, keys, album, song])?;
        }
        Ok(())
    };
    if conn.is_autocommit() {
        let transaction = conn.unchecked_transaction()?;
        write(&transaction)?;
        transaction.commit()?;
    } else {
        write(conn)?;
    }
    Ok(changed.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::index::schema;
    use crate::store::index::search::attach_musicbrainz;

    fn names_of(conn: &Connection, rowid: i64) -> rusqlite::Result<[String; 4]> {
        conn.query_row(
            "SELECT mb_artist, mb_keys, mb_album, mb_song FROM files_text WHERE rowid = ?1",
            [rowid],
            |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?]),
        )
    }

    fn found(conn: &Connection, query: &str) -> rusqlite::Result<Vec<i64>> {
        let mut statement =
            conn.prepare("SELECT rowid FROM files_text WHERE files_text MATCH ?1 ORDER BY rowid")?;
        let rows = statement.query_map([query], |row| row.get(0))?;
        rows.collect()
    }

    const MATCHED: &str = "
        INSERT INTO mb.mb_artist (mbid, name, name_key) VALUES ('a-gnr', 'Guns N’ Roses', 'gunsnroses');
        INSERT INTO mb.mb_artist_alias (artist_mbid, alias_key) VALUES ('a-gnr', 'gnr');
        INSERT INTO mb.mb_album (mbid, title) VALUES ('r-appetite', 'Appetite for Destruction');
        INSERT INTO mb.mb_song (mbid, title) VALUES ('s-jungle', 'Welcome to the Jungle');
        INSERT INTO mb.file_match (path, artist_mbid, album_mbid, song_mbid, confidence, chosen_by)
            VALUES ('/m/jungle.gp5', 'a-gnr', 'r-appetite', 's-jungle', 90, 'auto'),
                   ('/m/unsure.gp5', 'a-gnr', NULL, NULL, 30, 'auto');";

    fn library() -> Result<Connection, IndexError> {
        let conn = Connection::open_in_memory()?;
        schema::prepare(&conn)?;
        attach_musicbrainz(&conn, None)?;
        conn.execute_batch(MATCHED)?;
        conn.execute_batch(
            "INSERT INTO files (id, path, size, mtime, format, indexed_at)
             VALUES (1, '/m/jungle.gp5', 1, 1, 'gp5', 1), (2, '/m/unsure.gp5', 1, 1, 'gp5', 1),
                    (3, '/m/other.gp5', 1, 1, 'gp5', 1);",
        )?;
        Ok(conn)
    }

    #[test]
    fn the_file_name_counts_only_without_a_title() {
        assert_eq!(
            file_name_text("/m/a/Some Band - Song.gp5", "  "),
            "Some Band - Song"
        );
        assert_eq!(file_name_text("/m/a/Some Band - Song.gp5", "Song"), "");
        assert_eq!(file_name_text("/m/a/noext", ""), "noext");
    }

    #[test]
    fn a_row_carries_its_sure_matchs_names() -> Result<(), IndexError> {
        let conn = library()?;
        let own = OwnText {
            title: "Jungle",
            ..OwnText::default()
        };
        for id in 1..=3 {
            write_text(&conn, id, &own)?;
        }
        assert_eq!(
            names_of(&conn, 1)?,
            [
                "Guns N’ Roses",
                "gunsnroses gnr",
                "Appetite for Destruction",
                "Welcome to the Jungle"
            ]
        );
        // An unsure match, or none: no names.
        assert_eq!(names_of(&conn, 2)?, ["", "", "", ""]);
        assert_eq!(names_of(&conn, 3)?, ["", "", "", ""]);
        // Written again: one row.
        write_text(&conn, 1, &own)?;
        assert_eq!(found(&conn, "\"jungle\"")?, [1, 2, 3]);
        assert_eq!(found(&conn, "mb_keys : \"gnr\"")?, [1]);
        assert_eq!(found(&conn, "\"appet\"*")?, [1]);
        Ok(())
    }

    #[test]
    fn names_follow_the_matches_and_only_changed_rows_are_written() -> Result<(), IndexError> {
        let conn = library()?;
        for id in 1..=3 {
            write_text(&conn, id, &OwnText::default())?;
        }
        assert_eq!(refresh_names(&conn, NamesOf::All)?, 0);

        // Chosen by hand: sure whatever its confidence.
        conn.execute_batch(
            "UPDATE mb.file_match SET chosen_by = 'user' WHERE path = '/m/unsure.gp5'",
        )?;
        let unsure = ["/m/unsure.gp5".to_owned()];
        assert_eq!(refresh_names(&conn, NamesOf::Paths(&unsure))?, 1);
        assert_eq!(names_of(&conn, 2)?[0], "Guns N’ Roses");

        // Cleared: the names go.
        conn.execute_batch("DELETE FROM mb.file_match WHERE path = '/m/jungle.gp5'")?;
        assert_eq!(refresh_names(&conn, NamesOf::Paths(&[]))?, 0);
        assert_eq!(refresh_names(&conn, NamesOf::All)?, 1);
        assert_eq!(names_of(&conn, 1)?, ["", "", "", ""]);

        // Inside the caller's transaction too.
        let transaction = conn.unchecked_transaction()?;
        transaction.execute_batch("UPDATE mb.mb_artist SET name = 'GN’R'")?;
        assert_eq!(refresh_names(&transaction, NamesOf::All)?, 1);
        transaction.commit()?;
        assert_eq!(names_of(&conn, 2)?[0], "GN’R");
        Ok(())
    }

    #[test]
    fn without_musicbrainz_rows_have_no_names() -> Result<(), IndexError> {
        let conn = Connection::open_in_memory()?;
        schema::prepare(&conn)?;
        conn.execute(
            "INSERT INTO files (id, path, size, mtime, format, indexed_at)
             VALUES (1, '/m/a.gp5', 1, 1, 'gp5', 1)",
            [],
        )?;
        write_text(
            &conn,
            1,
            &OwnText {
                title: "A",
                ..OwnText::default()
            },
        )?;
        assert_eq!(names_of(&conn, 1)?, ["", "", "", ""]);
        assert_eq!(refresh_names(&conn, NamesOf::All)?, 0);
        Ok(())
    }

    #[test]
    fn an_old_database_gets_the_text_index_in_place() -> Result<(), IndexError> {
        let conn = Connection::open_in_memory()?;
        schema::prepare(&conn)?;
        // As before 17.2: `files_fts`, no `files_text`.
        conn.execute_batch(
            "DROP TABLE files_text;
             CREATE VIRTUAL TABLE files_fts USING fts5(title, artist, album, author, tracks,
                 tokenize = 'unicode61 remove_diacritics 2');
             INSERT INTO files (id, path, size, mtime, format, indexed_at)
             VALUES (1, '/m/jungle.gp5', 1, 1, 'gp5', 1), (2, '/m/Untitled riff.gp5', 1, 1, 'gp5', 1);
             INSERT INTO files_fts (rowid, title, artist, album, author, tracks)
             VALUES (1, 'Jungle', 'GNR', '', '', 'Lead Guitar'), (2, '', '', '', '', '');",
        )?;
        attach_musicbrainz(&conn, None)?;
        conn.execute_batch(MATCHED)?;
        assert!(migrate(&conn)?);
        assert!(!table_exists(&conn, "files_fts")?);
        assert_eq!(found(&conn, "\"lead\" \"appetite\"")?, [1]);
        assert_eq!(found(&conn, "file_name : \"riff\"")?, [2]);
        // Done once.
        assert!(!migrate(&conn)?);
        Ok(())
    }
}
