//! The user's bands endpoints (Part 21).

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::service::bands::{
    BandCatalog, BandEdit, LineUp, PersonEdit, SongView, StatusEdit, StatusSet, TagConversion,
};
use crate::service::favorites::Candidate;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct IdRequest {
    id: i64,
}

#[derive(Deserialize)]
pub struct PathRequest {
    path: String,
}

#[derive(Deserialize)]
pub struct SongsQuery {
    #[serde(default)]
    path: Option<String>,
}

#[derive(Deserialize)]
pub struct SongRequest {
    band: i64,
    path: String,
}

#[derive(Deserialize)]
pub struct LengthRequest {
    band: i64,
    path: String,
    /// Seconds; `null`: none typed.
    #[serde(default)]
    length_s: Option<u32>,
}

#[derive(Deserialize)]
pub struct MoveRequest {
    from: String,
    to: String,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Songs {
    songs: Vec<SongView>,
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

/// `GET /api/bands`: `{ people, bands }`, with the members and song counts.
pub async fn catalog(State(state): State<AppState>) -> Result<Json<BandCatalog>, ApiError> {
    Ok(Json(state.bands.catalog().await?))
}

/// `POST /api/bands/person { id?, name, nickname?, is_me? }`: the catalog
/// now; 409 when somebody else is shown by that name.
pub async fn save_person(
    State(state): State<AppState>,
    Json(req): Json<PersonEdit>,
) -> Result<Json<BandCatalog>, ApiError> {
    Ok(Json(state.bands.save_person(req).await?))
}

/// `POST /api/bands/person/remove { id }`: out of every band and line-up;
/// the catalog now.
pub async fn remove_person(
    State(state): State<AppState>,
    Json(req): Json<IdRequest>,
) -> Result<Json<BandCatalog>, ApiError> {
    Ok(Json(state.bands.remove_person(req.id).await?))
}

/// `POST /api/bands/band { id?, name, color?, members }`: the catalog now;
/// 409 when another band has the name.
pub async fn save_band(
    State(state): State<AppState>,
    Json(req): Json<BandEdit>,
) -> Result<Json<BandCatalog>, ApiError> {
    Ok(Json(state.bands.save_band(req).await?))
}

/// `POST /api/bands/band/remove { id }`: with its songs and line-ups; the
/// catalog now.
pub async fn remove_band(
    State(state): State<AppState>,
    Json(req): Json<IdRequest>,
) -> Result<Json<BandCatalog>, ApiError> {
    Ok(Json(state.bands.remove_band(req.id).await?))
}

/// `GET /api/bands/songs?path=`: the bands' songs with their players; with
/// a path, those of that file (one a band).
pub async fn songs(
    State(state): State<AppState>,
    Query(query): Query<SongsQuery>,
) -> Result<Json<Songs>, ApiError> {
    let songs = match query.path {
        Some(path) => state.bands.songs_of(path).await?,
        None => state.bands.songs().await?,
    };
    Ok(Json(Songs { songs }))
}

/// `POST /api/bands/players { band, path, players: [{ person, track,
/// setup? }] }`: the file's songs now.
pub async fn set_players(
    State(state): State<AppState>,
    Json(req): Json<LineUp>,
) -> Result<Json<Songs>, ApiError> {
    let songs = state.bands.set_players(req).await?;
    Ok(Json(Songs { songs }))
}

/// `POST /api/bands/status { band, paths, status }`: where the files stand
/// in the band (proposal, testing, approved, rejected, dropped; "none":
/// not its songs); `{ changed, skipped }`.
pub async fn set_status(
    State(state): State<AppState>,
    Json(req): Json<StatusEdit>,
) -> Result<Json<StatusSet>, ApiError> {
    Ok(Json(state.bands.set_status(req).await?))
}

/// `POST /api/bands/length { band, path, length_s }`: the length the band
/// plays its song in (seconds, `null` for none); the file's songs now.
pub async fn set_length(
    State(state): State<AppState>,
    Json(req): Json<LengthRequest>,
) -> Result<Json<Songs>, ApiError> {
    state
        .bands
        .set_length(req.band, req.path.clone(), req.length_s)
        .await?;
    let songs = state.bands.songs_of(req.path).await?;
    Ok(Json(Songs { songs }))
}

/// `POST /api/bands/convert-tags { band, tags: [{ tag, status }] }`: the
/// tags' files get the status in the band, the tags come off them;
/// `{ changed, skipped }`.
pub async fn convert_tags(
    State(state): State<AppState>,
    Json(req): Json<TagConversion>,
) -> Result<Json<StatusSet>, ApiError> {
    Ok(Json(state.bands.convert_tags(req).await?))
}

/// `POST /api/bands/songs/remove { band, path }`: the file's other songs.
pub async fn remove_song(
    State(state): State<AppState>,
    Json(req): Json<SongRequest>,
) -> Result<Json<Songs>, ApiError> {
    state.bands.remove_song(req.band, req.path.clone()).await?;
    let songs = state.bands.songs_of(req.path).await?;
    Ok(Json(Songs { songs }))
}

/// `GET /api/bands/find?path=`: where a song's moved file may be now.
pub async fn find(
    State(state): State<AppState>,
    Query(query): Query<PathRequest>,
) -> Result<Json<Found>, ApiError> {
    let candidates = state.bands.find(query.path).await?;
    Ok(Json(Found { candidates }))
}

/// `POST /api/bands/move { from, to }`: the songs follow their file.
pub async fn relocate(
    State(state): State<AppState>,
    Json(req): Json<MoveRequest>,
) -> Result<Json<Moved>, ApiError> {
    let moved = state.bands.relocate(req.from, &req.to).await?;
    Ok(Json(Moved { moved }))
}

/// `POST /api/bands/forget { path }`: a file gone for good, out of every
/// band.
pub async fn forget(
    State(state): State<AppState>,
    Json(req): Json<PathRequest>,
) -> Result<Json<Forgotten>, ApiError> {
    let forgotten = state.bands.forget(req.path).await?;
    Ok(Json(Forgotten { forgotten }))
}
