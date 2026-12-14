//! The user's tags endpoints (Part 14).

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::service::favorites::Candidate;
use crate::service::tags::{Applied, MissingFile, NamespaceEdit, TagCatalog};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct PathRequest {
    path: String,
}

#[derive(Deserialize)]
pub struct FilesRequest {
    paths: Vec<String>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct FileTags {
    /// The tag ids of each file with any.
    files: HashMap<String, Vec<i64>>,
}

#[derive(Deserialize)]
pub struct ApplyRequest {
    paths: Vec<String>,
    /// Tags as typed (`ambiance:calm`), created when new.
    #[serde(default)]
    add: Vec<String>,
    /// Tag ids.
    #[serde(default)]
    remove: Vec<i64>,
}

#[derive(Deserialize)]
pub struct RenameRequest {
    id: i64,
    /// As typed: another namespace moves it, another tag's name merges the
    /// two.
    name: String,
}

#[derive(Deserialize)]
pub struct IdRequest {
    id: i64,
}

#[derive(Deserialize)]
pub struct MoveRequest {
    from: String,
    to: String,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Missing {
    files: Vec<MissingFile>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Found {
    candidates: Vec<Candidate>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Moved {
    moved: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Forgotten {
    forgotten: usize,
}

/// `GET /api/tags`: `{ namespaces, tags }`, with the tags' file counts.
pub async fn catalog(State(state): State<AppState>) -> Result<Json<TagCatalog>, ApiError> {
    Ok(Json(state.tags.catalog().await?))
}

/// `POST /api/tags/files { paths }`: `{ files: { path: [tag id] } }` (a
/// POST for its length: a whole folder's files).
pub async fn of_files(
    State(state): State<AppState>,
    Json(req): Json<FilesRequest>,
) -> Result<Json<FileTags>, ApiError> {
    let files = state.tags.of_files(req.paths).await?;
    Ok(Json(FileTags { files }))
}

/// `POST /api/tags/apply { paths, add, remove }`: the catalog now, and the
/// files' tags.
pub async fn apply(
    State(state): State<AppState>,
    Json(req): Json<ApplyRequest>,
) -> Result<Json<Applied>, ApiError> {
    let applied = state.tags.apply(req.paths, req.add, req.remove).await?;
    Ok(Json(applied))
}

/// `POST /api/tags/rename { id, name }`: the catalog now.
pub async fn rename(
    State(state): State<AppState>,
    Json(req): Json<RenameRequest>,
) -> Result<Json<TagCatalog>, ApiError> {
    Ok(Json(state.tags.rename(req.id, &req.name).await?))
}

/// `POST /api/tags/remove { id }`: off every file; the catalog now.
pub async fn remove(
    State(state): State<AppState>,
    Json(req): Json<IdRequest>,
) -> Result<Json<TagCatalog>, ApiError> {
    Ok(Json(state.tags.remove(req.id).await?))
}

/// `POST /api/tags/namespace { id, name?, one_value?, color? }`: the
/// catalog now; 409 when another namespace has the name.
pub async fn update_namespace(
    State(state): State<AppState>,
    Json(req): Json<NamespaceEdit>,
) -> Result<Json<TagCatalog>, ApiError> {
    Ok(Json(state.tags.update_namespace(req).await?))
}

/// `GET /api/tags/missing`: the tagged files no longer there.
pub async fn missing(State(state): State<AppState>) -> Result<Json<Missing>, ApiError> {
    let files = state.tags.missing().await?;
    Ok(Json(Missing { files }))
}

/// `GET /api/tags/find?path=`: where a moved tagged file may be now.
pub async fn find(
    State(state): State<AppState>,
    Query(query): Query<PathRequest>,
) -> Result<Json<Found>, ApiError> {
    let candidates = state.tags.find(query.path).await?;
    Ok(Json(Found { candidates }))
}

/// `POST /api/tags/move { from, to }`: the tags follow their file.
pub async fn relocate(
    State(state): State<AppState>,
    Json(req): Json<MoveRequest>,
) -> Result<Json<Moved>, ApiError> {
    let moved = state.tags.relocate(req.from, &req.to).await?;
    Ok(Json(Moved { moved }))
}

/// `POST /api/tags/forget { path }`: the tags of a file gone for good.
pub async fn forget(
    State(state): State<AppState>,
    Json(req): Json<PathRequest>,
) -> Result<Json<Forgotten>, ApiError> {
    let forgotten = state.tags.forget(req.path).await?;
    Ok(Json(Forgotten { forgotten }))
}
