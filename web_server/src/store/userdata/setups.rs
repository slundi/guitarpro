//! Track setups (how a track is played with the user's presets) and the
//! files they belong to, as stored. The parts are JSON, checked by
//! [`crate::service::setups`]. One setup per track is its default; a file
//! row lives as long as it has setups.

use rusqlite::{Connection, OptionalExtension, params};

use super::UserDataError;
use super::favorites::{FavoriteInfo, fingerprint_columns, fingerprint_from_columns};
use crate::store::fingerprint::Fingerprint;

/// A score with setups: what's known of it.
#[derive(Debug, Clone, PartialEq)]
pub struct SetupFile {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub fingerprint: Option<Fingerprint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupRow {
    pub id: i64,
    pub path: String,
    pub track: u8,
    pub track_name: String,
    pub name: String,
    pub is_default: bool,
    /// JSON.
    pub parts: String,
    /// Milliseconds since the Unix epoch.
    pub added_at: i64,
}

/// What a new setup is made of; `name_key` is the folded name.
#[derive(Debug, Clone, Copy)]
pub struct NewSetupRow<'a> {
    pub path: &'a str,
    pub track: u8,
    pub track_name: &'a str,
    pub name: &'a str,
    pub name_key: &'a str,
    pub parts: &'a str,
}

const FILE_COLUMNS: &str =
    "path, title, artist, content_hash, note_hist, measure_count, title_norm, artist_norm";
const SETUP_COLUMNS: &str = "id, path, track, track_name, name, is_default, parts, added_at";

fn read_file(row: &rusqlite::Row<'_>) -> rusqlite::Result<SetupFile> {
    let path: String = row.get(0)?;
    let blob: Option<Vec<u8>> = row.get(4)?;
    let fingerprint = fingerprint_from_columns(
        &path,
        row.get(3)?,
        blob.as_deref(),
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
    );
    Ok(SetupFile {
        path,
        title: row.get(1)?,
        artist: row.get(2)?,
        fingerprint,
    })
}

fn read_setup(row: &rusqlite::Row<'_>) -> rusqlite::Result<SetupRow> {
    Ok(SetupRow {
        id: row.get(0)?,
        path: row.get(1)?,
        track: row.get(2)?,
        track_name: row.get(3)?,
        name: row.get(4)?,
        is_default: row.get(5)?,
        parts: row.get(6)?,
        added_at: row.get(7)?,
    })
}

/// Record (or refresh) what's known of the file at `path`.
pub fn upsert_file(
    conn: &Connection,
    path: &str,
    info: &FavoriteInfo,
) -> Result<(), UserDataError> {
    let (hash, note_hist, measure_count, title_norm, artist_norm) =
        fingerprint_columns(info.fingerprint.as_ref());
    conn.execute(
        "INSERT INTO setup_files (path, title, artist, content_hash, note_hist, measure_count,
                                  title_norm, artist_norm)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(path) DO UPDATE SET
            title = excluded.title, artist = excluded.artist,
            content_hash = excluded.content_hash, note_hist = excluded.note_hist,
            measure_count = excluded.measure_count, title_norm = excluded.title_norm,
            artist_norm = excluded.artist_norm",
        params![
            path,
            info.title,
            info.artist,
            hash,
            note_hist,
            measure_count,
            title_norm,
            artist_norm
        ],
    )?;
    Ok(())
}

pub fn file(conn: &Connection, path: &str) -> Result<Option<SetupFile>, UserDataError> {
    Ok(conn
        .query_row(
            &format!("SELECT {FILE_COLUMNS} FROM setup_files WHERE path = ?1"),
            [path],
            read_file,
        )
        .optional()?)
}

/// Every file with setups, by path.
pub fn files(conn: &Connection) -> Result<Vec<SetupFile>, UserDataError> {
    let mut statement = conn.prepare(&format!(
        "SELECT {FILE_COLUMNS} FROM setup_files ORDER BY path"
    ))?;
    let rows = statement.query_map([], read_file)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The setups of the file at `path`, by track then age.
pub fn of_file(conn: &Connection, path: &str) -> Result<Vec<SetupRow>, UserDataError> {
    let mut statement = conn.prepare(&format!(
        "SELECT {SETUP_COLUMNS} FROM track_setups WHERE path = ?1 ORDER BY track, added_at, id"
    ))?;
    let rows = statement.query_map([path], read_setup)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Every setup, by path, track and age.
pub fn all(conn: &Connection) -> Result<Vec<SetupRow>, UserDataError> {
    let mut statement = conn.prepare(&format!(
        "SELECT {SETUP_COLUMNS} FROM track_setups ORDER BY path, track, added_at, id"
    ))?;
    let rows = statement.query_map([], read_setup)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<SetupRow>, UserDataError> {
    Ok(conn
        .query_row(
            &format!("SELECT {SETUP_COLUMNS} FROM track_setups WHERE id = ?1"),
            [id],
            read_setup,
        )
        .optional()?)
}

/// Whether another setup (than `except`) of that track has the folded name.
pub fn name_taken(
    conn: &Connection,
    path: &str,
    track: u8,
    name_key: &str,
    except: Option<i64>,
) -> Result<bool, UserDataError> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM track_setups
             WHERE path = ?1 AND track = ?2 AND name_key = ?3 AND id IS NOT ?4",
            params![path, track, name_key, except],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// Add a setup (the track's default when it's its first); its id.
pub fn insert(conn: &Connection, setup: NewSetupRow<'_>, now: i64) -> Result<i64, UserDataError> {
    let first: bool = conn.query_row(
        "SELECT count(*) = 0 FROM track_setups WHERE path = ?1 AND track = ?2",
        params![setup.path, setup.track],
        |row| row.get(0),
    )?;
    conn.execute(
        "INSERT INTO track_setups (path, track, track_name, name, name_key, is_default, parts,
                                   added_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            setup.path,
            setup.track,
            setup.track_name,
            setup.name,
            setup.name_key,
            first,
            setup.parts,
            now
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Rename a setup and replace its parts; `false` if it isn't there.
pub fn update(
    conn: &Connection,
    id: i64,
    name: &str,
    name_key: &str,
    parts: &str,
) -> Result<bool, UserDataError> {
    let changed = conn.execute(
        "UPDATE track_setups SET name = ?2, name_key = ?3, parts = ?4 WHERE id = ?1",
        params![id, name, name_key, parts],
    )?;
    Ok(changed > 0)
}

/// Make setup `id` its track's default; `false` if it isn't there.
pub fn set_default(conn: &mut Connection, id: i64) -> Result<bool, UserDataError> {
    let Some(setup) = get(conn, id)? else {
        return Ok(false);
    };
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE track_setups SET is_default = (id = ?3) WHERE path = ?1 AND track = ?2",
        params![setup.path, setup.track, id],
    )?;
    tx.commit()?;
    Ok(true)
}

/// Forget setup `id`: its track's oldest other setup becomes the default if
/// it was; the file row goes with its last setup. `false` if it wasn't there.
pub fn remove(conn: &mut Connection, id: i64) -> Result<bool, UserDataError> {
    let Some(setup) = get(conn, id)? else {
        return Ok(false);
    };
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM track_setups WHERE id = ?1", [id])?;
    if setup.is_default {
        tx.execute(
            "UPDATE track_setups SET is_default = 1 WHERE id =
                (SELECT id FROM track_setups WHERE path = ?1 AND track = ?2
                 ORDER BY added_at, id LIMIT 1)",
            params![setup.path, setup.track],
        )?;
    }
    tx.execute(
        "DELETE FROM setup_files WHERE path = ?1
            AND NOT EXISTS (SELECT 1 FROM track_setups WHERE path = ?1)",
        [&setup.path],
    )?;
    tx.commit()?;
    Ok(true)
}

/// Forget every setup of the file at `path` (gone for good); how many.
pub fn forget_file(conn: &mut Connection, path: &str) -> Result<usize, UserDataError> {
    let tx = conn.transaction()?;
    let removed = tx.execute("DELETE FROM track_setups WHERE path = ?1", [path])?;
    tx.execute("DELETE FROM setup_files WHERE path = ?1", [path])?;
    tx.commit()?;
    Ok(removed)
}

/// Make the setups of the file `from` follow it to `to` (which has none),
/// with what's known of it now; how many moved.
pub fn relocate(
    conn: &mut Connection,
    from: &str,
    to: &str,
    info: &FavoriteInfo,
) -> Result<usize, UserDataError> {
    let tx = conn.transaction()?;
    let moved = tx.execute(
        "UPDATE track_setups SET path = ?2 WHERE path = ?1",
        params![from, to],
    )?;
    tx.execute("DELETE FROM setup_files WHERE path = ?1", [from])?;
    upsert_file(&tx, to, info)?;
    tx.commit()?;
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::tests::memory_db;

    fn info(title: &str) -> FavoriteInfo {
        FavoriteInfo {
            title: title.to_owned(),
            artist: None,
            fingerprint: None,
        }
    }

    fn setup<'a>(path: &'a str, track: u8, name: &'a str) -> NewSetupRow<'a> {
        NewSetupRow {
            path,
            track,
            track_name: "Lead",
            name,
            name_key: name,
            parts: "[]",
        }
    }

    fn defaults(conn: &Connection, path: &str) -> Result<Vec<(String, bool)>, UserDataError> {
        Ok(of_file(conn, path)?
            .into_iter()
            .map(|row| (row.name, row.is_default))
            .collect())
    }

    #[test]
    fn the_first_setup_of_a_track_is_its_default() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        upsert_file(&conn, "/m/a.gp5", &info("A"))?;
        let studio = insert(&conn, setup("/m/a.gp5", 0, "studio"), 1)?;
        let live = insert(&conn, setup("/m/a.gp5", 0, "live"), 2)?;
        insert(&conn, setup("/m/a.gp5", 1, "bass"), 3)?;
        assert_eq!(
            defaults(&conn, "/m/a.gp5")?,
            [
                ("studio".to_owned(), true),
                ("live".to_owned(), false),
                ("bass".to_owned(), true)
            ]
        );
        assert!(set_default(&mut conn, live)?);
        assert!(!set_default(&mut conn, 999)?);
        assert_eq!(
            defaults(&conn, "/m/a.gp5")?[..2],
            [("studio".to_owned(), false), ("live".to_owned(), true)]
        );
        // Removing the default makes the oldest left the default.
        assert!(remove(&mut conn, live)?);
        assert_eq!(defaults(&conn, "/m/a.gp5")?[0], ("studio".to_owned(), true));
        assert!(get(&conn, studio)?.is_some());
        Ok(())
    }

    #[test]
    fn names_are_unique_per_track() -> Result<(), UserDataError> {
        let conn = memory_db();
        let id = insert(&conn, setup("/m/a.gp5", 0, "live"), 1)?;
        assert!(name_taken(&conn, "/m/a.gp5", 0, "live", None)?);
        assert!(!name_taken(&conn, "/m/a.gp5", 0, "live", Some(id))?);
        assert!(!name_taken(&conn, "/m/a.gp5", 1, "live", None)?);
        assert!(insert(&conn, setup("/m/a.gp5", 0, "live"), 2).is_err());
        assert!(update(&conn, id, "Live!", "live!", "[1]")?);
        let row = get(&conn, id)?.expect("setup");
        assert_eq!((row.name.as_str(), row.parts.as_str()), ("Live!", "[1]"));
        assert!(!update(&conn, 999, "x", "x", "[]")?);
        Ok(())
    }

    #[test]
    fn the_file_row_lives_with_its_setups_and_moves_with_them() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        upsert_file(&conn, "/m/a.gp5", &info("A"))?;
        let only = insert(&conn, setup("/m/a.gp5", 0, "live"), 1)?;
        insert(&conn, setup("/m/a.gp5", 1, "bass"), 2)?;
        assert_eq!(files(&conn)?.len(), 1);

        assert_eq!(relocate(&mut conn, "/m/a.gp5", "/n/a.gp5", &info("A2"))?, 2);
        assert_eq!(file(&conn, "/m/a.gp5")?, None);
        assert_eq!(
            file(&conn, "/n/a.gp5")?.map(|found| found.title),
            Some("A2".to_owned())
        );
        assert_eq!(of_file(&conn, "/n/a.gp5")?.len(), 2);

        remove(&mut conn, only)?;
        assert!(file(&conn, "/n/a.gp5")?.is_some());
        assert_eq!(forget_file(&mut conn, "/n/a.gp5")?, 1);
        assert!(files(&conn)?.is_empty() && all(&conn)?.is_empty());
        Ok(())
    }
}
