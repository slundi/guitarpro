//! The import: read `LATEST`, then stream `artist.tar.xz`,
//! `release-group.tar.xz` and `release.tar.xz` of that dump into staging
//! (each checked against `SHA256SUMS`, its xz blocks checked first), swap
//! them in, and match the library's files from what's now known — no
//! request to the MusicBrainz API.
//!
//! An interrupted download restarts its pass (a few tries); a checksum
//! mismatch or a refused archive stops the import, the passes already done
//! kept for the next try of the same dump.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::Connection;
use serde::Serialize;

use super::entities::{
    DumpRelease, DumpReleaseGroup, KeptArtists, Library, keep_album, keep_artist, keep_release,
};
use super::stream::{Progress, StreamError, hex, read_lines};
use super::xz_index::{FOOTER_LEN, index_len, summary};
use crate::service::musicbrainz::api::ArtistLookup;
use crate::service::musicbrainz::client::streaming_client;
use crate::service::musicbrainz::pick::{AlbumOutcome, confidence};
use crate::store::index::LibraryIndex;
use crate::store::index::store::{LibraryEntry, library_entries};
use crate::store::index::text::NamesOf;
use crate::store::musicbrainz::data::{self, Match};
use crate::store::musicbrainz::keys::{artist_key, title_key};
use crate::store::musicbrainz::stage::{self, Pass};
use crate::store::musicbrainz::{MusicBrainzDb, MusicBrainzError};
use crate::store::userdata::unix_millis;

pub const DUMP_BASE: &str = "https://data.metabrainz.org/pub/musicbrainz/data/json-dumps";
/// Blocks bigger than this are refused (`lzma-rs` holds one in memory);
/// the dumps' are 24 MiB.
pub const MAX_BLOCK: u64 = 256 * 1024 * 1024;
/// Staged rows are committed this often (lines).
const BATCH: u64 = 5_000;

#[derive(Debug, Clone)]
pub struct DumpConfig {
    /// The `json-dumps` folder, without the trailing slash.
    pub base: String,
    pub max_block: u64,
    /// Tries of a pass cut by the network.
    pub tries: u32,
    pub retry_pause: Duration,
}

impl Default for DumpConfig {
    fn default() -> Self {
        Self {
            base: DUMP_BASE.to_owned(),
            max_block: MAX_BLOCK,
            tries: 3,
            retry_pause: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("download: {0}")]
    Network(String),
    #[error("{0}")]
    Refused(String),
    #[error("{file} doesn't match its SHA-256 in SHA256SUMS")]
    Checksum { file: String },
    #[error(transparent)]
    Stream(StreamError),
    #[error(transparent)]
    Db(#[from] MusicBrainzError),
    #[error("library index: {0}")]
    Index(String),
    #[error("background task failed: {0}")]
    Task(String),
}

impl ImportError {
    /// The network: worth another try of the pass.
    fn is_transient(&self) -> bool {
        matches!(
            self,
            Self::Network(_) | Self::Stream(StreamError::Network(_))
        )
    }
}

impl From<StreamError> for ImportError {
    fn from(err: StreamError) -> Self {
        Self::Stream(err)
    }
}

/// Where an import is, for the status.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ImportStatus {
    pub running: bool,
    /// The dump being (or last) imported.
    pub folder: Option<String>,
    /// "artist", "release-group", "release", then "matching".
    pub pass: Option<String>,
    /// 1 to 3 (4: matching).
    pub step: u8,
    /// Compressed bytes received, of `size`.
    pub received: u64,
    pub size: Option<u64>,
    /// Decompressed bytes read, of `decoded_size` (from the xz index).
    pub decoded: u64,
    pub decoded_size: Option<u64>,
    pub lines: u64,
    /// Rows kept by this pass.
    pub kept: u64,
    /// How the last import ended.
    pub outcome: Option<String>,
    pub error: Option<String>,
    /// The newest dump on data.metabrainz.org, when known.
    pub latest: Option<String>,
}

pub struct Importer {
    db: Arc<MusicBrainzDb>,
    index: Option<Arc<LibraryIndex>>,
    root: PathBuf,
    config: DumpConfig,
    http: reqwest::Client,
    running: AtomicBool,
    status: Mutex<ImportStatus>,
    progress: Mutex<Arc<Progress>>,
    kept: Arc<AtomicU64>,
    /// When `latest` was last asked (milliseconds), to ask at most hourly.
    latest_asked: AtomicU64,
}

/// A dump folder's name: digits and dashes only (it goes in URLs).
fn is_folder(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
}

/// `SHA256SUMS`: "<hex> *<file>" per line, by file.
fn checksums(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (sum, file) = line.split_once(char::is_whitespace)?;
            Some((
                file.trim().trim_start_matches('*').to_owned(),
                sum.trim().to_lowercase(),
            ))
        })
        .collect()
}

impl Importer {
    pub fn new(
        db: Arc<MusicBrainzDb>,
        index: Option<Arc<LibraryIndex>>,
        root: PathBuf,
        config: DumpConfig,
    ) -> Result<Self, ImportError> {
        Ok(Self {
            http: streaming_client().map_err(|err| ImportError::Network(err.to_string()))?,
            db,
            index,
            root,
            config,
            running: AtomicBool::new(false),
            status: Mutex::new(ImportStatus::default()),
            progress: Mutex::new(Arc::default()),
            kept: Arc::default(),
            latest_asked: AtomicU64::new(0),
        })
    }

    pub fn has_index(&self) -> bool {
        self.index.is_some()
    }

    /// The status, with the running pass's counters.
    pub fn status(self: &Arc<Self>) -> ImportStatus {
        self.refresh_latest();
        let mut status = self
            .status
            .lock()
            .map(|status| status.clone())
            .unwrap_or_default();
        if status.running {
            if let Ok(progress) = self.progress.lock() {
                status.received = progress.received.load(Ordering::Relaxed);
                status.decoded = progress.decoded.load(Ordering::Relaxed);
                status.lines = progress.lines.load(Ordering::Relaxed);
            }
            status.kept = self.kept.load(Ordering::Relaxed);
        }
        status
    }

    fn update(&self, change: impl FnOnce(&mut ImportStatus)) {
        if let Ok(mut status) = self.status.lock() {
            change(&mut status);
        }
    }

    /// Ask which dump is the newest, at most hourly, in the background.
    fn refresh_latest(self: &Arc<Self>) {
        let now = u64::try_from(unix_millis()).unwrap_or(0);
        let asked = self.latest_asked.load(Ordering::Relaxed);
        if now.saturating_sub(asked) < 3_600_000
            || self
                .latest_asked
                .compare_exchange(asked, now, Ordering::Relaxed, Ordering::Relaxed)
                .is_err()
        {
            return;
        }
        let importer = Arc::clone(self);
        tokio::spawn(async move {
            match importer.latest().await {
                Ok(latest) => importer.update(|status| status.latest = Some(latest)),
                Err(err) => tracing::debug!("asking for the latest MusicBrainz dump: {err}"),
            }
        });
    }

    /// Start an import in the background; `false` when one is running.
    pub fn start(self: &Arc<Self>) -> bool {
        if self
            .running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        self.update(|status| {
            status.running = true;
            status.error = None;
            status.outcome = None;
        });
        let importer = Arc::clone(self);
        tokio::spawn(async move {
            let ended = importer.import().await;
            match &ended {
                Ok(outcome) => tracing::info!("MusicBrainz dump: {outcome}"),
                Err(err) => tracing::warn!("MusicBrainz dump import failed: {err}"),
            }
            importer.update(|status| {
                status.running = false;
                status.pass = None;
                status.step = 0;
                match ended {
                    Ok(outcome) => status.outcome = Some(outcome),
                    Err(err) => status.error = Some(err.to_string()),
                }
            });
            importer.running.store(false, Ordering::Release);
        });
        true
    }

    async fn db<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Connection) -> Result<T, MusicBrainzError> + Send + 'static,
    ) -> Result<T, ImportError> {
        let db = Arc::clone(&self.db);
        tokio::task::spawn_blocking(move || work(&mut db.connect()?))
            .await
            .map_err(|err| ImportError::Task(err.to_string()))?
            .map_err(ImportError::from)
    }

    async fn text(&self, url: &str) -> Result<String, ImportError> {
        let response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|err| ImportError::Network(err.to_string()))?;
        if !response.status().is_success() {
            return Err(ImportError::Network(format!(
                "{url}: {}",
                response.status()
            )));
        }
        response
            .text()
            .await
            .map_err(|err| ImportError::Network(err.to_string()))
    }

    /// The newest dump's folder (`LATEST`).
    pub async fn latest(&self) -> Result<String, ImportError> {
        let latest = self.text(&format!("{}/LATEST", self.config.base)).await?;
        let folder = latest.trim().to_owned();
        if !is_folder(&folder) {
            return Err(ImportError::Refused(format!(
                "unexpected LATEST: {folder:?}"
            )));
        }
        Ok(folder)
    }

    /// The file's last `count` bytes.
    async fn tail(&self, url: &str, count: usize) -> Result<Vec<u8>, ImportError> {
        let response = self
            .http
            .get(url)
            .header(reqwest::header::RANGE, format!("bytes=-{count}"))
            .send()
            .await
            .map_err(|err| ImportError::Network(err.to_string()))?;
        if response.status().as_u16() != 206 {
            return Err(ImportError::Refused(format!(
                "{url}: no range request ({})",
                response.status()
            )));
        }
        Ok(response
            .bytes()
            .await
            .map_err(|err| ImportError::Network(err.to_string()))?
            .to_vec())
    }

    async fn import(&self) -> Result<String, ImportError> {
        let folder = self.latest().await?;
        self.update(|status| {
            status.folder = Some(folder.clone());
            status.latest = Some(folder.clone());
        });
        if self
            .db(|conn| stage::imported_folder(conn))
            .await?
            .as_deref()
            == Some(folder.as_str())
        {
            return Ok(format!("dump {folder} already imported"));
        }
        let sums = checksums(
            &self
                .text(&format!("{}/{folder}/SHA256SUMS", self.config.base))
                .await?,
        );
        let entries = self.library_entries().await?;
        let library = Library::from_files(
            entries
                .iter()
                .map(|entry| (entry.artist.as_str(), entry.title.as_str())),
        );
        let library = Arc::new(library);
        let begun = folder.clone();
        let done = self.db(move |conn| stage::begin(conn, &begun)).await?;
        let mut kept = KeptArtists::new();
        if done.contains(&Pass::Artist) {
            let staged = self.db(|conn| stage::artist_keys(conn)).await?;
            for (mbid, key) in staged {
                if library.artists.contains(&key) {
                    kept.entry(mbid).or_default().push(key);
                }
            }
        }
        for (step, pass) in (1_u8..).zip(Pass::ALL) {
            if done.contains(&pass) {
                continue;
            }
            let file = format!("{}.tar.xz", pass.entity());
            let expected = sums
                .get(&file)
                .cloned()
                .ok_or_else(|| ImportError::Refused(format!("{file} isn't in SHA256SUMS")))?;
            let mut attempt = 1;
            loop {
                let outcome = self
                    .run_pass(
                        pass,
                        step,
                        &folder,
                        &file,
                        &expected,
                        Arc::clone(&library),
                        kept.clone(),
                    )
                    .await;
                match outcome {
                    Ok(found) => {
                        kept = found;
                        break;
                    }
                    Err(err) => {
                        self.db(move |conn| stage::clear(conn, Some(pass))).await?;
                        if err.is_transient() && attempt < self.config.tries {
                            tracing::warn!(%file, attempt, "MusicBrainz dump pass cut, starting it again: {err}");
                            attempt += 1;
                            tokio::time::sleep(self.config.retry_pause).await;
                            continue;
                        }
                        return Err(err);
                    }
                }
            }
            self.db(move |conn| stage::pass_done(conn, pass)).await?;
        }
        self.update(|status| {
            status.pass = Some("matching".to_owned());
            status.step = 4;
            status.size = None;
            status.decoded_size = None;
        });
        let imported = folder.clone();
        let now = unix_millis();
        let swapped = self
            .db(move |conn| stage::swap_in(conn, &imported, now))
            .await?;
        let matched = self
            .db(move |conn| match_locally(conn, &entries, now))
            .await?;
        // Names changed and files were matched: the text index follows.
        if let Some(index) = self.index.clone() {
            let refreshed =
                tokio::task::spawn_blocking(move || index.follow_matches(NamesOf::All)).await;
            if let Err(err) = refreshed {
                tracing::warn!("the search index didn't follow the dump import: {err}");
            }
        }
        Ok(format!(
            "dump {folder} imported: {} artists, {} albums, {} songs; {matched} files matched",
            swapped.artists, swapped.albums, swapped.songs
        ))
    }

    async fn library_entries(&self) -> Result<Vec<LibraryEntry>, ImportError> {
        let index = self.index.clone().ok_or_else(|| {
            ImportError::Index("disabled (--no-index): nothing to import for".to_owned())
        })?;
        let root = self.root.clone();
        tokio::task::spawn_blocking(move || {
            index
                .connect()
                .and_then(|conn| library_entries(&conn, &root))
                .map_err(|err| ImportError::Index(err.to_string()))
        })
        .await
        .map_err(|err| ImportError::Task(err.to_string()))?
    }

    /// Stream one file into staging; the artists kept so far (more after
    /// the artist pass).
    #[allow(clippy::too_many_arguments)]
    async fn run_pass(
        &self,
        pass: Pass,
        step: u8,
        folder: &str,
        file: &str,
        expected: &str,
        library: Arc<Library>,
        kept: KeptArtists,
    ) -> Result<KeptArtists, ImportError> {
        let url = format!("{}/{folder}/{file}", self.config.base);
        let progress = Arc::new(Progress::default());
        if let Ok(mut current) = self.progress.lock() {
            *current = Arc::clone(&progress);
        }
        self.kept.store(0, Ordering::Relaxed);
        self.update(|status| {
            status.pass = Some(pass.entity().to_owned());
            status.step = step;
            status.size = None;
            status.decoded_size = None;
        });

        // The blocks, from the file's end, before anything is decoded.
        let footer = self.tail(&url, FOOTER_LEN).await?;
        let length =
            index_len(&footer).map_err(|err| ImportError::Refused(format!("{file}: {err}")))?;
        let blocks = summary(&self.tail(&url, length + FOOTER_LEN).await?)
            .map_err(|err| ImportError::Refused(format!("{file}: {err}")))?;
        if blocks.largest > self.config.max_block {
            return Err(ImportError::Refused(format!(
                "{file} has an xz block of {} MiB (at most {} MiB can be streamed)",
                blocks.largest >> 20,
                self.config.max_block >> 20
            )));
        }
        self.update(|status| status.decoded_size = Some(blocks.total));

        let response = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|err| ImportError::Network(err.to_string()))?;
        if !response.status().is_success() {
            return Err(ImportError::Network(format!(
                "{file}: {}",
                response.status()
            )));
        }
        let size = response.content_length();
        self.update(|status| status.size = size);
        let (sender, chunks) = tokio::sync::mpsc::channel(8);
        let forward = tokio::spawn(async move {
            use futures_util::StreamExt;
            let mut body = response.bytes_stream();
            while let Some(chunk) = body.next().await {
                let chunk = chunk.map_err(|err| err.to_string());
                let failed = chunk.is_err();
                if sender.send(chunk).await.is_err() || failed {
                    break;
                }
            }
        });

        let db = Arc::clone(&self.db);
        let kept_count = Arc::clone(&self.kept);
        let entity = pass.entity();
        let pass_progress = Arc::clone(&progress);
        let streamed =
            tokio::task::spawn_blocking(move || -> Result<([u8; 32], KeptArtists), ImportError> {
                let conn = db.connect()?;
                conn.execute_batch("BEGIN")
                    .map_err(MusicBrainzError::from)?;
                let mut kept = kept;
                let mut since_commit = 0_u64;
                let digest = read_lines(chunks, entity, pass_progress, |line| {
                    let written = stage_line(&conn, pass, line, &library, &mut kept)
                        .map_err(|err| err.to_string())?;
                    kept_count.fetch_add(written, Ordering::Relaxed);
                    since_commit += 1;
                    if since_commit >= BATCH {
                        since_commit = 0;
                        conn.execute_batch("COMMIT; BEGIN")
                            .map_err(|err| err.to_string())?;
                    }
                    Ok(())
                })?;
                conn.execute_batch("COMMIT")
                    .map_err(MusicBrainzError::from)?;
                Ok((digest, kept))
            })
            .await
            .map_err(|err| ImportError::Task(err.to_string()))?;
        forward.abort();
        let (digest, kept) = streamed?;
        if hex(&digest) != expected {
            return Err(ImportError::Checksum {
                file: file.to_owned(),
            });
        }
        Ok(kept)
    }
}

/// Stage what one line brings; how many rows.
fn stage_line(
    conn: &Connection,
    pass: Pass,
    line: &str,
    library: &Library,
    kept: &mut KeptArtists,
) -> Result<u64, MusicBrainzError> {
    // A line that doesn't parse is skipped (the dumps' schema may grow).
    match pass {
        Pass::Artist => {
            let Ok(artist) = serde_json::from_str::<ArtistLookup>(line) else {
                return Ok(0);
            };
            let Some((found, keys)) = keep_artist(artist, library) else {
                return Ok(0);
            };
            stage::artist(conn, &found)?;
            kept.insert(found.mbid, keys);
            Ok(1)
        }
        Pass::ReleaseGroup => {
            let Ok(group) = serde_json::from_str::<DumpReleaseGroup>(line) else {
                return Ok(0);
            };
            let Some(album) = keep_album(group, kept) else {
                return Ok(0);
            };
            stage::album(conn, &album)?;
            Ok(1)
        }
        Pass::Release => {
            let Ok(release) = serde_json::from_str::<DumpRelease>(line) else {
                return Ok(0);
            };
            let finds = keep_release(release, kept, library);
            for song in &finds.songs {
                stage::song(conn, song)?;
            }
            if let Some((album, release)) = &finds.cover {
                stage::cover_release(conn, album, release)?;
            }
            Ok(finds.songs.len() as u64)
        }
    }
}

/// Match the library's unmatched files from the database alone: the
/// artist by name (among namesakes, the one with the song, else the one
/// with most albums), the song by title, the album by title else the
/// song's. How many were matched.
pub fn match_locally(
    conn: &mut Connection,
    entries: &[LibraryEntry],
    now: i64,
) -> Result<usize, MusicBrainzError> {
    let paths: Vec<&str> = entries.iter().map(|entry| entry.path.as_str()).collect();
    let matched = data::matched_paths(conn, &paths)?;
    let tx = conn.transaction()?;
    let mut count = 0;
    for entry in entries
        .iter()
        .filter(|entry| !matched.contains(&entry.path))
    {
        let wanted_artist = artist_key(&entry.artist);
        if wanted_artist.is_empty() {
            continue;
        }
        let namesakes = data::artists_by_key(&tx, &wanted_artist)?;
        if namesakes.is_empty() {
            continue;
        }
        let wanted_title = title_key(&entry.title);
        let song = if wanted_title.is_empty() {
            None
        } else {
            data::song_by_title(&tx, &namesakes, &wanted_title)?
        };
        let artist = match (&song, namesakes.as_slice()) {
            (Some((_, artist, _)), _) => artist.clone(),
            (None, [only]) => only.clone(),
            (None, _) => match data::artist_with_most_albums(&tx, &namesakes)? {
                Some(artist) => artist,
                None => continue,
            },
        };
        let wanted_album = entry
            .album
            .as_deref()
            .map(title_key)
            .filter(|key| !key.is_empty());
        let song_album = song.as_ref().and_then(|(_, _, album)| album.clone());
        let (album, outcome) = match wanted_album {
            Some(wanted) => match data::album_by_title(&tx, &artist, &wanted)? {
                Some(album) => (Some(album), AlbumOutcome::Exact),
                None => (song_album, AlbumOutcome::NotFound),
            },
            None => (song_album, AlbumOutcome::NotGiven),
        };
        let found = Match {
            artist_mbid: Some(artist),
            album_mbid: album,
            confidence: confidence(song.as_ref().map(|_| 90), !wanted_title.is_empty(), outcome),
            song_mbid: song.map(|(mbid, _, _)| mbid),
        };
        if data::put_auto_match(&tx, &entry.path, &found, now)? {
            count += 1;
        }
    }
    tx.commit()?;
    Ok(count)
}
