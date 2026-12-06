//! The order a score's tracks are shown in (Part 13.2) endpoints.

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::service::track_order::OrderedTrack;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct PathQuery {
    path: String,
}

#[derive(Deserialize)]
pub struct SetRequest {
    path: String,
    tracks: Vec<OrderedTrack>,
}

/// `null`: the file's own order.
#[derive(Serialize, Debug, PartialEq)]
pub struct Order {
    tracks: Option<Vec<OrderedTrack>>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Reset {
    reset: bool,
}

/// `GET /api/track-order?path=`: `{ tracks: [{ index, name }] | null }`.
pub async fn get(
    State(state): State<AppState>,
    Query(query): Query<PathQuery>,
) -> Result<Json<Order>, ApiError> {
    let tracks = state.track_order.get(&query.path).await?;
    Ok(Json(Order { tracks }))
}

/// `POST /api/track-order { path, tracks }`: keep the order.
pub async fn set(
    State(state): State<AppState>,
    Json(req): Json<SetRequest>,
) -> Result<Json<Order>, ApiError> {
    let tracks = state.track_order.set(&req.path, req.tracks).await?;
    Ok(Json(Order {
        tracks: Some(tracks),
    }))
}

/// `POST /api/track-order/reset { path }`: back to the file's order.
pub async fn reset(
    State(state): State<AppState>,
    Json(req): Json<PathQuery>,
) -> Result<Json<Reset>, ApiError> {
    let reset = state.track_order.reset(&req.path).await?;
    Ok(Json(Reset { reset }))
}
