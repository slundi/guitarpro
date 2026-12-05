//! MusicBrainz metadata endpoints (docs/Roadmap-musicbrainz.md), and the
//! crawler's triggers the other handlers call.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::http::extract::Session;
use crate::service::musicbrainz::{FileDetails, FileToLookUp, MusicBrainzStatus};
use crate::state::AppState;

/// `GET /api/score/{id}/musicbrainz`: what the open score is (artist,
/// album, song), or where its lookup is.
pub async fn score_details(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<FileDetails>, ApiError> {
    let file = session.into_inner();
    Ok(Json(
        state
            .musicbrainz
            .details(file.source_path.as_deref())
            .await?,
    ))
}

/// `GET /api/musicbrainz/cover/{album_mbid}`: an album's 250 px cover,
/// fetched from the Cover Art Archive on first ask; 404 when it has none.
pub async fn cover(
    State(state): State<AppState>,
    Path(album_mbid): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let image = state.musicbrainz.cover(&album_mbid).await?;
    Ok((
        [
            (header::CONTENT_TYPE, image.content_type),
            // An album's cover rarely changes.
            (header::CACHE_CONTROL, "public, max-age=2592000"),
        ],
        image.bytes,
    ))
}

/// `POST /api/musicbrainz/import`: import the newest dump in the background
/// (202); its progress is in the status. 409 while one runs.
pub async fn import(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    state.musicbrainz.start_import()?;
    Ok((
        axum::http::StatusCode::ACCEPTED,
        Json(serde_json::json!({ "started": true })),
    ))
}

/// The albums (covers) of rows, by path.
pub async fn row_covers(
    state: &AppState,
    paths: Vec<String>,
) -> std::collections::HashMap<String, String> {
    state.musicbrainz.cover_albums(paths).await
}

/// The sure matches' names, year and length of rows, by path.
pub async fn row_matches(
    state: &AppState,
    paths: Vec<String>,
) -> std::collections::HashMap<String, crate::store::musicbrainz::data::MatchDetails> {
    state.musicbrainz.match_details(paths).await
}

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
