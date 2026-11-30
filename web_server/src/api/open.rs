use std::path::Path;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use serde::Deserialize;
use uuid::Uuid;

use crate::api::userdata::record_recent;
use crate::api::{ScoreSummary, blocking};
use crate::error::ApiError;
use crate::state::{AppState, SUPPORTED_EXTENSIONS, max_size_for, session_from_bytes};

#[derive(Deserialize)]
pub struct OpenRequest {
    path: String,
}

pub async fn handler(
    State(state): State<AppState>,
    Json(req): Json<OpenRequest>,
) -> Result<Json<ScoreSummary>, ApiError> {
    let canonical = Path::new(&req.path)
        .canonicalize()
        .map_err(|_| ApiError::bad_request("Invalid path", "File not found or not accessible"))?;

    if !canonical.starts_with(&state.root) {
        return Err(ApiError::forbidden(
            "Path is outside the allowed root directory",
        ));
    }

    let ext = canonical
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();

    if !SUPPORTED_EXTENSIONS.contains(&ext.as_str()) {
        return Err(ApiError::bad_request(
            "Unsupported format",
            format!("'.{ext}' is not supported; use gp3, gp4, gp5, gp, gpx, or mscz"),
        ));
    }

    let file_name = canonical
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown")
        .to_string();

    // Reading and parsing run off the async workers.
    let loaded = {
        let (path, file_name) = (canonical.clone(), file_name.clone());
        blocking(move || {
            let bytes = std::fs::read(&path)
                .map_err(|e| ApiError::bad_request("Read error", e.to_string()))?;
            let cap = max_size_for(&ext);
            if bytes.len() > cap {
                return Err(ApiError::bad_request(
                    "File too large",
                    format!("Maximum size for .{ext} is {} bytes", cap),
                ));
            }
            session_from_bytes(Bytes::from(bytes), file_name)
                .map(|loaded| loaded.with_source_path(path))
                .map_err(|e| ApiError::bad_request("Parse error", e.to_string()))
        })
        .await?
    };

    if let Some(userdata) = state.userdata.clone() {
        let (title, artist) = (loaded.song.name.clone(), loaded.song.artist.clone());
        let path = canonical.clone();
        tokio::task::spawn_blocking(move || record_recent(&userdata, &path, &title, &artist));
    }

    let (track_count, measure_count) = (loaded.track_count(), loaded.measure_count());

    let id = Uuid::new_v4();
    state.sessions.insert(id, loaded).await;

    Ok(Json(ScoreSummary {
        id,
        name: file_name,
        track_count,
        measure_count,
    }))
}
