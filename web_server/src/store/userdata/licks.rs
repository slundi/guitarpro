//! Licks and riffs: bars of one track of a score, saved by path with the
//! score's fingerprint (like a favorite) so a moved file can be found again.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::UserDataError;
use super::favorites::{FavoriteInfo, fingerprint_columns, fingerprint_from_columns};
use crate::store::fingerprint::Fingerprint;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LickKind {
    Lick,
    Riff,
}

impl LickKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lick => "lick",
            Self::Riff => "riff",
        }
    }

    /// The kind stored as `text`; anything else is a lick (the table's
    /// CHECK keeps that from happening).
    fn from_stored(text: &str) -> Self {
        if text == "riff" {
            Self::Riff
        } else {
            Self::Lick
        }
    }
}

/// Where a lick is: a track's bars in a score file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LickPlace {
    pub path: String,
    pub track: u8,
    pub track_name: String,
    /// 0-based measure indexes, `first_bar <= last_bar`.
    pub first_bar: u16,
    pub last_bar: u16,
}

/// A lick or riff as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Lick {
    pub id: i64,
    pub place: LickPlace,
    pub kind: LickKind,
    /// `""` when the user gave none.
    pub name: String,
    pub title: String,
    pub artist: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub added_at: i64,
    pub fingerprint: Option<Fingerprint>,
}

/// Save a lick; its id.
pub fn add(
    conn: &Connection,
    place: &LickPlace,
    kind: LickKind,
    name: &str,
    info: &FavoriteInfo,
    now: i64,
) -> Result<i64, UserDataError> {
    let (hash, note_hist, measure_count, title_norm, artist_norm) =
        fingerprint_columns(info.fingerprint.as_ref());
    conn.execute(
        "INSERT INTO licks (path, track, track_name, first_bar, last_bar, kind, name, title,
                            artist, added_at, content_hash, note_hist, measure_count,
                            title_norm, artist_norm)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            place.path,
            place.track,
            place.track_name,
            place.first_bar,
            place.last_bar,
            kind.as_str(),
            name,
            info.title,
            info.artist,
            now,
            hash,
            note_hist,
            measure_count,
            title_norm,
            artist_norm,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Forget a lick; `false` if there was none with this id.
pub fn remove(conn: &Connection, id: i64) -> Result<bool, UserDataError> {
    Ok(conn.execute("DELETE FROM licks WHERE id = ?1", [id])? > 0)
}

/// Make every lick of the file `from` point at the file `to` (found
/// again after a move), with what's known of it now; how many moved.
pub fn relocate(
    conn: &Connection,
    from: &str,
    to: &str,
    info: &FavoriteInfo,
) -> Result<usize, UserDataError> {
    let (hash, note_hist, measure_count, title_norm, artist_norm) =
        fingerprint_columns(info.fingerprint.as_ref());
    Ok(conn.execute(
        "UPDATE licks SET path = ?2, title = ?3, artist = ?4, content_hash = ?5,
                          note_hist = ?6, measure_count = ?7, title_norm = ?8, artist_norm = ?9
         WHERE path = ?1",
        params![
            from,
            to,
            info.title,
            info.artist,
            hash,
            note_hist,
            measure_count,
            title_norm,
            artist_norm,
        ],
    )?)
}

const COLUMNS: &str = "id, path, track, track_name, first_bar, last_bar, kind, name, title, artist,
    added_at, content_hash, note_hist, measure_count, title_norm, artist_norm";

fn read_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Lick> {
    let path: String = row.get(1)?;
    let kind: String = row.get(6)?;
    let blob: Option<Vec<u8>> = row.get(12)?;
    let fingerprint = fingerprint_from_columns(
        &path,
        row.get(11)?,
        blob.as_deref(),
        row.get(13)?,
        row.get(14)?,
        row.get(15)?,
    );
    Ok(Lick {
        id: row.get(0)?,
        place: LickPlace {
            path,
            track: row.get(2)?,
            track_name: row.get(3)?,
            first_bar: row.get(4)?,
            last_bar: row.get(5)?,
        },
        kind: LickKind::from_stored(&kind),
        name: row.get(7)?,
        title: row.get(8)?,
        artist: row.get(9)?,
        added_at: row.get(10)?,
        fingerprint,
    })
}

/// Every lick, the latest saved first.
pub fn list(conn: &Connection) -> Result<Vec<Lick>, UserDataError> {
    let mut statement = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM licks ORDER BY added_at DESC, id DESC"
    ))?;
    let rows = statement.query_map([], read_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<Lick>, UserDataError> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM licks WHERE id = ?1"),
            [id],
            read_row,
        )
        .optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::tests::memory_db;
    use std::path::PathBuf;

    fn place(path: &str, bars: (u16, u16)) -> LickPlace {
        LickPlace {
            path: path.to_owned(),
            track: 2,
            track_name: "Lead".to_owned(),
            first_bar: bars.0,
            last_bar: bars.1,
        }
    }

    fn info(title: &str, hash: Option<u64>) -> FavoriteInfo {
        FavoriteInfo {
            title: title.to_owned(),
            artist: Some("Band".to_owned()),
            fingerprint: hash.map(|content_hash| Fingerprint {
                path: PathBuf::new(),
                content_hash,
                note_hist: [3; 128],
                measure_count: 40,
                title_norm: title.to_lowercase(),
                artist_norm: "band".to_owned(),
            }),
        }
    }

    #[test]
    fn add_list_get_remove() -> Result<(), UserDataError> {
        let conn = memory_db();
        let first = add(
            &conn,
            &place("/m/a.gp5", (4, 7)),
            LickKind::Lick,
            "Intro lick",
            &info("A", Some(u64::MAX)),
            10,
        )?;
        let second = add(
            &conn,
            &place("/m/a.gp5", (12, 12)),
            LickKind::Riff,
            "",
            &info("A", None),
            20,
        )?;
        let listed = list(&conn)?;
        let ids: Vec<i64> = listed.iter().map(|lick| lick.id).collect();
        assert_eq!(ids, [second, first], "newest first");
        let lick = get(&conn, first)?.expect("stored");
        assert_eq!(lick.place, place("/m/a.gp5", (4, 7)));
        assert_eq!(
            (lick.kind, lick.name.as_str()),
            (LickKind::Lick, "Intro lick")
        );
        assert_eq!((lick.title.as_str(), lick.added_at), ("A", 10));
        let fingerprint = lick.fingerprint.expect("a fingerprint");
        assert_eq!(fingerprint.content_hash, u64::MAX);
        assert_eq!(fingerprint.path, PathBuf::from("/m/a.gp5"));
        assert_eq!(listed[0].kind, LickKind::Riff);
        assert!(listed[0].fingerprint.is_none());

        assert!(remove(&conn, first)?);
        assert!(!remove(&conn, first)?);
        assert_eq!(get(&conn, first)?, None);
        assert_eq!(list(&conn)?.len(), 1);
        Ok(())
    }

    #[test]
    fn relocating_moves_every_lick_of_the_file() -> Result<(), UserDataError> {
        let conn = memory_db();
        for bars in [(0, 1), (8, 9)] {
            add(
                &conn,
                &place("/m/old.gp5", bars),
                LickKind::Riff,
                "",
                &info("Old", Some(1)),
                5,
            )?;
        }
        add(
            &conn,
            &place("/m/other.gp5", (0, 0)),
            LickKind::Lick,
            "",
            &info("Other", None),
            6,
        )?;
        assert_eq!(
            relocate(&conn, "/m/old.gp5", "/m/new.gp5", &info("New", Some(2)))?,
            2
        );
        let listed = list(&conn)?;
        let moved: Vec<&Lick> = listed
            .iter()
            .filter(|lick| lick.place.path == "/m/new.gp5")
            .collect();
        assert_eq!(moved.len(), 2);
        assert!(
            moved
                .iter()
                .all(|lick| lick.title == "New" && lick.added_at == 5)
        );
        assert_eq!(
            moved[0]
                .fingerprint
                .as_ref()
                .map(|found| found.content_hash),
            Some(2)
        );
        assert_eq!(
            relocate(&conn, "/m/missing.gp5", "/m/x.gp5", &info("X", None))?,
            0
        );
        Ok(())
    }

    #[test]
    fn kinds_serialize_in_lowercase() -> serde_json::Result<()> {
        assert_eq!(serde_json::to_string(&LickKind::Riff)?, "\"riff\"");
        assert_eq!(
            serde_json::from_str::<LickKind>("\"lick\"")?,
            LickKind::Lick
        );
        assert!(serde_json::from_str::<LickKind>("\"solo\"").is_err());
        assert_eq!(LickKind::from_stored("riff"), LickKind::Riff);
        assert_eq!(LickKind::from_stored("??"), LickKind::Lick);
        Ok(())
    }

    #[test]
    fn the_table_refuses_an_unknown_kind() {
        let conn = memory_db();
        let refused = conn.execute(
            "INSERT INTO licks (path, track, first_bar, last_bar, kind, added_at)
             VALUES ('/a.gp5', 0, 0, 0, 'solo', 1)",
            [],
        );
        assert!(refused.is_err());
    }
}
