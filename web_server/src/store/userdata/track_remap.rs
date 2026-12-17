//! A file's tracks were moved or removed (Roadmap-web 22.1): the user's
//! data kept by track index follows, in one transaction. Licks, ★ track
//! stars, track setups and who plays a track move to the track's new index
//! with its name; the rows of a removed track are deleted. The view order
//! (13.2) is cleared: the file has its own order now.

use std::collections::BTreeMap;

use rusqlite::{Connection, Transaction, params};
use serde::Serialize;

use super::UserDataError;
use super::bands::{self, shown_name};

/// For each track before the edit, its index after; `None`: removed.
pub type TrackRemap = [Option<usize>];

/// Rows deleted with removed tracks.
#[derive(Serialize, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DroppedRows {
    pub licks: usize,
    pub favorite_tracks: usize,
    pub setups: usize,
    pub players: usize,
}

impl DroppedRows {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Someone who plays a track, in a band.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct TrackPlayer {
    pub person: String,
    pub band: String,
}

/// What the user keeps on one track of a file.
#[derive(Serialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackUserData {
    /// 0-based, in the file before the edit.
    pub track: usize,
    pub licks: usize,
    /// ★ starred in the track list.
    pub favorite: bool,
    /// The names of its setups.
    pub setups: Vec<String>,
    pub players: Vec<TrackPlayer>,
}

impl TrackUserData {
    pub fn is_empty(&self) -> bool {
        self.licks == 0 && !self.favorite && self.setups.is_empty() && self.players.is_empty()
    }
}

/// A table with a track index column, and how its rows of a file are found.
struct TrackTable {
    table: &'static str,
    name_column: &'static str,
    /// SQL that is true for the rows of the file `?1`.
    of_file: &'static str,
}

const LICKS: TrackTable = TrackTable {
    table: "licks",
    name_column: "track_name",
    of_file: "path = ?1",
};
const FAVORITE_TRACKS: TrackTable = TrackTable {
    table: "favorite_tracks",
    name_column: "name",
    of_file: "path = ?1",
};
const SETUPS: TrackTable = TrackTable {
    table: "track_setups",
    name_column: "track_name",
    of_file: "path = ?1",
};
const PLAYERS: TrackTable = TrackTable {
    table: "song_players",
    name_column: "track_name",
    of_file: "song_id IN (SELECT id FROM band_songs WHERE path = ?1)",
};

impl TrackTable {
    /// Moves the file's rows of each track to its new index and name;
    /// deletes those of removed tracks (how many). Rows of a track the
    /// remap doesn't know (stale indexes) are left alone.
    fn remap(
        &self,
        tx: &Transaction<'_>,
        path: &str,
        remap: &TrackRemap,
        names: &[String],
    ) -> Result<usize, UserDataError> {
        let (table, name_column, of_file) = (self.table, self.name_column, self.of_file);
        let mut dropped = 0;
        // Through negative indexes, so no row meets another's (path, track)
        // on its way.
        for (old, new) in remap.iter().enumerate() {
            let old = i64::try_from(old).unwrap_or(i64::MAX);
            match new {
                Some(new) => {
                    let name = names.get(*new).map_or("", |name| name.trim());
                    let parked = -1 - i64::try_from(*new).unwrap_or(i64::MAX - 1);
                    tx.execute(
                        &format!(
                            "UPDATE {table} SET track = ?2, {name_column} = ?3
                             WHERE {of_file} AND track = ?4"
                        ),
                        params![path, parked, name, old],
                    )?;
                }
                None => {
                    dropped += tx.execute(
                        &format!("DELETE FROM {table} WHERE {of_file} AND track = ?2"),
                        params![path, old],
                    )?;
                }
            }
        }
        tx.execute(
            &format!("UPDATE {table} SET track = -1 - track WHERE {of_file} AND track < 0"),
            params![path],
        )?;
        Ok(dropped)
    }
}

/// The user's data on the file `path` follows its tracks (`remap`, with
/// `names` the tracks' names after); the view order is cleared. What was
/// deleted with removed tracks.
pub fn remap_tracks(
    conn: &mut Connection,
    path: &str,
    remap: &TrackRemap,
    names: &[String],
) -> Result<DroppedRows, UserDataError> {
    let tx = conn.transaction()?;
    let dropped = DroppedRows {
        licks: LICKS.remap(&tx, path, remap, names)?,
        favorite_tracks: FAVORITE_TRACKS.remap(&tx, path, remap, names)?,
        setups: SETUPS.remap(&tx, path, remap, names)?,
        players: PLAYERS.remap(&tx, path, remap, names)?,
    };
    // A removed setup's players play the track's default.
    bands::drop_missing_setups(&tx)?;
    tx.execute("DELETE FROM track_orders WHERE path = ?1", params![path])?;
    tx.commit()?;
    Ok(dropped)
}

/// What the user keeps on tracks `tracks` of the file `path`, for those
/// that hold anything, by track.
pub fn track_user_data(
    conn: &Connection,
    path: &str,
    tracks: &[usize],
) -> Result<Vec<TrackUserData>, UserDataError> {
    let mut found: BTreeMap<usize, TrackUserData> = tracks
        .iter()
        .map(|&track| {
            (
                track,
                TrackUserData {
                    track,
                    ..TrackUserData::default()
                },
            )
        })
        .collect();
    let index = |track: i64| usize::try_from(track).ok();

    let mut licks =
        conn.prepare("SELECT track, COUNT(*) FROM licks WHERE path = ?1 GROUP BY track")?;
    for row in licks.query_map(params![path], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
    })? {
        let (track, count) = row?;
        if let Some(data) = index(track).and_then(|track| found.get_mut(&track)) {
            data.licks = usize::try_from(count).unwrap_or(0);
        }
    }

    let mut stars = conn.prepare("SELECT track FROM favorite_tracks WHERE path = ?1")?;
    for row in stars.query_map(params![path], |row| row.get::<_, i64>(0))? {
        if let Some(data) = index(row?).and_then(|track| found.get_mut(&track)) {
            data.favorite = true;
        }
    }

    let mut setups = conn
        .prepare("SELECT track, name FROM track_setups WHERE path = ?1 ORDER BY track, name_key")?;
    for row in setups.query_map(params![path], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })? {
        let (track, name) = row?;
        if let Some(data) = index(track).and_then(|track| found.get_mut(&track)) {
            data.setups.push(name);
        }
    }

    let mut players = conn.prepare(
        "SELECT p.track, people.name, people.nickname, bands.name
         FROM song_players p
         JOIN band_songs s ON s.id = p.song_id
         JOIN people ON people.id = p.person_id
         JOIN bands ON bands.id = s.band_id
         WHERE s.path = ?1
         ORDER BY p.track, bands.name_key, people.name_key",
    )?;
    for row in players.query_map(params![path], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })? {
        let (track, name, nickname, band) = row?;
        if let Some(data) = index(track).and_then(|track| found.get_mut(&track)) {
            data.players.push(TrackPlayer {
                person: shown_name(&name, &nickname).to_owned(),
                band,
            });
        }
    }

    Ok(found
        .into_values()
        .filter(|data| !data.is_empty())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::tests::memory_db;

    const PATH: &str = "/m/a.gp5";

    /// Three tracks of `/m/a.gp5` (Lead 0, Rhythm 1, Bass 2) with user data
    /// on each, and a lick of another file.
    fn seed(conn: &Connection) -> rusqlite::Result<()> {
        conn.execute_batch(
            "INSERT INTO licks (path, track, track_name, first_bar, last_bar, kind, added_at) VALUES
                 ('/m/a.gp5', 0, 'Lead', 0, 3, 'riff', 1),
                 ('/m/a.gp5', 0, 'Lead', 4, 5, 'lick', 1),
                 ('/m/a.gp5', 2, 'Bass', 0, 1, 'riff', 1),
                 ('/m/b.gp5', 0, 'Lead', 0, 1, 'riff', 1);
             INSERT INTO favorite_tracks (path, track, name, added_at) VALUES
                 ('/m/a.gp5', 0, 'Lead', 1), ('/m/a.gp5', 1, 'Rhythm', 1);
             INSERT INTO track_setups (id, path, track, track_name, name, name_key, parts, added_at) VALUES
                 (10, '/m/a.gp5', 0, 'Lead', 'Live', 'live', '[]', 1),
                 (11, '/m/a.gp5', 1, 'Rhythm', 'Live', 'live', '[]', 1),
                 (12, '/m/a.gp5', 2, 'Bass', 'Slap', 'slap', '[]', 1);
             INSERT INTO people (id, name, nickname, name_key, added_at) VALUES
                 (1, 'Maxime', 'Max', 'max', 1), (2, 'Lou', '', 'lou', 1);
             INSERT INTO bands (id, name, name_key, color, added_at) VALUES (1, 'Foxes', 'foxes', 'red', 1);
             INSERT INTO band_songs (id, band_id, path, added_at) VALUES (5, 1, '/m/a.gp5', 1);
             INSERT INTO song_players (song_id, track, person_id, track_name, setup_id) VALUES
                 (5, 0, 1, 'Lead', 10), (5, 2, 2, 'Bass', 12), (5, 1, 2, 'Rhythm', NULL);
             INSERT INTO track_orders (path, tracks, updated_at) VALUES ('/m/a.gp5', '[]', 1);",
        )
    }

    fn rows(conn: &Connection, sql: &str) -> rusqlite::Result<Vec<(i64, String)>> {
        let mut statement = conn.prepare(sql)?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_reorder_moves_every_row_with_its_track() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        seed(&conn)?;
        // Bass, Lead, Rhythm.
        let dropped = remap_tracks(
            &mut conn,
            PATH,
            &[Some(1), Some(2), Some(0)],
            &names(&["Bass", "Lead", "Rhythm"]),
        )?;
        assert!(dropped.is_empty());
        assert_eq!(
            rows(
                &conn,
                "SELECT track, track_name FROM licks WHERE path = '/m/a.gp5' ORDER BY id"
            )?,
            [(1, "Lead".into()), (1, "Lead".into()), (0, "Bass".into())]
        );
        assert_eq!(
            rows(
                &conn,
                "SELECT track, name FROM favorite_tracks ORDER BY track"
            )?,
            [(1, "Lead".into()), (2, "Rhythm".into())]
        );
        assert_eq!(
            rows(
                &conn,
                "SELECT track, track_name FROM track_setups ORDER BY id"
            )?,
            [(1, "Lead".into()), (2, "Rhythm".into()), (0, "Bass".into())]
        );
        assert_eq!(
            rows(
                &conn,
                "SELECT track, track_name FROM song_players ORDER BY person_id, track"
            )?,
            [(1, "Lead".into()), (0, "Bass".into()), (2, "Rhythm".into())]
        );
        // Another file's lick stays.
        assert_eq!(
            rows(
                &conn,
                "SELECT track, track_name FROM licks WHERE path = '/m/b.gp5'"
            )?,
            [(0, "Lead".into())]
        );
        let orders: i64 =
            conn.query_row("SELECT COUNT(*) FROM track_orders", [], |row| row.get(0))?;
        assert_eq!(orders, 0);
        Ok(())
    }

    #[test]
    fn a_removed_track_s_rows_are_deleted_and_counted() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        seed(&conn)?;
        // Lead removed: Rhythm 0, Bass 1.
        let dropped = remap_tracks(
            &mut conn,
            PATH,
            &[None, Some(0), Some(1)],
            &names(&["Rhythm", "Bass"]),
        )?;
        assert_eq!(
            dropped,
            DroppedRows {
                licks: 2,
                favorite_tracks: 1,
                setups: 1,
                players: 1
            }
        );
        assert_eq!(
            rows(
                &conn,
                "SELECT track, track_name FROM licks WHERE path = '/m/a.gp5'"
            )?,
            [(1, "Bass".into())]
        );
        assert_eq!(
            rows(
                &conn,
                "SELECT track, track_name FROM song_players ORDER BY track"
            )?,
            [(0, "Rhythm".into()), (1, "Bass".into())]
        );
        Ok(())
    }

    #[test]
    fn rows_of_unknown_tracks_stay() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        seed(&conn)?;
        // The remap knows two tracks only: the bass's rows are left alone.
        remap_tracks(
            &mut conn,
            PATH,
            &[Some(1), Some(0)],
            &names(&["Rhythm", "Lead"]),
        )?;
        assert_eq!(
            rows(
                &conn,
                "SELECT track, track_name FROM track_setups ORDER BY id"
            )?,
            [(1, "Lead".into()), (0, "Rhythm".into()), (2, "Bass".into())]
        );
        Ok(())
    }

    #[test]
    fn what_hangs_on_tracks() -> Result<(), UserDataError> {
        let conn = memory_db();
        seed(&conn)?;
        let data = track_user_data(&conn, PATH, &[0, 2])?;
        assert_eq!(
            data,
            [
                TrackUserData {
                    track: 0,
                    licks: 2,
                    favorite: true,
                    setups: vec!["Live".into()],
                    players: vec![TrackPlayer {
                        person: "Max".into(),
                        band: "Foxes".into()
                    }],
                },
                TrackUserData {
                    track: 2,
                    licks: 1,
                    favorite: false,
                    setups: vec!["Slap".into()],
                    players: vec![TrackPlayer {
                        person: "Lou".into(),
                        band: "Foxes".into()
                    }],
                },
            ]
        );
        assert!(track_user_data(&conn, "/m/none.gp5", &[0])?.is_empty());
        Ok(())
    }
}
