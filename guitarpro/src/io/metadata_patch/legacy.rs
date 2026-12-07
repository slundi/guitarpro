//! GP3/GP4/GP5: the info block that follows the version string.
//!
//! Layout (see `Song::read_info`): after the 31-byte version string (and,
//! for clipboard files, the clipboard header) come the strings title,
//! subtitle, artist, album, words (GP5) / words & music (GP3/4), music
//! (GP5 only), copyright, tab by, instructions, then a notice line count and
//! the lines. Each string is an `int` (byte count + 1), a length byte and
//! Windows-1252 bytes.

use std::ops::Range;

use encoding_rs::WINDOWS_1252;

use super::{MetadataError, MetadataField, MetadataValues, PatchFormat};
use crate::io::primitive::VERSIONS;

/// A string's length is stored in one byte.
const MAX_STRING_BYTES: usize = 255;
/// Version string: a length byte and 30 characters.
const VERSION_BYTES: usize = 31;

const GP5_SLOTS: [MetadataField; 9] = [
    MetadataField::Title,
    MetadataField::Subtitle,
    MetadataField::Artist,
    MetadataField::Album,
    MetadataField::Words,
    MetadataField::Music,
    MetadataField::Copyright,
    MetadataField::Tabber,
    MetadataField::Instructions,
];

const GP3_SLOTS: [MetadataField; 8] = [
    MetadataField::Title,
    MetadataField::Subtitle,
    MetadataField::Artist,
    MetadataField::Album,
    MetadataField::Music,
    MetadataField::Copyright,
    MetadataField::Tabber,
    MetadataField::Instructions,
];

/// One stored value of the info block: its bytes and decoded text.
struct Stored {
    field: MetadataField,
    bytes: Range<usize>,
    value: String,
}

/// The info block of a file.
struct InfoBlock {
    format: PatchFormat,
    start: usize,
    /// The single strings, then the notice (its count and lines as one).
    items: Vec<Stored>,
}

impl InfoBlock {
    fn end(&self) -> usize {
        self.items.last().map_or(self.start, |item| item.bytes.end)
    }
}

pub(super) fn read(hint: PatchFormat, data: &[u8]) -> Result<MetadataValues, MetadataError> {
    let block = parse(hint, data)?;
    Ok(block
        .items
        .into_iter()
        .map(|item| (item.field, item.value))
        .collect())
}

pub(super) fn patch(
    hint: PatchFormat,
    data: &[u8],
    changes: &MetadataValues,
) -> Result<Option<Vec<u8>>, MetadataError> {
    let block = parse(hint, data)?;
    let format = block.format;
    if let Some(&field) = changes.keys().find(|field| !format.supports(**field)) {
        return Err(MetadataError::UnsupportedField { format, field });
    }

    let mut info = Vec::with_capacity(block.end() - block.start);
    let mut changed = false;
    for item in &block.items {
        match changes.get(&item.field) {
            Some(value) if *value != item.value => {
                changed = true;
                if item.field == MetadataField::Notice {
                    encode_notice(&mut info, format, value)?;
                } else {
                    encode_string(&mut info, format, item.field, value)?;
                }
            }
            _ => info.extend_from_slice(&data[item.bytes.clone()]),
        }
    }
    if !changed {
        return Ok(None);
    }

    let mut patched = Vec::with_capacity(data.len() + info.len());
    patched.extend_from_slice(&data[..block.start]);
    patched.extend_from_slice(&info);
    patched.extend_from_slice(&data[block.end()..]);
    Ok(Some(patched))
}

/// The version (major number, clipboard) from the version string.
fn version(hint: PatchFormat, data: &[u8]) -> Result<(u8, bool), MetadataError> {
    let header = data
        .get(..VERSION_BYTES)
        .ok_or_else(|| MetadataError::malformed(hint, "file too short"))?;
    let length = usize::from(header[0]).min(VERSION_BYTES - 1);
    let text = &header[1..1 + length];
    VERSIONS
        .iter()
        .find(|(_, _, name)| name.as_bytes() == text)
        .map(|((major, _, _), clipboard, _)| (*major, *clipboard))
        .ok_or_else(|| {
            MetadataError::malformed(
                hint,
                format!(
                    "unknown Guitar Pro version {:?}",
                    String::from_utf8_lossy(text)
                ),
            )
        })
}

fn parse(hint: PatchFormat, data: &[u8]) -> Result<InfoBlock, MetadataError> {
    let (major, clipboard) = version(hint, data)?;
    let format = match major {
        3 => PatchFormat::Gp3,
        4 => PatchFormat::Gp4,
        _ => PatchFormat::Gp5,
    };
    let truncated = || MetadataError::malformed(format, "info block cut short");

    let mut seek = VERSION_BYTES;
    if clipboard {
        // Start/stop measure and track, and for GP5 start/stop beat and
        // sub-bar copy: `int`s.
        seek += if major >= 5 { 7 * 4 } else { 4 * 4 };
    }
    let start = seek;
    let slots: &[MetadataField] = if major >= 5 { &GP5_SLOTS } else { &GP3_SLOTS };

    let mut items = Vec::with_capacity(slots.len() + 1);
    for &field in slots {
        let item_start = seek;
        let value = read_string(data, &mut seek).ok_or_else(truncated)?;
        items.push(Stored {
            field,
            bytes: item_start..seek,
            value,
        });
    }

    let notice_start = seek;
    let count = read_i32(data, &mut seek).ok_or_else(truncated)?.max(0);
    let mut lines = Vec::new();
    for _ in 0..count {
        lines.push(read_string(data, &mut seek).ok_or_else(truncated)?);
    }
    items.push(Stored {
        field: MetadataField::Notice,
        bytes: notice_start..seek,
        value: lines.join("\n"),
    });

    Ok(InfoBlock {
        format,
        start,
        items,
    })
}

fn read_i32(data: &[u8], seek: &mut usize) -> Option<i32> {
    let bytes = data.get(*seek..*seek + 4)?;
    *seek += 4;
    Some(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// An "int byte size string" as `read_int_byte_size_string` reads it: the
/// `int` counts the length byte and the (possibly padded) characters.
fn read_string(data: &[u8], seek: &mut usize) -> Option<String> {
    let size = read_i32(data, seek)?;
    let Ok(size) = usize::try_from(size) else {
        return Some(String::new()); // negative: nothing follows
    };
    if size == 0 {
        return Some(String::new());
    }
    let body = data.get(*seek..*seek + size)?;
    let length = usize::from(body[0]).min(size - 1);
    *seek += size;
    let (text, _, _) = WINDOWS_1252.decode(&body[1..1 + length]);
    Some(text.into_owned())
}

/// `value` as Windows-1252 bytes, or the first character it can't encode.
fn encode(
    format: PatchFormat,
    field: MetadataField,
    value: &str,
) -> Result<Vec<u8>, MetadataError> {
    let (encoded, _, unmappable) = WINDOWS_1252.encode(value);
    if unmappable {
        let character = value
            .chars()
            .find(|character| {
                let mut buffer = [0u8; 4];
                WINDOWS_1252.encode(character.encode_utf8(&mut buffer)).2
            })
            .unwrap_or(char::REPLACEMENT_CHARACTER);
        return Err(MetadataError::UnencodableCharacter {
            format,
            field,
            character,
        });
    }
    if encoded.len() > MAX_STRING_BYTES {
        return Err(MetadataError::TooLong {
            format,
            field,
            length: encoded.len(),
            max: MAX_STRING_BYTES,
        });
    }
    Ok(encoded.into_owned())
}

fn push_string(output: &mut Vec<u8>, encoded: &[u8]) {
    // `encode` keeps a string within 255 bytes, so both fit.
    let length = encoded.len() as u8;
    output.extend_from_slice(&(i32::from(length) + 1).to_le_bytes());
    output.push(length);
    output.extend_from_slice(encoded);
}

fn encode_string(
    output: &mut Vec<u8>,
    format: PatchFormat,
    field: MetadataField,
    value: &str,
) -> Result<(), MetadataError> {
    push_string(output, &encode(format, field, value)?);
    Ok(())
}

/// The notice: its line count, then each line. An empty value has no line.
fn encode_notice(
    output: &mut Vec<u8>,
    format: PatchFormat,
    value: &str,
) -> Result<(), MetadataError> {
    let lines: Vec<Vec<u8>> = if value.is_empty() {
        Vec::new()
    } else {
        value
            .split('\n')
            .map(|line| encode(format, MetadataField::Notice, line.trim_end_matches('\r')))
            .collect::<Result<_, _>>()?
    };
    let count = i32::try_from(lines.len()).map_err(|_| MetadataError::TooLong {
        format,
        field: MetadataField::Notice,
        length: lines.len(),
        max: i32::MAX as usize,
    })?;
    output.extend_from_slice(&count.to_le_bytes());
    for line in &lines {
        push_string(output, line);
    }
    Ok(())
}
