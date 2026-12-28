//! The audio folders (`--audio-root`, Roadmap-audio-sync phase 1): their
//! files indexed by tags and length, so that a score can be linked to a
//! recording. Kept up to date with `--watch`.

#[cfg(test)]
pub(crate) mod fixtures;
pub mod links;
pub mod mp3;
pub mod mp4;
pub mod scan;
pub mod serve;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tokio::sync::mpsc;

use self::scan::ScanSummary;
use crate::service::index::watch::{MAX_WAIT, QUIET, next_batch, watcher_of};
use crate::service::{ServiceError, blocking};
use crate::store::index::audio::{self, AudioRow};
use crate::store::index::{LibraryIndex, RunProgress};
use crate::store::musicbrainz::MusicBrainzDb;
use crate::store::userdata::UserLibrary;

const RUN_EVENT_BUFFER: usize = 32;

/// How often the watcher looks again for the scan slot.
const BUSY_RETRY: std::time::Duration = std::time::Duration::from_secs(1);

/// The most search results at once.
pub const MAX_RESULTS: usize = 500;

/// What a scan says while it runs.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AudioEvent {
    Progress {
        file: String,
        current: usize,
        total: usize,
    },
    Done {
        summary: ScanSummary,
    },
    Error {
        message: String,
    },
}

/// `GET /api/audio/index`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct AudioStatus {
    /// There are audio folders and a library index.
    pub enabled: bool,
    pub roots: Vec<String>,
    pub files: u64,
    pub failed: u64,
    pub last_run: Option<i64>,
    pub running: bool,
    pub progress: Option<RunProgress>,
    pub watching: bool,
}

/// The one scan slot and where the scan is at.
#[derive(Debug, Default)]
struct Run {
    running: AtomicBool,
    progress: Mutex<Option<RunProgress>>,
}

impl Run {
    fn progress(&self) -> Option<RunProgress> {
        self.progress.lock().ok().and_then(|progress| *progress)
    }

    fn report(&self, value: Option<RunProgress>) {
        if let Ok(mut progress) = self.progress.lock() {
            *progress = value;
        }
    }
}

/// Holds the scan slot; frees it when dropped, even if the scan panics.
struct Slot(Arc<Run>);

impl Slot {
    fn take(run: &Arc<Run>) -> Option<Self> {
        run.running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(Arc::clone(run)))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.report(None);
        self.0.running.store(false, Ordering::Release);
    }
}

/// Scan in the slot `slot`, sending what happens to `events` (nobody
/// listening is fine: the scan goes on).
fn run_scan(
    slot: &Slot,
    index: &LibraryIndex,
    roots: &[PathBuf],
    full: bool,
    events: Option<&mpsc::Sender<AudioEvent>>,
) {
    let outcome = index.connect().and_then(|mut conn| {
        scan::scan(&mut conn, roots, full, |file, current, total| {
            slot.0.report(Some(RunProgress { current, total }));
            if let Some(events) = events {
                let _ = events.blocking_send(AudioEvent::Progress {
                    file: file.to_owned(),
                    current,
                    total,
                });
            }
        })
    });
    let event = match outcome {
        Ok(summary) => {
            if summary.indexed > 0 || summary.removed > 0 {
                tracing::info!(?summary, "audio index updated");
            }
            AudioEvent::Done { summary }
        }
        Err(err) => {
            tracing::warn!("audio index run failed: {err}");
            AudioEvent::Error {
                message: err.to_string(),
            }
        }
    };
    if let Some(events) = events {
        let _ = events.blocking_send(event);
    }
}

pub struct AudioService {
    index: Option<Arc<LibraryIndex>>,
    roots: Vec<PathBuf>,
    watch: bool,
    watching: Arc<AtomicBool>,
    run: Arc<Run>,
    /// The links of recordings to scores, the scores' root, and the matches
    /// that name them.
    userdata: Option<Arc<UserLibrary>>,
    musicbrainz: Option<Arc<MusicBrainzDb>>,
    root: PathBuf,
    headers: Arc<serve::Headers>,
}

impl AudioService {
    pub fn new(index: Option<Arc<LibraryIndex>>, roots: Vec<PathBuf>) -> Self {
        Self {
            index,
            roots,
            watch: false,
            watching: Arc::default(),
            run: Arc::default(),
            userdata: None,
            musicbrainz: None,
            root: PathBuf::new(),
            headers: Arc::default(),
        }
    }

    /// Link recordings to the scores under `root` (canonical).
    #[must_use]
    pub fn with_links(
        mut self,
        root: PathBuf,
        userdata: Option<Arc<UserLibrary>>,
        musicbrainz: Option<Arc<MusicBrainzDb>>,
    ) -> Self {
        self.root = root;
        self.userdata = userdata;
        self.musicbrainz = musicbrainz;
        self
    }

    /// Watch the audio folders ([`Self::spawn_watcher`]).
    #[must_use]
    pub fn with_watch(mut self, watch: bool) -> Self {
        self.watch = watch;
        self
    }

    fn index(&self) -> Result<Arc<LibraryIndex>, ServiceError> {
        if self.roots.is_empty() {
            return Err(ServiceError::Unavailable(
                "No audio folder is configured (--audio-root)".to_owned(),
            ));
        }
        self.index
            .clone()
            .ok_or_else(|| ServiceError::Unavailable("The library index is disabled".to_owned()))
    }

    pub async fn status(&self) -> Result<AudioStatus, ServiceError> {
        let roots: Vec<String> = self
            .roots
            .iter()
            .map(|root| root.to_string_lossy().into_owned())
            .collect();
        let Ok(index) = self.index() else {
            return Ok(AudioStatus {
                roots,
                ..AudioStatus::default()
            });
        };
        let under = self.roots.clone();
        let ((files, failed), last_run) = blocking(move || {
            let conn = index.connect()?;
            Ok((audio::counts(&conn, &under)?, audio::last_run(&conn)?))
        })
        .await?;
        Ok(AudioStatus {
            enabled: true,
            roots,
            files,
            failed,
            last_run,
            running: self.run.running.load(Ordering::Acquire),
            progress: self.run.progress(),
            watching: self.watching.load(Ordering::Acquire),
        })
    }

    /// Start a scan (`full`: read every file again); one at a time, a second
    /// one is a conflict. It goes on if the receiver is dropped.
    pub fn rebuild(&self, full: bool) -> Result<mpsc::Receiver<AudioEvent>, ServiceError> {
        let index = self.index()?;
        let slot = Slot::take(&self.run).ok_or_else(|| {
            ServiceError::Conflict("An audio index run is already in progress".to_owned())
        })?;
        let roots = self.roots.clone();
        let (sender, receiver) = mpsc::channel(RUN_EVENT_BUFFER);
        tokio::task::spawn_blocking(move || {
            run_scan(&slot, &index, &roots, full, Some(&sender));
        });
        Ok(receiver)
    }

    /// The indexed files having every word of `query`.
    pub async fn search(&self, query: String, limit: usize) -> Result<Vec<AudioRow>, ServiceError> {
        let index = self.index()?;
        let roots = self.roots.clone();
        blocking(move || {
            let conn = index.connect()?;
            Ok(audio::search(
                &conn,
                &roots,
                &query,
                limit.min(MAX_RESULTS),
            )?)
        })
        .await
    }

    /// With `--watch`: catch up, then scan again whenever something changes
    /// in the audio folders. Inside the Tokio runtime that serves.
    pub fn spawn_watcher(&self) {
        let Ok(index) = self.index() else {
            return;
        };
        if !self.watch {
            return;
        }
        let roots = self.roots.clone();
        let run = Arc::clone(&self.run);
        let watching = Arc::clone(&self.watching);
        tokio::spawn(async move {
            let (sender, mut changes) = mpsc::unbounded_channel();
            let watched = roots.clone();
            // Watching a big tree walks every folder: off the async threads.
            let watchers = tokio::task::spawn_blocking(move || {
                watched
                    .iter()
                    .filter_map(|root| {
                        watcher_of(root, sender.clone())
                            .inspect_err(|err| {
                                tracing::warn!(root = %root.display(), "cannot watch: {err}");
                            })
                            .ok()
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default();
            watching.store(!watchers.is_empty(), Ordering::Release);
            loop {
                let slot = loop {
                    match Slot::take(&run) {
                        Some(slot) => break slot,
                        None => tokio::time::sleep(BUSY_RETRY).await,
                    }
                };
                let (index, roots) = (Arc::clone(&index), roots.clone());
                let scanned = tokio::task::spawn_blocking(move || {
                    run_scan(&slot, &index, &roots, false, None);
                });
                if let Err(err) = scanned.await {
                    tracing::warn!("audio index run stopped: {err}");
                }
                if next_batch(&mut changes, QUIET, MAX_WAIT).await.is_none() {
                    break;
                }
            }
            drop(watchers);
            watching.store(false, Ordering::Release);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[tokio::test]
    async fn without_folders_or_index_it_says_so() -> TestResult {
        let dir = tempfile::tempdir()?;
        let index = Arc::new(LibraryIndex::open(&dir.path().join("index.db"))?);
        for service in [
            AudioService::new(Some(index), Vec::new()),
            AudioService::new(None, vec![dir.path().to_path_buf()]),
        ] {
            assert!(!service.status().await?.enabled);
            assert!(matches!(
                service.rebuild(false),
                Err(ServiceError::Unavailable(_))
            ));
            assert!(service.search(String::new(), 10).await.is_err());
            // Nothing to watch.
            service.with_watch(true).spawn_watcher();
        }
        Ok(())
    }

    #[tokio::test]
    async fn one_scan_at_a_time() -> TestResult {
        let dir = tempfile::tempdir()?;
        let index = Arc::new(LibraryIndex::open(&dir.path().join("index.db"))?);
        let service = AudioService::new(Some(index), vec![dir.path().to_path_buf()]);
        let slot = Slot::take(&service.run);
        assert!(matches!(
            service.rebuild(false),
            Err(ServiceError::Conflict(_))
        ));
        assert!(service.status().await?.running);
        drop(slot);
        assert!(service.rebuild(false).is_ok());
        Ok(())
    }

    #[tokio::test]
    async fn the_watcher_catches_up_and_follows_changes() -> TestResult {
        let dir = tempfile::tempdir()?;
        let music = dir.path().join("music");
        std::fs::create_dir_all(&music)?;
        fixtures::mp3_file(&music.join("a.mp3"), &[9], None)?;
        let index = Arc::new(LibraryIndex::open(&dir.path().join("index.db"))?);
        let service = AudioService::new(Some(index), vec![music.clone()]).with_watch(true);
        service.spawn_watcher();
        for (files, added) in [(1, None), (2, Some("b.mp3"))] {
            if let Some(name) = added {
                fixtures::mp3_file(&music.join(name), &[9], None)?;
            }
            let mut found = 0;
            for _ in 0..200 {
                found = service.status().await?.files;
                if found == files {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            assert_eq!(found, files);
        }
        assert!(service.status().await?.watching);
        Ok(())
    }
}
