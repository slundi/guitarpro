//! The audio folders' index (Roadmap-audio-sync phase 1).

use std::io::SeekFrom;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::http::error::ApiError;
use crate::http::score::{ByteRange, byte_range};
use crate::http::sse;
use crate::service::audio::AudioStatus;
use crate::service::audio::links::{LinkRequest, LinkView, SyncRequest};
use crate::service::audio::serve::Served;
use crate::state::AppState;
use crate::store::index::audio::{AudioRow, Candidate};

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

#[derive(Deserialize)]
pub struct ScoreQuery {
    path: String,
}

#[derive(Serialize)]
pub struct Candidates {
    candidates: Vec<Candidate>,
}

/// `GET /api/audio/candidates?path=`: the files that may be the score.
pub async fn candidates(
    State(state): State<AppState>,
    Query(query): Query<ScoreQuery>,
) -> Result<Json<Candidates>, ApiError> {
    let candidates = state.audio.candidates(query.path).await?;
    Ok(Json(Candidates { candidates }))
}

#[derive(Serialize)]
pub struct Links {
    links: Vec<LinkView>,
}

/// `GET /api/audio/links?path=`.
pub async fn links(
    State(state): State<AppState>,
    Query(query): Query<ScoreQuery>,
) -> Result<Json<Links>, ApiError> {
    let links = state.audio.links(query.path).await?;
    Ok(Json(Links { links }))
}

/// `PUT /api/audio/links { path, audio_id?, active, bar_count? }`.
pub async fn link(
    State(state): State<AppState>,
    Json(request): Json<LinkRequest>,
) -> Result<StatusCode, ApiError> {
    state.audio.link(request).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /api/audio/links/sync { path, audio_path, tempo_factor, anchors,
/// bar_count? }`.
pub async fn set_sync(
    State(state): State<AppState>,
    Json(request): Json<SyncRequest>,
) -> Result<StatusCode, ApiError> {
    state.audio.set_sync(request).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct UnlinkRequest {
    path: String,
    audio_path: String,
}

/// `DELETE /api/audio/links { path, audio_path }`.
pub async fn unlink(
    State(state): State<AppState>,
    Json(request): Json<UnlinkRequest>,
) -> Result<StatusCode, ApiError> {
    state.audio.unlink(request.path, request.audio_path).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Read from the file at a time.
const CHUNK: usize = 64 * 1024;

/// Bytes `first..=last` of what is served: its header, then its file.
async fn body(served: Served, first: u64, last: u64) -> std::io::Result<Body> {
    let header_length = served.header.len() as u64;
    let head = if first < header_length {
        let end = (last + 1).min(header_length);
        // Both within the header, which is in memory.
        served.header.slice(first as usize..end as usize)
    } else {
        Bytes::new()
    };
    let remaining = (last + 1).saturating_sub(first.max(header_length));
    let mut file = tokio::fs::File::open(&served.path).await?;
    let offset = served.start + first.saturating_sub(header_length);
    file.seek(SeekFrom::Start(offset)).await?;
    let rest = futures_util::stream::unfold(
        (file.take(remaining), Some(head)),
        |(mut file, head)| async move {
            if let Some(head) = head.filter(|head| !head.is_empty()) {
                return Some((Ok(head), (file, None)));
            }
            let mut chunk = vec![0; CHUNK];
            match file.read(&mut chunk).await {
                Ok(0) => None,
                Ok(read) => {
                    chunk.truncate(read);
                    Some((Ok(Bytes::from(chunk)), (file, None)))
                }
                Err(err) => {
                    file.set_limit(0);
                    Some((Err::<Bytes, std::io::Error>(err), (file, None)))
                }
            }
        },
    );
    Ok(Body::from_stream(rest))
}

/// `GET /api/audio/file/{id}`: an indexed audio file, a VBR mp3 wrapped in
/// MP4. Honours a single-range `Range` header.
pub async fn file(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let served = state.audio.file(id).await?;
    let length = served.total();
    let range = byte_range(
        headers
            .get(header::RANGE)
            .and_then(|value| value.to_str().ok()),
        usize::try_from(length).map_err(|err| ApiError::internal(err.to_string()))?,
    );
    let builder = Response::builder()
        .header(header::CONTENT_TYPE, served.content_type)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "private, no-cache")
        // Keeps `CompressionLayer` off: offsets must be the file's.
        .header(header::CONTENT_ENCODING, "identity");
    let (status, first, last) = match range {
        ByteRange::Full => (StatusCode::OK, 0, length.saturating_sub(1)),
        ByteRange::Partial { start, end } => {
            (StatusCode::PARTIAL_CONTENT, start as u64, end as u64)
        }
        ByteRange::Unsatisfiable => {
            return builder
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{length}"))
                .body(Body::empty())
                .map_err(|err| ApiError::internal(err.to_string()));
        }
    };
    let mut builder = builder.status(status);
    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {first}-{last}/{length}"),
        );
    }
    let count = if length == 0 { 0 } else { last - first + 1 };
    let body = body(served, first, last)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    builder
        .header(header::CONTENT_LENGTH, count)
        .body(body)
        .map_err(|err| ApiError::internal(err.to_string()))
}
