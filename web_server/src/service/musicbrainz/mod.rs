//! MusicBrainz metadata (docs/Roadmap-musicbrainz.md): what the database
//! holds, the crawler's queue and the crawler itself (phase 2). Covers and
//! the dump importer come next.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;

pub mod api;
pub mod client;
pub mod crawler;
pub mod pick;

use super::blocking;
use crate::service::error::ServiceError;
use crate::store::index::LibraryIndex;
use crate::store::index::store::{album_and_year, library_entries};
use crate::store::musicbrainz::data::{self, Job, PRIORITY_FAVORITE, PRIORITY_LIBRARY};
use crate::store::musicbrainz::{self, Counts, MusicBrainzDb};
use crate::store::userdata::{UserLibrary, favorites, unix_millis};
use client::{ApiClient, ClientConfig};
use crawler::{Crawler, CrawlerState};

pub use data::{PRIORITY_OPENED, PRIORITY_SEARCH};

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct MusicBrainzStatus {
    /// `false` with `--no-musicbrainz`, or when its database couldn't be
    /// opened; the counts are then 0.
    pub enabled: bool,
    #[serde(flatten)]
    pub counts: Counts,
    pub crawler: CrawlerStatus,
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
}

impl MusicBrainzService {
    pub fn new(
        db: Option<Arc<MusicBrainzDb>>,
        index: Option<Arc<LibraryIndex>>,
        userdata: Option<Arc<UserLibrary>>,
        root: PathBuf,
        api: ClientConfig,
    ) -> Self {
        let crawler = db.as_ref().and_then(|db| match ApiClient::new(api) {
            Ok(client) => Some(Arc::new(Crawler::new(Arc::clone(db), client))),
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
            ClientConfig::default(),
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
}
