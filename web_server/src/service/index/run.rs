//! An index run over a root: new and changed files are parsed (in
//! parallel) and written in batches; files gone from disk are removed.
//! Rows outside the root are left alone.

use std::collections::HashSet;
use std::path::Path;

use rayon::prelude::*;
use rusqlite::Connection;
use serde::Serialize;

use super::record::build_entry;
use super::walk::{Candidate, walk};
use crate::store::index::store::{
    IndexedFile, counts_under, known_under, remove_paths, set_last_run, write_entry,
};
use crate::store::index::{IndexError, unix_now};

/// Files parsed before their rows are written in one transaction.
pub const BATCH_SIZE: usize = 32;

/// What a run did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RunSummary {
    /// Readable files under the root after the run.
    pub files: u64,
    /// Unreadable files under the root after the run.
    pub failed: u64,
    /// Files parsed by this run.
    pub indexed: usize,
    /// Rows removed for files gone from disk.
    pub removed: usize,
}

/// The files to parse: all of them on a full run, else the new and changed
/// ones, and those indexed without a current notation fingerprint.
fn needing_index(
    candidates: Vec<Candidate>,
    known: &std::collections::HashMap<String, IndexedFile>,
    full: bool,
) -> Vec<Candidate> {
    candidates
        .into_iter()
        .filter(|candidate| {
            full || candidate.path_text().is_none_or(|path| {
                known.get(path).is_none_or(|row| {
                    row.known.size != candidate.size
                        || row.known.mtime != candidate.mtime
                        || row.stale_notation
                })
            })
        })
        .collect()
}

/// Index `root`. `on_progress(file, current, total)` is called once per
/// parsed file.
pub fn run_index(
    conn: &mut Connection,
    root: &Path,
    full: bool,
    mut on_progress: impl FnMut(&Path, usize, usize),
) -> Result<RunSummary, IndexError> {
    let candidates = walk(root)?;
    let known = known_under(conn, root)?;
    let on_disk: HashSet<&str> = candidates.iter().filter_map(Candidate::path_text).collect();
    let vanished: Vec<String> = known
        .keys()
        .filter(|path| !on_disk.contains(path.as_str()))
        .cloned()
        .collect();
    let to_index = needing_index(candidates, &known, full);

    let tx = conn.transaction()?;
    remove_paths(&tx, &vanished)?;
    tx.commit()?;

    let total = to_index.len();
    let mut current = 0;
    for batch in to_index.chunks(BATCH_SIZE) {
        let entries: Vec<_> = batch.par_iter().cloned().map(build_entry).collect();
        let now = unix_now();
        let tx = conn.transaction()?;
        for entry in &entries {
            write_entry(&tx, entry, now)?;
        }
        tx.commit()?;
        for entry in &entries {
            current += 1;
            on_progress(&entry.candidate.path, current, total);
        }
    }

    set_last_run(conn, unix_now())?;
    let (files, failed) = counts_under(conn, root)?;
    Ok(RunSummary {
        files,
        failed,
        indexed: total,
        removed: vanished.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::index::store::{last_run, tests::memory_db};
    use std::fs;

    fn copy_fixture(name: &str, to: &Path) -> std::io::Result<()> {
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name);
        fs::copy(from, to).map(|_| ())
    }

    fn paths(conn: &Connection) -> rusqlite::Result<Vec<String>> {
        let mut statement = conn.prepare("SELECT path FROM files ORDER BY path")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        rows.collect()
    }

    #[test]
    fn indexes_then_skips_unchanged_then_prunes() -> Result<(), IndexError> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir_all(root.join("sub"))?;
        copy_fixture("Demo v5.gp5", &root.join("demo.gp5"))?;
        copy_fixture("let-ring.gp", &root.join("sub/let-ring.gp"))?;
        fs::write(root.join("broken.gp5"), b"not a score")?;
        let mut conn = memory_db();

        let mut seen = Vec::new();
        let first = run_index(&mut conn, root, false, |path, current, total| {
            seen.push((path.to_path_buf(), current, total));
        })?;
        assert_eq!(
            first,
            RunSummary {
                files: 2,
                failed: 1,
                indexed: 3,
                removed: 0
            }
        );
        assert_eq!(seen.len(), 3);
        assert_eq!(
            seen.last().map(|(_, current, total)| (*current, *total)),
            Some((3, 3))
        );
        assert!(last_run(&conn)?.is_some());

        // Nothing changed: nothing parsed.
        let second = run_index(&mut conn, root, false, |_, _, _| {})?;
        assert_eq!((second.indexed, second.removed, second.files), (0, 0, 2));

        // A full run parses everything again.
        let full = run_index(&mut conn, root, true, |_, _, _| {})?;
        assert_eq!(full.indexed, 3);

        // A deleted file loses its rows; a changed one is parsed again.
        fs::remove_file(root.join("sub/let-ring.gp"))?;
        fs::write(root.join("broken.gp5"), b"still not a score, but longer")?;
        let third = run_index(&mut conn, root, false, |_, _, _| {})?;
        assert_eq!((third.indexed, third.removed), (1, 1));
        assert_eq!((third.files, third.failed), (1, 1));
        Ok(())
    }

    #[test]
    fn rows_outside_the_root_are_kept() -> Result<(), IndexError> {
        let dir = tempfile::tempdir()?;
        let (first_root, second_root) = (dir.path().join("one"), dir.path().join("two"));
        fs::create_dir_all(&first_root)?;
        fs::create_dir_all(&second_root)?;
        copy_fixture("Demo v5.gp5", &first_root.join("a.gp5"))?;
        copy_fixture("let-ring.gp", &second_root.join("b.gp"))?;
        let mut conn = memory_db();
        run_index(&mut conn, &first_root, false, |_, _, _| {})?;
        let summary = run_index(&mut conn, &second_root, false, |_, _, _| {})?;
        assert_eq!((summary.files, summary.removed), (1, 0));
        assert_eq!(paths(&conn)?.len(), 2);
        Ok(())
    }

    #[test]
    fn an_unreadable_root_fails_the_run() {
        let mut conn = memory_db();
        let result = run_index(
            &mut conn,
            Path::new("/definitely/not/here"),
            false,
            |_, _, _| {},
        );
        assert!(matches!(result, Err(IndexError::Io(_))));
    }
}
