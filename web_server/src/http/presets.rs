//! Presets (Part 12.2) endpoints.

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::service::presets::{NewPreset, PresetSpec, PresetView};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct IdRequest {
    id: i64,
}

/// Fields spelled out: `#[serde(flatten)]` can't read the values' maps
/// keyed by control id (serde buffers them with string keys).
#[derive(Deserialize)]
pub struct UpdateRequest {
    id: i64,
    name: String,
    #[serde(default)]
    spec: PresetSpec,
}

#[derive(Deserialize)]
pub struct DuplicateRequest {
    id: i64,
    /// The copy's name, in the client's language ("Crunch (copy)").
    name: String,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Removed {
    removed: bool,
}

/// `GET /api/presets`: every preset, by name.
pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<PresetView>>, ApiError> {
    Ok(Json(state.presets.list().await?))
}

/// `POST /api/presets/add { name, spec: { instrument?, chain, notes } }`.
pub async fn add(
    State(state): State<AppState>,
    Json(new): Json<NewPreset>,
) -> Result<Json<PresetView>, ApiError> {
    Ok(Json(state.presets.add(new).await?))
}

/// `POST /api/presets/update { id, name, spec }`: replace a preset.
pub async fn update(
    State(state): State<AppState>,
    Json(req): Json<UpdateRequest>,
) -> Result<Json<PresetView>, ApiError> {
    let preset = NewPreset {
        name: req.name,
        spec: req.spec,
    };
    Ok(Json(state.presets.update(req.id, preset).await?))
}

/// `POST /api/presets/remove { id }`.
pub async fn remove(
    State(state): State<AppState>,
    Json(req): Json<IdRequest>,
) -> Result<Json<Removed>, ApiError> {
    let removed = state.presets.remove(req.id).await?;
    Ok(Json(Removed { removed }))
}

/// `POST /api/presets/duplicate { id, name }`.
pub async fn duplicate(
    State(state): State<AppState>,
    Json(req): Json<DuplicateRequest>,
) -> Result<Json<PresetView>, ApiError> {
    Ok(Json(state.presets.duplicate(req.id, req.name).await?))
}
