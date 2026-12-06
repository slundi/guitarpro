//! Track setups (Part 12.3) endpoints.

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::service::favorites::Candidate;
use crate::service::setups::{NewSetup, Part, SetupFileView, SetupUpdate, SetupView};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct PathQuery {
    path: String,
}

#[derive(Deserialize)]
pub struct IdRequest {
    id: i64,
}

/// Fields spelled out: `#[serde(flatten)]` can't read the parts' maps keyed
/// by control id (serde buffers them with string keys).
#[derive(Deserialize)]
pub struct UpdateRequest {
    id: i64,
    name: String,
    parts: Vec<Part>,
}

#[derive(Deserialize)]
pub struct MoveRequest {
    from: String,
    to: String,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Removed {
    removed: bool,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Count {
    count: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Candidates {
    candidates: Vec<Candidate>,
}

/// `GET /api/setups?path=`: the setups of a score under the root.
pub async fn of_file(
    State(state): State<AppState>,
    Query(query): Query<PathQuery>,
) -> Result<Json<Vec<SetupView>>, ApiError> {
    Ok(Json(state.setups.of_file(query.path).await?))
}

/// `GET /api/setups/files`: the scores under the root with setups.
pub async fn files(State(state): State<AppState>) -> Result<Json<Vec<SetupFileView>>, ApiError> {
    Ok(Json(state.setups.files().await?))
}

/// `POST /api/setups/add { path, track, name, parts }`.
pub async fn add(
    State(state): State<AppState>,
    Json(new): Json<NewSetup>,
) -> Result<Json<SetupView>, ApiError> {
    Ok(Json(state.setups.add(new).await?))
}

/// `POST /api/setups/update { id, name, parts }`.
pub async fn update(
    State(state): State<AppState>,
    Json(req): Json<UpdateRequest>,
) -> Result<Json<SetupView>, ApiError> {
    let update = SetupUpdate {
        name: req.name,
        parts: req.parts,
    };
    Ok(Json(state.setups.update(req.id, update).await?))
}

/// `POST /api/setups/remove { id }`.
pub async fn remove(
    State(state): State<AppState>,
    Json(req): Json<IdRequest>,
) -> Result<Json<Removed>, ApiError> {
    let removed = state.setups.remove(req.id).await?;
    Ok(Json(Removed { removed }))
}

/// `POST /api/setups/default { id }`: make it its track's default.
pub async fn set_default(
    State(state): State<AppState>,
    Json(req): Json<IdRequest>,
) -> Result<Json<SetupView>, ApiError> {
    Ok(Json(state.setups.set_default(req.id).await?))
}

/// `GET /api/setups/find?path=`: where a moved score with setups may be.
pub async fn find(
    State(state): State<AppState>,
    Query(query): Query<PathQuery>,
) -> Result<Json<Candidates>, ApiError> {
    let candidates = state.setups.find(query.path).await?;
    Ok(Json(Candidates { candidates }))
}

/// `POST /api/setups/move { from, to }`: the setups follow their score.
pub async fn relocate(
    State(state): State<AppState>,
    Json(req): Json<MoveRequest>,
) -> Result<Json<Count>, ApiError> {
    let count = state.setups.relocate(req.from, &req.to).await?;
    Ok(Json(Count { count }))
}

/// `POST /api/setups/forget { path }`: forget a (gone) score's setups.
pub async fn forget(
    State(state): State<AppState>,
    Json(req): Json<PathQuery>,
) -> Result<Json<Count>, ApiError> {
    let count = state.setups.forget(req.path).await?;
    Ok(Json(Count { count }))
}
