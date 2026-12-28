//! What's known of the files the user's data hangs on (tags, setups, band
//! songs): title, artist and fingerprint, to find them again when they
//! move. One table per kind of data, all with the same columns.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use super::UserDataError;
use super::favorites::{FavoriteInfo, fingerprint_columns, fingerprint_from_columns};
use crate::store::fingerprint::Fingerprint;
use crate::store::index::root_range;

#[derive(Debug, Clone, PartialEq)]
pub struct KnownFile {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    /// `None` when the file couldn't be read when recorded.
    pub fingerprint: Option<Fingerprint>,
}

/// One of the tables of known files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileTable(&'static str);

/// The files with tags.
pub const TAGGED: FileTable = FileTable("tagged_files");
/// The files with track setups.
pub const SETUPS: FileTable = FileTable("setup_files");
/// The scores with a recording.
pub const AUDIO_SCORES: FileTable = FileTable("audio_score_files");
/// The files of a band's songs.
pub const BANDS: FileTable = FileTable("band_files");

const COLUMNS: &str = "path, title, artist, content_hash, note_hist, measure_count, title_norm,
     artist_norm";

fn read_file(row: &rusqlite::Row<'_>) -> rusqlite::Result<KnownFile> {
    let path: String = row.get(0)?;
    let note_hist: Option<Vec<u8>> = row.get(4)?;
    Ok(KnownFile {
        fingerprint: fingerprint_from_columns(
            &path,
            row.get(3)?,
            note_hist.as_deref(),
            row.get(5)?,
            row.get(6)?,
            row.get(7)?,
        ),
        title: row.get(1)?,
        artist: row.get(2)?,
        path,
    })
}

impl FileTable {
    /// Record (or refresh) what's known of the file at `path`.
    pub fn upsert(
        self,
        conn: &Connection,
        path: &str,
        info: &FavoriteInfo,
    ) -> Result<(), UserDataError> {
        let (hash, note_hist, measure_count, title_norm, artist_norm) =
            fingerprint_columns(info.fingerprint.as_ref());
        conn.execute(
            &format!(
                "INSERT INTO {} ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(path) DO UPDATE SET
                    title = excluded.title, artist = excluded.artist,
                    content_hash = excluded.content_hash, note_hist = excluded.note_hist,
                    measure_count = excluded.measure_count, title_norm = excluded.title_norm,
                    artist_norm = excluded.artist_norm",
                self.0
            ),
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

    pub fn get(self, conn: &Connection, path: &str) -> Result<Option<KnownFile>, UserDataError> {
        Ok(conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM {} WHERE path = ?1", self.0),
                [path],
                read_file,
            )
            .optional()?)
    }

    /// Every file, by path.
    pub fn all(self, conn: &Connection) -> Result<Vec<KnownFile>, UserDataError> {
        let mut statement =
            conn.prepare(&format!("SELECT {COLUMNS} FROM {} ORDER BY path", self.0))?;
        let rows = statement.query_map([], read_file)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The files under `root`, by path.
    pub fn under(self, conn: &Connection, root: &Path) -> Result<Vec<KnownFile>, UserDataError> {
        let (lower, upper) = root_range(root);
        let mut statement = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM {} WHERE path >= ?1 AND path < ?2 ORDER BY path",
            self.0
        ))?;
        let rows = statement.query_map([lower, upper], read_file)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn remove(self, conn: &Connection, path: &str) -> Result<(), UserDataError> {
        conn.execute(&format!("DELETE FROM {} WHERE path = ?1", self.0), [path])?;
        Ok(())
    }

    /// The row of `from` takes `info`, and goes to `to` when that's
    /// elsewhere (instead of one there). Nothing without a row at `from`.
    pub fn follow(
        self,
        conn: &Connection,
        from: &str,
        to: &str,
        info: &FavoriteInfo,
    ) -> Result<(), UserDataError> {
        if self.get(conn, from)?.is_none() {
            return Ok(());
        }
        if from != to {
            self.remove(conn, from)?;
        }
        self.upsert(conn, to, info)
    }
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

    #[test]
    fn each_table_keeps_its_own_files() -> Result<(), UserDataError> {
        let conn = memory_db();
        for table in [TAGGED, SETUPS, BANDS] {
            table.upsert(&conn, "/m/a.gp5", &info(table.0))?;
            table.upsert(&conn, "/other/b.gp5", &info("B"))?;
        }
        for table in [TAGGED, SETUPS, BANDS] {
            assert_eq!(table.all(&conn)?.len(), 2);
            let under = table.under(&conn, Path::new("/m"))?;
            assert_eq!(under.len(), 1);
            assert_eq!(under[0].title, table.0);
        }
        TAGGED.remove(&conn, "/m/a.gp5")?;
        assert!(TAGGED.get(&conn, "/m/a.gp5")?.is_none());
        assert!(BANDS.get(&conn, "/m/a.gp5")?.is_some());
        Ok(())
    }

    #[test]
    fn a_row_follows_its_file() -> Result<(), UserDataError> {
        let conn = memory_db();
        BANDS.follow(&conn, "/m/a.gp5", "/m/b.gp5", &info("None"))?;
        assert!(BANDS.all(&conn)?.is_empty(), "nothing to follow");
        BANDS.upsert(&conn, "/m/a.gp5", &info("A"))?;
        BANDS.follow(&conn, "/m/a.gp5", "/m/a.gp5", &info("New"))?;
        assert_eq!(BANDS.all(&conn)?[0].title, "New");
        BANDS.upsert(&conn, "/m/b.gp5", &info("Old"))?;
        BANDS.follow(&conn, "/m/a.gp5", "/m/b.gp5", &info("New"))?;
        let files = BANDS.all(&conn)?;
        assert_eq!(files.len(), 1);
        assert_eq!(
            (files[0].path.as_str(), files[0].title.as_str()),
            ("/m/b.gp5", "New")
        );
        Ok(())
    }
}
