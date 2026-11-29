//! Library index endpoints (Roadmap-web 10.3): index runs, their status,
//! search and facets.

use std::collections::HashSet;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use super::sse::{self, EventStream, send_event};
use crate::error::ApiError;
use crate::library::run::{RunSummary, run_index};
use crate::library::search::{self, DEFAULT_LIMIT, Facets, SearchParams, SearchResults, clean};
use crate::library::store::{counts_under, last_run};
use crate::library::{IndexError, LibraryIndex, RunProgress};
use crate::state::AppState;
use crate::userdata::favorites;

const DISABLED: &str = "The library index is disabled on this server (--no-index)";

fn index_of(state: &AppState) -> Result<Arc<LibraryIndex>, ApiError> {
    state
        .index
        .clone()
        .ok_or_else(|| ApiError::unavailable(DISABLED))
}

fn internal(err: IndexError) -> ApiError {
    ApiError::internal(err.to_string())
}

/// Run blocking database work off the async runtime.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, IndexError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?
        .map_err(internal)
}

// ── Rebuild ───────────────────────────────────────────────────────────────────

#[derive(Deserialize, Default)]
pub struct RebuildRequest {
    /// Parse every file again, not only new and changed ones.
    #[serde(default)]
    full: bool,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
enum RunEvent {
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

/// `POST /api/index/rebuild`: index the root, streaming progress as SSE.
/// 409 while another run is going.
pub async fn rebuild(
    State(state): State<AppState>,
    Json(req): Json<RebuildRequest>,
) -> Result<EventStream, ApiError> {
    let index = index_of(&state)?;
    let guard = index
        .try_start()
        .ok_or_else(|| ApiError::conflict("An index run is already in progress"))?;
    let root = state.root.clone();
    let (tx, stream) = sse::channel();
    tokio::task::spawn_blocking(move || {
        let outcome = guard.index().connect().and_then(|mut conn| {
            run_index(&mut conn, &root, req.full, |file, current, total| {
                guard.report(RunProgress { current, total });
                send_event(
                    &tx,
                    &RunEvent::Progress {
                        file: file.to_string_lossy().into_owned(),
                        current,
                        total,
                    },
                );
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
        send_event(&tx, &event);
    });
    Ok(stream)
}

// ── Status ────────────────────────────────────────────────────────────────────

#[derive(Serialize, Debug, PartialEq)]
pub struct IndexStatus {
    /// `false` with `--no-index`; the counts are then 0.
    enabled: bool,
    /// Readable files indexed under the root.
    files: u64,
    /// Unreadable files under the root.
    failed: u64,
    /// When the last run ended (seconds since the Unix epoch).
    last_run: Option<i64>,
    running: bool,
    /// Where the running run is at.
    progress: Option<RunProgress>,
}

/// `GET /api/index/status`.
pub async fn status(State(state): State<AppState>) -> Result<Json<IndexStatus>, ApiError> {
    let Some(index) = state.index.clone() else {
        return Ok(Json(IndexStatus {
            enabled: false,
            files: 0,
            failed: 0,
            last_run: None,
            running: false,
            progress: None,
        }));
    };
    let root = state.root.clone();
    let reader = Arc::clone(&index);
    let ((files, failed), last_run) = blocking(move || {
        let conn = reader.connect()?;
        Ok((counts_under(&conn, &root)?, last_run(&conn)?))
    })
    .await?;
    Ok(Json(IndexStatus {
        enabled: true,
        files,
        failed,
        last_run,
        running: index.is_running(),
        progress: index.progress(),
    }))
}

// ── Search ────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Default)]
pub struct SearchQuery {
    q: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    tuning: Option<String>,
    family: Option<String>,
    /// `true` / `false`; empty means either.
    has_lyrics: Option<String>,
    /// `true`: only favorites; empty or `false`: all.
    favorite: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
}

/// An optional `true` / `false` parameter.
fn parse_flag(name: &str, value: Option<String>) -> Result<Option<bool>, ApiError> {
    match clean(value).as_deref() {
        None => Ok(None),
        Some("true") => Ok(Some(true)),
        Some("false") => Ok(Some(false)),
        Some(other) => Err(ApiError::bad_request(
            format!("Invalid {name}"),
            format!("expected true or false, got '{other}'"),
        )),
    }
}

impl SearchQuery {
    fn into_params(self) -> Result<SearchParams, ApiError> {
        Ok(SearchParams {
            q: clean(self.q),
            artist: clean(self.artist),
            album: clean(self.album),
            tuning: clean(self.tuning),
            family: clean(self.family),
            has_lyrics: parse_flag("has_lyrics", self.has_lyrics)?,
            only_favorites: parse_flag("favorite", self.favorite)?.unwrap_or(false),
            limit: self.limit.unwrap_or(DEFAULT_LIMIT),
            offset: self.offset.unwrap_or(0),
        })
    }
}

/// The favorite paths, empty without the user library; a failure to read
/// them only loses the stars, not the search.
fn favorite_paths(state: &AppState) -> HashSet<String> {
    let Some(userdata) = &state.userdata else {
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

/// `GET /api/search?q=&artist=&album=&tuning=&family=&has_lyrics=&favorite=&limit=&offset=`.
pub async fn search(
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<SearchResults>, ApiError> {
    let index = index_of(&state)?;
    let params = query.into_params()?;
    let root = state.root.clone();
    let results = blocking(move || {
        let favorites = favorite_paths(&state);
        search::search(&index.connect()?, &root, &params, &favorites)
    })
    .await?;
    Ok(Json(results))
}

/// `GET /api/search/facets`.
pub async fn facets(State(state): State<AppState>) -> Result<Json<Facets>, ApiError> {
    let index = index_of(&state)?;
    let root = state.root.clone();
    let facets = blocking(move || search::facets(&index.connect()?, &root)).await?;
    Ok(Json(facets))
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

    #[test]
    fn search_query_is_cleaned() {
        let query = SearchQuery {
            q: Some("  metal ".into()),
            artist: Some(String::new()),
            has_lyrics: Some("true".into()),
            limit: Some(10),
            ..SearchQuery::default()
        };
        let params = query.into_params().unwrap_or_default();
        assert_eq!(params.q.as_deref(), Some("metal"));
        assert_eq!(params.artist, None);
        assert_eq!(params.has_lyrics, Some(true));
        assert_eq!((params.limit, params.offset), (10, 0));
    }

    #[test]
    fn has_lyrics_must_be_a_boolean() {
        for (raw, expected) in [("", None), ("false", Some(false))] {
            let query = SearchQuery {
                has_lyrics: Some(raw.into()),
                ..SearchQuery::default()
            };
            assert_eq!(
                query.into_params().ok().map(|params| params.has_lyrics),
                Some(expected)
            );
        }
        let bad = SearchQuery {
            has_lyrics: Some("yes".into()),
            ..SearchQuery::default()
        };
        assert!(bad.into_params().is_err());
    }

    #[test]
    fn default_limit_applies() {
        let params = SearchQuery::default().into_params().unwrap_or_default();
        assert_eq!(params.limit, DEFAULT_LIMIT);
    }
}
