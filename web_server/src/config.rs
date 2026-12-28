//! `score_server.toml` config file.
//!
//! Fields mirror the CLI flags. Search order:
//! 1. `./score_server.toml`
//! 2. `$XDG_CONFIG_HOME/guitar-io/score_server.toml`
//! 3. `~/.config/guitar-io/score_server.toml`
//!
//! On Windows, 2–3 are `%APPDATA%\guitar-io\score_server.toml` (see
//! [`crate::app_dirs`]).
//!
//! CLI flags override values read from the file.

use std::path::{Path, PathBuf};

use thiserror::Error;
use toml_span::Span;

use crate::app_dirs::{Kind, app_dirs};
pub use crate::store::DbSetting;

const CONFIG_FILE: &str = "score_server.toml";
use toml_span::value::{Table, ValueInner};

#[derive(Error, Debug)]
pub enum ConfigError {
    #[error("failed to read config file {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("TOML syntax error in {path}: {message}")]
    Parse { path: PathBuf, message: String },
    #[error("invalid type for key '{key}': expected {expected} at bytes {}..{}", .span.start, .span.end)]
    InvalidType {
        key: String,
        expected: &'static str,
        span: Span,
    },
    #[error("invalid value for key '{key}': {message} at bytes {}..{}", .span.start, .span.end)]
    InvalidValue {
        key: String,
        message: String,
        span: Span,
    },
}

/// Values loaded from a `score_server.toml` file. All fields optional so a
/// partial file overrides only the keys it sets; CLI flags override in turn.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    pub port: Option<u16>,
    pub host: Option<String>,
    pub root: Option<PathBuf>,
    /// The audio folders (recordings to play along the scores):
    /// `audio_roots = ["path", …]`; empty for none.
    pub audio_roots: Vec<PathBuf>,
    pub open: Option<bool>,
    /// SoundFont (`.sf2` / `.sf3`) served to the alphaTab player.
    pub soundfont: Option<PathBuf>,
    /// Library index database: `index = "path"`, or `index = false` to
    /// disable it (`true` is the default location, so no setting).
    pub index: Option<DbSetting>,
    /// Favorites / recent files database (user data, not a cache).
    pub favorites: Option<PathBuf>,
    /// MusicBrainz metadata database (user data): `musicbrainz = "path"`,
    /// or `musicbrainz = false` to disable it.
    pub musicbrainz: Option<DbSetting>,
    /// The covers folder's cap, in MiB (default 1024); the covers fetched
    /// longest ago are dropped past it.
    pub cover_cache_mb: Option<u64>,
    /// Let clients edit the metadata of score files (off by default; the
    /// desktop app turns it on unless this is `false`).
    pub allow_edit: Option<bool>,
    /// Index the changes under the root as they happen, after catching up
    /// at startup (off by default; needs the index).
    pub watch: Option<bool>,
}

impl ServerConfig {
    /// Parse a TOML string. Empty input yields the default (all `None`).
    pub fn parse(content: &str) -> Result<Self, ConfigError> {
        if content.trim().is_empty() {
            return Ok(Self::default());
        }
        let value = toml_span::parse(content).map_err(|e| ConfigError::Parse {
            path: PathBuf::new(),
            message: e.to_string(),
        })?;
        let root_table = match value.as_ref() {
            ValueInner::Table(t) => t,
            _ => {
                return Err(ConfigError::InvalidType {
                    key: "<root>".into(),
                    expected: "table",
                    span: value.span,
                });
            }
        };

        Ok(Self {
            port: get_typed_integer::<u16>(root_table, "port")?,
            host: get_str(root_table, "host")?.map(str::to_owned),
            root: get_str(root_table, "root")?.map(PathBuf::from),
            audio_roots: get_str_array(root_table, "audio_roots")?
                .into_iter()
                .map(PathBuf::from)
                .collect(),
            open: get_bool(root_table, "open")?,
            soundfont: get_str(root_table, "soundfont")?.map(PathBuf::from),
            favorites: get_str(root_table, "favorites")?.map(PathBuf::from),
            index: get_db_setting(root_table, "index")?,
            musicbrainz: get_db_setting(root_table, "musicbrainz")?,
            cover_cache_mb: get_typed_integer::<u64>(root_table, "cover_cache_mb")?,
            allow_edit: get_bool(root_table, "allow_edit")?,
            watch: get_bool(root_table, "watch")?,
        })
    }

    /// Read the first `score_server.toml` found in the standard locations.
    /// Returns `Ok(default())` if no file exists.
    pub fn load_default() -> Result<Self, ConfigError> {
        for path in default_search_paths() {
            if path.is_file() {
                return Self::load_from(&path);
            }
        }
        Ok(Self::default())
    }

    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        let content = std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let mut cfg = Self::parse(&content).map_err(|e| match e {
            ConfigError::Parse { message, .. } => ConfigError::Parse {
                path: path.to_path_buf(),
                message,
            },
            other => other,
        })?;
        // Resolve relative `root` / `soundfont` / `index` paths against the
        // config file's directory so `root = "scores"` next to the config
        // does what the operator meant.
        if let Some(parent) = path.parent() {
            for relative in [
                cfg.root.as_mut(),
                cfg.soundfont.as_mut(),
                database_path(cfg.index.as_mut()),
                cfg.favorites.as_mut(),
                database_path(cfg.musicbrainz.as_mut()),
            ]
            .into_iter()
            .flatten()
            .filter(|candidate| candidate.is_relative())
            {
                *relative = parent.join(&*relative);
            }
            for root in cfg.audio_roots.iter_mut().filter(|root| root.is_relative()) {
                *root = parent.join(&*root);
            }
        }
        Ok(cfg)
    }
}

/// The path of a database setting, when it has one.
fn database_path(setting: Option<&mut DbSetting>) -> Option<&mut PathBuf> {
    match setting {
        Some(DbSetting::Path(path)) => Some(path),
        _ => None,
    }
}

fn default_search_paths() -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from(CONFIG_FILE)];
    paths.extend(
        app_dirs(Kind::Config)
            .into_iter()
            .map(|dir| dir.join(CONFIG_FILE)),
    );
    paths
}

// ── Typed extractors (toml-span manual style) ────────────────────────────────

/// An array of non-empty strings; none when the key is absent.
fn get_str_array(t: &Table<'_>, key: &str) -> Result<Vec<String>, ConfigError> {
    let Some(value) = t.get(key) else {
        return Ok(Vec::new());
    };
    let invalid = |span| ConfigError::InvalidType {
        key: key.to_string(),
        expected: "array of strings",
        span,
    };
    let ValueInner::Array(items) = value.as_ref() else {
        return Err(invalid(value.span));
    };
    items
        .iter()
        .map(|item| match item.as_ref() {
            ValueInner::String(text) if !text.trim().is_empty() => Ok(text.to_string()),
            _ => Err(invalid(item.span)),
        })
        .collect()
}

/// A database (`index`, `musicbrainz`): a path, or a boolean (`false`
/// disables, `true` is the default).
fn get_db_setting(t: &Table<'_>, key: &str) -> Result<Option<DbSetting>, ConfigError> {
    match t.get(key) {
        Some(v) => match v.as_ref() {
            ValueInner::String(s) if s.trim().is_empty() => Err(ConfigError::InvalidValue {
                key: key.to_string(),
                message: "empty path".into(),
                span: v.span,
            }),
            ValueInner::String(s) => Ok(Some(DbSetting::Path(PathBuf::from(s.as_ref())))),
            ValueInner::Boolean(false) => Ok(Some(DbSetting::Disabled)),
            ValueInner::Boolean(true) => Ok(None),
            _ => Err(ConfigError::InvalidType {
                key: key.to_string(),
                expected: "string or boolean",
                span: v.span,
            }),
        },
        None => Ok(None),
    }
}

fn get_str<'a>(t: &'a Table<'a>, key: &str) -> Result<Option<&'a str>, ConfigError> {
    match t.get(key) {
        Some(v) => match v.as_ref() {
            ValueInner::String(s) => Ok(Some(s.as_ref())),
            _ => Err(ConfigError::InvalidType {
                key: key.to_string(),
                expected: "string",
                span: v.span,
            }),
        },
        None => Ok(None),
    }
}

fn get_bool(t: &Table<'_>, key: &str) -> Result<Option<bool>, ConfigError> {
    match t.get(key) {
        Some(v) => match v.as_ref() {
            ValueInner::Boolean(b) => Ok(Some(*b)),
            _ => Err(ConfigError::InvalidType {
                key: key.to_string(),
                expected: "boolean",
                span: v.span,
            }),
        },
        None => Ok(None),
    }
}

fn get_typed_integer<T>(t: &Table<'_>, key: &str) -> Result<Option<T>, ConfigError>
where
    T: TryFrom<i64>,
{
    let Some(v) = t.get(key) else {
        return Ok(None);
    };
    let ValueInner::Integer(n) = v.as_ref() else {
        return Err(ConfigError::InvalidType {
            key: key.to_string(),
            expected: "integer",
            span: v.span,
        });
    };
    T::try_from(*n)
        .map(Some)
        .map_err(|_| ConfigError::InvalidValue {
            key: key.to_string(),
            message: format!("value {n} is out of range for this field"),
            span: v.span,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_yields_default() {
        let cfg = ServerConfig::parse("").unwrap();
        assert_eq!(cfg, ServerConfig::default());
        let cfg = ServerConfig::parse("   \n\n").unwrap();
        assert_eq!(cfg, ServerConfig::default());
    }

    #[test]
    fn full_config_parses() {
        let toml = r#"
            port = 8080
            host = "0.0.0.0"
            root = "/srv/scores"
            open = false
            soundfont = "/usr/share/sounds/sf3/FluidR3Mono_GM.sf3"
        "#;
        let cfg = ServerConfig::parse(toml).unwrap();
        assert_eq!(cfg.port, Some(8080));
        assert_eq!(cfg.host, Some("0.0.0.0".to_string()));
        assert_eq!(cfg.root, Some(PathBuf::from("/srv/scores")));
        assert_eq!(cfg.open, Some(false));
        assert_eq!(
            cfg.soundfont,
            Some(PathBuf::from("/usr/share/sounds/sf3/FluidR3Mono_GM.sf3"))
        );
    }

    /// The commented example shipped in the .deb
    /// (`packaging/score_server.toml`).
    const PACKAGED_EXAMPLE: &str = include_str!("../packaging/score_server.toml");

    #[test]
    fn the_packaged_example_changes_nothing_as_shipped() {
        assert_eq!(
            ServerConfig::parse(PACKAGED_EXAMPLE).ok(),
            Some(ServerConfig::default())
        );
    }

    #[test]
    fn the_packaged_example_sets_every_key_once_uncommented() {
        // A setting is a commented `# key = value` line (dprint keeps the
        // space after `#`); the rest is prose.
        let is_key = |key: &str| {
            !key.is_empty() && key.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_')
        };
        let uncommented: String = PACKAGED_EXAMPLE
            .lines()
            .map(|line| match line.strip_prefix("# ") {
                Some(setting)
                    if setting
                        .split_once(" = ")
                        .is_some_and(|(key, _)| is_key(key)) =>
                {
                    setting
                }
                _ => line,
            })
            .map(|line| format!("{line}\n"))
            .collect();
        let parsed = ServerConfig::parse(&uncommented);
        assert!(parsed.is_ok(), "{parsed:?}");
        let parsed = parsed.unwrap_or_default();
        // Exhaustive: a new field fails to compile here until the example
        // documents it.
        let ServerConfig {
            port,
            host,
            root,
            open,
            soundfont,
            index,
            favorites,
            musicbrainz,
            cover_cache_mb,
            allow_edit,
            watch,
            audio_roots,
        } = parsed;
        assert!(!audio_roots.is_empty());
        assert!(port.is_some() && host.is_some() && root.is_some() && open.is_some());
        assert!(soundfont.is_some() && index.is_some() && favorites.is_some());
        assert!(musicbrainz.is_some() && cover_cache_mb.is_some());
        assert!(allow_edit.is_some() && watch.is_some());
    }

    #[test]
    fn audio_roots_are_a_list_of_paths() -> Result<(), Box<dyn std::error::Error>> {
        assert!(ServerConfig::parse("port = 1")?.audio_roots.is_empty());
        for wrong in [
            "audio_roots = \"/a\"",
            "audio_roots = [1]",
            "audio_roots = [\"\"]",
        ] {
            let error = ServerConfig::parse(wrong).err();
            assert!(
                matches!(error, Some(ConfigError::InvalidType { ref key, .. }) if key == "audio_roots"),
                "{wrong}: {error:?}"
            );
        }
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("score_server.toml");
        std::fs::write(&path, "audio_roots = [\"songs\", \"/abs\"]")?;
        assert_eq!(
            ServerConfig::load_from(&path)?.audio_roots,
            [dir.path().join("songs"), PathBuf::from("/abs")]
        );
        Ok(())
    }

    #[test]
    fn soundfont_wrong_type_reports_invalid_type() {
        let err = ServerConfig::parse("soundfont = 42").unwrap_err();
        assert!(
            matches!(err, ConfigError::InvalidType { ref key, expected: "string", .. } if key == "soundfont")
        );
    }

    #[test]
    fn load_from_resolves_relative_soundfont_against_config_dir() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("score_server.toml");
        std::fs::write(
            &cfg_path,
            "soundfont = \"fonts/MS Basic.sf3\"\nroot = \"/abs\"",
        )
        .unwrap();

        let cfg = ServerConfig::load_from(&cfg_path).unwrap();
        assert_eq!(cfg.soundfont, Some(dir.path().join("fonts/MS Basic.sf3")));
        assert_eq!(cfg.root, Some(PathBuf::from("/abs")));
    }

    #[test]
    fn partial_config_leaves_other_fields_none() {
        let cfg = ServerConfig::parse(r#"port = 4000"#).unwrap();
        assert_eq!(cfg.port, Some(4000));
        assert!(cfg.root.is_none());
        assert!(cfg.open.is_none());
        assert!(cfg.soundfont.is_none());
    }

    #[test]
    fn port_overflow_reports_invalid_value_not_invalid_type() {
        let err = ServerConfig::parse(r#"port = 70000"#).unwrap_err();
        assert!(
            matches!(err, ConfigError::InvalidValue { ref key, .. } if key == "port"),
            "expected InvalidValue for out-of-range port, got {err:?}"
        );
    }

    #[test]
    fn negative_port_reports_invalid_value() {
        let err = ServerConfig::parse(r#"port = -1"#).unwrap_err();
        assert!(matches!(err, ConfigError::InvalidValue { ref key, .. } if key == "port"));
    }

    #[test]
    fn wrong_type_reports_invalid_type() {
        let err = ServerConfig::parse(r#"port = "3000""#).unwrap_err();
        assert!(
            matches!(err, ConfigError::InvalidType { ref key, expected: "integer", .. } if key == "port")
        );
    }

    #[test]
    fn syntax_error_reports_parse() {
        let err = ServerConfig::parse("port = ==").unwrap_err();
        assert!(matches!(err, ConfigError::Parse { .. }));
    }

    #[test]
    fn load_from_resolves_relative_root_against_config_dir() {
        let dir = std::env::temp_dir().join(format!("ws_cfg_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("score_server.toml");
        std::fs::write(&cfg_path, r#"root = "scores""#).unwrap();

        let cfg = ServerConfig::load_from(&cfg_path).unwrap();
        assert_eq!(cfg.root, Some(dir.join("scores")));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn index_takes_a_path_or_a_boolean() {
        let path = ServerConfig::parse(r#"index = "/var/cache/scores.db""#).unwrap();
        assert_eq!(
            path.index,
            Some(DbSetting::Path(PathBuf::from("/var/cache/scores.db")))
        );
        let off = ServerConfig::parse("index = false").unwrap();
        assert_eq!(off.index, Some(DbSetting::Disabled));
        let on = ServerConfig::parse("index = true").unwrap();
        assert_eq!(on.index, None);
        assert_eq!(ServerConfig::parse("port = 1").unwrap().index, None);
    }

    #[test]
    fn index_rejects_other_types_and_empty_paths() {
        let err = ServerConfig::parse("index = 3").unwrap_err();
        assert!(matches!(err, ConfigError::InvalidType { ref key, .. } if key == "index"));
        let err = ServerConfig::parse(r#"index = " ""#).unwrap_err();
        assert!(matches!(err, ConfigError::InvalidValue { ref key, .. } if key == "index"));
    }

    #[test]
    fn the_config_is_looked_for_here_then_in_the_config_folders() {
        let paths = default_search_paths();
        assert_eq!(paths.first(), Some(&PathBuf::from("score_server.toml")));
        assert!(paths.len() > 1, "{paths:?}");
        assert!(
            paths[1..]
                .iter()
                .all(|path| path.ends_with("guitar-io/score_server.toml")),
            "{paths:?}"
        );
    }

    #[test]
    fn favorites_path_parses_and_resolves_relative_to_the_config() {
        let cfg = ServerConfig::parse(r#"favorites = "/data/library.db""#).unwrap();
        assert_eq!(cfg.favorites, Some(PathBuf::from("/data/library.db")));
        assert!(ServerConfig::parse("favorites = 1").is_err());

        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("score_server.toml");
        std::fs::write(&cfg_path, r#"favorites = "data/library.db""#).unwrap();
        let cfg = ServerConfig::load_from(&cfg_path).unwrap();
        assert_eq!(cfg.favorites, Some(dir.path().join("data/library.db")));
    }

    #[test]
    fn musicbrainz_takes_a_path_or_false_and_resolves_relative_paths() {
        let off = ServerConfig::parse("musicbrainz = false").unwrap();
        assert_eq!(off.musicbrainz, Some(DbSetting::Disabled));
        assert_eq!(
            ServerConfig::parse("musicbrainz = true")
                .unwrap()
                .musicbrainz,
            None
        );
        assert!(ServerConfig::parse("musicbrainz = 2").is_err());

        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("score_server.toml");
        std::fs::write(&cfg_path, r#"musicbrainz = "data/musicbrainz.db""#).unwrap();
        let cfg = ServerConfig::load_from(&cfg_path).unwrap();
        assert_eq!(
            cfg.musicbrainz,
            Some(DbSetting::Path(dir.path().join("data/musicbrainz.db")))
        );
    }

    #[test]
    fn cover_cache_mb_is_a_positive_size() {
        assert_eq!(
            ServerConfig::parse("cover_cache_mb = 256")
                .unwrap()
                .cover_cache_mb,
            Some(256)
        );
        assert_eq!(
            ServerConfig::parse("port = 1").unwrap().cover_cache_mb,
            None
        );
        assert!(ServerConfig::parse("cover_cache_mb = -1").is_err());
        assert!(ServerConfig::parse(r#"cover_cache_mb = "1G""#).is_err());
    }

    #[test]
    fn watch_is_a_boolean() -> Result<(), ConfigError> {
        assert_eq!(ServerConfig::parse("watch = true")?.watch, Some(true));
        assert_eq!(ServerConfig::parse("watch = false")?.watch, Some(false));
        assert_eq!(ServerConfig::parse("port = 1")?.watch, None);
        assert!(ServerConfig::parse("watch = 1").is_err());
        Ok(())
    }

    #[test]
    fn allow_edit_is_a_boolean() {
        assert_eq!(
            ServerConfig::parse("allow_edit = true").unwrap().allow_edit,
            Some(true)
        );
        assert_eq!(
            ServerConfig::parse("allow_edit = false")
                .unwrap()
                .allow_edit,
            Some(false)
        );
        assert_eq!(ServerConfig::parse("port = 1").unwrap().allow_edit, None);
        assert!(ServerConfig::parse(r#"allow_edit = "yes""#).is_err());
    }

    #[test]
    fn load_from_resolves_a_relative_index_path() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("score_server.toml");
        std::fs::write(&cfg_path, r#"index = "cache/index.db""#).unwrap();
        let cfg = ServerConfig::load_from(&cfg_path).unwrap();
        assert_eq!(
            cfg.index,
            Some(DbSetting::Path(dir.path().join("cache/index.db")))
        );
    }

    #[test]
    fn load_from_preserves_absolute_root() {
        let dir = std::env::temp_dir().join(format!("ws_cfg_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("score_server.toml");
        std::fs::write(&cfg_path, r#"root = "/etc/scores""#).unwrap();

        let cfg = ServerConfig::load_from(&cfg_path).unwrap();
        assert_eq!(cfg.root, Some(PathBuf::from("/etc/scores")));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
