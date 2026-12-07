//! A file name from the score's metadata: a pattern such as
//! `{artist} - {title}`, made safe on every system, and a free name in the
//! folder (` (2)`, ` (3)`… when it's taken).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The pattern used until the user sets one.
pub const DEFAULT_PATTERN: &str = "{artist} - {title}";
/// The tokens a pattern may use.
pub const TOKENS: [&str; 3] = ["artist", "title", "album"];
const MAX_PATTERN_CHARS: usize = 200;
/// Room for ` (99)` and an extension within the usual 255-byte limit.
const MAX_STEM_BYTES: usize = 200;
/// Characters no file name may hold on one system or another.
const FORBIDDEN: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
const RESERVED_ON_WINDOWS: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Segment<'a> {
    Text(&'a str),
    Token(&'a str),
}

fn segments(pattern: &str) -> Result<Vec<Segment<'_>>, String> {
    let mut found = Vec::new();
    let mut rest = pattern;
    while !rest.is_empty() {
        let open = rest.find('{');
        if let Some(close) = rest.find('}')
            && open.is_none_or(|open| close < open)
        {
            return Err("a } without its {".to_string());
        }
        let Some(open) = open else {
            found.push(Segment::Text(rest));
            break;
        };
        if open > 0 {
            found.push(Segment::Text(&rest[..open]));
        }
        let after = &rest[open + 1..];
        let end = after
            .find('}')
            .ok_or_else(|| "a { without its }".to_string())?;
        let name = &after[..end];
        if !TOKENS.contains(&name) {
            return Err(format!(
                "unknown {{{name}}}: use {{artist}}, {{title}} or {{album}}"
            ));
        }
        found.push(Segment::Token(name));
        rest = &after[end + 1..];
    }
    Ok(found)
}

/// `pattern` trimmed, or why it can't name files.
pub fn check_pattern(pattern: &str) -> Result<String, String> {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return Err("the pattern is empty".to_string());
    }
    if pattern.chars().count() > MAX_PATTERN_CHARS {
        return Err(format!(
            "the pattern is longer than {MAX_PATTERN_CHARS} characters"
        ));
    }
    if pattern.contains(['/', '\\']) {
        return Err("the pattern can't name folders (no / or \\)".to_string());
    }
    let found = segments(pattern)?;
    if !found
        .iter()
        .any(|segment| matches!(segment, Segment::Token(_)))
    {
        return Err("the pattern needs {artist}, {title} or {album}".to_string());
    }
    Ok(pattern.to_string())
}

/// What the tokens stand for.
#[derive(Debug, Clone, Copy, Default)]
pub struct NameValues<'a> {
    pub artist: &'a str,
    pub title: &'a str,
    pub album: &'a str,
}

impl NameValues<'_> {
    fn get(&self, token: &str) -> &str {
        match token {
            "artist" => self.artist,
            "title" => self.title,
            _ => self.album,
        }
    }
}

/// The file name (without extension) `pattern` gives for `values`. An empty
/// value leaves no stray separator (`{artist} - {title}` without an artist
/// is just the title); `None` when every value is empty. An invalid pattern
/// falls back to [`DEFAULT_PATTERN`].
pub fn file_stem(pattern: &str, values: &NameValues<'_>) -> Option<String> {
    let found = segments(pattern)
        .or_else(|_| segments(DEFAULT_PATTERN))
        .ok()?;
    // (is a value, text), in order.
    let mut parts: Vec<(bool, String)> = found
        .into_iter()
        .map(|segment| match segment {
            Segment::Text(text) => (false, text.to_string()),
            Segment::Token(token) => (true, clean(values.get(token))),
        })
        .collect();
    if !parts
        .iter()
        .any(|(is_value, text)| *is_value && !text.is_empty())
    {
        return None;
    }
    // An empty value goes with the separators (texts without letters or
    // digits) beside it; between two values one of them stays.
    let is_separator =
        |part: &(bool, String)| !part.0 && !part.1.chars().any(char::is_alphanumeric);
    let is_value = |part: Option<&(bool, String)>| part.is_some_and(|part| part.0);
    while let Some(at) = parts
        .iter()
        .position(|(is_value, text)| *is_value && text.is_empty())
    {
        let left = at.checked_sub(1).filter(|&left| is_separator(&parts[left]));
        let right = Some(at + 1).filter(|&right| parts.get(right).is_some_and(is_separator));
        let value_before = left
            .and_then(|left| left.checked_sub(1))
            .map(|index| &parts[index]);
        let value_after = right.and_then(|right| parts.get(right + 1));
        let keep_one = is_value(value_before) && is_value(value_after);
        // Highest index first: the others stay where they are.
        if let Some(right) = right {
            parts.remove(right);
        }
        parts.remove(at);
        if let Some(left) = left
            && !keep_one
        {
            parts.remove(left);
        }
    }
    let joined: String = parts.into_iter().map(|(_, text)| text).collect();
    let stem = clean(&joined);
    (!stem.is_empty()).then_some(stem)
}

/// `text` safe as (part of) a file name: forbidden characters become `_`,
/// control characters and runs of spaces one space, no leading dot (a
/// hidden file), no trailing dot or space (refused by Windows), at most
/// [`MAX_STEM_BYTES`], and a name Windows reserves gets a `_`.
fn clean(text: &str) -> String {
    let replaced: String = text
        .chars()
        .map(|character| {
            if FORBIDDEN.contains(&character) {
                '_'
            } else if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    let mut cleaned = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.len() > MAX_STEM_BYTES {
        let mut end = MAX_STEM_BYTES;
        while !cleaned.is_char_boundary(end) {
            end -= 1;
        }
        cleaned.truncate(end);
    }
    let trimmed = cleaned
        .trim_start_matches(['.', ' '])
        .trim_end_matches(['.', ' '])
        .to_string();
    if RESERVED_ON_WINDOWS
        .iter()
        .any(|reserved| trimmed.eq_ignore_ascii_case(reserved))
    {
        format!("{trimmed}_")
    } else {
        trimmed
    }
}

/// Whether `left` and `right` are the same file (a case-only rename on a
/// case-insensitive disk). Where that can't be told, they're different.
pub(super) fn same_file(left: &Path, right: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::metadata(left), std::fs::metadata(right)) {
            (Ok(left), Ok(right)) => left.dev() == right.dev() && left.ino() == right.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (left, right);
        false
    }
}

/// The path the file `current` should get for `stem`, in its folder and
/// with its extension: `stem.ext`, else `stem (2).ext`, `stem (3).ext`… —
/// `current` itself when it already has one of those names. A name in
/// `taken` (given to another file of a dry run) counts as taken.
pub fn free_path(current: &Path, stem: &str, taken: &HashSet<PathBuf>) -> PathBuf {
    let folder = current.parent().unwrap_or_else(|| Path::new(""));
    let extension = current
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| format!(".{extension}"))
        .unwrap_or_default();
    let mut number = 1u32;
    loop {
        let name = if number == 1 {
            format!("{stem}{extension}")
        } else {
            format!("{stem} ({number}){extension}")
        };
        let candidate = folder.join(name);
        if candidate == current {
            return candidate;
        }
        if taken.contains(&candidate) {
            number += 1;
            continue;
        }
        if !candidate.exists() || same_file(&candidate, current) {
            return candidate;
        }
        number += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values<'a>(artist: &'a str, title: &'a str, album: &'a str) -> NameValues<'a> {
        NameValues {
            artist,
            title,
            album,
        }
    }

    #[test]
    fn patterns_are_checked() {
        assert_eq!(
            check_pattern("  {artist} - {title} "),
            Ok(DEFAULT_PATTERN.to_string())
        );
        assert!(check_pattern("{album}/{title}").is_err());
        assert!(check_pattern("{year} - {title}").is_err());
        assert!(check_pattern("{artist - {title}").is_err());
        assert!(check_pattern("artist} - {title}").is_err());
        assert!(check_pattern("no tokens").is_err());
        assert!(check_pattern("   ").is_err());
        assert!(check_pattern(&"{title}".repeat(40)).is_err());
    }

    #[test]
    fn stems_fill_the_tokens() {
        let full = values("Metallica", "One", "...And Justice for All");
        assert_eq!(
            file_stem(DEFAULT_PATTERN, &full).as_deref(),
            Some("Metallica - One")
        );
        assert_eq!(
            file_stem("{album} - {title} [{artist}]", &full).as_deref(),
            Some("And Justice for All - One [Metallica]"),
            "no leading dots: the file would be hidden"
        );
    }

    #[test]
    fn empty_values_leave_no_stray_separator() {
        let no_artist = values("", "One", "");
        assert_eq!(
            file_stem(DEFAULT_PATTERN, &no_artist).as_deref(),
            Some("One")
        );
        let no_album = values("Metallica", "One", "  ");
        assert_eq!(
            file_stem("{artist} - {album} - {title}", &no_album).as_deref(),
            Some("Metallica - One")
        );
        assert_eq!(
            file_stem("{title} ({album})", &no_album).as_deref(),
            Some("One"),
            "the brackets of an empty value go"
        );
        assert_eq!(
            file_stem("{artist} - {album} - {title}", &values("", "One", "")).as_deref(),
            Some("One")
        );
        assert_eq!(
            file_stem("{artist} - {album} - {title}", &values("Metallica", "", "")).as_deref(),
            Some("Metallica")
        );
        assert_eq!(
            file_stem("[{artist}] {title}", &values("Metallica", "One", "")).as_deref(),
            Some("[Metallica] One"),
            "the pattern's own brackets stay"
        );
        assert_eq!(file_stem(DEFAULT_PATTERN, &values("", " ", "")), None);
    }

    #[test]
    fn names_are_made_safe() {
        assert_eq!(
            file_stem(DEFAULT_PATTERN, &values("AC/DC", "What? \"Now\"", "")).as_deref(),
            Some("AC_DC - What_ _Now_")
        );
        assert_eq!(
            file_stem("{title}", &values("", "Line\none.  ", "")).as_deref(),
            Some("Line one")
        );
        assert_eq!(
            file_stem("{title}", &values("", "con", "")).as_deref(),
            Some("con_")
        );
        let long = "é".repeat(150);
        let stem = file_stem("{title}", &values("", &long, "")).unwrap_or_default();
        assert!(stem.len() <= MAX_STEM_BYTES && stem.chars().all(|character| character == 'é'));
        // An invalid stored pattern falls back to the default.
        assert_eq!(
            file_stem("{oops}", &values("A", "B", "")).as_deref(),
            Some("A - B")
        );
    }

    #[test]
    fn a_taken_name_gets_a_number() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let current = dir.path().join("track01.gp5");
        std::fs::write(&current, b"x")?;
        let none = HashSet::new();
        assert_eq!(
            free_path(&current, "A - B", &none),
            dir.path().join("A - B.gp5")
        );
        // A name another file of a dry run took.
        let taken = HashSet::from([dir.path().join("A - B.gp5")]);
        assert_eq!(
            free_path(&current, "A - B", &taken),
            dir.path().join("A - B (2).gp5")
        );
        std::fs::write(dir.path().join("A - B.gp5"), b"y")?;
        std::fs::write(dir.path().join("A - B (2).gp5"), b"z")?;
        assert_eq!(
            free_path(&current, "A - B", &none),
            dir.path().join("A - B (3).gp5")
        );
        // A file that already has one of the names keeps it.
        let numbered = dir.path().join("A - B (2).gp5");
        assert_eq!(free_path(&numbered, "A - B", &none), numbered);
        assert_eq!(free_path(&current, "track01", &none), current);
        Ok(())
    }
}
