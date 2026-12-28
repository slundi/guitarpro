//! Reads a score from its bytes, whatever its format, told by its content
//! (not by a file name): for callers that only have the bytes, like the
//! renderer's WebAssembly module.

use std::io::Cursor;

use crate::convert::abc::{is_abc, read_abc_tune};
use crate::convert::mscz::mscx_to_loaded_score;
use crate::convert::optimized::legacy::legacy_song_to_loaded_score;
use crate::error::{GpError, GpResult};
use crate::io::mscz::read_mscz_bytes;
use crate::model::legacy::song::Song;
use crate::model::optimized::LoadedScore;

/// A score file format, as told by [`detect_format`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ScoreFormat {
    /// Guitar Pro 1–3 (`.gp3` and older, read by the GP3 reader).
    Gp3,
    Gp4,
    Gp5,
    /// Guitar Pro 6 (`.gpx`, a BCFZ/BCFS container).
    Gpx,
    /// Guitar Pro 7+ (`.gp`, a ZIP without MuseScore's manifest).
    Gp,
    /// MuseScore 4 (`.mscz`, a ZIP with `META-INF/container.xml`).
    Mscz,
    /// ABC notation (`.abc`, text whose first field is `X:`): its first tune.
    Abc,
}

const ZIP_MAGIC: &[u8; 4] = b"PK\x03\x04";
const LEGACY_MAGIC: &str = "FICHIER GUITAR PRO v";

/// The format of a score file's bytes, or `None` when it is none of
/// [`ScoreFormat`].
pub fn detect_format(data: &[u8]) -> Option<ScoreFormat> {
    if is_abc(data) {
        return Some(ScoreFormat::Abc);
    }
    if let Some(major) = legacy_major_version(data) {
        return match major {
            1..=3 => Some(ScoreFormat::Gp3),
            4 => Some(ScoreFormat::Gp4),
            5 => Some(ScoreFormat::Gp5),
            _ => None,
        };
    }
    if data.starts_with(b"BCFZ") || data.starts_with(b"BCFS") {
        return Some(ScoreFormat::Gpx);
    }
    if data.starts_with(ZIP_MAGIC) {
        let mut archive = zip::ZipArchive::new(Cursor::new(data)).ok()?;
        let is_mscz = archive.by_name("META-INF/container.xml").is_ok();
        return Some(if is_mscz {
            ScoreFormat::Mscz
        } else {
            ScoreFormat::Gp
        });
    }
    None
}

/// The major version in a legacy Guitar Pro header: a length byte (24),
/// then `FICHIER GUITAR PRO vX.YZ`.
fn legacy_major_version(data: &[u8]) -> Option<u8> {
    let header = data.get(1..25)?;
    if data.first() != Some(&0x18) {
        return None;
    }
    let version = std::str::from_utf8(header)
        .ok()?
        .strip_prefix(LEGACY_MAGIC)?;
    version.split('.').next()?.parse().ok()
}

/// Reads a score of any [`ScoreFormat`] from its bytes.
pub fn read_score_bytes(data: &[u8]) -> GpResult<(LoadedScore, ScoreFormat)> {
    let format = detect_format(data).ok_or_else(|| {
        GpError::FormatError(
            "not a score file this library reads (.gp3/.gp4/.gp5/.gpx/.gp/.mscz/.abc)".to_string(),
        )
    })?;
    if format == ScoreFormat::Abc {
        let tune =
            read_abc_tune(data, 0).map_err(|error| GpError::FormatError(error.to_string()))?;
        return Ok((tune.score, format));
    }
    if format == ScoreFormat::Mscz {
        let file = read_mscz_bytes(data)?;
        return Ok((mscx_to_loaded_score(&file.mscx).score, format));
    }
    let mut song = Song::default();
    match format {
        ScoreFormat::Gp3 => song.read_gp3(data)?,
        ScoreFormat::Gp4 => song.read_gp4(data)?,
        ScoreFormat::Gp5 => song.read_gp5(data)?,
        ScoreFormat::Gpx => song.read_gpx(data)?,
        ScoreFormat::Gp | ScoreFormat::Mscz | ScoreFormat::Abc => song.read_gp(data)?,
    }
    Ok((legacy_song_to_loaded_score(&song), format))
}
