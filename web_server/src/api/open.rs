use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use uuid::Uuid;

use crate::api::{ScoreSummary, blocking};
use crate::error::ApiError;
use crate::paths::RootedPath;
use crate::scores::load_file_from_disk;
use crate::state::AppState;
use crate::userdata::recents::record_recent;

#[derive(Deserialize)]
pub struct OpenRequest {
    path: String,
}

/// `POST /api/score/open { path }`: open a score under the root as a new
/// session, and note it as a recent file.
pub async fn handler(
    State(state): State<AppState>,
    Json(req): Json<OpenRequest>,
) -> Result<Json<ScoreSummary>, ApiError> {
    let path = RootedPath::resolve(&state.root, &req.path)?.into_path_buf();

    // Reading and parsing run off the async workers.
    let loaded = {
        let path = path.clone();
        blocking(move || Ok(load_file_from_disk(&path)?.with_source_path(path))).await?
    };

    if let Some(userdata) = state.userdata.clone() {
        let (title, artist) = (loaded.song.name.clone(), loaded.song.artist.clone());
        tokio::task::spawn_blocking(move || record_recent(&userdata, &path, &title, &artist));
    }

    let summary = ScoreSummary {
        id: Uuid::new_v4(),
        name: loaded.file_name.clone(),
        track_count: loaded.track_count(),
        measure_count: loaded.measure_count(),
    };
    state.sessions.insert(summary.id, loaded).await;
    Ok(Json(summary))
}
