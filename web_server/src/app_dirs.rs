//! Where the server keeps its files by default, on every OS, all under a
//! `guitar-io` folder:
//!
//! | Kind   | Linux / macOS (XDG)                         | Windows          |
//! |--------|---------------------------------------------|------------------|
//! | Config | `$XDG_CONFIG_HOME`, else `~/.config`        | `%APPDATA%`      |
//! | Data   | `$XDG_DATA_HOME`, else `~/.local/share`     | `%APPDATA%`      |
//! | Cache  | `$XDG_CACHE_HOME`, else `~/.cache`          | `%LOCALAPPDATA%` |
//!
//! Resolved with `etcetera`'s base strategy (XDG everywhere but Windows).
//! When an `XDG_*_HOME` variable is set, the home default is still a
//! second candidate for *finding* files, as the config and SoundFont
//! lookups always did.

use std::path::PathBuf;

use etcetera::{BaseStrategy, choose_base_strategy};

/// The folder under each base directory.
pub const APP_DIR: &str = "guitar-io";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `score_server.toml`.
    Config,
    /// User data: SoundFonts, favorites and recent files.
    Data,
    /// Rebuildable data: the library index.
    Cache,
}

impl Kind {
    /// The XDG default, relative to the home directory.
    fn home_default(self) -> &'static str {
        match self {
            Kind::Config => ".config",
            Kind::Data => ".local/share",
            Kind::Cache => ".cache",
        }
    }
}

/// `primary`, then `fallback` unless it's the same folder.
fn candidates(primary: Option<PathBuf>, fallback: Option<PathBuf>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = primary.into_iter().collect();
    if let Some(fallback) = fallback
        && !dirs.contains(&fallback)
    {
        dirs.push(fallback);
    }
    dirs
}

/// The base folders of `kind`, most preferred first; empty when there's no
/// home directory.
pub fn base_dirs(kind: Kind) -> Vec<PathBuf> {
    let Ok(strategy) = choose_base_strategy() else {
        return Vec::new();
    };
    let primary = match kind {
        Kind::Config => strategy.config_dir(),
        Kind::Data => strategy.data_dir(),
        Kind::Cache => strategy.cache_dir(),
    };
    let fallback = cfg!(not(windows)).then(|| strategy.home_dir().join(kind.home_default()));
    candidates(Some(primary), fallback)
}

/// The `guitar-io` folders of `kind`, most preferred first (where to look
/// for a file).
pub fn app_dirs(kind: Kind) -> Vec<PathBuf> {
    base_dirs(kind)
        .into_iter()
        .map(|dir| dir.join(APP_DIR))
        .collect()
}

/// The `guitar-io` folder of `kind` new files go in; `None` without a home
/// directory.
pub fn app_dir(kind: Kind) -> Option<PathBuf> {
    app_dirs(kind).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_primary_comes_first_then_a_different_fallback() {
        assert_eq!(
            candidates(
                Some(PathBuf::from("/xdg")),
                Some(PathBuf::from("/home/u/.local/share"))
            ),
            [PathBuf::from("/xdg"), PathBuf::from("/home/u/.local/share")]
        );
    }

    #[test]
    fn a_fallback_equal_to_the_primary_is_dropped() {
        // A trailing separator doesn't make it another folder.
        assert_eq!(
            candidates(
                Some(PathBuf::from("/home/u/.local/share/")),
                Some(PathBuf::from("/home/u/.local/share"))
            ),
            [PathBuf::from("/home/u/.local/share/")]
        );
        assert_eq!(
            candidates(None, Some(PathBuf::from("/h"))),
            [PathBuf::from("/h")]
        );
        assert!(candidates(None, None).is_empty());
    }

    #[test]
    fn every_kind_ends_in_the_guitar_io_folder() {
        for kind in [Kind::Config, Kind::Data, Kind::Cache] {
            let dirs = app_dirs(kind);
            assert!(
                dirs.iter().all(|dir| dir.ends_with(APP_DIR)),
                "{kind:?}: {dirs:?}"
            );
            assert_eq!(app_dir(kind), dirs.first().cloned());
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn xdg_systems_keep_the_home_default_as_a_candidate() {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            let expected = [
                (Kind::Config, ".config"),
                (Kind::Data, ".local/share"),
                (Kind::Cache, ".cache"),
            ];
            for (kind, default) in expected {
                assert!(
                    app_dirs(kind).contains(&home.join(default).join(APP_DIR)),
                    "{kind:?}"
                );
            }
        }
    }
}
