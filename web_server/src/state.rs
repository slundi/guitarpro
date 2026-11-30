use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use bytes::Bytes;
use guitarpro::Song;
use guitarpro::convert::legacy::loaded_score_to_legacy_song;
use guitarpro::convert::mscz::mscx_to_loaded_score;
use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::io::mscz::read_mscz_bytes;
use guitarpro::model::mscz::MsczFile;
use guitarpro::model::optimized::LoadedScore;
use tokio::sync::{RwLock, Semaphore};
use uuid::Uuid;

use crate::library::LibraryIndex;
use crate::soundfont::SoundFont;
use crate::userdata::UserLibrary;

/// Legacy per-file cap for GP3/GP4/GP5/GP/GPX inputs.
pub const MAX_FILE_SIZE: usize = 16 * 1024 * 1024; // 16 MB
/// MSCZ archives bundle thumbnails and (optionally) soundfont overrides, so
/// they need a larger cap than GP inputs.
pub const MAX_MSCZ_FILE_SIZE: usize = 32 * 1024 * 1024; // 32 MB
pub const SUPPORTED_EXTENSIONS: &[&str] = &["gp3", "gp4", "gp5", "gp", "gpx", "mscz"];

/// Return the byte cap for a given lowercase extension. Unknown extensions
/// fall back to the smaller [`MAX_FILE_SIZE`] to stay conservative.
pub fn max_size_for(ext: &str) -> usize {
    if ext.eq_ignore_ascii_case("mscz") {
        MAX_MSCZ_FILE_SIZE
    } else {
        MAX_FILE_SIZE
    }
}

/// Upper bound on concurrently retained sessions. Each session holds the raw
/// bytes (≤16 MB) plus the parsed model, so an unbounded map lets a client
/// exhaust memory well before the inactivity sweep fires. When full, the least
/// recently accessed session is evicted to make room.
pub const MAX_SESSIONS: usize = 64;

const SESSION_TIMEOUT: Duration = Duration::from_secs(3600); // 1 hour inactivity
const SWEEP_INTERVAL: Duration = Duration::from_secs(300); // check every 5 minutes

pub struct LoadedFile {
    /// The file as uploaded or read (`Bytes`: handing it out is a refcount
    /// bump, not a copy).
    pub bytes: Bytes,
    pub song: Song,
    pub score: LoadedScore,
    pub file_name: String,
    pub ext: String,
    /// The Guitar Pro version the song was read from; `None` for one from
    /// another format (set by whoever builds the session, which knows).
    gp_version: Option<(u8, u8, u8)>,
    /// Preserved MSCZ thumbnail (embedded PNG), if the source was `.mscz`
    /// and the archive contained one. Enables `GET /api/score/:id/thumbnail`
    /// without re-reading the archive.
    pub thumbnail: Option<Bytes>,
    /// Where the file was opened from on disk (canonical); `None` for an
    /// upload. Lets the open score be starred.
    pub source_path: Option<std::path::PathBuf>,
    /// Interior-mutable so read-only handlers can refresh it under a shared
    /// read lock instead of taking the global write lock for the whole request.
    last_accessed: Mutex<Instant>,
}

impl LoadedFile {
    pub fn new(
        bytes: impl Into<Bytes>,
        song: Song,
        score: LoadedScore,
        file_name: String,
        ext: String,
        gp_version: Option<(u8, u8, u8)>,
    ) -> Self {
        Self {
            bytes: bytes.into(),
            song,
            score,
            file_name,
            ext,
            gp_version,
            thumbnail: None,
            source_path: None,
            last_accessed: Mutex::new(Instant::now()),
        }
    }

    /// Record where on disk the session's file was opened from.
    #[must_use]
    pub fn with_source_path(mut self, path: std::path::PathBuf) -> Self {
        self.source_path = Some(path);
        self
    }

    /// The Guitar Pro version of a song read from a GP file; `None` for
    /// one read from another format (MSCZ).
    pub fn gp_version(&self) -> Option<(u8, u8, u8)> {
        self.gp_version
    }

    /// Construct a session with an embedded thumbnail (MSCZ path).
    pub fn with_thumbnail(mut self, thumbnail: Option<Bytes>) -> Self {
        self.thumbnail = thumbnail;
        self
    }

    /// Number of tracks; fits a `u8` for any session built by
    /// [`session_from_bytes`] (saturates otherwise).
    pub fn track_count(&self) -> u8 {
        u8::try_from(self.song.tracks.len()).unwrap_or(u8::MAX)
    }

    /// Number of measures; fits a `u16` for any session built by
    /// [`session_from_bytes`] (saturates otherwise).
    pub fn measure_count(&self) -> u16 {
        u16::try_from(self.song.measure_headers.len()).unwrap_or(u16::MAX)
    }

    /// Mark the session as accessed now. Callable through a shared reference.
    pub fn touch(&self) {
        if let Ok(mut guard) = self.last_accessed.lock() {
            *guard = Instant::now();
        }
    }

    /// Time since the last access. A poisoned lock is treated as freshly
    /// accessed so a wedged session is not swept away prematurely.
    pub fn age(&self) -> Duration {
        self.last_accessed
            .lock()
            .map(|g| g.elapsed())
            .unwrap_or(Duration::ZERO)
    }
}

/// The open scores. Sessions are handed out as `Arc`s: the lock is held only
/// to find or insert one, never while a handler reads, encodes or analyses
/// it, so a long analysis can't hold up an upload.
#[derive(Default)]
pub struct SessionStore {
    inner: RwLock<HashMap<Uuid, Arc<LoadedFile>>>,
}

impl SessionStore {
    /// The session `id`, marked as accessed now.
    pub async fn get(&self, id: Uuid) -> Option<Arc<LoadedFile>> {
        let file = self.inner.read().await.get(&id).cloned()?;
        file.touch();
        Some(file)
    }

    /// Insert a session, evicting the least recently accessed one first if
    /// the store is at capacity. Bounds total memory regardless of client
    /// activity.
    pub async fn insert(&self, id: Uuid, file: LoadedFile) {
        let mut map = self.inner.write().await;
        if map.len() >= MAX_SESSIONS
            && let Some(oldest) = map
                .iter()
                .max_by_key(|(_, file)| file.age())
                .map(|(key, _)| *key)
        {
            map.remove(&oldest);
        }
        map.insert(id, Arc::new(file));
    }

    #[cfg(test)]
    async fn len(&self) -> usize {
        self.inner.read().await.len()
    }

    #[cfg(test)]
    async fn contains(&self, id: Uuid) -> bool {
        self.inner.read().await.contains_key(&id)
    }

    /// Drop the sessions idle for `timeout` or longer; returns how many
    /// were dropped and how many are left.
    async fn sweep(&self, timeout: Duration) -> (usize, usize) {
        let mut map = self.inner.write().await;
        let before = map.len();
        map.retain(|_, file| file.age() < timeout);
        (before - map.len(), map.len())
    }
}

#[derive(Clone)]
pub struct AppState {
    pub sessions: Arc<SessionStore>,
    pub root: std::path::PathBuf,
    /// SoundFont served at `/api/soundfont`; `None` → frontend uses its
    /// bundled fallback.
    pub soundfont: Option<Arc<SoundFont>>,
    /// The library index (10.3); `None` when disabled (`--no-index`).
    pub index: Option<Arc<LibraryIndex>>,
    /// Favorites and recent files; `None` when their database couldn't be
    /// opened.
    pub userdata: Option<Arc<UserLibrary>>,
    /// The duplicate scan's single slot (a second scan gets a 409).
    pub dup_scan: Arc<Semaphore>,
}

impl AppState {
    pub fn new(root: std::path::PathBuf) -> Self {
        Self {
            sessions: Arc::new(SessionStore::default()),
            root,
            soundfont: None,
            index: None,
            userdata: None,
            dup_scan: Arc::new(Semaphore::new(1)),
        }
    }

    /// Attach the favorites / recents database opened at startup.
    #[must_use]
    pub fn with_userdata(mut self, userdata: Option<UserLibrary>) -> Self {
        self.userdata = userdata.map(Arc::new);
        self
    }

    /// Attach the library index opened at startup.
    #[must_use]
    pub fn with_index(mut self, index: Option<LibraryIndex>) -> Self {
        self.index = index.map(Arc::new);
        self
    }

    /// Attach the SoundFont resolved at startup.
    #[must_use]
    pub fn with_soundfont(mut self, soundfont: Option<SoundFont>) -> Self {
        self.soundfont = soundfont.map(Arc::new);
        self
    }

    pub fn spawn_sweep(&self) {
        let sessions = Arc::clone(&self.sessions);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(SWEEP_INTERVAL);
            ticker.tick().await; // discard the immediate first tick
            loop {
                ticker.tick().await;
                let (removed, active) = sessions.sweep(SESSION_TIMEOUT).await;
                if removed > 0 {
                    tracing::info!(removed, active, "session sweep");
                }
            }
        });
    }
}

/// Run `work` (a parser or converter), turning a panic into an error so one
/// malformed file can't take down a request or an index run.
pub fn catch_parser_panic<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|payload| {
        anyhow::bail!("parser panic: {}", panic_message(payload.as_ref()))
    })
}

/// The text a panic was raised with (`panic!("…")` payloads are a `&str`
/// or a `String`).
pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown cause".to_owned())
}

pub fn parse_song(ext: &str, data: &[u8]) -> Result<Song> {
    catch_parser_panic(|| {
        let mut song = Song::default();
        match ext.to_uppercase().as_str() {
            "GP3" => song.read_gp3(data)?,
            "GP4" => song.read_gp4(data)?,
            "GP5" => song.read_gp5(data)?,
            "GP" => song.read_gp(data)?,
            "GPX" => song.read_gpx(data)?,
            // The thumbnail isn't wanted here: skip `parse_mscz`'s copy of
            // it. The LoadedScore is the only route from MSCX to a Song, so
            // it's still built (then dropped).
            "MSCZ" => song = mscz_to_song_and_score(&read_mscz(data)?).0,
            other => anyhow::bail!("unsupported extension: .{other}"),
        }
        Ok(song)
    })
}

/// Reject a song whose track or measure count doesn't fit the session
/// summary (`u8` tracks, `u16` measures).
fn check_song_limits(song: &Song) -> Result<()> {
    if u8::try_from(song.tracks.len()).is_err() {
        anyhow::bail!(
            "score too large: {} tracks (max {})",
            song.tracks.len(),
            u8::MAX
        );
    }
    if u16::try_from(song.measure_headers.len()).is_err() {
        anyhow::bail!(
            "score too large: {} measures (max {})",
            song.measure_headers.len(),
            u16::MAX
        );
    }
    Ok(())
}

/// Bundle produced by [`parse_mscz`].
pub struct MsczSession {
    pub song: Song,
    pub score: LoadedScore,
    pub thumbnail: Option<Bytes>,
}

fn read_mscz(data: &[u8]) -> Result<MsczFile> {
    read_mscz_bytes(data).map_err(|e| anyhow::anyhow!("MSCZ parse: {e}"))
}

/// MSCX → LoadedScore (via the guitarpro converter), then LoadedScore →
/// Song so downstream handlers keep working on the legacy model.
fn mscz_to_song_and_score(file: &MsczFile) -> (Song, LoadedScore) {
    let outcome = mscx_to_loaded_score(&file.mscx);
    (loaded_score_to_legacy_song(&outcome.score), outcome.score)
}

/// Parse MSCZ bytes into a `Song` + `LoadedScore` + optional embedded PNG
/// thumbnail.
pub fn parse_mscz(data: &[u8]) -> Result<MsczSession> {
    let file = read_mscz(data)?;
    let thumbnail = file
        .archive
        .thumbnail_entry()
        .map(|entry| Bytes::copy_from_slice(&entry.data));
    let (song, score) = mscz_to_song_and_score(&file);
    Ok(MsczSession {
        song,
        score,
        thumbnail,
    })
}

/// Turn raw bytes + a source filename into a session-ready [`LoadedFile`].
///
/// Centralises the parsing pipeline shared by the upload and open handlers:
/// picks the correct parser from the extension, enforces the per-format size
/// cap and the track (255) / measure (65 535) limits, turns a parser panic
/// into an error, and — for MSCZ inputs — hangs on to the embedded thumbnail
/// so the `/api/score/:id/thumbnail` endpoint can serve it without
/// re-reading the archive. CPU-heavy: call it from blocking code.
pub fn session_from_bytes(bytes: Bytes, file_name: String) -> Result<LoadedFile> {
    let ext = Path::new(&file_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();

    if !SUPPORTED_EXTENSIONS.contains(&ext.as_str()) {
        anyhow::bail!("unsupported extension '.{ext}'; use gp3, gp4, gp5, gp, gpx, or mscz");
    }
    if bytes.len() > max_size_for(&ext) {
        anyhow::bail!(
            "file size {} exceeds cap {} for .{ext}",
            bytes.len(),
            max_size_for(&ext)
        );
    }

    if ext == "mscz" {
        let session = catch_parser_panic(|| parse_mscz(&bytes))?;
        check_song_limits(&session.song)?;
        return Ok(
            LoadedFile::new(bytes, session.song, session.score, file_name, ext, None)
                .with_thumbnail(session.thumbnail),
        );
    }

    let song = parse_song(&ext, &bytes)?;
    check_song_limits(&song)?;
    let score = catch_parser_panic(|| Ok(legacy_song_to_loaded_score(&song)))?;
    let gp_version = Some(song.version.number);
    Ok(LoadedFile::new(
        bytes, song, score, file_name, ext, gp_version,
    ))
}

/// Load, validate, parse, and convert a GP file from disk into a [`LoadedFile`].
///
/// Used at startup by `main` to pre-load a file passed on the CLI, and mirrors
/// the pipeline that the `/api/score/upload` and `/api/score/open` handlers run
/// on their own inputs. Enforces the same extension whitelist and size cap.
pub fn load_file_from_disk(path: &Path) -> Result<LoadedFile> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();

    if !SUPPORTED_EXTENSIONS.contains(&ext.as_str()) {
        anyhow::bail!(
            "'{}': unsupported extension '.{ext}'; use gp3, gp4, gp5, gp, gpx, or mscz",
            path.display()
        );
    }

    let bytes =
        std::fs::read(path).with_context(|| format!("Failed to read '{}'", path.display()))?;

    let cap = max_size_for(&ext);
    if bytes.len() > cap {
        anyhow::bail!(
            "'{}': {} bytes exceeds the {cap}-byte limit for .{ext}",
            path.display(),
            bytes.len(),
        );
    }

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown")
        .to_string();
    session_from_bytes(Bytes::from(bytes), file_name)
        .with_context(|| format!("Failed to parse '{}'", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;

    fn dummy_file() -> LoadedFile {
        let song = Song::default();
        let score = legacy_song_to_loaded_score(&song);
        LoadedFile::new(
            Vec::new(),
            song,
            score,
            "dummy.gp5".to_string(),
            "gp5".to_string(),
            Some((5, 1, 0)),
        )
    }

    // ── load_file_from_disk (Part 9.4 CLI preload) ────────────────────────────

    /// `LoadedFile` deliberately doesn't implement `Debug` (its `Song` field is
    /// noisy), so `.unwrap_err()` won't compile. Small helper that panics with
    /// a readable message when the Result is `Ok`.
    fn expect_err<T>(r: Result<T>) -> anyhow::Error {
        match r {
            Ok(_) => panic!("expected an error, got Ok"),
            Err(e) => e,
        }
    }

    fn workspace_test_dir() -> std::path::PathBuf {
        // web_server → workspace root → test/
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("test")
    }

    #[test]
    fn load_file_from_disk_rejects_unsupported_extension() {
        let dir = std::env::temp_dir().join(format!("ws_load_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.txt");
        std::fs::write(&path, b"not a score").unwrap();

        let err = expect_err(load_file_from_disk(&path));
        assert!(
            err.to_string().contains("unsupported extension"),
            "unexpected error: {err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_file_from_disk_rejects_missing_extension() {
        let dir = std::env::temp_dir().join(format!("ws_load_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("no_extension");
        std::fs::write(&path, b"bytes").unwrap();

        let err = expect_err(load_file_from_disk(&path));
        assert!(err.to_string().contains("unsupported extension"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_file_from_disk_rejects_oversized() {
        let dir = std::env::temp_dir().join(format!("ws_load_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("huge.gp5");
        // 16 MB + 1 byte of arbitrary content — the size check should reject
        // before any parser is asked to look at it.
        std::fs::write(&path, vec![0u8; MAX_FILE_SIZE + 1]).unwrap();

        let err = expect_err(load_file_from_disk(&path));
        assert!(err.to_string().contains("exceeds"), "unexpected: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_file_from_disk_missing_file_bubbles_up_io_error() {
        let path = std::env::temp_dir().join(format!("ws_missing_{}.gp5", Uuid::new_v4()));
        assert!(!path.exists());
        let err = expect_err(load_file_from_disk(&path));
        assert!(
            err.to_string().contains("Failed to read"),
            "unexpected: {err}"
        );
    }

    #[test]
    fn load_file_from_disk_parses_real_gp5_fixture() {
        let path = workspace_test_dir().join("001_Funky_Guy.gp5");
        if !path.is_file() {
            eprintln!("skipping — fixture missing: {}", path.display());
            return;
        }
        let loaded = load_file_from_disk(&path).expect("real GP5 fixture must load");
        assert_eq!(loaded.ext, "gp5");
        assert_eq!(loaded.file_name, "001_Funky_Guy.gp5");
        assert!(!loaded.bytes.is_empty());
        assert!(
            !loaded.song.tracks.is_empty(),
            "expected at least one track"
        );
    }

    #[tokio::test]
    async fn insert_session_evicts_when_over_capacity() {
        let sessions = SessionStore::default();

        let mut ids = Vec::new();
        for _ in 0..MAX_SESSIONS {
            let id = Uuid::new_v4();
            ids.push(id);
            sessions.insert(id, dummy_file()).await;
        }
        assert_eq!(sessions.len().await, MAX_SESSIONS);

        // One more insert must evict, not grow past the cap.
        let extra = Uuid::new_v4();
        sessions.insert(extra, dummy_file()).await;

        assert_eq!(
            sessions.len().await,
            MAX_SESSIONS,
            "capacity must hold steady"
        );
        assert!(
            sessions.contains(extra).await,
            "newest session must survive"
        );
        assert!(
            !sessions.contains(ids[0]).await,
            "least recently accessed session must be evicted"
        );
    }
}
