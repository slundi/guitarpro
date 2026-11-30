//! The file browser, MSCZ thumbnails from disk and the duplicate scan's
//! endpoint (the scan itself is [`crate::duplicates`]).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use axum::Json;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::Response;
use guitarpro::io::mscz::read_container;
use serde::{Deserialize, Serialize};

use super::blocking;
use super::sse::{self, EventStream, send_event};
use crate::duplicates::{self, DupGroup, ScanOptions};
use crate::error::{ApiError, ServiceError};
use crate::paths::RootedPath;
use crate::scores::is_score_file;
use crate::state::AppState;

// ── File browser ─────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct ListQuery {
    path: Option<String>,
}

#[derive(Serialize)]
pub struct FileEntry {
    name: String,
    path: String,
    size: u64,
    modified: u64,
    is_dir: bool,
}

#[derive(Serialize)]
pub struct ListResponse {
    current: String,
    entries: Vec<FileEntry>,
}

/// `GET /api/files`: one folder's subfolders and scores. The `read_dir` and
/// a `stat` per entry run off the async workers (slow on network mounts).
pub async fn list(
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> Result<Json<ListResponse>, ApiError> {
    let root = state.root.clone();
    blocking(move || list_dir(&root, query.path.as_deref()))
        .await
        .map(Json)
}

/// The folder `path` (the root when absent or empty): folders first, then
/// scores, each sorted by name; hidden entries left out.
fn list_dir(root: &Path, path: Option<&str>) -> Result<ListResponse, ApiError> {
    let base = match path {
        Some(path) if !path.is_empty() => RootedPath::directory(root, path)?,
        _ => RootedPath::directory(root, root)?,
    };

    let mut dirs: Vec<FileEntry> = Vec::new();
    let mut files: Vec<FileEntry> = Vec::new();

    let read_dir = fs::read_dir(&base).map_err(|source| ServiceError::Read {
        path: base.to_path_buf(),
        source,
    })?;

    for entry in read_dir.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Some((metadata, resolved)) = resolve_entry(&entry, root) else {
            continue;
        };

        let file_entry = FileEntry {
            name,
            path: entry.path().to_string_lossy().into_owned(),
            size: metadata.len(),
            modified: metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |elapsed| elapsed.as_secs()),
            is_dir: metadata.is_dir(),
        };
        if file_entry.is_dir {
            dirs.push(file_entry);
        } else if is_score_file(&resolved) {
            files.push(file_entry);
        }
    }

    dirs.sort_by(|left, right| left.name.cmp(&right.name));
    files.sort_by(|left, right| left.name.cmp(&right.name));
    dirs.extend(files);

    Ok(ListResponse {
        current: base.to_string_lossy().into_owned(),
        entries: dirs,
    })
}

/// A listed entry's metadata and the path it stands for. A symlink is
/// followed (its target's metadata and path); one whose target is missing or
/// outside `root` gives `None`, since opening it would be refused.
fn resolve_entry(entry: &fs::DirEntry, root: &Path) -> Option<(fs::Metadata, PathBuf)> {
    if !entry.file_type().ok()?.is_symlink() {
        return Some((entry.metadata().ok()?, entry.path()));
    }
    let target = RootedPath::resolve(root, entry.path()).ok()?;
    Some((fs::metadata(&target).ok()?, target.into_path_buf()))
}

// ── Thumbnail preview (MSCZ only) ─────────────────────────────────────────────

#[derive(Deserialize)]
pub struct ThumbnailQuery {
    path: String,
}

/// Serve the PNG thumbnail embedded in an MSCZ file addressed by absolute
/// path. The path must live under `--root`; anything else returns 403.
/// Returns 404 for non-MSCZ paths or MSCZ archives that carry no thumbnail.
pub async fn thumbnail(
    State(state): State<AppState>,
    Query(query): Query<ThumbnailQuery>,
) -> Result<Response, ApiError> {
    // Reading and unzipping the archive run off the async workers.
    let root = state.root.clone();
    let png = blocking(move || mscz_thumbnail(&root, &query.path)).await?;

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/png")
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        .body(Body::from(png))
        .map_err(|e| ApiError::internal(e.to_string()))
}

fn mscz_thumbnail(root: &Path, path: &str) -> Result<Vec<u8>, ApiError> {
    let file = RootedPath::resolve(root, path)?;
    let is_mscz = file
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mscz"));
    if !is_mscz {
        return Err(ApiError::not_found(
            "Thumbnail preview only available for MSCZ files",
        ));
    }

    let bytes = fs::read(&file).map_err(|source| ServiceError::Read {
        path: file.to_path_buf(),
        source,
    })?;
    let archive =
        read_container(&bytes).map_err(|e| ApiError::bad_request("MSCZ error", e.to_string()))?;

    archive
        .thumbnail_entry()
        .map(|entry| entry.data.clone())
        .ok_or_else(|| ApiError::not_found("Archive has no embedded thumbnail"))
}

// ── Duplicate scanner ─────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct DupRequest {
    dir: String,
    #[serde(default = "default_threshold")]
    threshold: f64,
    #[serde(default)]
    recursive: bool,
}

fn default_threshold() -> f64 {
    0.85
}

/// The scan's server-sent events.
#[derive(Serialize, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
enum SseMsg {
    Progress {
        file: String,
        current: usize,
        total: usize,
    },
    Result {
        groups: Vec<DupGroup>,
    },
    Error {
        message: String,
    },
}

/// `POST /api/duplicates`: scan a folder, streaming progress and the result
/// as SSE. 409 while another scan is going; the scan stops when the client
/// goes away.
pub async fn duplicates(
    State(state): State<AppState>,
    Json(req): Json<DupRequest>,
) -> Result<EventStream, ApiError> {
    let dir = RootedPath::directory(&state.root, &req.dir)?;

    // One scan at a time, like index runs: each parses a whole folder.
    let permit = Arc::clone(&state.dup_scan)
        .try_acquire_owned()
        .map_err(|_| ApiError::conflict("A duplicate scan is already in progress"))?;

    let options = ScanOptions {
        threshold: req.threshold,
        recursive: req.recursive,
    };
    let index = state.index.clone();
    let (tx, stream) = sse::channel();

    tokio::task::spawn_blocking(move || {
        // A closed stream (the tab was closed, the scan cancelled) stops it.
        let outcome = duplicates::scan(&dir, options, index.as_deref(), |file, current, total| {
            send_event(
                &tx,
                &SseMsg::Progress {
                    file: file.to_string_lossy().into_owned(),
                    current,
                    total,
                },
            )
        });
        // The slot is freed before the last event, so a client that reacts
        // to it can start another scan.
        drop(permit);
        let last = match outcome {
            Ok(Some(groups)) => SseMsg::Result { groups },
            Ok(None) => return,
            Err(err) => SseMsg::Error {
                message: err.to_string(),
            },
        };
        send_event(&tx, &last);
    });

    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_listing_puts_folders_first_and_skips_the_rest() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        fs::create_dir_all(root.join("b-folder"))?;
        fs::create_dir_all(root.join(".git"))?;
        fs::write(root.join("song.GP5"), b"x")?;
        fs::write(root.join("a.mscz"), b"x")?;
        fs::write(root.join("notes.txt"), b"x")?;
        fs::write(root.join(".hidden.gp5"), b"x")?;

        let listing = list_dir(&root, None).map_err(|_| "list failed")?;
        let names: Vec<(&str, bool)> = listing
            .entries
            .iter()
            .map(|entry| (entry.name.as_str(), entry.is_dir))
            .collect();
        assert_eq!(
            names,
            [("b-folder", true), ("a.mscz", false), ("song.GP5", false)]
        );
        assert_eq!(listing.current, root.to_string_lossy());
        // An empty path is the root too.
        assert_eq!(
            list_dir(&root, Some(""))
                .map_err(|_| "list failed")?
                .entries
                .len(),
            3
        );
        Ok(())
    }

    #[test]
    fn the_listing_refuses_files_and_paths_outside_the_root() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.join("root");
        fs::create_dir_all(&root)?;
        fs::write(root.join("song.gp5"), b"x")?;
        let status = |path: &Path| {
            list_dir(&root, path.to_str())
                .err()
                .map(|err| axum::response::IntoResponse::into_response(err).status())
        };
        assert_eq!(
            status(&root.join("song.gp5")),
            Some(StatusCode::BAD_REQUEST)
        );
        assert_eq!(status(dir.path()), Some(StatusCode::FORBIDDEN));
        assert_eq!(status(&root.join("missing")), Some(StatusCode::BAD_REQUEST));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_listed_only_when_their_target_is_under_the_root()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir()?;
        let base = dir.path().canonicalize()?;
        let root = base.join("root");
        fs::create_dir_all(root.join("real"))?;
        fs::write(root.join("real/song.gp5"), b"x")?;
        fs::write(root.join("data.bin"), b"x")?;
        fs::write(base.join("outside.gp5"), b"x")?;
        symlink(root.join("real"), root.join("linked-folder"))?;
        symlink(root.join("real/song.gp5"), root.join("linked.gp5"))?;
        symlink(base.join("outside.gp5"), root.join("escape.gp5"))?;
        // Named like a score, but the target isn't one.
        symlink(root.join("data.bin"), root.join("fake.gp5"))?;
        symlink(root.join("gone"), root.join("dangling.gp5"))?;

        let listing = list_dir(&root, None).map_err(|_| "list failed")?;
        let names: Vec<&str> = listing
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, ["linked-folder", "real", "linked.gp5"]);
        Ok(())
    }

    #[test]
    fn a_thumbnail_needs_an_mscz_with_one() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        fs::write(root.join("song.gp5"), b"x")?;
        fs::write(root.join("broken.mscz"), b"not a zip")?;
        let status = |name: &str| {
            mscz_thumbnail(&root, &root.join(name).to_string_lossy())
                .err()
                .map(|err| axum::response::IntoResponse::into_response(err).status())
        };
        assert_eq!(status("song.gp5"), Some(StatusCode::NOT_FOUND));
        assert_eq!(status("broken.mscz"), Some(StatusCode::BAD_REQUEST));
        assert_eq!(status("missing.mscz"), Some(StatusCode::BAD_REQUEST));
        Ok(())
    }

    #[test]
    fn scan_events_are_tagged_json() -> Result<(), serde_json::Error> {
        let progress = serde_json::to_value(SseMsg::Progress {
            file: "a.gp5".to_owned(),
            current: 1,
            total: 2,
        })?;
        assert_eq!(progress["type"], "progress");
        assert_eq!(progress["current"], 1);
        let error = serde_json::to_value(SseMsg::Error {
            message: "nope".to_owned(),
        })?;
        assert_eq!(error["type"], "error");
        let result = serde_json::to_value(SseMsg::Result { groups: vec![] })?;
        assert_eq!(result["type"], "result");
        assert!(result["groups"].is_array());
        Ok(())
    }

    #[tokio::test]
    async fn a_second_duplicate_scan_is_refused_while_one_runs() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let state = AppState::new(root.clone());
        let request = || {
            Json(DupRequest {
                dir: root.to_string_lossy().into_owned(),
                threshold: 0.85,
                recursive: false,
            })
        };
        let status = |outcome: Result<EventStream, ApiError>| {
            outcome
                .err()
                .map(|err| axum::response::IntoResponse::into_response(err).status())
        };

        // A scan in progress holds the slot.
        let running = Arc::clone(&state.dup_scan).try_acquire_owned();
        assert!(running.is_ok());
        assert_eq!(
            status(duplicates(State(state.clone()), request()).await),
            Some(StatusCode::CONFLICT)
        );
        // Once it's over, a new scan starts.
        drop(running);
        assert_eq!(
            status(duplicates(State(state.clone()), request()).await),
            None
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_duplicate_scan_needs_a_folder_under_the_root() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.join("root");
        fs::create_dir_all(&root)?;
        let state = AppState::new(root.clone());
        let scan = |dir: &Path| {
            duplicates(
                State(state.clone()),
                Json(DupRequest {
                    dir: dir.to_string_lossy().into_owned(),
                    threshold: 0.85,
                    recursive: false,
                }),
            )
        };
        let status = |outcome: Result<EventStream, ApiError>| {
            outcome
                .err()
                .map(|err| axum::response::IntoResponse::into_response(err).status())
        };
        assert_eq!(status(scan(dir.path()).await), Some(StatusCode::FORBIDDEN));
        assert_eq!(
            status(scan(&root.join("missing")).await),
            Some(StatusCode::BAD_REQUEST)
        );
        // A refused request leaves the slot free.
        assert!(state.dup_scan.try_acquire().is_ok());
        Ok(())
    }
}
