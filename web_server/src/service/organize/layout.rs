//! The folder layout scores are sorted into: a pattern of folders and a
//! file name, `{letter}/{artist}/{title}` by default. Each part is filled
//! like the rename pattern (Part 15): values made safe, an empty value
//! taking its separators with it. An artist's only file goes to the orphan
//! folder instead of a folder of its own: `M/_Orphan-tracks/Mew - Title`.

use crate::service::metadata::rename::{Segment, clean, fill, segments};
use crate::store::index::search::fold;

/// The layout used until the user sets one.
pub const DEFAULT_LAYOUT: &str = "{letter}/{artist}/{title}";
/// Where an artist's only file goes, until the user names it.
pub const DEFAULT_ORPHAN_FOLDER: &str = "_Orphan-tracks";
/// The tokens a layout may use.
pub const TOKENS: [&str; 6] = ["letter", "artist", "album", "title", "year", "format"];
const MAX_LAYOUT_CHARS: usize = 200;
const MAX_FOLDERS: usize = 6;
const MAX_FOLDER_NAME_CHARS: usize = 100;
/// Leading words `{letter}` skips (lower case, accents folded): "The
/// Beatles" goes under B, "Les Négresses Vertes" under N, "L'Arc~en~Ciel"
/// under A.
const ARTICLES: [&str; 11] = [
    "the ",
    "les ",
    "la ",
    "le ",
    "l'",
    "l\u{2019}",
    "die ",
    "der ",
    "das ",
    "el ",
    "los ",
];

/// A checked layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    folders: Vec<Vec<Segment>>,
    file: Vec<Segment>,
}

/// What fills a layout for one score.
#[derive(Debug, Clone, Copy, Default)]
pub struct LayoutValues<'a> {
    pub artist: Option<&'a str>,
    pub album: Option<&'a str>,
    pub title: Option<&'a str>,
    pub year: Option<u16>,
    /// The file's extension, lower case (`gp5`).
    pub format: &'a str,
    /// The file's name now, without extension: the title when it has none.
    pub stem: &'a str,
}

/// Where a score goes: folders under the library root, and a file name
/// without extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub folders: Vec<String>,
    pub stem: String,
    /// The folder named after the artist (folders whose names differ only
    /// as artist names do, "The Beatles" and "Beatles", are one); `None`
    /// in the orphan folder.
    pub artist_level: Option<usize>,
}

impl Layout {
    /// `pattern` as a layout, or why it can't sort files.
    pub fn parse(pattern: &str) -> Result<Self, String> {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            return Err("the layout is empty".to_string());
        }
        if pattern.chars().count() > MAX_LAYOUT_CHARS {
            return Err(format!(
                "the layout is longer than {MAX_LAYOUT_CHARS} characters"
            ));
        }
        if pattern.contains('\\') {
            return Err("use / between folders".to_string());
        }
        let parts: Vec<&str> = pattern.split('/').map(str::trim).collect();
        if parts.iter().any(|part| part.is_empty()) {
            return Err("an empty folder name (two / in a row, or one at an end)".to_string());
        }
        if parts.len() > MAX_FOLDERS + 1 {
            return Err(format!("at most {MAX_FOLDERS} folders"));
        }
        let mut parsed = parts
            .iter()
            .map(|part| segments(part, &TOKENS))
            .collect::<Result<Vec<_>, _>>()?;
        let Some(file) = parsed.pop() else {
            return Err("the layout is empty".to_string());
        };
        if !file.iter().any(|segment| segment.is_token("title")) {
            return Err("the file name needs {title}".to_string());
        }
        for folder in &parsed {
            if render(folder, |_| "x".to_string()).is_none() {
                return Err("a folder name is only dots or spaces".to_string());
            }
        }
        Ok(Self {
            folders: parsed,
            file,
        })
    }

    /// The default layout.
    pub fn default_layout() -> Self {
        Self::parse(DEFAULT_LAYOUT).unwrap_or(Self {
            folders: Vec::new(),
            file: vec![Segment::Token("title".to_string())],
        })
    }

    /// The first folder naming the artist: an orphan's folder takes its
    /// place (and the folders after it).
    fn artist_folder(&self) -> Option<usize> {
        self.folders
            .iter()
            .position(|folder| folder.iter().any(|segment| segment.is_token("artist")))
    }

    /// Whether an artist's only file goes to the orphan folder.
    pub fn has_orphans(&self) -> bool {
        self.artist_folder().is_some()
    }

    /// Whether a score without an artist can't be placed (`{artist}` or
    /// `{letter}` anywhere).
    pub fn needs_artist(&self) -> bool {
        self.folders
            .iter()
            .chain(std::iter::once(&self.file))
            .flatten()
            .any(|segment| segment.is_token("artist") || segment.is_token("letter"))
    }

    /// Where a score with `values` goes; in `orphan_folder` when given (and
    /// the layout has an artist folder). `None` without the artist the
    /// layout needs.
    pub fn place(
        &self,
        values: &LayoutValues<'_>,
        orphan_folder: Option<&str>,
    ) -> Option<Placement> {
        let artist = values
            .artist
            .map(str::trim)
            .filter(|artist| !artist.is_empty());
        if self.needs_artist() && artist.is_none() {
            return None;
        }
        let value = |token: &str| -> String {
            let text = match token {
                "letter" => return artist.map(letter).unwrap_or_default(),
                "artist" => artist,
                "album" => values.album,
                "title" => values
                    .title
                    .filter(|title| !title.trim().is_empty())
                    .or(Some(values.stem)),
                "year" => return values.year.map(|year| year.to_string()).unwrap_or_default(),
                _ => Some(values.format),
            };
            text.unwrap_or_default().to_string()
        };
        let folder_name =
            |folder: &[Segment]| render(folder, value).unwrap_or_else(|| unknown(folder));
        let stem_of = |file: &[Segment]| {
            fill(file, value)
                .or_else(|| Some(clean(values.stem)).filter(|stem| !stem.is_empty()))
                .unwrap_or_else(|| "_".to_string())
        };

        match (orphan_folder, self.artist_folder()) {
            (Some(orphan), Some(at)) => {
                let mut folders: Vec<String> = self.folders[..at]
                    .iter()
                    .map(|folder| folder_name(folder))
                    .collect();
                folders.push(orphan.to_string());
                // Without its artist's folder the name tells the artist.
                let stem = if self.file.iter().any(|segment| segment.is_token("artist")) {
                    stem_of(&self.file)
                } else {
                    let mut named = vec![
                        Segment::Token("artist".to_string()),
                        Segment::Text(" - ".to_string()),
                    ];
                    named.extend(self.file.iter().cloned());
                    stem_of(&named)
                };
                Some(Placement {
                    folders,
                    stem,
                    artist_level: None,
                })
            }
            _ => Some(Placement {
                folders: self
                    .folders
                    .iter()
                    .map(|folder| folder_name(folder))
                    .collect(),
                stem: stem_of(&self.file),
                artist_level: self.artist_folder(),
            }),
        }
    }
}

/// A folder's name: its tokens filled, or its text as written (made safe)
/// when it has none; `None` when that leaves nothing.
fn render(folder: &[Segment], value: impl Fn(&str) -> String) -> Option<String> {
    if folder
        .iter()
        .any(|segment| matches!(segment, Segment::Token(_)))
    {
        return fill(folder, value);
    }
    let text: String = folder
        .iter()
        .map(|segment| match segment {
            Segment::Text(text) | Segment::Token(text) => text.as_str(),
        })
        .collect();
    Some(clean(&text)).filter(|name| !name.is_empty())
}

/// The folder for a value a score lacks: `_Unknown album`, `_Unknown year`.
fn unknown(folder: &[Segment]) -> String {
    let token = folder.iter().find_map(|segment| match segment {
        Segment::Token(token) => Some(token.as_str()),
        Segment::Text(_) => None,
    });
    format!("_Unknown {}", token.unwrap_or("folder"))
}

/// `pattern` trimmed, or why it can't sort files.
pub fn check_layout(pattern: &str) -> Result<String, String> {
    Layout::parse(pattern).map(|_| pattern.trim().to_string())
}

/// `name` trimmed, or why it can't name the orphan folder.
pub fn check_folder_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("the folder name is empty".to_string());
    }
    if name.chars().count() > MAX_FOLDER_NAME_CHARS {
        return Err(format!(
            "the folder name is longer than {MAX_FOLDER_NAME_CHARS} characters"
        ));
    }
    if clean(name) != name {
        return Err(
            "a folder name can't hold / \\ : * ? \" < > |, nor start or end with a dot".to_string(),
        );
    }
    Ok(name.to_string())
}

/// The letter an artist is sorted under: the first letter after a leading
/// article, without accents, upper case; `#` for a digit or a symbol.
pub fn letter(artist: &str) -> String {
    let folded = fold(artist.trim());
    let rest = ARTICLES
        .iter()
        .find_map(|article| {
            folded
                .strip_prefix(article)
                .filter(|rest| rest.chars().any(char::is_alphanumeric))
        })
        .unwrap_or(&folded);
    match rest.trim_start().chars().next() {
        Some(first) if first.is_alphabetic() => first.to_uppercase().collect(),
        _ => "#".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values<'a>(artist: Option<&'a str>, title: Option<&'a str>) -> LayoutValues<'a> {
        LayoutValues {
            artist,
            title,
            format: "gp5",
            stem: "track01",
            ..LayoutValues::default()
        }
    }

    #[test]
    fn layouts_are_checked() {
        assert_eq!(
            check_layout(" {letter} / {artist}/{title} "),
            Ok("{letter} / {artist}/{title}".to_string())
        );
        assert!(Layout::parse("{letter}/{artist}/{title}").is_ok());
        assert!(Layout::parse("Tabs/{year}/{artist} - {title}").is_ok());
        assert!(Layout::parse("{title}").is_ok());
        let refused = [
            "",
            "{artist}",
            "{artist}//{title}",
            "/{title}",
            "{artist}/",
            "{artist}\\{title}",
            "{genre}/{title}",
            "../{title}",
            "{letter}/{letter}/{letter}/{letter}/{letter}/{letter}/{letter}/{title}",
            " . /{title}",
        ];
        for pattern in refused {
            assert!(Layout::parse(pattern).is_err(), "{pattern:?}");
        }
        let error = Layout::parse("{genre}/{title}").err().unwrap_or_default();
        assert!(error.contains("{letter}, {artist}"), "{error}");
    }

    #[test]
    fn a_folder_of_plain_text_is_kept() {
        let layout = Layout::parse("Tabs: rock/{artist}/{title}")
            .unwrap_or_else(|_| Layout::default_layout());
        let placed = layout.place(&values(Some("Mew"), Some("Snow")), None);
        assert_eq!(
            placed.map(|placed| placed.folders),
            Some(vec!["Tabs_ rock".to_string(), "Mew".to_string()])
        );
    }

    #[test]
    fn letters_skip_articles_and_accents() {
        let cases = [
            ("Metallica", "M"),
            ("the Beatles", "B"),
            ("The The", "T"),
            ("Les Négresses Vertes", "N"),
            ("L'Arc~en~Ciel", "A"),
            ("L’Impératrice", "I"),
            ("Die Ärzte", "A"),
            ("Los Lobos", "L"),
            ("El Último Vecino", "U"),
            ("Édith Piaf", "E"),
            ("Lemmy", "L"),
            ("Theatre of Tragedy", "T"),
            ("2Pac", "#"),
            ("!!!", "#"),
            ("Кино", "К"),
        ];
        for (artist, expected) in cases {
            assert_eq!(letter(artist), expected, "{artist}");
        }
    }

    #[test]
    fn a_score_is_placed_by_the_layout() {
        let layout = Layout::default_layout();
        let placed = layout.place(&values(Some("Metallica"), Some("One")), None);
        assert_eq!(
            placed,
            Some(Placement {
                folders: vec!["M".to_string(), "Metallica".to_string()],
                stem: "One".to_string(),
                artist_level: Some(1),
            })
        );
        // Names made safe; no title: the file keeps its name.
        let placed = layout.place(&values(Some("AC/DC"), None), None);
        assert_eq!(
            placed.map(|placed| (placed.folders, placed.stem)),
            Some((
                vec!["A".to_string(), "AC_DC".to_string()],
                "track01".to_string()
            ))
        );
        // No artist: nowhere to go.
        assert_eq!(layout.place(&values(None, Some("One")), None), None);
        assert_eq!(layout.place(&values(Some("  "), Some("One")), None), None);
    }

    #[test]
    fn orphans_go_to_their_letters_orphan_folder() {
        let layout = Layout::default_layout();
        let placed = layout.place(
            &values(Some("Mew"), Some("Comforting Sounds")),
            Some("_Orphans"),
        );
        assert_eq!(
            placed,
            Some(Placement {
                folders: vec!["M".to_string(), "_Orphans".to_string()],
                stem: "Mew - Comforting Sounds".to_string(),
                artist_level: None,
            })
        );
        // The file name already tells the artist: kept as is.
        let named = Layout::parse("{letter}/{artist}/{album}/{title} ({artist})")
            .unwrap_or_else(|_| Layout::default_layout());
        let placed = named.place(&values(Some("Mew"), Some("Snow")), Some("_O"));
        assert_eq!(
            placed.map(|placed| (placed.folders, placed.stem)),
            Some((
                vec!["M".to_string(), "_O".to_string()],
                "Snow (Mew)".to_string()
            ))
        );
        // Without an artist folder there are no orphans.
        let flat = Layout::parse("{letter}/{artist} - {title}")
            .unwrap_or_else(|_| Layout::default_layout());
        assert!(!flat.has_orphans());
        let placed = flat.place(&values(Some("Mew"), Some("Snow")), Some("_O"));
        assert_eq!(
            placed.map(|placed| (placed.folders, placed.stem)),
            Some((vec!["M".to_string()], "Mew - Snow".to_string()))
        );
    }

    #[test]
    fn a_missing_value_gets_an_unknown_folder() {
        let layout = Layout::parse("{artist}/{album}/{year}/{format}/{title}")
            .unwrap_or_else(|_| Layout::default_layout());
        let placed = layout.place(&values(Some("Mew"), Some("Snow")), None);
        assert_eq!(
            placed.map(|placed| placed.folders),
            Some(vec![
                "Mew".to_string(),
                "_Unknown album".to_string(),
                "_Unknown year".to_string(),
                "gp5".to_string(),
            ])
        );
        let with_year = LayoutValues {
            album: Some("Frengers"),
            year: Some(2003),
            ..values(Some("Mew"), Some("Snow"))
        };
        assert_eq!(
            layout.place(&with_year, None).map(|placed| placed.folders),
            Some(vec![
                "Mew".to_string(),
                "Frengers".to_string(),
                "2003".to_string(),
                "gp5".to_string(),
            ])
        );
        // A layout without the artist places a score without one.
        let by_title = Layout::parse("{title}").unwrap_or_else(|_| Layout::default_layout());
        assert!(!by_title.needs_artist());
        assert!(by_title.place(&values(None, Some("Snow")), None).is_some());
    }

    #[test]
    fn orphan_folder_names_are_checked() {
        assert_eq!(check_folder_name(" _Orphans "), Ok("_Orphans".to_string()));
        for refused in [
            "",
            "  ",
            "a/b",
            "a:b",
            ".hidden",
            "trailing.",
            &"x".repeat(101),
        ] {
            assert!(check_folder_name(refused).is_err(), "{refused:?}");
        }
    }
}
