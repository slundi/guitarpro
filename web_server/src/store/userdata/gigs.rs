//! The bands' gigs (Roadmap-web 21.7): a band, a venue, a date, a target
//! length, and the set list in order: the band's songs and breaks. A song
//! taken out of the band leaves the gigs too (the schema's triggers).

use std::collections::HashMap;

use rusqlite::{Connection, params};

use super::UserDataError;

/// A line of a set list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A band's song (`band_songs.id`).
    Song(i64),
    /// A break, its length in seconds and its name ("" for none).
    Break { length_s: u32, label: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gig {
    pub id: i64,
    pub band: i64,
    pub venue: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// `HH:MM`; "" for none.
    pub time: String,
    /// The slot, breaks included, in seconds.
    pub target_s: Option<u32>,
    pub entries: Vec<Entry>,
}

/// Every gig by date and time, then as made.
pub fn all(conn: &Connection) -> Result<Vec<Gig>, UserDataError> {
    let mut statement = conn.prepare(
        "SELECT g.id, g.band_id, g.venue, g.date, g.time, g.target_s, e.song_id, e.break_s, e.label
         FROM gigs g LEFT JOIN gig_entries e ON e.gig_id = g.id
         ORDER BY g.date, g.time, g.id, e.position",
    )?;
    let mut rows = statement.query([])?;
    let mut gigs: Vec<Gig> = Vec::new();
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        if gigs.last().is_none_or(|gig| gig.id != id) {
            gigs.push(Gig {
                id,
                band: row.get(1)?,
                venue: row.get(2)?,
                date: row.get(3)?,
                time: row.get(4)?,
                target_s: row.get(5)?,
                entries: Vec::new(),
            });
        }
        let song: Option<i64> = row.get(6)?;
        let break_s: Option<u32> = row.get(7)?;
        let entry = match (song, break_s) {
            (Some(song), _) => Entry::Song(song),
            (None, Some(length_s)) => Entry::Break {
                length_s,
                label: row.get(8)?,
            },
            // No entry (an empty gig).
            (None, None) => continue,
        };
        if let Some(gig) = gigs.last_mut() {
            gig.entries.push(entry);
        }
    }
    Ok(gigs)
}

/// Save `gig` (its `id` 0 for a new one) with its set list instead of the
/// last; its id, `None` when there's no such gig.
pub fn save(conn: &mut Connection, gig: &Gig, now: i64) -> Result<Option<i64>, UserDataError> {
    let tx = conn.transaction()?;
    let id = if gig.id == 0 {
        tx.execute(
            "INSERT INTO gigs (band_id, venue, date, time, target_s, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![gig.band, gig.venue, gig.date, gig.time, gig.target_s, now],
        )?;
        tx.last_insert_rowid()
    } else {
        let changed = tx.execute(
            "UPDATE gigs SET band_id = ?2, venue = ?3, date = ?4, time = ?5, target_s = ?6
             WHERE id = ?1",
            params![
                gig.id,
                gig.band,
                gig.venue,
                gig.date,
                gig.time,
                gig.target_s
            ],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        tx.execute("DELETE FROM gig_entries WHERE gig_id = ?1", [gig.id])?;
        gig.id
    };
    for (position, entry) in (0_i64..).zip(&gig.entries) {
        let (song, break_s, label) = match entry {
            Entry::Song(song) => (Some(*song), None, ""),
            Entry::Break { length_s, label } => (None, Some(*length_s), label.as_str()),
        };
        tx.execute(
            "INSERT INTO gig_entries (gig_id, position, song_id, break_s, label)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, position, song, break_s, label],
        )?;
    }
    tx.commit()?;
    Ok(Some(id))
}

/// How many gigs each band has.
pub fn counts(conn: &Connection) -> Result<HashMap<i64, u64>, UserDataError> {
    let mut statement = conn.prepare("SELECT band_id, count(*) FROM gigs GROUP BY band_id")?;
    let counts = statement.query_map([], |row| {
        let count: i64 = row.get(1)?;
        Ok((row.get(0)?, u64::try_from(count).unwrap_or(0)))
    })?;
    Ok(counts.collect::<Result<_, _>>()?)
}

/// Delete the gig `id`, with its set list; `false` when there was none.
pub fn remove(conn: &Connection, id: i64) -> Result<bool, UserDataError> {
    Ok(conn.execute("DELETE FROM gigs WHERE id = ?1", [id])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::bands::{self, Saved, SongStatus};
    use crate::store::userdata::favorites::FavoriteInfo;
    use crate::store::userdata::tests::memory_db;

    fn info() -> FavoriteInfo {
        FavoriteInfo {
            title: "A".to_owned(),
            artist: None,
            fingerprint: None,
        }
    }

    fn gig(band: i64, date: &str, entries: Vec<Entry>) -> Gig {
        Gig {
            id: 0,
            band,
            venue: "Le Bar".to_owned(),
            date: date.to_owned(),
            time: String::new(),
            target_s: Some(5400),
            entries,
        }
    }

    #[test]
    fn a_set_list_is_kept_in_order_and_cleaned_up() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        let Saved::Done(band) = bands::save_band(&mut conn, None, "Duo", None, &[], 1)? else {
            panic!("no band");
        };
        let paths = ["/m/a.gp5".to_owned(), "/m/b.gp5".to_owned()];
        let added: Vec<(String, FavoriteInfo)> =
            paths.iter().map(|path| (path.clone(), info())).collect();
        bands::set_status(&mut conn, band, &[], &added, SongStatus::Approved, 1)?;
        let ids: Vec<i64> = bands::songs_under(&conn, std::path::Path::new("/m"))?
            .iter()
            .map(|song| song.id)
            .collect();
        let pause = Entry::Break {
            length_s: 900,
            label: "Pause".to_owned(),
        };
        let entries = vec![Entry::Song(ids[1]), pause.clone(), Entry::Song(ids[0])];
        let later = save(&mut conn, &gig(band, "2027-07-03", entries.clone()), 1)?;
        let sooner = save(&mut conn, &gig(band, "2027-06-20", vec![]), 2)?;
        assert_eq!(counts(&conn)?.get(&band), Some(&2));
        let gigs = all(&conn)?;
        assert_eq!(
            gigs.iter().map(|gig| Some(gig.id)).collect::<Vec<_>>(),
            [sooner, later]
        );
        assert_eq!(gigs[1].entries, entries);
        assert!(gigs[0].entries.is_empty());

        // Saved again: instead of the last set list.
        let Some(id) = later else { panic!("not saved") };
        let moved = Gig {
            id,
            entries: vec![Entry::Song(ids[0]), Entry::Song(ids[0])],
            ..gig(band, "2027-07-03", vec![])
        };
        assert_eq!(save(&mut conn, &moved, 3)?, Some(id));
        assert_eq!(all(&conn)?[1].entries.len(), 2);
        assert_eq!(
            save(
                &mut conn,
                &Gig {
                    id: 99,
                    ..moved.clone()
                },
                3
            )?,
            None
        );

        // The song out of the band: out of the gig.
        bands::remove_song(&conn, band, &paths[0])?;
        assert!(all(&conn)?[1].entries.is_empty());
        assert!(remove(&conn, id)?);
        assert!(!remove(&conn, id)?);
        bands::remove_band(&conn, band)?;
        assert!(all(&conn)?.is_empty(), "the band's gigs went with it");
        let left: i64 = conn.query_row("SELECT count(*) FROM gig_entries", [], |row| row.get(0))?;
        assert_eq!(left, 0);
        Ok(())
    }
}
