//! The library index (Roadmap-web 10.3): index runs, their status, search
//! and facets.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tokio::sync::mpsc;

pub mod artists;
pub mod family;
pub mod melody;
pub mod record;
pub mod run;
pub mod walk;

use super::blocking;
use crate::service::error::ServiceError;
use crate::service::index::run::{RunSummary, run_index};
pub use crate::store::index::melody::NotePattern;
use crate::store::index::search;
pub use crate::store::index::search::{
    DEFAULT_LIMIT, DEFAULT_SUGGEST_LIMIT, FacetCount, Facets, GroupBy, NoteRange, SearchParams,
    SearchResults, SearchRow, SongRow, SortBy, SuggestField, SuggestParams, clean,
};
use crate::store::index::store::{counts_under, last_run};
use crate::store::index::text::NamesOf;
use crate::store::index::timing::timed;
use crate::store::index::{LibraryIndex, RunProgress};
use crate::store::userdata::{UserLibrary, favorites};

const DISABLED: &str = "The library index is disabled on this server (--no-index)";

/// Events a run can queue before it waits for the client to read them.
const RUN_EVENT_BUFFER: usize = 64;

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
}

pub struct LibraryService {
    index: Option<Arc<LibraryIndex>>,
    userdata: Option<Arc<UserLibrary>>,
    root: PathBuf,
}

/// An index connection for searching (MusicBrainz attached, see
/// [`LibraryIndex::connect`]).
fn search_connection(index: &LibraryIndex) -> Result<rusqlite::Connection, ServiceError> {
    Ok(timed("connect", || index.connect())?)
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
        }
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
            });
        };
        let root = self.root.clone();
        let reader = Arc::clone(&index);
        let ((files, failed), last_run) = blocking(move || {
            let conn = reader.connect()?;
            Ok((counts_under(&conn, &root)?, last_run(&conn)?))
        })
        .await?;
        Ok(IndexStatus {
            enabled: true,
            files,
            failed,
            last_run,
            running: index.is_running(),
            progress: index.progress(),
        })
    }

    /// Search the indexed files under the root, the favorites marked.
    pub async fn search(&self, params: SearchParams) -> Result<SearchResults, ServiceError> {
        let index = self.index()?;
        let root = self.root.clone();
        let userdata = self.userdata.clone();
        blocking(move || {
            let favorites = favorite_paths(userdata.as_deref());
            let conn = search_connection(&index)?;
            Ok(search::search(&conn, &root, &params, &favorites)?)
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
        blocking(move || {
            let favorites = favorite_paths(userdata.as_deref());
            let conn = search_connection(&index)?;
            Ok(search::search_paths(
                &conn, &root, &params, &favorites, cap,
            )?)
        })
        .await
    }

    /// Artists or albums with the typed text in them, with their counts.
    pub async fn suggest(&self, params: SuggestParams) -> Result<Vec<FacetCount>, ServiceError> {
        let index = self.index()?;
        let root = self.root.clone();
        blocking(move || {
            let conn = search_connection(&index)?;
            Ok(search::suggest(&conn, &root, &params)?)
        })
        .await
    }

    /// The filter values under the root, with their counts.
    pub async fn facets(&self) -> Result<Facets, ServiceError> {
        let index = self.index()?;
        let root = self.root.clone();
        blocking(move || {
            let conn = search_connection(&index)?;
            Ok(search::facets(&conn, &root)?)
        })
        .await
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
            },
        };
        assert_eq!(
            serde_json::to_value(&done)?,
            serde_json::json!({ "type": "done", "files": 3, "failed": 1, "indexed": 2, "removed": 0 })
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
}
