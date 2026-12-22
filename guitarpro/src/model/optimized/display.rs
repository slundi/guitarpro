use serde::{Deserialize, Serialize};

use crate::model::optimized::{
    FileHeader,
    global::{MeasureIndex, TrackId},
};

/// User display hints. Since the musical structure will be on a dedicated file, we are storing user display
/// preferences in another file. Example:
/// * music file: `some_song.msor`
/// * user display hints: `some_song.msorlayout`
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LayoutFile {
    pub header: FileHeader,
    /// Song file hash to detect desync. If the hash is different, we can warn the user that the layout may be
    /// deprecated.
    pub song_checksum: u32,
    pub hints: Vec<DisplayHint>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DisplayHint {
    pub measure_index: MeasureIndex,
    pub track_id: Option<TrackId>, // None = global
    pub kind: DisplayHintKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum DisplayHintKind {
    /// A new system starts at this bar.
    SystemBreak,
    /// A new page (and system) starts at this bar.
    PageBreak,
    StaffSpacing(f32),
    HideStaff,
    ZoomLevel(f32),
    TrackHeight(u16),
}

/// The magic bytes of a `.msorlayout` file ("MSOR layout").
pub const LAYOUT_MAGIC: [u8; 4] = *b"MSOL";
/// The `.msorlayout` format version this library writes and reads.
pub const LAYOUT_VERSION: u16 = 1;

/// What can go wrong reading a `.msorlayout` file.
#[derive(Debug, thiserror::Error)]
pub enum LayoutFileError {
    #[error("not a layout file (its magic bytes are {0:?})")]
    Magic([u8; 4]),
    #[error("layout file version {0} isn't this library's ({LAYOUT_VERSION})")]
    Version(u16),
    #[error("cannot decode the layout file: {0}")]
    Decode(#[from] postcard::Error),
}

impl LayoutFile {
    /// A layout file holding `hints`, for the song whose file bytes have
    /// `song_checksum` ([`layout_checksum`]; 0 when unknown).
    pub fn new(song_checksum: u32, hints: Vec<DisplayHint>) -> Self {
        LayoutFile {
            header: FileHeader {
                magic: LAYOUT_MAGIC,
                version: LAYOUT_VERSION,
                flags: 0,
            },
            song_checksum,
            hints,
        }
    }

    /// Adds a score-wide break of `kind` before the bar `measure` (0-based).
    pub fn add_break(&mut self, measure: u16, kind: DisplayHintKind) {
        self.hints.push(DisplayHint {
            measure_index: MeasureIndex(measure),
            track_id: None,
            kind,
        });
    }

    /// The file's bytes (Postcard).
    pub fn to_bytes(&self) -> Result<Vec<u8>, LayoutFileError> {
        Ok(postcard::to_stdvec(self)?)
    }

    /// Reads a `.msorlayout` file's bytes, checking its magic and version.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, LayoutFileError> {
        let header: FileHeader = postcard::take_from_bytes(bytes)?.0;
        if header.magic != LAYOUT_MAGIC {
            return Err(LayoutFileError::Magic(header.magic));
        }
        if header.version != LAYOUT_VERSION {
            return Err(LayoutFileError::Version(header.version));
        }
        Ok(postcard::from_bytes(bytes)?)
    }

    /// Whether the layout was made for the song file with these bytes (a
    /// checksum of 0 matches any).
    pub fn matches_song(&self, song_bytes: &[u8]) -> bool {
        self.song_checksum == 0 || self.song_checksum == layout_checksum(song_bytes)
    }
}

/// The checksum a layout file keeps of its song file's bytes (the low 32
/// bits of their XXH3-64, never 0).
pub fn layout_checksum(song_bytes: &[u8]) -> u32 {
    let hash = twox_hash::XxHash3_64::oneshot(song_bytes);
    match (hash & u64::from(u32::MAX)) as u32 {
        0 => 1,
        low => low,
    }
}

// ---------------------------------------------------------------------------
// Score-level rendering defaults (part of the canonical score, not user hints)
// ---------------------------------------------------------------------------

/// Canonical rendering defaults embedded in the score file.
///
/// These express the engraver's intent (page size, fonts, line widths).
/// User overrides live in [`LayoutFile`].
#[derive(Serialize, Deserialize, Debug)]
pub struct ScoreDefaults {
    /// Physical page dimensions and margins.
    pub page_layout: Option<PageLayout>,
    /// Conversion factor between staff-space tenths and real-world millimetres.
    pub scaling: Option<Scaling>,
    pub music_font: Option<FontDef>,
    pub word_font: Option<FontDef>,
    pub lyric_font: Option<FontDef>,
    /// BCP 47 language tag for lyric text (e.g. `"en"`, `"fr"`).
    pub lyric_language: Option<String>,
    pub appearance: Option<Appearance>,
}

/// Mapping between staff-space tenths and real-world millimetres.
///
/// All distance values in `PageLayout` and `Appearance` are in tenths.
/// To convert: `mm = tenths_value * (millimeters / tenths)`.
#[derive(Serialize, Deserialize, Copy, Clone, Debug)]
pub struct Scaling {
    /// Real-world size of `tenths` staff-space units, in millimetres.
    pub millimeters: f32,
    pub tenths: f32,
}

/// Page size and margins. The values are in tenths of a staff space, as
/// MusicXML gives them (see [`Scaling`]), despite the `_mm` field names.
#[derive(Serialize, Deserialize, Copy, Clone, Debug)]
pub struct PageLayout {
    pub width_mm: f32,
    pub height_mm: f32,
    pub margin_top: f32,
    pub margin_bottom: f32,
    pub margin_left: f32,
    pub margin_right: f32,
}

/// Font family, size, and style.
#[derive(Serialize, Deserialize, Debug)]
pub struct FontDef {
    pub family: Option<String>,
    /// Point size.
    pub size: Option<f32>,
    pub bold: bool,
    pub italic: bool,
}

/// Engraving appearance overrides for line widths, note sizes, and SMuFL glyphs.
#[derive(Serialize, Deserialize, Debug)]
pub struct Appearance {
    /// Named line widths in tenths. Keys match MusicXML `line-width` type values:
    /// `"beam"`, `"staff"`, `"stem"`, `"bar"`, `"leger"`, `"slur middle"`, etc.
    pub line_widths: Vec<(String, f32)>,
    /// Named note-size percentages relative to the normal note head (100.0 = normal).
    /// Keys: `"cue"`, `"grace"`, `"grace-cue"`.
    pub note_sizes: Vec<(String, f32)>,
    /// SMuFL glyph overrides: `(glyph-type, smufl-glyph-name)`.
    /// E.g. `("g-clef", "gClefSmall")`.
    pub smufl_overrides: Vec<(String, String)>,
}
