//! The names a score is sorted by: its sure MusicBrainz match first, then
//! its own info, then (for the files being organized) a guess: `Artist -
//! Title` read from the file name, else the folder it is in as the artist
//! (`Metallica/One.gp5`).

use std::path::Path;

use serde::Serialize;

use crate::store::index::search::{artist_group_key, fold};
use crate::store::musicbrainz::keys::strip_track_number;

/// Where a name came from.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Musicbrainz,
    File,
    /// Guessed from the file name.
    FileName,
    /// Guessed from the folder the file is in.
    Folder,
}

impl Source {
    pub fn is_guess(self) -> bool {
        matches!(self, Self::FileName | Self::Folder)
    }
}

/// Names one source gives (trimmed, an empty one is none).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
}

impl Known {
    pub fn new(artist: Option<String>, album: Option<String>, title: Option<String>) -> Self {
        let tidy = |value: Option<String>| {
            value
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        Self {
            artist: tidy(artist),
            album: tidy(album),
            title: tidy(title),
        }
    }
}

/// The names a score is sorted by.
#[derive(Serialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Names {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
    /// From a sure MusicBrainz match only.
    pub year: Option<u16>,
}

/// Where the artist and the title came from.
#[derive(Serialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sources {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<Source>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<Source>,
}

impl Sources {
    /// The artist or the title is a guess.
    pub fn guessed(&self) -> bool {
        self.artist.is_some_and(Source::is_guess) || self.title.is_some_and(Source::is_guess)
    }
}

/// What a guess may not take for an artist folder.
pub struct Guessing<'a> {
    /// The library root (a file right in it has no artist folder).
    pub root: &'a Path,
    /// The orphan folder (it holds many artists).
    pub orphan_folder: &'a str,
}

/// The names of the score at `path`: each from its sure MusicBrainz match,
/// else its own info, else (with `guessing`) its file or folder name.
pub fn resolve(
    path: &Path,
    musicbrainz: Option<(&Known, Option<u16>)>,
    file: &Known,
    guessing: Option<&Guessing<'_>>,
) -> (Names, Sources) {
    let mut names = Names::default();
    let mut sources = Sources::default();
    let found = musicbrainz
        .map(|(known, _)| (Source::Musicbrainz, known))
        .into_iter()
        .chain(std::iter::once((Source::File, file)));
    for (source, known) in found {
        if names.artist.is_none() && known.artist.is_some() {
            names.artist.clone_from(&known.artist);
            sources.artist = Some(source);
        }
        if names.title.is_none() && known.title.is_some() {
            names.title.clone_from(&known.title);
            sources.title = Some(source);
        }
        if names.album.is_none() {
            names.album.clone_from(&known.album);
        }
    }
    names.year = musicbrainz.and_then(|(_, year)| year);

    if let Some(guessing) = guessing {
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (guessed_artist, guessed_title) = split_file_name(&stem, names.artist.as_deref());
        if names.artist.is_none() {
            if let Some(artist) = guessed_artist {
                names.artist = Some(artist);
                sources.artist = Some(Source::FileName);
            } else if let Some(artist) = folder_artist(path, guessing) {
                names.artist = Some(artist);
                sources.artist = Some(Source::Folder);
            }
        }
        if names.title.is_none() && !guessed_title.is_empty() {
            names.title = Some(guessed_title);
            sources.title = Some(Source::FileName);
        }
    }
    (names, sources)
}

/// The artist and title a file name tells: `Artist - Title` (a leading
/// track number dropped, `_` as spaces when the name has none). When the
/// artist is known already, only a name starting with it is split; else the
/// whole name is the title.
fn split_file_name(stem: &str, known_artist: Option<&str>) -> (Option<String>, String) {
    let spaced = if stem.contains(' ') {
        stem.to_string()
    } else {
        stem.replace('_', " ")
    };
    let text = strip_track_number(spaced.trim()).trim();
    if let Some((left, right)) = text.split_once(" - ") {
        let (left, right) = (left.trim(), right.trim());
        if !left.is_empty() && !right.is_empty() {
            match known_artist {
                None => return (Some(left.to_string()), right.to_string()),
                Some(artist) if artist_group_key(artist) == artist_group_key(left) => {
                    return (None, right.to_string());
                }
                Some(_) => {}
            }
        }
    }
    (None, text.to_string())
}

/// The folder `path` is in, as an artist: not the library root, the orphan
/// folder, a letter folder (`M`, `#`) nor a fallback one (`_Unknown album`).
fn folder_artist(path: &Path, guessing: &Guessing<'_>) -> Option<String> {
    let folder = path.parent()?;
    if folder == guessing.root {
        return None;
    }
    let name = folder.file_name()?.to_str()?.trim();
    let usable = name.chars().count() > 1
        && !name.starts_with('_')
        && fold(name) != fold(guessing.orphan_folder);
    usable.then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(artist: Option<&str>, title: Option<&str>) -> Known {
        Known::new(artist.map(str::to_string), None, title.map(str::to_string))
    }

    fn guess(path: &str) -> (Names, Sources) {
        let guessing = Guessing {
            root: Path::new("/lib"),
            orphan_folder: "_Orphan-tracks",
        };
        resolve(Path::new(path), None, &Known::default(), Some(&guessing))
    }

    #[test]
    fn musicbrainz_comes_first_then_the_file() {
        let musicbrainz = known(Some("Metallica"), None);
        let file = Known::new(
            Some("metalica".to_string()),
            Some(" Black ".to_string()),
            Some("Nothing Else Matters".to_string()),
        );
        let (names, sources) = resolve(
            Path::new("/lib/x.gp5"),
            Some((&musicbrainz, Some(1991))),
            &file,
            None,
        );
        assert_eq!(names.artist.as_deref(), Some("Metallica"));
        assert_eq!(names.title.as_deref(), Some("Nothing Else Matters"));
        assert_eq!(names.album.as_deref(), Some("Black"));
        assert_eq!(names.year, Some(1991));
        assert_eq!(sources.artist, Some(Source::Musicbrainz));
        assert_eq!(sources.title, Some(Source::File));
        assert!(!sources.guessed());
        // Empty values are none.
        assert_eq!(
            Known::new(Some("  ".to_string()), None, None),
            Known::default()
        );
    }

    #[test]
    fn a_file_name_tells_artist_and_title() {
        let (names, sources) = guess("/lib/pack/01 - Metallica - One.gp5");
        assert_eq!(names.artist.as_deref(), Some("Metallica"));
        assert_eq!(names.title.as_deref(), Some("One"));
        assert_eq!(sources.artist, Some(Source::FileName));
        assert!(sources.guessed());

        let (names, _) = guess("/lib/pack/Iron_Maiden_-_The_Trooper.gp5");
        assert_eq!(names.artist.as_deref(), Some("Iron Maiden"));
        assert_eq!(names.title.as_deref(), Some("The Trooper"));
    }

    #[test]
    fn else_the_folder_is_the_artist() {
        let (names, sources) = guess("/lib/Metallica/One.gp5");
        assert_eq!(names.artist.as_deref(), Some("Metallica"));
        assert_eq!(names.title.as_deref(), Some("One"));
        assert_eq!(sources.artist, Some(Source::Folder));
        assert_eq!(sources.title, Some(Source::FileName));
        // Not the root, a letter, the orphan folder or a fallback folder.
        for path in [
            "/lib/One.gp5",
            "/lib/M/One.gp5",
            "/lib/#/One.gp5",
            "/lib/M/_orphan-TRACKS/One.gp5",
            "/lib/M/Mew/_Unknown album/One.gp5",
        ] {
            assert_eq!(guess(path).0.artist, None, "{path}");
        }
    }

    #[test]
    fn a_known_artist_only_splits_a_name_starting_with_it() {
        let file = known(Some("The Beatles"), None);
        let (names, _) = resolve(
            Path::new("/lib/Beatles - Help.gp5"),
            None,
            &file,
            Some(&Guessing {
                root: Path::new("/lib"),
                orphan_folder: "_O",
            }),
        );
        assert_eq!(names.title.as_deref(), Some("Help"));
        let (names, _) = resolve(
            Path::new("/lib/One - Live.gp5"),
            None,
            &known(Some("Metallica"), None),
            Some(&Guessing {
                root: Path::new("/lib"),
                orphan_folder: "_O",
            }),
        );
        assert_eq!(names.title.as_deref(), Some("One - Live"));
        assert_eq!(names.artist.as_deref(), Some("Metallica"));
    }
}
