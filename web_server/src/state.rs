//! Server state: the open sessions and the optional features (SoundFont,
//! library index, favorites) shared by every handler.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{RwLock, Semaphore};
use uuid::Uuid;

use crate::library::LibraryIndex;
use crate::scores::LoadedFile;
use crate::soundfont::SoundFont;
use crate::userdata::UserLibrary;

/// Upper bound on concurrently retained sessions. Each session holds the raw
/// bytes (≤16 MB) plus the parsed model, so an unbounded map lets a client
/// exhaust memory well before the inactivity sweep fires. When full, the least
/// recently accessed session is evicted to make room.
pub const MAX_SESSIONS: usize = 64;

const SESSION_TIMEOUT: Duration = Duration::from_secs(3600); // 1 hour inactivity
const SWEEP_INTERVAL: Duration = Duration::from_secs(300); // check every 5 minutes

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

#[cfg(test)]
mod tests {
    use super::*;
    use guitarpro::Song;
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

    #[tokio::test]
    async fn get_finds_a_session_and_marks_it_accessed() {
        let sessions = SessionStore::default();
        let id = Uuid::new_v4();
        sessions.insert(id, dummy_file()).await;
        assert!(sessions.get(Uuid::new_v4()).await.is_none());

        tokio::time::sleep(Duration::from_millis(20)).await;
        let before = sessions.get(id).await.map(|file| file.age());
        // `get` touched it: its age starts again from (about) zero.
        assert!(
            before.is_some_and(|age| age < Duration::from_millis(20)),
            "{before:?}"
        );
        // The same file each time, shared, not copied.
        let (first, second) = (sessions.get(id).await, sessions.get(id).await);
        assert!(
            matches!((first, second), (Some(first), Some(second)) if Arc::ptr_eq(&first, &second))
        );
    }

    #[tokio::test]
    async fn sweep_drops_only_idle_sessions() {
        let sessions = SessionStore::default();
        sessions.insert(Uuid::new_v4(), dummy_file()).await;
        sessions.insert(Uuid::new_v4(), dummy_file()).await;
        assert_eq!(sessions.sweep(Duration::from_secs(3600)).await, (0, 2));
        assert_eq!(sessions.sweep(Duration::ZERO).await, (2, 0));
        assert_eq!(sessions.len().await, 0);
    }

    #[tokio::test]
    async fn a_session_handed_out_outlives_its_eviction() {
        let sessions = SessionStore::default();
        let id = Uuid::new_v4();
        sessions.insert(id, dummy_file()).await;
        let held = sessions.get(id).await;
        sessions.sweep(Duration::ZERO).await;
        assert!(!sessions.contains(id).await);
        // A handler still working on it keeps a valid file.
        assert_eq!(
            held.map(|file| file.file_name.clone()).as_deref(),
            Some("dummy.gp5")
        );
    }
}
