//! Score fingerprints for the duplicate scan (Roadmap-web 7.2), stored in
//! the library index (10.3) so unchanged files needn't be parsed again.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use guitarpro::{NoteType, Song};

use crate::error::ServiceError;
use crate::service::score_file::{parse_song, read_score_file};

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

impl Fingerprint {
    /// Read and parse `path` (within the format's size cap, like every
    /// other read), then fingerprint it.
    pub fn build(path: &Path) -> Result<Self, ServiceError> {
        let (ext, bytes) = read_score_file(path)?;
        let song = parse_song(&ext, &bytes)?;
        Ok(Self::from_song(path, &song))
    }

    /// Fingerprint an already parsed song.
    pub fn from_song(path: &Path, song: &Song) -> Self {
        let mut note_hist = [0u32; 128];
        let mut hash_bytes: Vec<u8> = Vec::new();

        for track in &song.tracks {
            for measure in &track.measures {
                for voice in &measure.voices {
                    for beat in &voice.beats {
                        let mut midi_notes: Vec<u8> = beat
                            .notes
                            .iter()
                            .filter(|n| n.kind != NoteType::Rest && n.kind != NoteType::Tie)
                            .filter_map(|n| {
                                let midi = if track.percussion_track {
                                    n.value
                                } else {
                                    let s = n.string as usize;
                                    if s > 0 && s <= track.strings.len() {
                                        n.value + track.strings[s - 1].1 as i16
                                    } else {
                                        n.value
                                    }
                                };
                                u8::try_from(midi).ok().filter(|midi| *midi < 128)
                            })
                            .collect();
                        midi_notes.sort_unstable();

                        hash_bytes.extend_from_slice(&midi_notes);
                        hash_bytes.push(0xFE);

                        for &p in &midi_notes {
                            note_hist[p as usize] += 1;
                        }
                    }
                }
                hash_bytes.push(0xFD);
            }
            hash_bytes.push(0xFC);
        }

        Fingerprint {
            path: path.to_path_buf(),
            content_hash: fnv1a(&hash_bytes),
            note_hist,
            measure_count: song.measure_headers.len(),
            title_norm: song.name.trim().to_lowercase(),
            artist_norm: song.artist.trim().to_lowercase(),
        }
    }
}

/// The histogram as stored in the index.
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

fn fnv1a(data: &[u8]) -> u64 {
    const OFFSET: u64 = 14695981039346656037;
    const PRIME: u64 = 1099511628211;
    data.iter()
        .fold(OFFSET, |h, &b| (h ^ b as u64).wrapping_mul(PRIME))
}

// ── Similarity ────────────────────────────────────────────────────────────────

fn histogram_similarity(a: &[u32; 128], b: &[u32; 128]) -> f64 {
    let dot: u64 = a
        .iter()
        .zip(b.iter())
        .map(|(&x, &y)| x as u64 * y as u64)
        .sum();
    let mag_a: f64 = a.iter().map(|&x| (x as f64).powi(2)).sum::<f64>().sqrt();
    let mag_b: f64 = b.iter().map(|&x| (x as f64).powi(2)).sum::<f64>().sqrt();
    if mag_a == 0.0 || mag_b == 0.0 {
        return 0.0;
    }
    dot as f64 / (mag_a * mag_b)
}

/// How alike two scores are (0–1).
pub fn similarity(a: &Fingerprint, b: &Fingerprint) -> f64 {
    if a.content_hash == b.content_hash {
        return 1.0;
    }

    let hist_sim = histogram_similarity(&a.note_hist, &b.note_hist);

    let meta_sim = if !a.title_norm.is_empty()
        && a.title_norm == b.title_norm
        && a.artist_norm == b.artist_norm
    {
        1.0_f64
    } else {
        0.0
    };

    let length_sim = match (a.measure_count, b.measure_count) {
        (0, 0) => 1.0,
        (0, _) | (_, 0) => 0.0,
        (ma, mb) => {
            let diff = (ma as f64 - mb as f64).abs();
            (1.0 - diff / ma.max(mb) as f64).max(0.0)
        }
    };

    0.60 * hist_sim + 0.25 * meta_sim + 0.15 * length_sim
}

// ── Grouping — union-find single-linkage clustering ───────────────────────────

fn find_root(parent: &mut [usize], mut i: usize) -> usize {
    let mut root = i;
    while parent[root] != root {
        root = parent[root];
    }
    while parent[i] != root {
        let next = parent[i];
        parent[i] = root;
        i = next;
    }
    root
}

/// Groups (by index into `fps`) of at least two scores at least
/// `threshold` alike, each sorted by path.
pub fn find_groups(fps: &[Fingerprint], threshold: f64) -> Vec<Vec<usize>> {
    let n = fps.len();
    let mut parent: Vec<usize> = (0..n).collect();

    for i in 0..n {
        for j in (i + 1)..n {
            if similarity(&fps[i], &fps[j]) >= threshold {
                let ri = find_root(&mut parent, i);
                let rj = find_root(&mut parent, j);
                if ri != rj {
                    parent[rj] = ri;
                }
            }
        }
    }

    let mut clusters: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        clusters
            .entry(find_root(&mut parent, i))
            .or_default()
            .push(i);
    }

    let mut groups: Vec<Vec<usize>> = clusters.into_values().filter(|g| g.len() > 1).collect();
    for g in &mut groups {
        g.sort_by_key(|&i| &fps[i].path);
    }
    groups.sort_by_key(|g| fps[g[0]].path.clone());
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name)
    }

    #[test]
    fn histogram_blob_round_trips() {
        let mut hist = [0u32; 128];
        hist[0] = 1;
        hist[64] = 70_000;
        hist[127] = u32::MAX;
        let blob = note_hist_to_blob(&hist);
        assert_eq!(blob.len(), NOTE_HIST_BYTES);
        assert_eq!(note_hist_from_blob(&blob), Some(hist));
    }

    #[test]
    fn a_blob_of_the_wrong_size_is_refused() {
        assert_eq!(note_hist_from_blob(&[0; 10]), None);
        assert_eq!(note_hist_from_blob(&[]), None);
    }

    #[test]
    fn build_and_from_song_agree() -> anyhow::Result<()> {
        let path = fixture("Demo v5.gp5");
        let built = Fingerprint::build(&path)?;
        let song = parse_song("gp5", &std::fs::read(&path)?)?;
        assert_eq!(built, Fingerprint::from_song(&path, &song));
        assert!(built.note_hist.iter().any(|count| *count > 0));
        assert!(built.measure_count > 0);
        Ok(())
    }

    #[test]
    fn a_score_is_identical_to_itself_and_grouped_with_its_copy() -> anyhow::Result<()> {
        let original = Fingerprint::build(&fixture("Demo v5.gp5"))?;
        // Next to the original, so the group order (by path) doesn't depend
        // on where the repository is checked out: "Demo v5" < "copy".
        let copy = Fingerprint {
            path: original.path.with_file_name("copy.gp5"),
            ..original.clone()
        };
        let other = Fingerprint::build(&fixture("let-ring.gp"))?;
        assert_eq!(similarity(&original, &copy), 1.0);
        assert!(similarity(&original, &other) < 0.85);
        let groups = find_groups(&[original, other, copy], 0.85);
        assert_eq!(groups, vec![vec![0, 2]]);
        Ok(())
    }
}
