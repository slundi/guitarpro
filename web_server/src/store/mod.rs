//! Persistence: the library index, the user's favorites / recent files and
//! the MusicBrainz metadata, as plain functions on a SQLite `&Connection`
//! (tested on in-memory databases), and the data they store.

use std::path::PathBuf;

pub mod fingerprint;
pub mod index;
pub mod musicbrainz;
pub mod userdata;

/// A database setting in `score_server.toml` (`index`, `musicbrainz`):
/// `false`, or a path (`true` means the default location, so it reads as
/// no setting).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbSetting {
    Disabled,
    Path(PathBuf),
}

/// Where a database lives, from the CLI flags and the config file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbLocation {
    Disabled,
    /// Asked for by path: failing to open it is a startup error.
    Explicit(PathBuf),
    /// Its default folder: failing to open it only turns the feature off.
    Default,
}

/// The "disable" flag (`--no-index`) wins, then the path flag
/// (`--index <path>`), then the config file, then the default location.
pub fn choose_location(
    disabled: bool,
    cli_path: Option<PathBuf>,
    config: Option<DbSetting>,
) -> DbLocation {
    if disabled {
        return DbLocation::Disabled;
    }
    if let Some(path) = cli_path {
        return DbLocation::Explicit(path);
    }
    match config {
        Some(DbSetting::Disabled) => DbLocation::Disabled,
        Some(DbSetting::Path(path)) => DbLocation::Explicit(path),
        None => DbLocation::Default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_disable_flag_wins_over_everything() {
        let location = choose_location(
            true,
            Some(PathBuf::from("/cli.db")),
            Some(DbSetting::Path(PathBuf::from("/config.db"))),
        );
        assert_eq!(location, DbLocation::Disabled);
    }

    #[test]
    fn the_cli_path_wins_over_the_config() {
        for config in [
            None,
            Some(DbSetting::Disabled),
            Some(DbSetting::Path(PathBuf::from("/config.db"))),
        ] {
            assert_eq!(
                choose_location(false, Some(PathBuf::from("/cli.db")), config),
                DbLocation::Explicit(PathBuf::from("/cli.db"))
            );
        }
    }

    #[test]
    fn the_config_decides_without_flags() {
        assert_eq!(
            choose_location(false, None, Some(DbSetting::Disabled)),
            DbLocation::Disabled
        );
        assert_eq!(
            choose_location(false, None, Some(DbSetting::Path(PathBuf::from("/c.db")))),
            DbLocation::Explicit(PathBuf::from("/c.db"))
        );
        assert_eq!(choose_location(false, None, None), DbLocation::Default);
    }
}
