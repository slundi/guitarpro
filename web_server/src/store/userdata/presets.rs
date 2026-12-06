//! Presets (an optional instrument and an effect chain from the gear):
//! rows as stored. The JSON `spec` is checked by [`crate::service::presets`].

use rusqlite::{Connection, OptionalExtension, params};

use super::UserDataError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetRow {
    pub id: i64,
    pub name: String,
    /// JSON.
    pub spec: String,
    /// Milliseconds since the Unix epoch.
    pub added_at: i64,
}

/// What a row is made of, `name_key` being the folded name (unique).
#[derive(Debug, Clone, Copy)]
pub struct PresetFields<'a> {
    pub name: &'a str,
    pub name_key: &'a str,
    pub spec: &'a str,
}

fn row_to_preset(row: &rusqlite::Row<'_>) -> rusqlite::Result<PresetRow> {
    Ok(PresetRow {
        id: row.get(0)?,
        name: row.get(1)?,
        spec: row.get(2)?,
        added_at: row.get(3)?,
    })
}

/// Every preset, oldest first.
pub fn list(conn: &Connection) -> Result<Vec<PresetRow>, UserDataError> {
    let mut statement =
        conn.prepare("SELECT id, name, spec, added_at FROM presets ORDER BY added_at, id")?;
    let rows = statement.query_map([], row_to_preset)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<PresetRow>, UserDataError> {
    Ok(conn
        .query_row(
            "SELECT id, name, spec, added_at FROM presets WHERE id = ?1",
            [id],
            row_to_preset,
        )
        .optional()?)
}

/// Whether another preset (than `except`) has the folded name `name_key`.
pub fn name_taken(
    conn: &Connection,
    name_key: &str,
    except: Option<i64>,
) -> Result<bool, UserDataError> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM presets WHERE name_key = ?1 AND id IS NOT ?2",
            params![name_key, except],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// Add a preset; its id.
pub fn insert(conn: &Connection, fields: PresetFields<'_>, now: i64) -> Result<i64, UserDataError> {
    conn.execute(
        "INSERT INTO presets (name, name_key, spec, added_at) VALUES (?1, ?2, ?3, ?4)",
        params![fields.name, fields.name_key, fields.spec, now],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Replace a preset's fields (its id and date stay); `false` if it isn't
/// there.
pub fn update(conn: &Connection, id: i64, fields: PresetFields<'_>) -> Result<bool, UserDataError> {
    let changed = conn.execute(
        "UPDATE presets SET name = ?1, name_key = ?2, spec = ?3 WHERE id = ?4",
        params![fields.name, fields.name_key, fields.spec, id],
    )?;
    Ok(changed > 0)
}

/// Forget a preset; `false` if it wasn't there.
pub fn remove(conn: &Connection, id: i64) -> Result<bool, UserDataError> {
    Ok(conn.execute("DELETE FROM presets WHERE id = ?1", [id])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::tests::memory_db;

    fn fields(name: &str) -> PresetFields<'_> {
        PresetFields {
            name,
            name_key: name,
            spec: "{}",
        }
    }

    #[test]
    fn insert_get_update_remove() -> Result<(), UserDataError> {
        let conn = memory_db();
        let crunch = insert(&conn, fields("crunch"), 1)?;
        let lead = insert(&conn, fields("lead"), 2)?;
        let listed: Vec<i64> = list(&conn)?.iter().map(|row| row.id).collect();
        assert_eq!(listed, [crunch, lead]);
        assert!(name_taken(&conn, "lead", None)?);
        assert!(!name_taken(&conn, "lead", Some(lead))?);
        assert!(insert(&conn, fields("lead"), 3).is_err());

        assert!(update(&conn, crunch, fields("clean"))?);
        let changed = get(&conn, crunch)?.expect("stored");
        assert_eq!((changed.name.as_str(), changed.added_at), ("clean", 1));
        assert!(!update(&conn, 999, fields("x"))?);

        assert!(remove(&conn, crunch)?);
        assert!(!remove(&conn, crunch)?);
        assert_eq!(get(&conn, crunch)?, None);
        Ok(())
    }
}
