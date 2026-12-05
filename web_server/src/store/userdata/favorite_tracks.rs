//! Favorite tracks of favorite scores (★ in a score tab's track list): the
//! first one is what a fresh open of the file shows. Kept by track index,
//! with the track's name to find it again if the tracks were reordered.

use std::collections::HashMap;

use rusqlite::{Connection, params};
use serde::Serialize;

use super::UserDataError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FavoriteTrack {
    /// 0-based track index.
    pub index: u8,
    /// The track's name when it was starred.
    pub name: String,
}

/// The favorite tracks of `path`, in track order.
pub fn of(conn: &Connection, path: &str) -> Result<Vec<FavoriteTrack>, UserDataError> {
    let mut statement = conn
        .prepare_cached("SELECT track, name FROM favorite_tracks WHERE path = ?1 ORDER BY track")?;
    let rows = statement.query_map([path], |row| {
        Ok(FavoriteTrack {
            index: row.get(0)?,
            name: row.get(1)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Every favorite track, by path, each file's in track order.
pub fn all(conn: &Connection) -> Result<HashMap<String, Vec<FavoriteTrack>>, UserDataError> {
    let mut statement =
        conn.prepare("SELECT path, track, name FROM favorite_tracks ORDER BY path, track")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            FavoriteTrack {
                index: row.get(1)?,
                name: row.get(2)?,
            },
        ))
    })?;
    let mut by_path: HashMap<String, Vec<FavoriteTrack>> = HashMap::new();
    for row in rows {
        let (path, track) = row?;
        by_path.entry(path).or_default().push(track);
    }
    Ok(by_path)
}

/// Star track `index` (named `name`) of `path` at `now`; starred again, it
/// takes the new name.
pub fn add(
    conn: &Connection,
    path: &str,
    index: u8,
    name: &str,
    now: i64,
) -> Result<(), UserDataError> {
    conn.execute(
        "INSERT INTO favorite_tracks (path, track, name, added_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(path, track) DO UPDATE SET name = excluded.name",
        params![path, index, name.trim(), now],
    )?;
    Ok(())
}

/// Unstar track `index` of `path`; `false` if it wasn't starred.
pub fn remove(conn: &Connection, path: &str, index: u8) -> Result<bool, UserDataError> {
    Ok(conn.execute(
        "DELETE FROM favorite_tracks WHERE path = ?1 AND track = ?2",
        params![path, index],
    )? > 0)
}

/// Forget every favorite track of `path` (the file is unstarred).
pub fn clear(conn: &Connection, path: &str) -> Result<usize, UserDataError> {
    Ok(conn.execute("DELETE FROM favorite_tracks WHERE path = ?1", [path])?)
}

/// The favorite tracks of `from` move to `to` (the favorite followed its
/// file), merged with those `to` has.
pub fn relocate(conn: &Connection, from: &str, to: &str) -> Result<(), UserDataError> {
    conn.execute(
        "UPDATE OR IGNORE favorite_tracks SET path = ?2 WHERE path = ?1",
        params![from, to],
    )?;
    if from != to {
        conn.execute("DELETE FROM favorite_tracks WHERE path = ?1", [from])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::tests::memory_db;

    fn indexes(conn: &Connection, path: &str) -> Result<Vec<u8>, UserDataError> {
        Ok(of(conn, path)?
            .into_iter()
            .map(|track| track.index)
            .collect())
    }

    #[test]
    fn star_in_track_order_rename_and_unstar() -> Result<(), UserDataError> {
        let conn = memory_db();
        add(&conn, "/m/a.gp5", 3, "Solo", 1)?;
        add(&conn, "/m/a.gp5", 1, " Rhythm ", 2)?;
        add(&conn, "/m/b.gp5", 0, "Bass", 3)?;
        assert_eq!(indexes(&conn, "/m/a.gp5")?, [1, 3]);
        assert_eq!(of(&conn, "/m/a.gp5")?[0].name, "Rhythm");
        add(&conn, "/m/a.gp5", 1, "Rhythm 2", 4)?;
        assert_eq!(of(&conn, "/m/a.gp5")?[0].name, "Rhythm 2");
        let every = all(&conn)?;
        assert_eq!(every.len(), 2);
        assert_eq!(every["/m/a.gp5"].len(), 2);
        assert!(remove(&conn, "/m/a.gp5", 3)?);
        assert!(!remove(&conn, "/m/a.gp5", 3)?);
        assert_eq!(clear(&conn, "/m/a.gp5")?, 1);
        assert!(of(&conn, "/m/a.gp5")?.is_empty());
        assert_eq!(indexes(&conn, "/m/b.gp5")?, [0]);
        Ok(())
    }

    #[test]
    fn tracks_follow_a_moved_file() -> Result<(), UserDataError> {
        let conn = memory_db();
        add(&conn, "/m/old.gp5", 0, "Lead", 1)?;
        add(&conn, "/m/old.gp5", 2, "Bass", 1)?;
        add(&conn, "/m/new.gp5", 2, "Bass (new)", 5)?;
        relocate(&conn, "/m/old.gp5", "/m/new.gp5")?;
        assert!(of(&conn, "/m/old.gp5")?.is_empty());
        let moved = of(&conn, "/m/new.gp5")?;
        assert_eq!(moved.len(), 2);
        // The one `to` had stays.
        assert_eq!(moved[1].name, "Bass (new)");
        Ok(())
    }
}
