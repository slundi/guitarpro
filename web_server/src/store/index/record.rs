//! What the index stores about a file: what it is on disk, its metadata,
//! the 10.1 indicators of each track and its duplicate-scan fingerprint —
//! or why it couldn't be read. Reading a file into these is
//! `service::index::record`; finding the files is `service::index::walk`.

use std::path::PathBuf;

use serde::Serialize;

use super::melody::Melody;
use crate::store::fingerprint::Fingerprint;

/// A score file found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub path: PathBuf,
    pub size: u64,
    /// Nanoseconds since the Unix epoch (0 when unknown).
    pub mtime: i64,
}

impl Candidate {
    /// The path as stored: `None` for one that isn't UTF-8 (it couldn't be
    /// sent back to open it).
    pub fn path_text(&self) -> Option<&str> {
        self.path.to_str()
    }
}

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
    /// What a search by notes looks in; written, never read back.
    #[serde(skip)]
    pub melody: Option<Melody>,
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
