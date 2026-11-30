//! Recently opened files (opened from disk: the Files dialog, search, the
//! CLI argument), newest first, the last [`KEEP`] kept.

use std::path::Path;

use rusqlite::{Connection, params};

use super::{UserDataError, UserLibrary, unix_millis};

/// How many recent files are kept.
pub const KEEP: usize = 50;

/// Note that the file at `path` was just opened from disk; a failure is
/// only logged (the file opened fine, the list is a convenience).
pub fn record_recent(userdata: &UserLibrary, path: &Path, title: &str, artist: &str) {
    let Some(text) = path.to_str() else {
        return;
    };
    let artist = Some(artist.trim()).filter(|artist| !artist.is_empty());
    let outcome = userdata
        .connect()
        .and_then(|conn| record(&conn, text, title.trim(), artist, unix_millis()));
    if let Err(err) = outcome {
        tracing::warn!(path = %path.display(), "recording a recent file failed: {err}");
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub opened_at: i64,
}

/// Note that `path` was opened at `now` (moving it to the top), then forget
/// all but the [`KEEP`] newest.
pub fn record(
    conn: &Connection,
    path: &str,
    title: &str,
    artist: Option<&str>,
    now: i64,
) -> Result<(), UserDataError> {
    conn.execute(
        "INSERT INTO recents (path, title, artist, opened_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(path) DO UPDATE SET
            title = excluded.title, artist = excluded.artist, opened_at = excluded.opened_at",
        params![path, title, artist, now],
    )?;
    conn.execute(
        "DELETE FROM recents WHERE path NOT IN
            (SELECT path FROM recents ORDER BY opened_at DESC, path LIMIT ?1)",
        [i64::try_from(KEEP).unwrap_or(i64::MAX)],
    )?;
    Ok(())
}

/// The recent files, newest first.
pub fn list(conn: &Connection) -> Result<Vec<Recent>, UserDataError> {
    let mut statement = conn.prepare(
        "SELECT path, title, artist, opened_at FROM recents ORDER BY opened_at DESC, path",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(Recent {
            path: row.get(0)?,
            title: row.get(1)?,
            artist: row.get(2)?,
            opened_at: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Forget one file; `false` if it wasn't there.
pub fn remove(conn: &Connection, path: &str) -> Result<bool, UserDataError> {
    Ok(conn.execute("DELETE FROM recents WHERE path = ?1", [path])? > 0)
}

/// Forget every file whose path `matches` (e.g. the ones under the current
/// root, for "Clear"); returns how many were removed.
pub fn clear_where(
    conn: &Connection,
    mut matches: impl FnMut(&str) -> bool,
) -> Result<usize, UserDataError> {
    let doomed: Vec<String> = list(conn)?
        .into_iter()
        .map(|recent| recent.path)
        .filter(|path| matches(path))
        .collect();
    for path in &doomed {
        remove(conn, path)?;
    }
    Ok(doomed.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::userdata::tests::memory_db;

    fn order(conn: &Connection) -> Result<Vec<String>, UserDataError> {
        Ok(list(conn)?.into_iter().map(|recent| recent.path).collect())
    }

    #[test]
    fn newest_first_and_reopening_moves_to_the_top() -> Result<(), UserDataError> {
        let conn = memory_db();
        record(&conn, "/m/a.gp5", "A", Some("X"), 1)?;
        record(&conn, "/m/b.gp5", "B", None, 2)?;
        assert_eq!(order(&conn)?, ["/m/b.gp5", "/m/a.gp5"]);
        record(&conn, "/m/a.gp5", "A2", Some("X"), 3)?;
        assert_eq!(order(&conn)?, ["/m/a.gp5", "/m/b.gp5"]);
        let top = &list(&conn)?[0];
        assert_eq!((top.title.as_str(), top.opened_at), ("A2", 3));
        Ok(())
    }

    #[test]
    fn only_the_newest_are_kept() -> Result<(), UserDataError> {
        let conn = memory_db();
        for number in 0..(KEEP + 5) {
            let stamp = i64::try_from(number).unwrap_or(0);
            record(&conn, &format!("/m/{number:03}.gp5"), "T", None, stamp)?;
        }
        let kept = order(&conn)?;
        assert_eq!(kept.len(), KEEP);
        assert_eq!(kept.first().map(String::as_str), Some("/m/054.gp5"));
        assert_eq!(kept.last().map(String::as_str), Some("/m/005.gp5"));
        Ok(())
    }

    #[test]
    fn remove_and_clear() -> Result<(), UserDataError> {
        let conn = memory_db();
        record(&conn, "/music/a.gp5", "A", None, 1)?;
        record(&conn, "/music/b.gp5", "B", None, 2)?;
        record(&conn, "/other/c.gp5", "C", None, 3)?;
        assert!(remove(&conn, "/music/a.gp5")?);
        assert!(!remove(&conn, "/music/a.gp5")?);
        assert_eq!(clear_where(&conn, |path| path.starts_with("/music/"))?, 1);
        assert_eq!(order(&conn)?, ["/other/c.gp5"]);
        Ok(())
    }
}
