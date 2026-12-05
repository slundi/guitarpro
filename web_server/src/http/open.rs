use axum::Json;
use axum::extract::State;
use serde::Deserialize;

use crate::http::error::ApiError;
use crate::http::musicbrainz::queue_in_background;
use crate::service::musicbrainz::{PRIORITY_OPENED, file_of};
use crate::service::scores::ScoreSummary;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct OpenRequest {
    path: String,
}

/// `POST /api/score/open { path }`: open a score under the root as a new
/// session, note it as a recent file, and have MusicBrainz looked up for it
/// first.
pub async fn handler(
    State(state): State<AppState>,
    Json(req): Json<OpenRequest>,
) -> Result<Json<ScoreSummary>, ApiError> {
    let summary = state.scores.open(&req.path).await?;
    if let Some(file) = state.sessions.get(summary.id).await {
        let meta = &file.score.score.metadata;
        let found = file_of(
            file.source_path.as_deref(),
            meta.artist.as_deref(),
            meta.album.as_deref(),
            &meta.title,
        );
        queue_in_background(&state, PRIORITY_OPENED, found.into_iter().collect());
    }
    Ok(Json(summary))
}
