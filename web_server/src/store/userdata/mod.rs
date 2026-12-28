//! The user's own library data — favorites and recently opened files — in
//! a small SQLite database in the user *data* folder
//! (`guitar-io/library.db` under `$XDG_DATA_HOME` or `~/.local/share`;
//! `%APPDATA%` on Windows, see [`crate::app_dirs`]).
//!
//! Unlike the library index (a cache, rebuilt at will), this is user data:
//! a schema change migrates it, it's never emptied, and it works without
//! the index.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::Connection;
use thiserror::Error;

use crate::app_dirs::{Kind, app_dir};

pub mod artists;
pub mod audio;
pub mod bands;
pub mod edits;
pub mod favorite_tracks;
pub mod favorites;
pub mod gear;
pub mod gigs;
pub mod known_files;
pub mod licks;
pub mod presets;
pub mod recents;
pub mod settings;
pub mod setups;
pub mod tags;
pub mod track_orders;
pub mod track_remap;

const DB_FILE: &str = "library.db";
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// Each step brings the schema from version `i` to `i + 1`; append only,
/// never edit a released step.
const MIGRATIONS: &[&str] = &[
    "
CREATE TABLE favorites (
    path          TEXT    PRIMARY KEY,
    title         TEXT    NOT NULL DEFAULT '',
    artist        TEXT,
    -- Milliseconds since the Unix epoch.
    added_at      INTEGER NOT NULL,
    -- The duplicate-scan fingerprint, to find the file again if it moves;
    -- NULL when the file couldn't be read.
    content_hash  INTEGER,
    note_hist     BLOB,
    measure_count INTEGER,
    title_norm    TEXT,
    artist_norm   TEXT
);
CREATE TABLE recents (
    path      TEXT    PRIMARY KEY,
    title     TEXT    NOT NULL DEFAULT '',
    artist    TEXT,
    -- Milliseconds since the Unix epoch.
    opened_at INTEGER NOT NULL
);
",
    "
-- Bars of one track saved as a lick or a riff.
CREATE TABLE licks (
    id            INTEGER PRIMARY KEY,
    path          TEXT    NOT NULL,
    track         INTEGER NOT NULL,
    track_name    TEXT    NOT NULL DEFAULT '',
    -- 0-based measure indexes, first <= last.
    first_bar     INTEGER NOT NULL,
    last_bar      INTEGER NOT NULL,
    kind          TEXT    NOT NULL CHECK (kind IN ('lick', 'riff')),
    -- What the user called it; '' for none.
    name          TEXT    NOT NULL DEFAULT '',
    title         TEXT    NOT NULL DEFAULT '',
    artist        TEXT,
    -- Milliseconds since the Unix epoch.
    added_at      INTEGER NOT NULL,
    -- The score's fingerprint, to find the file again if it moves.
    content_hash  INTEGER,
    note_hist     BLOB,
    measure_count INTEGER,
    title_norm    TEXT,
    artist_norm   TEXT
);
CREATE INDEX licks_path ON licks(path);
",
    "
-- Artists pinned to Favorites › Artists.
CREATE TABLE pinned_artists (
    -- 'mb:<MusicBrainz artist id>', else 'text:<the name's artist key>'.
    key      TEXT    PRIMARY KEY,
    -- The MusicBrainz name, else the name as a file writes it.
    name     TEXT    NOT NULL,
    mbid     TEXT,
    -- Milliseconds since the Unix epoch.
    added_at INTEGER NOT NULL
);
",
    "
-- Tracks starred in a favorite score's track list (its first one is what
-- a fresh open shows).
CREATE TABLE favorite_tracks (
    path     TEXT    NOT NULL,
    -- 0-based track index.
    track    INTEGER NOT NULL,
    -- The track's name when starred.
    name     TEXT    NOT NULL DEFAULT '',
    -- Milliseconds since the Unix epoch.
    added_at INTEGER NOT NULL,
    PRIMARY KEY (path, track)
);
",
    "
-- Settings kept with the user's data (the UI language…); a missing key is
-- its default.
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
",
    "
-- Gear the user owns: an instrument, an effect, an amp…
CREATE TABLE gear (
    id       INTEGER PRIMARY KEY,
    kind     TEXT    NOT NULL,
    name     TEXT    NOT NULL,
    -- The name folded (lower case, no accents): unique per kind.
    name_key TEXT    NOT NULL,
    -- JSON: the kind's fields and the controls, checked by the server.
    spec     TEXT    NOT NULL,
    -- Milliseconds since the Unix epoch.
    added_at INTEGER NOT NULL,
    UNIQUE (kind, name_key)
);
",
    "
-- Presets: an optional instrument and an effect chain from the gear, with
-- the control values the user set (the others follow the gear's defaults).
CREATE TABLE presets (
    id       INTEGER PRIMARY KEY,
    name     TEXT    NOT NULL,
    -- The name folded (lower case, no accents): unique.
    name_key TEXT    NOT NULL UNIQUE,
    -- JSON: instrument, chain, notes; checked by the server.
    spec     TEXT    NOT NULL,
    -- Milliseconds since the Unix epoch.
    added_at INTEGER NOT NULL
);
",
    "
-- A score with track setups: what's known of it, to find it again if it
-- moves (the duplicate-scan fingerprint, like a favorite's).
CREATE TABLE setup_files (
    path          TEXT    PRIMARY KEY,
    title         TEXT    NOT NULL DEFAULT '',
    artist        TEXT,
    content_hash  INTEGER,
    note_hist     BLOB,
    measure_count INTEGER,
    title_norm    TEXT,
    artist_norm   TEXT
);
-- How a track of a score is played with the user's presets: named, one
-- default per track; parts (JSON) say from which bar which preset plays,
-- with the values it changes.
CREATE TABLE track_setups (
    id         INTEGER PRIMARY KEY,
    path       TEXT    NOT NULL,
    -- 0-based track index, and its name when saved (to find it again if
    -- the tracks were reordered).
    track      INTEGER NOT NULL,
    track_name TEXT    NOT NULL DEFAULT '',
    name       TEXT    NOT NULL,
    -- The name folded: unique per track.
    name_key   TEXT    NOT NULL,
    is_default INTEGER NOT NULL DEFAULT 0,
    parts      TEXT    NOT NULL,
    -- Milliseconds since the Unix epoch.
    added_at   INTEGER NOT NULL,
    UNIQUE (path, track, name_key)
);
CREATE INDEX track_setups_path ON track_setups(path);
",
    "
-- The order a score's tracks are shown in (view only: the file keeps its
-- own): JSON [{ index, name }], first shown first.
CREATE TABLE track_orders (
    path       TEXT    PRIMARY KEY,
    tracks     TEXT    NOT NULL,
    -- Milliseconds since the Unix epoch.
    updated_at INTEGER NOT NULL
);
",
    "
-- The user's tags (Part 14), each in a namespace or plain
-- (`ambiance:calm`, `to learn`).
CREATE TABLE tag_namespaces (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    name      TEXT    NOT NULL,
    -- The folded name: one namespace per name, case and accents ignored.
    name_key  TEXT    NOT NULL UNIQUE,
    -- A file has one tag of it at most: a new one replaces the other.
    one_value INTEGER NOT NULL DEFAULT 0,
    -- A color of the client's palette.
    color     TEXT    NOT NULL
);
CREATE TABLE tags (
    -- Never reused: clients keep ids (filters, the tags of a list).
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    -- 0 for a plain tag (NULLs would never clash in the UNIQUE below).
    namespace_id INTEGER NOT NULL DEFAULT 0,
    name         TEXT    NOT NULL,
    name_key     TEXT    NOT NULL,
    -- Milliseconds since the Unix epoch.
    added_at     INTEGER NOT NULL,
    UNIQUE (namespace_id, name_key)
);
-- The files with tags, with what finds them again when they move.
CREATE TABLE tagged_files (
    path          TEXT    PRIMARY KEY,
    title         TEXT    NOT NULL DEFAULT '',
    artist        TEXT,
    content_hash  INTEGER,
    note_hist     BLOB,
    measure_count INTEGER,
    title_norm    TEXT,
    artist_norm   TEXT
);
CREATE TABLE file_tags (
    path     TEXT    NOT NULL,
    tag_id   INTEGER NOT NULL,
    -- Milliseconds since the Unix epoch.
    added_at INTEGER NOT NULL,
    PRIMARY KEY (path, tag_id)
) WITHOUT ROWID;
CREATE INDEX file_tags_tag ON file_tags(tag_id);
",
    "
-- The user's bands (Part 21): who's in them, the scores they play, and who
-- plays which track with which of its setups.
CREATE TABLE people (
    -- Never reused, as a band's: clients keep ids.
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    name     TEXT    NOT NULL,
    -- Shown instead of the name; '' for none.
    nickname TEXT    NOT NULL DEFAULT '',
    -- The shown name folded (lower case, no accents).
    name_key TEXT    NOT NULL UNIQUE,
    -- The user: one person at most.
    is_me    INTEGER NOT NULL DEFAULT 0,
    -- Milliseconds since the Unix epoch.
    added_at INTEGER NOT NULL
);
CREATE TABLE bands (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    name     TEXT    NOT NULL,
    name_key TEXT    NOT NULL UNIQUE,
    -- A color of the client's palette.
    color    TEXT    NOT NULL,
    -- Milliseconds since the Unix epoch.
    added_at INTEGER NOT NULL
);
CREATE TABLE band_members (
    band_id   INTEGER NOT NULL,
    person_id INTEGER NOT NULL,
    PRIMARY KEY (band_id, person_id)
) WITHOUT ROWID;
CREATE INDEX band_members_person ON band_members(person_id);
-- The files of the bands' songs, with what finds them again when they move.
CREATE TABLE band_files (
    path          TEXT    PRIMARY KEY,
    title         TEXT    NOT NULL DEFAULT '',
    artist        TEXT,
    content_hash  INTEGER,
    note_hist     BLOB,
    measure_count INTEGER,
    title_norm    TEXT,
    artist_norm   TEXT
);
-- A score a band plays.
CREATE TABLE band_songs (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    band_id  INTEGER NOT NULL,
    path     TEXT    NOT NULL,
    -- Milliseconds since the Unix epoch.
    added_at INTEGER NOT NULL,
    UNIQUE (band_id, path)
);
CREATE INDEX band_songs_path ON band_songs(path);
-- Who plays a track of it; several people may, and one several tracks.
CREATE TABLE song_players (
    song_id    INTEGER NOT NULL,
    -- 0-based track index, and its name when saved (to find it again if
    -- the tracks were reordered).
    track      INTEGER NOT NULL,
    person_id  INTEGER NOT NULL,
    track_name TEXT    NOT NULL DEFAULT '',
    -- One of the track's setups (track_setups); NULL for its default.
    setup_id   INTEGER,
    PRIMARY KEY (song_id, track, person_id)
) WITHOUT ROWID;
CREATE INDEX song_players_person ON song_players(person_id);
CREATE INDEX song_players_setup ON song_players(setup_id);
-- What hangs on a deleted row goes with it.
CREATE TRIGGER person_deleted AFTER DELETE ON people BEGIN
    DELETE FROM band_members WHERE person_id = OLD.id;
    DELETE FROM song_players WHERE person_id = OLD.id;
END;
CREATE TRIGGER band_deleted AFTER DELETE ON bands BEGIN
    DELETE FROM band_members WHERE band_id = OLD.id;
    DELETE FROM band_songs WHERE band_id = OLD.id;
END;
CREATE TRIGGER band_member_deleted AFTER DELETE ON band_members BEGIN
    DELETE FROM song_players WHERE person_id = OLD.person_id
        AND song_id IN (SELECT id FROM band_songs WHERE band_id = OLD.band_id);
END;
CREATE TRIGGER band_song_deleted AFTER DELETE ON band_songs BEGIN
    DELETE FROM song_players WHERE song_id = OLD.id;
    DELETE FROM band_files WHERE path = OLD.path
        AND NOT EXISTS (SELECT 1 FROM band_songs WHERE path = OLD.path);
END;
CREATE TRIGGER track_setup_deleted AFTER DELETE ON track_setups BEGIN
    UPDATE song_players SET setup_id = NULL WHERE setup_id = OLD.id;
END;
",
    "
-- Where a song stands in its band (21.3): proposal, testing, approved,
-- rejected or dropped. The songs there were had nobody's word yet.
ALTER TABLE band_songs ADD COLUMN status TEXT NOT NULL DEFAULT 'proposal';
",
    "
-- Gigs (21.7). A song's length as the band plays it, in seconds; NULL:
-- MusicBrainz's, else unknown.
ALTER TABLE band_songs ADD COLUMN length_s INTEGER;
CREATE TABLE gigs (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    band_id  INTEGER NOT NULL,
    venue    TEXT    NOT NULL DEFAULT '',
    -- YYYY-MM-DD, and HH:MM or ''.
    date     TEXT    NOT NULL,
    time     TEXT    NOT NULL DEFAULT '',
    -- The slot, breaks included, in seconds; NULL: none.
    target_s INTEGER,
    -- Milliseconds since the Unix epoch.
    added_at INTEGER NOT NULL
);
CREATE INDEX gigs_band ON gigs(band_id);
-- The set list: a band song (band_songs.id), or a break (song_id NULL)
-- with its length in seconds and its name.
CREATE TABLE gig_entries (
    gig_id   INTEGER NOT NULL,
    position INTEGER NOT NULL,
    song_id  INTEGER,
    break_s  INTEGER,
    label    TEXT    NOT NULL DEFAULT '',
    PRIMARY KEY (gig_id, position)
) WITHOUT ROWID;
CREATE INDEX gig_entries_song ON gig_entries(song_id);
CREATE TRIGGER band_gigs_deleted AFTER DELETE ON bands BEGIN
    DELETE FROM gigs WHERE band_id = OLD.id;
END;
CREATE TRIGGER gig_deleted AFTER DELETE ON gigs BEGIN
    DELETE FROM gig_entries WHERE gig_id = OLD.id;
END;
CREATE TRIGGER gig_song_deleted AFTER DELETE ON band_songs BEGIN
    DELETE FROM gig_entries WHERE song_id = OLD.id;
END;
",
    "
-- Recordings linked to scores (Roadmap-audio-sync).
CREATE TABLE audio_links (
    score_path   TEXT    NOT NULL,
    audio_path   TEXT    NOT NULL,
    -- One of a score's links is its default; `active`: it plays when the
    -- score is opened.
    is_default   INTEGER NOT NULL DEFAULT 0,
    active       INTEGER NOT NULL DEFAULT 0,
    -- The sync map (the offset and tempo sync's).
    tempo_factor REAL    NOT NULL DEFAULT 1,
    anchors      TEXT    NOT NULL DEFAULT '[]',
    -- The score's bars when linked.
    bar_count    INTEGER,
    -- The audio file's, to find it again when it moves.
    size         INTEGER NOT NULL,
    duration_ms  INTEGER,
    title        TEXT,
    artist       TEXT,
    -- Milliseconds since the Unix epoch.
    added_at     INTEGER NOT NULL,
    PRIMARY KEY (score_path, audio_path)
) WITHOUT ROWID;
-- The linked scores, with what finds them again when they move.
CREATE TABLE audio_score_files (
    path          TEXT    PRIMARY KEY,
    title         TEXT    NOT NULL DEFAULT '',
    artist        TEXT,
    content_hash  INTEGER,
    note_hist     BLOB,
    measure_count INTEGER,
    title_norm    TEXT,
    artist_norm   TEXT
);
CREATE TRIGGER audio_link_deleted AFTER DELETE ON audio_links BEGIN
    DELETE FROM audio_score_files WHERE path = OLD.score_path
        AND NOT EXISTS (SELECT 1 FROM audio_links WHERE score_path = OLD.score_path);
END;
",
];

#[derive(Error, Debug)]
pub enum UserDataError {
    #[error("library database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("library database: {0}")]
    Io(#[from] std::io::Error),
    #[error("library database is version {found}, newer than this server knows ({known})")]
    TooNew { found: i32, known: i32 },
}

/// `guitar-io/library.db` in the user data folder; `None` when there's no
/// home to put it in.
pub fn default_db_path() -> Option<PathBuf> {
    app_dir(Kind::Data).map(|dir| dir.join(DB_FILE))
}

/// Now, in milliseconds since the Unix epoch.
pub fn unix_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// The user library database.
#[derive(Debug)]
pub struct UserLibrary {
    db_path: PathBuf,
}

impl UserLibrary {
    /// Open (creating it and its folder if needed) the database at
    /// `db_path`, migrating it to this version. One from a newer server is
    /// refused rather than touched.
    pub fn open(db_path: &Path) -> Result<Self, UserDataError> {
        if let Some(parent) = db_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        let library = Self {
            db_path: db_path.to_path_buf(),
        };
        migrate(&mut library.connect()?)?;
        Ok(library)
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn connect(&self) -> Result<Connection, UserDataError> {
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
pub fn migrate(conn: &mut Connection) -> Result<(), UserDataError> {
    let found: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let known = schema_version();
    if found > known {
        return Err(UserDataError::TooNew { found, known });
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn memory_db() -> Connection {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        migrate(&mut conn).expect("migrate");
        conn
    }

    #[test]
    fn a_new_database_is_migrated_to_the_latest_version() -> Result<(), UserDataError> {
        let conn = memory_db();
        let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, schema_version());
        for table in [
            "favorites",
            "recents",
            "licks",
            "pinned_artists",
            "favorite_tracks",
            "settings",
            "gear",
            "presets",
            "setup_files",
            "track_setups",
            "track_orders",
            "tag_namespaces",
            "tags",
            "tagged_files",
            "file_tags",
        ] {
            let count: i64 =
                conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })?;
            assert_eq!(count, 0);
        }
        Ok(())
    }

    #[test]
    fn migrating_again_keeps_the_rows() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        conn.execute(
            "INSERT INTO recents (path, title, opened_at) VALUES ('/a.gp5', 'A', 1)",
            [],
        )?;
        migrate(&mut conn)?;
        let count: i64 = conn.query_row("SELECT count(*) FROM recents", [], |row| row.get(0))?;
        assert_eq!(count, 1);
        Ok(())
    }

    #[test]
    fn a_version_1_database_gains_licks_and_keeps_its_favorites() -> Result<(), UserDataError> {
        let mut conn = Connection::open_in_memory()?;
        conn.execute_batch(MIGRATIONS[0])?;
        conn.execute_batch("PRAGMA user_version = 1")?;
        conn.execute(
            "INSERT INTO favorites (path, title, added_at) VALUES ('/a.gp5', 'A', 1)",
            [],
        )?;
        migrate(&mut conn)?;
        let favorites: i64 =
            conn.query_row("SELECT count(*) FROM favorites", [], |row| row.get(0))?;
        let licks: i64 = conn.query_row("SELECT count(*) FROM licks", [], |row| row.get(0))?;
        assert_eq!((favorites, licks), (1, 0));
        Ok(())
    }

    #[test]
    fn a_version_2_database_gains_pinned_artists_and_keeps_its_licks() -> Result<(), UserDataError>
    {
        let mut conn = Connection::open_in_memory()?;
        conn.execute_batch(MIGRATIONS[0])?;
        conn.execute_batch(MIGRATIONS[1])?;
        conn.execute_batch("PRAGMA user_version = 2")?;
        conn.execute(
            "INSERT INTO licks (path, track, first_bar, last_bar, kind, added_at)
             VALUES ('/a.gp5', 0, 1, 2, 'riff', 1)",
            [],
        )?;
        migrate(&mut conn)?;
        let licks: i64 = conn.query_row("SELECT count(*) FROM licks", [], |row| row.get(0))?;
        let pinned: i64 =
            conn.query_row("SELECT count(*) FROM pinned_artists", [], |row| row.get(0))?;
        assert_eq!((licks, pinned), (1, 0));
        Ok(())
    }

    #[test]
    fn a_version_4_database_gains_settings_and_keeps_its_favorite_tracks()
    -> Result<(), UserDataError> {
        let mut conn = Connection::open_in_memory()?;
        for step in &MIGRATIONS[..4] {
            conn.execute_batch(step)?;
        }
        conn.execute_batch("PRAGMA user_version = 4")?;
        conn.execute(
            "INSERT INTO favorite_tracks (path, track, added_at) VALUES ('/a.gp5', 0, 1)",
            [],
        )?;
        migrate(&mut conn)?;
        let tracks: i64 =
            conn.query_row("SELECT count(*) FROM favorite_tracks", [], |row| row.get(0))?;
        let settings: i64 =
            conn.query_row("SELECT count(*) FROM settings", [], |row| row.get(0))?;
        assert_eq!((tracks, settings), (1, 0));
        Ok(())
    }

    #[test]
    fn a_version_5_database_gains_gear_and_keeps_its_settings() -> Result<(), UserDataError> {
        let mut conn = Connection::open_in_memory()?;
        for step in &MIGRATIONS[..5] {
            conn.execute_batch(step)?;
        }
        conn.execute_batch("PRAGMA user_version = 5")?;
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('language', 'fr')",
            [],
        )?;
        migrate(&mut conn)?;
        let settings: i64 =
            conn.query_row("SELECT count(*) FROM settings", [], |row| row.get(0))?;
        let gear: i64 = conn.query_row("SELECT count(*) FROM gear", [], |row| row.get(0))?;
        assert_eq!((settings, gear), (1, 0));
        Ok(())
    }

    #[test]
    fn a_version_6_database_gains_presets_and_keeps_its_gear() -> Result<(), UserDataError> {
        let mut conn = Connection::open_in_memory()?;
        for step in &MIGRATIONS[..6] {
            conn.execute_batch(step)?;
        }
        conn.execute_batch("PRAGMA user_version = 6")?;
        conn.execute(
            "INSERT INTO gear (kind, name, name_key, spec, added_at)
             VALUES ('effect', 'DS-1', 'ds-1', '{}', 1)",
            [],
        )?;
        migrate(&mut conn)?;
        let gear: i64 = conn.query_row("SELECT count(*) FROM gear", [], |row| row.get(0))?;
        let presets: i64 = conn.query_row("SELECT count(*) FROM presets", [], |row| row.get(0))?;
        assert_eq!((gear, presets), (1, 0));
        Ok(())
    }

    #[test]
    fn a_version_7_database_gains_setups_and_keeps_its_presets() -> Result<(), UserDataError> {
        let mut conn = Connection::open_in_memory()?;
        for step in &MIGRATIONS[..7] {
            conn.execute_batch(step)?;
        }
        conn.execute_batch("PRAGMA user_version = 7")?;
        conn.execute(
            "INSERT INTO presets (name, name_key, spec, added_at) VALUES ('Crunch', 'crunch', '{}', 1)",
            [],
        )?;
        migrate(&mut conn)?;
        let presets: i64 = conn.query_row("SELECT count(*) FROM presets", [], |row| row.get(0))?;
        let setups: i64 =
            conn.query_row("SELECT count(*) FROM track_setups", [], |row| row.get(0))?;
        assert_eq!((presets, setups), (1, 0));
        Ok(())
    }

    #[test]
    fn a_version_8_database_gains_track_orders_and_keeps_its_setups() -> Result<(), UserDataError> {
        let mut conn = Connection::open_in_memory()?;
        for step in &MIGRATIONS[..8] {
            conn.execute_batch(step)?;
        }
        conn.execute_batch("PRAGMA user_version = 8")?;
        conn.execute(
            "INSERT INTO setup_files (path, title) VALUES ('/a.gp5', 'A')",
            [],
        )?;
        migrate(&mut conn)?;
        let files: i64 =
            conn.query_row("SELECT count(*) FROM setup_files", [], |row| row.get(0))?;
        let orders: i64 =
            conn.query_row("SELECT count(*) FROM track_orders", [], |row| row.get(0))?;
        assert_eq!((files, orders), (1, 0));
        Ok(())
    }

    #[test]
    fn a_version_9_database_gains_tags_and_keeps_its_favorites() -> Result<(), UserDataError> {
        let mut conn = Connection::open_in_memory()?;
        for step in &MIGRATIONS[..9] {
            conn.execute_batch(step)?;
        }
        conn.execute_batch("PRAGMA user_version = 9")?;
        conn.execute(
            "INSERT INTO favorites (path, title, added_at) VALUES ('/a.gp5', 'A', 1)",
            [],
        )?;
        migrate(&mut conn)?;
        let starred: i64 =
            conn.query_row("SELECT count(*) FROM favorites", [], |row| row.get(0))?;
        let tags: i64 = conn.query_row("SELECT count(*) FROM tags", [], |row| row.get(0))?;
        assert_eq!((starred, tags), (1, 0));
        Ok(())
    }

    #[test]
    fn a_version_10_database_gains_bands_and_keeps_its_setups() -> Result<(), UserDataError> {
        let mut conn = Connection::open_in_memory()?;
        for step in &MIGRATIONS[..10] {
            conn.execute_batch(step)?;
        }
        conn.execute_batch(
            "PRAGMA user_version = 10;
             INSERT INTO track_setups (path, track, name, name_key, parts, added_at)
                 VALUES ('/a.gp5', 0, 'Live', 'live', '[]', 1);",
        )?;
        migrate(&mut conn)?;
        let setups: i64 =
            conn.query_row("SELECT count(*) FROM track_setups", [], |row| row.get(0))?;
        assert_eq!(setups, 1);
        // The new trigger is on a table that was there before.
        conn.execute_batch(
            "INSERT INTO song_players (song_id, track, person_id, setup_id) VALUES (1, 0, 1, 1);
             DELETE FROM track_setups;",
        )?;
        let picked: Option<i64> =
            conn.query_row("SELECT setup_id FROM song_players", [], |row| row.get(0))?;
        assert_eq!(picked, None);
        Ok(())
    }

    #[test]
    fn a_version_11_database_gains_song_statuses_and_keeps_its_songs() -> Result<(), UserDataError>
    {
        let mut conn = Connection::open_in_memory()?;
        for step in &MIGRATIONS[..11] {
            conn.execute_batch(step)?;
        }
        conn.execute_batch(
            "PRAGMA user_version = 11;
             INSERT INTO band_songs (band_id, path, added_at) VALUES (1, '/a.gp5', 1);",
        )?;
        migrate(&mut conn)?;
        let song: (String, String) =
            conn.query_row("SELECT path, status FROM band_songs", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        assert_eq!(song, ("/a.gp5".to_owned(), "proposal".to_owned()));
        Ok(())
    }

    #[test]
    fn a_version_12_database_gains_gigs_and_keeps_its_statuses() -> Result<(), UserDataError> {
        let mut conn = Connection::open_in_memory()?;
        for step in &MIGRATIONS[..12] {
            conn.execute_batch(step)?;
        }
        conn.execute_batch(
            "PRAGMA user_version = 12;
             INSERT INTO band_songs (band_id, path, added_at, status) VALUES (1, '/a.gp5', 1, 'approved');",
        )?;
        migrate(&mut conn)?;
        let song: (String, Option<i64>) =
            conn.query_row("SELECT status, length_s FROM band_songs", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        assert_eq!(song, ("approved".to_owned(), None));
        let gigs: i64 = conn.query_row("SELECT count(*) FROM gigs", [], |row| row.get(0))?;
        assert_eq!(gigs, 0);
        Ok(())
    }

    #[test]
    fn a_newer_database_is_refused_untouched() -> Result<(), UserDataError> {
        let mut conn = Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE future (x); PRAGMA user_version = 99;")?;
        let err = migrate(&mut conn);
        assert!(matches!(err, Err(UserDataError::TooNew { found: 99, .. })));
        let kept: i64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'future'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(kept, 1);
        Ok(())
    }

    #[test]
    fn open_creates_the_folder() -> Result<(), UserDataError> {
        let dir = tempfile::tempdir()?;
        let library = UserLibrary::open(&dir.path().join("data/guitar-io/library.db"))?;
        assert!(library.db_path().is_file());
        // Re-opening an existing database works.
        UserLibrary::open(library.db_path())?;
        Ok(())
    }

    #[test]
    fn the_default_path_is_in_the_guitar_io_data_folder() {
        if let Some(path) = default_db_path() {
            assert!(path.ends_with("guitar-io/library.db"), "{}", path.display());
        }
    }
}
