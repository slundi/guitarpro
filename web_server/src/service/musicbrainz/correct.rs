//! Correcting a file's match by hand (docs/Roadmap-musicbrainz.md, phase 6):
//! the candidates (what the database knows, then MusicBrainz on demand),
//! the choice (a song with an album, an artist alone, "not on MusicBrainz",
//! or keeping the match), and the unsure matches to review.
//!
//! A choice applies to the file and to every file with the same artist and
//! title (keys), except those chosen by hand already.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::crawler::CrawlError;
use super::pick::{AlbumOutcome, confidence};
use super::{MusicBrainzService, blocking};
use crate::service::error::ServiceError;
use crate::store::index::search::fold_words;
use crate::store::index::store::{file_metadata, library_entries};
use crate::store::index::text::NamesOf;
use crate::store::index::{LibraryIndex, root_range};
use crate::store::musicbrainz::data::{
    self, AlbumBrief, ArtistBrief, Match, Song, Source, UnsureMatch,
};
use crate::store::musicbrainz::keys::{artist_key, title_key};
use crate::store::userdata::unix_millis;

/// At most this many songs are offered from the database.
const LOCAL_SONGS: u32 = 25;
/// The review page's size, and its largest.
pub const DEFAULT_REVIEW_LIMIT: u32 = 50;
pub const MAX_REVIEW_LIMIT: u32 = 200;
/// The confidence written for a choice made by hand.
const BY_HAND: i64 = 100;

/// A file being corrected: where it is, and what its metadata says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRef {
    pub path: String,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
}

impl FileRef {
    fn keys(&self) -> (String, String) {
        (
            self.artist.as_deref().map(artist_key).unwrap_or_default(),
            self.title.as_deref().map(title_key).unwrap_or_default(),
        )
    }
}

/// A song offered for a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SongCandidate {
    pub mbid: String,
    pub title: String,
    pub artist_mbid: String,
    pub artist: String,
    pub year: Option<i64>,
    pub length_ms: Option<i64>,
    /// The album it would be matched on (its first studio album, or the
    /// file's when it's on it).
    pub album: Option<AlbumBrief>,
    /// The albums it's on, as MusicBrainz's search told (empty for one
    /// from the database: the artist's albums are asked for apart).
    pub albums: Vec<AlbumBrief>,
    /// How sure it is the file's song (as the crawler would rate it).
    pub confidence: i64,
    /// The file's match now.
    pub current: bool,
    /// Found by asking MusicBrainz (else known here).
    pub searched: bool,
}

/// What a file could be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Candidates {
    pub songs: Vec<SongCandidate>,
    /// Artists called like the file's (for "artist only").
    pub artists: Vec<ArtistBrief>,
    /// The file's match now (`None`: none, or none known).
    pub current_artist: Option<String>,
    /// The other files a choice also applies to (same artist and title,
    /// not chosen by hand).
    pub same_files: usize,
    /// MusicBrainz was asked.
    pub searched: bool,
}

/// A choice made by hand.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Choice {
    /// This song (known: from the database or a search), on `album` (else
    /// its own album).
    Song {
        song: String,
        #[serde(default)]
        album: Option<String>,
    },
    /// This artist, the song unknown.
    Artist { artist: String },
    /// Not on MusicBrainz: never looked up again.
    None,
    /// The match is right (an unsure one confirmed).
    Confirm,
}

/// An unsure match to review: the file and what it was matched to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnsureRow {
    pub file: FileRef,
    /// The file's own title (its file name when not indexed).
    pub file_title: String,
    pub confidence: i64,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub song: Option<String>,
    pub year: Option<i64>,
    /// The album whose cover the row shows, set by the HTTP layer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(skip)]
    pub album_mbid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnsurePage {
    pub total: u64,
    pub rows: Vec<UnsureRow>,
}

fn unreachable(err: &CrawlError) -> ServiceError {
    match err {
        CrawlError::Api(api) => ServiceError::Unavailable(api.to_string()),
        other => ServiceError::Internal(other.to_string()),
    }
}

fn no_crawler() -> ServiceError {
    ServiceError::Unavailable("The MusicBrainz client is unavailable on this server".to_owned())
}

fn check_mbid(mbid: &str) -> Result<(), ServiceError> {
    if super::covers::is_mbid(mbid) {
        Ok(())
    } else {
        Err(ServiceError::invalid(
            "Invalid MusicBrainz id",
            format!("'{mbid}' isn't a MusicBrainz id"),
        ))
    }
}

/// The other indexed files under `root` with the same artist and title
/// keys as `file` (none when it has no artist or no title).
fn same_metadata(
    index: Option<&LibraryIndex>,
    root: &Path,
    file: &FileRef,
) -> Result<Vec<String>, ServiceError> {
    let (artist, title) = file.keys();
    let Some(index) = index.filter(|_| !artist.is_empty() && !title.is_empty()) else {
        return Ok(Vec::new());
    };
    Ok(library_entries(&index.connect()?, root)?
        .into_iter()
        .filter(|entry| {
            entry.path != file.path
                && artist_key(&entry.artist) == artist
                && title_key(&entry.title) == title
        })
        .map(|entry| entry.path)
        .collect())
}

/// The files a choice for `file` applies to: it, and the others with its
/// metadata, except those chosen by hand otherwise (one chosen by hand
/// like the file, set with it, moves with it).
fn choice_scope(
    conn: &rusqlite::Connection,
    index: Option<&LibraryIndex>,
    root: &Path,
    file: &FileRef,
) -> Result<Vec<String>, ServiceError> {
    let others = same_metadata(index, root, file)?;
    let mut refs: Vec<&str> = others.iter().map(String::as_str).collect();
    refs.push(&file.path);
    let mut by_hand = data::chosen_by_hand(conn, &refs)?;
    let same_ids = |left: &Match, right: &Match| {
        (&left.artist_mbid, &left.album_mbid, &left.song_mbid)
            == (&right.artist_mbid, &right.album_mbid, &right.song_mbid)
    };
    let own = by_hand.remove(&file.path);
    let mut paths = vec![file.path.clone()];
    paths.extend(others.into_iter().filter(|path| match by_hand.get(path) {
        None => true,
        Some(theirs) => own.as_ref().is_some_and(|own| same_ids(own, theirs)),
    }));
    Ok(paths)
}

/// The songs the database knows with the title, rated for the file.
fn local_songs(
    conn: &rusqlite::Connection,
    artist: &str,
    title: &str,
    file_album: Option<&str>,
    current: Option<&Match>,
) -> Result<(Vec<SongCandidate>, Vec<String>), ServiceError> {
    let wanted_artist = artist_key(artist);
    let wanted_title = title_key(title);
    let namesakes: HashSet<String> = if wanted_artist.is_empty() {
        HashSet::new()
    } else {
        data::artists_by_key(conn, &wanted_artist)?
            .into_iter()
            .collect()
    };
    let rows = if wanted_title.is_empty() {
        Vec::new()
    } else {
        data::songs_titled(conn, &wanted_title, LOCAL_SONGS)?
    };
    let wanted_album = file_album.map(title_key).filter(|key| !key.is_empty());
    let songs = rows
        .into_iter()
        // A song kept from a search whose artist isn't known here: a search
        // shows it again, with its artist.
        .filter(|row| row.artist_name.is_some())
        .map(|row| {
            // Exact title (the query's); the file's artist or another name.
            let tier = if namesakes.contains(&row.song.artist_mbid) {
                90
            } else {
                55
            };
            let outcome = match (&wanted_album, &row.album) {
                (None, _) => AlbumOutcome::NotGiven,
                (Some(wanted), Some(album)) if title_key(&album.title) == *wanted => {
                    AlbumOutcome::Exact
                }
                (Some(_), _) => AlbumOutcome::NotFound,
            };
            SongCandidate {
                current: current.and_then(|found| found.song_mbid.as_deref())
                    == Some(row.song.mbid.as_str()),
                confidence: confidence(Some(tier), true, outcome),
                artist: row.artist_name.unwrap_or_default(),
                mbid: row.song.mbid,
                title: row.song.title,
                artist_mbid: row.song.artist_mbid,
                year: row.song.year,
                length_ms: row.song.length_ms,
                albums: Vec::new(),
                album: row.album,
                searched: false,
            }
        })
        .collect();
    Ok((songs, namesakes.into_iter().collect()))
}

/// Best first (the current match, then the surest, then the earliest);
/// one row per song as shown: a recording known and searched is one (the
/// searched one, with its albums), and recordings of one artist with the
/// same title on the same album look alike, so only the best is kept.
fn rank(songs: &mut Vec<SongCandidate>) {
    songs.sort_by(|left, right| {
        left.mbid
            .cmp(&right.mbid)
            .then_with(|| right.searched.cmp(&left.searched))
    });
    let mut merged: Vec<SongCandidate> = Vec::with_capacity(songs.len());
    for song in songs.drain(..) {
        match merged.last_mut() {
            Some(kept) if kept.mbid == song.mbid => kept.current |= song.current,
            _ => merged.push(song),
        }
    }
    let order = |left: &SongCandidate, right: &SongCandidate| {
        right
            .current
            .cmp(&left.current)
            .then_with(|| right.confidence.cmp(&left.confidence))
            .then_with(|| (left.year.is_none(), left.year).cmp(&(right.year.is_none(), right.year)))
            .then_with(|| right.searched.cmp(&left.searched))
    };
    merged.sort_by(order);
    let mut seen = HashSet::new();
    merged.retain(|song| {
        seen.insert((
            song.artist_mbid.clone(),
            fold_words(&song.title),
            song.album.as_ref().map(|album| album.mbid.clone()),
        ))
    });
    *songs = merged;
}

impl MusicBrainzService {
    /// What `file` could be: the songs the database knows with the title
    /// (`search` replaces the file's artist and title), and with `remote`
    /// MusicBrainz's answer too (its songs are kept, to be chosen).
    pub async fn candidates(
        &self,
        file: FileRef,
        search: Option<(String, String)>,
        remote: bool,
    ) -> Result<Candidates, ServiceError> {
        let db = self.db()?;
        let (artist, title) = search.unwrap_or_else(|| {
            (
                file.artist.clone().unwrap_or_default(),
                file.title.clone().unwrap_or_default(),
            )
        });
        let mut searched = Vec::new();
        if remote {
            let crawler = self.crawler.clone().ok_or_else(no_crawler)?;
            if artist.trim().is_empty() || title.trim().is_empty() {
                return Err(ServiceError::invalid(
                    "Nothing to search",
                    "Searching MusicBrainz needs an artist and a title",
                ));
            }
            let recordings = crawler
                .search_songs(&artist, &title)
                .await
                .map_err(|err| unreachable(&err))?;
            let wanted_album = file.album.as_deref().map(title_key);
            let found = super::pick::song_candidates(
                &recordings,
                &artist_key(&artist),
                &title_key(&title),
                wanted_album.as_deref().filter(|key| !key.is_empty()),
            );
            // Kept, so a choice finds them (their artist and album are
            // fetched when chosen).
            let to_keep: Vec<Song> = found
                .iter()
                .map(|candidate| Song {
                    mbid: candidate.pick.recording_mbid.clone(),
                    artist_mbid: candidate.pick.artist_mbid.clone(),
                    title: candidate.pick.title.clone(),
                    length_ms: candidate.pick.length_ms,
                    year: candidate.pick.year,
                    album_mbid: candidate.pick.album.as_ref().map(|album| album.id.clone()),
                    genres: None,
                })
                .collect();
            let keeper = std::sync::Arc::clone(&db);
            blocking(move || {
                let conn = keeper.connect()?;
                let now = unix_millis();
                for song in &to_keep {
                    data::put_song(&conn, song, Source::Api, now)?;
                }
                Ok(())
            })
            .await?;
            searched = found
                .into_iter()
                .map(|candidate| {
                    let brief =
                        |(group, year): &(super::api::ReleaseGroupRef, Option<i64>)| AlbumBrief {
                            mbid: group.id.clone(),
                            title: group.title.clone(),
                            primary_type: group.primary_type.clone(),
                            year: *year,
                        };
                    let album = candidate.pick.album.as_ref().map(|chosen| {
                        candidate
                            .albums
                            .iter()
                            .find(|(group, _)| group.id == chosen.id)
                            .map_or_else(
                                || AlbumBrief {
                                    mbid: chosen.id.clone(),
                                    title: chosen.title.clone(),
                                    primary_type: chosen.primary_type.clone(),
                                    year: None,
                                },
                                brief,
                            )
                    });
                    SongCandidate {
                        mbid: candidate.pick.recording_mbid,
                        title: candidate.pick.title,
                        artist_mbid: candidate.pick.artist_mbid,
                        artist: candidate.artist_name,
                        year: candidate.pick.year,
                        length_ms: candidate.pick.length_ms,
                        albums: candidate.albums.iter().map(brief).collect(),
                        album,
                        confidence: candidate.confidence,
                        current: false,
                        searched: true,
                    }
                })
                .collect();
        }
        let index = self.index.clone();
        let root = self.root.clone();
        blocking(move || {
            let conn = db.connect()?;
            let current = data::file_match(&conn, &file.path)?.map(|(found, _)| found);
            let (mut songs, mut artist_ids) = local_songs(
                &conn,
                &artist,
                &title,
                file.album.as_deref(),
                current.as_ref(),
            )?;
            for song in &mut searched {
                song.current = current
                    .as_ref()
                    .and_then(|found| found.song_mbid.as_deref())
                    == Some(song.mbid.as_str());
            }
            songs.extend(searched);
            rank(&mut songs);
            if let Some(found) = current.as_ref().and_then(|found| found.artist_mbid.clone()) {
                artist_ids.push(found);
            }
            artist_ids.sort();
            artist_ids.dedup();
            let same_files = choice_scope(&conn, index.as_deref(), &root, &file)?.len() - 1;
            Ok(Candidates {
                searched: remote,
                artists: data::artist_briefs(&conn, &artist_ids)?,
                current_artist: current.and_then(|found| found.artist_mbid),
                songs,
                same_files,
            })
        })
        .await
    }

    /// An artist's albums the database knows (for choosing a song's album).
    pub async fn artist_albums(
        &self,
        artist_mbid: String,
    ) -> Result<Vec<AlbumBrief>, ServiceError> {
        check_mbid(&artist_mbid)?;
        let db = self.db()?;
        blocking(move || Ok(data::artist_albums(&db.connect()?, &artist_mbid)?)).await
    }

    /// Apply a choice made by hand to `file` and the files with its
    /// metadata; how many files it was written for. A song's artist and
    /// album are fetched from MusicBrainz first when unknown here.
    pub async fn choose(&self, file: FileRef, choice: Choice) -> Result<usize, ServiceError> {
        let db = self.db()?;
        if !Path::new(&file.path).starts_with(&self.root) {
            return Err(ServiceError::OutsideRoot);
        }
        let found = match choice {
            Choice::Song { song, album } => {
                check_mbid(&song)?;
                if let Some(album) = &album {
                    check_mbid(album)?;
                }
                let reader = std::sync::Arc::clone(&db);
                let id = song.clone();
                let known = blocking(move || Ok(data::song(&reader.connect()?, &id)?))
                    .await?
                    .ok_or_else(|| {
                        ServiceError::NotFound(format!(
                            "Song {song} isn't known: search MusicBrainz first"
                        ))
                    })?;
                let album = album.or_else(|| known.album_mbid.clone());
                self.ensure(&known.artist_mbid, album.as_deref()).await?;
                Match {
                    artist_mbid: Some(known.artist_mbid),
                    album_mbid: album,
                    song_mbid: Some(known.mbid),
                    confidence: BY_HAND,
                }
            }
            Choice::Artist { artist } => {
                check_mbid(&artist)?;
                self.ensure(&artist, None).await?;
                Match {
                    artist_mbid: Some(artist),
                    album_mbid: None,
                    song_mbid: None,
                    confidence: BY_HAND,
                }
            }
            Choice::None => Match {
                confidence: BY_HAND,
                ..Match::default()
            },
            Choice::Confirm => {
                let reader = std::sync::Arc::clone(&db);
                let path = file.path.clone();
                blocking(move || Ok(data::file_match(&reader.connect()?, &path)?))
                    .await?
                    .map(|(found, _)| found)
                    .ok_or_else(|| ServiceError::NotFound("The file has no match".to_owned()))?
            }
        };
        let index = self.index.clone();
        let root = self.root.clone();
        blocking(move || {
            let mut conn = db.connect()?;
            let paths = choice_scope(&conn, index.as_deref(), &root, &file)?;
            let written = data::put_user_match(&mut conn, &paths, &found, unix_millis())?;
            if let Some(index) = &index {
                index.follow_matches(NamesOf::Paths(&paths));
            }
            Ok(written)
        })
        .await
    }

    /// The artist's details, and the album's, fetched unless known (without
    /// a client, what's known is used as is).
    async fn ensure(&self, artist: &str, album: Option<&str>) -> Result<(), ServiceError> {
        let Some(crawler) = &self.crawler else {
            return Ok(());
        };
        crawler
            .ensure_artist(artist)
            .await
            .map_err(|err| unreachable(&err))?;
        if let Some(album) = album {
            crawler
                .ensure_album(album, artist)
                .await
                .map_err(|err| unreachable(&err))?;
        }
        Ok(())
    }

    /// A page of the unsure automatic matches under the root, least sure
    /// first, with the files' own metadata.
    pub async fn unsure(&self, offset: u32, limit: u32) -> Result<UnsurePage, ServiceError> {
        let db = self.db()?;
        let index = self.index.clone();
        let root = self.root.clone();
        blocking(move || {
            let (lower, upper) = root_range(&root);
            let limit = limit.clamp(1, MAX_REVIEW_LIMIT);
            let (total, matches) =
                data::unsure_page(&db.connect()?, (&lower, &upper), limit, offset)?;
            let paths: Vec<&str> = matches.iter().map(|found| found.path.as_str()).collect();
            let mut metadata = match &index {
                Some(index) => file_metadata(&index.connect()?, &paths)?,
                None => HashMap::new(),
            };
            let rows = matches
                .into_iter()
                .map(|found: UnsureMatch| {
                    let own = metadata.remove(&found.path).unwrap_or_default();
                    let file_title = if own.title.trim().is_empty() {
                        Path::new(&found.path)
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    } else {
                        own.title.clone()
                    };
                    UnsureRow {
                        file: FileRef {
                            path: found.path,
                            artist: own.artist,
                            title: Some(own.title).filter(|title| !title.trim().is_empty()),
                            album: own.album,
                        },
                        file_title,
                        confidence: found.confidence,
                        artist: found.artist,
                        album: found.album,
                        song: found.song,
                        year: found.year,
                        cover: None,
                        album_mbid: found.album_mbid,
                    }
                })
                .collect();
            Ok(UnsurePage { total, rows })
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(mbid: &str, title: &str, album: Option<&str>, confidence: i64) -> SongCandidate {
        SongCandidate {
            mbid: mbid.to_owned(),
            title: title.to_owned(),
            artist_mbid: "queen".to_owned(),
            artist: "Queen".to_owned(),
            year: Some(1991),
            length_ms: None,
            album: album.map(|mbid| AlbumBrief {
                mbid: mbid.to_owned(),
                title: mbid.to_owned(),
                primary_type: None,
                year: None,
            }),
            albums: Vec::new(),
            confidence,
            current: false,
            searched: false,
        }
    }

    fn ids(songs: &[SongCandidate]) -> Vec<&str> {
        songs.iter().map(|song| song.mbid.as_str()).collect()
    }

    #[test]
    fn songs_are_merged_and_ranked_the_current_one_first() {
        let mut current = song("r1", "All God’s People", Some("innuendo"), 90);
        current.current = true;
        let mut searched_twin = song("r1", "All God’s People", Some("innuendo"), 90);
        searched_twin.searched = true;
        searched_twin.albums = vec![AlbumBrief {
            mbid: "innuendo".to_owned(),
            title: "Innuendo".to_owned(),
            primary_type: None,
            year: Some(1991),
        }];
        let mut songs = vec![
            song("r3", "All God's People", Some("innuendo"), 90),
            song("r4", "All God's People (remix)", Some("innuendo"), 90),
            song("r5", "All God's People", Some("greatest"), 100),
            song("r6", "All God's People", Some("live"), 55),
            searched_twin,
            current,
        ];
        rank(&mut songs);
        // r1 known and searched: one, current, with the search's albums;
        // r3 looks like it (same title once folded, same album): dropped.
        assert_eq!(ids(&songs), ["r1", "r5", "r4", "r6"]);
        assert!(songs[0].current && songs[0].searched && !songs[0].albums.is_empty());
    }

    #[test]
    fn a_choice_needs_a_musicbrainz_id() {
        assert!(check_mbid("0383dadf-2a4e-4d10-a46a-e9e041da8eb3").is_ok());
        assert!(matches!(
            check_mbid("queen"),
            Err(ServiceError::Invalid { .. })
        ));
    }
}
