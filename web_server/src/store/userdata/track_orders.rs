//! The order a score's tracks are shown in (Part 13.2), by file path: a
//! view setting, the file itself is untouched. The JSON is checked by
//! [`crate::service::track_order`].

use rusqlite::{Connection, OptionalExtension, params};

use super::UserDataError;

/// The stored order of the file at `path` (JSON), if any.
pub fn get(conn: &Connection, path: &str) -> Result<Option<String>, UserDataError> {
    Ok(conn
        .query_row(
            "SELECT tracks FROM track_orders WHERE path = ?1",
            [path],
            |row| row.get(0),
        )
        .optional()?)
}

/// Keep `tracks` (JSON) as the order of the file at `path`.
pub fn set(conn: &Connection, path: &str, tracks: &str, now: i64) -> Result<(), UserDataError> {
    conn.execute(
        "INSERT INTO track_orders (path, tracks, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(path) DO UPDATE SET tracks = excluded.tracks, updated_at = excluded.updated_at",
        params![path, tracks, now],
    )?;
    Ok(())
}

/// Forget the order of the file at `path` (back to the file's); whether
/// there was one.
pub fn remove(conn: &Connection, path: &str) -> Result<bool, UserDataError> {
    Ok(conn.execute("DELETE FROM track_orders WHERE path = ?1", [path])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::tests::memory_db;

    #[test]
    fn set_replace_get_remove() -> Result<(), UserDataError> {
        let conn = memory_db();
        assert_eq!(get(&conn, "/m/a.gp5")?, None);
        set(&conn, "/m/a.gp5", "[1]", 1)?;
        set(&conn, "/m/a.gp5", "[2]", 2)?;
        assert_eq!(get(&conn, "/m/a.gp5")?.as_deref(), Some("[2]"));
        assert!(remove(&conn, "/m/a.gp5")?);
        assert!(!remove(&conn, "/m/a.gp5")?);
        assert_eq!(get(&conn, "/m/a.gp5")?, None);
        Ok(())
    }
}
