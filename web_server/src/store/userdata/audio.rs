//! The recordings linked to scores (Roadmap-audio-sync phase 2), by the two
//! files' paths. One of a score's links is its default; `active` says it
//! plays instead of the synthesizer when the score is opened.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::UserDataError;
use super::favorites::FavoriteInfo;
use super::known_files::AUDIO_SCORES;

/// What identifies the audio file of a link, to find it again if it moves.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkedAudio {
    pub path: String,
    pub size: i64,
    pub duration_ms: Option<u32>,
    pub title: Option<String>,
    pub artist: Option<String>,
}

/// "This place of the score is here in the recording": a written bar, which
/// pass of it, how far through it, and the file's time (negative: before its
/// start).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    pub bar: u32,
    pub occurrence: u32,
    pub position: f64,
    pub ms: f64,
}

/// The sync map of a link, as made by hand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sync {
    /// With fewer than two anchors: how fast the recording plays against the
    /// written tempo.
    pub tempo_factor: f64,
    pub anchors: Vec<Anchor>,
    /// The score's bars when the map was saved.
    pub bar_count: Option<u32>,
}

impl Default for Sync {
    fn default() -> Self {
        Self {
            tempo_factor: 1.0,
            anchors: Vec::new(),
            bar_count: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub audio: LinkedAudio,
    pub is_default: bool,
    pub active: bool,
    pub sync: Sync,
}

/// The links of the score at `score`, the default first.
pub fn links_of(conn: &Connection, score: &str) -> Result<Vec<Link>, UserDataError> {
    let mut statement = conn.prepare(
        "SELECT audio_path, size, duration_ms, title, artist, is_default, active,
             tempo_factor, anchors, bar_count
         FROM audio_links WHERE score_path = ?1
         ORDER BY is_default DESC, added_at, audio_path",
    )?;
    let rows = statement.query_map([score], |row| {
        Ok(Link {
            audio: LinkedAudio {
                path: row.get(0)?,
                size: row.get(1)?,
                duration_ms: row.get(2)?,
                title: row.get(3)?,
                artist: row.get(4)?,
            },
            is_default: row.get(5)?,
            active: row.get(6)?,
            sync: Sync {
                tempo_factor: row.get(7)?,
                // Unreadable ones are as none: the user syncs again.
                anchors: serde_json::from_str(&row.get::<_, String>(8)?).unwrap_or_default(),
                bar_count: row.get(9)?,
            },
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Link `audio` to the score (if it isn't already), as its default one,
/// playing or not. `info` and `bar_count` are the score's.
pub fn link(
    conn: &mut Connection,
    score: &str,
    info: &FavoriteInfo,
    audio: &LinkedAudio,
    active: bool,
    bar_count: Option<u32>,
    now: i64,
) -> Result<(), UserDataError> {
    let tx = conn.transaction()?;
    AUDIO_SCORES.upsert(&tx, score, info)?;
    tx.execute(
        "UPDATE audio_links SET is_default = 0, active = 0 WHERE score_path = ?1",
        [score],
    )?;
    tx.execute(
        "INSERT INTO audio_links (score_path, audio_path, is_default, active, bar_count, size,
             duration_ms, title, artist, added_at)
         VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (score_path, audio_path) DO UPDATE SET is_default = 1, active = ?3,
             size = ?5, duration_ms = ?6, title = ?7, artist = ?8",
        params![
            score,
            audio.path,
            active,
            bar_count,
            audio.size,
            audio.duration_ms,
            audio.title,
            audio.artist,
            now
        ],
    )?;
    tx.commit()?;
    Ok(())
}

/// Keep the sync map of a linked recording; `false` when it isn't linked.
pub fn set_sync(
    conn: &Connection,
    score: &str,
    audio: &str,
    sync: &Sync,
) -> Result<bool, UserDataError> {
    // Finite numbers, as the service checks, are always valid JSON.
    let anchors = serde_json::to_string(&sync.anchors).unwrap_or_else(|_| "[]".to_owned());
    Ok(conn.execute(
        "UPDATE audio_links SET tempo_factor = ?3, anchors = ?4, bar_count = ?5
         WHERE score_path = ?1 AND audio_path = ?2",
        params![score, audio, sync.tempo_factor, anchors, sync.bar_count],
    )? > 0)
}

/// Play the score's default recording or not; `false` without one.
pub fn set_active(conn: &Connection, score: &str, active: bool) -> Result<bool, UserDataError> {
    Ok(conn.execute(
        "UPDATE audio_links SET active = ?2 WHERE score_path = ?1 AND is_default",
        params![score, active],
    )? > 0)
}

/// Unlink `audio` from the score. When it was the default, the latest of the
/// others takes its place, not playing.
pub fn unlink(conn: &mut Connection, score: &str, audio: &str) -> Result<bool, UserDataError> {
    let tx = conn.transaction()?;
    let was_default: Option<bool> = tx
        .query_row(
            "DELETE FROM audio_links WHERE score_path = ?1 AND audio_path = ?2
             RETURNING is_default",
            [score, audio],
            |row| row.get(0),
        )
        .optional()?;
    if was_default == Some(true) {
        tx.execute(
            "UPDATE audio_links SET is_default = 1 WHERE score_path = ?1 AND audio_path =
                 (SELECT audio_path FROM audio_links WHERE score_path = ?1
                  ORDER BY added_at DESC, audio_path LIMIT 1)",
            [score],
        )?;
    }
    tx.commit()?;
    Ok(was_default.is_some())
}

/// The linked audio file `from` is now at `to`.
pub fn move_audio(
    conn: &Connection,
    score: &str,
    from: &str,
    to: &str,
) -> Result<(), UserDataError> {
    conn.execute(
        "UPDATE OR REPLACE audio_links SET audio_path = ?3
         WHERE score_path = ?1 AND audio_path = ?2",
        [score, from, to],
    )?;
    Ok(())
}

/// Make the recordings of the score `from` follow it to `to` (which has
/// none), with what's known of it now; how many.
pub fn relocate(
    conn: &mut Connection,
    from: &str,
    to: &str,
    info: &FavoriteInfo,
) -> Result<usize, UserDataError> {
    let tx = conn.transaction()?;
    let moved = tx.execute(
        "UPDATE audio_links SET score_path = ?2 WHERE score_path = ?1",
        [from, to],
    )?;
    AUDIO_SCORES.follow(&tx, from, to, info)?;
    tx.commit()?;
    Ok(moved)
}

/// [`super::edits::follow_file`]'s part, in its transaction: the recordings
/// of the score renamed `from` → `to`, instead of those of a file gone from
/// `to`.
pub(super) fn follow(conn: &Connection, from: &str, to: &str) -> Result<usize, UserDataError> {
    let linked: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM audio_links WHERE score_path = ?1)",
        [from],
        |row| row.get(0),
    )?;
    if from == to || !linked {
        return Ok(0);
    }
    conn.execute("DELETE FROM audio_links WHERE score_path = ?1", [to])?;
    Ok(conn.execute(
        "UPDATE audio_links SET score_path = ?2 WHERE score_path = ?1",
        [from, to],
    )?)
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

    fn audio(path: &str) -> LinkedAudio {
        LinkedAudio {
            path: path.to_owned(),
            size: 10,
            duration_ms: Some(1000),
            title: Some("T".to_owned()),
            artist: None,
        }
    }

    fn shown(conn: &Connection, score: &str) -> Result<Vec<(String, bool, bool)>, UserDataError> {
        Ok(links_of(conn, score)?
            .into_iter()
            .map(|link| (link.audio.path, link.is_default, link.active))
            .collect())
    }

    #[test]
    fn the_last_picked_is_the_default() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        assert!(!set_active(&conn, "/s", true)?);
        link(&mut conn, "/s", &info("S"), &audio("/a"), true, Some(3), 1)?;
        link(&mut conn, "/s", &info("S"), &audio("/b"), true, None, 2)?;
        assert_eq!(
            shown(&conn, "/s")?,
            [
                ("/b".to_owned(), true, true),
                ("/a".to_owned(), false, false)
            ]
        );
        assert!(set_active(&conn, "/s", false)?);
        link(&mut conn, "/s", &info("S"), &audio("/a"), true, None, 3)?;
        assert_eq!(shown(&conn, "/s")?[0], ("/a".to_owned(), true, true));

        assert!(unlink(&mut conn, "/s", "/a")?);
        assert_eq!(shown(&conn, "/s")?, [("/b".to_owned(), true, false)]);
        assert!(unlink(&mut conn, "/s", "/b")?);
        assert!(!unlink(&mut conn, "/s", "/b")?);
        assert!(AUDIO_SCORES.all(&conn)?.is_empty(), "no link, no file kept");
        Ok(())
    }

    #[test]
    fn the_sync_map_is_kept_with_the_link() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        link(&mut conn, "/s", &info("S"), &audio("/a"), true, Some(3), 1)?;
        assert_eq!(
            links_of(&conn, "/s")?[0].sync,
            Sync {
                bar_count: Some(3),
                ..Sync::default()
            }
        );
        let sync = Sync {
            tempo_factor: 1.02,
            anchors: vec![Anchor {
                bar: 2,
                occurrence: 1,
                position: 0.5,
                ms: -120.0,
            }],
            bar_count: Some(4),
        };
        assert!(set_sync(&conn, "/s", "/a", &sync)?);
        assert!(!set_sync(&conn, "/s", "/none", &sync)?);
        // Picking it again keeps the map.
        link(&mut conn, "/s", &info("S"), &audio("/a"), true, Some(9), 2)?;
        assert_eq!(links_of(&conn, "/s")?[0].sync, sync);
        Ok(())
    }

    #[test]
    fn links_follow_both_files() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        link(&mut conn, "/s", &info("S"), &audio("/a"), true, None, 1)?;
        move_audio(&conn, "/s", "/a", "/moved")?;
        assert_eq!(shown(&conn, "/s")?[0].0, "/moved");
        assert_eq!(relocate(&mut conn, "/s", "/t", &info("T"))?, 1);
        assert!(shown(&conn, "/s")?.is_empty());
        assert_eq!(AUDIO_SCORES.all(&conn)?[0].path, "/t");
        link(&mut conn, "/u", &info("U"), &audio("/b"), false, None, 2)?;
        assert_eq!(follow(&conn, "/t", "/u")?, 1);
        assert_eq!(shown(&conn, "/u")?, [("/moved".to_owned(), true, true)]);
        assert_eq!(follow(&conn, "/none", "/u")?, 0);
        Ok(())
    }
}
