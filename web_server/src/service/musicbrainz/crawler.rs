//! The crawler: one background task that takes the queue's next file,
//! finds its artist, album and song (the cache first, MusicBrainz only for
//! what it doesn't know), writes them and the file's match, then the next.
//!
//! A network failure or a busy MusicBrainz keeps the file queued and waits
//! longer each time (up to 10 minutes); a refused query drops the file.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::Connection;
use serde::Serialize;
use tokio::sync::Notify;

use super::api::{genre_names, links, year_of};
use super::client::{ApiClient, ApiError};
use super::pick::{AlbumOutcome, SongPick, confidence, pick_album, pick_artist, pick_song};
use crate::store::index::LibraryIndex;
use crate::store::index::text::NamesOf;
use crate::store::musicbrainz::data::{
    self, Album, Artist, Job, LookupKind, Match, PRIORITY_FAVORITE, Song, Source,
};
use crate::store::musicbrainz::keys::{artist_key, pair_key, search_title, title_key};
use crate::store::musicbrainz::{MusicBrainzDb, MusicBrainzError};
use crate::store::userdata::unix_millis;

const FIRST_BACKOFF: Duration = Duration::from_secs(30);
const MAX_BACKOFF: Duration = Duration::from_secs(600);
/// Looked at again this often when idle, in case a wake-up was missed.
const IDLE_CHECK: Duration = Duration::from_secs(60);

#[derive(Debug, thiserror::Error)]
pub enum CrawlError {
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error(transparent)]
    Db(#[from] MusicBrainzError),
    #[error("background task failed: {0}")]
    Task(String),
}

impl CrawlError {
    fn is_transient(&self) -> bool {
        match self {
            Self::Api(err) => err.is_transient(),
            // A locked or full database: try again later.
            Self::Db(_) | Self::Task(_) => true,
        }
    }
}

/// What the crawler is doing, for the status.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CrawlerState {
    /// Working on a file now.
    pub busy: bool,
    /// That file.
    pub current: Option<String>,
    /// Files done since the server started.
    pub done: u64,
    /// The last failure, cleared by the next file done.
    pub last_error: Option<String>,
}

pub struct Crawler {
    db: Arc<MusicBrainzDb>,
    /// The library index, whose text index takes the names of each match
    /// written.
    index: Option<Arc<LibraryIndex>>,
    client: ApiClient,
    state: Mutex<CrawlerState>,
    wake: Notify,
}

impl Crawler {
    pub fn new(
        db: Arc<MusicBrainzDb>,
        index: Option<Arc<LibraryIndex>>,
        client: ApiClient,
    ) -> Self {
        Self {
            db,
            index,
            client,
            state: Mutex::new(CrawlerState::default()),
            wake: Notify::new(),
        }
    }

    pub fn state(&self) -> CrawlerState {
        self.state
            .lock()
            .map(|state| state.clone())
            .unwrap_or_default()
    }

    pub fn requests(&self) -> u64 {
        self.client.requests()
    }

    /// New jobs were queued.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    fn update(&self, change: impl FnOnce(&mut CrawlerState)) {
        if let Ok(mut state) = self.state.lock() {
            change(&mut state);
        }
    }

    /// Database work off the async workers.
    async fn db<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Connection) -> Result<T, MusicBrainzError> + Send + 'static,
    ) -> Result<T, CrawlError> {
        let db = Arc::clone(&self.db);
        tokio::task::spawn_blocking(move || work(&mut db.connect()?))
            .await
            .map_err(|err| CrawlError::Task(err.to_string()))?
            .map_err(CrawlError::from)
    }

    /// Work through the queue, forever.
    pub async fn run(self: Arc<Self>) {
        let mut backoff = FIRST_BACKOFF;
        loop {
            let next = self.db(|conn| data::next_job(conn)).await;
            let job = match next {
                Ok(Some(job)) => job,
                Ok(None) => {
                    let _ = tokio::time::timeout(IDLE_CHECK, self.wake.notified()).await;
                    continue;
                }
                Err(err) => {
                    self.update(|state| state.last_error = Some(err.to_string()));
                    tokio::time::sleep(backoff).await;
                    continue;
                }
            };
            self.update(|state| {
                state.busy = true;
                state.current = Some(job.path.clone());
            });
            let outcome = self.resolve(&job).await;
            self.update(|state| {
                state.busy = false;
                state.current = None;
            });
            match outcome {
                Ok(()) => {
                    backoff = FIRST_BACKOFF;
                    let path = job.path.clone();
                    if let Err(err) = self.db(move |conn| data::remove_job(conn, &path)).await {
                        tracing::warn!("MusicBrainz queue: {err}");
                    }
                    self.update(|state| {
                        state.done += 1;
                        state.last_error = None;
                    });
                }
                Err(err) if err.is_transient() => {
                    tracing::warn!(path = %job.path, "MusicBrainz lookup, will retry: {err}");
                    self.update(|state| state.last_error = Some(err.to_string()));
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                }
                Err(err) => {
                    tracing::warn!(path = %job.path, "MusicBrainz lookup, skipped: {err}");
                    self.update(|state| state.last_error = Some(err.to_string()));
                    let path = job.path.clone();
                    let _ = self.db(move |conn| data::remove_job(conn, &path)).await;
                }
            }
        }
    }

    /// Find what the file of `job` is and write it. Nothing is written for
    /// a file without an artist, nor when the artist isn't found.
    pub async fn resolve(&self, job: &Job) -> Result<(), CrawlError> {
        let now = unix_millis();
        // Opened and starred scores get their song's genres (a request each).
        let wants_genres = job.priority >= PRIORITY_FAVORITE;
        let path = job.path.clone();
        let existing = self.db(move |conn| data::file_match(conn, &path)).await?;
        if let Some((found, _)) = existing {
            if wants_genres && let Some(song_mbid) = found.song_mbid {
                self.fetch_song_genres(&song_mbid).await?;
            }
            return Ok(());
        }
        let Some(artist_name) = job
            .artist
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            return Ok(());
        };
        let wanted_artist = artist_key(artist_name);
        if wanted_artist.is_empty() {
            return Ok(());
        }
        let title = job
            .title
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty());
        let wanted_title = title.map(title_key).filter(|key| !key.is_empty());
        let album_name = job
            .album
            .as_deref()
            .map(str::trim)
            .filter(|album| !album.is_empty());
        let wanted_album = album_name.map(title_key).filter(|key| !key.is_empty());

        // The song: a cached answer, or a search.
        let mut picked: Option<SongPick> = None;
        let mut cached_song: Option<(Song, i64)> = None;
        if let (Some(title), Some(wanted_title)) = (title, wanted_title.as_deref()) {
            let key = pair_key(&wanted_artist, wanted_title);
            let lookup_key = key.clone();
            let asked = self
                .db(move |conn| data::lookup(conn, LookupKind::Song, &lookup_key))
                .await?;
            let mut ask = asked.as_ref().is_none_or(|hit| hit.is_stale(now));
            if let Some(mbid) = asked.as_ref().and_then(|hit| hit.result_mbid.clone()) {
                let tier = asked.as_ref().and_then(|hit| hit.score).unwrap_or(50);
                match self.db(move |conn| data::song(conn, &mbid)).await? {
                    Some(song) => cached_song = Some((song, tier)),
                    None => ask = true,
                }
            }
            if ask {
                let mut found = self
                    .client
                    .search_recordings(artist_name, &search_title(title), true)
                    .await?;
                if found.recordings.is_empty() {
                    found = self
                        .client
                        .search_recordings(artist_name, &search_title(title), false)
                        .await?;
                }
                picked = pick_song(
                    &found.recordings,
                    &wanted_artist,
                    wanted_title,
                    wanted_album.as_deref(),
                );
                let result = picked.as_ref().map(|pick| pick.recording_mbid.clone());
                let tier = picked.as_ref().map(|pick| pick.tier);
                self.db(move |conn| {
                    data::put_lookup(conn, LookupKind::Song, &key, result.as_deref(), tier, now)
                })
                .await?;
            }
        }

        // The artist: the song's, else a cached answer, else a search.
        let artist_mbid = match (&picked, &cached_song) {
            (Some(pick), _) => Some(pick.artist_mbid.clone()),
            (None, Some((song, _))) => Some(song.artist_mbid.clone()),
            (None, None) => self.find_artist(artist_name, &wanted_artist, now).await?,
        };
        let Some(artist_mbid) = artist_mbid else {
            return Ok(());
        };
        self.ensure_artist(&artist_mbid).await?;

        // The album: the file's, else the song's.
        let (album_mbid, album_outcome) = match (wanted_album.as_deref(), album_name) {
            (Some(wanted), Some(name)) => {
                match picked.as_ref().filter(|pick| pick.album_is_files) {
                    Some(pick) => (
                        pick.album.as_ref().map(|album| album.id.clone()),
                        AlbumOutcome::Exact,
                    ),
                    None => {
                        self.find_album(name, wanted, &wanted_artist, &artist_mbid, now)
                            .await?
                    }
                }
            }
            _ => (
                picked
                    .as_ref()
                    .and_then(|pick| pick.album.as_ref().map(|album| album.id.clone()))
                    .or_else(|| {
                        cached_song
                            .as_ref()
                            .and_then(|(song, _)| song.album_mbid.clone())
                    }),
                AlbumOutcome::NotGiven,
            ),
        };
        if let Some(album_mbid) = &album_mbid {
            self.ensure_album(album_mbid, &artist_mbid).await?;
        }

        // The song row, with its genres when wanted.
        let song_mbid = if let Some(pick) = &picked {
            if let Some(song_album) = pick.album.as_ref().map(|album| album.id.clone()) {
                self.ensure_album(&song_album, &artist_mbid).await?;
            }
            let genres = if wants_genres {
                Some(genre_names(
                    &self
                        .client
                        .lookup_recording(&pick.recording_mbid)
                        .await?
                        .genres,
                ))
            } else {
                None
            };
            let song = Song {
                mbid: pick.recording_mbid.clone(),
                artist_mbid: artist_mbid.clone(),
                title: pick.title.clone(),
                length_ms: pick.length_ms,
                year: pick.year,
                album_mbid: pick.album.as_ref().map(|album| album.id.clone()),
                genres,
            };
            self.db(move |conn| data::put_song(conn, &song, Source::Api, now))
                .await?;
            Some(pick.recording_mbid.clone())
        } else if let Some((song, _)) = &cached_song {
            if wants_genres && song.genres.is_none() {
                self.fetch_song_genres(&song.mbid).await?;
            }
            Some(song.mbid.clone())
        } else {
            None
        };

        let tier = picked
            .as_ref()
            .map(|pick| pick.tier)
            .or_else(|| cached_song.as_ref().map(|(_, tier)| *tier));
        let found = Match {
            artist_mbid: Some(artist_mbid),
            album_mbid,
            song_mbid,
            confidence: confidence(tier, wanted_title.is_some(), album_outcome),
        };
        let path = job.path.clone();
        let index = self.index.clone();
        self.db(move |conn| {
            if data::put_auto_match(conn, &path, &found, now)?
                && let Some(index) = index
            {
                index.follow_matches(NamesOf::Paths(&[path]));
            }
            Ok(())
        })
        .await?;
        Ok(())
    }

    /// The artist called `name` (`wanted`: its key): asked before, known
    /// from earlier lookups, or searched.
    async fn find_artist(
        &self,
        name: &str,
        wanted: &str,
        now: i64,
    ) -> Result<Option<String>, CrawlError> {
        let key = wanted.to_owned();
        let asked = self
            .db(move |conn| data::lookup(conn, LookupKind::Artist, &key))
            .await?;
        if let Some(hit) = &asked
            && !hit.is_stale(now)
        {
            return Ok(hit.result_mbid.clone());
        }
        let key = wanted.to_owned();
        let known = self
            .db(move |conn| data::artists_by_key(conn, &key))
            .await?;
        if let [only] = known.as_slice() {
            return Ok(Some(only.clone()));
        }
        let hits = self.client.search_artists(name).await?;
        let picked = pick_artist(&hits.artists, wanted);
        let key = wanted.to_owned();
        let (result, score) = match picked.clone() {
            Some((mbid, score)) => (Some(mbid), score),
            None => (None, None),
        };
        self.db(move |conn| {
            data::put_lookup(
                conn,
                LookupKind::Artist,
                &key,
                result.as_deref(),
                score,
                now,
            )
        })
        .await?;
        Ok(picked.map(|(mbid, _)| mbid))
    }

    /// The file's album `name` (`wanted`: its key) of the artist: asked
    /// before, or searched.
    async fn find_album(
        &self,
        name: &str,
        wanted: &str,
        artist_key_text: &str,
        artist_mbid: &str,
        now: i64,
    ) -> Result<(Option<String>, AlbumOutcome), CrawlError> {
        let key = pair_key(artist_key_text, wanted);
        let lookup_key = key.clone();
        let asked = self
            .db(move |conn| data::lookup(conn, LookupKind::Album, &lookup_key))
            .await?;
        if let Some(hit) = &asked
            && !hit.is_stale(now)
        {
            // The score column keeps 100 for exact, 50 for partial.
            let outcome = match (&hit.result_mbid, hit.score) {
                (None, _) => AlbumOutcome::NotFound,
                (Some(_), Some(100)) => AlbumOutcome::Exact,
                (Some(_), _) => AlbumOutcome::Partial,
            };
            return Ok((hit.result_mbid.clone(), outcome));
        }
        let hits = self
            .client
            .search_release_groups(&search_title(name), artist_mbid)
            .await?;
        let picked = pick_album(&hits.release_groups, wanted);
        let result = picked.clone();
        self.db(move |conn| {
            let (mbid, score) = match &result {
                Some((mbid, AlbumOutcome::Exact)) => (Some(mbid.as_str()), Some(100)),
                Some((mbid, _)) => (Some(mbid.as_str()), Some(50)),
                None => (None, None),
            };
            data::put_lookup(conn, LookupKind::Album, &key, mbid, score, now)
        })
        .await?;
        Ok(match picked {
            Some((mbid, outcome)) => (Some(mbid), outcome),
            None => (None, AlbumOutcome::NotFound),
        })
    }

    /// The recordings of `title` by `artist` (official releases, else any):
    /// a search asked for by hand, through the same throttle.
    pub async fn search_songs(
        &self,
        artist: &str,
        title: &str,
    ) -> Result<Vec<super::api::Recording>, CrawlError> {
        let found = self.client.search_recordings(artist, title, true).await?;
        if !found.recordings.is_empty() {
            return Ok(found.recordings);
        }
        Ok(self
            .client
            .search_recordings(artist, title, false)
            .await?
            .recordings)
    }

    /// Fetch the artist's details unless they're known.
    pub async fn ensure_artist(&self, mbid: &str) -> Result<(), CrawlError> {
        let id = mbid.to_owned();
        if self.db(move |conn| data::has_artist(conn, &id)).await? {
            return Ok(());
        }
        let found = self.client.lookup_artist(mbid).await?;
        let artist = Artist {
            mbid: found.id,
            name: found.name,
            sort_name: found.sort_name,
            artist_type: found.artist_type,
            country: found.country,
            area: found
                .area
                .map(|area| area.name)
                .filter(|name| !name.is_empty()),
            genres: genre_names(&found.genres),
            links: links(&found.relations),
            aliases: found.aliases.into_iter().map(|alias| alias.name).collect(),
        };
        let now = unix_millis();
        self.db(move |conn| data::put_artist(conn, &artist, Source::Api, now))
            .await?;
        Ok(())
    }

    /// Fetch the album's details unless they're known.
    pub async fn ensure_album(&self, mbid: &str, artist_mbid: &str) -> Result<(), CrawlError> {
        let id = mbid.to_owned();
        if self.db(move |conn| data::has_album(conn, &id)).await? {
            return Ok(());
        }
        let found = self.client.lookup_release_group(mbid).await?;
        let album = Album {
            mbid: found.id,
            artist_mbid: artist_mbid.to_owned(),
            title: found.title,
            primary_type: found.primary_type,
            year: year_of(found.first_release_date.as_deref()),
            genres: genre_names(&found.genres),
            links: links(&found.relations),
        };
        let now = unix_millis();
        self.db(move |conn| data::put_album(conn, &album, Source::Api, now))
            .await?;
        Ok(())
    }

    /// Fetch a known song's genres unless they were.
    async fn fetch_song_genres(&self, mbid: &str) -> Result<(), CrawlError> {
        let id = mbid.to_owned();
        let Some(song) = self.db(move |conn| data::song(conn, &id)).await? else {
            return Ok(());
        };
        if song.genres.is_some() {
            return Ok(());
        }
        let genres = genre_names(&self.client.lookup_recording(mbid).await?.genres);
        let updated = Song {
            genres: Some(genres),
            ..song
        };
        let now = unix_millis();
        self.db(move |conn| data::put_song(conn, &updated, Source::Api, now))
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::Router;
    use axum::extract::{Path as UrlPath, Query, State};
    use axum::http::StatusCode;
    use axum::response::{IntoResponse, Response};
    use axum::routing::get;
    use serde_json::Value;

    use super::*;
    use crate::service::musicbrainz::api::tests::{
        ARTIST, ARTIST_SEARCH, RECORDING, RECORDING_SEARCH, RELEASE_GROUP, RELEASE_GROUP_SEARCH,
    };
    use crate::service::musicbrainz::client::ClientConfig;
    use crate::store::musicbrainz::data::{PRIORITY_OPENED, PRIORITY_SEARCH};

    const QUEEN: &str = "0383dadf-2a4e-4d10-a46a-e9e041da8eb3";
    const INNUENDO_RECORDING: &str = "d51f5429-daee-4e7f-9717-4e47bf929552";
    const INNUENDO_ALBUM: &str = "daf57856-a734-3441-b0fd-26aa5f28ca64";
    const GNR: &str = "eeb1195b-f213-4ce1-b28c-8565211f8e43";

    /// A fake MusicBrainz answering from the saved answers: requests
    /// counted, the first `busy` ones answered 503.
    #[derive(Default)]
    struct Fake {
        requests: AtomicUsize,
        busy: AtomicUsize,
        paths: Mutex<Vec<String>>,
    }

    type Shared = Arc<Fake>;

    fn json(text: &str) -> Response {
        ([("content-type", "application/json")], text.to_owned()).into_response()
    }

    /// A lookup answer with the asked id (one saved answer serves all).
    fn with_id(text: &str, id: &str) -> Response {
        let mut value: Value = serde_json::from_str(text).unwrap_or_default();
        value["id"] = Value::String(id.to_owned());
        json(&value.to_string())
    }

    fn count(fake: &Fake, path: String) -> Option<Response> {
        fake.requests.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut paths) = fake.paths.lock() {
            paths.push(path);
        }
        let busy = fake.busy.load(Ordering::SeqCst);
        if busy > 0 {
            fake.busy.store(busy - 1, Ordering::SeqCst);
            return Some(
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    [("retry-after", "0")],
                    "busy",
                )
                    .into_response(),
            );
        }
        None
    }

    async fn search(
        State(fake): State<Shared>,
        UrlPath(entity): UrlPath<String>,
        Query(query): Query<HashMap<String, String>>,
    ) -> Response {
        if let Some(busy) = count(&fake, entity.clone()) {
            return busy;
        }
        let text = query.get("query").cloned().unwrap_or_default();
        match entity.as_str() {
            "recording" if text.contains("\"Innuendo\"") && text.contains("\"Queen\"") => {
                json(RECORDING_SEARCH)
            }
            "recording" => json(r#"{"recordings": []}"#),
            "artist" if text.contains("Queen") => json(&format!(
                r#"{{"artists": [{{"id": "{QUEEN}", "name": "Queen", "sort-name": "Queen", "score": 100}}]}}"#
            )),
            "artist" => json(ARTIST_SEARCH),
            "release-group" => json(RELEASE_GROUP_SEARCH),
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    }

    async fn lookup(
        State(fake): State<Shared>,
        UrlPath((entity, id)): UrlPath<(String, String)>,
    ) -> Response {
        if let Some(busy) = count(&fake, format!("{entity}/{id}")) {
            return busy;
        }
        match entity.as_str() {
            "recording" => with_id(RECORDING, &id),
            "artist" => with_id(ARTIST, &id),
            "release-group" => with_id(RELEASE_GROUP, &id),
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    }

    struct Setup {
        crawler: Crawler,
        fake: Shared,
        _dir: tempfile::TempDir,
    }

    async fn setup() -> Setup {
        let fake = Shared::default();
        let app = Router::new()
            .route("/ws/2/{entity}", get(search))
            .route("/ws/2/{entity}/{id}", get(lookup))
            .with_state(Arc::clone(&fake));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        let client = ApiClient::new(ClientConfig {
            base: format!("http://{address}/ws/2"),
            interval: Duration::ZERO,
            busy_tries: 3,
            busy_pause: Duration::from_millis(1),
            timeout: Duration::from_secs(5),
        })
        .expect("client");
        let dir = tempfile::tempdir().expect("temp dir");
        let db = MusicBrainzDb::open(&dir.path().join("musicbrainz.db")).expect("database");
        Setup {
            crawler: Crawler::new(Arc::new(db), None, client),
            fake,
            _dir: dir,
        }
    }

    fn job(
        path: &str,
        priority: i64,
        artist: &str,
        album: Option<&str>,
        title: Option<&str>,
    ) -> Job {
        Job {
            path: path.to_owned(),
            priority,
            artist: Some(artist.to_owned()),
            album: album.map(str::to_owned),
            title: title.map(str::to_owned),
        }
    }

    impl Setup {
        fn requests(&self) -> usize {
            self.fake.requests.load(Ordering::SeqCst)
        }

        fn conn(&self) -> Connection {
            self.crawler.db.connect().expect("connection")
        }

        fn found(&self, path: &str) -> Option<Match> {
            data::file_match(&self.conn(), path)
                .expect("query")
                .map(|(found, _)| found)
        }
    }

    #[tokio::test]
    async fn a_file_gets_its_artist_album_and_song() -> Result<(), CrawlError> {
        let setup = setup().await;
        let first = job(
            "/m/innuendo.gp5",
            PRIORITY_SEARCH,
            "Queen",
            None,
            Some("Innuendo"),
        );
        setup.crawler.resolve(&first).await?;
        assert_eq!(
            setup.found("/m/innuendo.gp5"),
            Some(Match {
                artist_mbid: Some(QUEEN.to_owned()),
                album_mbid: Some(INNUENDO_ALBUM.to_owned()),
                song_mbid: Some(INNUENDO_RECORDING.to_owned()),
                confidence: 90,
            })
        );
        // A search, the artist, the album: no recording lookup for a search page.
        assert_eq!(setup.requests(), 3);
        let conn = setup.conn();
        let song = data::song(&conn, INNUENDO_RECORDING)?.expect("song");
        assert_eq!(
            (song.year, song.length_ms, song.genres),
            (Some(1991), Some(392_000), None)
        );
        let (artist_type, country): (String, String) = conn
            .query_row(
                "SELECT type, country FROM mb_artist WHERE mbid = ?1",
                [QUEEN],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(MusicBrainzError::from)?;
        assert_eq!((artist_type.as_str(), country.as_str()), ("Group", "GB"));
        let year: i64 = conn
            .query_row(
                "SELECT year FROM mb_album WHERE mbid = ?1",
                [INNUENDO_ALBUM],
                |row| row.get(0),
            )
            .map_err(MusicBrainzError::from)?;
        assert_eq!(year, 1991);

        // Another file of the same song: all from the cache.
        let second = job(
            "/m/innuendo-2.gp4",
            PRIORITY_SEARCH,
            "QUEEN",
            None,
            Some("Innuendo (Live)"),
        );
        setup.crawler.resolve(&second).await?;
        assert_eq!(setup.requests(), 3);
        assert_eq!(
            setup
                .found("/m/innuendo-2.gp4")
                .and_then(|found| found.song_mbid)
                .as_deref(),
            Some(INNUENDO_RECORDING)
        );
        Ok(())
    }

    #[tokio::test]
    async fn opened_scores_get_their_song_genres_once() -> Result<(), CrawlError> {
        let setup = setup().await;
        setup
            .crawler
            .resolve(&job(
                "/m/a.gp5",
                PRIORITY_SEARCH,
                "Queen",
                None,
                Some("Innuendo"),
            ))
            .await?;
        assert_eq!(setup.requests(), 3);
        // Opened later: matched already, only the genres are fetched.
        setup
            .crawler
            .resolve(&job(
                "/m/a.gp5",
                PRIORITY_OPENED,
                "Queen",
                None,
                Some("Innuendo"),
            ))
            .await?;
        assert_eq!(setup.requests(), 4);
        let genres = data::song(&setup.conn(), INNUENDO_RECORDING)?.and_then(|song| song.genres);
        assert_eq!(
            genres,
            Some(vec![]),
            "fetched, and empty like most recordings"
        );
        setup
            .crawler
            .resolve(&job(
                "/m/a.gp5",
                PRIORITY_OPENED,
                "Queen",
                None,
                Some("Innuendo"),
            ))
            .await?;
        assert_eq!(setup.requests(), 4, "not twice");
        Ok(())
    }

    #[tokio::test]
    async fn the_files_album_raises_the_confidence() -> Result<(), CrawlError> {
        let setup = setup().await;
        setup
            .crawler
            .resolve(&job(
                "/m/a.gp5",
                PRIORITY_SEARCH,
                "Queen",
                Some("Innuendo"),
                Some("Innuendo"),
            ))
            .await?;
        assert_eq!(
            setup.found("/m/a.gp5").map(|found| found.confidence),
            Some(100)
        );
        // An album no release of the song is: searched among the artist's.
        setup
            .crawler
            .resolve(&job(
                "/m/b.gp5",
                PRIORITY_SEARCH,
                "Queen",
                Some("Five Live"),
                Some("Innuendo"),
            ))
            .await?;
        let found = setup.found("/m/b.gp5").expect("match");
        assert_eq!(
            found.confidence, 90,
            "a partial album title doesn't move it"
        );
        assert_eq!(
            found.album_mbid.as_deref(),
            Some("7df1011d-90ef-4fda-aafe-bbb0c85e4087")
        );
        Ok(())
    }

    #[tokio::test]
    async fn an_artist_alone_is_matched_without_a_title() -> Result<(), CrawlError> {
        let setup = setup().await;
        setup
            .crawler
            .resolve(&job(
                "/m/a.gp5",
                PRIORITY_SEARCH,
                "Guns N Roses",
                None,
                None,
            ))
            .await?;
        let found = setup.found("/m/a.gp5").expect("match");
        assert_eq!(
            (
                found.artist_mbid.as_deref(),
                found.song_mbid,
                found.confidence
            ),
            (Some(GNR), None, 75)
        );
        Ok(())
    }

    #[tokio::test]
    async fn nothing_is_guessed_and_no_question_is_asked_twice() -> Result<(), CrawlError> {
        let setup = setup().await;
        let nobody = job(
            "/m/a.gp5",
            PRIORITY_SEARCH,
            "Nobody Known",
            None,
            Some("Some Song"),
        );
        setup.crawler.resolve(&nobody).await?;
        assert_eq!(setup.found("/m/a.gp5"), None);
        let asked = setup.requests();
        assert_eq!(asked, 3, "the song twice (official, then any), the artist");
        setup
            .crawler
            .resolve(&job(
                "/m/b.gp5",
                PRIORITY_SEARCH,
                "Nobody Known",
                None,
                Some("Some Song"),
            ))
            .await?;
        assert_eq!(setup.requests(), asked, "the no-matches are remembered");
        // No artist at all: nothing asked.
        let nameless = Job {
            artist: None,
            ..nobody
        };
        setup.crawler.resolve(&nameless).await?;
        assert_eq!(setup.requests(), asked);
        Ok(())
    }

    #[tokio::test]
    async fn a_choice_by_hand_is_left_alone() -> Result<(), CrawlError> {
        let setup = setup().await;
        setup
            .conn()
            .execute(
                "INSERT INTO file_match (path, artist_mbid, confidence, chosen_by, matched_at) VALUES ('/m/a.gp5', 'mine', 100, 'user', 1)",
                [],
            )
            .map_err(MusicBrainzError::from)?;
        setup
            .crawler
            .resolve(&job(
                "/m/a.gp5",
                PRIORITY_SEARCH,
                "Queen",
                None,
                Some("Innuendo"),
            ))
            .await?;
        assert_eq!(setup.requests(), 0);
        assert_eq!(
            setup
                .found("/m/a.gp5")
                .and_then(|found| found.artist_mbid)
                .as_deref(),
            Some("mine")
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_busy_musicbrainz_is_asked_again() -> Result<(), CrawlError> {
        let setup = setup().await;
        setup.fake.busy.store(2, Ordering::SeqCst);
        setup
            .crawler
            .resolve(&job(
                "/m/a.gp5",
                PRIORITY_SEARCH,
                "Queen",
                None,
                Some("Innuendo"),
            ))
            .await?;
        assert_eq!(setup.requests(), 5, "two 503s, then the three requests");
        assert!(setup.found("/m/a.gp5").is_some());

        // Busy for longer than the tries: a transient error, nothing written.
        setup.fake.busy.store(10, Ordering::SeqCst);
        let failed = setup
            .crawler
            .resolve(&job(
                "/m/b.gp5",
                PRIORITY_SEARCH,
                "Nobody",
                None,
                Some("Song"),
            ))
            .await;
        assert!(
            matches!(&failed, Err(err) if err.is_transient()),
            "{failed:?}"
        );
        assert_eq!(setup.found("/m/b.gp5"), None);
        Ok(())
    }

    #[tokio::test]
    async fn the_loop_works_through_the_queue() -> Result<(), CrawlError> {
        let setup = setup().await;
        let crawler = Arc::new(setup.crawler);
        let jobs = [
            job("/m/a.gp5", PRIORITY_SEARCH, "Queen", None, Some("Innuendo")),
            job("/m/b.gp5", PRIORITY_OPENED, "Queen", None, Some("Innuendo")),
        ];
        data::enqueue(&mut crawler.db.connect()?, &jobs, 1)?;
        tokio::spawn(Arc::clone(&crawler).run());
        for _ in 0..200 {
            if crawler.state().done == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let state = crawler.state();
        assert_eq!((state.done, state.busy, state.last_error), (2, false, None));
        assert_eq!(data::next_job(&crawler.db.connect()?)?, None);
        // The opened one first: its genres were fetched.
        let genres =
            data::song(&crawler.db.connect()?, INNUENDO_RECORDING)?.and_then(|song| song.genres);
        assert!(genres.is_some());
        assert_eq!(
            setup
                .fake
                .paths
                .lock()
                .map(|paths| paths.first().cloned())
                .ok()
                .flatten()
                .as_deref(),
            Some("recording")
        );
        Ok(())
    }
}
