//! Favorites and recent files endpoints.

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::service::favorites::{Candidate, FavoriteView, RecentView};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct PathRequest {
    path: String,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Removed {
    removed: bool,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Candidates {
    candidates: Vec<Candidate>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Cleared {
    removed: usize,
}

/// `GET /api/favorites`: the favorites under the root, latest first.
pub async fn list_favorites(
    State(state): State<AppState>,
) -> Result<Json<Vec<FavoriteView>>, ApiError> {
    Ok(Json(state.favorites.list().await?))
}

/// `POST /api/favorites/add { path }`: star a score under the root.
pub async fn add_favorite(
    State(state): State<AppState>,
    Json(req): Json<PathRequest>,
) -> Result<Json<FavoriteView>, ApiError> {
    Ok(Json(state.favorites.add(&req.path).await?))
}

/// `POST /api/favorites/remove { path }`: unstar (the file may be gone).
pub async fn remove_favorite(
    State(state): State<AppState>,
    Json(req): Json<PathRequest>,
) -> Result<Json<Removed>, ApiError> {
    let removed = state.favorites.remove(req.path).await?;
    Ok(Json(Removed { removed }))
}

#[derive(Deserialize)]
pub struct FindQuery {
    path: String,
}

/// `GET /api/favorites/find?path=`: where a moved favorite may be now.
pub async fn find_favorite(
    State(state): State<AppState>,
    Query(query): Query<FindQuery>,
) -> Result<Json<Candidates>, ApiError> {
    let candidates = state.favorites.find(query.path).await?;
    Ok(Json(Candidates { candidates }))
}

#[derive(Deserialize)]
pub struct MoveRequest {
    from: String,
    to: String,
}

/// `POST /api/favorites/move { from, to }`: the favorite follows its file.
pub async fn move_favorite(
    State(state): State<AppState>,
    Json(req): Json<MoveRequest>,
) -> Result<Json<FavoriteView>, ApiError> {
    Ok(Json(state.favorites.relocate(req.from, &req.to).await?))
}

/// `GET /api/recents`: recent files under the root, newest first.
pub async fn list_recents(
    State(state): State<AppState>,
) -> Result<Json<Vec<RecentView>>, ApiError> {
    Ok(Json(state.favorites.recents().await?))
}

/// `POST /api/recents/remove { path }`.
pub async fn remove_recent(
    State(state): State<AppState>,
    Json(req): Json<PathRequest>,
) -> Result<Json<Removed>, ApiError> {
    let removed = state.favorites.remove_recent(req.path).await?;
    Ok(Json(Removed { removed }))
}

/// `POST /api/recents/clear`: forget the recent files under the root.
pub async fn clear_recents(State(state): State<AppState>) -> Result<Json<Cleared>, ApiError> {
    let removed = state.favorites.clear_recents().await?;
    Ok(Json(Cleared { removed }))
}
