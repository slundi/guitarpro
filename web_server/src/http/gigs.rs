//! The bands' gigs endpoints (21.7).

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::service::gigs::{GigEdit, GigView, Saved};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct IdRequest {
    id: i64,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Gigs {
    gigs: Vec<GigView>,
}

/// `GET /api/gigs`: every gig by date, with its set list.
pub async fn gigs(State(state): State<AppState>) -> Result<Json<Gigs>, ApiError> {
    Ok(Json(Gigs {
        gigs: state.gigs.gigs().await?,
    }))
}

/// `POST /api/gigs/save { id?, band, venue, date, time, target_s?,
/// entries: [{ kind: "song", song } | { kind: "break", length_s, label }] }`:
/// `{ id, gigs }`.
pub async fn save(
    State(state): State<AppState>,
    Json(req): Json<GigEdit>,
) -> Result<Json<Saved>, ApiError> {
    Ok(Json(state.gigs.save(req).await?))
}

/// `POST /api/gigs/remove { id }`: the gigs left.
pub async fn remove(
    State(state): State<AppState>,
    Json(req): Json<IdRequest>,
) -> Result<Json<Gigs>, ApiError> {
    Ok(Json(Gigs {
        gigs: state.gigs.remove(req.id).await?,
    }))
}
