//! The user's gear (Part 12.1) endpoints.

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::service::gear::{GearKind, GearSpec, GearView, NewGear};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct IdRequest {
    id: i64,
}

/// Fields spelled out, like the presets' and setups' (where `flatten`
/// can't read maps keyed by control id).
#[derive(Deserialize)]
pub struct UpdateRequest {
    id: i64,
    kind: GearKind,
    name: String,
    #[serde(default)]
    spec: GearSpec,
}

#[derive(Deserialize)]
pub struct DuplicateRequest {
    id: i64,
    /// The copy's name, in the client's language ("PRS (copy)").
    name: String,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Removed {
    removed: bool,
}

/// `GET /api/gear`: every item, by kind then name.
pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<GearView>>, ApiError> {
    Ok(Json(state.gear.list().await?))
}

/// `POST /api/gear/add { kind, name, spec }`.
pub async fn add(
    State(state): State<AppState>,
    Json(new): Json<NewGear>,
) -> Result<Json<GearView>, ApiError> {
    Ok(Json(state.gear.add(new).await?))
}

/// `POST /api/gear/update { id, kind, name, spec }`: replace an item.
pub async fn update(
    State(state): State<AppState>,
    Json(req): Json<UpdateRequest>,
) -> Result<Json<GearView>, ApiError> {
    let gear = NewGear {
        kind: req.kind,
        name: req.name,
        spec: req.spec,
    };
    Ok(Json(state.gear.update(req.id, gear).await?))
}

/// `POST /api/gear/remove { id }`.
pub async fn remove(
    State(state): State<AppState>,
    Json(req): Json<IdRequest>,
) -> Result<Json<Removed>, ApiError> {
    let removed = state.gear.remove(req.id).await?;
    Ok(Json(Removed { removed }))
}

/// `POST /api/gear/duplicate { id, name }`: a copy under `name` (" 2", " 3"…
/// added when taken).
pub async fn duplicate(
    State(state): State<AppState>,
    Json(req): Json<DuplicateRequest>,
) -> Result<Json<GearView>, ApiError> {
    Ok(Json(state.gear.duplicate(req.id, req.name).await?))
}
