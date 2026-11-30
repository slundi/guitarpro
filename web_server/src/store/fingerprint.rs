//! Score fingerprints as stored, in the library index and with each
//! favorite. Computing and comparing them is `service::fingerprint`.

use std::path::PathBuf;

/// Bytes of a stored note histogram: 128 little-endian `u32`s.
pub const NOTE_HIST_BYTES: usize = 128 * 4;

/// What the duplicate scan compares two scores by.
#[derive(Debug, Clone, PartialEq)]
pub struct Fingerprint {
    pub path: PathBuf,
    /// FNV-1a of every beat's sorted sounding MIDI notes.
    pub content_hash: u64,
    /// How often each MIDI note sounds.
    pub note_hist: [u32; 128],
    pub measure_count: usize,
    pub title_norm: String,
    pub artist_norm: String,
}

/// The histogram as stored.
pub fn note_hist_to_blob(hist: &[u32; 128]) -> Vec<u8> {
    hist.iter().flat_map(|count| count.to_le_bytes()).collect()
}

/// A stored histogram; `None` when the blob isn't one.
pub fn note_hist_from_blob(blob: &[u8]) -> Option<[u32; 128]> {
    if blob.len() != NOTE_HIST_BYTES {
        return None;
    }
    let mut hist = [0u32; 128];
    for (slot, chunk) in hist.iter_mut().zip(blob.chunks_exact(4)) {
        *slot = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    Some(hist)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_histogram_survives_its_blob() {
        let mut hist = [0u32; 128];
        hist[0] = 1;
        hist[64] = 70_000;
        hist[127] = u32::MAX;
        let blob = note_hist_to_blob(&hist);
        assert_eq!(blob.len(), NOTE_HIST_BYTES);
        assert_eq!(note_hist_from_blob(&blob), Some(hist));
        assert_eq!(note_hist_from_blob(&blob[1..]), None);
    }
}
