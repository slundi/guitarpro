//! The block sizes of an `.xz` file, read from its last bytes (the stream
//! footer, then the index before it) — fetched with range requests before
//! streaming the file, since `lzma-rs` holds a whole block in memory: a
//! file compressed as one block (single-threaded `xz`) would need all of
//! it. MetaBrainz's dumps have 24 MiB blocks (checked 2026-12-05).
//!
//! Format: <https://tukaani.org/xz/xz-file-format.txt> (§2.1.2, §4).

/// The footer: CRC32, Backward Size, Stream Flags, "YZ".
pub const FOOTER_LEN: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XzSummary {
    pub blocks: u64,
    /// The largest block, uncompressed.
    pub largest: u64,
    /// All blocks, uncompressed.
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum XzIndexError {
    #[error("not the end of an .xz file (no footer)")]
    NoFooter,
    #[error("unreadable .xz index")]
    BadIndex,
}

/// The size of the index before the footer (its Backward Size).
pub fn index_len(footer: &[u8]) -> Result<usize, XzIndexError> {
    if footer.len() < FOOTER_LEN || &footer[footer.len() - 2..] != b"YZ" {
        return Err(XzIndexError::NoFooter);
    }
    let start = footer.len() - FOOTER_LEN;
    let stored = u32::from_le_bytes([
        footer[start + 4],
        footer[start + 5],
        footer[start + 6],
        footer[start + 7],
    ]);
    usize::try_from((u64::from(stored) + 1) * 4).map_err(|_| XzIndexError::BadIndex)
}

/// A multibyte integer (7 bits a byte, low first, at most 9 bytes).
fn varint(bytes: &[u8], at: &mut usize) -> Result<u64, XzIndexError> {
    let mut value = 0_u64;
    for shift in 0..9 {
        let byte = *bytes.get(*at).ok_or(XzIndexError::BadIndex)?;
        *at += 1;
        value |= u64::from(byte & 0x7f) << (7 * shift);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(XzIndexError::BadIndex)
}

/// The blocks listed in `tail`: the file's last bytes, at least the index
/// and the footer (as [`index_len`] says).
pub fn summary(tail: &[u8]) -> Result<XzSummary, XzIndexError> {
    let len = index_len(tail)?;
    let index_start = tail
        .len()
        .checked_sub(FOOTER_LEN + len)
        .ok_or(XzIndexError::BadIndex)?;
    let index = &tail[index_start..tail.len() - FOOTER_LEN];
    if index.first() != Some(&0) {
        return Err(XzIndexError::BadIndex);
    }
    let mut at = 1;
    let blocks = varint(index, &mut at)?;
    let (mut largest, mut total) = (0_u64, 0_u64);
    for _ in 0..blocks {
        let _unpadded = varint(index, &mut at)?;
        let size = varint(index, &mut at)?;
        largest = largest.max(size);
        total = total.saturating_add(size);
    }
    Ok(XzSummary {
        blocks,
        largest,
        total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xz(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        lzma_rs::xz_compress(&mut std::io::Cursor::new(data), &mut out).expect("compress");
        out
    }

    #[test]
    fn an_xz_file_lists_its_blocks() {
        let data = vec![b'x'; 300_000];
        let file = xz(&data);
        let len = index_len(&file[file.len() - FOOTER_LEN..]).expect("footer");
        let tail = &file[file.len() - FOOTER_LEN - len..];
        assert_eq!(
            summary(tail),
            Ok(XzSummary {
                blocks: 1,
                largest: 300_000,
                total: 300_000
            })
        );
        // More than the tail works too (a range request for a bit more).
        assert_eq!(summary(&file).map(|found| found.total), Ok(300_000));
    }

    #[test]
    fn other_bytes_are_refused() {
        assert_eq!(
            index_len(b"not an xz file at all"),
            Err(XzIndexError::NoFooter)
        );
        assert_eq!(index_len(b"YZ"), Err(XzIndexError::NoFooter));
        let file = xz(b"abc");
        // The footer alone, without the index before it.
        assert_eq!(
            summary(&file[file.len() - FOOTER_LEN..]),
            Err(XzIndexError::BadIndex)
        );
        let mut broken = file.clone();
        let indicator = broken.len()
            - FOOTER_LEN
            - index_len(&file[file.len() - FOOTER_LEN..]).expect("footer");
        broken[indicator] = 1;
        assert_eq!(summary(&broken), Err(XzIndexError::BadIndex));
    }

    #[test]
    fn varints_read_seven_bits_a_byte() {
        let mut at = 0;
        assert_eq!(varint(&[0x80 | 0x18, 0x01], &mut at), Ok(0x18 + 128));
        assert_eq!(at, 2);
        assert_eq!(varint(&[0xff; 10], &mut 0), Err(XzIndexError::BadIndex));
        assert_eq!(varint(&[0x80], &mut 0), Err(XzIndexError::BadIndex));
    }
}
