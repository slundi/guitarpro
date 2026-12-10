//! MusicBrainz metadata (docs/Roadmap-musicbrainz.md): what the database
//! holds, the crawler's queue and the crawler itself (phase 2), covers and
//! what a file is (phase 3), the dump importer (phase 4).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;

pub mod api;
pub mod client;
pub mod correct;
pub mod covers;
pub mod crawler;
pub mod dump;
pub mod pick;

use super::blocking;
use crate::service::error::ServiceError;
use crate::store::index::LibraryIndex;
use crate::store::index::store::{album_and_year, library_entries};
use crate::store::musicbrainz::data::{self, Job, PRIORITY_FAVORITE, PRIORITY_LIBRARY};
use crate::store::musicbrainz::{self, Counts, MusicBrainzDb};
use crate::store::userdata::artists::ArtistRef;
use crate::store::userdata::{UserLibrary, favorites, unix_millis};
use client::{ApiClient, ClientConfig};
use covers::{CoverConfig, CoverError, CoverImage, Covers};
use crawler::{Crawler, CrawlerState};
use data::Link;
use dump::import::{DumpConfig, ImportStatus, Importer};

pub use data::{PRIORITY_OPENED, PRIORITY_SEARCH};

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct MusicBrainzStatus {
    /// `false` with `--no-musicbrainz`, or when its database couldn't be
    /// opened; the counts are then 0.
    pub enabled: bool,
    #[serde(flatten)]
    pub counts: Counts,
    pub crawler: CrawlerStatus,
    pub import: ImportStatus,
}

/// Where and how MusicBrainz, the Cover Art Archive and the dumps are
/// reached (tests point them at fakes).
#[derive(Debug, Clone, Default)]
pub struct MusicBrainzConfig {
    pub api: ClientConfig,
    pub covers: CoverConfig,
    pub dump: DumpConfig,
}

#[derive(Serialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct CrawlerStatus {
    #[serde(flatten)]
    pub state: CrawlerState,
    /// Files of the whole-library run still queued (0: not running).
    pub library_queued: u64,
    /// Requests sent to MusicBrainz since the server started.
    pub requests: u64,
}

/// A file to queue, with what its metadata says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileToLookUp {
    pub path: PathBuf,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
}

pub struct MusicBrainzService {
    db: Option<Arc<MusicBrainzDb>>,
    index: Option<Arc<LibraryIndex>>,
    userdata: Option<Arc<UserLibrary>>,
    root: PathBuf,
    crawler: Option<Arc<Crawler>>,
    covers: Option<Covers>,
    importer: Option<Arc<Importer>>,
}

impl MusicBrainzService {
    pub fn new(
        db: Option<Arc<MusicBrainzDb>>,
        index: Option<Arc<LibraryIndex>>,
        userdata: Option<Arc<UserLibrary>>,
        root: PathBuf,
        config: MusicBrainzConfig,
    ) -> Self {
        let MusicBrainzConfig {
            api,
            covers: cover_config,
            dump,
        } = config;
        let importer = db.as_ref().and_then(|db| {
            match Importer::new(Arc::clone(db), index.clone(), root.clone(), dump) {
                Ok(importer) => Some(Arc::new(importer)),
                Err(err) => {
                    tracing::warn!("MusicBrainz dump client unavailable, no imports: {err}");
                    None
                }
            }
        });
        let covers = db
            .as_ref()
            .and_then(|db| match Covers::new(Arc::clone(db), cover_config) {
                Ok(covers) => Some(covers),
                Err(err) => {
                    tracing::warn!("Cover Art Archive client unavailable, no covers: {err}");
                    None
                }
            });
        let crawler = db.as_ref().and_then(|db| match ApiClient::new(api) {
            Ok(client) => Some(Arc::new(Crawler::new(
                Arc::clone(db),
                index.clone(),
                client,
            ))),
            Err(err) => {
                tracing::warn!("MusicBrainz client unavailable, no lookups: {err}");
                None
            }
        });
        Self {
            db,
            index,
            userdata,
            root,
            crawler,
            covers,
            importer,
        }
    }

    /// Import the newest MusicBrainz dump in the background.
    pub fn start_import(&self) -> Result<(), ServiceError> {
        let off = || {
            ServiceError::Unavailable(
                "MusicBrainz metadata is off on this server (--no-musicbrainz)".to_owned(),
            )
        };
        let importer = self.importer.as_ref().ok_or_else(off)?;
        if !importer.has_index() {
            return Err(ServiceError::Unavailable(
                "Importing the dump needs the library index (--no-index): it keeps what the library needs".to_owned(),
            ));
        }
        if importer.start() {
            Ok(())
        } else {
            Err(ServiceError::Conflict(
                "A MusicBrainz dump import is running".to_owned(),
            ))
        }
    }

    /// Run the crawler in the background (startup).
    pub fn spawn_crawler(&self) {
        if let Some(crawler) = &self.crawler {
            tokio::spawn(Arc::clone(crawler).run());
        }
    }

    fn db(&self) -> Result<Arc<MusicBrainzDb>, ServiceError> {
        self.db.clone().ok_or_else(|| {
            ServiceError::Unavailable(
                "MusicBrainz metadata is off on this server (--no-musicbrainz)".to_owned(),
            )
        })
    }

    /// How full the database is (files counted under the root), and what
    /// the crawler does.
    pub async fn status(&self) -> Result<MusicBrainzStatus, ServiceError> {
        let Some(db) = self.db.clone() else {
            return Ok(MusicBrainzStatus {
                enabled: false,
                counts: Counts::default(),
                crawler: CrawlerStatus::default(),
                import: ImportStatus::default(),
            });
        };
        let root = self.root.clone();
        let (counts, library_queued) = blocking(move || {
            let conn = db.connect()?;
            Ok((
                musicbrainz::counts(&conn, &root)?,
                data::jobs_at(&conn, PRIORITY_LIBRARY)?,
            ))
        })
        .await?;
        let crawler = self
            .crawler
            .as_ref()
            .map_or_else(CrawlerStatus::default, |crawler| CrawlerStatus {
                state: crawler.state(),
                library_queued,
                requests: crawler.requests(),
            });
        Ok(MusicBrainzStatus {
            enabled: true,
            counts,
            crawler,
            import: self
                .importer
                .as_ref()
                .map_or_else(ImportStatus::default, Importer::status),
        })
    }

    /// Queue files at `priority` (a score opened, starred, or a search
    /// page). Files without an artist are left out, and so are matched
    /// ones below the starred priority (opened and starred ones may still
    /// need their song's genres). A missing album is taken from the index.
    /// How many were queued; 0 when MusicBrainz is off.
    pub async fn enqueue(
        &self,
        priority: i64,
        files: Vec<FileToLookUp>,
    ) -> Result<usize, ServiceError> {
        let Some(db) = self.db.clone() else {
            return Ok(0);
        };
        let index = self.index.clone();
        let root = self.root.clone();
        let queued = blocking(move || {
            let files: Vec<FileToLookUp> = files
                .into_iter()
                .filter(|file| file.path.starts_with(&root))
                .filter(|file| {
                    file.artist
                        .as_deref()
                        .is_some_and(|artist| !artist.trim().is_empty())
                })
                .collect();
            let paths: Vec<String> = files
                .iter()
                .filter_map(|file| file.path.to_str().map(str::to_owned))
                .collect();
            let path_refs: Vec<&str> = paths.iter().map(String::as_str).collect();
            let mut conn = db.connect()?;
            let matched = if priority >= PRIORITY_FAVORITE {
                HashSet::new()
            } else {
                data::matched_paths(&conn, &path_refs)?
            };
            let albums = match &index {
                Some(index) => index
                    .connect()
                    .and_then(|index_conn| album_and_year(&index_conn, &path_refs))
                    .unwrap_or_default(),
                None => Default::default(),
            };
            let jobs: Vec<Job> = files
                .into_iter()
                .filter_map(|file| {
                    let path = file.path.to_str()?.to_owned();
                    if matched.contains(&path) {
                        return None;
                    }
                    let album = file
                        .album
                        .filter(|album| !album.trim().is_empty())
                        .or_else(|| albums.get(&path).and_then(|found| found.album.clone()));
                    Some(Job {
                        path,
                        priority,
                        artist: file.artist,
                        album,
                        title: file.title,
                    })
                })
                .collect();
            Ok(data::enqueue(&mut conn, &jobs, unix_millis())?)
        })
        .await?;
        if queued > 0
            && let Some(crawler) = &self.crawler
        {
            crawler.wake();
        }
        Ok(queued)
    }

    /// Queue every indexed file under the root not matched yet (favorites
    /// first, then by artist, so each artist is asked once). How many.
    pub async fn start_library_run(&self) -> Result<usize, ServiceError> {
        let db = self.db()?;
        let index = self.index.clone().ok_or_else(|| {
            ServiceError::Unavailable(
                "Looking up the whole library needs the library index (--no-index)".to_owned(),
            )
        })?;
        let userdata = self.userdata.clone();
        let root = self.root.clone();
        let queued = blocking(move || {
            let entries = library_entries(&index.connect()?, &root)?;
            let starred: HashSet<String> = userdata
                .as_deref()
                .and_then(|userdata| {
                    userdata
                        .connect()
                        .and_then(|conn| favorites::paths(&conn))
                        .ok()
                })
                .unwrap_or_default();
            let mut conn = db.connect()?;
            let matched = data::all_matched_paths(&conn)?;
            let (mut jobs, others): (Vec<Job>, Vec<Job>) = entries
                .into_iter()
                .filter(|entry| !matched.contains(&entry.path))
                .map(|entry| Job {
                    path: entry.path,
                    priority: PRIORITY_LIBRARY,
                    artist: Some(entry.artist),
                    album: entry.album,
                    title: Some(entry.title),
                })
                .partition(|job| starred.contains(&job.path));
            jobs.extend(others);
            Ok(data::enqueue(&mut conn, &jobs, unix_millis())?)
        })
        .await?;
        if let Some(crawler) = &self.crawler {
            crawler.wake();
        }
        Ok(queued)
    }

    /// Stop the whole-library run: its files leave the queue (the others
    /// stay). How many.
    pub async fn stop_library_run(&self) -> Result<usize, ServiceError> {
        let db = self.db()?;
        blocking(move || Ok(data::remove_jobs_at(&db.connect()?, PRIORITY_LIBRARY)?)).await
    }
}

/// Where a file's lookup is.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LookupState {
    /// MusicBrainz metadata is off.
    Off,
    /// Not matched, and not queued (no artist, nothing found, or an upload).
    None,
    Queued,
    /// The crawler works on it now.
    Looking,
    Matched,
    /// Not on MusicBrainz, said by hand: never looked up again.
    #[serde(rename = "nomatch")]
    NoMatch,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ArtistView {
    pub mbid: String,
    pub name: String,
    /// Person, Group, Orchestra, Choir, Character, Other.
    #[serde(rename = "type")]
    pub artist_type: Option<String>,
    /// ISO 3166-1 code.
    pub country: Option<String>,
    pub area: Option<String>,
    pub genres: Vec<String>,
    pub links: Vec<Link>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct AlbumView {
    pub mbid: String,
    pub title: String,
    #[serde(rename = "type")]
    pub primary_type: Option<String>,
    pub year: Option<i64>,
    pub genres: Vec<String>,
    pub links: Vec<Link>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct SongView {
    pub mbid: String,
    pub title: String,
    /// The year it was first released.
    pub year: Option<i64>,
    pub length_ms: Option<i64>,
    /// `None`: not fetched (only for opened and starred scores).
    pub genres: Option<Vec<String>>,
}

/// What a file is, as far as MusicBrainz knows.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct FileDetails {
    pub state: LookupState,
    pub confidence: Option<i64>,
    /// An automatic match below the confidence shown as fact.
    pub unsure: bool,
    pub chosen_by_hand: bool,
    pub artist: Option<ArtistView>,
    pub album: Option<AlbumView>,
    pub song: Option<SongView>,
    /// The open score's file and metadata, to correct its match (set by
    /// the HTTP layer; `None` for an upload).
    pub file: Option<correct::FileRef>,
    /// Who the score's artist is, to pin: the MusicBrainz artist shown,
    /// else the one the file names (set by the HTTP layer; `None` without
    /// an artist).
    pub artist_ref: Option<ArtistRef>,
}

impl FileDetails {
    fn empty(state: LookupState) -> Self {
        Self {
            state,
            confidence: None,
            unsure: false,
            chosen_by_hand: false,
            artist: None,
            album: None,
            song: None,
            file: None,
            artist_ref: None,
        }
    }
}

impl MusicBrainzService {
    /// What the file at `path` is (`None`: an upload, never looked up).
    pub async fn details(&self, path: Option<&Path>) -> Result<FileDetails, ServiceError> {
        let Some(db) = self.db.clone() else {
            return Ok(FileDetails::empty(LookupState::Off));
        };
        let Some(path) = path.and_then(Path::to_str).map(str::to_owned) else {
            return Ok(FileDetails::empty(LookupState::None));
        };
        let looking = self
            .crawler
            .as_ref()
            .is_some_and(|crawler| crawler.state().current.as_deref() == Some(path.as_str()));
        blocking(move || {
            let conn = db.connect()?;
            let Some((found, chosen_by_hand)) = data::file_match(&conn, &path)? else {
                let state = if looking {
                    LookupState::Looking
                } else if data::is_queued(&conn, &path)? {
                    LookupState::Queued
                } else {
                    LookupState::None
                };
                return Ok(FileDetails::empty(state));
            };
            if chosen_by_hand && found.artist_mbid.is_none() {
                return Ok(FileDetails {
                    chosen_by_hand,
                    ..FileDetails::empty(LookupState::NoMatch)
                });
            }
            let artist = match &found.artist_mbid {
                Some(mbid) => data::artist(&conn, mbid)?.map(|artist| ArtistView {
                    mbid: artist.mbid,
                    name: artist.name,
                    artist_type: artist.artist_type,
                    country: artist.country,
                    area: artist.area,
                    genres: artist.genres,
                    links: artist.links,
                }),
                None => None,
            };
            let album = match &found.album_mbid {
                Some(mbid) => data::album(&conn, mbid)?.map(|(album, _)| AlbumView {
                    mbid: album.mbid,
                    title: album.title,
                    primary_type: album.primary_type,
                    year: album.year,
                    genres: album.genres,
                    links: album.links,
                }),
                None => None,
            };
            let song = match &found.song_mbid {
                Some(mbid) => data::song(&conn, mbid)?.map(|song| SongView {
                    mbid: song.mbid,
                    title: song.title,
                    year: song.year,
                    length_ms: song.length_ms,
                    genres: song.genres,
                }),
                None => None,
            };
            Ok(FileDetails {
                state: LookupState::Matched,
                confidence: Some(found.confidence),
                unsure: !chosen_by_hand && found.confidence < musicbrainz::UNSURE_BELOW,
                chosen_by_hand,
                artist,
                album,
                song,
                file: None,
                artist_ref: None,
            })
        })
        .await
    }

    /// An album's cover (fetched on first ask).
    pub async fn cover(&self, album_mbid: &str) -> Result<CoverImage, ServiceError> {
        let Some(covers) = &self.covers else {
            return Err(ServiceError::Unavailable(
                "MusicBrainz metadata is off on this server (--no-musicbrainz)".to_owned(),
            ));
        };
        covers.get(album_mbid).await.map_err(|err| match err {
            CoverError::NotFound => ServiceError::NotFound("No cover for this album".to_owned()),
            CoverError::NoFolder => ServiceError::Unavailable(err.to_string()),
            CoverError::Fetch(fetch) => {
                ServiceError::Unavailable(format!("Cover Art Archive: {fetch}"))
            }
            other => ServiceError::Internal(other.to_string()),
        })
    }

    /// The album (its cover) of each of `paths` that has one to show; empty
    /// when MusicBrainz is off (a failure only loses the thumbnails).
    pub async fn cover_albums(&self, paths: Vec<String>) -> HashMap<String, String> {
        let Some(db) = self.db.clone() else {
            return HashMap::new();
        };
        if paths.is_empty() {
            return HashMap::new();
        }
        let found = blocking(move || {
            let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
            Ok(data::cover_albums(&db.connect()?, &refs)?)
        })
        .await;
        found.unwrap_or_else(|err| {
            tracing::warn!("reading covers for rows failed: {err}");
            HashMap::new()
        })
    }

    /// What the sure match of each of `paths` tells the rows (names, year,
    /// length); empty when MusicBrainz is off (a failure only loses them).
    pub async fn match_details(&self, paths: Vec<String>) -> HashMap<String, data::MatchDetails> {
        let Some(db) = self.db.clone() else {
            return HashMap::new();
        };
        if paths.is_empty() {
            return HashMap::new();
        }
        let found = blocking(move || {
            let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
            Ok(data::match_details(&db.connect()?, "main", &refs)
                .map_err(musicbrainz::MusicBrainzError::from)?)
        })
        .await;
        found.unwrap_or_else(|err| {
            tracing::warn!("reading MusicBrainz details for rows failed: {err}");
            HashMap::new()
        })
    }
}

/// The file of an opened session, when it came from disk.
pub fn file_of(
    path: Option<&Path>,
    artist: Option<&str>,
    album: Option<&str>,
    title: &str,
) -> Option<FileToLookUp> {
    Some(FileToLookUp {
        path: path?.to_path_buf(),
        artist: artist.map(str::to_owned),
        album: album.map(str::to_owned),
        title: Some(title.to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(db: Option<MusicBrainzDb>, root: &Path) -> MusicBrainzService {
        MusicBrainzService::new(
            db.map(Arc::new),
            None,
            None,
            root.to_path_buf(),
            MusicBrainzConfig::default(),
        )
    }

    #[tokio::test]
    async fn disabled_reports_nothing_and_queues_nothing() -> Result<(), ServiceError> {
        let service = service(None, Path::new("/music"));
        let status = service.status().await?;
        assert!(!status.enabled);
        assert_eq!(status.counts, Counts::default());
        let file = file_of(
            Some(Path::new("/music/a.gp5")),
            Some("Queen"),
            None,
            "Innuendo",
        );
        assert_eq!(
            service
                .enqueue(PRIORITY_OPENED, file.into_iter().collect())
                .await?,
            0
        );
        assert!(matches!(
            service.start_library_run().await,
            Err(ServiceError::Unavailable(_))
        ));
        Ok(())
    }

    #[tokio::test]
    async fn queuing_skips_files_without_artist_outside_the_root_or_matched()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let db = MusicBrainzDb::open(&dir.path().join("musicbrainz.db"))?;
        db.connect()?.execute(
            "INSERT INTO file_match (path, confidence, chosen_by, matched_at) VALUES ('/music/done.gp5', 90, 'auto', 1)",
            [],
        )?;
        let service = service(Some(db), Path::new("/music"));
        let files = [
            ("/music/a.gp5", Some("Queen")),
            ("/music/none.gp5", Some(" ")),
            ("/music/nameless.gp5", None),
            ("/elsewhere/b.gp5", Some("Queen")),
            ("/music/done.gp5", Some("Queen")),
        ]
        .map(|(path, artist)| FileToLookUp {
            path: PathBuf::from(path),
            artist: artist.map(str::to_owned),
            album: None,
            title: Some("Innuendo".to_owned()),
        });
        assert_eq!(service.enqueue(PRIORITY_SEARCH, files.to_vec()).await?, 1);
        // Opened: a matched file is queued (its song's genres may be missing).
        assert_eq!(service.enqueue(PRIORITY_OPENED, files.to_vec()).await?, 2);
        let status = service.status().await?;
        assert_eq!(status.counts.queued, 2);
        assert_eq!(status.crawler.library_queued, 0);
        assert!(
            matches!(
                service.start_library_run().await,
                Err(ServiceError::Unavailable(_))
            ),
            "needs the index"
        );
        Ok(())
    }

    #[tokio::test]
    async fn details_say_off_none_or_unsure() -> Result<(), Box<dyn std::error::Error>> {
        let off = service(None, Path::new("/music"));
        assert_eq!(
            off.details(Some(Path::new("/music/a.gp5"))).await?.state,
            LookupState::Off
        );
        let dir = tempfile::tempdir()?;
        let db = MusicBrainzDb::open(&dir.path().join("musicbrainz.db"))?;
        db.connect()?.execute(
            "INSERT INTO file_match (path, artist_mbid, confidence, chosen_by, matched_at) VALUES ('/music/guess.gp5', 'gone', 40, 'auto', 1)",
            [],
        )?;
        let service = service(Some(db), Path::new("/music"));
        assert_eq!(
            service.details(None).await?.state,
            LookupState::None,
            "an upload"
        );
        assert_eq!(
            service
                .details(Some(Path::new("/music/new.gp5")))
                .await?
                .state,
            LookupState::None
        );
        let guess = service.details(Some(Path::new("/music/guess.gp5"))).await?;
        assert_eq!(
            (guess.state, guess.unsure, guess.confidence),
            (LookupState::Matched, true, Some(40))
        );
        assert_eq!(guess.artist, None, "an artist the database lost");
        assert!(matches!(
            service.cover("not-an-mbid").await,
            Err(ServiceError::NotFound(_))
        ));
        assert!(service.cover_albums(vec![]).await.is_empty());
        Ok(())
    }
}
