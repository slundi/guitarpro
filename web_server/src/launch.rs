//! Startup shared by `score_server` and the desktop app (`desktop/`): read
//! the config file, open the databases, build the [`AppState`], preload a
//! score. Each binary then binds its own listener and serves the router of
//! [`crate::frontend`].
//!
//! Precedence is the same everywhere: a CLI value ([`Overrides`]) > the
//! config file ([`ServerConfig`]) > the built-in default.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::config::ServerConfig;
use crate::service::musicbrainz::covers::{CoverConfig, DEFAULT_CAP_MB};
use crate::service::soundfont;
use crate::state::AppState;
use crate::store::index::{self, LibraryIndex};
use crate::store::musicbrainz::{self, MusicBrainzDb};
use crate::store::userdata::{self, UserLibrary};
use crate::store::{DbLocation, choose_location};

/// Values given on the command line, which win over the config file. All
/// empty ([`Default`]) is "use the config file, else the defaults".
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Overrides {
    /// Root directory allowed for `/api/score/open`.
    pub root: Option<PathBuf>,
    /// Audio folders; none: the config file's.
    pub audio_roots: Vec<PathBuf>,
    /// Playback SoundFont (`.sf2` / `.sf3`).
    pub soundfont: Option<PathBuf>,
    /// Library index database.
    pub index: Option<PathBuf>,
    /// Turn the library index off.
    pub no_index: bool,
    /// Favorites / recent files database.
    pub favorites: Option<PathBuf>,
    /// MusicBrainz metadata database.
    pub musicbrainz: Option<PathBuf>,
    /// Turn MusicBrainz metadata off.
    pub no_musicbrainz: bool,
    /// Let clients edit score files (`allow_edit` in the config does too).
    pub allow_edit: bool,
    /// Watch the library for changes (`Some(false)`: not even if the config
    /// says so).
    pub watch: Option<bool>,
}

/// The config file at `path`, else the first `score_server.toml` found in
/// the standard locations (none found: every value is unset).
pub fn load_config(path: Option<&Path>) -> Result<ServerConfig> {
    match path {
        Some(path) => ServerConfig::load_from(path)
            .with_context(|| format!("Failed to load config from '{}'", path.display())),
        None => ServerConfig::load_default().context("Failed to load default config file"),
    }
}

/// The server's state: the file-open root, the SoundFont and the three
/// databases, from `overrides` then `config`. A database asked for by path
/// must open; a default one that can't only turns its feature off.
///
/// Nothing runs in the background yet: call [`AppState::spawn_sweep`] from
/// inside the Tokio runtime that serves it.
pub fn build_state(overrides: Overrides, config: &ServerConfig) -> Result<AppState> {
    let root_input = overrides
        .root
        .or_else(|| config.root.clone())
        .unwrap_or_else(default_root);
    let root = root_input.canonicalize().with_context(|| {
        format!(
            "Root directory '{}' does not exist or is not accessible",
            root_input.display()
        )
    })?;
    tracing::info!(root = %root.display(), "file open root");

    let audio_roots = audio_roots(if overrides.audio_roots.is_empty() {
        config.audio_roots.clone()
    } else {
        overrides.audio_roots
    });

    let soundfont_input = overrides.soundfont.or_else(|| config.soundfont.clone());
    let soundfont = soundfont::resolve(
        soundfont_input.as_deref(),
        &soundfont::default_soundfont_dirs(),
    )
    .context("Invalid --soundfont / `soundfont` config value")?;
    match &soundfont {
        Some(font) => tracing::info!(path = %font.path.display(), "serving SoundFont"),
        None => tracing::info!(
            "no SoundFont configured — playback uses alphaTab's bundled font (run `just soundfont` for a better one)"
        ),
    }

    // MusicBrainz first: the index's text index takes its names from it.
    let musicbrainz = open_musicbrainz(choose_location(
        overrides.no_musicbrainz,
        overrides.musicbrainz,
        config.musicbrainz.clone(),
    ))?;
    let index = open_index(
        choose_location(overrides.no_index, overrides.index, config.index.clone()),
        musicbrainz.as_ref().map(MusicBrainzDb::db_path),
    )?;
    let userdata = open_userdata(overrides.favorites.or_else(|| config.favorites.clone()))?;

    Ok(AppState::new(root)
        .with_soundfont(soundfont)
        .with_audio_roots(audio_roots)
        .with_index(index)
        .with_userdata(userdata)
        .with_musicbrainz(musicbrainz)
        .with_allow_edit(overrides.allow_edit || config.allow_edit.unwrap_or(false))
        .with_watch(overrides.watch.or(config.watch).unwrap_or(false))
        .with_covers(CoverConfig {
            cap_bytes: config
                .cover_cache_mb
                .unwrap_or(DEFAULT_CAP_MB)
                .saturating_mul(1024 * 1024),
            ..CoverConfig::default()
        }))
}

/// The audio folders as absolute paths. One that isn't there is only
/// warned about (a drive not plugged in): what was indexed of it stays.
fn audio_roots(given: Vec<PathBuf>) -> Vec<PathBuf> {
    given
        .into_iter()
        .map(|root| match root.canonicalize() {
            Ok(found) => {
                tracing::info!(path = %found.display(), "audio folder");
                found
            }
            Err(err) => {
                tracing::warn!(path = %root.display(), "audio folder unavailable: {err}");
                std::path::absolute(&root).unwrap_or(root)
            }
        })
        .collect()
}

/// Open a score passed on the command line as a session, so the frontend
/// can pick it up via `?id=<uuid>`. A bad path or an unparsable file is a
/// hard error at launch.
pub async fn preload_file(state: &AppState, path: &Path) -> Result<uuid::Uuid> {
    let summary = state
        .scores
        .preload(path)
        .await
        .with_context(|| format!("Failed to preload '{}'", path.display()))?;
    tracing::info!(id = ?summary.id, path = %path.display(), "preloaded score");
    Ok(summary.id)
}

/// `RUST_LOG` when set and not blank, else `default`. Without a default the
/// filter would show errors only, and a server started where no browser
/// opens would say nothing at all.
pub fn log_directives(rust_log: Option<String>, default: &str) -> String {
    rust_log
        .filter(|directives| !directives.trim().is_empty())
        .unwrap_or_else(|| default.to_owned())
}

/// The user's home folder, else `/`.
pub fn default_root() -> PathBuf {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/"))
}

/// Open the library index. One asked for by path must open (a typo is a
/// startup error); the default one only warns and stays off. It's never
/// filled automatically: "Re-index" (`POST /api/index/rebuild`) does.
fn open_index(location: DbLocation, musicbrainz: Option<&Path>) -> Result<Option<LibraryIndex>> {
    let (path, explicit) = match location {
        DbLocation::Disabled => {
            tracing::info!("library index disabled");
            return Ok(None);
        }
        DbLocation::Explicit(path) => (path, true),
        DbLocation::Default => match index::default_db_path() {
            Some(path) => (path, false),
            None => {
                tracing::warn!("no cache directory for the library index — search is off");
                return Ok(None);
            }
        },
    };
    match LibraryIndex::open_with_musicbrainz(&path, musicbrainz) {
        Ok(index) => {
            tracing::info!(path = %path.display(), "library index");
            Ok(Some(index))
        }
        Err(err) if explicit => Err(anyhow::Error::new(err))
            .with_context(|| format!("Cannot open the library index '{}'", path.display())),
        Err(err) => {
            tracing::warn!(path = %path.display(), "library index unavailable, search is off: {err}");
            Ok(None)
        }
    }
}

/// Open the favorites / recents database. One asked for by path must open;
/// the default one only warns (favorites and recents are then off).
fn open_userdata(explicit: Option<PathBuf>) -> Result<Option<UserLibrary>> {
    let is_explicit = explicit.is_some();
    let Some(path) = explicit.or_else(userdata::default_db_path) else {
        tracing::warn!("no data directory for favorites — favorites and recent files are off");
        return Ok(None);
    };
    match UserLibrary::open(&path) {
        Ok(library) => {
            tracing::info!(path = %path.display(), "favorites and recent files");
            Ok(Some(library))
        }
        Err(err) if is_explicit => Err(anyhow::Error::new(err))
            .with_context(|| format!("Cannot open the favorites database '{}'", path.display())),
        Err(err) => {
            tracing::warn!(path = %path.display(), "favorites and recent files are off: {err}");
            Ok(None)
        }
    }
}

/// Open the MusicBrainz database. One asked for by path must open; the
/// default one only warns (MusicBrainz metadata is then off).
fn open_musicbrainz(location: DbLocation) -> Result<Option<MusicBrainzDb>> {
    let (path, explicit) = match location {
        DbLocation::Disabled => {
            tracing::info!("MusicBrainz metadata disabled");
            return Ok(None);
        }
        DbLocation::Explicit(path) => (path, true),
        DbLocation::Default => match musicbrainz::default_db_path() {
            Some(path) => (path, false),
            None => {
                tracing::warn!("no data directory for MusicBrainz metadata — it's off");
                return Ok(None);
            }
        },
    };
    match MusicBrainzDb::open(&path) {
        Ok(db) => {
            tracing::info!(path = %path.display(), "MusicBrainz metadata");
            Ok(Some(db))
        }
        Err(err) if explicit => Err(anyhow::Error::new(err))
            .with_context(|| format!("Cannot open the MusicBrainz database '{}'", path.display())),
        Err(err) => {
            tracing::warn!(path = %path.display(), "MusicBrainz metadata is off: {err}");
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT: &str = "warn,score_server=info,web_server=info";

    /// Overrides with every database explicit, inside `dir`.
    fn overrides_in(dir: &Path) -> Overrides {
        Overrides {
            root: Some(dir.to_path_buf()),
            index: Some(dir.join("index.db")),
            favorites: Some(dir.join("library.db")),
            musicbrainz: Some(dir.join("musicbrainz.db")),
            ..Overrides::default()
        }
    }

    /// A path no database can be created at: its parent is a file.
    fn unopenable(dir: &Path) -> Result<PathBuf> {
        let file = dir.join("not-a-folder");
        std::fs::write(&file, b"")?;
        Ok(file.join("x.db"))
    }

    #[test]
    fn without_rust_log_the_default_applies() {
        assert_eq!(log_directives(None, DEFAULT), DEFAULT);
        assert_eq!(log_directives(Some("  ".to_owned()), DEFAULT), DEFAULT);
        assert!(tracing_subscriber::EnvFilter::try_new(DEFAULT).is_ok());
    }

    #[test]
    fn rust_log_wins_when_set() {
        assert_eq!(log_directives(Some("debug".to_owned()), DEFAULT), "debug");
    }

    #[test]
    fn explicit_databases_all_open() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let state = build_state(overrides_in(dir.path()), &ServerConfig::default())?;
        assert_eq!(state.root, dir.path().canonicalize()?);
        for name in ["index.db", "library.db", "musicbrainz.db"] {
            assert!(dir.path().join(name).is_file(), "{name}");
        }
        Ok(())
    }

    #[test]
    fn the_cli_root_wins_over_the_config_file() -> Result<()> {
        let cli = tempfile::tempdir()?;
        let config = ServerConfig {
            root: Some(PathBuf::from("/definitely/not/here")),
            ..ServerConfig::default()
        };
        let state = build_state(overrides_in(cli.path()), &config)?;
        assert_eq!(state.root, cli.path().canonicalize()?);
        Ok(())
    }

    #[test]
    fn a_missing_root_is_a_startup_error() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let overrides = Overrides {
            root: Some(dir.path().join("missing")),
            ..overrides_in(dir.path())
        };
        let message = build_state(overrides, &ServerConfig::default())
            .err()
            .map(|err| format!("{err:#}"))
            .unwrap_or_default();
        assert!(message.contains("does not exist"), "{message}");
        Ok(())
    }

    #[test]
    fn an_explicit_database_that_cannot_open_is_a_startup_error() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let bad = unopenable(dir.path())?;
        for (overrides, expected) in [
            (
                Overrides {
                    index: Some(bad.clone()),
                    ..overrides_in(dir.path())
                },
                "library index",
            ),
            (
                Overrides {
                    favorites: Some(bad.clone()),
                    ..overrides_in(dir.path())
                },
                "favorites database",
            ),
            (
                Overrides {
                    musicbrainz: Some(bad.clone()),
                    ..overrides_in(dir.path())
                },
                "MusicBrainz database",
            ),
        ] {
            let error = build_state(overrides, &ServerConfig::default()).err();
            let message = error.map(|err| format!("{err:#}")).unwrap_or_default();
            assert!(message.contains(expected), "{expected}: {message}");
        }
        Ok(())
    }

    #[test]
    fn disabled_databases_stay_off() -> Result<()> {
        assert!(open_index(DbLocation::Disabled, None)?.is_none());
        assert!(open_musicbrainz(DbLocation::Disabled)?.is_none());
        let dir = tempfile::tempdir()?;
        let overrides = Overrides {
            no_index: true,
            no_musicbrainz: true,
            ..overrides_in(dir.path())
        };
        build_state(overrides, &ServerConfig::default())?;
        assert!(!dir.path().join("index.db").exists());
        assert!(!dir.path().join("musicbrainz.db").exists());
        Ok(())
    }

    #[test]
    fn editing_is_off_unless_the_cli_or_the_config_turns_it_on() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let state = build_state(overrides_in(dir.path()), &ServerConfig::default())?;
        assert!(!state.allow_edit);
        let state = build_state(
            Overrides {
                allow_edit: true,
                ..overrides_in(dir.path())
            },
            &ServerConfig::default(),
        )?;
        assert!(state.allow_edit && state.metadata.allow_edit());
        let config = ServerConfig {
            allow_edit: Some(true),
            ..ServerConfig::default()
        };
        assert!(build_state(overrides_in(dir.path()), &config)?.allow_edit);
        Ok(())
    }

    #[test]
    fn watching_is_off_by_default_and_the_cli_wins_over_the_config() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let watch = |cli: Option<bool>, config: Option<bool>| -> Result<bool> {
            let overrides = Overrides {
                watch: cli,
                ..overrides_in(dir.path())
            };
            let config = ServerConfig {
                watch: config,
                ..ServerConfig::default()
            };
            Ok(build_state(overrides, &config)?.watch)
        };
        assert!(!watch(None, None)?);
        assert!(watch(None, Some(true))?);
        assert!(watch(Some(true), None)?);
        assert!(!watch(Some(false), Some(true))?, "--no-watch");
        Ok(())
    }

    #[tokio::test]
    async fn audio_folders_come_from_the_cli_else_the_config() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let config = ServerConfig {
            audio_roots: vec![dir.path().join("unplugged")],
            ..ServerConfig::default()
        };
        // One that isn't there doesn't stop the server.
        let state = build_state(overrides_in(dir.path()), &config)?;
        assert_eq!(state.audio_roots, [dir.path().join("unplugged")]);
        assert!(state.audio.status().await?.enabled);
        let overrides = Overrides {
            audio_roots: vec![dir.path().to_path_buf()],
            ..overrides_in(dir.path())
        };
        let state = build_state(overrides, &config)?;
        assert_eq!(state.audio_roots, [dir.path().canonicalize()?]);
        Ok(())
    }

    #[test]
    fn a_config_file_given_by_path_must_load() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let missing = dir.path().join("missing.toml");
        let message = load_config(Some(&missing))
            .err()
            .map(|err| format!("{err:#}"))
            .unwrap_or_default();
        assert!(message.contains("Failed to load config"), "{message}");

        let file = dir.path().join("score_server.toml");
        std::fs::write(&file, "port = 4000\n")?;
        assert_eq!(load_config(Some(&file))?.port, Some(4000));
        Ok(())
    }

    #[tokio::test]
    async fn preloading_a_score_gives_its_session_id() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let state = build_state(overrides_in(dir.path()), &ServerConfig::default())?;
        let score = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Chords.gp5");
        let id = preload_file(&state, &score).await?;
        assert!(state.sessions.get(id).await.is_some());

        let missing = preload_file(&state, &dir.path().join("nope.gp5")).await;
        assert!(missing.is_err());
        Ok(())
    }
}
