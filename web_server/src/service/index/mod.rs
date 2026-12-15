//! The library index (Roadmap-web 10.3): index runs, their status, search
//! and facets.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tokio::sync::{broadcast, mpsc};

pub mod artists;
pub mod bars;
pub mod family;
pub mod melody;
pub mod record;
pub mod run;
pub mod walk;
pub mod watch;

use super::bands::with_band_songs;
use super::blocking;
use super::moved_files::follow_moved_files;
use super::tags::with_tagged;
use crate::service::error::ServiceError;
use crate::service::index::run::{RunSummary, run_index};
pub use crate::service::index::watch::LibraryEvent;
use crate::service::library_duplicates::{
    DuplicateCache, DuplicateQuery, LibraryDuplicates, library_duplicates,
};
use crate::store::index::bars::bars_pending;
use crate::store::index::effort::effort_pending;
pub use crate::store::index::melody::NotePattern;
use crate::store::index::passage::{PassageSearch, RunCache};
use crate::store::index::search;
pub use crate::store::index::search::{
    DEFAULT_LIMIT, DEFAULT_SUGGEST_LIMIT, FacetCount, Facets, GroupBy, NoteRange, SearchParams,
    SearchResults, SearchRow, SongRow, SortBy, SuggestField, SuggestParams, clean,
};
use crate::store::index::store::{counts_under, last_run};
use crate::store::index::text::NamesOf;
use crate::store::index::timing::timed;
use crate::store::index::{IndexError, LibraryIndex, RunProgress};
use crate::store::userdata::{UserLibrary, favorites};

const DISABLED: &str = "The library index is disabled on this server (--no-index)";

/// Events a run can queue before it waits for the client to read them.
const RUN_EVENT_BUFFER: usize = 64;

/// Library events kept for a page slow to read them.
const EVENT_BUFFER: usize = 16;

/// What an index run reports, in order: progress per parsed file, then the
/// summary or the error.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum RunEvent {
    Progress {
        file: String,
        current: usize,
        total: usize,
    },
    Done {
        #[serde(flatten)]
        summary: RunSummary,
    },
    Error {
        message: String,
    },
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct IndexStatus {
    /// `false` with `--no-index`; the counts are then 0.
    pub enabled: bool,
    /// Readable files indexed under the root.
    pub files: u64,
    /// Unreadable files under the root.
    pub failed: u64,
    /// When the last run ended (seconds since the Unix epoch).
    pub last_run: Option<i64>,
    pub running: bool,
    /// Where the running run is at.
    pub progress: Option<RunProgress>,
    /// Whether the watcher keeps the index up to date (`--watch`).
    pub watching: bool,
    /// Readable files whose efforts are of an older model: the next run
    /// reads them again.
    pub effort_pending: u64,
}

pub struct LibraryService {
    index: Option<Arc<LibraryIndex>>,
    userdata: Option<Arc<UserLibrary>>,
    root: PathBuf,
    /// The last library-wide duplicates computed.
    duplicates: Arc<DuplicateCache>,
    /// The last passage search's hits (Roadmap-web 20.5).
    runs: Arc<RunCache>,
    /// Watch the root for changes ([`Self::spawn_watcher`]).
    watch: bool,
    /// Whether the watcher runs.
    watching: Arc<AtomicBool>,
    /// What open pages are told ([`Self::events`]).
    events: broadcast::Sender<LibraryEvent>,
    /// Raised when the server shuts down: the event streams end.
    closing: tokio::sync::watch::Sender<bool>,
}

/// An index connection for searching (MusicBrainz attached, see
/// [`LibraryIndex::connect`]).
fn search_connection(index: &LibraryIndex) -> Result<rusqlite::Connection, ServiceError> {
    Ok(timed("connect", || index.connect())?)
}

/// How many SQLite virtual machine steps a search runs between two looks
/// at its cancel flag: a fraction of a millisecond.
const CANCEL_CHECK_STEPS: i32 = 10_000;

/// Raises a search's cancel flag when dropped while armed: the request's
/// future was dropped (the client aborted it or went away), so the query
/// stops instead of running to the end for nobody.
struct CancelOnDrop {
    cancelled: Arc<AtomicBool>,
    armed: bool,
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if self.armed {
            self.cancelled.store(true, Ordering::Release);
            tracing::debug!("search cancelled: its request was dropped");
        }
    }
}

/// Run `work` on a search connection in the blocking pool, stopped if the
/// returned future is dropped before it ends (the statement running then
/// fails with "interrupted").
///
/// A progress handler reads the flag, not
/// [`rusqlite::Connection::get_interrupt_handle`]: an interrupt only stops
/// the statement running when it comes, and a search runs several in a
/// row (count, page, snippets…), so one between two would be lost.
async fn cancellable<T: Send + 'static>(
    index: Arc<LibraryIndex>,
    work: impl FnOnce(&rusqlite::Connection) -> Result<T, ServiceError> + Send + 'static,
) -> Result<T, ServiceError> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let mut guard = CancelOnDrop {
        cancelled: Arc::clone(&cancelled),
        armed: true,
    };
    let outcome = blocking(move || {
        let mut conn = search_connection(&index)?;
        conn.progress_handler(
            CANCEL_CHECK_STEPS,
            Some(move || cancelled.load(Ordering::Acquire)),
        )
        .map_err(IndexError::from)?;
        work(&conn)
    })
    .await;
    guard.armed = false;
    outcome
}

impl LibraryService {
    pub fn new(
        index: Option<Arc<LibraryIndex>>,
        userdata: Option<Arc<UserLibrary>>,
        root: PathBuf,
    ) -> Self {
        Self {
            index,
            userdata,
            root,
            duplicates: Arc::default(),
            runs: Arc::default(),
            watch: false,
            watching: Arc::default(),
            events: broadcast::channel(EVENT_BUFFER).0,
            closing: tokio::sync::watch::Sender::new(false),
        }
    }

    /// Watch the root for changes once [`Self::spawn_watcher`] is called.
    #[must_use]
    pub fn with_watch(mut self, watch: bool) -> Self {
        self.watch = watch;
        self
    }

    /// Start the watcher if asked for (`--watch`) and there is an index:
    /// inside the Tokio runtime that serves.
    pub fn spawn_watcher(&self) {
        if !self.watch {
            return;
        }
        match &self.index {
            Some(index) => watch::spawn(
                Arc::clone(index),
                self.userdata.clone(),
                self.root.clone(),
                self.events.clone(),
                Arc::clone(&self.watching),
            ),
            None => tracing::warn!("--watch needs the library index: not watching"),
        }
    }

    /// What the watcher changes from now on, until the receiver is dropped
    /// or the server shuts down ([`Self::close_events`]). A reader too slow
    /// misses the events it fell behind on.
    pub fn events(&self) -> mpsc::Receiver<LibraryEvent> {
        let mut heard = self.events.subscribe();
        let mut closing = self.closing.subscribe();
        let (sender, receiver) = mpsc::channel(EVENT_BUFFER);
        if *closing.borrow_and_update() {
            return receiver;
        }
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = sender.closed() => break,
                    // It only ever turns true.
                    _ = closing.changed() => break,
                    event = heard.recv() => match event {
                        Ok(event) => {
                            if sender.send(event).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(broadcast::error::RecvError::Closed) => break,
                    },
                }
            }
        });
        receiver
    }

    /// End the event streams (the server shuts down: it waits for every
    /// response to end).
    pub fn close_events(&self) {
        self.closing.send_replace(true);
    }

    fn index(&self) -> Result<Arc<LibraryIndex>, ServiceError> {
        self.index
            .clone()
            .ok_or_else(|| ServiceError::Unavailable(DISABLED.to_owned()))
    }

    /// Start indexing the root (`full`: parse every file again, not only
    /// new and changed ones); its events arrive on the returned channel.
    /// One run at a time: a second one is a conflict. The run goes on if
    /// the receiver is dropped (its status is polled).
    pub fn rebuild(&self, full: bool) -> Result<mpsc::Receiver<RunEvent>, ServiceError> {
        let index = self.index()?;
        let guard = index.try_start().ok_or_else(|| {
            ServiceError::Conflict("An index run is already in progress".to_owned())
        })?;
        let root = self.root.clone();
        let userdata = self.userdata.clone();
        let (tx, rx) = mpsc::channel(RUN_EVENT_BUFFER);
        tokio::task::spawn_blocking(move || {
            let outcome = guard.index().connect().and_then(|mut conn| {
                run_index(&mut conn, &root, full, |file, current, total| {
                    guard.report(RunProgress { current, total });
                    let _ = tx.blocking_send(RunEvent::Progress {
                        file: file.to_string_lossy().into_owned(),
                        current,
                        total,
                    });
                })
            });
            let event = match outcome {
                Ok(summary) => {
                    tracing::info!(?summary, "library index run finished");
                    follow_moved_files(userdata.as_deref(), guard.index(), &root);
                    RunEvent::Done { summary }
                }
                Err(err) => {
                    tracing::warn!("library index run failed: {err}");
                    RunEvent::Error {
                        message: err.to_string(),
                    }
                }
            };
            // The run slot is freed before the last event, so a client that
            // reacts to it can start another run.
            drop(guard);
            let _ = tx.blocking_send(event);
        });
        Ok(rx)
    }

    /// Bring the text index's MusicBrainz names up to date, in the
    /// background: matches changed while the server was off (only the rows
    /// whose names changed are written).
    pub fn spawn_names_check(&self) {
        let Some(index) = self.index.clone() else {
            return;
        };
        tokio::task::spawn_blocking(move || {
            let start = std::time::Instant::now();
            match index.refresh_names(NamesOf::All) {
                Ok(changed) => tracing::info!(
                    changed,
                    ms = start.elapsed().as_millis(),
                    "search index: MusicBrainz names checked"
                ),
                Err(err) => {
                    tracing::warn!("search index: checking MusicBrainz names failed: {err}")
                }
            }
        });
    }

    /// The index's counts under the root and whether a run is going.
    pub async fn status(&self) -> Result<IndexStatus, ServiceError> {
        let Some(index) = self.index.clone() else {
            return Ok(IndexStatus {
                enabled: false,
                files: 0,
                failed: 0,
                last_run: None,
                running: false,
                progress: None,
                watching: false,
                effort_pending: 0,
            });
        };
        let root = self.root.clone();
        let reader = Arc::clone(&index);
        let ((files, failed), last_run, effort_pending) = blocking(move || {
            let conn = reader.connect()?;
            Ok((
                counts_under(&conn, &root)?,
                last_run(&conn)?,
                effort_pending(&conn, &root)?,
            ))
        })
        .await?;
        Ok(IndexStatus {
            enabled: true,
            files,
            failed,
            last_run,
            running: index.is_running(),
            progress: index.progress(),
            watching: self.watching.load(Ordering::Acquire),
            effort_pending,
        })
    }

    /// Search the indexed files under the root, the favorites marked;
    /// stopped if the request is dropped ([`cancellable`]).
    pub async fn search(&self, params: SearchParams) -> Result<SearchResults, ServiceError> {
        let index = self.index()?;
        let root = self.root.clone();
        let userdata = self.userdata.clone();
        let runs = Arc::clone(&self.runs);
        cancellable(index, move |conn| {
            let favorites = favorite_paths(userdata.as_deref());
            let params = with_tagged(userdata.as_deref(), params)?;
            let params = with_band_songs(userdata.as_deref(), params)?;
            let params = with_run_hits(conn, params, &runs)?;
            let mut results = search::search(conn, &root, &params, &favorites)?;
            if matches!(params.run, Some(PassageSearch::Bars(_))) {
                results.bars_pending = Some(bars_pending(conn, &root)?);
            }
            if params.max_effort.is_some() || params.sort == SortBy::Easiest {
                results.effort_pending = Some(effort_pending(conn, &root)?);
            }
            Ok(results)
        })
        .await
    }

    /// The library-wide duplicates under the root (a page of groups);
    /// stopped if the request is dropped ([`cancellable`]).
    pub async fn duplicates(
        &self,
        query: DuplicateQuery,
    ) -> Result<LibraryDuplicates, ServiceError> {
        let index = self.index()?;
        let root = self.root.clone();
        let cache = Arc::clone(&self.duplicates);
        cancellable(index, move |conn| {
            Ok(timed("duplicates", || {
                library_duplicates(conn, &root, &query, &cache)
            })?)
        })
        .await
    }

    /// The paths of every file a search finds (at most `cap`), and how
    /// many it finds: a batch edit of a search or of one of its groups.
    pub async fn search_paths(
        &self,
        params: SearchParams,
        cap: u32,
    ) -> Result<(Vec<String>, u64), ServiceError> {
        let index = self.index()?;
        let root = self.root.clone();
        let userdata = self.userdata.clone();
        let runs = Arc::clone(&self.runs);
        cancellable(index, move |conn| {
            let favorites = favorite_paths(userdata.as_deref());
            let params = with_tagged(userdata.as_deref(), params)?;
            let params = with_band_songs(userdata.as_deref(), params)?;
            let params = with_run_hits(conn, params, &runs)?;
            Ok(search::search_paths(conn, &root, &params, &favorites, cap)?)
        })
        .await
    }

    /// Artists or albums with the typed text in them, with their counts;
    /// stopped if the request is dropped.
    pub async fn suggest(&self, params: SuggestParams) -> Result<Vec<FacetCount>, ServiceError> {
        let index = self.index()?;
        let root = self.root.clone();
        cancellable(index, move |conn| {
            Ok(search::suggest(conn, &root, &params)?)
        })
        .await
    }

    /// The filter values under the root, with their counts.
    pub async fn facets(&self) -> Result<Facets, ServiceError> {
        let index = self.index()?;
        let root = self.root.clone();
        cancellable(index, move |conn| Ok(search::facets(conn, &root)?)).await
    }
}

/// The favorite paths, empty without the user library; a failure to read
/// them only loses the stars, not the search.
fn favorite_paths(userdata: Option<&UserLibrary>) -> HashSet<String> {
    let Some(userdata) = userdata else {
        return HashSet::new();
    };
    userdata
        .connect()
        .and_then(|conn| favorites::paths(&conn))
        .unwrap_or_else(|err| {
            tracing::warn!("reading favorites for search failed: {err}");
            HashSet::new()
        })
}

/// `params` with its passage search's hits, the last ones again when they
/// still hold ([`RunCache`]).
fn with_run_hits(
    conn: &rusqlite::Connection,
    mut params: SearchParams,
    runs: &RunCache,
) -> Result<SearchParams, IndexError> {
    if let Some(search) = &params.run {
        let hits = timed("passage", || {
            runs.hits(conn, search, params.family.as_deref())
        })?;
        params.run_hits = Some(hits);
    }
    Ok(params)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_events_are_tagged_and_flat() -> serde_json::Result<()> {
        let done = RunEvent::Done {
            summary: RunSummary {
                files: 3,
                failed: 1,
                indexed: 2,
                removed: 0,
                added: 1,
            },
        };
        assert_eq!(
            serde_json::to_value(&done)?,
            serde_json::json!({ "type": "done", "files": 3, "failed": 1, "indexed": 2, "removed": 0, "added": 1 })
        );
        let progress = RunEvent::Progress {
            file: "/m/a.gp5".into(),
            current: 1,
            total: 2,
        };
        assert_eq!(serde_json::to_value(&progress)?["type"], "progress");
        Ok(())
    }

    #[tokio::test]
    async fn event_streams_hear_the_watcher_until_the_server_closes() {
        let library = LibraryService::new(None, None, "/".into());
        let mut first = library.events();
        let mut second = library.events();
        let summary = RunSummary {
            files: 2,
            failed: 0,
            indexed: 1,
            removed: 0,
            added: 1,
        };
        // The streams subscribe before `events` returns.
        let _ = library.events.send(LibraryEvent::Indexed { summary });
        assert_eq!(first.recv().await, Some(LibraryEvent::Indexed { summary }));
        assert_eq!(second.recv().await, Some(LibraryEvent::Indexed { summary }));
        library.close_events();
        assert_eq!(first.recv().await, None);
        assert_eq!(second.recv().await, None);
        assert_eq!(library.events().recv().await, None, "closed already");
    }

    #[tokio::test]
    async fn without_an_index_nothing_is_watched() {
        let library = LibraryService::new(None, None, "/".into()).with_watch(true);
        library.spawn_watcher();
        let status = library.status().await.ok();
        assert_eq!(status.map(|status| status.watching), Some(false));
    }

    #[tokio::test]
    async fn without_an_index_the_library_says_so() {
        let library = LibraryService::new(None, None, "/".into());
        assert!(matches!(
            library.rebuild(false),
            Err(ServiceError::Unavailable(_))
        ));
        assert!(matches!(
            library.search(SearchParams::default()).await,
            Err(ServiceError::Unavailable(_))
        ));
        assert!(matches!(
            library.facets().await,
            Err(ServiceError::Unavailable(_))
        ));
        let status = library.status().await.ok();
        assert_eq!(status.map(|status| status.enabled), Some(false));
    }

    #[tokio::test]
    async fn a_run_indexes_the_root_and_a_second_one_waits()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("scores");
        std::fs::create_dir_all(&root)?;
        let demo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        std::fs::copy(demo, root.join("demo.gp5"))?;
        let index = Arc::new(LibraryIndex::open(&dir.path().join("index.db"))?);
        let library = LibraryService::new(Some(Arc::clone(&index)), None, root);

        // A run in progress holds the slot.
        let running = index.try_start();
        assert!(matches!(
            library.rebuild(false),
            Err(ServiceError::Conflict(_))
        ));
        drop(running);

        let mut events = library.rebuild(false)?;
        let mut last = None;
        while let Some(event) = events.recv().await {
            last = Some(event);
        }
        assert!(matches!(last, Some(RunEvent::Done { summary }) if summary.files == 1));
        let status = library.status().await?;
        assert_eq!(
            (status.enabled, status.files, status.running),
            (true, 1, false)
        );
        assert_eq!(
            library
                .search(SearchParams {
                    limit: 10,
                    ..SearchParams::default()
                })
                .await?
                .total,
            1
        );
        Ok(())
    }

    /// Counts to a billion: minutes, unless stopped.
    const ENDLESS: &str = "WITH RECURSIVE counter(step) AS (SELECT 1 UNION ALL \
         SELECT step + 1 FROM counter WHERE step < 1000000000) SELECT count(*) FROM counter";

    /// The SQLite error code of the endless query (`None` if it ended).
    fn run_endless(conn: &rusqlite::Connection) -> Option<rusqlite::ErrorCode> {
        conn.query_row(ENDLESS, [], |row| row.get::<_, i64>(0))
            .err()
            .and_then(|err| err.sqlite_error_code())
    }

    /// What the search reported from the blocking pool, waiting at most
    /// 5 s (the endless query left running would take minutes).
    async fn reported(
        receiver: std::sync::mpsc::Receiver<Option<rusqlite::ErrorCode>>,
    ) -> Result<Option<rusqlite::ErrorCode>, Box<dyn std::error::Error>> {
        Ok(tokio::task::spawn_blocking(move || {
            receiver.recv_timeout(std::time::Duration::from_secs(5))
        })
        .await??)
    }

    #[tokio::test]
    async fn a_dropped_search_stops_its_running_statement() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let index = Arc::new(LibraryIndex::open(&dir.path().join("index.db"))?);
        let (sender, receiver) = std::sync::mpsc::channel();
        let search = cancellable(index, move |conn| {
            let _ = sender.send(run_endless(conn));
            Ok(())
        });
        let waited = tokio::time::timeout(std::time::Duration::from_millis(50), search).await;
        assert!(waited.is_err(), "the endless query can't end in 50 ms");
        assert_eq!(
            reported(receiver).await?,
            Some(rusqlite::ErrorCode::OperationInterrupted)
        );
        Ok(())
    }

    /// The statement after the drop stops too: an interrupt handle would
    /// have been lost between the two.
    #[tokio::test]
    async fn a_dropped_search_stops_its_next_statements() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let index = Arc::new(LibraryIndex::open(&dir.path().join("index.db"))?);
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let (sender, receiver) = std::sync::mpsc::channel();
        let search = cancellable(index, move |conn| {
            // Between two statements when the request goes.
            wait.recv()
                .map_err(|err| ServiceError::Internal(err.to_string()))?;
            let _ = sender.send(run_endless(conn));
            Ok(())
        });
        let waited = tokio::time::timeout(std::time::Duration::from_millis(50), search).await;
        assert!(waited.is_err(), "the search waits for the go");
        go.send(())?;
        assert_eq!(
            reported(receiver).await?,
            Some(rusqlite::ErrorCode::OperationInterrupted)
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_search_that_ends_keeps_its_outcome() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let index = Arc::new(LibraryIndex::open(&dir.path().join("index.db"))?);
        let counted = cancellable(index, |conn| {
            Ok(conn
                .query_row(
                    "WITH RECURSIVE counter(step) AS (SELECT 1 UNION ALL \
                     SELECT step + 1 FROM counter WHERE step < 100000) SELECT count(*) FROM counter",
                    [],
                    |row| row.get::<_, i64>(0),
                )
                .map_err(IndexError::from)?)
        })
        .await?;
        assert_eq!(counted, 100_000, "many checks, none of them stopping it");
        Ok(())
    }
}
