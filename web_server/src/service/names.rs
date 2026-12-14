//! The names the user types for tags, people and bands.

use crate::store::index::search::fold;

/// Such a name holds at most this many characters.
pub const MAX_NAME_CHARS: usize = 60;

/// `text` with its spaces collapsed; what's wrong with it when it can't be
/// a name (`what`: "A tag", "A band"). No quotes: the search boxes write
/// names of several words between them.
pub fn clean_name(text: &str, what: &str) -> Result<String, String> {
    let name = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || fold(&name).trim().is_empty() {
        return Err(format!("{what} needs a name"));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!(
            "{what}'s name holds at most {MAX_NAME_CHARS} characters"
        ));
    }
    if name
        .chars()
        .any(|character| character.is_control() || character == '"')
    {
        return Err(format!(
            "{what}'s name can't have quotes or control characters"
        ));
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned_and_checked() {
        assert_eq!(
            clean_name("  Mad   Max ", "A person"),
            Ok("Mad Max".to_owned())
        );
        for refused in ["", "  ", "\u{301}", "the \"one\"", "a\u{7}"] {
            assert!(clean_name(refused, "A person").is_err(), "{refused:?}");
        }
        assert!(clean_name(&"x".repeat(MAX_NAME_CHARS + 1), "A band").is_err());
    }
}
