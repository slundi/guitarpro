//! Favorites and recent files endpoints. Only entries under the current
//! root are listed (the others stay stored, like the index's rows).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use crate::error::ApiError;
use crate::fingerprint::{Fingerprint, similarity};
use crate::library::store::fingerprints_under;
use crate::state::{AppState, SUPPORTED_EXTENSIONS, max_size_for, parse_song};
use crate::userdata::favorites::{self, Favorite, FavoriteInfo};
use crate::userdata::recents::{self, Recent};
use crate::userdata::{UserDataError, UserLibrary, unix_millis};

/// Find's threshold: the duplicate scan's default.
pub const FIND_THRESHOLD: f64 = 0.85;
/// At most this many Find candidates.
pub const FIND_LIMIT: usize = 20;

const UNAVAILABLE: &str =
    "Favorites and recent files are unavailable (their database couldn't be opened)";

fn userdata_of(state: &AppState) -> Result<Arc<UserLibrary>, ApiError> {
    state
        .userdata
        .clone()
        .ok_or_else(|| ApiError::unavailable(UNAVAILABLE))
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?
}

fn internal(err: UserDataError) -> ApiError {
    ApiError::internal(err.to_string())
}

/// A score file under the root, canonical.
fn score_under_root(root: &Path, raw: &str) -> Result<PathBuf, ApiError> {
    let path = Path::new(raw)
        .canonicalize()
        .map_err(|_| ApiError::bad_request("Invalid path", "File not found or not accessible"))?;
    if !path.starts_with(root) {
        return Err(ApiError::forbidden(
            "Path is outside the allowed root directory",
        ));
    }
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    if !SUPPORTED_EXTENSIONS.contains(&ext.as_str()) || !path.is_file() {
        return Err(ApiError::bad_request(
            "Not a score",
            format!("'{raw}' isn't a score file"),
        ));
    }
    Ok(path)
}

fn path_text(path: &Path) -> Result<&str, ApiError> {
    path.to_str()
        .ok_or_else(|| ApiError::bad_request("Invalid path", "Path isn't valid UTF-8"))
}

fn non_empty(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// What starring a file records: its title, artist and fingerprint. An
/// unreadable file is still starred, without them (Find can't follow it).
pub fn favorite_info(path: &Path) -> FavoriteInfo {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    let song = std::fs::read(path)
        .ok()
        .filter(|bytes| bytes.len() <= max_size_for(&ext))
        .and_then(|bytes| parse_song(&ext, &bytes).ok());
    match song {
        Some(song) => FavoriteInfo {
            title: song.name.trim().to_owned(),
            artist: non_empty(&song.artist),
            fingerprint: Some(Fingerprint::from_song(path, &song)),
        },
        None => FavoriteInfo {
            title: String::new(),
            artist: None,
            fingerprint: None,
        },
    }
}

/// Note that a file was opened from disk; a failure is only logged.
pub fn record_recent(userdata: &UserLibrary, path: &Path, title: &str, artist: &str) {
    let Some(text) = path.to_str() else {
        return;
    };
    let artist = non_empty(artist);
    let outcome = userdata.connect().and_then(|conn| {
        recents::record(&conn, text, title.trim(), artist.as_deref(), unix_millis())
    });
    if let Err(err) = outcome {
        tracing::warn!(path = %path.display(), "recording a recent file failed: {err}");
    }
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
        let conn = userdata.connect().map_err(internal)?;
        let all = favorites::list(&conn).map_err(internal)?;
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
    let path = score_under_root(&state.root, &req.path)?;
    let has_index = state.index.is_some();
    let view = blocking(move || {
        let text = path_text(&path)?;
        let info = favorite_info(&path);
        let conn = userdata.connect().map_err(internal)?;
        favorites::add(&conn, text, &info, unix_millis()).map_err(internal)?;
        let stored = favorites::get(&conn, text)
            .map_err(internal)?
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
        let conn = userdata.connect().map_err(internal)?;
        favorites::remove(&conn, &req.path).map_err(internal)
    })
    .await?;
    Ok(Json(Removed { removed }))
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Candidate {
    path: String,
    title: String,
    artist: Option<String>,
    /// 1.0 for the same notes.
    similarity: f64,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Candidates {
    candidates: Vec<Candidate>,
}

/// The indexed files a moved favorite (fingerprint `target`) may now be:
/// the same notes first, then similar ones (≥ [`FIND_THRESHOLD`]); files
/// gone from disk and the favorite's own path left out.
pub fn find_candidates(
    target: &Fingerprint,
    own_path: &str,
    indexed: Vec<crate::library::store::IndexedFingerprint>,
) -> Vec<Candidate> {
    let mut found: Vec<Candidate> = indexed
        .into_iter()
        .filter_map(|file| {
            let path = file.fingerprint.path.to_str()?.to_owned();
            if path == own_path || !file.fingerprint.path.is_file() {
                return None;
            }
            let score = similarity(target, &file.fingerprint);
            (score >= FIND_THRESHOLD).then(|| Candidate {
                path,
                title: file.title,
                artist: file.artist,
                similarity: (score * 1000.0).round() / 1000.0,
            })
        })
        .collect();
    found.sort_by(|left, right| {
        right
            .similarity
            .total_cmp(&left.similarity)
            .then_with(|| left.path.cmp(&right.path))
    });
    found.truncate(FIND_LIMIT);
    found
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
        let conn = userdata.connect().map_err(internal)?;
        let favorite = favorites::get(&conn, &query.path)
            .map_err(internal)?
            .ok_or_else(|| ApiError::not_found("Not a favorite"))?;
        let target = favorite.fingerprint.ok_or_else(|| {
            ApiError::bad_request(
                "Can't find this favorite",
                "It couldn't be read when starred, so there's nothing to compare",
            )
        })?;
        let index_conn = index
            .connect()
            .map_err(|err| ApiError::internal(err.to_string()))?;
        let indexed = fingerprints_under(&index_conn, &root)
            .map_err(|err| ApiError::internal(err.to_string()))?;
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
    let to = score_under_root(&state.root, &req.to)?;
    let has_index = state.index.is_some();
    let view = blocking(move || {
        let text = path_text(&to)?;
        let info = favorite_info(&to);
        let mut conn = userdata.connect().map_err(internal)?;
        if !favorites::relocate(&mut conn, &req.from, text, &info).map_err(internal)? {
            return Err(ApiError::not_found("Not a favorite"));
        }
        let moved = favorites::get(&conn, text)
            .map_err(internal)?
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
        let conn = userdata.connect().map_err(internal)?;
        Ok(recents::list(&conn)
            .map_err(internal)?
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
        let conn = userdata.connect().map_err(internal)?;
        recents::remove(&conn, &req.path).map_err(internal)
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
        let conn = userdata.connect().map_err(internal)?;
        recents::clear_where(&conn, |path| Path::new(path).starts_with(&root)).map_err(internal)
    })
    .await?;
    Ok(Json(Cleared { removed }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::store::IndexedFingerprint;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name)
    }

    #[test]
    fn favorite_info_reads_title_artist_and_fingerprint() {
        let info = favorite_info(&fixture("Demo v5.gp5"));
        assert!(!info.title.is_empty());
        assert!(info.artist.is_some());
        assert!(info.fingerprint.is_some());
    }

    #[test]
    fn an_unreadable_favorite_has_no_fingerprint() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("broken.gp5");
        std::fs::write(&path, b"nope")?;
        let info = favorite_info(&path);
        assert_eq!(
            (info.title.as_str(), info.artist, info.fingerprint),
            ("", None, None)
        );
        Ok(())
    }

    #[test]
    fn candidates_put_the_same_notes_first_and_skip_missing_files() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let demo = fixture("Demo v5.gp5");
        let target = Fingerprint::build(&demo).map_err(std::io::Error::other)?;
        let copy = dir.path().join("moved.gp5");
        std::fs::copy(&demo, &copy)?;
        let other = fixture("let-ring.gp");
        let indexed = |path: &Path, fingerprint: &Fingerprint| IndexedFingerprint {
            title: "T".to_owned(),
            artist: None,
            fingerprint: Fingerprint {
                path: path.to_path_buf(),
                ..fingerprint.clone()
            },
        };
        let other_fingerprint = Fingerprint::build(&other).map_err(std::io::Error::other)?;
        let found = find_candidates(
            &target,
            "/gone/demo.gp5",
            vec![
                indexed(&copy, &target),
                indexed(&other, &other_fingerprint),
                // In the index but deleted since.
                indexed(&dir.path().join("deleted.gp5"), &target),
                // The favorite's own (missing) path.
                indexed(Path::new("/gone/demo.gp5"), &target),
            ],
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].path, copy.to_string_lossy());
        assert_eq!(found[0].similarity, 1.0);
        Ok(())
    }

    #[test]
    fn score_paths_must_be_scores_under_the_root() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        std::fs::write(root.join("a.gp5"), b"x")?;
        std::fs::write(root.join("notes.txt"), b"x")?;
        assert!(score_under_root(&root, &root.join("a.gp5").to_string_lossy()).is_ok());
        assert!(score_under_root(&root, &root.join("notes.txt").to_string_lossy()).is_err());
        assert!(score_under_root(&root, &root.join("missing.gp5").to_string_lossy()).is_err());
        let outside = fixture("Demo v5.gp5");
        assert!(score_under_root(&root, &outside.to_string_lossy()).is_err());
        Ok(())
    }
}
