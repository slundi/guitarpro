//! MuseScore (.mscz): `<metaTag>`s and first-page texts of the `.mscx`
//! files.
//!
//! The main score (the manifest's rootfile) gets a missing tag added; a
//! part (MuseScore 4 keeps each in its own `.mscx`) only has the tags it
//! already holds changed. A page text styled title, subtitle, composer or
//! lyricist is changed when it reads exactly the old value — formatted or
//! reworded texts are left alone.

use quick_xml::Reader;
use quick_xml::escape::unescape;
use quick_xml::events::{BytesStart, Event};

use super::text::{apply_edits, decode_content, escape_text, line_indent};
use super::{MetadataError, MetadataField, MetadataValues, PatchFormat, archive};
use crate::io::mscz::container::parse_container_manifest;

const FORMAT: PatchFormat = PatchFormat::Mscz;
const MANIFEST: &str = "META-INF/container.xml";
/// Shown as the title when `workTitle` is empty (see `to_optimized`).
const MOVEMENT_TITLE: &str = "movementTitle";

fn meta_name(field: MetadataField) -> Option<&'static str> {
    match field {
        MetadataField::Title => Some("workTitle"),
        MetadataField::Subtitle => Some("subtitle"),
        MetadataField::Artist => Some("artist"),
        MetadataField::Album => Some("album"),
        MetadataField::Music => Some("composer"),
        MetadataField::Words => Some("lyricist"),
        MetadataField::Copyright => Some("copyright"),
        MetadataField::Tabber | MetadataField::Instructions | MetadataField::Notice => None,
    }
}

fn page_style(field: MetadataField) -> Option<&'static str> {
    match field {
        MetadataField::Title => Some("title"),
        MetadataField::Subtitle => Some("subtitle"),
        MetadataField::Music => Some("composer"),
        MetadataField::Words => Some("lyricist"),
        _ => None,
    }
}

struct MetaTag {
    name: String,
    start: usize,
    end: usize,
    value: String,
}

/// A `<Text>` with a `<style>`: where its `<text>` content is.
struct PageText {
    style: String,
    content_start: usize,
    content_end: usize,
    value: String,
}

#[derive(Default)]
struct Scan {
    tags: Vec<MetaTag>,
    texts: Vec<PageText>,
    /// After the last `<metaTag>` of the first `<Score>`, else after its
    /// start tag: where a missing tag goes.
    insert_at: Option<usize>,
    /// Indentation of that score's tags.
    indent: String,
}

impl Scan {
    fn value(&self, name: &str) -> &str {
        self.tags
            .iter()
            .find(|tag| tag.name == name)
            .map_or("", |tag| tag.value.as_str())
    }

    /// The value the app shows for `field` before the change.
    fn shown(&self, field: MetadataField, name: &str) -> &str {
        let value = self.value(name);
        if field == MetadataField::Title && value.is_empty() {
            self.value(MOVEMENT_TITLE)
        } else {
            value
        }
    }
}

fn name_attribute(element: &BytesStart<'_>) -> Result<String, String> {
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|error| format!("attribute: {error}"))?;
        if attribute.key.as_ref() == "name" {
            let value = unescape(attribute.value.as_ref())
                .map_err(|error| format!("attribute value: {error}"))?;
            return Ok(value.into_owned());
        }
    }
    Ok(String::new())
}

fn position(reader: &Reader<&[u8]>) -> usize {
    reader.buffer_position() as usize
}

/// An open element being followed by [`scan`].
enum Open {
    Other,
    Score,
    MetaTag {
        name: String,
        start: usize,
        content: usize,
    },
    Text {
        style: Option<String>,
        text: Option<(usize, usize)>,
    },
    Style {
        content: usize,
    },
    TextContent {
        content: usize,
    },
}

fn scan(xml: &str) -> Result<Scan, String> {
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<Open> = Vec::new();
    let mut result = Scan::default();
    let mut scores_seen = 0usize;
    loop {
        let before = position(&reader);
        let event = reader
            .read_event()
            .map_err(|error| format!("XML error at byte {before}: {error}"))?;
        let after = position(&reader);
        let in_score = stack.iter().any(|open| matches!(open, Open::Score));
        match event {
            Event::Start(element) => {
                let open = match element.name().as_ref() {
                    "Score" => {
                        scores_seen += 1;
                        if scores_seen == 1 {
                            result.insert_at = Some(after);
                        }
                        Open::Score
                    }
                    "metaTag" if in_score => Open::MetaTag {
                        name: name_attribute(&element)?,
                        start: before,
                        content: after,
                    },
                    "Text" => Open::Text {
                        style: None,
                        text: None,
                    },
                    "style" if matches!(stack.last(), Some(Open::Text { .. })) => {
                        Open::Style { content: after }
                    }
                    "text" if matches!(stack.last(), Some(Open::Text { .. })) => {
                        Open::TextContent { content: after }
                    }
                    _ => Open::Other,
                };
                stack.push(open);
            }
            Event::Empty(element) if in_score && element.name().as_ref() == "metaTag" => {
                let name = name_attribute(&element)?;
                note_tag(
                    &mut result,
                    xml,
                    &stack,
                    scores_seen,
                    name,
                    before,
                    after,
                    "",
                );
            }
            Event::End(_) => match stack.pop() {
                Some(Open::MetaTag {
                    name,
                    start,
                    content,
                }) => {
                    let value = decode_content(&xml[content..before])?;
                    note_tag(
                        &mut result,
                        xml,
                        &stack,
                        scores_seen,
                        name,
                        start,
                        after,
                        &value,
                    );
                }
                Some(Open::Style { content }) => {
                    let style = decode_content(&xml[content..before])?;
                    if let Some(Open::Text { style: slot, .. }) = stack.last_mut() {
                        *slot = Some(style.trim().to_string());
                    }
                }
                Some(Open::TextContent { content }) => {
                    if let Some(Open::Text { text: slot, .. }) = stack.last_mut() {
                        *slot = Some((content, before));
                    }
                }
                Some(Open::Text {
                    style: Some(style),
                    text: Some((content_start, content_end)),
                }) => {
                    let value = decode_content(&xml[content_start..content_end])?;
                    result.texts.push(PageText {
                        style,
                        content_start,
                        content_end,
                        value,
                    });
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    if scores_seen == 0 {
        return Err("no <Score> element".to_string());
    }
    Ok(result)
}

/// Record a tag; one directly in the first `<Score>` moves the insertion
/// point after it.
#[allow(clippy::too_many_arguments)]
fn note_tag(
    result: &mut Scan,
    xml: &str,
    stack: &[Open],
    scores_seen: usize,
    name: String,
    start: usize,
    end: usize,
    value: &str,
) {
    let score_depth = stack
        .iter()
        .filter(|open| matches!(open, Open::Score))
        .count();
    if scores_seen == 1 && score_depth == 1 && matches!(stack.last(), Some(Open::Score)) {
        result.insert_at = Some(end);
        result.indent = line_indent(xml, start).to_string();
    }
    result.tags.push(MetaTag {
        name,
        start,
        end,
        value: value.to_string(),
    });
}

fn meta_element(name: &str, value: &str) -> String {
    format!(
        "<metaTag name=\"{}\">{}</metaTag>",
        escape_text(name),
        escape_text(value)
    )
}

/// `xml` with the changes made, or `None` if nothing changed. `main`: the
/// score itself, where a missing tag is added.
fn patch_xml(xml: &str, changes: &MetadataValues, main: bool) -> Result<Option<String>, String> {
    let scan = scan(xml)?;
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut missing: Vec<String> = Vec::new();

    for (field, value) in changes {
        let Some(name) = meta_name(*field) else {
            continue;
        };
        let shown = scan.shown(*field, name).to_string();
        let mut found = false;
        for tag in scan.tags.iter().filter(|tag| tag.name == name) {
            found = true;
            if tag.value != *value {
                edits.push((tag.start, tag.end, meta_element(name, value)));
            }
        }
        if !found && main && !value.is_empty() {
            missing.push(meta_element(name, value));
        }
        if let Some(style) = page_style(*field)
            && !shown.is_empty()
            && shown != *value
        {
            for text in &scan.texts {
                if text.style.eq_ignore_ascii_case(style) && text.value == shown {
                    edits.push((text.content_start, text.content_end, escape_text(value)));
                }
            }
        }
    }

    if !missing.is_empty()
        && let Some(anchor) = scan.insert_at
    {
        let indent = if scan.indent.is_empty() {
            "    "
        } else {
            scan.indent.as_str()
        };
        let inserted: String = missing
            .iter()
            .map(|element| format!("\n{indent}{element}"))
            .collect();
        edits.push((anchor, anchor, inserted));
    }

    if edits.is_empty() {
        return Ok(None);
    }
    Ok(Some(apply_edits(xml, edits)))
}

/// The `.mscx` entries; the main score first.
fn score_entries(data: &[u8]) -> Result<(String, Vec<String>), String> {
    let names = archive::entry_names(data)?;
    let rootfiles = match archive::read_entry(data, MANIFEST)? {
        Some(manifest) => parse_container_manifest(&manifest).map_err(|error| error.to_string())?,
        None => Vec::new(),
    };
    let scores: Vec<String> = names
        .into_iter()
        .filter(|name| name.to_ascii_lowercase().ends_with(".mscx"))
        .collect();
    let main = rootfiles
        .iter()
        .find(|path| scores.contains(path))
        .or_else(|| scores.iter().find(|name| !name.contains('/')))
        .or_else(|| scores.first())
        .cloned()
        .ok_or_else(|| "no .mscx score in the archive".to_string())?;
    Ok((main, scores))
}

fn utf8(content: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(content).map_err(|error| format!("score isn't UTF-8: {error}"))
}

pub(super) fn read_mscz(data: &[u8]) -> Result<MetadataValues, MetadataError> {
    let malformed = |detail: String| MetadataError::malformed(FORMAT, detail);
    let (main, _) = score_entries(data).map_err(malformed)?;
    let content = archive::read_entry(data, &main)
        .map_err(malformed)?
        .ok_or_else(|| malformed(format!("no {main}")))?;
    let scan = scan(utf8(&content).map_err(malformed)?).map_err(malformed)?;
    Ok(FORMAT
        .supported_fields()
        .iter()
        .filter_map(|field| {
            let name = meta_name(*field)?;
            Some((*field, scan.shown(*field, name).to_string()))
        })
        .collect())
}

pub(super) fn patch_mscz(
    data: &[u8],
    changes: &MetadataValues,
) -> Result<Option<Vec<u8>>, MetadataError> {
    let malformed = |detail: String| MetadataError::malformed(FORMAT, detail);
    let (main, scores) = score_entries(data).map_err(malformed)?;
    archive::rewrite_entries(
        data,
        |name| scores.iter().any(|score| score == name),
        |name, content| {
            let patched = patch_xml(utf8(content)?, changes, name == main)
                .map_err(|detail| format!("{name}: {detail}"))?;
            Ok(patched.map(String::into_bytes))
        },
    )
    .map_err(malformed)
}
