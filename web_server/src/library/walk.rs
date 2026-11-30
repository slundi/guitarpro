//! The scores under a root: like the file browser (7.1), hidden entries
//! are skipped; like the duplicate scan (7.2), symlinked folders aren't
//! entered, so a link to an ancestor can't loop.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::state::SUPPORTED_EXTENSIONS;

/// A score file found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub path: PathBuf,
    pub size: u64,
    /// Nanoseconds since the Unix epoch (0 when unknown).
    pub mtime: i64,
}

impl Candidate {
    /// The file at `path` as it is now.
    pub fn stat(path: &Path) -> io::Result<Self> {
        let metadata = fs::metadata(path)?;
        let mtime = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .and_then(|elapsed| i64::try_from(elapsed.as_nanos()).ok())
            .unwrap_or(0);
        Ok(Self {
            path: path.to_path_buf(),
            size: metadata.len(),
            mtime,
        })
    }

    /// The path as stored: `None` for one that isn't UTF-8 (it couldn't be
    /// sent back to open it).
    pub fn path_text(&self) -> Option<&str> {
        self.path.to_str()
    }
}

/// A score extension, any case.
pub fn is_score_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| SUPPORTED_EXTENSIONS.contains(&ext.to_lowercase().as_str()))
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}

/// Every score under `root`, sorted by path. An unreadable `root` is an
/// error; an unreadable folder below it is skipped.
pub fn walk(root: &Path) -> io::Result<Vec<Candidate>> {
    walk_dir(root, true)
}

/// Like [`walk`], but only the scores directly in `root` unless `recursive`.
pub fn walk_dir(root: &Path, recursive: bool) -> io::Result<Vec<Candidate>> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    let mut first = true;
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if first => return Err(err),
            Err(_) => continue,
        };
        first = false;
        for entry in entries.flatten() {
            let path = entry.path();
            if is_hidden(&path) || path.to_str().is_none() {
                continue;
            }
            if path.is_symlink() && path.is_dir() {
                continue;
            }
            if path.is_dir() {
                if recursive {
                    stack.push(path);
                }
            } else if is_score_file(&path)
                && let Ok(candidate) = Candidate::stat(&path)
            {
                found.push(candidate);
            }
        }
    }
    found.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(found: &[Candidate], root: &Path) -> Vec<String> {
        found
            .iter()
            .filter_map(|candidate| candidate.path.strip_prefix(root).ok())
            .map(|path| path.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn finds_scores_and_skips_hidden_entries() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir_all(root.join("rock/live"))?;
        fs::create_dir_all(root.join(".cache"))?;
        fs::write(root.join("a.gp5"), b"x")?;
        fs::write(root.join("rock/b.GPX"), b"xy")?;
        fs::write(root.join("rock/live/c.mscz"), b"xyz")?;
        fs::write(root.join("rock/notes.txt"), b"no")?;
        fs::write(root.join(".hidden.gp5"), b"no")?;
        fs::write(root.join(".cache/d.gp5"), b"no")?;

        let found = walk(root)?;
        assert_eq!(
            names(&found, root),
            ["a.gp5", "rock/b.GPX", "rock/live/c.mscz"]
        );
        assert_eq!(found[1].size, 2);
        assert!(found.iter().all(|candidate| candidate.mtime > 0));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_a_symlink_loop() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir_all(root.join("sub"))?;
        fs::write(root.join("sub/song.gp5"), b"x")?;
        std::os::unix::fs::symlink(root, root.join("sub/loop"))?;
        assert_eq!(names(&walk(root)?, root), ["sub/song.gp5"]);
        Ok(())
    }

    #[test]
    fn an_unreadable_root_is_an_error() {
        assert!(walk(Path::new("/definitely/not/here")).is_err());
    }
}
