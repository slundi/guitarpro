//! The optional library watcher (`watch = true`, `--watch`): it catches up
//! with what changed while the server was off (an incremental run), then
//! indexes the changes under the root as they come, once nothing has
//! changed for [`QUIET`]. Open pages hear of each batch ([`LibraryEvent`]).
//!
//! A batch waits for the run slot: one run at a time, a manual one
//! included.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use notify::event::{AccessKind, AccessMode};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use tokio::sync::{broadcast, mpsc};
use tokio::time::Instant;

use super::run::{RunSummary, index_changes, run_index};
use crate::service::moved_files::follow_moved_files;
use crate::store::index::{IndexError, LibraryIndex, RunProgress};
use crate::store::userdata::UserLibrary;

/// How long the files must stay still before a batch is indexed (a copy in
/// progress isn't read half way).
pub const QUIET: Duration = Duration::from_secs(2);

/// The longest a batch waits for things to stay still.
pub(crate) const MAX_WAIT: Duration = Duration::from_secs(30);

/// How often a batch looks again for the run slot when a run is going.
const BUSY_RETRY: Duration = Duration::from_secs(1);

/// What open pages are told of the library.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum LibraryEvent {
    /// The watcher (or its catch-up run) changed the index.
    Indexed {
        #[serde(flatten)]
        summary: RunSummary,
    },
}

/// Whether an event may change what the index holds (a file read doesn't).
fn changes_files(kind: &EventKind) -> bool {
    match kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => true,
        EventKind::Access(_) => false,
        _ => true,
    }
}

/// The paths of the next batch: those changed until none came for `quiet`
/// (at most `max_wait` after the first). `None` once the watcher is gone.
pub(crate) async fn next_batch(
    changes: &mut mpsc::UnboundedReceiver<PathBuf>,
    quiet: Duration,
    max_wait: Duration,
) -> Option<BTreeSet<PathBuf>> {
    let first = changes.recv().await?;
    let deadline = Instant::now() + max_wait;
    let mut batch = BTreeSet::from([first]);
    loop {
        let wait = quiet.min(deadline.saturating_duration_since(Instant::now()));
        match tokio::time::timeout(wait, changes.recv()).await {
            Ok(Some(path)) => {
                batch.insert(path);
            }
            Ok(None) | Err(_) => return Some(batch),
        }
    }
}

/// Index `batch` (the root in it: the whole root) once the run slot is
/// free, the tags of moved files following them; tell open pages when
/// something changed.
async fn index_batch(
    index: &Arc<LibraryIndex>,
    userdata: Option<Arc<UserLibrary>>,
    root: &Path,
    batch: BTreeSet<PathBuf>,
    events: &broadcast::Sender<LibraryEvent>,
) {
    let guard = loop {
        match index.try_start() {
            Some(guard) => break guard,
            None => tokio::time::sleep(BUSY_RETRY).await,
        }
    };
    let root = root.to_path_buf();
    let outcome = tokio::task::spawn_blocking(move || -> Result<RunSummary, IndexError> {
        let mut conn = guard.index().connect()?;
        let report = |_: &Path, current, total| guard.report(RunProgress { current, total });
        let summary = if batch.contains(&root) {
            run_index(&mut conn, &root, false, report)
        } else {
            let changed: Vec<PathBuf> = batch.into_iter().collect();
            index_changes(&mut conn, &root, &changed, report)
        }?;
        if summary.indexed > 0 || summary.removed > 0 {
            follow_moved_files(userdata.as_deref(), guard.index(), &root);
        }
        Ok(summary)
    })
    .await;
    match outcome {
        Ok(Ok(summary)) => {
            if summary.indexed > 0 || summary.removed > 0 {
                tracing::info!(?summary, "library watcher: index updated");
                // No page listening is fine.
                let _ = events.send(LibraryEvent::Indexed { summary });
            }
        }
        Ok(Err(err)) => tracing::warn!("library watcher: indexing failed: {err}"),
        Err(err) => tracing::warn!("library watcher: indexing stopped: {err}"),
    }
}

/// A watcher of `root` sending each changed path (the root itself when the
/// system lost track: everything is looked at again).
pub(crate) fn watcher_of(
    root: &Path,
    changes: mpsc::UnboundedSender<PathBuf>,
) -> Result<RecommendedWatcher, notify::Error> {
    let whole = root.to_path_buf();
    let mut watcher =
        notify::recommended_watcher(move |result: notify::Result<Event>| match result {
            Ok(event) if event.need_rescan() => {
                let _ = changes.send(whole.clone());
            }
            Ok(event) if changes_files(&event.kind) => {
                for path in event.paths {
                    let _ = changes.send(path);
                }
            }
            Ok(_) => {}
            Err(err) => tracing::warn!("library watcher: {err}"),
        })?;
    watcher.watch(root, RecursiveMode::Recursive)?;
    Ok(watcher)
}

/// Watch `root` in the background: catch up, then index the changes.
/// `watching` is raised once the watcher runs; a watcher that can't start
/// (too many folders for the system's limit…) only logs why.
pub fn spawn(
    index: Arc<LibraryIndex>,
    userdata: Option<Arc<UserLibrary>>,
    root: PathBuf,
    events: broadcast::Sender<LibraryEvent>,
    watching: Arc<AtomicBool>,
) {
    tokio::spawn(async move {
        let (sender, mut changes) = mpsc::unbounded_channel();
        // Watching a big tree walks every folder: off the async threads.
        let watched = root.clone();
        let watcher = match tokio::task::spawn_blocking(move || watcher_of(&watched, sender)).await
        {
            Ok(Ok(watcher)) => watcher,
            Ok(Err(err)) => {
                tracing::warn!(root = %root.display(), "cannot watch the library: {err}");
                return;
            }
            Err(err) => {
                tracing::warn!("cannot watch the library: {err}");
                return;
            }
        };
        watching.store(true, Ordering::Release);
        tracing::info!(root = %root.display(), "watching the library for changes");
        let whole = BTreeSet::from([root.clone()]);
        index_batch(&index, userdata.clone(), &root, whole, &events).await;
        while let Some(batch) = next_batch(&mut changes, QUIET, MAX_WAIT).await {
            index_batch(&index, userdata.clone(), &root, batch, &events).await;
        }
        drop(watcher);
        watching.store(false, Ordering::Release);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{CreateKind, ModifyKind, RemoveKind};

    #[test]
    fn reads_do_not_count_writes_do() {
        assert!(!changes_files(&EventKind::Access(AccessKind::Open(
            AccessMode::Read
        ))));
        assert!(!changes_files(&EventKind::Access(AccessKind::Close(
            AccessMode::Read
        ))));
        assert!(changes_files(&EventKind::Access(AccessKind::Close(
            AccessMode::Write
        ))));
        assert!(changes_files(&EventKind::Create(CreateKind::File)));
        assert!(changes_files(&EventKind::Modify(ModifyKind::Any)));
        assert!(changes_files(&EventKind::Remove(RemoveKind::Folder)));
    }

    const TEST_QUIET: Duration = Duration::from_millis(200);

    #[tokio::test]
    async fn a_batch_ends_when_things_stay_still() {
        let (sender, mut changes) = mpsc::unbounded_channel();
        for name in ["/m/b.gp5", "/m/a.gp5", "/m/b.gp5"] {
            let _ = sender.send(PathBuf::from(name));
        }
        let later = sender.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let _ = later.send(PathBuf::from("/m/c.gp5"));
            // After the quiet time: the next batch.
            tokio::time::sleep(Duration::from_millis(600)).await;
            let _ = later.send(PathBuf::from("/m/d.gp5"));
        });
        let first = next_batch(&mut changes, TEST_QUIET, MAX_WAIT).await;
        let names = ["/m/a.gp5", "/m/b.gp5", "/m/c.gp5"].map(PathBuf::from);
        assert_eq!(first, Some(BTreeSet::from(names)));
        let second = next_batch(&mut changes, TEST_QUIET, MAX_WAIT).await;
        assert_eq!(second, Some(BTreeSet::from([PathBuf::from("/m/d.gp5")])));
        drop(sender);
        assert_eq!(next_batch(&mut changes, TEST_QUIET, MAX_WAIT).await, None);
    }

    #[tokio::test]
    async fn a_batch_never_waits_past_its_limit() {
        let (sender, mut changes) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            // A change more often than the quiet time, for long.
            for step in 0..100 {
                let _ = sender.send(PathBuf::from(format!("/m/{step}.gp5")));
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
        let start = Instant::now();
        let batch = next_batch(&mut changes, TEST_QUIET, Duration::from_millis(500)).await;
        assert!(start.elapsed() < Duration::from_millis(1500));
        assert!(batch.is_some_and(|batch| batch.len() < 50));
    }

    #[tokio::test]
    async fn files_dropped_in_are_indexed_and_announced() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("music");
        std::fs::create_dir_all(root.join("band"))?;
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test");
        std::fs::copy(fixture.join("Demo v5.gp5"), root.join("band/old.gp5"))?;
        let index = Arc::new(LibraryIndex::open(&dir.path().join("index.db"))?);
        let (events, mut heard) = broadcast::channel(8);
        let watching = Arc::new(AtomicBool::new(false));
        spawn(
            Arc::clone(&index),
            None,
            root.clone(),
            events,
            Arc::clone(&watching),
        );

        // The catch-up run: the first, so nothing is new.
        let LibraryEvent::Indexed { summary } =
            tokio::time::timeout(Duration::from_secs(20), heard.recv()).await??;
        assert_eq!((summary.files, summary.added), (1, 0));
        assert!(watching.load(Ordering::Acquire));

        std::fs::copy(fixture.join("let-ring.gp"), root.join("band/new.gp"))?;
        let LibraryEvent::Indexed { summary } =
            tokio::time::timeout(Duration::from_secs(20), heard.recv()).await??;
        assert_eq!((summary.files, summary.added, summary.indexed), (2, 1, 1));

        std::fs::remove_file(root.join("band/old.gp5"))?;
        let LibraryEvent::Indexed { summary } =
            tokio::time::timeout(Duration::from_secs(20), heard.recv()).await??;
        assert_eq!((summary.files, summary.removed), (1, 1));
        Ok(())
    }

    #[test]
    fn events_are_tagged_and_flat() -> serde_json::Result<()> {
        let event = LibraryEvent::Indexed {
            summary: RunSummary {
                files: 3,
                failed: 0,
                indexed: 1,
                removed: 0,
                added: 1,
            },
        };
        assert_eq!(
            serde_json::to_value(&event)?,
            serde_json::json!({
                "type": "indexed", "files": 3, "failed": 0, "indexed": 1, "removed": 0, "added": 1
            })
        );
        Ok(())
    }
}
