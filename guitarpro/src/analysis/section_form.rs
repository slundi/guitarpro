//! Song form by section similarity, on the legacy model — the form shown by
//! `score_tool form` and the web viewer's form overlay.
//!
//! Not to be confused with [`super::form`], a different algorithm on the
//! optimized model.
//!
//! ## Algorithm
//!
//! 1. **Segmentation**: a section starts at each marker; without markers, at
//!    each repeat sign; without either, every `window` bars (auto: a quarter
//!    of the song, 4–16 bars). Sections shorter than `min_section` are
//!    merged into the next one.
//! 2. **Fingerprint**: each section's pitch-class histogram (sounding notes,
//!    rests and tied notes left out) and length.
//! 3. **Similarity**: `0.80 × cosine(pitch classes) + 0.20 × length ratio`;
//!    two empty sections are alike, an empty and a non-empty one aren't.
//! 4. **Labels**: single-linkage clustering at `threshold` gives the base
//!    letters (A…Z, AA…, in order of first appearance); inside a cluster, a
//!    section below `variant_threshold` from every earlier variant's
//!    exemplar starts a new variant, marked with primes (`A'`, `A''`, at
//!    most three).

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;

use crate::model::legacy::enums::NoteType;
use crate::model::legacy::headers::MeasureHeader;
use crate::model::legacy::{measure::Measure, song::Song, track::Track};

/// How a song is cut into sections and how alike sections must be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionFormOptions {
    /// Similarity for two sections to share a base letter, 0–1.
    pub threshold: f64,
    /// Similarity above which a section repeats its variant's exemplar
    /// (no extra prime), `threshold`–1.
    pub variant_threshold: f64,
    /// Fewest bars in a section.
    pub min_section: usize,
    /// Fixed-window size when the song has neither markers nor repeats;
    /// 0 picks one (a quarter of the song, 4–16 bars).
    pub window: usize,
}

impl Default for SectionFormOptions {
    fn default() -> Self {
        Self {
            threshold: 0.75,
            variant_threshold: 0.90,
            min_section: 2,
            window: 0,
        }
    }
}

/// One labelled section.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FormSection {
    /// Base letter(s) and primes, e.g. `A`, `B`, `A'`.
    pub label: String,
    /// First bar, 1-based.
    pub bar_start: usize,
    /// Last bar, 1-based, inclusive.
    pub bar_end: usize,
    /// The marker the section starts at, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// The form of one track.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrackForm {
    pub name: String,
    /// The sections in one line, e.g. `[Intro A] [B] [A']`.
    pub form: String,
    pub sections: Vec<FormSection>,
}

impl TrackForm {
    /// The sections as `[label]` or `[name label]`, joined by `separator`.
    pub fn form_line(&self, separator: &str) -> String {
        self.sections
            .iter()
            .map(|section| match &section.name {
                Some(name) => format!("[{name} {}]", section.label),
                None => format!("[{}]", section.label),
            })
            .collect::<Vec<_>>()
            .join(separator)
    }
}

/// The form of each track of `song` whose name contains `track_filter`
/// (any case; every track without one). Empty for a song without measures.
/// The thresholds are clamped into range. Sections where a track plays
/// nothing are left out of its form.
pub fn section_form(
    song: &Song,
    options: &SectionFormOptions,
    track_filter: Option<&str>,
) -> Vec<TrackForm> {
    let threshold = options.threshold.clamp(0.0, 1.0);
    let variant_threshold = options.variant_threshold.clamp(threshold, 1.0);
    let headers = &song.measure_headers;
    if headers.is_empty() {
        return Vec::new();
    }
    let sections = segment(headers, options.min_section, options.window);
    let filter = track_filter.map(str::to_lowercase);

    song.tracks
        .iter()
        .filter(|track| {
            filter
                .as_deref()
                .is_none_or(|filter| track.name.to_lowercase().contains(filter))
        })
        .map(|track| {
            let (played, fingerprints): (Vec<Section>, Vec<SectionFingerprint>) = sections
                .iter()
                .filter(|section| !is_silent(track, section.start, section.end))
                .map(|section| {
                    let print = fingerprint(track, section.start, section.end);
                    (section.clone(), print)
                })
                .unzip();
            let similarities = similarity_matrix(&fingerprints);
            let sections = assign_labels(&played, &similarities, threshold, variant_threshold);
            let mut form = TrackForm {
                name: track.name.clone(),
                form: String::new(),
                sections,
            };
            form.form = form.form_line(" ");
            form
        })
        .collect()
}

// ── Segmentation ──────────────────────────────────────────────────────────────

/// A section before labelling: 0-based measures `start..end`.
#[derive(Debug, Clone, PartialEq)]
struct Section {
    start: usize,
    end: usize,
    name: Option<String>,
}

fn segment(headers: &[MeasureHeader], min_len: usize, window: usize) -> Vec<Section> {
    let total = headers.len();
    if total == 0 {
        return Vec::new();
    }

    let mut break_set: BTreeSet<usize> = BTreeSet::new();
    break_set.insert(0);
    break_set.insert(total);

    // Strategy 1: markers.
    let mut has_markers = false;
    for (index, header) in headers.iter().enumerate() {
        if header.marker.is_some() && index > 0 {
            break_set.insert(index);
            has_markers = true;
        }
    }

    // Strategy 2: repeat signs (when no markers).
    let has_repeats = headers
        .iter()
        .any(|header| header.repeat_open || header.repeat_close >= 0);
    if !has_markers && has_repeats {
        for (index, header) in headers.iter().enumerate() {
            if header.repeat_open && index > 0 {
                break_set.insert(index);
            }
            if header.repeat_close >= 0 && index + 1 < total {
                break_set.insert(index + 1);
            }
        }
    }

    let mut breaks: Vec<usize> = break_set.into_iter().collect();

    // Strategy 3: a fixed window when nothing else cut the song.
    if breaks.len() <= 2 {
        let size = if window > 0 {
            window
        } else {
            (total / 4).clamp(4, 16)
        };
        breaks = (0..=total).step_by(size).collect();
        if breaks.last() != Some(&total) {
            breaks.push(total);
        }
        breaks.dedup();
    }

    merge_short(&breaks, min_len, total)
        .windows(2)
        .map(|pair| Section {
            start: pair[0],
            end: pair[1],
            name: headers[pair[0]]
                .marker
                .as_ref()
                .map(|marker| clean_text(&marker.title)),
        })
        .collect()
}

/// Drop the breaks that would leave a section shorter than `min_len`
/// (merging it into the next one).
fn merge_short(breaks: &[usize], min_len: usize, total: usize) -> Vec<usize> {
    if breaks.len() <= 2 {
        return breaks.to_vec();
    }
    let min_len = min_len.max(1);
    let mut kept: Vec<usize> = vec![0];
    for pair in breaks.windows(2) {
        if pair[1] - pair[0] >= min_len {
            kept.push(pair[1]);
        }
    }
    if kept.last() != Some(&total) {
        kept.push(total);
    }
    kept.dedup();
    if kept.len() <= 1 {
        return vec![0, total];
    }
    kept
}

fn clean_text(text: &str) -> String {
    text.chars()
        .filter(|letter| !letter.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

// ── Fingerprint and similarity ───────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
struct SectionFingerprint {
    /// Pitch-class histogram, summing to 1 (all 0 without notes).
    pitch_class: [f64; 12],
    note_count: usize,
    len: usize,
}

/// The bars `start..end` of `track`, as far as it has them.
fn bars_of(track: &Track, start: usize, end: usize) -> &[Measure] {
    &track.measures[start.min(track.measures.len())..end.min(track.measures.len())]
}

/// Whether nothing sounds in the bars: no note but rests (a held, tied note
/// does sound).
fn is_silent(track: &Track, start: usize, end: usize) -> bool {
    bars_of(track, start, end)
        .iter()
        .flat_map(|measure| &measure.voices)
        .flat_map(|voice| &voice.beats)
        .flat_map(|beat| &beat.notes)
        .all(|note| note.kind == NoteType::Rest)
}

fn fingerprint(track: &Track, start: usize, end: usize) -> SectionFingerprint {
    let mut counts = [0u32; 12];
    let mut note_count = 0usize;

    for measure in bars_of(track, start, end) {
        for voice in &measure.voices {
            for beat in &voice.beats {
                for note in &beat.notes {
                    if note.kind == NoteType::Rest || note.kind == NoteType::Tie {
                        continue;
                    }
                    let midi = if track.percussion_track {
                        note.value
                    } else {
                        let string = note.string as usize;
                        if string > 0 && string <= track.strings.len() {
                            note.value + track.strings[string - 1].1 as i16
                        } else {
                            note.value
                        }
                    };
                    if midi >= 0 {
                        counts[(midi % 12) as usize] += 1;
                        note_count += 1;
                    }
                }
            }
        }
    }

    let total: u32 = counts.iter().sum();
    let pitch_class = if total > 0 {
        counts.map(|count| count as f64 / total as f64)
    } else {
        [0.0f64; 12]
    };

    SectionFingerprint {
        pitch_class,
        note_count,
        len: end - start,
    }
}

fn similarity(left: &SectionFingerprint, right: &SectionFingerprint) -> f64 {
    if left.note_count == 0 || right.note_count == 0 {
        return if left.note_count == right.note_count {
            1.0
        } else {
            0.0
        };
    }
    let dot: f64 = left
        .pitch_class
        .iter()
        .zip(right.pitch_class.iter())
        .map(|(left, right)| left * right)
        .sum();
    let magnitude =
        |values: &[f64; 12]| values.iter().map(|value| value * value).sum::<f64>().sqrt();
    let (left_magnitude, right_magnitude) =
        (magnitude(&left.pitch_class), magnitude(&right.pitch_class));
    let pitch_similarity = if left_magnitude * right_magnitude > 0.0 {
        dot / (left_magnitude * right_magnitude)
    } else {
        0.0
    };
    let (left_len, right_len) = (left.len as f64, right.len as f64);
    let length_similarity = 1.0 - (left_len - right_len).abs() / left_len.max(right_len).max(1.0);
    0.80 * pitch_similarity + 0.20 * length_similarity
}

fn similarity_matrix(fingerprints: &[SectionFingerprint]) -> Vec<Vec<f64>> {
    let count = fingerprints.len();
    let mut matrix = vec![vec![0.0f64; count]; count];
    for first in 0..count {
        matrix[first][first] = 1.0;
        for second in (first + 1)..count {
            let value = similarity(&fingerprints[first], &fingerprints[second]);
            matrix[first][second] = value;
            matrix[second][first] = value;
        }
    }
    matrix
}

// ── Clustering and labels ────────────────────────────────────────────────────

fn find_root(parent: &mut [usize], mut node: usize) -> usize {
    let mut root = node;
    while parent[root] != root {
        root = parent[root];
    }
    while parent[node] != root {
        let next = parent[node];
        parent[node] = root;
        node = next;
    }
    root
}

/// Single-linkage clustering: each section's cluster root.
fn cluster(similarities: &[Vec<f64>], threshold: f64) -> Vec<usize> {
    let count = similarities.len();
    let mut parent: Vec<usize> = (0..count).collect();
    for (first, row) in similarities.iter().enumerate() {
        for (second, &value) in row.iter().enumerate().skip(first + 1) {
            if value >= threshold {
                let first_root = find_root(&mut parent, first);
                let second_root = find_root(&mut parent, second);
                if first_root != second_root {
                    parent[second_root] = first_root;
                }
            }
        }
    }
    (0..count)
        .map(|node| find_root(&mut parent, node))
        .collect()
}

/// Spreadsheet-column labels (bijective base 26): A…Z, AA…ZZ, AAA, … —
/// any index gets a label, none overflows.
pub fn cluster_label(index: usize) -> String {
    let mut letters = Vec::new();
    let mut remaining = index + 1;
    while remaining > 0 {
        remaining -= 1;
        // `% 26` keeps the offset below 26, so the cast is lossless.
        letters.push(char::from(b'A' + (remaining % 26) as u8));
        remaining /= 26;
    }
    letters.iter().rev().collect()
}

fn assign_labels(
    sections: &[Section],
    similarities: &[Vec<f64>],
    threshold: f64,
    variant_threshold: f64,
) -> Vec<FormSection> {
    if sections.is_empty() {
        return Vec::new();
    }

    let coarse = cluster(similarities, threshold);

    // Base letters in order of first appearance.
    let mut root_to_letter: HashMap<usize, usize> = HashMap::new();
    for &root in &coarse {
        let next = root_to_letter.len();
        root_to_letter.entry(root).or_insert(next);
    }

    // Inside each cluster, the variant a section belongs to: the first
    // exemplar it's alike to, else it starts (and is the exemplar of) a new
    // one. Variant 0 is the original.
    let mut variant: Vec<usize> = vec![0; sections.len()];
    let mut exemplars: HashMap<usize, Vec<usize>> = HashMap::new();
    for (index, &root) in coarse.iter().enumerate() {
        let cluster_exemplars = exemplars.entry(root).or_default();
        match cluster_exemplars
            .iter()
            .position(|&exemplar| similarities[exemplar][index] >= variant_threshold)
        {
            Some(found) => variant[index] = found,
            None => {
                variant[index] = cluster_exemplars.len();
                cluster_exemplars.push(index);
            }
        }
    }

    sections
        .iter()
        .enumerate()
        .map(|(index, section)| {
            let base = cluster_label(root_to_letter[&coarse[index]]);
            let label = match variant[index] {
                0 => base,
                primes => format!("{base}{}", "'".repeat(primes.min(3))),
            };
            FormSection {
                label,
                bar_start: section.start + 1,
                bar_end: section.end,
                name: section.name.clone(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::legacy::beat::{Beat, Voice};
    use crate::model::legacy::headers::Marker;
    use crate::model::legacy::note::Note;

    fn headers(count: usize) -> Vec<MeasureHeader> {
        (0..count).map(|_| MeasureHeader::default()).collect()
    }

    fn starts(sections: &[Section]) -> Vec<usize> {
        sections.iter().map(|section| section.start).collect()
    }

    #[test]
    fn labels_follow_spreadsheet_columns() {
        assert_eq!(cluster_label(0), "A");
        assert_eq!(cluster_label(25), "Z");
        assert_eq!(cluster_label(26), "AA");
        assert_eq!(cluster_label(701), "ZZ");
        assert_eq!(cluster_label(702), "AAA");
        assert_eq!(cluster_label(703), "AAB");
    }

    #[test]
    fn markers_cut_sections_and_name_them() {
        let mut headers = headers(8);
        headers[4].marker = Some(Marker {
            title: " Chorus\n".to_owned(),
            ..Marker::default()
        });
        let sections = segment(&headers, 2, 0);
        assert_eq!(starts(&sections), [0, 4]);
        assert_eq!(sections[1].name.as_deref(), Some("Chorus"));
        assert_eq!(sections[1].end, 8);
    }

    #[test]
    fn repeats_cut_when_there_are_no_markers() {
        let mut headers = headers(10);
        headers[2].repeat_open = true;
        headers[5].repeat_close = 1;
        assert_eq!(starts(&segment(&headers, 2, 0)), [0, 2, 6]);
    }

    #[test]
    fn a_window_cuts_a_plain_song() {
        let plain = headers(20);
        // Auto: a quarter of the song, at least 4 bars.
        assert_eq!(starts(&segment(&plain, 1, 0)), [0, 5, 10, 15]);
        assert_eq!(starts(&segment(&plain, 1, 8)), [0, 8, 16]);
    }

    #[test]
    fn short_sections_merge_into_the_next() {
        assert_eq!(merge_short(&[0, 1, 5, 6, 10], 2, 10), [0, 5, 10]);
        // Nothing long enough: the whole song.
        assert_eq!(merge_short(&[0, 1, 2], 5, 2), [0, 2]);
        assert_eq!(merge_short(&[0, 10], 4, 10), [0, 10]);
    }

    #[test]
    fn similarity_of_empty_and_equal_sections() {
        let empty = SectionFingerprint {
            pitch_class: [0.0; 12],
            note_count: 0,
            len: 4,
        };
        let mut pitch_class = [0.0; 12];
        pitch_class[0] = 1.0;
        let full = SectionFingerprint {
            pitch_class,
            note_count: 3,
            len: 4,
        };
        assert_eq!(similarity(&empty, &empty), 1.0);
        assert_eq!(similarity(&empty, &full), 0.0);
        assert!((similarity(&full, &full) - 1.0).abs() < 1e-12);
        let longer = SectionFingerprint {
            len: 8,
            ..full.clone()
        };
        assert!((similarity(&full, &longer) - 0.9).abs() < 1e-12);
    }

    #[test]
    fn variants_get_primes_and_new_clusters_new_letters() {
        let sections: Vec<Section> = (0..4)
            .map(|index| Section {
                start: index * 4,
                end: index * 4 + 4,
                name: None,
            })
            .collect();
        // 0 and 1 alike (exact), 2 a variant of them, 3 unrelated.
        let similarities = vec![
            vec![1.0, 0.95, 0.80, 0.1],
            vec![0.95, 1.0, 0.80, 0.1],
            vec![0.80, 0.80, 1.0, 0.1],
            vec![0.1, 0.1, 0.1, 1.0],
        ];
        let labels: Vec<String> = assign_labels(&sections, &similarities, 0.75, 0.90)
            .into_iter()
            .map(|section| section.label)
            .collect();
        assert_eq!(labels, ["A", "A", "A'", "B"]);
    }

    /// A track of one-beat bars: a note of the kind given, or none.
    fn track_of(bars: &[Option<NoteType>]) -> Track {
        Track {
            measures: bars
                .iter()
                .map(|kind| Measure {
                    voices: vec![Voice {
                        beats: vec![Beat {
                            notes: kind
                                .iter()
                                .map(|kind| Note {
                                    kind: kind.clone(),
                                    ..Note::default()
                                })
                                .collect(),
                            ..Beat::default()
                        }],
                        ..Voice::default()
                    }],
                    ..Measure::default()
                })
                .collect(),
            ..Track::default()
        }
    }

    /// The `(label, first bar, last bar)` of a one-track song cut every 2 bars.
    fn form_of(bars: &[Option<NoteType>]) -> Vec<(String, usize, usize)> {
        let song = Song {
            measure_headers: headers(bars.len()),
            tracks: vec![track_of(bars)],
            ..Song::default()
        };
        let options = SectionFormOptions {
            window: 2,
            ..SectionFormOptions::default()
        };
        section_form(&song, &options, None)
            .into_iter()
            .flat_map(|form| form.sections)
            .map(|section| (section.label, section.bar_start, section.bar_end))
            .collect()
    }

    #[test]
    fn silent_sections_are_left_out() {
        let note = Some(NoteType::Normal);
        let rest = Some(NoteType::Rest);
        let bars = [
            None,
            rest,
            note.clone(),
            note.clone(),
            None,
            None,
            note.clone(),
            note,
        ];
        assert_eq!(
            form_of(&bars),
            [("A".to_owned(), 3, 4), ("A".to_owned(), 7, 8)]
        );
    }

    #[test]
    fn a_silent_track_has_no_sections() {
        assert!(form_of(&vec![None; 8]).is_empty());
    }

    #[test]
    fn a_tied_note_is_not_silence() {
        let bars = [Some(NoteType::Normal), None, Some(NoteType::Tie), None];
        assert_eq!(form_of(&bars).len(), 2);
    }

    #[test]
    fn a_song_without_measures_has_no_form() {
        assert!(section_form(&Song::default(), &SectionFormOptions::default(), None).is_empty());
    }

    #[test]
    fn the_track_filter_ignores_case() {
        let song = Song {
            measure_headers: headers(8),
            tracks: ["Lead Guitar", "Bass"]
                .into_iter()
                .map(|name| Track {
                    name: name.to_owned(),
                    ..Track::default()
                })
                .collect(),
            ..Song::default()
        };
        let options = SectionFormOptions::default();
        let names = |filter| -> Vec<String> {
            section_form(&song, &options, filter)
                .into_iter()
                .map(|form| form.name)
                .collect()
        };
        assert_eq!(names(Some("GUITAR")), ["Lead Guitar"]);
        assert_eq!(names(None).len(), 2);
    }

    #[test]
    fn the_form_line_names_marked_sections() {
        let form = TrackForm {
            name: "Lead".to_owned(),
            form: String::new(),
            sections: vec![
                FormSection {
                    label: "A".to_owned(),
                    bar_start: 1,
                    bar_end: 4,
                    name: Some("Intro".to_owned()),
                },
                FormSection {
                    label: "B".to_owned(),
                    bar_start: 5,
                    bar_end: 8,
                    name: None,
                },
            ],
        };
        assert_eq!(form.form_line(" "), "[Intro A] [B]");
        assert_eq!(form.form_line("  "), "[Intro A]  [B]");
    }
}
