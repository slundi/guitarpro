//! The file browser, MSCZ thumbnails from disk and the duplicate scan.

use axum::Json;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use super::sse;
use crate::http::error::ApiError;
use crate::service::duplicates::ScanOptions;
use crate::service::files::Listing;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct ListQuery {
    path: Option<String>,
}

/// `GET /api/files?path=`: one folder's subfolders and scores.
pub async fn list(
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Listing>, ApiError> {
    Ok(Json(state.files.list(query.path).await?))
}

#[derive(Deserialize)]
pub struct ThumbnailQuery {
    path: String,
}

/// `GET /api/files/thumbnail?path=`: the PNG embedded in an MSCZ file under
/// the root (403 outside it; 404 for another format or no thumbnail).
pub async fn thumbnail(
    State(state): State<AppState>,
    Query(query): Query<ThumbnailQuery>,
) -> Result<Response, ApiError> {
    let png = state.files.thumbnail(query.path).await?;
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/png")
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        .body(Body::from(png))
        .map_err(|e| ApiError::internal(e.to_string()))
}

#[derive(Deserialize)]
pub struct DupRequest {
    dir: String,
    #[serde(default = "default_threshold")]
    threshold: f64,
    #[serde(default)]
    recursive: bool,
}

fn default_threshold() -> f64 {
    0.85
}

/// `POST /api/duplicates`: scan a folder, streaming progress and the result
/// as SSE. 409 while another scan is going; the scan stops when the client
/// goes away.
pub async fn duplicates(
    State(state): State<AppState>,
    Json(req): Json<DupRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let options = ScanOptions {
        threshold: req.threshold,
        recursive: req.recursive,
    };
    Ok(sse::stream(state.files.scan_duplicates(&req.dir, options)?))
}
