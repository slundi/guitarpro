//! Organizing the library into a folder layout (Part 16) endpoints.

use axum::Json;
use axum::extract::State;

use crate::http::error::ApiError;
use crate::service::organize::{OrganizePlan, PlanRequest};
use crate::state::AppState;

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
