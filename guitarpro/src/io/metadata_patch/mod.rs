//! Read and change a score file's metadata (title, artist, album…) in place.
//!
//! A patch replaces only the bytes that hold the metadata and copies
//! everything else unchanged, so what the crate's model doesn't carry (GP7
//! layout and assets, MuseScore styles, unknown chunks) survives. Parsing a
//! file and writing it back would lose those.
//!
//! | Format   | Where the metadata lives                                     |
//! | -------- | ------------------------------------------------------------ |
//! | GP3/4/5  | the info block after the version string, re-encoded         |
//! | GP (7+)  | `<Score>` children of `Content/score.gpif` in the ZIP        |
//! | GPX (6)  | `<Score>` children of `score.gpif` in the BCFZ container     |
//! | MSCZ     | `<metaTag>`s of the `.mscx` files, and first-page texts      |
//!
//! A patch that changes nothing returns the input bytes unchanged.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

mod archive;
mod gpif;
mod legacy;
mod mscx;
mod text;

/// A metadata field a score file may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetadataField {
    Title,
    Subtitle,
    Artist,
    Album,
    /// Music by (composer). GP3/GP4 have a single "words & music" field,
    /// stored as this one.
    Music,
    /// Words by (lyricist).
    Words,
    Copyright,
    /// Tab by.
    Tabber,
    Instructions,
    /// Free text; several lines are joined with `\n`.
    Notice,
}

impl MetadataField {
    /// Every field, in display order.
    pub const ALL: [MetadataField; 10] = [
        MetadataField::Title,
        MetadataField::Subtitle,
        MetadataField::Artist,
        MetadataField::Album,
        MetadataField::Music,
        MetadataField::Words,
        MetadataField::Copyright,
        MetadataField::Tabber,
        MetadataField::Instructions,
        MetadataField::Notice,
    ];

    /// The field's name, as serialized.
    pub fn name(self) -> &'static str {
        match self {
            MetadataField::Title => "title",
            MetadataField::Subtitle => "subtitle",
            MetadataField::Artist => "artist",
            MetadataField::Album => "album",
            MetadataField::Music => "music",
            MetadataField::Words => "words",
            MetadataField::Copyright => "copyright",
            MetadataField::Tabber => "tabber",
            MetadataField::Instructions => "instructions",
            MetadataField::Notice => "notice",
        }
    }
}

impl fmt::Display for MetadataField {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// A score file format whose metadata can be patched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PatchFormat {
    Gp3,
    Gp4,
    Gp5,
    Gpx,
    Gp,
    Mscz,
}

const LEGACY_FIELDS: [MetadataField; 9] = [
    MetadataField::Title,
    MetadataField::Subtitle,
    MetadataField::Artist,
    MetadataField::Album,
    MetadataField::Music,
    MetadataField::Copyright,
    MetadataField::Tabber,
    MetadataField::Instructions,
    MetadataField::Notice,
];

const MSCZ_FIELDS: [MetadataField; 7] = [
    MetadataField::Title,
    MetadataField::Subtitle,
    MetadataField::Artist,
    MetadataField::Album,
    MetadataField::Music,
    MetadataField::Words,
    MetadataField::Copyright,
];

impl PatchFormat {
    /// The format of a file extension (any case, without the dot).
    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "gp3" => Some(PatchFormat::Gp3),
            "gp4" => Some(PatchFormat::Gp4),
            "gp5" => Some(PatchFormat::Gp5),
            "gpx" => Some(PatchFormat::Gpx),
            "gp" => Some(PatchFormat::Gp),
            "mscz" => Some(PatchFormat::Mscz),
            _ => None,
        }
    }

    /// The format's name for messages ("GP5", "MSCZ").
    pub fn label(self) -> &'static str {
        match self {
            PatchFormat::Gp3 => "GP3",
            PatchFormat::Gp4 => "GP4",
            PatchFormat::Gp5 => "GP5",
            PatchFormat::Gpx => "GPX",
            PatchFormat::Gp => "GP",
            PatchFormat::Mscz => "MSCZ",
        }
    }

    /// The fields this format can store, in display order.
    pub fn supported_fields(self) -> &'static [MetadataField] {
        match self {
            PatchFormat::Gp3 | PatchFormat::Gp4 => &LEGACY_FIELDS,
            PatchFormat::Gp5 | PatchFormat::Gpx | PatchFormat::Gp => &MetadataField::ALL,
            PatchFormat::Mscz => &MSCZ_FIELDS,
        }
    }

    pub fn supports(self, field: MetadataField) -> bool {
        self.supported_fields().contains(&field)
    }
}

impl fmt::Display for PatchFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.label())
    }
}

/// Field values: what a file holds ([`read_metadata`]) or what to set
/// ([`patch_metadata`], only the fields to change).
pub type MetadataValues = BTreeMap<MetadataField, String>;

/// Why metadata couldn't be read or patched.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum MetadataError {
    #[error("{format} files have no {field} field")]
    UnsupportedField {
        format: PatchFormat,
        field: MetadataField,
    },

    #[error("{format} files can't store the character '{character}' ({field})")]
    UnencodableCharacter {
        format: PatchFormat,
        field: MetadataField,
        character: char,
    },

    #[error("the {field} is too long for {format} files ({length} bytes, at most {max})")]
    TooLong {
        format: PatchFormat,
        field: MetadataField,
        length: usize,
        max: usize,
    },

    #[error("not a valid {format} file: {detail}")]
    Malformed { format: PatchFormat, detail: String },
}

impl MetadataError {
    fn malformed(format: PatchFormat, detail: impl Into<String>) -> Self {
        MetadataError::Malformed {
            format,
            detail: detail.into(),
        }
    }
}

/// The metadata `data` holds, for every field its format supports (empty
/// strings for fields left blank).
///
/// For GP3/GP4/GP5 the version string inside the file decides the layout, so
/// a GP4 file named `.gp5` reads as GP4.
pub fn read_metadata(format: PatchFormat, data: &[u8]) -> Result<MetadataValues, MetadataError> {
    match format {
        PatchFormat::Gp3 | PatchFormat::Gp4 | PatchFormat::Gp5 => legacy::read(format, data),
        PatchFormat::Gp => gpif::read_gp(data),
        PatchFormat::Gpx => gpif::read_gpx(data),
        PatchFormat::Mscz => mscx::read_mscz(data),
    }
}

/// `data` with the fields in `changes` set; the rest of the file unchanged.
///
/// Refuses a field the format can't store
/// ([`MetadataError::UnsupportedField`]), a value the format can't encode,
/// and a file it can't find the metadata in. Returns the input bytes when
/// every value is already the one asked for.
pub fn patch_metadata(
    format: PatchFormat,
    data: &[u8],
    changes: &MetadataValues,
) -> Result<Vec<u8>, MetadataError> {
    if let Some(&field) = changes.keys().find(|field| !format.supports(**field)) {
        return Err(MetadataError::UnsupportedField { format, field });
    }
    let patched = match format {
        PatchFormat::Gp3 | PatchFormat::Gp4 | PatchFormat::Gp5 => {
            legacy::patch(format, data, changes)?
        }
        PatchFormat::Gp => gpif::patch_gp(data, changes)?,
        PatchFormat::Gpx => gpif::patch_gpx(data, changes)?,
        PatchFormat::Mscz => mscx::patch_mscz(data, changes)?,
    };
    Ok(patched.unwrap_or_else(|| data.to_vec()))
}
