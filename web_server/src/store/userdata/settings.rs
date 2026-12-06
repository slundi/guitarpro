//! The user's settings that live with their data rather than in one
//! browser (the desktop app's origin changes at every launch): a key per
//! setting, an absent key meaning its default.

use std::collections::BTreeMap;

use rusqlite::{Connection, params};

use super::UserDataError;

/// Every stored setting, by key.
pub fn all(conn: &Connection) -> Result<BTreeMap<String, String>, UserDataError> {
    let mut statement = conn.prepare("SELECT key, value FROM settings")?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Store `value` under `key`, or forget the key (back to its default) for
/// `None`.
pub fn set(conn: &Connection, key: &str, value: Option<&str>) -> Result<(), UserDataError> {
    match value {
        Some(value) => conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?,
        None => conn.execute("DELETE FROM settings WHERE key = ?1", [key])?,
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::tests::memory_db;

    #[test]
    fn set_replace_and_forget() -> Result<(), UserDataError> {
        let conn = memory_db();
        assert!(all(&conn)?.is_empty());
        set(&conn, "language", Some("fr"))?;
        set(&conn, "language", Some("en"))?;
        set(&conn, "other", Some("1"))?;
        let stored = all(&conn)?;
        assert_eq!(stored.get("language").map(String::as_str), Some("en"));
        assert_eq!(stored.len(), 2);
        set(&conn, "language", None)?;
        set(&conn, "never-set", None)?;
        assert_eq!(all(&conn)?.keys().collect::<Vec<_>>(), ["other"]);
        Ok(())
    }
}
