//! The audio folders' index (Roadmap-audio-sync phase 1).

use axum::Json;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::http::sse;
use crate::service::audio::AudioStatus;
use crate::state::AppState;
use crate::store::index::audio::AudioRow;

const DEFAULT_RESULTS: usize = 50;

#[derive(Deserialize, Default)]
pub struct RebuildRequest {
    #[serde(default)]
    full: bool,
}

/// `POST /api/audio/index { full }`: index the audio folders, streaming
/// progress as SSE. 409 while a run is going, 503 without audio folders.
pub async fn rebuild(
    State(state): State<AppState>,
    Json(req): Json<RebuildRequest>,
) -> Result<impl IntoResponse, ApiError> {
    Ok(sse::stream(state.audio.rebuild(req.full)?))
}

/// `GET /api/audio/index`.
pub async fn status(State(state): State<AppState>) -> Result<Json<AudioStatus>, ApiError> {
    Ok(Json(state.audio.status().await?))
}

#[derive(Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
    limit: Option<usize>,
}

#[derive(Serialize)]
pub struct SearchResults {
    results: Vec<AudioRow>,
}

/// `GET /api/audio/search?q=&limit=`.
pub async fn search(
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<SearchResults>, ApiError> {
    let results = state
        .audio
        .search(query.q, query.limit.unwrap_or(DEFAULT_RESULTS))
        .await?;
    Ok(Json(SearchResults { results }))
}
