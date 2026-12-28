//! What the index stores about a file: what it is on disk, its metadata,
//! the 10.1 indicators of each track and its duplicate-scan fingerprint —
//! or why it couldn't be read. Reading a file into these is
//! `service::index::record`; finding the files is `service::index::walk`.

use std::path::PathBuf;

use bytes::Bytes;

use serde::Serialize;

use super::effort::TrackEffort;
use super::melody::Melody;
use crate::store::fingerprint::Fingerprint;
use guitarpro::analysis::bars::BarShape;

/// A score file found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub path: PathBuf,
    pub size: u64,
    /// Nanoseconds since the Unix epoch (0 when unknown).
    pub mtime: i64,
    /// Of a tune among others in its file: its text, read once.
    pub tune_text: Option<Bytes>,
}

impl Candidate {
    /// The path as stored: `None` for one that isn't UTF-8 (it couldn't be
    /// sent back to open it).
    pub fn path_text(&self) -> Option<&str> {
        self.path.to_str()
    }
}

/// How a track is played, as shares (0–1): of its played beats, those that
/// are single notes, chords (3+ notes struck together) and arpeggios; of its
/// played bars, those with a thumb bass under higher notes. The client
/// decides from which share an indicator shows.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct PlayingStyle {
    pub single: f32,
    pub chords: f32,
    pub arpeggios: f32,
    pub thumb_bass: f32,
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
    /// Neighbouring strings its notes are on (see
    /// `track_info::NoteSpan`); `None` without tab or without a note.
    pub strings_used: Option<u8>,
    /// Its lowest and highest notes (MIDI); `None` for drums and tracks
    /// without a note.
    pub pitch_low: Option<u8>,
    pub pitch_high: Option<u8>,
    /// `None` for drums and tracks without a note.
    pub style: Option<PlayingStyle>,
    /// The fretting-hand effort (19.3): guitar and bass tracks with a
    /// note only.
    pub effort: Option<TrackEffort>,
    /// What a search by notes looks in; written, never read back.
    #[serde(skip)]
    pub melody: Option<Melody>,
    /// Its notation (`guitarpro::analysis::notation`), for the duplicates.
    #[serde(skip)]
    pub notation: TrackNotation,
    /// Each bar's shape (`guitarpro::analysis::bars`), for the search by
    /// exact bars; empty for drums and tracks without notes.
    #[serde(skip)]
    pub bars: Vec<BarShape>,
}

/// A track's notation fingerprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrackNotation {
    pub hash: u64,
    /// Whether anything is written on it (an empty track doesn't count).
    pub written: bool,
}

/// What the duplicate view compares a file by, besides its tracks'
/// notation: the whole score's, and what tells copies of it apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileNotation {
    /// `guitarpro::analysis::notation::NOTATION_HASH_VERSION` it was made
    /// with: another one is made again by the next run.
    pub version: u32,
    /// The timeline and the written tracks, whatever their order.
    pub score_hash: u64,
    /// Time and key signatures, tempo, markers, repeats.
    pub timeline_hash: u64,
    /// The file's bytes: copies with the same are the same file.
    pub bytes_hash: u64,
    /// Each track's mixer settings (instrument, volume, pan, effects, mute,
    /// solo), whatever the track order.
    pub mixer_hash: u64,
    pub tab_writer: Option<String>,
    /// Notice, comments and instructions, where credits and ads go.
    pub notes_text: Option<String>,
}

/// A readable file.
#[derive(Debug, Clone, PartialEq)]
pub struct FileRecord {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub author: Option<String>,
    /// The song's year, when its metadata has one.
    pub year: Option<u16>,
    pub tempo: f32,
    pub measure_count: u16,
    pub tracks: Vec<TrackRecord>,
    pub fingerprint: Fingerprint,
    pub notation: FileNotation,
    /// The moodbar's (energy, register) bytes (see
    /// `guitarpro::analysis::mood`); empty when nothing plays.
    pub mood: Vec<u8>,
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
