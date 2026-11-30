//! Favorite scores, remembered by absolute path with the content
//! fingerprint taken when starred, so a moved file can be found again.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::UserDataError;
use crate::fingerprint::{Fingerprint, note_hist_from_blob, note_hist_to_blob, similarity};
use crate::library::store::IndexedFingerprint;
use crate::scores::{parse_song, read_score_file};

/// A favorite as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Favorite {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub added_at: i64,
    /// `None` when the file couldn't be read when starred.
    pub fingerprint: Option<Fingerprint>,
}

/// What starring a file records about it.
#[derive(Debug, Clone, PartialEq)]
pub struct FavoriteInfo {
    pub title: String,
    pub artist: Option<String>,
    pub fingerprint: Option<Fingerprint>,
}

// ── Starring and finding a moved file (no database access) ───────────────────

/// Find's threshold: the duplicate scan's default.
pub const FIND_THRESHOLD: f64 = 0.85;
/// At most this many Find candidates.
pub const FIND_LIMIT: usize = 20;

impl FavoriteInfo {
    /// What starring the score at `path` records: its title, artist and
    /// fingerprint. An unreadable file is still starred, without them
    /// (Find can't follow it). Parses the file: call from blocking code.
    pub fn of_file(path: &Path) -> Self {
        let song = read_score_file(path)
            .and_then(|(ext, bytes)| parse_song(&ext, &bytes))
            .ok();
        match song {
            Some(song) => Self {
                title: song.name.trim().to_owned(),
                artist: Some(song.artist.trim())
                    .filter(|artist| !artist.is_empty())
                    .map(str::to_owned),
                fingerprint: Some(Fingerprint::from_song(path, &song)),
            },
            None => Self {
                title: String::new(),
                artist: None,
                fingerprint: None,
            },
        }
    }
}

/// An indexed file a moved favorite may now be.
#[derive(Serialize, Debug, PartialEq)]
pub struct Candidate {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    /// 1.0 for the same notes.
    pub similarity: f64,
}

/// The indexed files a moved favorite (fingerprint `target`) may now be:
/// the same notes first, then similar ones (≥ [`FIND_THRESHOLD`]); files
/// gone from disk and the favorite's own path left out.
pub fn find_candidates(
    target: &Fingerprint,
    own_path: &str,
    indexed: Vec<IndexedFingerprint>,
) -> Vec<Candidate> {
    let mut found: Vec<Candidate> = indexed
        .into_iter()
        .filter_map(|file| {
            let path = file.fingerprint.path.to_str()?.to_owned();
            if path == own_path || !file.fingerprint.path.is_file() {
                return None;
            }
            let score = similarity(target, &file.fingerprint);
            (score >= FIND_THRESHOLD).then(|| Candidate {
                path,
                title: file.title,
                artist: file.artist,
                similarity: (score * 1000.0).round() / 1000.0,
            })
        })
        .collect();
    found.sort_by(|left, right| {
        right
            .similarity
            .total_cmp(&left.similarity)
            .then_with(|| left.path.cmp(&right.path))
    });
    found.truncate(FIND_LIMIT);
    found
}

// ── Storage ───────────────────────────────────────────────────────────────────

fn hash_to_sql(hash: u64) -> i64 {
    i64::from_ne_bytes(hash.to_ne_bytes())
}

fn write(
    conn: &Connection,
    path: &str,
    info: &FavoriteInfo,
    added_at: i64,
) -> Result<(), UserDataError> {
    let fingerprint = info.fingerprint.as_ref();
    conn.execute(
        "INSERT INTO favorites (path, title, artist, added_at, content_hash, note_hist,
                                measure_count, title_norm, artist_norm)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(path) DO UPDATE SET
            title = excluded.title, artist = excluded.artist,
            content_hash = excluded.content_hash, note_hist = excluded.note_hist,
            measure_count = excluded.measure_count, title_norm = excluded.title_norm,
            artist_norm = excluded.artist_norm",
        params![
            path,
            info.title,
            info.artist,
            added_at,
            fingerprint.map(|fingerprint| hash_to_sql(fingerprint.content_hash)),
            fingerprint.map(|fingerprint| note_hist_to_blob(&fingerprint.note_hist)),
            fingerprint
                .map(|fingerprint| i64::try_from(fingerprint.measure_count).unwrap_or(i64::MAX)),
            fingerprint.map(|fingerprint| fingerprint.title_norm.as_str()),
            fingerprint.map(|fingerprint| fingerprint.artist_norm.as_str()),
        ],
    )?;
    Ok(())
}

/// Star `path` (refreshing what's known of it if it already is; its date
/// stays).
pub fn add(
    conn: &Connection,
    path: &str,
    info: &FavoriteInfo,
    now: i64,
) -> Result<(), UserDataError> {
    write(conn, path, info, now)
}

/// Unstar `path`; `false` if it wasn't a favorite.
pub fn remove(conn: &Connection, path: &str) -> Result<bool, UserDataError> {
    Ok(conn.execute("DELETE FROM favorites WHERE path = ?1", [path])? > 0)
}

/// Move a favorite to the file found at `to` (keeping when it was added);
/// `false` if `from` wasn't a favorite. If `to` already was one, the two
/// become one.
pub fn relocate(
    conn: &mut Connection,
    from: &str,
    to: &str,
    info: &FavoriteInfo,
) -> Result<bool, UserDataError> {
    let tx = conn.transaction()?;
    let added_at: Option<i64> = tx
        .query_row(
            "SELECT added_at FROM favorites WHERE path = ?1",
            [from],
            |row| row.get(0),
        )
        .optional()?;
    let Some(added_at) = added_at else {
        return Ok(false);
    };
    tx.execute("DELETE FROM favorites WHERE path = ?1", [from])?;
    tx.execute("DELETE FROM favorites WHERE path = ?1", [to])?;
    write(&tx, to, info, added_at)?;
    tx.commit()?;
    Ok(true)
}

type Row = (
    String,
    String,
    Option<String>,
    i64,
    Option<i64>,
    Option<Vec<u8>>,
    Option<i64>,
    Option<String>,
    Option<String>,
);

fn from_row(row: Row) -> Favorite {
    let (path, title, artist, added_at, hash, blob, measure_count, title_norm, artist_norm) = row;
    let fingerprint = match (hash, blob.as_deref().and_then(note_hist_from_blob)) {
        (Some(hash), Some(note_hist)) => Some(Fingerprint {
            path: path.clone().into(),
            content_hash: u64::from_ne_bytes(hash.to_ne_bytes()),
            note_hist,
            measure_count: measure_count
                .and_then(|count| usize::try_from(count).ok())
                .unwrap_or(0),
            title_norm: title_norm.unwrap_or_default(),
            artist_norm: artist_norm.unwrap_or_default(),
        }),
        _ => None,
    };
    Favorite {
        path,
        title,
        artist,
        added_at,
        fingerprint,
    }
}

const COLUMNS: &str = "path, title, artist, added_at, content_hash, note_hist, measure_count, title_norm, artist_norm";

fn read_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
    ))
}

/// Every favorite, the latest starred first.
pub fn list(conn: &Connection) -> Result<Vec<Favorite>, UserDataError> {
    let mut statement = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM favorites ORDER BY added_at DESC, path"
    ))?;
    let rows = statement.query_map([], read_row)?;
    Ok(rows
        .map(|row| row.map(from_row))
        .collect::<Result<_, _>>()?)
}

pub fn get(conn: &Connection, path: &str) -> Result<Option<Favorite>, UserDataError> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM favorites WHERE path = ?1"),
            [path],
            read_row,
        )
        .optional()?
        .map(from_row))
}

/// The favorite paths, to mark and filter search results.
pub fn paths(conn: &Connection) -> Result<HashSet<String>, UserDataError> {
    let mut statement = conn.prepare("SELECT path FROM favorites")?;
    let rows = statement.query_map([], |row| row.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::userdata::tests::memory_db;
    use std::path::PathBuf;

    fn info(title: &str, hash: Option<u64>) -> FavoriteInfo {
        FavoriteInfo {
            title: title.to_owned(),
            artist: Some("Band".to_owned()),
            fingerprint: hash.map(|content_hash| {
                let mut note_hist = [0u32; 128];
                note_hist[40] = 7;
                Fingerprint {
                    path: PathBuf::new(),
                    content_hash,
                    note_hist,
                    measure_count: 12,
                    title_norm: title.to_lowercase(),
                    artist_norm: "band".to_owned(),
                }
            }),
        }
    }

    #[test]
    fn add_list_remove() -> Result<(), UserDataError> {
        let conn = memory_db();
        add(&conn, "/m/a.gp5", &info("A", Some(u64::MAX)), 10)?;
        add(&conn, "/m/b.gp5", &info("B", None), 20)?;
        let listed = list(&conn)?;
        let order: Vec<&str> = listed
            .iter()
            .map(|favorite| favorite.path.as_str())
            .collect();
        assert_eq!(order, ["/m/b.gp5", "/m/a.gp5"], "newest first");
        let first = &listed[1];
        assert_eq!(first.title, "A");
        let fingerprint = first.fingerprint.as_ref().expect("stored");
        assert_eq!(fingerprint.content_hash, u64::MAX);
        assert_eq!(fingerprint.note_hist[40], 7);
        assert_eq!(fingerprint.path, PathBuf::from("/m/a.gp5"));
        assert!(listed[0].fingerprint.is_none());
        assert_eq!(
            paths(&conn)?,
            HashSet::from(["/m/a.gp5".to_owned(), "/m/b.gp5".to_owned()])
        );

        assert!(remove(&conn, "/m/a.gp5")?);
        assert!(!remove(&conn, "/m/a.gp5")?);
        assert_eq!(list(&conn)?.len(), 1);
        Ok(())
    }

    #[test]
    fn starring_again_refreshes_but_keeps_the_date() -> Result<(), UserDataError> {
        let conn = memory_db();
        add(&conn, "/m/a.gp5", &info("Old", None), 10)?;
        add(&conn, "/m/a.gp5", &info("New", Some(5)), 99)?;
        let favorite = get(&conn, "/m/a.gp5")?.expect("kept");
        assert_eq!((favorite.title.as_str(), favorite.added_at), ("New", 10));
        assert!(favorite.fingerprint.is_some());
        Ok(())
    }

    #[test]
    fn relocating_moves_and_keeps_the_date() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        add(&conn, "/m/old.gp5", &info("Song", Some(1)), 10)?;
        assert!(relocate(
            &mut conn,
            "/m/old.gp5",
            "/m/new.gp5",
            &info("Song", Some(1))
        )?);
        assert!(get(&conn, "/m/old.gp5")?.is_none());
        assert_eq!(
            get(&conn, "/m/new.gp5")?.map(|favorite| favorite.added_at),
            Some(10)
        );
        assert!(!relocate(
            &mut conn,
            "/m/missing.gp5",
            "/m/x.gp5",
            &info("X", None)
        )?);
        Ok(())
    }

    #[test]
    fn relocating_onto_another_favorite_merges_them() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        add(&conn, "/m/old.gp5", &info("Song", Some(1)), 10)?;
        add(&conn, "/m/new.gp5", &info("Song", Some(1)), 20)?;
        relocate(
            &mut conn,
            "/m/old.gp5",
            "/m/new.gp5",
            &info("Song", Some(1)),
        )?;
        let listed = list(&conn)?;
        assert_eq!(listed.len(), 1);
        assert_eq!(
            (listed[0].path.as_str(), listed[0].added_at),
            ("/m/new.gp5", 10)
        );
        Ok(())
    }
}

#[cfg(test)]
mod reading_tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name)
    }

    #[test]
    fn favorite_info_reads_title_artist_and_fingerprint() {
        let info = FavoriteInfo::of_file(&fixture("Demo v5.gp5"));
        assert!(!info.title.is_empty());
        assert!(info.artist.is_some());
        assert!(info.fingerprint.is_some());
    }

    #[test]
    fn an_unreadable_favorite_has_no_fingerprint() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("broken.gp5");
        std::fs::write(&path, b"nope")?;
        let info = FavoriteInfo::of_file(&path);
        assert_eq!(
            (info.title.as_str(), info.artist, info.fingerprint),
            ("", None, None)
        );
        Ok(())
    }

    #[test]
    fn candidates_put_the_same_notes_first_and_skip_missing_files() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let demo = fixture("Demo v5.gp5");
        let target = Fingerprint::build(&demo).map_err(std::io::Error::other)?;
        let copy = dir.path().join("moved.gp5");
        std::fs::copy(&demo, &copy)?;
        let other = fixture("let-ring.gp");
        let indexed = |path: &Path, fingerprint: &Fingerprint| IndexedFingerprint {
            title: "T".to_owned(),
            artist: None,
            fingerprint: Fingerprint {
                path: path.to_path_buf(),
                ..fingerprint.clone()
            },
        };
        let other_fingerprint = Fingerprint::build(&other).map_err(std::io::Error::other)?;
        let found = find_candidates(
            &target,
            "/gone/demo.gp5",
            vec![
                indexed(&copy, &target),
                indexed(&other, &other_fingerprint),
                // In the index but deleted since.
                indexed(&dir.path().join("deleted.gp5"), &target),
                // The favorite's own (missing) path.
                indexed(Path::new("/gone/demo.gp5"), &target),
            ],
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].path, copy.to_string_lossy());
        assert_eq!(found[0].similarity, 1.0);
        Ok(())
    }

    #[test]
    fn candidates_are_capped_and_ordered() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let target = Fingerprint::build(&fixture("Demo v5.gp5")).map_err(std::io::Error::other)?;
        let indexed: Vec<IndexedFingerprint> = (0..FIND_LIMIT + 5)
            .map(|number| {
                let path = dir.path().join(format!("copy-{number:02}.gp5"));
                std::fs::write(&path, b"x").map(|()| IndexedFingerprint {
                    title: String::new(),
                    artist: None,
                    fingerprint: Fingerprint {
                        path,
                        ..target.clone()
                    },
                })
            })
            .collect::<std::io::Result<_>>()?;
        let found = find_candidates(&target, "/elsewhere.gp5", indexed);
        assert_eq!(found.len(), FIND_LIMIT);
        // Equal similarity: by path.
        assert!(found.windows(2).all(|pair| pair[0].path < pair[1].path));
        Ok(())
    }
}
