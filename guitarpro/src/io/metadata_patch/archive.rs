//! Rewrite some entries of a ZIP archive, copying the others untouched.

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};

use zip::read::ZipFile;
use zip::{ZipArchive, ZipWriter};

/// The archive's entry names, in order.
pub(super) fn entry_names(data: &[u8]) -> Result<Vec<String>, String> {
    let archive = open(data)?;
    archive
        .file_names()
        .map(|name| name.map(|name| name.into_owned()))
        .collect::<Result<_, _>>()
        .map_err(|error| format!("entry name: {error}"))
}

/// The decompressed content of entry `name`, if the archive has it.
pub(super) fn read_entry(data: &[u8], name: &str) -> Result<Option<Vec<u8>>, String> {
    let mut archive = open(data)?;
    let Ok(mut entry) = archive.by_name(name) else {
        return Ok(None);
    };
    let mut content = Vec::new();
    entry
        .read_to_end(&mut content)
        .map_err(|error| format!("read {name}: {error}"))?;
    Ok(Some(content))
}

/// The archive with each entry `select` picks passed through `patch`: an
/// entry it returns new content for is written again (same name,
/// compression, date and attributes); every other entry is copied raw, still
/// compressed, in the same order. `None` when no entry changed.
pub(super) fn rewrite_entries(
    data: &[u8],
    select: impl Fn(&str) -> bool,
    mut patch: impl FnMut(&str, &[u8]) -> Result<Option<Vec<u8>>, String>,
) -> Result<Option<Vec<u8>>, String> {
    let mut archive = open(data)?;

    let mut replaced: HashMap<usize, Vec<u8>> = HashMap::new();
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("entry {index}: {error}"))?;
        let name = entry_name(&entry, index)?;
        if entry.is_dir() || !select(&name) {
            continue;
        }
        let mut content = Vec::new();
        entry
            .read_to_end(&mut content)
            .map_err(|error| format!("read {name}: {error}"))?;
        if let Some(new_content) = patch(&name, &content)? {
            replaced.insert(index, new_content);
        }
    }
    if replaced.is_empty() {
        return Ok(None);
    }

    let mut writer = ZipWriter::new(Cursor::new(Vec::with_capacity(data.len())));
    for index in 0..archive.len() {
        match replaced.remove(&index) {
            Some(content) => {
                let entry = archive
                    .by_index(index)
                    .map_err(|error| format!("entry {index}: {error}"))?;
                let name = entry_name(&entry, index)?;
                let options = entry.options();
                drop(entry);
                writer
                    .start_file(name.as_str(), options)
                    .map_err(|error| format!("write {name}: {error}"))?;
                writer
                    .write_all(&content)
                    .map_err(|error| format!("write {name}: {error}"))?;
            }
            None => {
                let entry = archive
                    .by_index_raw(index)
                    .map_err(|error| format!("entry {index}: {error}"))?;
                writer
                    .raw_copy_file(entry)
                    .map_err(|error| format!("copy entry {index}: {error}"))?;
            }
        }
    }
    let comment = archive.comment().to_vec();
    if !comment.is_empty() {
        writer
            .set_raw_comment(comment.into_boxed_slice())
            .map_err(|error| format!("archive comment: {error}"))?;
    }
    let cursor = writer
        .finish()
        .map_err(|error| format!("finish archive: {error}"))?;
    Ok(Some(cursor.into_inner()))
}

fn open(data: &[u8]) -> Result<ZipArchive<Cursor<&[u8]>>, String> {
    ZipArchive::new(Cursor::new(data)).map_err(|error| format!("not a ZIP archive: {error}"))
}

fn entry_name<R: Read>(entry: &ZipFile<'_, R>, index: usize) -> Result<String, String> {
    entry
        .name()
        .map(|name| name.into_owned())
        .map_err(|error| format!("entry {index} name: {error}"))
}
