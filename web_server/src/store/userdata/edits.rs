//! A score's metadata was edited (and the file maybe renamed): the user's
//! data about it follows, in one transaction.

use rusqlite::{Connection, params};

use super::UserDataError;
use super::favorites::{FavoriteInfo, fingerprint_columns};

/// What [`follow_file`] changed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Followed {
    pub favorites: usize,
    pub recents: usize,
    pub licks: usize,
    pub setups: usize,
    pub track_orders: usize,
    pub tags: usize,
}

/// The rows of the file `from` take its new title, artist and fingerprint
/// (`info`), and move to `to` when it was renamed. A row already at `to`
/// (the user data of a file that was there before) is replaced: `to` is the
/// edited file now.
pub fn follow_file(
    conn: &mut Connection,
    from: &str,
    to: &str,
    info: &FavoriteInfo,
) -> Result<Followed, UserDataError> {
    let (hash, note_hist, measure_count, title_norm, artist_norm) =
        fingerprint_columns(info.fingerprint.as_ref());
    let tx = conn.transaction()?;
    let favorites = tx.execute(
        "UPDATE OR REPLACE favorites SET path = ?2, title = ?3, artist = ?4, content_hash = ?5,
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
            artist_norm
        ],
    )?;
    let recents = tx.execute(
        "UPDATE OR REPLACE recents SET path = ?2, title = ?3, artist = ?4 WHERE path = ?1",
        params![from, to, info.title, info.artist],
    )?;
    let licks = tx.execute(
        "UPDATE licks SET path = ?2, title = ?3, artist = ?4, content_hash = ?5, note_hist = ?6,
                measure_count = ?7, title_norm = ?8, artist_norm = ?9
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
            artist_norm
        ],
    )?;
    tx.execute(
        "UPDATE OR REPLACE setup_files SET path = ?2, title = ?3, artist = ?4, content_hash = ?5,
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
            artist_norm
        ],
    )?;
    tx.execute(
        "UPDATE OR REPLACE tagged_files SET path = ?2, title = ?3, artist = ?4, content_hash = ?5,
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
            artist_norm
        ],
    )?;
    let mut setups = 0;
    let mut track_orders = 0;
    let mut tags = 0;
    if from != to {
        tx.execute(
            "UPDATE OR REPLACE favorite_tracks SET path = ?2 WHERE path = ?1",
            params![from, to],
        )?;
        setups = tx.execute(
            "UPDATE OR REPLACE track_setups SET path = ?2 WHERE path = ?1",
            params![from, to],
        )?;
        track_orders = tx.execute(
            "UPDATE OR REPLACE track_orders SET path = ?2 WHERE path = ?1",
            params![from, to],
        )?;
        // Tags left at `to` by a file gone from there go, but only for
        // tags that come: the end of an index run (`service::tags`) may
        // have moved these ones already.
        tx.execute(
            "DELETE FROM file_tags WHERE path = ?2
                AND EXISTS (SELECT 1 FROM file_tags WHERE path = ?1)",
            params![from, to],
        )?;
        tags = tx.execute(
            "UPDATE file_tags SET path = ?2 WHERE path = ?1",
            params![from, to],
        )?;
    }
    tx.commit()?;
    Ok(Followed {
        favorites,
        recents,
        licks,
        setups,
        track_orders,
        tags,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::tests::memory_db;

    fn info(title: &str, artist: &str) -> FavoriteInfo {
        FavoriteInfo {
            title: title.to_owned(),
            artist: Some(artist.to_owned()),
            fingerprint: None,
        }
    }

    fn count(conn: &Connection, sql: &str) -> rusqlite::Result<i64> {
        conn.query_row(sql, [], |row| row.get(0))
    }

    fn seed(conn: &Connection) -> rusqlite::Result<()> {
        conn.execute_batch(
            "INSERT INTO favorites (path, title, artist, added_at) VALUES ('/m/a.gp5', 'Old', 'Metalica', 1);
             INSERT INTO favorite_tracks (path, track, name, added_at) VALUES ('/m/a.gp5', 0, 'Lead', 1);
             INSERT INTO recents (path, title, artist, opened_at) VALUES ('/m/a.gp5', 'Old', 'Metalica', 2);
             INSERT INTO licks (path, track, first_bar, last_bar, kind, title, artist, added_at)
                 VALUES ('/m/a.gp5', 0, 0, 3, 'riff', 'Old', 'Metalica', 3);
             INSERT INTO setup_files (path, title, artist) VALUES ('/m/a.gp5', 'Old', 'Metalica');
             INSERT INTO track_setups (path, track, name, name_key, parts, added_at)
                 VALUES ('/m/a.gp5', 0, 'Crunch', 'crunch', '[]', 4);
             INSERT INTO track_orders (path, tracks, updated_at) VALUES ('/m/a.gp5', '[]', 5);
             INSERT INTO tagged_files (path, title, artist) VALUES ('/m/a.gp5', 'Old', 'Metalica');
             INSERT INTO file_tags (path, tag_id, added_at) VALUES ('/m/a.gp5', 7, 5);
             INSERT INTO recents (path, title, artist, opened_at) VALUES ('/m/b.gp5', 'Other', NULL, 6);",
        )
    }

    #[test]
    fn an_edit_in_place_updates_the_copies() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        seed(&conn)?;
        let followed = follow_file(&mut conn, "/m/a.gp5", "/m/a.gp5", &info("New", "Metallica"))?;
        assert_eq!(
            (followed.favorites, followed.recents, followed.licks),
            (1, 1, 1)
        );
        assert_eq!(followed.setups, 0, "nothing moved");
        assert_eq!(
            count(
                &conn,
                "SELECT count(*) FROM favorites WHERE title = 'New' AND artist = 'Metallica'"
            )?,
            1
        );
        assert_eq!(
            count(
                &conn,
                "SELECT count(*) FROM licks WHERE artist = 'Metallica'"
            )?,
            1
        );
        assert_eq!(
            count(&conn, "SELECT count(*) FROM recents WHERE title = 'Other'")?,
            1,
            "other files untouched"
        );
        Ok(())
    }

    #[test]
    fn a_rename_moves_every_row() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        seed(&conn)?;
        // A stale favorite and tags where the file now goes are replaced.
        conn.execute_batch(
            "INSERT INTO favorites (path, title, added_at) VALUES ('/m/Metallica - New.gp5', 'Gone', 9);
             INSERT INTO file_tags (path, tag_id, added_at) VALUES ('/m/Metallica - New.gp5', 8, 9);",
        )?;
        let followed = follow_file(
            &mut conn,
            "/m/a.gp5",
            "/m/Metallica - New.gp5",
            &info("New", "Metallica"),
        )?;
        assert_eq!(
            followed,
            Followed {
                favorites: 1,
                recents: 1,
                licks: 1,
                setups: 1,
                track_orders: 1,
                tags: 1
            }
        );
        for table in [
            "favorites",
            "favorite_tracks",
            "recents",
            "licks",
            "setup_files",
            "track_setups",
            "track_orders",
            "tagged_files",
            "file_tags",
        ] {
            assert_eq!(
                count(
                    &conn,
                    &format!("SELECT count(*) FROM {table} WHERE path = '/m/a.gp5'")
                )?,
                0,
                "{table}"
            );
            assert_eq!(
                count(
                    &conn,
                    &format!("SELECT count(*) FROM {table} WHERE path = '/m/Metallica - New.gp5'")
                )?,
                1,
                "{table}"
            );
        }
        assert_eq!(
            count(&conn, "SELECT added_at FROM favorites")?,
            1,
            "the moved favorite kept its date"
        );
        assert_eq!(count(&conn, "SELECT tag_id FROM file_tags")?, 7);
        Ok(())
    }

    /// The end of an index run moved the tags first: they stay.
    #[test]
    fn a_rename_keeps_tags_that_moved_already() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        conn.execute_batch(
            "INSERT INTO tagged_files (path, title) VALUES ('/m/new.gp5', 'A');
             INSERT INTO file_tags (path, tag_id, added_at) VALUES ('/m/new.gp5', 7, 5);",
        )?;
        follow_file(&mut conn, "/m/old.gp5", "/m/new.gp5", &info("A", "X"))?;
        assert_eq!(count(&conn, "SELECT count(*) FROM file_tags")?, 1);
        Ok(())
    }
}
