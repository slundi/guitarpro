//! Tables of the library index. The schema version is kept in
//! `PRAGMA user_version`; a database of another version is emptied and
//! rebuilt (it's a cache: a re-index fills it again).

use rusqlite::Connection;

use super::search::{album_group_key, artist_group_key, song_group_key};
use super::{IndexError, text};

/// Bump when the tables change.
pub const SCHEMA_VERSION: i32 = 5;

const DROP: &str = "
DROP TABLE IF EXISTS files_text;
DROP TABLE IF EXISTS files_fts;
DROP TABLE IF EXISTS fingerprints;
DROP TABLE IF EXISTS notation;
DROP TABLE IF EXISTS bar_index;
DROP TABLE IF EXISTS tracks;
DROP TABLE IF EXISTS files;
DROP TABLE IF EXISTS meta;
DROP TABLE IF EXISTS audio_files;
";

const CREATE: &str = "
CREATE TABLE files (
    id            INTEGER PRIMARY KEY,
    path          TEXT    NOT NULL UNIQUE,
    size          INTEGER NOT NULL,
    -- Modification time, nanoseconds since the Unix epoch.
    mtime         INTEGER NOT NULL,
    title         TEXT    NOT NULL DEFAULT '',
    artist        TEXT,
    album         TEXT,
    author        TEXT,
    tempo         REAL,
    measure_count INTEGER,
    -- The song's year, from its metadata (see `service::index::record`).
    year          INTEGER,
    -- What artist and album group under: every spelling of a name meets
    -- (see `search::artist_group_key`, `search::album_group_key`).
    artist_key    TEXT,
    album_key     TEXT,
    -- The versions of a song (with the artist) group under it: the title
    -- without a track number, folded (see `search::song_group_key`).
    song_key      TEXT,
    -- Lowercase extension: gp3, gp4, gp5, gp, gpx, mscz.
    format        TEXT    NOT NULL,
    indexed_at    INTEGER NOT NULL,
    -- When the index first saw the file (seconds since the Unix epoch):
    -- kept when it is read again or moved (see `run.rs`).
    added_at      INTEGER,
    -- Why the file couldn't be read; NULL when it was.
    error         TEXT
);

CREATE TABLE tracks (
    file_id       INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    idx           INTEGER NOT NULL,
    name          TEXT    NOT NULL,
    -- General MIDI program name, \"Drums\" for percussion.
    instrument    TEXT    NOT NULL,
    -- Guitar, Bass, Drums, Keys, Strings, Brass, Reed/Pipe, Synth, Vocals, Other.
    family        TEXT    NOT NULL,
    tuning_name   TEXT,
    string_count  INTEGER NOT NULL,
    capo          INTEGER NOT NULL,
    is_percussion INTEGER NOT NULL,
    has_tab       INTEGER NOT NULL,
    -- NULL when the format's lyrics / chords aren't read.
    has_lyrics    INTEGER,
    has_chords    INTEGER,
    fill_ratio    REAL    NOT NULL,
    -- Neighbouring strings the notes are on (NULL without tab or notes),
    -- the lowest and highest notes (MIDI; NULL for drums and no notes):
    -- the search by strings and by range.
    strings_used  INTEGER,
    pitch_low     INTEGER,
    pitch_high    INTEGER,
    -- Playing style shares (0–1, see `record::PlayingStyle`); all NULL for
    -- drums and tracks without notes.
    single_ratio     REAL,
    chord_ratio      REAL,
    arpeggio_ratio   REAL,
    thumb_bass_ratio REAL,
    -- The top note of each beat, for searching by notes (see
    -- `melody.rs`); NULL for drums and tracks without notes.
    melody_pitches   TEXT,
    melody_intervals TEXT,
    melody_bars      BLOB,
    -- The fretting-hand effort (see `effort.rs`): Guitar and Bass tracks
    -- with a note only, else all NULL. The score, the bars played, the
    -- hardest bar (0-based) and its effort, then what drives it.
    effort_score      REAL,
    effort_bars       INTEGER,
    effort_hard_bar   INTEGER,
    effort_hardest    REAL,
    effort_span_mm    REAL,
    effort_span_frets INTEGER,
    effort_shifts     REAL,
    effort_barres     REAL,
    effort_nps        REAL,
    effort_impossible INTEGER,
    -- String skips per minute (added to version 5 in place).
    effort_skips      REAL,
    -- Its notation fingerprint (the u64 bit for bit) and whether anything
    -- is written on it (see `notation`).
    notation_hash     INTEGER,
    notation_written  INTEGER,
    -- Each bar's shape and base pitch (see `bars.rs`); NULL for drums and
    -- tracks without notes.
    bars              BLOB,
    PRIMARY KEY (file_id, idx)
);
CREATE INDEX tracks_family ON tracks(family);
CREATE INDEX tracks_tuning ON tracks(tuning_name);

CREATE TABLE fingerprints (
    file_id       INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
    -- The u64 hash, bit for bit.
    content_hash  INTEGER NOT NULL,
    -- 128 little-endian u32.
    note_hist     BLOB    NOT NULL,
    measure_count INTEGER NOT NULL,
    title_norm    TEXT    NOT NULL,
    artist_norm   TEXT    NOT NULL
);

-- The text index `files_text` (row id = files.id) is made by
-- `text::migrate`, also in place for a database from before it.

CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

/// The duplicate view's notation fingerprints (added to version 5 in place):
/// a file's row is made by the run that reads it, and a run reads again the
/// readable files without one of the current version
/// (`guitarpro::analysis::notation::NOTATION_HASH_VERSION`). The hashes are
/// u64s bit for bit.
const NOTATION: &str = "
CREATE TABLE IF NOT EXISTS notation (
    file_id       INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
    version       INTEGER NOT NULL,
    -- The timeline and the written tracks, whatever their order.
    score_hash    INTEGER NOT NULL,
    timeline_hash INTEGER NOT NULL,
    -- The file's bytes, and its mixer whatever the track order.
    bytes_hash    INTEGER NOT NULL,
    mixer_hash    INTEGER NOT NULL,
    tab_writer    TEXT,
    -- Notice, comments and instructions (cut).
    notes_text    TEXT,
    -- `guitarpro::analysis::bars::BAR_HASH_VERSION` of its tracks' bars.
    bars_version  INTEGER,
    -- `guitarpro::analysis::effort::EFFORT_VERSION` of its tracks' efforts.
    effort_version INTEGER,
    -- The moodbar: (energy, register) bytes per slice, and
    -- `guitarpro::analysis::mood::MOOD_VERSION` of them.
    mood          BLOB,
    mood_version  INTEGER
);
CREATE INDEX IF NOT EXISTS notation_score ON notation(score_hash);
";

/// The exact-bars search's lookup (Roadmap-web 20.5, added to version 5 in
/// place, filled like the notation): each track's distinct bar shapes (a
/// u32), to find the tracks having a bar.
const BAR_INDEX: &str = "
CREATE TABLE IF NOT EXISTS bar_index (
    shape   INTEGER NOT NULL,
    file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    idx     INTEGER NOT NULL,
    PRIMARY KEY (shape, file_id, idx)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS bar_index_file ON bar_index(file_id);
";

/// Indexes added after their tables: created where missing, so a database
/// keeps its rows. Artist and album are listed for "text anywhere"; their
/// keys group suggestions and results, and filter a picked name.
const INDEXES: &str = "
CREATE INDEX IF NOT EXISTS files_artist ON files(artist);
CREATE INDEX IF NOT EXISTS files_album ON files(album);
CREATE INDEX IF NOT EXISTS files_year ON files(year);
CREATE INDEX IF NOT EXISTS files_artist_key ON files(artist_key);
CREATE INDEX IF NOT EXISTS files_album_key ON files(album_key);
CREATE INDEX IF NOT EXISTS files_song_key ON files(song_key);
CREATE INDEX IF NOT EXISTS files_added ON files(added_at);
";

/// Give every row its artist, album and song keys, from the names already
/// stored (no file is read again): for a database from before a key column.
fn fill_keys(conn: &Connection) -> Result<(), IndexError> {
    type Names = (i64, Option<String>, Option<String>, String);
    let rows: Vec<Names> = {
        let mut statement = conn.prepare("SELECT id, artist, album, title FROM files")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?;
        rows.collect::<Result<_, _>>()?
    };
    let transaction = conn.unchecked_transaction()?;
    {
        let mut update = transaction.prepare(
            "UPDATE files SET artist_key = ?2, album_key = ?3, song_key = ?4 WHERE id = ?1",
        )?;
        for (id, artist, album, title) in &rows {
            update.execute(rusqlite::params![
                id,
                artist.as_deref().and_then(artist_group_key),
                album.as_deref().and_then(album_group_key),
                song_group_key(title),
            ])?;
        }
    }
    transaction.commit()?;
    Ok(())
}

fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool, IndexError> {
    let mut statement = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = statement.query_map([], |row| row.get::<_, String>(1))?;
    for name in names {
        if name? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Put the database in WAL mode and make sure its tables are this
/// version's.
pub fn prepare(conn: &Connection) -> Result<(), IndexError> {
    // `journal_mode` answers with the mode it set.
    let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version != SCHEMA_VERSION {
        if version != 0 {
            tracing::info!(
                found = version,
                expected = SCHEMA_VERSION,
                "library index schema changed — rebuilding its tables"
            );
        }
        conn.execute_batch(&format!(
            "BEGIN; {DROP} {CREATE} PRAGMA user_version = {SCHEMA_VERSION}; COMMIT;"
        ))?;
    }
    // Added to version 3 in place: the rows stay (a column is filled by the
    // next full rebuild, an index needs none).
    if !has_column(conn, "files", "year")? {
        conn.execute_batch("ALTER TABLE files ADD COLUMN year INTEGER")?;
    }
    // Added to version 4 in place, filled from the stored names.
    let mut added = false;
    for column in ["artist_key", "album_key", "song_key"] {
        if !has_column(conn, "files", column)? {
            conn.execute_batch(&format!("ALTER TABLE files ADD COLUMN {column} TEXT"))?;
            added = true;
        }
    }
    if added {
        fill_keys(conn)?;
    }
    // Added to version 5 in place, filled by the next run (which reads the
    // files without a notation row).
    for column in ["notation_hash", "notation_written"] {
        if !has_column(conn, "tracks", column)? {
            conn.execute_batch(&format!("ALTER TABLE tracks ADD COLUMN {column} INTEGER"))?;
        }
    }
    // Added to version 5 in place: a file already indexed was added when it
    // was last modified (not all on the day of the upgrade).
    if !has_column(conn, "files", "added_at")? {
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE files ADD COLUMN added_at INTEGER;
             UPDATE files SET added_at = mtime / 1000000000;
             COMMIT;",
        )?;
    }
    conn.execute_batch(NOTATION)?;
    // Added to version 5 in place, filled by the next run (which reads the
    // files whose bars aren't stored).
    if !has_column(conn, "tracks", "bars")? {
        conn.execute_batch("ALTER TABLE tracks ADD COLUMN bars BLOB")?;
    }
    if !has_column(conn, "notation", "bars_version")? {
        conn.execute_batch("ALTER TABLE notation ADD COLUMN bars_version INTEGER")?;
    }
    // Added to version 5 in place (string skips), filled by the next run
    // (which reads the files whose efforts are of another model).
    if !has_column(conn, "tracks", "effort_skips")? {
        conn.execute_batch("ALTER TABLE tracks ADD COLUMN effort_skips REAL")?;
    }
    if !has_column(conn, "notation", "effort_version")? {
        conn.execute_batch("ALTER TABLE notation ADD COLUMN effort_version INTEGER")?;
    }
    // Added to version 5 in place (moodbar), filled by the next run (which
    // reads the files without one of the current version).
    if !has_column(conn, "notation", "mood_version")? {
        conn.execute_batch(
            "ALTER TABLE notation ADD COLUMN mood BLOB;
             ALTER TABLE notation ADD COLUMN mood_version INTEGER",
        )?;
    }
    conn.execute_batch(BAR_INDEX)?;
    conn.execute_batch(super::audio::CREATE_AUDIO)?;
    conn.execute_batch(INDEXES)?;
    // Added to version 4 in place (Roadmap-web 17.2), from `files_fts` and
    // the attached MusicBrainz database.
    text::migrate(conn)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_names(conn: &Connection) -> rusqlite::Result<Vec<String>> {
        let mut statement = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'files_text_%' ORDER BY name")?;
        let names = statement.query_map([], |row| row.get(0))?;
        names.collect()
    }

    #[test]
    fn a_new_database_gets_every_table_and_the_version() -> Result<(), IndexError> {
        let conn = Connection::open_in_memory()?;
        prepare(&conn)?;
        assert_eq!(
            table_names(&conn)?,
            [
                "audio_files",
                "bar_index",
                "files",
                "files_text",
                "fingerprints",
                "meta",
                "notation",
                "tracks"
            ]
        );
        let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, SCHEMA_VERSION);
        Ok(())
    }

    #[test]
    fn preparing_twice_keeps_the_rows() -> Result<(), IndexError> {
        let conn = Connection::open_in_memory()?;
        prepare(&conn)?;
        conn.execute("INSERT INTO meta (key, value) VALUES ('k', 'v')", [])?;
        prepare(&conn)?;
        let count: i64 = conn.query_row("SELECT count(*) FROM meta", [], |row| row.get(0))?;
        assert_eq!(count, 1);
        Ok(())
    }

    #[test]
    fn a_version_3_database_gains_the_artist_and_album_indexes_in_place() -> Result<(), IndexError>
    {
        let conn = Connection::open_in_memory()?;
        prepare(&conn)?;
        conn.execute_batch("DROP INDEX files_artist; DROP INDEX files_album;")?;
        conn.execute(
            "INSERT INTO files (path, size, mtime, format, indexed_at) VALUES ('/a.gp5', 1, 2, 'gp5', 3)",
            [],
        )?;
        prepare(&conn)?;
        let indexes: i64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'index' AND name IN ('files_artist', 'files_album')",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(indexes, 2);
        let files: i64 = conn.query_row("SELECT count(*) FROM files", [], |row| row.get(0))?;
        assert_eq!(files, 1, "kept, no re-index");
        Ok(())
    }

    #[test]
    fn a_version_3_database_gains_the_year_column_in_place() -> Result<(), IndexError> {
        let conn = Connection::open_in_memory()?;
        // A version 3 `files` as it was, with a row.
        conn.execute_batch(&format!(
            "{} PRAGMA user_version = {SCHEMA_VERSION};",
            CREATE.replace("    year          INTEGER,\n", "")
        ))?;
        assert!(!has_column(&conn, "files", "year")?);
        conn.execute(
            "INSERT INTO files (path, size, mtime, format, indexed_at) VALUES ('/a.gp5', 1, 2, 'gp5', 3)",
            [],
        )?;
        prepare(&conn)?;
        assert!(has_column(&conn, "files", "year")?);
        let year: Option<i64> = conn.query_row("SELECT year FROM files", [], |row| row.get(0))?;
        assert_eq!(year, None, "kept, filled by the next full rebuild");
        Ok(())
    }

    #[test]
    fn a_database_without_added_dates_gets_them_from_the_modification_times()
    -> Result<(), IndexError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(&format!(
            "{} PRAGMA user_version = {SCHEMA_VERSION};",
            CREATE.replace("    added_at      INTEGER,\n", "")
        ))?;
        assert!(!has_column(&conn, "files", "added_at")?);
        conn.execute(
            "INSERT INTO files (path, size, mtime, format, indexed_at)
             VALUES ('/a.gp5', 1, 1700000000123456789, 'gp5', 3)",
            [],
        )?;
        prepare(&conn)?;
        let added: Option<i64> =
            conn.query_row("SELECT added_at FROM files", [], |row| row.get(0))?;
        assert_eq!(added, Some(1_700_000_000), "kept, dated by its mtime");
        Ok(())
    }

    #[test]
    fn a_database_without_keys_gains_them_filled_in_place() -> Result<(), IndexError> {
        let conn = Connection::open_in_memory()?;
        // `files` as it was before the keys, with rows.
        conn.execute_batch(&format!(
            "{} PRAGMA user_version = {SCHEMA_VERSION};",
            CREATE
                .replace("    artist_key    TEXT,\n", "")
                .replace("    album_key     TEXT,\n", "")
                .replace("    song_key      TEXT,\n", "")
        ))?;
        assert!(!has_column(&conn, "files", "artist_key")?);
        conn.execute_batch(
            "INSERT INTO files (path, size, mtime, format, indexed_at, artist, album, title)
                 VALUES ('/a.gp5', 1, 2, 'gp5', 3, 'The Iron Maiden', 'Piece  of MIND',
                         '03 - The Trooper'),
                        ('/b.gp5', 1, 2, 'gp5', 3, '  ', NULL, ''),
                        ('/c.gp5', 1, 2, 'gp5', 3, NULL, NULL, '1979');",
        )?;
        prepare(&conn)?;
        let mut statement =
            conn.prepare("SELECT artist_key, album_key, song_key FROM files ORDER BY path")?;
        let keys: Vec<(Option<String>, Option<String>, Option<String>)> = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(
            keys,
            [
                (
                    some("ironmaiden"),
                    some("piece of mind"),
                    some("the trooper")
                ),
                (None, None, None),
                (None, None, some("1979")),
            ]
        );
        let indexes: i64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'index'
             AND name IN ('files_artist_key', 'files_album_key', 'files_song_key')",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(indexes, 3);
        Ok(())
    }

    #[test]
    fn a_database_without_notation_gains_it_in_place() -> Result<(), IndexError> {
        let conn = Connection::open_in_memory()?;
        // The tables as they were before the notation, with a file.
        conn.execute_batch(&format!(
            "{} PRAGMA user_version = {SCHEMA_VERSION};",
            CREATE.replace(
                "    notation_hash     INTEGER,\n    notation_written  INTEGER,\n",
                ""
            )
        ))?;
        assert!(!has_column(&conn, "tracks", "notation_hash")?);
        conn.execute(
            "INSERT INTO files (path, size, mtime, format, indexed_at) VALUES ('/a.gp5', 1, 2, 'gp5', 3)",
            [],
        )?;
        prepare(&conn)?;
        assert!(has_column(&conn, "tracks", "notation_hash")?);
        assert!(has_column(&conn, "tracks", "notation_written")?);
        let (files, notations): (i64, i64) = conn.query_row(
            "SELECT (SELECT count(*) FROM files), (SELECT count(*) FROM notation)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(
            (files, notations),
            (1, 0),
            "kept; read again by the next run"
        );
        Ok(())
    }

    #[test]
    fn a_database_without_bars_or_skips_gains_them_in_place() -> Result<(), IndexError> {
        let conn = Connection::open_in_memory()?;
        // The tables as they were before the bars and the string skips,
        // with a file.
        conn.execute_batch(&format!(
            "{} {} PRAGMA user_version = {SCHEMA_VERSION};",
            CREATE
                .replace(
                    "    -- Each bar's shape and base pitch (see `bars.rs`); NULL for drums and\n    -- tracks without notes.\n    bars              BLOB,\n",
                    ""
                )
                .replace(
                    "    -- String skips per minute (added to version 5 in place).\n    effort_skips      REAL,\n",
                    ""
                ),
            NOTATION
                .replace("    notes_text    TEXT,\n", "    notes_text    TEXT\n")
                .replace(
                    "    -- `guitarpro::analysis::bars::BAR_HASH_VERSION` of its tracks' bars.\n    bars_version  INTEGER,\n    -- `guitarpro::analysis::effort::EFFORT_VERSION` of its tracks' efforts.\n    effort_version INTEGER,\n    -- The moodbar: (energy, register) bytes per slice, and\n    -- `guitarpro::analysis::mood::MOOD_VERSION` of them.\n    mood          BLOB,\n    mood_version  INTEGER\n",
                    ""
                )
        ))?;
        assert!(!has_column(&conn, "tracks", "bars")?);
        assert!(!has_column(&conn, "tracks", "effort_skips")?);
        assert!(!has_column(&conn, "notation", "bars_version")?);
        assert!(!has_column(&conn, "notation", "effort_version")?);
        assert!(!has_column(&conn, "notation", "mood_version")?);
        conn.execute(
            "INSERT INTO files (path, size, mtime, format, indexed_at) VALUES ('/a.gp5', 1, 2, 'gp5', 3)",
            [],
        )?;
        prepare(&conn)?;
        assert!(has_column(&conn, "tracks", "bars")?);
        assert!(has_column(&conn, "notation", "bars_version")?);
        assert!(has_column(&conn, "tracks", "effort_skips")?);
        assert!(has_column(&conn, "notation", "effort_version")?);
        assert!(has_column(&conn, "notation", "mood")?);
        assert!(has_column(&conn, "notation", "mood_version")?);
        assert!(table_names(&conn)?.contains(&"bar_index".to_owned()));
        let files: i64 = conn.query_row("SELECT count(*) FROM files", [], |row| row.get(0))?;
        assert_eq!(files, 1, "kept; read again by the next run");
        Ok(())
    }

    #[test]
    fn another_version_is_rebuilt() -> Result<(), IndexError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "CREATE TABLE files (id INTEGER PRIMARY KEY, legacy TEXT); PRAGMA user_version = 99;",
        )?;
        prepare(&conn)?;
        // The new `files` has a `path` column, the old one didn't.
        conn.execute(
            "INSERT INTO files (path, size, mtime, format, indexed_at) VALUES ('/a.gp5', 1, 2, 'gp5', 3)",
            [],
        )?;
        let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, SCHEMA_VERSION);
        Ok(())
    }

    #[test]
    fn fts5_folds_diacritics_and_matches_prefixes() -> Result<(), IndexError> {
        let conn = Connection::open_in_memory()?;
        prepare(&conn)?;
        conn.execute(
            "INSERT INTO files_text (rowid, title, artist, album, author, tracks, mb_album)
             VALUES (1, 'Déjà Vu', 'Beyoncé', '', '', 'Lead Guitar', 'Dangerously in Love')",
            [],
        )?;
        for query in [
            "\"beyonce\"",
            "\"deja\"*",
            "\"lea\"* \"gui\"*",
            "\"dangerous\"*",
        ] {
            let found: i64 = conn.query_row(
                "SELECT count(*) FROM files_text WHERE files_text MATCH ?1",
                [query],
                |row| row.get(0),
            )?;
            assert_eq!(found, 1, "{query}");
        }
        Ok(())
    }
}
