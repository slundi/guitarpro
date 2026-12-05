//! Pinned artists (Favorites › Artists): who an artist is — their
//! MusicBrainz artist when known, else the key of their name as the files
//! write it — and the pins themselves.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::UserDataError;
use crate::store::musicbrainz::keys::artist_key;

const MUSICBRAINZ_PREFIX: &str = "mb:";
const TEXT_PREFIX: &str = "text:";

/// Who an artist is: a MusicBrainz artist (its MBID), or, without one, the
/// [`artist_key`] of the name the files write ("The Beatles", "Beatles,
/// The" and "beatles" are one).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ArtistId {
    MusicBrainz(String),
    Text(String),
}

impl ArtistId {
    /// As stored and sent: `mb:<mbid>` or `text:<key>`.
    pub fn key(&self) -> String {
        match self {
            Self::MusicBrainz(mbid) => format!("{MUSICBRAINZ_PREFIX}{mbid}"),
            Self::Text(key) => format!("{TEXT_PREFIX}{key}"),
        }
    }

    /// The id a [`key`](Self::key) stands for; `None` for anything else
    /// (or an empty MBID or name key).
    pub fn parse(key: &str) -> Option<Self> {
        let id = if let Some(mbid) = key.strip_prefix(MUSICBRAINZ_PREFIX) {
            Self::MusicBrainz(mbid.to_owned())
        } else {
            Self::Text(key.strip_prefix(TEXT_PREFIX)?.to_owned())
        };
        match &id {
            Self::MusicBrainz(value) | Self::Text(value) if value.trim().is_empty() => None,
            _ => Some(id),
        }
    }
}

/// An artist as the client sees one: what to pin it by and what to call it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArtistRef {
    /// [`ArtistId::key`].
    pub key: String,
    /// The MusicBrainz name, else the name as a file writes it.
    pub name: String,
    pub mbid: Option<String>,
}

impl ArtistRef {
    pub fn musicbrainz(mbid: &str, name: &str) -> Self {
        Self {
            key: ArtistId::MusicBrainz(mbid.to_owned()).key(),
            name: name.trim().to_owned(),
            mbid: Some(mbid.to_owned()),
        }
    }

    /// The artist a file names; `None` for a name without a letter or
    /// digit.
    pub fn text(name: &str) -> Option<Self> {
        let key = artist_key(name);
        (!key.trim().is_empty()).then(|| Self {
            key: ArtistId::Text(key).key(),
            name: name.trim().to_owned(),
            mbid: None,
        })
    }

    pub fn id(&self) -> Option<ArtistId> {
        ArtistId::parse(&self.key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedArtist {
    pub artist: ArtistRef,
    /// Milliseconds since the Unix epoch.
    pub added_at: i64,
}

/// The pinned artists, by name.
pub fn list(conn: &Connection) -> Result<Vec<PinnedArtist>, UserDataError> {
    let mut statement = conn.prepare(
        "SELECT key, name, mbid, added_at FROM pinned_artists
         ORDER BY name COLLATE NOCASE, name, key",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(PinnedArtist {
            artist: ArtistRef {
                key: row.get(0)?,
                name: row.get(1)?,
                mbid: row.get(2)?,
            },
            added_at: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(conn: &Connection, key: &str) -> Result<Option<PinnedArtist>, UserDataError> {
    Ok(conn
        .query_row(
            "SELECT key, name, mbid, added_at FROM pinned_artists WHERE key = ?1",
            [key],
            |row| {
                Ok(PinnedArtist {
                    artist: ArtistRef {
                        key: row.get(0)?,
                        name: row.get(1)?,
                        mbid: row.get(2)?,
                    },
                    added_at: row.get(3)?,
                })
            },
        )
        .optional()?)
}

/// Pin `artist` at `now`; pinned again, it keeps its date and takes the new
/// name.
pub fn pin(conn: &Connection, artist: &ArtistRef, now: i64) -> Result<(), UserDataError> {
    conn.execute(
        "INSERT INTO pinned_artists (key, name, mbid, added_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(key) DO UPDATE SET name = excluded.name, mbid = excluded.mbid",
        params![artist.key, artist.name, artist.mbid, now],
    )?;
    Ok(())
}

/// Unpin; `false` if it wasn't pinned.
pub fn unpin(conn: &Connection, key: &str) -> Result<bool, UserDataError> {
    Ok(conn.execute("DELETE FROM pinned_artists WHERE key = ?1", [key])? > 0)
}

/// The pin `from` becomes `to` (a name now known to MusicBrainz), keeping
/// its date; merged into `to` when that one is pinned already.
pub fn rekey(conn: &mut Connection, from: &str, to: &ArtistRef) -> Result<(), UserDataError> {
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT OR IGNORE INTO pinned_artists (key, name, mbid, added_at)
         SELECT ?2, ?3, ?4, added_at FROM pinned_artists WHERE key = ?1",
        params![from, to.key, to.name, to.mbid],
    )?;
    if from != to.key {
        tx.execute("DELETE FROM pinned_artists WHERE key = ?1", [from])?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::tests::memory_db;

    fn names(conn: &Connection) -> Result<Vec<String>, UserDataError> {
        Ok(list(conn)?
            .into_iter()
            .map(|pinned| pinned.artist.name)
            .collect())
    }

    #[test]
    fn keys_round_trip_and_names_meet_by_key() {
        let beatles = ArtistRef::text("The Beatles").expect("a name");
        assert_eq!(beatles.key, "text:beatles");
        assert_eq!(
            ArtistRef::text("Beatles, The").map(|artist| artist.key),
            Some(beatles.key.clone())
        );
        assert_eq!(beatles.id(), Some(ArtistId::Text("beatles".to_owned())));
        let queen = ArtistRef::musicbrainz("0383dadf", "Queen");
        assert_eq!(queen.key, "mb:0383dadf");
        assert_eq!(
            ArtistId::parse(&queen.key),
            Some(ArtistId::MusicBrainz("0383dadf".to_owned()))
        );
        for bad in ["", "mb:", "text: ", "queen", "spotify:x"] {
            assert_eq!(ArtistId::parse(bad), None, "{bad}");
        }
        assert_eq!(ArtistRef::text("  !! "), None);
    }

    #[test]
    fn pin_list_by_name_and_unpin() -> Result<(), UserDataError> {
        let conn = memory_db();
        let queen = ArtistRef::musicbrainz("0383dadf", "Queen");
        pin(&conn, &queen, 1)?;
        pin(&conn, &ArtistRef::text("abba").expect("a name"), 2)?;
        pin(&conn, &ArtistRef::text("Metallica").expect("a name"), 3)?;
        assert_eq!(names(&conn)?, ["abba", "Metallica", "Queen"]);
        // Pinned again: the date stays, the name follows.
        pin(&conn, &ArtistRef::musicbrainz("0383dadf", "Queen (UK)"), 9)?;
        let again = get(&conn, &queen.key)?.expect("pinned");
        assert_eq!(
            (again.artist.name.as_str(), again.added_at),
            ("Queen (UK)", 1)
        );
        assert!(unpin(&conn, &queen.key)?);
        assert!(!unpin(&conn, &queen.key)?);
        assert_eq!(names(&conn)?, ["abba", "Metallica"]);
        Ok(())
    }

    #[test]
    fn a_text_pin_becomes_its_musicbrainz_artist() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        let text = ArtistRef::text("Metallica").expect("a name");
        pin(&conn, &text, 5)?;
        let found = ArtistRef::musicbrainz("65f4f0c5", "Metallica");
        rekey(&mut conn, &text.key, &found)?;
        assert_eq!(get(&conn, &text.key)?, None);
        let moved = get(&conn, &found.key)?.expect("moved");
        assert_eq!(
            (moved.artist.mbid.as_deref(), moved.added_at),
            (Some("65f4f0c5"), 5)
        );
        // Merged into a pin already there.
        let other = ArtistRef::text("metallica!").expect("a name");
        pin(&conn, &other, 7)?;
        rekey(&mut conn, &other.key, &found)?;
        assert_eq!(list(&conn)?.len(), 1);
        assert_eq!(
            get(&conn, &found.key)?.map(|pinned| pinned.added_at),
            Some(5)
        );
        Ok(())
    }
}
