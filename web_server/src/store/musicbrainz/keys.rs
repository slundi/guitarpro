//! Matching keys: an artist name, an album or a song title reduced to what
//! identifies it, so a score's metadata and MusicBrainz's spelling meet —
//! "Guns N' Roses" and "Guns N Roses", "Hey Jude (Remastered 2015)" and
//! "Hey Jude", "01 - Enter Sandman" and "Enter Sandman".
//!
//! A key is folded (lower case, no accents, see [`fold`]), stripped of tab
//! decorations, "&" read as "and", then letters and digits only (any
//! script). Pure functions, so the rules are unit tested on real titles.

use crate::store::index::search::fold;

/// Words that make a trailing "(…)", "[…]" or " - …" a decoration of the
/// title rather than part of it: versions, sources, instruments of a tab.
/// Not "part" ("Another Brick in the Wall (Part 2)" is the title).
const DECORATIONS: &[&str] = &[
    "acoustic",
    "album",
    "backing",
    "bass",
    "bonus",
    "cover",
    "deluxe",
    "demo",
    "drums",
    "edit",
    "edition",
    "explicit",
    "feat",
    "featuring",
    "ft",
    "gp",
    "gp3",
    "gp4",
    "gp5",
    "gpx",
    "guitar",
    "instrumental",
    "intro",
    "lead",
    "live",
    "mix",
    "mono",
    "official",
    "outro",
    "pro",
    "radio",
    "remaster",
    "remastered",
    "remix",
    "rhythm",
    "session",
    "single",
    "solo",
    "stereo",
    "tab",
    "tabs",
    "take",
    "track",
    "transcribed",
    "transcription",
    "unplugged",
    "ver",
    "version",
];

/// An artist's key: also without a leading "the " or a trailing ", the"
/// ("The Beatles", "Beatles, The" and "Beatles" meet).
pub fn artist_key(name: &str) -> String {
    let folded = fold(name);
    let trimmed = folded.trim();
    let without_article = trimmed
        .strip_prefix("the ")
        .or_else(|| trimmed.strip_suffix(", the"))
        .unwrap_or(trimmed);
    non_empty_or(compact(without_article), trimmed)
}

/// An album's or a song's key: also without a leading track number
/// ("01 - ") or trailing decorations ("(Live)", "- Remastered 2011",
/// "[Guitar Pro]", "(2)").
pub fn title_key(title: &str) -> String {
    let folded = fold(title);
    non_empty_or(compact(&fold(&search_title(title))), folded.trim())
}

/// The title to search MusicBrainz for: without a track number nor
/// trailing decorations (a search for the phrase "Hey Jude (Remastered
/// 2015)" misses "Hey Jude"), characters used as apostrophes (´ ’ `) as "'";
/// otherwise as written (MusicBrainz ignores case and accents itself).
/// The whole title when the rules would leave nothing.
pub fn search_title(title: &str) -> String {
    let normalized: String = title
        .trim()
        .chars()
        .map(|character| match character {
            '\u{b4}' | '\u{2019}' | '\u{2018}' | '`' | '\u{2bc}' => '\'',
            other => other,
        })
        .collect();
    let stripped = strip_decorations(&normalized);
    if stripped.is_empty() {
        normalized
    } else {
        stripped
    }
}

/// The key of an album or a song by an artist: the two keys, U+001F
/// between (as the `lookup` table keys them).
pub fn pair_key(artist_key: &str, title_key: &str) -> String {
    format!("{artist_key}\u{1f}{title_key}")
}

/// `key`, or the compact form of `fallback` when the rules left nothing
/// ("(Live)" alone is still a title).
fn non_empty_or(key: String, fallback: &str) -> String {
    if key.is_empty() {
        compact(fallback)
    } else {
        key
    }
}

/// "&" read as "and", then letters and digits only.
fn compact(text: &str) -> String {
    text.replace('&', " and ")
        .chars()
        .filter(|character| character.is_alphanumeric())
        .collect()
}

/// The title without a leading track number nor trailing decorations,
/// removed one at a time from the end.
fn strip_decorations(title: &str) -> String {
    let mut text = strip_track_number(title).trim().to_owned();
    while let Some(shorter) = strip_trailing_group(&text).or_else(|| strip_trailing_dash(&text)) {
        text = shorter;
    }
    text
}

/// "01 - Title", "1. Title", "07) Title" → "Title"; "1979" and
/// "99 Problems" stay as they are (no separator after the number).
pub fn strip_track_number(text: &str) -> &str {
    let digits = text
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if digits == 0 || digits > 3 {
        return text;
    }
    let rest = &text[digits..];
    [" - ", "- ", ". ", ") "]
        .iter()
        .filter_map(|separator| rest.strip_prefix(separator))
        .find(|title| !title.trim().is_empty())
        .unwrap_or(text)
}

/// The text without its last "(…)", "[…]" or "{…}" when that group is a
/// decoration; `None` otherwise.
fn strip_trailing_group(text: &str) -> Option<String> {
    let close = text.as_bytes().last().copied()?;
    let open = match close {
        b')' => b'(',
        b']' => b'[',
        b'}' => b'{',
        _ => return None,
    };
    // Brackets are ASCII: their bytes never occur inside a multi-byte
    // character, so a byte scan is safe.
    let mut depth = 0usize;
    for (position, byte) in text.bytes().enumerate().rev() {
        if byte == close {
            depth += 1;
        } else if byte == open {
            depth -= 1;
            if depth == 0 {
                let inside = &text[position + 1..text.len() - 1];
                return is_decoration(inside).then(|| text[..position].trim_end().to_owned());
            }
        }
    }
    None
}

/// The text without its last " - …" when that part is a decoration.
fn strip_trailing_dash(text: &str) -> Option<String> {
    let (head, tail) = [" - ", " – ", " — "]
        .iter()
        .filter_map(|dash| {
            text.rfind(dash)
                .map(|at| (&text[..at], &text[at + dash.len()..]))
        })
        .max_by_key(|(head, _)| head.len())?;
    (!head.trim().is_empty() && is_decoration(tail)).then(|| head.trim_end().to_owned())
}

/// Empty, only numbers ("2", "2011"), or with a decoration word (in any
/// case or accents).
fn is_decoration(text: &str) -> bool {
    let folded = fold(text);
    let mut words = folded
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .peekable();
    if words.peek().is_none() {
        return true;
    }
    let mut numbers_only = true;
    for word in words {
        if DECORATIONS.contains(&word) {
            return true;
        }
        numbers_only &= word.chars().all(|character| character.is_ascii_digit());
    }
    numbers_only
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn same_artist(names: &[&str], key: &str) {
        for name in names {
            assert_eq!(artist_key(name), key, "{name}");
        }
    }

    #[track_caller]
    fn same_title(titles: &[&str], key: &str) {
        for title in titles {
            assert_eq!(title_key(title), key, "{title}");
        }
    }

    #[test]
    fn artist_spellings_meet() {
        same_artist(
            &["The Beatles", "Beatles", "Beatles, The", "THE BEATLES"],
            "beatles",
        );
        same_artist(
            &["Guns N' Roses", "Guns N Roses", "Guns n’ Roses"],
            "gunsnroses",
        );
        same_artist(&["AC/DC", "ACDC", "AC-DC", "Ac Dc"], "acdc");
        same_artist(
            &["Simon & Garfunkel", "Simon and Garfunkel"],
            "simonandgarfunkel",
        );
        same_artist(&["Mötley Crüe", "Motley Crue"], "motleycrue");
        same_artist(&["Beyoncé", "Beyonce"], "beyonce");
    }

    #[test]
    fn an_artist_called_only_the_article_keeps_it() {
        same_artist(&["The The"], "the");
        same_artist(&["  "], "");
    }

    #[test]
    fn other_scripts_are_kept() {
        same_artist(&["Кино"], "кино");
        same_title(&["Группа крови"], "группакрови");
        same_title(&["東京"], "東京");
    }

    #[test]
    fn version_and_source_decorations_go() {
        same_title(
            &[
                "Hey Jude",
                "Hey Jude (Remastered 2015)",
                "Hey Jude - Remastered 2015",
                "Hey Jude [Live]",
                "Hey Jude (Live at Wembley 1986) [Guitar Pro]",
                "Hey Jude (2)",
                "Hey Jude (Acoustic Version)",
                "Hey Jude (feat. Someone)",
                "Hey Jude – Single Edit",
                "hey jude {tab}",
            ],
            "heyjude",
        );
        same_title(
            &[
                "Smells Like Teen Spirit (Bass)",
                "Smells Like Teen Spirit (Solo)",
            ],
            "smellsliketeenspirit",
        );
        same_title(
            &["Master of Puppets (Remastered Deluxe Box Set)"],
            "masterofpuppets",
        );
    }

    #[test]
    fn track_numbers_go_but_numeric_titles_stay() {
        same_title(
            &[
                "01 - Enter Sandman",
                "1. Enter Sandman",
                "07) Enter Sandman",
                "1- Enter Sandman",
            ],
            "entersandman",
        );
        same_title(&["1979"], "1979");
        same_title(&["99 Problems"], "99problems");
        same_title(&["5150"], "5150");
        same_title(&["01 - "], "01");
    }

    #[test]
    fn meaningful_brackets_and_dashes_stay() {
        same_title(&["(I Can't Get No) Satisfaction"], "icantgetnosatisfaction");
        same_title(
            &["Another Brick in the Wall (Part 2)"],
            "anotherbrickinthewallpart2",
        );
        same_title(&["Wind of Change - Scorpions"], "windofchangescorpions");
        same_title(&["Live Forever"], "liveforever");
        same_title(&["Hello (Goodbye)"], "hellogoodbye");
    }

    #[test]
    fn a_title_made_only_of_a_decoration_is_kept() {
        same_title(&["(Live)"], "live");
        same_title(&["Intro"], "intro");
    }

    #[test]
    fn punctuation_and_accents_dont_count() {
        // The acute accent (U+00B4) some tabs use as an apostrophe.
        same_title(
            &["All God´s People", "All God's People", "ALL GODS PEOPLE"],
            "allgodspeople",
        );
        same_title(&["Déjà Vu", "Deja-Vu"], "dejavu");
        same_title(&["Rock & Roll", "Rock and Roll"], "rockandroll");
        same_title(
            &["Sgt. Pepper's Lonely Hearts Club Band"],
            "sgtpepperslonelyheartsclubband",
        );
    }

    #[test]
    fn unbalanced_brackets_are_left_alone() {
        same_title(&["Song (Live"], "songlive");
        same_title(&["Song Live)"], "songlive");
    }

    #[test]
    fn search_titles_drop_decorations_but_keep_the_spelling() {
        assert_eq!(search_title("All God´s People"), "All God's People");
        assert_eq!(
            search_title("Hey Jude (Remastered 2015) [Guitar Pro]"),
            "Hey Jude"
        );
        assert_eq!(search_title("01 - Enter Sandman"), "Enter Sandman");
        assert_eq!(search_title("Déjà Vu - LIVE"), "Déjà Vu");
        assert_eq!(
            search_title("  Another Brick in the Wall (Part 2) "),
            "Another Brick in the Wall (Part 2)"
        );
        assert_eq!(search_title("(Live)"), "(Live)");
        assert_eq!(search_title("Rock’n’Roll"), "Rock'n'Roll");
    }

    #[test]
    fn pair_keys_join_with_the_unit_separator() {
        assert_eq!(pair_key("queen", "innuendo"), "queen\u{1f}innuendo");
    }
}
