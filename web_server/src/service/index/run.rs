//! An index run over a root: new and changed files are parsed (in
//! parallel) and written in batches; files gone from disk are removed.
//! Rows outside the root are left alone. [`index_changes`] does the same
//! for some paths only (the watcher's).
//!
//! A file is dated when the index first sees it: on the first run under a
//! root, by its modification time (the library was there before); a file
//! moved keeps its date (the same content gone from elsewhere); else now.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use bytes::Bytes;
use rayon::prelude::*;
use rusqlite::Connection;
use serde::Serialize;

use super::record::build_entry;
use super::walk::{Candidate, walk};
use crate::service::score_file::is_score_file;
use crate::service::tune_path;
use crate::store::index::record::IndexEntry;
use crate::store::index::store::{
    IndexedFile, added_dates, counts_under, has_files_under, known_of, known_tunes, known_under,
    remove_paths, set_last_run, write_entry_added,
};
use crate::store::index::{IndexError, unix_now};

/// Files parsed before their rows are written in one transaction.
pub const BATCH_SIZE: usize = 32;

const NANOS_PER_SECOND: i64 = 1_000_000_000;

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
    /// Files new to the library: not moved from elsewhere in it, and not
    /// found by the first run (the library already there).
    pub added: usize,
}

/// A file of several tunes is indexed a tune at a time, under each one's
/// name (see [`tune_path`]); the others stay as they are.
fn each_tune(candidates: Vec<Candidate>) -> Vec<Candidate> {
    candidates
        .into_iter()
        .flat_map(|candidate| match tune_path::heads_of(&candidate.path) {
            Some(heads) if heads.len() > 1 => tune_path::ids(&heads)
                .into_iter()
                .zip(heads)
                .map(|(id, head)| Candidate {
                    path: tune_path::join(&candidate.path, id),
                    tune_text: Some(Bytes::from(head.text)),
                    ..candidate.clone()
                })
                .collect(),
            _ => vec![candidate],
        })
        .collect()
}

/// The files to parse: all of them on a full run, else the new and changed
/// ones, and those indexed without a current notation fingerprint.
fn needing_index(
    candidates: Vec<Candidate>,
    known: &HashMap<String, IndexedFile>,
    full: bool,
) -> Vec<Candidate> {
    candidates
        .into_iter()
        .filter(|candidate| {
            full || candidate.path_text().is_none_or(|path| {
                known.get(path).is_none_or(|row| {
                    row.known.size != candidate.size
                        || row.known.mtime != candidate.mtime
                        || row.stale
                })
            })
        })
        .collect()
}

/// What a run writes: the files to parse, the rows of those gone, what the
/// index knew of the files it looked at, whether it is the first run.
struct Changes<'a> {
    to_index: Vec<Candidate>,
    vanished: Vec<String>,
    known: &'a HashMap<String, IndexedFile>,
    first: bool,
}

/// When a file written by a run was added, and whether it is new to the
/// library. `carried`: the dates of the files gone, by content.
fn added_date(
    entry: &IndexEntry,
    changes: &Changes<'_>,
    carried: &mut HashMap<u64, i64>,
    now: i64,
) -> (i64, bool) {
    let indexed = entry
        .candidate
        .path_text()
        .is_some_and(|path| changes.known.contains_key(path));
    if indexed {
        // Its row keeps its date.
        return (now, false);
    }
    let moved = entry
        .outcome
        .as_ref()
        .ok()
        .and_then(|record| carried.remove(&record.fingerprint.content_hash));
    match moved {
        Some(date) => (date, false),
        None if changes.first => (entry.candidate.mtime.div_euclid(NANOS_PER_SECOND), false),
        None => (now, true),
    }
}

/// Remove the rows of the files gone, then parse and write the others.
/// `(parsed, added)`.
fn apply(
    conn: &mut Connection,
    changes: &Changes<'_>,
    on_progress: &mut impl FnMut(&Path, usize, usize),
) -> Result<(usize, usize), IndexError> {
    let tx = conn.transaction()?;
    let mut carried = added_dates(&tx, &changes.vanished)?;
    remove_paths(&tx, &changes.vanished)?;
    tx.commit()?;

    let total = changes.to_index.len();
    let (mut current, mut added) = (0, 0);
    for batch in changes.to_index.chunks(BATCH_SIZE) {
        let entries: Vec<_> = batch.par_iter().cloned().map(build_entry).collect();
        let now = unix_now();
        let tx = conn.transaction()?;
        for entry in &entries {
            let (date, new) = added_date(entry, changes, &mut carried, now);
            added += usize::from(new);
            write_entry_added(&tx, entry, now, date)?;
        }
        tx.commit()?;
        for entry in &entries {
            current += 1;
            on_progress(&entry.candidate.path, current, total);
        }
    }
    Ok((total, added))
}

/// The paths of `known` not among `candidates`.
fn vanished_from(known: &HashMap<String, IndexedFile>, candidates: &[Candidate]) -> Vec<String> {
    let on_disk: HashSet<&str> = candidates.iter().filter_map(Candidate::path_text).collect();
    let mut vanished: Vec<String> = known
        .keys()
        .filter(|path| !on_disk.contains(path.as_str()))
        .cloned()
        .collect();
    vanished.sort();
    vanished
}

/// Index `root`. `on_progress(file, current, total)` is called once per
/// parsed file.
pub fn run_index(
    conn: &mut Connection,
    root: &Path,
    full: bool,
    mut on_progress: impl FnMut(&Path, usize, usize),
) -> Result<RunSummary, IndexError> {
    let candidates = each_tune(walk(root)?);
    let known = known_under(conn, root)?;
    let vanished = vanished_from(&known, &candidates);
    let changes = Changes {
        to_index: needing_index(candidates, &known, full),
        vanished,
        first: known.is_empty(),
        known: &known,
    };
    let (indexed, added) = apply(conn, &changes, &mut on_progress)?;
    set_last_run(conn, unix_now())?;
    let (files, failed) = counts_under(conn, root)?;
    Ok(RunSummary {
        files,
        failed,
        indexed,
        removed: changes.vanished.len(),
        added,
    })
}

/// Whether `path` is one the index looks at: under `root` (not the root
/// itself), nothing hidden on the way, a valid text.
fn watched(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    let mut parts = relative.components().peekable();
    parts.peek().is_some()
        && path.to_str().is_some()
        && parts.all(|part| match part {
            Component::Normal(name) => !name.to_string_lossy().starts_with('.'),
            _ => false,
        })
}

/// Bring the index up to date for `changed` paths under `root` (files or
/// folders, there or gone): like [`run_index`] on them alone. The last run
/// stays the last walk of the whole root.
pub fn index_changes(
    conn: &mut Connection,
    root: &Path,
    changed: &[PathBuf],
    mut on_progress: impl FnMut(&Path, usize, usize),
) -> Result<RunSummary, IndexError> {
    let first = !has_files_under(conn, root)?;
    // A tune's name stands for its file.
    let paths: BTreeSet<PathBuf> = changed
        .iter()
        .map(|path| tune_path::split(path).0.into_owned())
        .filter(|path| watched(root, path))
        .collect();
    let mut candidates = Vec::new();
    let mut known = HashMap::new();
    let mut files = Vec::new();
    for path in paths {
        // A folder there or gone: what the index has under it.
        known.extend(known_under(conn, &path)?);
        known.extend(known_tunes(conn, &path)?);
        if path.is_dir() {
            if !path.is_symlink() {
                // An unreadable folder: as if empty.
                candidates.extend(walk(&path).unwrap_or_default());
            }
        } else {
            files.extend(path.to_str().map(str::to_owned));
            if is_score_file(&path)
                && let Ok(candidate) = Candidate::stat(&path)
            {
                candidates.push(candidate);
            }
        }
    }
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    known.extend(known_of(conn, &files)?);
    let mut candidates = each_tune(candidates);
    candidates.sort_by(|left, right| left.path.cmp(&right.path));
    candidates.dedup_by(|left, right| left.path == right.path);
    let vanished = vanished_from(&known, &candidates);
    let changes = Changes {
        to_index: needing_index(candidates, &known, false),
        vanished,
        first,
        known: &known,
    };
    let (indexed, added) = apply(conn, &changes, &mut on_progress)?;
    let (files, failed) = counts_under(conn, root)?;
    Ok(RunSummary {
        files,
        failed,
        indexed,
        removed: changes.vanished.len(),
        added,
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
                removed: 0,
                added: 0,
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

    fn added_at(conn: &Connection, path: &Path) -> rusqlite::Result<i64> {
        let text = path.to_string_lossy();
        conn.query_row(
            "SELECT added_at FROM files WHERE path = ?1",
            [text.as_ref()],
            |row| row.get(0),
        )
    }

    /// Set `path`'s modification time to `seconds` since the Unix epoch.
    fn set_mtime(path: &Path, seconds: u64) -> std::io::Result<()> {
        let file = fs::File::options().write(true).open(path)?;
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
    }

    #[test]
    fn files_are_dated_when_first_seen() -> Result<(), IndexError> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        copy_fixture("Demo v5.gp5", &root.join("old.gp5"))?;
        set_mtime(&root.join("old.gp5"), 1_600_000_000)?;
        let mut conn = memory_db();

        // The first run: the library was there, dated by modification.
        let first = run_index(&mut conn, root, false, |_, _, _| {})?;
        assert_eq!(first.added, 0);
        assert_eq!(added_at(&conn, &root.join("old.gp5"))?, 1_600_000_000);

        // A new file: now. One moved keeps its date, and isn't new.
        let before = unix_now();
        copy_fixture("let-ring.gp", &root.join("new.gp"))?;
        fs::create_dir(root.join("moved"))?;
        fs::rename(root.join("old.gp5"), root.join("moved/old.gp5"))?;
        let second = run_index(&mut conn, root, false, |_, _, _| {})?;
        assert_eq!((second.added, second.removed, second.indexed), (1, 1, 2));
        assert!(added_at(&conn, &root.join("new.gp"))? >= before);
        assert_eq!(added_at(&conn, &root.join("moved/old.gp5"))?, 1_600_000_000);

        // Read again (a full run, a change): the date stays.
        let dated = added_at(&conn, &root.join("new.gp"))?;
        set_mtime(&root.join("new.gp"), 1_500_000_000)?;
        let third = run_index(&mut conn, root, true, |_, _, _| {})?;
        assert_eq!((third.added, third.indexed), (0, 2));
        assert_eq!(added_at(&conn, &root.join("new.gp"))?, dated);
        Ok(())
    }

    #[test]
    fn changes_index_only_the_paths_given() -> Result<(), IndexError> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir_all(root.join("band"))?;
        copy_fixture("Demo v5.gp5", &root.join("band/a.gp5"))?;
        copy_fixture("let-ring.gp", &root.join("band/b.gp"))?;
        copy_fixture("let-ring.gp", &root.join("untouched.gp"))?;
        let mut conn = memory_db();
        run_index(&mut conn, root, false, |_, _, _| {})?;

        // A new folder, a file gone, a hidden file and one outside: only
        // the paths given are looked at (`unlisted.gp` waits for a run).
        fs::create_dir_all(root.join("new/live"))?;
        copy_fixture("let-ring.gp", &root.join("new/live/c.gp"))?;
        copy_fixture("let-ring.gp", &root.join("unlisted.gp"))?;
        copy_fixture("let-ring.gp", &root.join(".hidden.gp"))?;
        fs::remove_file(root.join("band/b.gp"))?;
        let outside = tempfile::tempdir()?;
        copy_fixture("let-ring.gp", &outside.path().join("d.gp"))?;
        let changed = [
            root.join("new"),
            root.join("band/b.gp"),
            root.join(".hidden.gp"),
            outside.path().join("d.gp"),
            root.to_path_buf(),
        ];
        let mut parsed = Vec::new();
        let summary = index_changes(&mut conn, root, &changed, |path, _, _| {
            parsed.push(path.to_path_buf());
        })?;
        assert_eq!(parsed, [root.join("new/live/c.gp")]);
        assert_eq!((summary.indexed, summary.removed), (1, 1));
        // `b.gp` had the same content: c.gp is its move, not new.
        assert_eq!((summary.added, summary.files), (0, 3));

        // A folder gone: its rows go. A changed file is read again.
        fs::remove_dir_all(root.join("new"))?;
        fs::write(root.join("band/a.gp5"), b"now broken")?;
        let summary = index_changes(
            &mut conn,
            root,
            &[
                root.join("new"),
                root.join("band/a.gp5"),
                root.join("band/a.gp5"),
            ],
            |_, _, _| {},
        )?;
        assert_eq!((summary.indexed, summary.removed), (1, 1));
        assert_eq!((summary.files, summary.failed, summary.added), (1, 1, 0));

        // Something new for real.
        copy_fixture("Demo v5.gp5", &root.join("band/e.gp5"))?;
        let summary = index_changes(&mut conn, root, &[root.join("band/e.gp5")], |_, _, _| {})?;
        assert_eq!((summary.indexed, summary.added), (1, 1));
        Ok(())
    }

    #[test]
    fn watched_paths_are_under_the_root_and_not_hidden() {
        let root = Path::new("/music");
        assert!(watched(root, Path::new("/music/a.gp5")));
        assert!(watched(root, Path::new("/music/sub/b.gp")));
        assert!(!watched(root, Path::new("/music")));
        assert!(!watched(root, Path::new("/musicals/a.gp5")));
        assert!(!watched(root, Path::new("/music/.git/x.gp5")));
        assert!(!watched(root, Path::new("/music/.a.gp5")));
        assert!(!watched(root, Path::new("/music/../etc/a.gp5")));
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

    #[test]
    fn a_book_of_tunes_is_indexed_a_tune_at_a_time() -> Result<(), IndexError> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let book = root.join("book.abc");
        fs::write(&book, "X:1\nT:Reel\nK:D\nD2|\n\nX:2\nT:Jig\nK:G\nG2|\n")?;
        let mut conn = memory_db();
        let titles = |conn: &Connection| -> rusqlite::Result<Vec<(String, String)>> {
            let mut statement = conn.prepare("SELECT path, title FROM files ORDER BY path")?;
            let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect()
        };
        let name = |suffix: &str| format!("{}{suffix}", book.to_string_lossy());

        let first = run_index(&mut conn, root, false, |_, _, _| {})?;
        assert_eq!((first.files, first.indexed), (2, 2));
        assert_eq!(
            titles(&conn)?,
            [
                (name("#1"), "Reel".to_owned()),
                (name("#2"), "Jig".to_owned())
            ]
        );
        let again = run_index(&mut conn, root, false, |_, _, _| {})?;
        assert_eq!((again.indexed, again.removed), (0, 0));

        // The watcher, told of the file: a tune gone takes its row along.
        fs::write(&book, "X:2\nT:Jig\nK:G\nG2|\n\nX:3\nT:Waltz\nK:G\nB2|\n")?;
        let changed = index_changes(&mut conn, root, std::slice::from_ref(&book), |_, _, _| {})?;
        assert_eq!((changed.indexed, changed.removed), (2, 1));
        assert_eq!(
            titles(&conn)?,
            [
                (name("#2"), "Jig".to_owned()),
                (name("#3"), "Waltz".to_owned())
            ]
        );

        // Down to one tune, it goes by its plain path; then gone.
        fs::write(&book, "X:3\nT:Waltz\nK:G\nB2|\n")?;
        index_changes(&mut conn, root, std::slice::from_ref(&book), |_, _, _| {})?;
        assert_eq!(titles(&conn)?, [(name(""), "Waltz".to_owned())]);
        fs::remove_file(&book)?;
        index_changes(&mut conn, root, std::slice::from_ref(&book), |_, _, _| {})?;
        assert!(titles(&conn)?.is_empty());
        Ok(())
    }
}
