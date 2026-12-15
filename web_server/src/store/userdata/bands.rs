//! The user's bands (Roadmap-web Part 21): people, the bands they're in,
//! the scores a band plays and who plays which track with which setup.
//! What hangs on a deleted row (a band's songs, a member's parts, a setup
//! picked…) goes with it by the schema's triggers.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::UserDataError;
use super::favorites::FavoriteInfo;
use super::known_files::BANDS;
use super::tags::COLORS;
use crate::store::index::root_range;
use crate::store::index::search::fold;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub id: i64,
    pub name: String,
    /// Shown instead of the name; empty for none.
    pub nickname: String,
    /// The user (one person at most).
    pub is_me: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Band {
    pub id: i64,
    pub name: String,
    /// One of [`COLORS`].
    pub color: String,
}

/// A person playing a track of a band's song.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub person: i64,
    pub track: u8,
    /// The track's name when saved, to find it again if the tracks were
    /// reordered.
    pub track_name: String,
    /// One of the track's setups; `None` for its default.
    pub setup: Option<i64>,
}

/// Where a song stands in its band.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SongStatus {
    /// Somebody's idea: what a song starts as.
    #[default]
    Proposal,
    Testing,
    Approved,
    /// Proposed or tested, and not kept.
    Rejected,
    /// Played once, not any more (as when people change).
    Dropped,
}

impl SongStatus {
    pub const ALL: [Self; 5] = [
        Self::Proposal,
        Self::Testing,
        Self::Approved,
        Self::Rejected,
        Self::Dropped,
    ];

    /// As stored, and as the API spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Proposal => "proposal",
            Self::Testing => "testing",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Dropped => "dropped",
        }
    }

    /// As the API spells it; `None` for another word.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.as_str() == text)
    }

    /// A stored status; an unknown one is a proposal again.
    fn stored(text: &str) -> Self {
        Self::parse(text).unwrap_or_default()
    }
}

/// What a search asks of the bands' songs (21.6): with `song`, one same
/// band's song of the file is of one of `bands`, has one of `statuses`,
/// one of `players` playing in it and none of `without_players` (an
/// empty list: any); and none of `without_bands` plays the file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BandQuery {
    pub song: bool,
    pub bands: Vec<i64>,
    pub statuses: Vec<SongStatus>,
    pub players: Vec<i64>,
    pub without_players: Vec<i64>,
    pub without_bands: Vec<i64>,
}

impl BandQuery {
    pub fn is_set(&self) -> bool {
        self.song || !self.without_bands.is_empty()
    }
}

/// The files a [`BandQuery`] keeps (`None`: any), and those it leaves out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BandPaths {
    pub only: Option<Vec<String>>,
    pub without: Vec<String>,
}

/// The files `query` stands for, under whatever root.
pub fn paths_matching(conn: &Connection, query: &BandQuery) -> Result<BandPaths, UserDataError> {
    let only = if query.song {
        let statuses: Vec<&str> = query
            .statuses
            .iter()
            .map(|status| status.as_str())
            .collect();
        let mut statement = conn.prepare(
            "SELECT DISTINCT s.path FROM band_songs s
             WHERE (?1 = '[]' OR s.band_id IN (SELECT value FROM json_each(?1)))
               AND (?2 = '[]' OR s.status IN (SELECT value FROM json_each(?2)))
               AND (?3 = '[]' OR EXISTS (SELECT 1 FROM song_players p WHERE p.song_id = s.id
                   AND p.person_id IN (SELECT value FROM json_each(?3))))
               AND NOT EXISTS (SELECT 1 FROM song_players p WHERE p.song_id = s.id
                   AND p.person_id IN (SELECT value FROM json_each(?4)))",
        )?;
        let rows = statement.query_map(
            params![
                json_ids(&query.bands),
                serde_json::to_string(&statuses).unwrap_or_else(|_| "[]".to_owned()),
                json_ids(&query.players),
                json_ids(&query.without_players)
            ],
            |row| row.get(0),
        )?;
        Some(rows.collect::<Result<_, _>>()?)
    } else {
        None
    };
    let mut statement = conn.prepare(
        "SELECT DISTINCT path FROM band_songs WHERE band_id IN (SELECT value FROM json_each(?1))",
    )?;
    let without = statement
        .query_map([json_ids(&query.without_bands)], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(BandPaths { only, without })
}

/// A score a band plays, and who plays what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub id: i64,
    pub band: i64,
    pub path: String,
    pub status: SongStatus,
    /// As the band plays it, in seconds; typed.
    pub length_s: Option<u32>,
    pub players: Vec<Player>,
}

/// What [`save_person`] and [`save_band`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    Done(i64),
    NotFound,
    /// Another one is called that.
    NameTaken,
}

fn json_ids(ids: &[i64]) -> String {
    serde_json::to_string(ids).unwrap_or_else(|_| "[]".to_owned())
}

/// A label another row than `id` has (`table` is one of this file's).
fn taken(
    conn: &Connection,
    table: &str,
    key: &str,
    id: Option<i64>,
) -> Result<bool, UserDataError> {
    Ok(conn.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE name_key = ?1 AND id IS NOT ?2)"),
        params![key, id],
        |row| row.get(0),
    )?)
}

// ── People ───────────────────────────────────────────────────────────────────

/// What a person is called in lists: the nickname, else the name.
pub fn shown_name<'a>(name: &'a str, nickname: &'a str) -> &'a str {
    if nickname.is_empty() { name } else { nickname }
}

/// Everybody, by shown name.
pub fn people(conn: &Connection) -> Result<Vec<Person>, UserDataError> {
    let mut statement =
        conn.prepare("SELECT id, name, nickname, is_me FROM people ORDER BY name_key")?;
    let rows = statement.query_map([], |row| {
        Ok(Person {
            id: row.get(0)?,
            name: row.get(1)?,
            nickname: row.get(2)?,
            is_me: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Add a person (no `id`) or change one. The shown names are unique: they
/// tell people apart in a line-up. `is_me` takes it from who had it.
pub fn save_person(
    conn: &mut Connection,
    id: Option<i64>,
    name: &str,
    nickname: &str,
    is_me: bool,
    now: i64,
) -> Result<Saved, UserDataError> {
    let key = fold(shown_name(name, nickname));
    let tx = conn.transaction()?;
    if taken(&tx, "people", &key, id)? {
        return Ok(Saved::NameTaken);
    }
    let saved = if let Some(id) = id {
        let changed = tx.execute(
            "UPDATE people SET name = ?2, nickname = ?3, name_key = ?4, is_me = ?5 WHERE id = ?1",
            params![id, name, nickname, key, is_me],
        )?;
        if changed == 0 {
            return Ok(Saved::NotFound);
        }
        id
    } else {
        tx.execute(
            "INSERT INTO people (name, nickname, name_key, is_me, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![name, nickname, key, is_me, now],
        )?;
        tx.last_insert_rowid()
    };
    if is_me {
        tx.execute("UPDATE people SET is_me = 0 WHERE id != ?1", [saved])?;
    }
    tx.commit()?;
    Ok(Saved::Done(saved))
}

/// Delete a person, out of every band and line-up; `false` without one.
pub fn remove_person(conn: &Connection, id: i64) -> Result<bool, UserDataError> {
    Ok(conn.execute("DELETE FROM people WHERE id = ?1", [id])? > 0)
}

// ── Bands ────────────────────────────────────────────────────────────────────

/// Every band, by name.
pub fn bands(conn: &Connection) -> Result<Vec<Band>, UserDataError> {
    let mut statement = conn.prepare("SELECT id, name, color FROM bands ORDER BY name_key")?;
    let rows = statement.query_map([], |row| {
        Ok(Band {
            id: row.get(0)?,
            name: row.get(1)?,
            color: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Each band's members, by shown name.
pub fn members(conn: &Connection) -> Result<HashMap<i64, Vec<i64>>, UserDataError> {
    let mut statement = conn.prepare(
        "SELECT m.band_id, m.person_id FROM band_members m JOIN people p ON p.id = m.person_id
         ORDER BY p.name_key",
    )?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let mut found: HashMap<i64, Vec<i64>> = HashMap::new();
    for row in rows {
        let (band, person) = row?;
        found.entry(band).or_default().push(person);
    }
    Ok(found)
}

/// How many songs under `root` each band has (none: left out).
pub fn song_counts(conn: &Connection, root: &Path) -> Result<HashMap<i64, u64>, UserDataError> {
    let (lower, upper) = root_range(root);
    let mut statement = conn.prepare(
        "SELECT band_id, count(*) FROM band_songs WHERE path >= ?1 AND path < ?2 GROUP BY band_id",
    )?;
    let rows = statement.query_map([lower, upper], |row| {
        let count: i64 = row.get(1)?;
        Ok((row.get(0)?, u64::try_from(count).unwrap_or(0)))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// How many songs under `root` each member plays in, by (band, person).
pub fn played_counts(
    conn: &Connection,
    root: &Path,
) -> Result<HashMap<(i64, i64), u64>, UserDataError> {
    let (lower, upper) = root_range(root);
    let mut statement = conn.prepare(
        "SELECT s.band_id, p.person_id, count(DISTINCT s.id)
         FROM song_players p JOIN band_songs s ON s.id = p.song_id
         WHERE s.path >= ?1 AND s.path < ?2 GROUP BY s.band_id, p.person_id",
    )?;
    let rows = statement.query_map([lower, upper], |row| {
        let count: i64 = row.get(2)?;
        Ok((
            (row.get(0)?, row.get(1)?),
            u64::try_from(count).unwrap_or(0),
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The color a new band gets: the first of [`COLORS`] the fewest have.
fn next_color(conn: &Connection) -> Result<&'static str, UserDataError> {
    let used: Vec<String> = bands(conn)?.into_iter().map(|band| band.color).collect();
    Ok(COLORS
        .iter()
        .copied()
        .min_by_key(|color| used.iter().filter(|other| other == color).count())
        .unwrap_or("blue"))
}

/// Add a band (no `id`) or change one; `color` `None` keeps it (or picks
/// one). Who's no longer in `people` leaves its line-ups too; ids nobody
/// has are left out.
pub fn save_band(
    conn: &mut Connection,
    id: Option<i64>,
    name: &str,
    color: Option<&str>,
    people: &[i64],
    now: i64,
) -> Result<Saved, UserDataError> {
    let key = fold(name);
    let tx = conn.transaction()?;
    if taken(&tx, "bands", &key, id)? {
        return Ok(Saved::NameTaken);
    }
    let saved = if let Some(id) = id {
        let changed = tx.execute(
            "UPDATE bands SET name = ?2, name_key = ?3, color = coalesce(?4, color) WHERE id = ?1",
            params![id, name, key, color],
        )?;
        if changed == 0 {
            return Ok(Saved::NotFound);
        }
        id
    } else {
        let color = match color {
            Some(color) => color,
            None => next_color(&tx)?,
        };
        tx.execute(
            "INSERT INTO bands (name, name_key, color, added_at) VALUES (?1, ?2, ?3, ?4)",
            params![name, key, color, now],
        )?;
        tx.last_insert_rowid()
    };
    let people = json_ids(people);
    tx.execute(
        "DELETE FROM band_members WHERE band_id = ?1
            AND person_id NOT IN (SELECT value FROM json_each(?2))",
        params![saved, people],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO band_members (band_id, person_id)
         SELECT ?1, id FROM people WHERE id IN (SELECT value FROM json_each(?2))",
        params![saved, people],
    )?;
    tx.commit()?;
    Ok(Saved::Done(saved))
}

/// Delete a band with its songs and line-ups; `false` without one.
pub fn remove_band(conn: &Connection, id: i64) -> Result<bool, UserDataError> {
    Ok(conn.execute("DELETE FROM bands WHERE id = ?1", [id])? > 0)
}

// ── Songs and their players ──────────────────────────────────────────────────

/// Songs with their players by track then name; `filter` reads ?1 and ?2.
fn read_songs(
    conn: &Connection,
    filter: &str,
    bounds: [&str; 2],
) -> Result<Vec<Song>, UserDataError> {
    let mut statement = conn.prepare(&format!(
        "SELECT s.id, s.band_id, s.path, p.person_id, p.track, p.track_name, p.setup_id, s.status,
                s.length_s
         FROM band_songs s
         LEFT JOIN song_players p ON p.song_id = s.id
         LEFT JOIN people who ON who.id = p.person_id
         WHERE {filter}
         ORDER BY s.path, s.id, p.track, who.name_key"
    ))?;
    let mut rows = statement.query(bounds)?;
    let mut songs: Vec<Song> = Vec::new();
    let mut last: Option<i64> = None;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        if last != Some(id) {
            last = Some(id);
            songs.push(Song {
                id,
                band: row.get(1)?,
                path: row.get(2)?,
                status: SongStatus::stored(&row.get::<_, String>(7)?),
                length_s: row.get(8)?,
                players: Vec::new(),
            });
        }
        let person: Option<i64> = row.get(3)?;
        if let (Some(person), Some(song)) = (person, songs.last_mut()) {
            song.players.push(Player {
                person,
                track: row.get(4)?,
                track_name: row.get(5)?,
                setup: row.get(6)?,
            });
        }
    }
    Ok(songs)
}

/// The songs under `root`, by path.
pub fn songs_under(conn: &Connection, root: &Path) -> Result<Vec<Song>, UserDataError> {
    let (lower, upper) = root_range(root);
    read_songs(conn, "s.path >= ?1 AND s.path < ?2", [&lower, &upper])
}

/// The song the file `path` is in each band that plays it.
pub fn songs_of(conn: &Connection, path: &str) -> Result<Vec<Song>, UserDataError> {
    read_songs(conn, "s.path = ?1 AND s.path = ?2", [path, path])
}

/// Whether the track setup `id` is there.
pub fn setup_exists(conn: &Connection, id: i64) -> Result<bool, UserDataError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM track_setups WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )?)
}

/// Who plays what in `band`'s song of the file `path` (made its song when
/// it wasn't), instead of who did.
pub fn set_players(
    conn: &mut Connection,
    band: i64,
    path: &str,
    info: &FavoriteInfo,
    players: &[Player],
    now: i64,
) -> Result<(), UserDataError> {
    let tx = conn.transaction()?;
    BANDS.upsert(&tx, path, info)?;
    tx.execute(
        "INSERT INTO band_songs (band_id, path, added_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (band_id, path) DO NOTHING",
        params![band, path, now],
    )?;
    let song: i64 = tx.query_row(
        "SELECT id FROM band_songs WHERE band_id = ?1 AND path = ?2",
        params![band, path],
        |row| row.get(0),
    )?;
    tx.execute("DELETE FROM song_players WHERE song_id = ?1", [song])?;
    for player in players {
        tx.execute(
            "INSERT OR REPLACE INTO song_players (song_id, person_id, track, track_name, setup_id)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                song,
                player.person,
                player.track,
                player.track_name,
                player.setup
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// The ids of `band`'s songs.
pub fn song_ids(conn: &Connection, band: i64) -> Result<HashSet<i64>, UserDataError> {
    let mut statement = conn.prepare("SELECT id FROM band_songs WHERE band_id = ?1")?;
    let ids = statement.query_map([band], |row| row.get(0))?;
    Ok(ids.collect::<Result<_, _>>()?)
}

/// The length `band` plays its song of the file `path` in (seconds;
/// `None`: not typed); `false` when it isn't its song.
pub fn set_length(
    conn: &Connection,
    band: i64,
    path: &str,
    length_s: Option<u32>,
) -> Result<bool, UserDataError> {
    Ok(conn.execute(
        "UPDATE band_songs SET length_s = ?3 WHERE band_id = ?1 AND path = ?2",
        params![band, path, length_s],
    )? > 0)
}

/// The files `band` plays, wherever they are.
pub fn song_paths(conn: &Connection, band: i64) -> Result<HashSet<String>, UserDataError> {
    let mut statement = conn.prepare("SELECT path FROM band_songs WHERE band_id = ?1")?;
    let paths = statement.query_map([band], |row| row.get(0))?;
    Ok(paths.collect::<Result<_, _>>()?)
}

/// Give `band`'s songs `songs` the status `status`, and make the files
/// `added` songs with it.
pub fn set_status(
    conn: &mut Connection,
    band: i64,
    songs: &[String],
    added: &[(String, FavoriteInfo)],
    status: SongStatus,
    now: i64,
) -> Result<(), UserDataError> {
    let tx = conn.transaction()?;
    for path in songs {
        tx.execute(
            "UPDATE band_songs SET status = ?3 WHERE band_id = ?1 AND path = ?2",
            params![band, path, status.as_str()],
        )?;
    }
    for (path, info) in added {
        BANDS.upsert(&tx, path, info)?;
        tx.execute(
            "INSERT INTO band_songs (band_id, path, status, added_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (band_id, path) DO UPDATE SET status = excluded.status",
            params![band, path, status.as_str(), now],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Take the files `paths` out of `band`'s songs, with their line-ups; how
/// many were.
pub fn remove_songs(
    conn: &mut Connection,
    band: i64,
    paths: &[String],
) -> Result<usize, UserDataError> {
    let tx = conn.transaction()?;
    let mut removed = 0;
    for path in paths {
        removed += usize::from(remove_song(&tx, band, path)?);
    }
    tx.commit()?;
    Ok(removed)
}

/// Take the file `path` out of `band`'s songs, with its line-up; `false`
/// when it wasn't one.
pub fn remove_song(conn: &Connection, band: i64, path: &str) -> Result<bool, UserDataError> {
    Ok(conn.execute(
        "DELETE FROM band_songs WHERE band_id = ?1 AND path = ?2",
        params![band, path],
    )? > 0)
}

/// Take the file `path` (gone for good) out of every band; how many.
pub fn forget_file(conn: &Connection, path: &str) -> Result<usize, UserDataError> {
    Ok(conn.execute("DELETE FROM band_songs WHERE path = ?1", [path])?)
}

/// Make the songs of the file `from` follow it to `to` (no band's song
/// yet), with what's known of it now; how many.
pub fn relocate(
    conn: &mut Connection,
    from: &str,
    to: &str,
    info: &FavoriteInfo,
) -> Result<usize, UserDataError> {
    let tx = conn.transaction()?;
    let moved = tx.execute(
        "UPDATE band_songs SET path = ?2 WHERE path = ?1",
        params![from, to],
    )?;
    BANDS.follow(&tx, from, to, info)?;
    tx.commit()?;
    Ok(moved)
}

/// [`super::edits::follow_file`]'s part, in its transaction: the songs of
/// the file renamed `from` → `to`, instead of those of a file gone from
/// `to`; how many.
pub(super) fn follow(conn: &Connection, from: &str, to: &str) -> Result<usize, UserDataError> {
    let played: Option<i64> = conn
        .query_row(
            "SELECT id FROM band_songs WHERE path = ?1 LIMIT 1",
            [from],
            |row| row.get(0),
        )
        .optional()?;
    if from == to || played.is_none() {
        return Ok(0);
    }
    forget_file(conn, to)?;
    Ok(conn.execute(
        "UPDATE band_songs SET path = ?2 WHERE path = ?1",
        params![from, to],
    )?)
}

/// Setups replaced rather than deleted (`UPDATE OR REPLACE` fires no
/// trigger) leave no one's choice behind.
pub(super) fn drop_missing_setups(conn: &Connection) -> Result<(), UserDataError> {
    conn.execute(
        "UPDATE song_players SET setup_id = NULL
         WHERE setup_id IS NOT NULL AND setup_id NOT IN (SELECT id FROM track_setups)",
        [],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::setups;
    use crate::store::userdata::tests::memory_db;

    const FILE: &str = "/m/a.gp5";

    fn info(title: &str) -> FavoriteInfo {
        FavoriteInfo {
            title: title.to_owned(),
            artist: None,
            fingerprint: None,
        }
    }

    fn person(conn: &mut Connection, name: &str) -> Result<i64, UserDataError> {
        match save_person(conn, None, name, "", false, 1)? {
            Saved::Done(id) => Ok(id),
            other => panic!("{name}: {other:?}"),
        }
    }

    fn band(conn: &mut Connection, name: &str, people: &[i64]) -> Result<i64, UserDataError> {
        match save_band(conn, None, name, None, people, 1)? {
            Saved::Done(id) => Ok(id),
            other => panic!("{name}: {other:?}"),
        }
    }

    fn plays(person: i64, track: u8, setup: Option<i64>) -> Player {
        Player {
            person,
            track,
            track_name: format!("Track {track}"),
            setup,
        }
    }

    fn count(conn: &Connection, table: &str) -> Result<i64, UserDataError> {
        Ok(
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })?,
        )
    }

    fn setup(conn: &Connection, name: &str) -> Result<i64, UserDataError> {
        setups::insert(
            conn,
            setups::NewSetupRow {
                path: FILE,
                track: 0,
                track_name: "Track 0",
                name,
                name_key: name,
                parts: "[]",
            },
            1,
        )
    }

    #[test]
    fn shown_names_tell_people_apart() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        let max = person(&mut conn, "Max")?;
        assert_eq!(
            save_person(&mut conn, None, "Maxime", "MÀX", false, 1)?,
            Saved::NameTaken,
            "the nickname is what's shown"
        );
        assert_eq!(
            save_person(&mut conn, Some(max), "Max", "Mad Max", false, 1)?,
            Saved::Done(max)
        );
        let other = person(&mut conn, "Max")?;
        assert_ne!(other, max);
        assert_eq!(
            save_person(&mut conn, Some(99), "Nobody", "", false, 1)?,
            Saved::NotFound
        );
        Ok(())
    }

    #[test]
    fn only_one_person_is_me() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        let ann = person(&mut conn, "Ann")?;
        save_person(&mut conn, Some(ann), "Ann", "", true, 1)?;
        save_person(&mut conn, None, "Bob", "", true, 1)?;
        let me: Vec<String> = people(&conn)?
            .into_iter()
            .filter(|person| person.is_me)
            .map(|person| person.name)
            .collect();
        assert_eq!(me, ["Bob"]);
        Ok(())
    }

    #[test]
    fn bands_have_unique_names_and_colors_in_turn() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        let ann = person(&mut conn, "Ann")?;
        let foxes = band(&mut conn, "The Foxes", &[ann, 99])?;
        band(&mut conn, "Duo", &[ann])?;
        assert_eq!(
            save_band(&mut conn, None, "the foxes", None, &[], 1)?,
            Saved::NameTaken
        );
        assert_eq!(
            save_band(&mut conn, Some(99), "New", None, &[], 1)?,
            Saved::NotFound
        );
        assert_eq!(
            save_band(&mut conn, Some(foxes), "Foxes", Some("red"), &[ann], 1)?,
            Saved::Done(foxes)
        );
        let shown: Vec<(String, String)> = bands(&conn)?
            .into_iter()
            .map(|band| (band.name, band.color))
            .collect();
        assert_eq!(
            shown,
            [
                ("Duo".to_owned(), "green".to_owned()),
                ("Foxes".to_owned(), "red".to_owned())
            ]
        );
        assert_eq!(members(&conn)?.get(&foxes), Some(&vec![ann]));
        Ok(())
    }

    #[test]
    fn each_band_has_its_own_line_up() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        let (ann, bob) = (person(&mut conn, "Ann")?, person(&mut conn, "Bob")?);
        let foxes = band(&mut conn, "Foxes", &[ann, bob])?;
        let duo = band(&mut conn, "Duo", &[ann])?;
        let lineup = [
            plays(bob, 1, None),
            plays(bob, 0, None),
            plays(ann, 0, None),
        ];
        set_players(&mut conn, foxes, FILE, &info("A"), &lineup, 1)?;
        set_players(&mut conn, duo, FILE, &info("A"), &[plays(ann, 1, None)], 2)?;
        set_players(&mut conn, duo, "/m/b.gp5", &info("B"), &[], 3)?;

        let songs = songs_of(&conn, FILE)?;
        assert_eq!(songs.len(), 2);
        let parts: Vec<(i64, u8)> = songs[0]
            .players
            .iter()
            .map(|player| (player.person, player.track))
            .collect();
        assert_eq!(parts, [(ann, 0), (bob, 0), (bob, 1)]);
        let root = Path::new("/m");
        assert_eq!(songs_under(&conn, root)?.len(), 3);
        assert!(songs_under(&conn, Path::new("/other"))?.is_empty());
        assert_eq!(song_counts(&conn, root)?.get(&duo), Some(&2));
        assert_eq!(
            played_counts(&conn, root)?.get(&(foxes, bob)),
            Some(&1),
            "two tracks of one song"
        );

        // Saved again: instead of who played.
        set_players(&mut conn, foxes, FILE, &info("A"), &[], 4)?;
        assert!(songs_of(&conn, FILE)?[0].players.is_empty());
        Ok(())
    }

    #[test]
    fn who_and_what_is_deleted_leaves_nothing_behind() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        let (ann, bob) = (person(&mut conn, "Ann")?, person(&mut conn, "Bob")?);
        let foxes = band(&mut conn, "Foxes", &[ann, bob])?;
        let duo = band(&mut conn, "Duo", &[ann, bob])?;
        let lineup = [plays(ann, 0, None), plays(bob, 1, None)];
        for id in [foxes, duo] {
            set_players(&mut conn, id, FILE, &info("A"), &lineup, 1)?;
        }
        // Bob leaves the duo only.
        save_band(&mut conn, Some(duo), "Duo", None, &[ann], 1)?;
        assert_eq!(count(&conn, "song_players")?, 3);
        assert!(remove_person(&conn, bob)?);
        assert!(!remove_person(&conn, bob)?);
        assert_eq!(count(&conn, "song_players")?, 2);
        assert_eq!(count(&conn, "band_members")?, 2);
        assert_eq!(count(&conn, "band_songs")?, 2, "the songs stay");

        assert!(remove_band(&conn, duo)?);
        assert_eq!(count(&conn, "band_songs")?, 1);
        assert_eq!(count(&conn, "band_files")?, 1, "still a song of the other");
        assert!(remove_song(&conn, foxes, FILE)?);
        assert!(!remove_song(&conn, foxes, FILE)?);
        for table in ["song_players", "band_songs", "band_files"] {
            assert_eq!(count(&conn, table)?, 0, "{table}");
        }
        Ok(())
    }

    #[test]
    fn a_deleted_setup_is_nobodys_choice() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        let ann = person(&mut conn, "Ann")?;
        let foxes = band(&mut conn, "Foxes", &[ann])?;
        let live = setup(&conn, "live")?;
        assert!(setup_exists(&conn, live)?);
        let lineup = [plays(ann, 0, Some(live))];
        set_players(&mut conn, foxes, FILE, &info("A"), &lineup, 1)?;
        assert_eq!(songs_of(&conn, FILE)?[0].players[0].setup, Some(live));
        setups::remove(&mut conn, live)?;
        assert_eq!(songs_of(&conn, FILE)?[0].players[0].setup, None);
        assert!(!setup_exists(&conn, live)?);
        Ok(())
    }

    #[test]
    fn each_band_has_its_own_status_of_a_song() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        let ann = person(&mut conn, "Ann")?;
        let foxes = band(&mut conn, "Foxes", &[ann])?;
        let duo = band(&mut conn, "Duo", &[ann])?;
        for id in [foxes, duo] {
            let lineup = [plays(ann, 0, None)];
            set_players(&mut conn, id, FILE, &info("A"), &lineup, 1)?;
        }
        let other = "/m/b.gp5".to_owned();
        let songs = [FILE.to_owned()];
        let added = [(other.clone(), info("B"))];
        set_status(&mut conn, foxes, &songs, &added, SongStatus::Approved, 2)?;

        let of_file = songs_of(&conn, FILE)?;
        assert_eq!(
            (of_file[0].status, of_file[0].players.len()),
            (SongStatus::Approved, 1),
            "its players stay"
        );
        assert_eq!(of_file[1].status, SongStatus::Proposal, "the duo's own");
        assert_eq!(songs_of(&conn, &other)?[0].status, SongStatus::Approved);
        assert_eq!(BANDS.all(&conn)?.len(), 2);

        // Neither the players nor a move changes it.
        set_players(&mut conn, foxes, FILE, &info("A"), &[], 3)?;
        relocate(&mut conn, FILE, "/m/c.gp5", &info("A"))?;
        assert_eq!(songs_of(&conn, "/m/c.gp5")?[0].status, SongStatus::Approved);
        // Added by another request meanwhile: its status, not a second song.
        set_status(&mut conn, foxes, &[], &added, SongStatus::Dropped, 4)?;
        assert_eq!(songs_of(&conn, &other)?[0].status, SongStatus::Dropped);

        assert_eq!(song_paths(&conn, foxes)?.len(), 2);
        assert_eq!(song_ids(&conn, foxes)?.len(), 2);
        assert!(set_length(&conn, foxes, &other, Some(340))?);
        assert!(!set_length(&conn, duo, &other, Some(340))?);
        assert_eq!(songs_of(&conn, &other)?[0].length_s, Some(340));
        assert!(set_length(&conn, foxes, &other, None)?);
        assert_eq!(songs_of(&conn, &other)?[0].length_s, None);
        let gone = [other.clone(), FILE.to_owned(), "/m/c.gp5".to_owned()];
        assert_eq!(remove_songs(&mut conn, foxes, &gone)?, 2);
        assert!(song_paths(&conn, foxes)?.is_empty());
        assert_eq!(song_paths(&conn, duo)?.len(), 1);
        Ok(())
    }

    #[test]
    fn a_search_asks_of_one_same_song() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        let (ann, bob) = (person(&mut conn, "Ann")?, person(&mut conn, "Bob")?);
        let foxes = band(&mut conn, "Foxes", &[ann, bob])?;
        let duo = band(&mut conn, "Duo", &[ann])?;
        let (first, second, third) = ("/m/1.gp5", "/m/2.gp5", "/m/3.gp5");
        // 1: Foxes approved it, Ann plays; Duo dropped it, nobody plays.
        set_players(
            &mut conn,
            foxes,
            first,
            &info("1"),
            &[plays(ann, 0, None)],
            1,
        )?;
        set_players(&mut conn, duo, first, &info("1"), &[], 1)?;
        // 2: Foxes testing, Bob plays. 3: Duo approved, Ann plays.
        set_players(
            &mut conn,
            foxes,
            second,
            &info("2"),
            &[plays(bob, 0, None)],
            1,
        )?;
        set_players(&mut conn, duo, third, &info("3"), &[plays(ann, 1, None)], 1)?;
        let approved = SongStatus::Approved;
        set_status(&mut conn, foxes, &[first.to_owned()], &[], approved, 2)?;
        set_status(
            &mut conn,
            duo,
            &[first.to_owned()],
            &[],
            SongStatus::Dropped,
            2,
        )?;
        set_status(
            &mut conn,
            foxes,
            &[second.to_owned()],
            &[],
            SongStatus::Testing,
            2,
        )?;
        set_status(&mut conn, duo, &[third.to_owned()], &[], approved, 2)?;

        let found =
            |query: BandQuery| -> Result<(Option<Vec<String>>, Vec<String>), UserDataError> {
                let mut paths = paths_matching(&conn, &query)?;
                if let Some(only) = paths.only.as_mut() {
                    only.sort();
                }
                paths.without.sort();
                Ok((paths.only, paths.without))
            };
        let song = |query: BandQuery| BandQuery {
            song: true,
            ..query
        };
        let some = |paths: &[&str]| Some(paths.iter().map(|path| (*path).to_owned()).collect());
        assert_eq!(found(BandQuery::default())?, (None, vec![]));
        assert!(!BandQuery::default().is_set());
        assert_eq!(
            found(song(BandQuery::default()))?.0,
            some(&[first, second, third])
        );
        let duo_approved = song(BandQuery {
            bands: vec![duo],
            statuses: vec![approved],
            ..BandQuery::default()
        });
        assert_eq!(
            found(duo_approved)?.0,
            some(&[third]),
            "not Foxes' approval"
        );
        let not_dropped = song(BandQuery {
            statuses: vec![SongStatus::Proposal, SongStatus::Testing, approved],
            ..BandQuery::default()
        });
        assert_eq!(found(not_dropped)?.0, some(&[first, second, third]));
        let ann_plays = song(BandQuery {
            players: vec![ann],
            ..BandQuery::default()
        });
        assert_eq!(found(ann_plays)?.0, some(&[first, third]));
        let ann_doesnt = song(BandQuery {
            without_players: vec![ann],
            ..BandQuery::default()
        });
        assert_eq!(
            found(ann_doesnt)?.0,
            some(&[first, second]),
            "Duo's 1: nobody"
        );
        let no_band = song(BandQuery {
            bands: vec![0],
            ..BandQuery::default()
        });
        assert_eq!(found(no_band)?.0, some(&[]));
        let without_duo = BandQuery {
            without_bands: vec![duo],
            ..BandQuery::default()
        };
        assert!(without_duo.is_set());
        assert_eq!(
            found(without_duo)?,
            (None, vec![first.to_owned(), third.to_owned()])
        );
        Ok(())
    }

    #[test]
    fn a_status_is_stored_as_the_api_spells_it() -> Result<(), serde_json::Error> {
        for status in SongStatus::ALL {
            assert_eq!(SongStatus::stored(status.as_str()), status);
            assert_eq!(serde_json::to_value(status)?, status.as_str());
        }
        assert_eq!(SongStatus::stored("someday"), SongStatus::Proposal);
        assert_eq!(SongStatus::parse("someday"), None);
        Ok(())
    }

    #[test]
    fn songs_follow_their_file() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        let ann = person(&mut conn, "Ann")?;
        let foxes = band(&mut conn, "Foxes", &[ann])?;
        let lineup = [plays(ann, 0, None)];
        set_players(&mut conn, foxes, FILE, &info("A"), &lineup, 1)?;
        assert_eq!(relocate(&mut conn, FILE, "/m/b.gp5", &info("B"))?, 1);
        let songs = songs_under(&conn, Path::new("/m"))?;
        assert_eq!(
            (songs[0].path.as_str(), songs[0].players.len()),
            ("/m/b.gp5", 1)
        );
        assert_eq!(BANDS.all(&conn)?.len(), 1);

        // A song where the renamed file goes is of a file gone from there.
        set_players(&mut conn, foxes, "/m/c.gp5", &info("C"), &[], 2)?;
        assert_eq!(follow(&conn, "/m/b.gp5", "/m/c.gp5")?, 1);
        assert_eq!(follow(&conn, "/m/none.gp5", "/m/c.gp5")?, 0);
        let songs = songs_of(&conn, "/m/c.gp5")?;
        assert_eq!((songs.len(), songs[0].players.len()), (1, 1));
        assert_eq!(forget_file(&conn, "/m/c.gp5")?, 1);
        Ok(())
    }
}
