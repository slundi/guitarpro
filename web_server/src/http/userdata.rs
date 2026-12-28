//! Favorites, recent files, licks and settings endpoints.

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::http::musicbrainz::{queue_in_background, row_covers, row_matches};
use crate::service::abc::AbcText;
use crate::service::favorites::{Candidate, FavoriteView, RecentView};
use crate::service::licks::{LickView, NewLick};
use crate::service::musicbrainz::FileToLookUp;
use crate::service::settings::{Settings, SettingsUpdate};
use crate::state::AppState;
use crate::store::musicbrainz::data::PRIORITY_FAVORITE;
use crate::store::userdata::favorite_tracks::FavoriteTrack;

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
    let mut favorites = state.favorites.list().await?;
    let paths: Vec<String> = favorites
        .iter()
        .map(|favorite| favorite.path.clone())
        .collect();
    let covers = row_covers(&state, paths.clone()).await;
    let mut matches = row_matches(&state, paths).await;
    for favorite in &mut favorites {
        favorite.cover = covers.get(&favorite.path).cloned();
        if let Some(found) = matches.remove(&favorite.path) {
            favorite.year = found.year;
            favorite.length_ms = found.length_ms;
            favorite.mb_artist = found.artist;
            favorite.mb_album = found.album;
        }
    }
    Ok(Json(favorites))
}

/// `POST /api/favorites/add { path }`: star a score under the root.
pub async fn add_favorite(
    State(state): State<AppState>,
    Json(req): Json<PathRequest>,
) -> Result<Json<FavoriteView>, ApiError> {
    let added = state.favorites.add(&req.path).await?;
    // Starred: worth looking up soon (its album comes from the index).
    let starred = FileToLookUp {
        path: std::path::PathBuf::from(&added.path),
        artist: added.artist.clone(),
        album: added.album.clone(),
        title: Some(added.title.clone()),
    };
    queue_in_background(&state, PRIORITY_FAVORITE, vec![starred]);
    Ok(Json(added))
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
pub struct TrackRequest {
    path: String,
    /// 0-based track index.
    track: u8,
    /// The track's name (to find it again if the tracks are reordered).
    #[serde(default)]
    name: String,
}

/// `POST /api/favorites/tracks/add { path, track, name }`: star a track of a
/// score under the root (the score is starred too).
pub async fn add_favorite_track(
    State(state): State<AppState>,
    Json(req): Json<TrackRequest>,
) -> Result<Json<FavoriteView>, ApiError> {
    let added = state
        .favorites
        .add_track(&req.path, req.track, req.name)
        .await?;
    Ok(Json(added))
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Tracks {
    tracks: Vec<FavoriteTrack>,
}

/// `POST /api/favorites/tracks/remove { path, track }`: unstar a track (the
/// score stays a favorite); the favorite tracks left.
pub async fn remove_favorite_track(
    State(state): State<AppState>,
    Json(req): Json<TrackRequest>,
) -> Result<Json<Tracks>, ApiError> {
    let tracks = state.favorites.remove_track(req.path, req.track).await?;
    Ok(Json(Tracks { tracks }))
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

#[derive(Deserialize)]
pub struct LickAbcRequest {
    id: i64,
}

/// `GET /api/licks/abc?id=`: a lick's bars as ABC, with what it lacks.
pub async fn lick_abc(
    State(state): State<AppState>,
    Query(query): Query<LickAbcRequest>,
) -> Result<Json<AbcText>, ApiError> {
    Ok(Json(state.favorites.lick_abc(query.id).await?))
}

/// `GET /api/licks`: the licks and riffs under the root, latest first.
pub async fn list_licks(State(state): State<AppState>) -> Result<Json<Vec<LickView>>, ApiError> {
    let mut licks = state.favorites.licks().await?;
    let paths: Vec<String> = licks.iter().map(|lick| lick.path.clone()).collect();
    let covers = row_covers(&state, paths.clone()).await;
    let matches = row_matches(&state, paths).await;
    for lick in &mut licks {
        lick.cover = covers.get(&lick.path).cloned();
        // Several licks can share a score.
        if let Some(found) = matches.get(&lick.path) {
            lick.year = found.year;
            lick.length_ms = found.length_ms;
            lick.mb_artist = found.artist.clone();
            lick.mb_album = found.album.clone();
        }
    }
    Ok(Json(licks))
}

/// `POST /api/licks/add { path, track, first_bar, last_bar, kind, name? }`:
/// save bars (0-based, in either order) of a track as a lick or riff.
pub async fn add_lick(
    State(state): State<AppState>,
    Json(req): Json<NewLick>,
) -> Result<Json<LickView>, ApiError> {
    Ok(Json(state.favorites.add_lick(req).await?))
}

#[derive(Deserialize)]
pub struct IdRequest {
    id: i64,
}

/// `POST /api/licks/remove { id }`.
pub async fn remove_lick(
    State(state): State<AppState>,
    Json(req): Json<IdRequest>,
) -> Result<Json<Removed>, ApiError> {
    let removed = state.favorites.remove_lick(req.id).await?;
    Ok(Json(Removed { removed }))
}

/// `GET /api/licks/find?id=`: where a lick's moved file may be now.
pub async fn find_lick(
    State(state): State<AppState>,
    Query(query): Query<IdRequest>,
) -> Result<Json<Candidates>, ApiError> {
    let candidates = state.favorites.find_lick(query.id).await?;
    Ok(Json(Candidates { candidates }))
}

#[derive(Deserialize)]
pub struct MoveLicksRequest {
    id: i64,
    to: String,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Moved {
    moved: usize,
}

/// `POST /api/licks/move { id, to }`: every lick of that lick's file
/// follows it to `to`.
pub async fn move_licks(
    State(state): State<AppState>,
    Json(req): Json<MoveLicksRequest>,
) -> Result<Json<Moved>, ApiError> {
    let moved = state.favorites.move_licks(req.id, &req.to).await?;
    Ok(Json(Moved { moved }))
}

/// `GET /api/settings`: the settings kept in the user database, `null` for
/// the default (`{ language: "en" | "fr" | null }`).
pub async fn get_settings(State(state): State<AppState>) -> Result<Json<Settings>, ApiError> {
    Ok(Json(state.settings.get().await?))
}

/// `POST /api/settings { language? }`: change the settings given (`null`
/// goes back to the default); the settings after it.
pub async fn update_settings(
    State(state): State<AppState>,
    Json(update): Json<SettingsUpdate>,
) -> Result<Json<Settings>, ApiError> {
    Ok(Json(state.settings.update(update).await?))
}
