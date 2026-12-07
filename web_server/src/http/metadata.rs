//! Editing score metadata in the files (Part 15) endpoints.

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::service::metadata::{FailureKind, ReadItem, SaveItem, SaveRequest};
use crate::state::AppState;

/// What this server lets clients do.
#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// Score files may be edited (`--allow-edit`).
    allow_edit: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadRequest {
    paths: Vec<String>,
}

#[derive(Serialize, Debug)]
pub struct Files<T> {
    files: Vec<T>,
}

/// `GET /api/capabilities`: `{ allow_edit }`.
pub async fn capabilities(State(state): State<AppState>) -> Json<Capabilities> {
    Json(Capabilities {
        allow_edit: state.metadata.allow_edit(),
    })
}

/// `POST /api/files/metadata/read { paths }`: `{ files: [{ path, metadata:
/// { format, fields, values, stamp } | error: { kind, detail } }] }`. A POST
/// because a batch can hold many paths.
pub async fn read(
    State(state): State<AppState>,
    Json(req): Json<ReadRequest>,
) -> Result<Json<Files<ReadItem>>, ApiError> {
    let files = state.metadata.read(req.paths).await?;
    Ok(Json(Files { files }))
}

/// `POST /api/files/metadata { paths, set, rename, stamps, musicbrainz_names,
/// dry_run, move_to_place }`: `{ files: [{ path, status, new_path?,
/// skipped?, metadata?, error?, warnings?, companions?, also_moved?,
/// removed_folders? }] }` — 403 when editing is off; 400 for `rename` with
/// `move_to_place` (moving to its place in the organizer's layout names the
/// file; its same-name companions and its artist's orphans move with it). One file that changed on disk since it was
/// read is a 409; in a batch that is its own result (`kind: conflict`),
/// the others are saved.
pub async fn save(
    State(state): State<AppState>,
    Json(req): Json<SaveRequest>,
) -> Result<Json<Files<SaveItem>>, ApiError> {
    let files = state.metadata.save(req).await?;
    if let [only] = files.as_slice()
        && let Some(failure) = &only.error
        && failure.kind == FailureKind::Conflict
    {
        return Err(ApiError::conflict(failure.detail.clone()));
    }
    Ok(Json(Files { files }))
}
