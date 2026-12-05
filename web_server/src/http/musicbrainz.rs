//! MusicBrainz metadata endpoints (docs/Roadmap-musicbrainz.md), and the
//! crawler's triggers the other handlers call.

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::service::musicbrainz::{FileToLookUp, MusicBrainzStatus};
use crate::state::AppState;

/// `GET /api/musicbrainz/status`: what the database holds and what the
/// crawler does; `enabled: false` when it's off.
pub async fn status(State(state): State<AppState>) -> Result<Json<MusicBrainzStatus>, ApiError> {
    Ok(Json(state.musicbrainz.status().await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CrawlAction {
    Start,
    Stop,
}

#[derive(Deserialize)]
pub struct CrawlRequest {
    action: CrawlAction,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct CrawlAnswer {
    /// Files queued (start) or taken off the queue (stop).
    files: usize,
}

/// `POST /api/musicbrainz/crawl { action: "start" | "stop" }`: look up the
/// whole library (indexed files not matched yet), or stop doing so.
pub async fn crawl(
    State(state): State<AppState>,
    Json(req): Json<CrawlRequest>,
) -> Result<Json<CrawlAnswer>, ApiError> {
    let files = match req.action {
        CrawlAction::Start => state.musicbrainz.start_library_run().await?,
        CrawlAction::Stop => state.musicbrainz.stop_library_run().await?,
    };
    Ok(Json(CrawlAnswer { files }))
}

/// Queue files for the crawler without holding up the request that found
/// them (a failure is only logged: looking up is a bonus).
pub fn queue_in_background(state: &AppState, priority: i64, files: Vec<FileToLookUp>) {
    if files.is_empty() {
        return;
    }
    let service = std::sync::Arc::clone(&state.musicbrainz);
    tokio::spawn(async move {
        if let Err(err) = service.enqueue(priority, files).await {
            tracing::warn!("queuing MusicBrainz lookups failed: {err}");
        }
    });
}
