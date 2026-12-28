//! Paths sent by the client, checked once: canonical (symlinks and `..`
//! resolved) and under the root the server was started with.

use crate::service::tune_path;
use std::ops::Deref;
use std::path::{Path, PathBuf};

use crate::service::error::ServiceError;
use crate::service::score_file::is_score_file;

/// A canonical path under the root. Only built through its checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootedPath(PathBuf);

impl RootedPath {
    /// `raw`, canonical, when it exists and is under `root` (itself
    /// canonical, as `main` makes it).
    pub fn resolve(root: &Path, raw: impl AsRef<Path>) -> Result<Self, ServiceError> {
        let raw = raw.as_ref();
        let (file, tune) = tune_path::split(raw);
        let path = file
            .canonicalize()
            .map_err(|_| ServiceError::InvalidPath(raw.to_string_lossy().into_owned()))?;
        if !path.starts_with(root) {
            return Err(ServiceError::OutsideRoot);
        }
        Ok(Self(match tune {
            Some(id) => tune_path::join(&path, id),
            None => path,
        }))
    }

    /// Like [`Self::resolve`], for a folder.
    pub fn directory(root: &Path, raw: impl AsRef<Path>) -> Result<Self, ServiceError> {
        let path = Self::resolve(root, raw)?;
        if !path.is_dir() {
            return Err(ServiceError::NotADirectory);
        }
        Ok(path)
    }

    /// Like [`Self::resolve`], for a file with a score extension.
    pub fn score_file(root: &Path, raw: impl AsRef<Path>) -> Result<Self, ServiceError> {
        let path = Self::resolve(root, raw.as_ref())?;
        if !is_score_file(&path) || !tune_path::split(&path).0.is_file() {
            return Err(ServiceError::NotAScore(
                raw.as_ref().to_string_lossy().into_owned(),
            ));
        }
        Ok(path)
    }

    pub fn into_path_buf(self) -> PathBuf {
        self.0
    }
}

impl Deref for RootedPath {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for RootedPath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tree {
        _dir: tempfile::TempDir,
        root: PathBuf,
        outside: PathBuf,
    }

    /// `<tmp>/root/{a.gp5, notes.txt, sub/}` and `<tmp>/outside.gp5`.
    fn tree() -> std::io::Result<Tree> {
        let dir = tempfile::tempdir()?;
        let base = dir.path().canonicalize()?;
        let root = base.join("root");
        std::fs::create_dir_all(root.join("sub"))?;
        std::fs::write(root.join("a.gp5"), b"x")?;
        std::fs::write(root.join("notes.txt"), b"x")?;
        let outside = base.join("outside.gp5");
        std::fs::write(&outside, b"x")?;
        Ok(Tree {
            _dir: dir,
            root,
            outside,
        })
    }

    #[test]
    fn paths_under_the_root_resolve_canonically() -> std::io::Result<()> {
        let tree = tree()?;
        let resolved = RootedPath::resolve(&tree.root, tree.root.join("sub/../a.gp5"))
            .map_err(std::io::Error::other)?;
        assert_eq!(&*resolved, tree.root.join("a.gp5"));
        assert_eq!(resolved.into_path_buf(), tree.root.join("a.gp5"));
        Ok(())
    }

    #[test]
    fn missing_and_outside_paths_are_refused() -> std::io::Result<()> {
        let tree = tree()?;
        assert!(matches!(
            RootedPath::resolve(&tree.root, tree.root.join("missing.gp5")),
            Err(ServiceError::InvalidPath(_))
        ));
        assert!(matches!(
            RootedPath::resolve(&tree.root, &tree.outside),
            Err(ServiceError::OutsideRoot)
        ));
        // `..` can't climb out either.
        assert!(matches!(
            RootedPath::resolve(&tree.root, tree.root.join("../outside.gp5")),
            Err(ServiceError::OutsideRoot)
        ));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_out_of_the_root_is_refused() -> std::io::Result<()> {
        let tree = tree()?;
        std::os::unix::fs::symlink(&tree.outside, tree.root.join("link.gp5"))?;
        assert!(matches!(
            RootedPath::score_file(&tree.root, tree.root.join("link.gp5")),
            Err(ServiceError::OutsideRoot)
        ));
        Ok(())
    }

    #[test]
    fn directories_and_score_files_are_checked() -> std::io::Result<()> {
        let tree = tree()?;
        assert!(RootedPath::directory(&tree.root, tree.root.join("sub")).is_ok());
        assert!(matches!(
            RootedPath::directory(&tree.root, tree.root.join("a.gp5")),
            Err(ServiceError::NotADirectory)
        ));
        assert!(RootedPath::score_file(&tree.root, tree.root.join("a.gp5")).is_ok());
        assert!(matches!(
            RootedPath::score_file(&tree.root, tree.root.join("notes.txt")),
            Err(ServiceError::NotAScore(_))
        ));
        // A folder named like a score isn't one.
        std::fs::create_dir(tree.root.join("folder.gp5"))?;
        assert!(matches!(
            RootedPath::score_file(&tree.root, tree.root.join("folder.gp5")),
            Err(ServiceError::NotAScore(_))
        ));
        Ok(())
    }
}
