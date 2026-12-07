//! Text helpers shared by the XML patchers.

use quick_xml::escape::{escape, unescape};

const CDATA_OPEN: &str = "<![CDATA[";
const CDATA_CLOSE: &str = "]]>";

/// The text of an element's raw content: CDATA sections taken as they are,
/// entities resolved elsewhere. Markup inside (`<b>`) is kept as written,
/// so formatted text never equals a plain value.
pub(super) fn decode_content(raw: &str) -> Result<String, String> {
    let mut output = String::with_capacity(raw.len());
    let mut rest = raw;
    while !rest.is_empty() {
        match rest.find(CDATA_OPEN) {
            Some(0) => {
                let body = &rest[CDATA_OPEN.len()..];
                let end = body
                    .find(CDATA_CLOSE)
                    .ok_or_else(|| "unterminated CDATA section".to_string())?;
                output.push_str(&body[..end]);
                rest = &body[end + CDATA_CLOSE.len()..];
            }
            Some(start) => {
                output.push_str(&unescape_text(&rest[..start])?);
                rest = &rest[start..];
            }
            None => {
                output.push_str(&unescape_text(rest)?);
                rest = "";
            }
        }
    }
    Ok(output)
}

fn unescape_text(raw: &str) -> Result<String, String> {
    unescape(raw)
        .map(|text| text.into_owned())
        .map_err(|error| format!("bad entity in {raw:?}: {error}"))
}

/// `<tag><![CDATA[value]]></tag>`; a `]]>` in `value` is split across two
/// sections.
pub(super) fn cdata_element(tag: &str, value: &str) -> String {
    let body = value.replace(CDATA_CLOSE, "]]]]><![CDATA[>");
    format!("<{tag}>{CDATA_OPEN}{body}{CDATA_CLOSE}</{tag}>")
}

/// `value` escaped for element content.
pub(super) fn escape_text(value: &str) -> String {
    escape(value).into_owned()
}

/// Apply `(start, end, replacement)` edits to `source`. Edits must not
/// overlap; an insertion has `start == end`.
pub(super) fn apply_edits(source: &str, mut edits: Vec<(usize, usize, String)>) -> String {
    edits.sort_by(|left, right| right.0.cmp(&left.0).then(right.1.cmp(&left.1)));
    let mut output = source.to_string();
    for (start, end, replacement) in edits {
        output.replace_range(start..end, &replacement);
    }
    output
}

/// The whitespace that starts the line `position` is on.
pub(super) fn line_indent(source: &str, position: usize) -> &str {
    let line_start = source[..position].rfind('\n').map_or(0, |index| index + 1);
    let line = &source[line_start..position];
    let indent_length = line.len() - line.trim_start_matches([' ', '\t']).len();
    &line[..indent_length]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_mixes_cdata_and_entities() -> Result<(), String> {
        assert_eq!(decode_content("<![CDATA[a&b]]>")?, "a&b");
        assert_eq!(decode_content("Tom &amp; Jerry")?, "Tom & Jerry");
        assert_eq!(decode_content("x<![CDATA[<y>]]>&#233;")?, "x<y>é");
        assert_eq!(decode_content("")?, "");
        assert!(decode_content("<![CDATA[open").is_err());
        Ok(())
    }

    #[test]
    fn cdata_splits_its_terminator() -> Result<(), String> {
        let element = cdata_element("Title", "a]]>b");
        assert_eq!(element, "<Title><![CDATA[a]]]]><![CDATA[>b]]></Title>");
        let inner = &element["<Title>".len()..element.len() - "</Title>".len()];
        assert_eq!(decode_content(inner)?, "a]]>b");
        Ok(())
    }

    #[test]
    fn edits_apply_from_the_end() {
        let edited = apply_edits(
            "0123456789",
            vec![
                (1, 3, "ab".into()),
                (5, 5, "+".into()),
                (8, 10, String::new()),
            ],
        );
        assert_eq!(edited, "0ab34+567");
    }

    #[test]
    fn indent_of_a_line() {
        let source = "<a>\n    <b/>\n";
        assert_eq!(line_indent(source, 8), "    ");
        assert_eq!(line_indent(source, 0), "");
    }
}
