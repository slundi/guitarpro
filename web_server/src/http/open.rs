use axum::Json;
use axum::extract::State;
use serde::Deserialize;

use crate::http::error::ApiError;
use crate::service::scores::ScoreSummary;
use crate::state::AppState;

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
    Ok(Json(state.scores.open(&req.path).await?))
}
