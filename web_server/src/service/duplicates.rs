//! The duplicate scan (Roadmap-web 7.2): the scores of a folder that look
//! alike, through the library index when there is one (unchanged files
//! aren't parsed again; new ones are indexed on the way).

use std::path::Path;

use rusqlite::Connection;
use serde::Serialize;

use crate::service::error::ServiceError;
use crate::service::fingerprint::{Fingerprint, find_groups, similarity};
use crate::service::index::record::build_entry;
use crate::service::index::walk::{Candidate, walk_dir};
use crate::store::index::store::{stored_fingerprint, write_entry};
use crate::store::index::{IndexError, LibraryIndex, unix_now};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DupFile {
    pub path: String,
    pub name: String,
    /// Similarity to the group's first file (1.0 for that one).
    pub similarity: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DupGroup {
    pub files: Vec<DupFile>,
}

/// What to scan for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScanOptions {
    /// How alike two scores must be, 0–1 (clamped).
    pub threshold: f64,
    /// Scan the subfolders too.
    pub recursive: bool,
}

/// Scan `dir`, calling `on_progress(file, current, total)` before each file
/// is read. When it returns `false` (nobody is listening any more) the scan
/// stops: `Ok(None)`. Only an unreadable `dir` itself is an error; the
/// files that can't be parsed are left out.
pub fn scan(
    dir: &Path,
    options: ScanOptions,
    index: Option<&LibraryIndex>,
    mut on_progress: impl FnMut(&Path, usize, usize) -> bool,
) -> Result<Option<Vec<DupGroup>>, ServiceError> {
    // Same walk as the index: hidden entries skipped, symlinked folders not
    // entered, an unreadable subfolder skipped.
    let files = walk_dir(dir, options.recursive).map_err(|source| ServiceError::Read {
        path: dir.to_path_buf(),
        source,
    })?;

    // Without a usable index, every file is parsed.
    let conn = index.and_then(|index| {
        index
            .connect()
            .map_err(|err| tracing::warn!("duplicate scan without the index: {err}"))
            .ok()
    });

    let total = files.len();
    let mut fingerprints: Vec<Fingerprint> = Vec::with_capacity(total);
    for (position, candidate) in files.iter().enumerate() {
        if !on_progress(&candidate.path, position + 1, total) {
            tracing::info!(dir = %dir.display(), "duplicate scan cancelled");
            return Ok(None);
        }
        let fingerprint = match &conn {
            Some(conn) => fingerprint_with_index(conn, candidate),
            None => Fingerprint::build(&candidate.path).ok(),
        };
        fingerprints.extend(fingerprint);
    }

    Ok(Some(groups_of(
        &fingerprints,
        options.threshold.clamp(0.0, 1.0),
    )))
}

/// The groups of alike scores, each file with its similarity to the
/// group's first one (rounded to 3 decimals).
fn groups_of(fingerprints: &[Fingerprint], threshold: f64) -> Vec<DupGroup> {
    find_groups(fingerprints, threshold)
        .iter()
        .map(|group| DupGroup {
            files: group
                .iter()
                .enumerate()
                .map(|(rank, &member)| {
                    let score = if rank == 0 {
                        1.0
                    } else {
                        similarity(&fingerprints[group[0]], &fingerprints[member])
                    };
                    let path = fingerprints[member].path.to_string_lossy().into_owned();
                    let name = fingerprints[member]
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.clone());
                    DupFile {
                        path,
                        name,
                        similarity: (score * 1000.0).round() / 1000.0,
                    }
                })
                .collect(),
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io;
    use std::path::PathBuf;
    use std::sync::Arc;

    const FLAT: ScanOptions = ScanOptions {
        threshold: 0.85,
        recursive: false,
    };

    /// The files reported, and the groups (`None`: cancelled).
    fn scan_all(
        dir: &Path,
        options: ScanOptions,
        index: Option<&LibraryIndex>,
    ) -> Result<(Vec<PathBuf>, Option<Vec<DupGroup>>), ServiceError> {
        let mut seen = Vec::new();
        let groups = scan(dir, options, index, |file, _, _| {
            seen.push(file.to_path_buf());
            true
        })?;
        Ok((seen, groups))
    }

    fn copy_demo(to: &Path) -> io::Result<()> {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        fs::copy(from, to).map(|_| ())
    }

    fn group_count(groups: &Option<Vec<DupGroup>>) -> Option<usize> {
        groups.as_ref().map(Vec::len)
    }

    #[test]
    fn without_an_index_copies_are_found() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        copy_demo(&dir.path().join("a.gp5"))?;
        copy_demo(&dir.path().join("b.gp5"))?;
        fs::write(dir.path().join("broken.gp5"), b"not a score")?;
        let (seen, groups) = scan_all(dir.path(), FLAT, None)?;
        assert_eq!(seen.len(), 3);
        assert_eq!(group_count(&groups), Some(1));
        let group = &groups.unwrap_or_default()[0];
        let names: Vec<&str> = group.files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["a.gp5", "b.gp5"]);
        assert_eq!(group.files[1].similarity, 1.0);
        Ok(())
    }

    #[test]
    fn with_the_index_new_files_are_stored_then_read_back() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let scores = dir.path().join("scores");
        fs::create_dir_all(&scores)?;
        copy_demo(&scores.join("a.gp5"))?;
        copy_demo(&scores.join("b.gp5"))?;
        fs::write(scores.join("broken.gp5"), b"not a score")?;
        let index = Arc::new(LibraryIndex::open(&dir.path().join("index.db"))?);

        // First scan: every file is parsed and stored, the broken one too.
        assert_eq!(
            group_count(&scan_all(&scores, FLAT, Some(&index))?.1),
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
        assert_eq!(
            group_count(&scan_all(&scores, FLAT, Some(&index))?.1),
            Some(0)
        );
        Ok(())
    }

    #[test]
    fn a_closed_stream_stops_the_scan() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        for name in ["a.gp5", "b.gp5", "c.gp5"] {
            copy_demo(&dir.path().join(name))?;
        }
        let mut calls = 0;
        let outcome = scan(dir.path(), FLAT, None, |_, current, total| {
            calls += 1;
            assert_eq!(total, 3);
            current < 2
        })?;
        assert_eq!(outcome, None, "cancelled");
        assert_eq!(calls, 2, "stops at the first refused progress");
        Ok(())
    }

    #[test]
    fn hidden_files_are_left_out_and_subfolders_need_recursive()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        fs::create_dir_all(dir.path().join("sub"))?;
        copy_demo(&dir.path().join("a.gp5"))?;
        copy_demo(&dir.path().join(".hidden.gp5"))?;
        copy_demo(&dir.path().join("sub/b.gp5"))?;
        assert_eq!(scan_all(dir.path(), FLAT, None)?.0.len(), 1);
        let recursive = ScanOptions {
            recursive: true,
            ..FLAT
        };
        let (seen, groups) = scan_all(dir.path(), recursive, None)?;
        assert_eq!(seen.len(), 2);
        assert_eq!(group_count(&groups), Some(1));
        Ok(())
    }

    #[test]
    fn an_unreadable_folder_is_an_error() {
        assert!(matches!(
            scan(Path::new("/definitely/not/here"), FLAT, None, |_, _, _| {
                true
            }),
            Err(ServiceError::Read { .. })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_subfolder_is_skipped() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let locked = dir.path().join("locked");
        fs::create_dir_all(&locked)?;
        copy_demo(&dir.path().join("a.gp5"))?;
        copy_demo(&locked.join("b.gp5"))?;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
        let recursive = ScanOptions {
            recursive: true,
            ..FLAT
        };
        let outcome = scan_all(dir.path(), recursive, None);
        // Restore before asserting, so the temp dir can be removed.
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;
        let (seen, groups) = outcome?;
        // As root the folder is still readable: the scan just sees both.
        assert!(seen.len() == 1 || seen.len() == 2, "{seen:?}");
        assert!(groups.is_some());
        Ok(())
    }
}
