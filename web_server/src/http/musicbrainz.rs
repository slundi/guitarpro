//! MusicBrainz metadata endpoints (docs/Roadmap-musicbrainz.md).

use axum::Json;
use axum::extract::State;

use crate::http::error::ApiError;
use crate::service::musicbrainz::MusicBrainzStatus;
use crate::state::AppState;

/// `GET /api/musicbrainz/status`: what the database holds; `enabled: false`
/// when it's off.
pub async fn status(State(state): State<AppState>) -> Result<Json<MusicBrainzStatus>, ApiError> {
    Ok(Json(state.musicbrainz.status().await?))
}
