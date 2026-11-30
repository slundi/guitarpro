//! What the index keeps of one file: its metadata, the 10.1 indicators of
//! each track and its duplicate-scan fingerprint — or why it couldn't be
//! read.

use serde::Serialize;

use super::family::{instrument_family, instrument_name};
use super::walk::Candidate;
use crate::service::fingerprint::Fingerprint;
use crate::service::score_file::{LoadedFile, catch_parser_panic, load_file_from_disk};
use crate::service::track_info;

/// One track, as indexed and as search results return it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrackRecord {
    pub index: u8,
    pub name: String,
    /// General MIDI program name ("Distortion Guitar"; "Drums").
    pub instrument: String,
    /// Guitar, Bass, Drums, Keys, … (see `family::FAMILIES`).
    pub family: String,
    pub tuning_name: Option<String>,
    pub string_count: u8,
    pub capo: u8,
    pub is_percussion: bool,
    pub has_tab: bool,
    /// `None` when the format's lyrics aren't read (MuseScore).
    pub has_lyrics: Option<bool>,
    pub has_chords: Option<bool>,
    pub fill_ratio: f32,
}

/// A readable file.
#[derive(Debug, Clone, PartialEq)]
pub struct FileRecord {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub author: Option<String>,
    pub tempo: f32,
    pub measure_count: u16,
    pub tracks: Vec<TrackRecord>,
    pub fingerprint: Fingerprint,
}

/// A file to write to the index: what it is on disk, and what was read.
#[derive(Debug, Clone)]
pub struct IndexEntry {
    pub candidate: Candidate,
    /// Lowercase extension.
    pub format: String,
    /// The error message when the file couldn't be read.
    pub outcome: Result<FileRecord, String>,
}

/// Read a file and gather what the index keeps; a failure is kept as the
/// entry's error, never returned.
pub fn build_entry(candidate: Candidate) -> IndexEntry {
    let format = candidate
        .path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    // A parser or converter panic is kept as this file's error: never
    // recorded otherwise, the file would break every later run.
    let outcome = catch_parser_panic(|| {
        load_file_from_disk(&candidate.path).map(|loaded| record_from_loaded(&loaded, &candidate))
    })
    .map_err(|err| format!("{err:#}"));
    IndexEntry {
        candidate,
        format,
        outcome,
    }
}

/// A non-empty, trimmed text.
fn non_empty(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// The record of a parsed file.
pub fn record_from_loaded(loaded: &LoadedFile, candidate: &Candidate) -> FileRecord {
    let score = &loaded.score.score;
    let meta = &score.metadata;
    let measure_count = u16::try_from(score.timeline.len()).unwrap_or(u16::MAX);
    let lyrics_detected = track_info::lyrics_detected(&loaded.ext);
    let tracks = score
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let facts = track_info::instrument_facts(score, track);
            let program = score
                .instruments
                .get(usize::from(track.instrument.0))
                .map_or(0, |instrument| instrument.midi_program);
            TrackRecord {
                index: u8::try_from(index).unwrap_or(u8::MAX),
                name: track.name.clone(),
                instrument: instrument_name(program, facts.is_percussion).to_owned(),
                family: instrument_family(program, facts.is_percussion).to_owned(),
                tuning_name: facts.tuning_name.map(str::to_owned),
                string_count: facts.string_count,
                capo: facts.capo,
                is_percussion: facts.is_percussion,
                has_tab: facts.has_tab,
                has_lyrics: lyrics_detected.then(|| track_info::track_has_lyrics(score, index)),
                has_chords: Some(track_info::track_has_chords(track)),
                fill_ratio: track_info::occupancy(track, measure_count).fill_ratio,
            }
        })
        .collect();
    FileRecord {
        title: meta.title.trim().to_owned(),
        artist: non_empty(meta.artist.as_deref()),
        album: non_empty(meta.album.as_deref()),
        author: non_empty(meta.composer.as_deref()),
        tempo: meta.master_tempo,
        measure_count,
        tracks,
        fingerprint: Fingerprint::from_song(&candidate.path, &loaded.song),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixture(name: &str) -> Candidate {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name);
        Candidate::stat(&path).unwrap_or_else(|err| panic!("{name}: {err}"))
    }

    #[test]
    fn a_gp5_file_gives_its_metadata_and_tracks() {
        let entry = build_entry(fixture("Demo v5.gp5"));
        assert_eq!(entry.format, "gp5");
        let record = entry.outcome.expect("readable");
        assert!(!record.title.is_empty());
        assert!(record.measure_count > 0);
        assert_eq!(record.tracks.len(), 5);
        let melody = &record.tracks[2];
        assert_eq!(melody.name, "Melody");
        assert_eq!(melody.has_lyrics, Some(true));
        let drums = &record.tracks[4];
        assert!(drums.is_percussion);
        assert_eq!(
            (drums.instrument.as_str(), drums.family.as_str()),
            ("Drums", "Drums")
        );
        let rhythm = &record.tracks[0];
        assert!(rhythm.has_tab);
        assert_eq!(rhythm.family, "Guitar");
        assert_eq!(rhythm.tuning_name.as_deref(), Some("Standard"));
        assert_eq!(record.tracks[3].family, "Bass");
        assert!(record.fingerprint.note_hist.iter().any(|count| *count > 0));
    }

    #[test]
    fn an_unreadable_file_keeps_its_error() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("broken.gp5");
        std::fs::write(&path, b"not a guitar pro file")?;
        let entry = build_entry(Candidate::stat(&path)?);
        assert_eq!(entry.format, "gp5");
        // The parser's own message (the path is the row's key).
        let error = entry.outcome.expect_err("unreadable");
        assert!(error.contains("EOF"), "{error}");
        Ok(())
    }

    #[test]
    fn a_file_over_the_track_limit_keeps_its_error() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("wide.gp5");
        let mut song =
            crate::service::score_file::load_file_from_disk(&fixture("Demo v5.gp5").path)?.song;
        let track = song.tracks[0].clone();
        song.tracks = vec![track; 256];
        std::fs::write(&path, song.write((5, 1, 0), None)?)?;
        let error = build_entry(Candidate::stat(&path)?)
            .outcome
            .expect_err("too many tracks");
        assert!(error.contains("256 tracks"), "{error}");
        Ok(())
    }

    #[test]
    fn empty_texts_become_none() {
        assert_eq!(non_empty(Some("  ")), None);
        assert_eq!(non_empty(None), None);
        assert_eq!(non_empty(Some(" Queen ")), Some("Queen".to_owned()));
    }
}
