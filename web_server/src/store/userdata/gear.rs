//! The gear the user owns (instruments, effects, amps…): rows as stored.
//! The kind and the JSON `spec` are checked by
//! [`crate::service::gear`]; this layer only keeps them.

use rusqlite::{Connection, OptionalExtension, params};

use super::UserDataError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GearRow {
    pub id: i64,
    pub kind: String,
    pub name: String,
    /// JSON.
    pub spec: String,
    /// Milliseconds since the Unix epoch.
    pub added_at: i64,
}

/// What a row is made of, `name_key` being the folded name (unique per
/// kind).
#[derive(Debug, Clone, Copy)]
pub struct GearFields<'a> {
    pub kind: &'a str,
    pub name: &'a str,
    pub name_key: &'a str,
    pub spec: &'a str,
}

fn row_to_gear(row: &rusqlite::Row<'_>) -> rusqlite::Result<GearRow> {
    Ok(GearRow {
        id: row.get(0)?,
        kind: row.get(1)?,
        name: row.get(2)?,
        spec: row.get(3)?,
        added_at: row.get(4)?,
    })
}

/// Every item, oldest first.
pub fn list(conn: &Connection) -> Result<Vec<GearRow>, UserDataError> {
    let mut statement =
        conn.prepare("SELECT id, kind, name, spec, added_at FROM gear ORDER BY added_at, id")?;
    let rows = statement.query_map([], row_to_gear)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<GearRow>, UserDataError> {
    Ok(conn
        .query_row(
            "SELECT id, kind, name, spec, added_at FROM gear WHERE id = ?1",
            [id],
            row_to_gear,
        )
        .optional()?)
}

/// Whether another item (than `except`) of `kind` has the folded name
/// `name_key`.
pub fn name_taken(
    conn: &Connection,
    kind: &str,
    name_key: &str,
    except: Option<i64>,
) -> Result<bool, UserDataError> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM gear WHERE kind = ?1 AND name_key = ?2 AND id IS NOT ?3",
            params![kind, name_key, except],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// Add an item; its id.
pub fn insert(conn: &Connection, fields: GearFields<'_>, now: i64) -> Result<i64, UserDataError> {
    conn.execute(
        "INSERT INTO gear (kind, name, name_key, spec, added_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![fields.kind, fields.name, fields.name_key, fields.spec, now],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Replace an item's fields (its id and date stay); `false` if it isn't
/// there.
pub fn update(conn: &Connection, id: i64, fields: GearFields<'_>) -> Result<bool, UserDataError> {
    let changed = conn.execute(
        "UPDATE gear SET kind = ?1, name = ?2, name_key = ?3, spec = ?4 WHERE id = ?5",
        params![fields.kind, fields.name, fields.name_key, fields.spec, id],
    )?;
    Ok(changed > 0)
}

/// Forget an item; `false` if it wasn't there.
pub fn remove(conn: &Connection, id: i64) -> Result<bool, UserDataError> {
    Ok(conn.execute("DELETE FROM gear WHERE id = ?1", [id])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::tests::memory_db;

    fn fields<'a>(kind: &'a str, name: &'a str) -> GearFields<'a> {
        GearFields {
            kind,
            name,
            name_key: name,
            spec: "{}",
        }
    }

    #[test]
    fn insert_get_update_remove() -> Result<(), UserDataError> {
        let conn = memory_db();
        let first = insert(&conn, fields("electric_guitar", "prs"), 1)?;
        let second = insert(&conn, fields("effect", "ds-1"), 2)?;
        let listed: Vec<i64> = list(&conn)?.iter().map(|row| row.id).collect();
        assert_eq!(listed, [first, second]);

        assert!(update(&conn, first, fields("electric_guitar", "ltd"))?);
        let changed = get(&conn, first)?.expect("stored");
        assert_eq!((changed.name.as_str(), changed.added_at), ("ltd", 1));
        assert!(!update(&conn, 999, fields("effect", "x"))?);

        assert!(remove(&conn, first)?);
        assert!(!remove(&conn, first)?);
        assert_eq!(get(&conn, first)?, None);
        Ok(())
    }

    #[test]
    fn names_are_unique_per_kind() -> Result<(), UserDataError> {
        let conn = memory_db();
        let id = insert(&conn, fields("effect", "boost"), 1)?;
        assert!(name_taken(&conn, "effect", "boost", None)?);
        // Its own name isn't taken for itself.
        assert!(!name_taken(&conn, "effect", "boost", Some(id))?);
        // Another kind may use it.
        assert!(!name_taken(&conn, "amp", "boost", None)?);
        assert!(insert(&conn, fields("amp", "boost"), 2).is_ok());
        assert!(insert(&conn, fields("effect", "boost"), 3).is_err());
        Ok(())
    }
}
