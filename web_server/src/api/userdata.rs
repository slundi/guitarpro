//! Favorites and recent files endpoints. Only entries under the current
//! root are listed (the others stay stored, like the index's rows).

use std::path::Path;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use super::blocking;
use crate::error::ApiError;
use crate::library::store::fingerprints_under;
use crate::paths::RootedPath;
use crate::state::AppState;
use crate::userdata::favorites::{self, Candidate, Favorite, FavoriteInfo, find_candidates};
use crate::userdata::recents::{self, Recent};
use crate::userdata::{UserLibrary, unix_millis};

const UNAVAILABLE: &str =
    "Favorites and recent files are unavailable (their database couldn't be opened)";

fn userdata_of(state: &AppState) -> Result<Arc<UserLibrary>, ApiError> {
    state
        .userdata
        .clone()
        .ok_or_else(|| ApiError::unavailable(UNAVAILABLE))
}

fn path_text(path: &Path) -> Result<&str, ApiError> {
    path.to_str()
        .ok_or_else(|| ApiError::bad_request("Invalid path", "Path isn't valid UTF-8"))
}

// ── Favorites ─────────────────────────────────────────────────────────────────

#[derive(Serialize, Debug, PartialEq)]
pub struct FavoriteView {
    path: String,
    title: String,
    artist: Option<String>,
    /// Milliseconds since the Unix epoch.
    added_at: i64,
    /// The file is still there.
    exists: bool,
    /// Find can look for it: it has a fingerprint and the server an index.
    can_find: bool,
}

fn favorite_view(favorite: Favorite, has_index: bool) -> FavoriteView {
    let exists = Path::new(&favorite.path).is_file();
    FavoriteView {
        exists,
        can_find: has_index && favorite.fingerprint.is_some(),
        path: favorite.path,
        title: favorite.title,
        artist: favorite.artist,
        added_at: favorite.added_at,
    }
}

/// `GET /api/favorites`: the favorites under the root, latest first.
pub async fn list_favorites(
    State(state): State<AppState>,
) -> Result<Json<Vec<FavoriteView>>, ApiError> {
    let userdata = userdata_of(&state)?;
    let has_index = state.index.is_some();
    let root = state.root.clone();
    let listed = blocking(move || {
        let conn = userdata.connect()?;
        let all = favorites::list(&conn)?;
        Ok(all
            .into_iter()
            .filter(|favorite| Path::new(&favorite.path).starts_with(&root))
            .map(|favorite| favorite_view(favorite, has_index))
            .collect())
    })
    .await?;
    Ok(Json(listed))
}

#[derive(Deserialize)]
pub struct PathRequest {
    path: String,
}

/// `POST /api/favorites/add { path }`: star a score under the root.
pub async fn add_favorite(
    State(state): State<AppState>,
    Json(req): Json<PathRequest>,
) -> Result<Json<FavoriteView>, ApiError> {
    let userdata = userdata_of(&state)?;
    let path = RootedPath::score_file(&state.root, &req.path)?.into_path_buf();
    let has_index = state.index.is_some();
    let view = blocking(move || {
        let text = path_text(&path)?;
        let info = FavoriteInfo::of_file(&path);
        let conn = userdata.connect()?;
        favorites::add(&conn, text, &info, unix_millis())?;
        let stored = favorites::get(&conn, text)?
            .ok_or_else(|| ApiError::internal("favorite not stored"))?;
        Ok(favorite_view(stored, has_index))
    })
    .await?;
    Ok(Json(view))
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Removed {
    removed: bool,
}

/// `POST /api/favorites/remove { path }`: unstar (the file may be gone).
pub async fn remove_favorite(
    State(state): State<AppState>,
    Json(req): Json<PathRequest>,
) -> Result<Json<Removed>, ApiError> {
    let userdata = userdata_of(&state)?;
    let removed = blocking(move || {
        let conn = userdata.connect()?;
        Ok(favorites::remove(&conn, &req.path)?)
    })
    .await?;
    Ok(Json(Removed { removed }))
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Candidates {
    candidates: Vec<Candidate>,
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
    let userdata = userdata_of(&state)?;
    let index = state.index.clone().ok_or_else(|| {
        ApiError::unavailable("Find needs the library index, which is disabled (--no-index)")
    })?;
    let root = state.root.clone();
    let candidates = blocking(move || {
        let conn = userdata.connect()?;
        let favorite = favorites::get(&conn, &query.path)?
            .ok_or_else(|| ApiError::not_found("Not a favorite"))?;
        let target = favorite.fingerprint.ok_or_else(|| {
            ApiError::bad_request(
                "Can't find this favorite",
                "It couldn't be read when starred, so there's nothing to compare",
            )
        })?;
        let index_conn = index.connect()?;
        let indexed = fingerprints_under(&index_conn, &root)?;
        Ok(find_candidates(&target, &favorite.path, indexed))
    })
    .await?;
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
    let userdata = userdata_of(&state)?;
    let to = RootedPath::score_file(&state.root, &req.to)?.into_path_buf();
    let has_index = state.index.is_some();
    let view = blocking(move || {
        let text = path_text(&to)?;
        let info = FavoriteInfo::of_file(&to);
        let mut conn = userdata.connect()?;
        if !favorites::relocate(&mut conn, &req.from, text, &info)? {
            return Err(ApiError::not_found("Not a favorite"));
        }
        let moved = favorites::get(&conn, text)?
            .ok_or_else(|| ApiError::internal("favorite not stored"))?;
        Ok(favorite_view(moved, has_index))
    })
    .await?;
    Ok(Json(view))
}

// ── Recent files ──────────────────────────────────────────────────────────────

#[derive(Serialize, Debug, PartialEq)]
pub struct RecentView {
    path: String,
    title: String,
    artist: Option<String>,
    /// Milliseconds since the Unix epoch.
    opened_at: i64,
    exists: bool,
}

fn recent_view(recent: Recent) -> RecentView {
    RecentView {
        exists: Path::new(&recent.path).is_file(),
        path: recent.path,
        title: recent.title,
        artist: recent.artist,
        opened_at: recent.opened_at,
    }
}

/// `GET /api/recents`: recent files under the root, newest first.
pub async fn list_recents(
    State(state): State<AppState>,
) -> Result<Json<Vec<RecentView>>, ApiError> {
    let userdata = userdata_of(&state)?;
    let root = state.root.clone();
    let listed = blocking(move || {
        let conn = userdata.connect()?;
        Ok(recents::list(&conn)?
            .into_iter()
            .filter(|recent| Path::new(&recent.path).starts_with(&root))
            .map(recent_view)
            .collect())
    })
    .await?;
    Ok(Json(listed))
}

/// `POST /api/recents/remove { path }`.
pub async fn remove_recent(
    State(state): State<AppState>,
    Json(req): Json<PathRequest>,
) -> Result<Json<Removed>, ApiError> {
    let userdata = userdata_of(&state)?;
    let removed = blocking(move || {
        let conn = userdata.connect()?;
        Ok(recents::remove(&conn, &req.path)?)
    })
    .await?;
    Ok(Json(Removed { removed }))
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Cleared {
    removed: usize,
}

/// `POST /api/recents/clear`: forget the recent files under the root.
pub async fn clear_recents(State(state): State<AppState>) -> Result<Json<Cleared>, ApiError> {
    let userdata = userdata_of(&state)?;
    let root = state.root.clone();
    let removed = blocking(move || {
        let conn = userdata.connect()?;
        Ok(recents::clear_where(&conn, |path| {
            Path::new(path).starts_with(&root)
        })?)
    })
    .await?;
    Ok(Json(Cleared { removed }))
}
