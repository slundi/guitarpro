//! A dump import's staging: each pass writes its rows to `stage_*`, and
//! once the three passes succeeded they replace the previous dump's rows
//! in `mb_*` (rows fetched by the API stay). Which passes are done is kept
//! in `meta`, so an import of the same dump resumes at the failed pass.

use rusqlite::{Connection, OptionalExtension, params};

use super::MusicBrainzError;
use super::data::{Album, Artist, Song};
use super::keys::{artist_key, title_key};

type Result<T> = std::result::Result<T, MusicBrainzError>;

/// An import's passes, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    Artist,
    ReleaseGroup,
    Release,
}

impl Pass {
    pub const ALL: [Self; 3] = [Self::Artist, Self::ReleaseGroup, Self::Release];

    /// The entity: `mbdump/<entity>` in `<entity>.tar.xz`.
    pub fn entity(self) -> &'static str {
        match self {
            Self::Artist => "artist",
            Self::ReleaseGroup => "release-group",
            Self::Release => "release",
        }
    }

    fn from_entity(entity: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|pass| pass.entity() == entity)
    }

    /// What it writes (a failed pass is emptied).
    fn tables(self) -> &'static str {
        match self {
            Self::Artist => "DELETE FROM stage_artist; DELETE FROM stage_artist_alias;",
            Self::ReleaseGroup => "DELETE FROM stage_album;",
            // Its cover releases sit on the albums.
            Self::Release => {
                "DELETE FROM stage_song; UPDATE stage_album SET cover_release_mbid = NULL;"
            }
        }
    }
}

/// Empty one pass's rows, or all.
pub fn clear(conn: &Connection, pass: Option<Pass>) -> Result<()> {
    match pass {
        Some(pass) => conn.execute_batch(pass.tables())?,
        None => {
            for pass in Pass::ALL {
                conn.execute_batch(pass.tables())?;
            }
        }
    }
    Ok(())
}

fn to_json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "[]".to_owned())
}

/// Stage an artist and its alias keys (its sort name counts as one).
pub fn artist(conn: &Connection, artist: &Artist) -> Result<()> {
    conn.prepare_cached(
        "INSERT OR REPLACE INTO stage_artist (mbid, name, sort_name, name_key, type, country, area, genres, links)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?
    .execute(params![
        artist.mbid,
        artist.name,
        artist.sort_name,
        artist_key(&artist.name),
        artist.artist_type,
        artist.country,
        artist.area,
        to_json(&artist.genres),
        to_json(&artist.links)
    ])?;
    let mut alias = conn.prepare_cached(
        "INSERT OR IGNORE INTO stage_artist_alias (artist_mbid, alias_key) VALUES (?1, ?2)",
    )?;
    for key in std::iter::once(&artist.sort_name)
        .chain(&artist.aliases)
        .map(|name| artist_key(name))
    {
        if !key.is_empty() {
            alias.execute(params![artist.mbid, key])?;
        }
    }
    Ok(())
}

pub fn album(conn: &Connection, album: &Album) -> Result<()> {
    conn.prepare_cached(
        "INSERT OR REPLACE INTO stage_album (mbid, artist_mbid, title, title_key, primary_type, year, genres, links)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![
        album.mbid,
        album.artist_mbid,
        album.title,
        title_key(&album.title),
        album.primary_type,
        album.year,
        to_json(&album.genres),
        to_json(&album.links)
    ])?;
    Ok(())
}

/// Stage a song seen on a release: the earliest year (and its album) wins;
/// genres, once some are seen, stay.
pub fn song(conn: &Connection, song: &Song) -> Result<()> {
    let genres = song
        .genres
        .as_ref()
        .map(to_json)
        .unwrap_or_else(|| "[]".to_owned());
    conn.prepare_cached(
        "INSERT INTO stage_song (mbid, artist_mbid, title, title_key, length_ms, year, genres, album_mbid)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(mbid) DO UPDATE SET
            album_mbid = CASE WHEN stage_song.year IS NULL OR excluded.year < stage_song.year
                              THEN excluded.album_mbid ELSE stage_song.album_mbid END,
            year = CASE WHEN stage_song.year IS NULL OR excluded.year < stage_song.year
                        THEN excluded.year ELSE stage_song.year END,
            genres = CASE WHEN stage_song.genres = '[]' THEN excluded.genres ELSE stage_song.genres END,
            length_ms = coalesce(stage_song.length_ms, excluded.length_ms)",
    )?
    .execute(params![
        song.mbid,
        song.artist_mbid,
        song.title,
        title_key(&song.title),
        song.length_ms,
        song.year,
        genres,
        song.album_mbid
    ])?;
    Ok(())
}

/// A release of `album` with a front cover (the first one seen stays).
pub fn cover_release(conn: &Connection, album: &str, release: &str) -> Result<()> {
    conn.prepare_cached("UPDATE stage_album SET cover_release_mbid = ?2 WHERE mbid = ?1 AND cover_release_mbid IS NULL")?
        .execute(params![album, release])?;
    Ok(())
}

/// The staged artists' keys (name and aliases): to know them again when an
/// import resumes after the artist pass.
pub fn artist_keys(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut statement = conn.prepare(
        "SELECT mbid, name_key FROM stage_artist UNION SELECT artist_mbid, alias_key FROM stage_artist_alias",
    )?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn meta(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()?)
}

fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// The dump imported last (its folder).
pub fn imported_folder(conn: &Connection) -> Result<Option<String>> {
    meta(conn, "dump_folder")
}

/// The dump being imported, and its passes done.
pub fn progress(conn: &Connection) -> Result<(Option<String>, Vec<Pass>)> {
    let folder = meta(conn, "import_folder")?;
    let done = meta(conn, "import_passes")?
        .unwrap_or_default()
        .split(',')
        .filter_map(Pass::from_entity)
        .collect();
    Ok((folder, done))
}

/// Start importing `folder` (its staging emptied) unless it was being
/// imported; its passes done.
pub fn begin(conn: &Connection, folder: &str) -> Result<Vec<Pass>> {
    let (current, done) = progress(conn)?;
    if current.as_deref() == Some(folder) {
        return Ok(done);
    }
    clear(conn, None)?;
    set_meta(conn, "import_folder", folder)?;
    set_meta(conn, "import_passes", "")?;
    Ok(Vec::new())
}

/// A pass succeeded.
pub fn pass_done(conn: &Connection, pass: Pass) -> Result<()> {
    let (_, mut done) = progress(conn)?;
    if !done.contains(&pass) {
        done.push(pass);
    }
    let list: Vec<&str> = done.iter().map(|pass| pass.entity()).collect();
    set_meta(conn, "import_passes", &list.join(","))
}

/// Rows the swap brought in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Swapped {
    pub artists: u64,
    pub albums: u64,
    pub songs: u64,
}

/// Replace the previous dump's rows with the staged ones (rows fetched by
/// the API stay, and get the cover releases the dump knows), note
/// `folder` as imported and empty the staging. One transaction.
pub fn swap_in(conn: &mut Connection, folder: &str, now: i64) -> Result<Swapped> {
    let tx = conn.transaction()?;
    tx.execute_batch(
        "DELETE FROM mb_artist_alias WHERE artist_mbid IN (SELECT mbid FROM mb_artist WHERE source = 'dump');
         DELETE FROM mb_artist WHERE source = 'dump';
         DELETE FROM mb_album WHERE source = 'dump';
         DELETE FROM mb_song WHERE source = 'dump';",
    )?;
    let artists = tx.execute(
        "INSERT OR IGNORE INTO mb_artist (mbid, name, sort_name, name_key, type, country, area, genres, links, source, fetched_at)
         SELECT mbid, name, sort_name, name_key, type, country, area, genres, links, 'dump', ?1 FROM stage_artist",
        [now],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO mb_artist_alias (artist_mbid, alias_key)
         SELECT staged.artist_mbid, staged.alias_key FROM stage_artist_alias staged
         JOIN mb_artist kept ON kept.mbid = staged.artist_mbid AND kept.source = 'dump'",
        [],
    )?;
    let albums = tx.execute(
        "INSERT OR IGNORE INTO mb_album (mbid, artist_mbid, title, title_key, primary_type, year, genres, links,
                                         cover_release_mbid, source, fetched_at)
         SELECT mbid, artist_mbid, title, title_key, primary_type, year, genres, links, cover_release_mbid, 'dump', ?1
         FROM stage_album",
        [now],
    )?;
    tx.execute(
        "UPDATE mb_album SET cover_release_mbid =
            (SELECT staged.cover_release_mbid FROM stage_album staged WHERE staged.mbid = mb_album.mbid)
         WHERE source = 'api' AND cover_release_mbid IS NULL",
        [],
    )?;
    let songs = tx.execute(
        "INSERT OR IGNORE INTO mb_song (mbid, artist_mbid, title, title_key, length_ms, year, genres, album_mbid,
                                        source, fetched_at, genres_fetched)
         SELECT mbid, artist_mbid, title, title_key, length_ms, year, genres, album_mbid, 'dump', ?1, 1
         FROM stage_song",
        [now],
    )?;
    clear(&tx, None)?;
    set_meta(&tx, "dump_folder", folder)?;
    set_meta(&tx, "dump_imported_at", &now.to_string())?;
    tx.execute(
        "DELETE FROM meta WHERE key IN ('import_folder', 'import_passes')",
        [],
    )?;
    tx.commit()?;
    Ok(Swapped {
        artists: artists as u64,
        albums: albums as u64,
        songs: songs as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::musicbrainz::data::{self, Source};
    use crate::store::musicbrainz::tests::memory_db;

    fn queen(mbid: &str) -> Artist {
        Artist {
            mbid: mbid.to_owned(),
            name: "Queen".to_owned(),
            sort_name: "Queen".to_owned(),
            aliases: vec!["クイーン".to_owned()],
            ..Artist::default()
        }
    }

    fn innuendo(year: i64, album: &str) -> Song {
        Song {
            mbid: "r1".to_owned(),
            artist_mbid: "a1".to_owned(),
            title: "Innuendo".to_owned(),
            length_ms: None,
            year: Some(year),
            album_mbid: Some(album.to_owned()),
            genres: Some(vec![]),
        }
    }

    #[test]
    fn a_song_keeps_its_earliest_year_and_album() -> Result<()> {
        let conn = memory_db();
        song(&conn, &innuendo(2011, "compilation"))?;
        song(
            &conn,
            &Song {
                genres: Some(vec!["art rock".to_owned()]),
                length_ms: Some(392_000),
                ..innuendo(1991, "album")
            },
        )?;
        song(&conn, &innuendo(1995, "later"))?;
        let (year, album, genres, length): (i64, String, String, i64) = conn.query_row(
            "SELECT year, album_mbid, genres, length_ms FROM stage_song WHERE mbid = 'r1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        assert_eq!(
            (year, album.as_str(), genres.as_str(), length),
            (1991, "album", r#"["art rock"]"#, 392_000)
        );
        Ok(())
    }

    #[test]
    fn imports_resume_at_the_pass_that_failed() -> Result<()> {
        let conn = memory_db();
        assert_eq!(begin(&conn, "20261202-001001")?, []);
        artist(&conn, &queen("a1"))?;
        pass_done(&conn, Pass::Artist)?;
        album(
            &conn,
            &Album {
                mbid: "g1".to_owned(),
                artist_mbid: "a1".to_owned(),
                title: "Innuendo".to_owned(),
                ..Album::default()
            },
        )?;
        // The release-group pass failed: emptied; the artists stay.
        clear(&conn, Some(Pass::ReleaseGroup))?;
        assert_eq!(begin(&conn, "20261202-001001")?, [Pass::Artist]);
        let mut keys = artist_keys(&conn)?;
        keys.sort();
        assert_eq!(
            keys,
            [
                ("a1".to_owned(), "queen".to_owned()),
                ("a1".to_owned(), "クイーン".to_owned())
            ]
        );
        // Another dump: from scratch.
        assert_eq!(begin(&conn, "20261209-001001")?, []);
        assert!(artist_keys(&conn)?.is_empty());
        Ok(())
    }

    #[test]
    fn the_swap_replaces_dump_rows_and_keeps_api_rows() -> Result<()> {
        let mut conn = memory_db();
        // Before: an old dump artist, an API artist and album.
        data::put_artist(&mut conn, &queen("old"), Source::Dump, 1)?;
        data::put_artist(
            &mut conn,
            &Artist {
                name: "API Queen".to_owned(),
                aliases: vec![],
                ..queen("a1")
            },
            Source::Api,
            1,
        )?;
        data::put_album(
            &conn,
            &Album {
                mbid: "g1".to_owned(),
                artist_mbid: "a1".to_owned(),
                title: "Innuendo".to_owned(),
                ..Album::default()
            },
            Source::Api,
            1,
        )?;
        begin(&conn, "20261202-001001")?;
        artist(&conn, &queen("a1"))?;
        artist(&conn, &queen("a2"))?;
        album(
            &conn,
            &Album {
                mbid: "g1".to_owned(),
                artist_mbid: "a1".to_owned(),
                title: "Innuendo (dump)".to_owned(),
                ..Album::default()
            },
        )?;
        album(
            &conn,
            &Album {
                mbid: "g2".to_owned(),
                artist_mbid: "a2".to_owned(),
                title: "Jazz".to_owned(),
                ..Album::default()
            },
        )?;
        cover_release(&conn, "g1", "rel1")?;
        cover_release(&conn, "g1", "rel2")?;
        song(&conn, &innuendo(1991, "g1"))?;
        let swapped = swap_in(&mut conn, "20261202-001001", 9)?;
        assert_eq!(
            swapped,
            Swapped {
                artists: 1,
                albums: 1,
                songs: 1
            },
            "a1 and g1 came from the API"
        );
        assert!(!data::has_artist(&conn, "old")?, "the old dump's rows went");
        assert_eq!(
            data::artist(&conn, "a1")?.map(|kept| kept.name).as_deref(),
            Some("API Queen")
        );
        let (kept, cover) = data::album(&conn, "g1")?.expect("album");
        assert_eq!(
            (kept.title.as_str(), cover.as_deref()),
            ("Innuendo", Some("rel1"))
        );
        assert_eq!(
            data::artists_by_key(&conn, "クイーン")?,
            ["a2"],
            "the dump's aliases came in"
        );
        assert_eq!(
            data::song(&conn, "r1")?.and_then(|kept| kept.genres),
            Some(vec![]),
            "dump genres count as fetched"
        );
        assert_eq!(imported_folder(&conn)?.as_deref(), Some("20261202-001001"));
        assert_eq!(progress(&conn)?, (None, vec![]));
        assert!(artist_keys(&conn)?.is_empty(), "staging emptied");
        Ok(())
    }
}
