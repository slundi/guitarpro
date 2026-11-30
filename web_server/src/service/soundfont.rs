//! SoundFont resolution for the alphaTab synthesizer (Roadmap-web Part 4.1).
//!
//! Good General MIDI SoundFonts are tens of megabytes (MuseScore's
//! `FluidR3Mono_GM.sf3` ≈ 24 MB, `MS Basic.sf3` ≈ 51 MB), far too large to
//! commit or embed in the binary. Instead the server serves a SoundFont from
//! disk at `GET /api/soundfont`, picked in this order:
//!
//! 1. `--soundfont <path>` CLI flag
//! 2. `soundfont = "<path>"` in `score_server.toml`
//! 3. the first `.sf2` / `.sf3` found in the data directories
//!    (`$XDG_DATA_HOME/guitar-io/soundfonts/`, then
//!    `~/.local/share/guitar-io/soundfonts/`; on Windows
//!    `%APPDATA%\guitar-io\soundfonts\`) — `just soundfont` downloads one
//!    there
//!
//! When nothing is found the frontend falls back to the small `sonivox.sf3`
//! that alphaTab ships with its assets.

use std::path::{Path, PathBuf};

use serde::Serialize;
use thiserror::Error;

use crate::app_dirs::{Kind, app_dirs};

/// File extensions alphaTab's synthesizer can load.
pub const SOUNDFONT_EXTENSIONS: &[&str] = &["sf2", "sf3"];

/// Preferred file names when several SoundFonts sit in a data directory,
/// best first. Anything else is ranked after these, alphabetically.
pub const PREFERRED_SOUNDFONTS: &[&str] = &["MS Basic.sf3", "FluidR3Mono_GM.sf3"];

#[derive(Error, Debug)]
pub enum SoundFontError {
    #[error("SoundFont '{0}' does not exist")]
    NotFound(PathBuf),
    #[error("SoundFont '{0}' is not a regular file")]
    NotAFile(PathBuf),
    #[error("SoundFont '{0}' must have a .sf2 or .sf3 extension")]
    UnsupportedExtension(PathBuf),
    #[error("failed to read SoundFont '{path}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// A validated SoundFont file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundFont {
    pub path: PathBuf,
    /// File name shown to the user (e.g. `FluidR3Mono_GM.sf3`).
    pub name: String,
}

impl SoundFont {
    /// Validate `path`: it must exist, be a regular file and carry a
    /// supported extension.
    pub fn from_path(path: &Path) -> Result<Self, SoundFontError> {
        if !has_soundfont_extension(path) {
            return Err(SoundFontError::UnsupportedExtension(path.to_path_buf()));
        }
        let meta = std::fs::metadata(path).map_err(|source| {
            if source.kind() == std::io::ErrorKind::NotFound {
                SoundFontError::NotFound(path.to_path_buf())
            } else {
                SoundFontError::Io {
                    path: path.to_path_buf(),
                    source,
                }
            }
        })?;
        if !meta.is_file() {
            return Err(SoundFontError::NotAFile(path.to_path_buf()));
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Self {
            path: path.to_path_buf(),
            name,
        })
    }

    /// Current size in bytes, read fresh so a replaced file reports correctly.
    pub fn size(&self) -> Result<u64, SoundFontError> {
        std::fs::metadata(&self.path)
            .map(|meta| meta.len())
            .map_err(|source| SoundFontError::Io {
                path: self.path.clone(),
                source,
            })
    }
}

/// What the frontend is told about the server's SoundFont.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct SoundFontInfo {
    pub available: bool,
    /// File name, e.g. `FluidR3Mono_GM.sf3`.
    pub name: Option<String>,
    pub size_bytes: Option<u64>,
    /// Where to fetch it from; `None` when unavailable.
    pub url: Option<&'static str>,
}

/// Describe `font` (served at `url`). A file deleted after startup is
/// reported as unavailable, so the frontend falls back to its bundled font
/// instead of feeding a 404 to the synthesizer.
pub fn describe(font: Option<&SoundFont>, url: &'static str) -> SoundFontInfo {
    let Some(font) = font else {
        return SoundFontInfo {
            available: false,
            name: None,
            size_bytes: None,
            url: None,
        };
    };
    match font.size() {
        Ok(size) => SoundFontInfo {
            available: true,
            name: Some(font.name.clone()),
            size_bytes: Some(size),
            url: Some(url),
        },
        Err(_) => {
            tracing::warn!(path = %font.path.display(), "configured SoundFont is no longer readable");
            SoundFontInfo {
                available: false,
                name: Some(font.name.clone()),
                size_bytes: None,
                url: None,
            }
        }
    }
}

fn has_soundfont_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            SOUNDFONT_EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

/// Rank used to order candidates: preferred names first, then the rest.
fn preference_rank(name: &str) -> usize {
    PREFERRED_SOUNDFONTS
        .iter()
        .position(|preferred| *preferred == name)
        .unwrap_or(PREFERRED_SOUNDFONTS.len())
}

/// Pick the best SoundFont in `dir` (non-recursive). Returns `None` when the
/// directory is missing, unreadable, or holds no `.sf2` / `.sf3` file.
pub fn discover_in(dir: &Path) -> Option<SoundFont> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut candidates: Vec<SoundFont> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter_map(|path| SoundFont::from_path(&path).ok())
        .collect();
    candidates.sort_by(|left, right| {
        preference_rank(&left.name)
            .cmp(&preference_rank(&right.name))
            .then_with(|| left.name.cmp(&right.name))
    });
    candidates.into_iter().next()
}

/// Data directories searched when no SoundFont is configured explicitly:
/// `guitar-io/soundfonts` in each user data folder (see
/// [`crate::app_dirs`]).
pub fn default_soundfont_dirs() -> Vec<PathBuf> {
    app_dirs(Kind::Data)
        .into_iter()
        .map(|dir| dir.join("soundfonts"))
        .collect()
}

/// Resolve the SoundFont to serve.
///
/// An explicit path (CLI flag or config file) must be valid — a typo is a
/// startup error rather than a silent fallback. Without one, the first hit in
/// `search_dirs` wins and `Ok(None)` means "use the frontend's bundled font".
pub fn resolve(
    explicit: Option<&Path>,
    search_dirs: &[PathBuf],
) -> Result<Option<SoundFont>, SoundFontError> {
    if let Some(path) = explicit {
        return SoundFont::from_path(path).map(Some);
    }
    Ok(search_dirs.iter().find_map(|dir| discover_in(dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn from_path_accepts_sf2_and_sf3_any_case() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.sf2", "b.sf3", "C.SF3"] {
            let path = write(dir.path(), name, b"RIFF");
            let font = SoundFont::from_path(&path).unwrap();
            assert_eq!(font.name, name);
            assert_eq!(font.path, path);
            assert_eq!(font.size().unwrap(), 4);
        }
    }

    #[test]
    fn from_path_rejects_other_extensions() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "notes.txt", b"x");
        assert!(matches!(
            SoundFont::from_path(&path),
            Err(SoundFontError::UnsupportedExtension(_))
        ));
        let no_ext = write(dir.path(), "soundfont", b"x");
        assert!(matches!(
            SoundFont::from_path(&no_ext),
            Err(SoundFontError::UnsupportedExtension(_))
        ));
    }

    #[test]
    fn from_path_reports_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let err = SoundFont::from_path(&dir.path().join("missing.sf3")).unwrap_err();
        assert!(matches!(err, SoundFontError::NotFound(_)));
        assert!(err.to_string().contains("missing.sf3"));
    }

    #[test]
    fn from_path_rejects_directories() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("fonts.sf2");
        std::fs::create_dir(&sub).unwrap();
        assert!(matches!(
            SoundFont::from_path(&sub),
            Err(SoundFontError::NotAFile(_))
        ));
    }

    #[test]
    fn discover_prefers_known_names_then_alphabetical() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "Aaa.sf2", b"x");
        write(dir.path(), "FluidR3Mono_GM.sf3", b"x");
        assert_eq!(discover_in(dir.path()).unwrap().name, "FluidR3Mono_GM.sf3");

        write(dir.path(), "MS Basic.sf3", b"x");
        assert_eq!(discover_in(dir.path()).unwrap().name, "MS Basic.sf3");
    }

    #[test]
    fn discover_falls_back_to_alphabetical_and_ignores_other_files() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "readme.md", b"x");
        write(dir.path(), "zeta.sf3", b"x");
        write(dir.path(), "beta.sf2", b"x");
        assert_eq!(discover_in(dir.path()).unwrap().name, "beta.sf2");
    }

    #[test]
    fn discover_returns_none_for_missing_or_empty_dir() {
        let dir = tempfile::tempdir().unwrap();
        assert!(discover_in(dir.path()).is_none());
        assert!(discover_in(&dir.path().join("nope")).is_none());
    }

    #[test]
    fn resolve_explicit_path_wins_over_search_dirs() {
        let explicit_dir = tempfile::tempdir().unwrap();
        let search_dir = tempfile::tempdir().unwrap();
        let explicit = write(explicit_dir.path(), "mine.sf2", b"x");
        write(search_dir.path(), "MS Basic.sf3", b"x");

        let font = resolve(Some(&explicit), &[search_dir.path().to_path_buf()])
            .unwrap()
            .unwrap();
        assert_eq!(font.path, explicit);
    }

    #[test]
    fn resolve_invalid_explicit_path_is_an_error() {
        let search_dir = tempfile::tempdir().unwrap();
        write(search_dir.path(), "MS Basic.sf3", b"x");
        let missing = search_dir.path().join("typo.sf3");
        assert!(resolve(Some(&missing), &[search_dir.path().to_path_buf()]).is_err());
    }

    #[test]
    fn resolve_searches_dirs_in_order() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        write(second.path(), "late.sf2", b"x");
        let dirs = [first.path().to_path_buf(), second.path().to_path_buf()];
        assert_eq!(resolve(None, &dirs).unwrap().unwrap().name, "late.sf2");

        write(first.path(), "early.sf2", b"x");
        assert_eq!(resolve(None, &dirs).unwrap().unwrap().name, "early.sf2");
    }

    #[test]
    fn resolve_without_anything_is_none() {
        let empty = tempfile::tempdir().unwrap();
        assert!(
            resolve(None, &[empty.path().to_path_buf()])
                .unwrap()
                .is_none()
        );
        assert!(resolve(None, &[]).unwrap().is_none());
    }

    #[test]
    fn soundfont_dirs_are_the_soundfonts_folders_of_the_data_dirs() {
        // The order and fallbacks are `app_dirs`' (tested there).
        let expected: Vec<PathBuf> = app_dirs(Kind::Data)
            .into_iter()
            .map(|dir| dir.join("soundfonts"))
            .collect();
        let dirs = default_soundfont_dirs();
        assert_eq!(dirs, expected);
        assert!(dirs.iter().all(|dir| dir.ends_with("guitar-io/soundfonts")));
    }
}
