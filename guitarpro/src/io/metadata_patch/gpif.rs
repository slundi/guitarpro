//! GP6 (.gpx) and GP7+ (.gp): the children of `<Score>` in `score.gpif`.
//!
//! Only those elements are rewritten (as CDATA, like Guitar Pro writes
//! them); the rest of the XML keeps its bytes. `<WordsAndMusic>` follows a
//! music (or words) change when it held exactly the old value.

use quick_xml::Reader;
use quick_xml::events::Event;

use super::text::{apply_edits, cdata_element, decode_content};
use super::{MetadataError, MetadataField, MetadataValues, PatchFormat, archive};
use crate::io::gpx::{read_gpx_files, write_gpx_files};

/// Path of the score in a .gp archive.
const GP_SCORE_ENTRY: &str = "Content/score.gpif";
/// Name of the score in a .gpx container.
const GPX_SCORE_FILE: &str = "score.gpif";
const WORDS_AND_MUSIC: &str = "WordsAndMusic";

fn tag(field: MetadataField) -> &'static str {
    match field {
        MetadataField::Title => "Title",
        MetadataField::Subtitle => "SubTitle",
        MetadataField::Artist => "Artist",
        MetadataField::Album => "Album",
        MetadataField::Music => "Music",
        MetadataField::Words => "Words",
        MetadataField::Copyright => "Copyright",
        MetadataField::Tabber => "Tabber",
        MetadataField::Instructions => "Instructions",
        MetadataField::Notice => "Notices",
    }
}

fn is_metadata_tag(name: &str) -> bool {
    name == WORDS_AND_MUSIC || MetadataField::ALL.iter().any(|field| tag(*field) == name)
}

/// A child element of `<Score>`.
struct Child {
    name: String,
    /// The whole element, `<Title>` to `</Title>`.
    start: usize,
    end: usize,
    value: String,
}

/// Where `<Score>` and its children sit in the XML.
struct ScoreElement {
    /// Just after the `<Score>` start tag.
    open_end: usize,
    children: Vec<Child>,
}

impl ScoreElement {
    fn child(&self, name: &str) -> Option<&Child> {
        self.children.iter().find(|child| child.name == name)
    }

    fn value(&self, name: &str) -> &str {
        self.child(name).map_or("", |child| child.value.as_str())
    }
}

fn position(reader: &Reader<&[u8]>) -> usize {
    reader.buffer_position() as usize
}

/// Find `<Score>` (a child of the root) and its children.
fn scan(xml: &str) -> Result<ScoreElement, String> {
    let mut reader = Reader::from_str(xml);
    let mut depth = 0usize;
    let mut score: Option<ScoreElement> = None;
    // An open child of <Score>: name, element start, content start.
    let mut open_child: Option<(String, usize, usize)> = None;
    loop {
        let before = position(&reader);
        let event = reader
            .read_event()
            .map_err(|error| format!("XML error at byte {before}: {error}"))?;
        let after = position(&reader);
        match event {
            Event::Start(element) => {
                depth += 1;
                let name = element.name().as_ref().to_string();
                if depth == 2 && score.is_none() && name == "Score" {
                    score = Some(ScoreElement {
                        open_end: after,
                        children: Vec::new(),
                    });
                } else if depth == 3 && score.is_some() {
                    open_child = Some((name, before, after));
                }
            }
            Event::Empty(element) => {
                if depth == 2
                    && let Some(score) = score.as_mut()
                {
                    let name = element.name().as_ref().to_string();
                    score.children.push(Child {
                        name,
                        start: before,
                        end: after,
                        value: String::new(),
                    });
                }
            }
            Event::End(_) => {
                if depth == 3
                    && let (Some(score), Some((name, start, content_start))) =
                        (score.as_mut(), open_child.take())
                {
                    let value = decode_content(&xml[content_start..before])?;
                    score.children.push(Child {
                        name,
                        start,
                        end: after,
                        value,
                    });
                } else if depth == 2
                    && let Some(score) = score.take()
                {
                    return Ok(score);
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => return Err("no <Score> element".to_string()),
            _ => {}
        }
    }
}

fn read_xml(xml: &str, format: PatchFormat) -> Result<MetadataValues, MetadataError> {
    let score = scan(xml).map_err(|detail| MetadataError::malformed(format, detail))?;
    Ok(MetadataField::ALL
        .iter()
        .map(|field| (*field, score.value(tag(*field)).to_string()))
        .collect())
}

/// `xml` with the changes made, or `None` if every value already matches.
fn patch_xml(
    xml: &str,
    format: PatchFormat,
    changes: &MetadataValues,
) -> Result<Option<String>, MetadataError> {
    let score = scan(xml).map_err(|detail| MetadataError::malformed(format, detail))?;
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut missing: Vec<String> = Vec::new();

    for (field, value) in changes {
        let name = tag(*field);
        match score.child(name) {
            Some(child) if child.value == *value => {}
            Some(child) => edits.push((child.start, child.end, cdata_element(name, value))),
            None => missing.push(cdata_element(name, value)),
        }
    }

    // <WordsAndMusic> holding the old music (or words) follows the change.
    if let Some(combined) = score.child(WORDS_AND_MUSIC)
        && !combined.value.is_empty()
    {
        let follows = [MetadataField::Music, MetadataField::Words]
            .into_iter()
            .find_map(|field| {
                let new_value = changes.get(&field)?;
                (combined.value == score.value(tag(field)) && *new_value != combined.value)
                    .then_some(new_value)
            });
        if let Some(new_value) = follows {
            edits.push((
                combined.start,
                combined.end,
                cdata_element(WORDS_AND_MUSIC, new_value),
            ));
        }
    }

    if !missing.is_empty() {
        // After the last metadata element (else right after <Score>), with
        // the whitespace that separates <Score>'s children.
        let anchor = score
            .children
            .iter()
            .filter(|child| is_metadata_tag(&child.name))
            .map(|child| child.end)
            .max()
            .unwrap_or(score.open_end);
        let separator = score
            .children
            .first()
            .map(|child| &xml[score.open_end..child.start])
            .filter(|gap| gap.trim().is_empty())
            .unwrap_or("\n");
        let inserted: String = missing
            .iter()
            .map(|element| format!("{separator}{element}"))
            .collect();
        edits.push((anchor, anchor, inserted));
    }

    if edits.is_empty() {
        return Ok(None);
    }
    Ok(Some(apply_edits(xml, edits)))
}

fn utf8(content: &[u8], format: PatchFormat) -> Result<&str, MetadataError> {
    std::str::from_utf8(content)
        .map_err(|error| MetadataError::malformed(format, format!("score.gpif: {error}")))
}

pub(super) fn read_gp(data: &[u8]) -> Result<MetadataValues, MetadataError> {
    let format = PatchFormat::Gp;
    let content = archive::read_entry(data, GP_SCORE_ENTRY)
        .map_err(|detail| MetadataError::malformed(format, detail))?
        .ok_or_else(|| MetadataError::malformed(format, "no Content/score.gpif"))?;
    read_xml(utf8(&content, format)?, format)
}

pub(super) fn patch_gp(
    data: &[u8],
    changes: &MetadataValues,
) -> Result<Option<Vec<u8>>, MetadataError> {
    let format = PatchFormat::Gp;
    let names =
        archive::entry_names(data).map_err(|detail| MetadataError::malformed(format, detail))?;
    if !names.iter().any(|name| name == GP_SCORE_ENTRY) {
        return Err(MetadataError::malformed(format, "no Content/score.gpif"));
    }
    // The XML patch's own error, kept apart from the archive's.
    let mut patch_error: Option<MetadataError> = None;
    let rewritten = archive::rewrite_entries(
        data,
        |name| name == GP_SCORE_ENTRY,
        |_, content| {
            let patched = utf8(content, format)
                .and_then(|xml| patch_xml(xml, format, changes))
                .map_err(|error| {
                    let detail = error.to_string();
                    patch_error = Some(error);
                    detail
                })?;
            Ok(patched.map(String::into_bytes))
        },
    );
    match (rewritten, patch_error) {
        (_, Some(error)) => Err(error),
        (Ok(rewritten), None) => Ok(rewritten),
        (Err(detail), None) => Err(MetadataError::malformed(format, detail)),
    }
}

pub(super) fn read_gpx(data: &[u8]) -> Result<MetadataValues, MetadataError> {
    let format = PatchFormat::Gpx;
    let files = read_gpx_files(data)
        .map_err(|error| MetadataError::malformed(format, error.to_string()))?;
    let score = files
        .iter()
        .find(|file| file.name == GPX_SCORE_FILE)
        .ok_or_else(|| MetadataError::malformed(format, "no score.gpif"))?;
    read_xml(utf8(&score.data, format)?, format)
}

pub(super) fn patch_gpx(
    data: &[u8],
    changes: &MetadataValues,
) -> Result<Option<Vec<u8>>, MetadataError> {
    let format = PatchFormat::Gpx;
    let mut files = read_gpx_files(data)
        .map_err(|error| MetadataError::malformed(format, error.to_string()))?;
    let score = files
        .iter_mut()
        .find(|file| file.name == GPX_SCORE_FILE)
        .ok_or_else(|| MetadataError::malformed(format, "no score.gpif"))?;
    let Some(patched) = patch_xml(utf8(&score.data, format)?, format, changes)? else {
        return Ok(None);
    };
    score.data = patched.into_bytes();
    write_gpx_files(&files)
        .map(Some)
        .map_err(|error| MetadataError::malformed(format, error.to_string()))
}
