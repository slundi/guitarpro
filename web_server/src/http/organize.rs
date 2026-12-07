//! Organizing the library into a folder layout (Part 16) endpoints.

use axum::Json;
use axum::extract::State;

use crate::http::error::ApiError;
use crate::service::organize::{ApplyRequest, ApplyStatus, OrganizePlan, PlanRequest};
use crate::state::AppState;

/// Largest `apply` body: [`crate::service::organize::MAX_MOVES`] moves with
/// their companions.
pub const MAX_APPLY_BODY: usize = 64 * 1024 * 1024;

/// `POST /api/organize/plan { path? }`: where each score of the folder (the
/// whole library without `path`) would go — `{ scope, layout,
/// orphan_folder, move_companions, items: [{ path, new_path?, status: move
/// | clash | cannot_place, names, sources, orphan, outside_scope?,
/// long_path?, companions?, stamp }], left_behind, counts, library_counted
/// }`. Nothing moves. 403 when editing is off.
pub async fn plan(
    State(state): State<AppState>,
    Json(req): Json<PlanRequest>,
) -> Result<Json<OrganizePlan>, ApiError> {
    Ok(Json(state.organize.plan(req).await?))
}

/// `POST /api/organize/apply { path?, moves: [{ path, new_path, stamp,
/// companions? }] }`: start moving those scores (and their companions) in
/// the background; answers the status (`running`). A file changed since
/// its plan is skipped; a name taken meanwhile gets the next free one.
/// 403 when editing is off, 400 with no file, 409 while a run goes on.
pub async fn apply(
    State(state): State<AppState>,
    Json(req): Json<ApplyRequest>,
) -> Result<Json<ApplyStatus>, ApiError> {
    Ok(Json(state.organize.apply(req).await?))
}

/// `GET /api/organize/status`: `{ running, done, total, moved, not_moved,
/// current?, result? }` — `result` (`{ moved, not_moved, removed_folders,
/// kept_folders, cancelled }`) once the run ended, until the next one.
pub async fn status(State(state): State<AppState>) -> Result<Json<ApplyStatus>, ApiError> {
    Ok(Json(state.organize.status()?))
}

/// `POST /api/organize/cancel`: stop the run after the file it is moving.
pub async fn cancel(State(state): State<AppState>) -> Result<Json<ApplyStatus>, ApiError> {
    Ok(Json(state.organize.cancel()?))
}
