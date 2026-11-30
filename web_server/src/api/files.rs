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
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::blocking;
use super::sse::{self, EventStream, send_event};
use crate::error::ApiError;
use crate::fingerprint::{Fingerprint, find_groups, similarity};
use crate::library::record::build_entry;
use crate::library::store::{stored_fingerprint, write_entry};
use crate::library::walk::{Candidate, walk_dir};
use crate::library::{IndexError, LibraryIndex, unix_now};
use crate::state::{AppState, SUPPORTED_EXTENSIONS};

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

fn list_dir(root: &Path, path: Option<&str>) -> Result<ListResponse, ApiError> {
    let base = match path {
        Some(p) if !p.is_empty() => {
            let p = Path::new(p)
                .canonicalize()
                .map_err(|_| ApiError::bad_request("Invalid path", "Path not found"))?;
            if !p.starts_with(root) {
                return Err(ApiError::forbidden(
                    "Path is outside the allowed root directory",
                ));
            }
            p
        }
        _ => root
            .canonicalize()
            .map_err(|e| ApiError::bad_request("Root unavailable", e.to_string()))?,
    };

    if !base.is_dir() {
        return Err(ApiError::bad_request(
            "Not a directory",
            "Path is not a directory",
        ));
    }

    let mut dirs: Vec<FileEntry> = Vec::new();
    let mut files: Vec<FileEntry> = Vec::new();

    let read_dir = fs::read_dir(&base)
        .map_err(|e| ApiError::bad_request("Cannot read directory", e.to_string()))?;

    for entry_result in read_dir {
        let entry = match entry_result {
            Ok(e) => e,
            Err(_) => continue,
        };

        let name = entry.file_name();
        let name_str = match name.to_str() {
            Some(s) => s.to_string(),
            None => continue,
        };

        // Skip hidden entries
        if name_str.starts_with('.') {
            continue;
        }

        let Some((metadata, resolved)) = resolve_entry(&entry, root) else {
            continue;
        };

        let path_str = entry.path().to_string_lossy().into_owned();
        let size = metadata.len();
        let modified = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);

        if metadata.is_dir() {
            dirs.push(FileEntry {
                name: name_str,
                path: path_str,
                size,
                modified,
                is_dir: true,
            });
        } else if is_gp_file(&resolved) {
            files.push(FileEntry {
                name: name_str,
                path: path_str,
                size,
                modified,
                is_dir: false,
            });
        }
    }

    dirs.sort_by(|a, b| a.name.cmp(&b.name));
    files.sort_by(|a, b| a.name.cmp(&b.name));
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
    let target = entry.path().canonicalize().ok()?;
    if !target.starts_with(root) {
        return None;
    }
    Some((fs::metadata(&target).ok()?, target))
}

fn is_gp_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| SUPPORTED_EXTENSIONS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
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
    let canonical = Path::new(path)
        .canonicalize()
        .map_err(|_| ApiError::bad_request("Invalid path", "File not found"))?;
    if !canonical.starts_with(root) {
        return Err(ApiError::forbidden(
            "Path is outside the allowed root directory",
        ));
    }

    let ext = canonical
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    if ext != "mscz" {
        return Err(ApiError::not_found(
            "Thumbnail preview only available for MSCZ files",
        ));
    }

    let bytes =
        fs::read(&canonical).map_err(|e| ApiError::bad_request("Read error", e.to_string()))?;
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

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DupFile {
    path: String,
    name: String,
    similarity: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DupGroup {
    files: Vec<DupFile>,
}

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

pub async fn duplicates(
    State(state): State<AppState>,
    Json(req): Json<DupRequest>,
) -> Result<EventStream, ApiError> {
    let dir_path = Path::new(&req.dir)
        .canonicalize()
        .map_err(|_| ApiError::bad_request("Invalid directory", "Directory not found"))?;

    if !dir_path.starts_with(&state.root) {
        return Err(ApiError::forbidden(
            "Path is outside the allowed root directory",
        ));
    }

    if !dir_path.is_dir() {
        return Err(ApiError::bad_request(
            "Not a directory",
            "Path is not a directory",
        ));
    }

    // One scan at a time, like index runs: each parses a whole folder.
    let permit = Arc::clone(&state.dup_scan)
        .try_acquire_owned()
        .map_err(|_| ApiError::conflict("A duplicate scan is already in progress"))?;

    let threshold = req.threshold.clamp(0.0, 1.0);
    let recursive = req.recursive;
    let index = state.index.clone();

    let (tx, stream) = sse::channel();

    tokio::task::spawn_blocking(move || {
        // A closed stream (the tab was closed, the scan cancelled) stops it.
        let last = run_dup_scan(dir_path, threshold, recursive, index.as_deref(), |msg| {
            send_event(&tx, &msg)
        });
        // The slot is freed before the last event, so a client that reacts
        // to it can start another scan.
        drop(permit);
        if let Some(msg) = last {
            send_event(&tx, &msg);
        }
    });

    Ok(stream)
}

/// A file's fingerprint through the index: the stored one when the file
/// hasn't changed since it was indexed, else the file is parsed and
/// indexed (stored even when unreadable, with its error).
fn fingerprint_with_index(conn: &Connection, candidate: &Candidate) -> Option<Fingerprint> {
    let path = candidate.path.as_path();
    match stored_fingerprint(conn, path, candidate.size, candidate.mtime) {
        Ok(Some(stored)) => return Some(stored),
        Ok(None) => {}
        Err(err) => tracing::warn!(path = %path.display(), "reading the index failed: {err}"),
    }
    let entry = build_entry(candidate.clone());
    let stored = conn
        .unchecked_transaction()
        .map_err(IndexError::from)
        .and_then(|tx| {
            write_entry(&tx, &entry, unix_now())?;
            tx.commit().map_err(IndexError::from)
        });
    if let Err(err) = stored {
        tracing::warn!(path = %path.display(), "indexing failed: {err}");
    }
    entry.outcome.ok().map(|record| record.fingerprint)
}

/// Scan `dir`, reporting progress through `emit`, and return the last
/// message (the result, or the error). When `emit` returns `false` (nobody
/// is listening any more) the scan stops and returns `None`.
fn run_dup_scan(
    dir: PathBuf,
    threshold: f64,
    recursive: bool,
    index: Option<&LibraryIndex>,
    mut emit: impl FnMut(SseMsg) -> bool,
) -> Option<SseMsg> {
    // Same walk as the index: hidden entries skipped, symlinked folders not
    // entered, and only an unreadable `dir` itself is fatal.
    let files = match walk_dir(&dir, recursive) {
        Ok(f) => f,
        Err(e) => {
            return Some(SseMsg::Error {
                message: e.to_string(),
            });
        }
    };

    // Without a usable index, every file is parsed as before.
    let conn = index.and_then(|index| {
        index
            .connect()
            .map_err(|err| tracing::warn!("duplicate scan without the index: {err}"))
            .ok()
    });

    let total = files.len();
    let mut fps: Vec<Fingerprint> = Vec::with_capacity(total);

    for (position, candidate) in files.iter().enumerate() {
        let listening = emit(SseMsg::Progress {
            file: candidate.path.to_string_lossy().into_owned(),
            current: position + 1,
            total,
        });
        if !listening {
            tracing::info!(dir = %dir.display(), "duplicate scan cancelled");
            return None;
        }

        let fingerprint = match &conn {
            Some(conn) => fingerprint_with_index(conn, candidate),
            // Unparsable files are skipped silently.
            None => Fingerprint::build(&candidate.path).ok(),
        };
        fps.extend(fingerprint);
    }

    let groups = find_groups(&fps, threshold);

    let dup_groups: Vec<DupGroup> = groups
        .iter()
        .map(|group| DupGroup {
            files: group
                .iter()
                .enumerate()
                .map(|(rank, &idx)| {
                    let score = if rank == 0 {
                        1.0
                    } else {
                        similarity(&fps[group[0]], &fps[idx])
                    };
                    let path = fps[idx].path.to_string_lossy().into_owned();
                    let name = fps[idx]
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.clone());
                    DupFile {
                        path,
                        name,
                        similarity: (score * 1000.0).round() / 1000.0,
                    }
                })
                .collect(),
        })
        .collect();

    Some(SseMsg::Result { groups: dup_groups })
}

#[cfg(test)]
mod scan_tests {
    use super::*;
    use std::io;

    fn scan(dir: &Path, index: Option<Arc<LibraryIndex>>) -> Vec<SseMsg> {
        let mut events = Vec::new();
        let last = run_dup_scan(dir.to_path_buf(), 0.85, false, index.as_deref(), |msg| {
            events.push(msg);
            true
        });
        events.extend(last);
        events
    }

    fn group_count(events: &[SseMsg]) -> Option<usize> {
        events.iter().find_map(|event| match event {
            SseMsg::Result { groups } => Some(groups.len()),
            _ => None,
        })
    }

    fn copy_demo(to: &Path) -> io::Result<()> {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        fs::copy(from, to).map(|_| ())
    }

    #[test]
    fn without_an_index_copies_are_found() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        copy_demo(&dir.path().join("a.gp5"))?;
        copy_demo(&dir.path().join("b.gp5"))?;
        fs::write(dir.path().join("broken.gp5"), b"not a score")?;
        let events = scan(dir.path(), None);
        assert_eq!(group_count(&events), Some(1));
        let progress = events
            .iter()
            .filter(|event| matches!(event, SseMsg::Progress { .. }))
            .count();
        assert_eq!(progress, 3);
        Ok(())
    }

    #[test]
    fn with_the_index_new_files_are_stored_then_read_back() -> Result<(), IndexError> {
        let dir = tempfile::tempdir()?;
        let scores = dir.path().join("scores");
        fs::create_dir_all(&scores)?;
        copy_demo(&scores.join("a.gp5"))?;
        copy_demo(&scores.join("b.gp5"))?;
        fs::write(scores.join("broken.gp5"), b"not a score")?;
        let index = Arc::new(LibraryIndex::open(&dir.path().join("index.db"))?);

        // First scan: every file is parsed and stored, the broken one too.
        assert_eq!(
            group_count(&scan(&scores, Some(Arc::clone(&index)))),
            Some(1)
        );
        let conn = index.connect()?;
        let (files, failed): (i64, i64) =
            conn.query_row("SELECT count(*), count(error) FROM files", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        assert_eq!((files, failed), (3, 1));

        // Second scan: unchanged files come from the index — so a stored
        // fingerprint changed behind its back is what the scan sees.
        conn.execute(
            "UPDATE fingerprints SET content_hash = 1, note_hist = zeroblob(512), title_norm = 'other'
             WHERE file_id = (SELECT id FROM files WHERE path LIKE '%/b.gp5')",
            [],
        )?;
        assert_eq!(group_count(&scan(&scores, Some(index))), Some(0));
        Ok(())
    }
}
