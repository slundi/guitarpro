use std::fs;
use std::io::Read;
use std::path::Path;

use guitarpro::Song;
use guitarpro::convert::abc::{abc_tune, decode, is_abc, to_legacy_song, tune_count};
use guitarpro::convert::legacy::loaded_score_to_legacy_song;
use guitarpro::convert::mscz::mscx_to_loaded_score;
use guitarpro::io::mscz::read_mscz_bytes;
use guitarpro::model::optimized::LoadedScore;

/// Maximum accepted size for legacy Guitar Pro binaries and GPX/GP containers.
const MAX_LEGACY_FILE_SIZE: usize = 16 * 1024 * 1024;
/// Maximum accepted size for MSCZ archives (larger than GP because MuseScore
/// bundles thumbnails and soundfont overrides).
const MAX_MSCZ_FILE_SIZE: usize = 32 * 1024 * 1024;

/// ZIP local-file-header magic (`PK\x03\x04`). MSCZ and `.gp` (GP7+) share
/// this signature — the container manifest disambiguates.
const ZIP_MAGIC: &[u8; 4] = b"PK\x03\x04";

/// Which tune of an ABC file is read, and how.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct AbcChoice {
    /// 1-based; `None`: the first.
    pub tune: Option<usize>,
    /// Refuse a tune read with a warning.
    pub strict: bool,
}

/// Whether the file is ABC: by its extension, else by its first field.
pub(crate) fn is_abc_file(path_str: &str) -> bool {
    let extension = Path::new(path_str).extension().and_then(|e| e.to_str());
    match extension {
        Some(extension) if extension.eq_ignore_ascii_case("abc") => true,
        // Only the start of the file is looked at.
        _ => {
            let mut start = Vec::new();
            fs::File::open(path_str)
                .and_then(|file| file.take(4096).read_to_end(&mut start))
                .is_ok_and(|_| is_abc(&start))
        }
    }
}

/// One tune of an ABC file, warning of what reading it skipped or guessed.
/// The score is the one read; the song is made of it.
pub(crate) fn load_abc(path_str: &str, choice: AbcChoice) -> anyhow::Result<(Song, LoadedScore)> {
    let size = fs::metadata(path_str)
        .map_err(|e| anyhow::anyhow!("cannot read '{path_str}': {e}"))?
        .len();
    if size > MAX_LEGACY_FILE_SIZE as u64 {
        anyhow::bail!("File is too large (> 16 MB)");
    }
    let data = fs::read(path_str)?;
    let (text, decoding) = decode(&data);
    let count = tune_count(&text);
    if choice.tune.is_none() && count > 1 {
        eprintln!("note: {path_str} holds {count} tunes, reading the first (--tune N)");
    }
    let index = match choice.tune {
        Some(0) => anyhow::bail!("tunes are numbered from 1"),
        Some(number) => number - 1,
        None => 0,
    };
    let mut tune =
        abc_tune(&text, index).map_err(|e| anyhow::anyhow!("cannot read ABC '{path_str}': {e}"))?;
    tune.warnings.splice(0..0, decoding);
    for warning in &tune.warnings {
        eprintln!("warning: {path_str}: {warning}");
    }
    if choice.strict && !tune.warnings.is_empty() {
        anyhow::bail!("{} warning(s), and --strict was given", tune.warnings.len());
    }
    let song = to_legacy_song(&mut tune.score);
    Ok((song, tune.score))
}

/// Load a Guitar Pro, MuseScore or ABC file from disk and return the parsed
/// `Song` and the detected format string (e.g. `"GP5"`, `"GPX"`, `"MSCZ"`).
///
/// MSCZ archives are converted through `LoadedScore` → `Song` so downstream
/// CLI commands (info, repeats, form, fingering, extract, duplicates) can
/// consume them without needing a separate MSCZ code path.
pub fn load_song(path_str: &str) -> anyhow::Result<(Song, String)> {
    let (song, format, _) = load_song_and_score(path_str)?;
    Ok((song, format))
}

/// [`load_song`], plus the `LoadedScore` an MSCZ or ABC file was read into:
/// its timeline keeps the endings, texts and repeat counts the `Song`
/// loses. `None` for a Guitar Pro file, whose `Song` is the one it was
/// read into.
pub fn load_song_and_score(path_str: &str) -> anyhow::Result<(Song, String, Option<LoadedScore>)> {
    let path = Path::new(path_str);
    if !path.exists() {
        anyhow::bail!("File '{}' not found", path_str);
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_uppercase())
        .unwrap_or_else(|| "UNKNOWN".to_string());

    let size = fs::metadata(path_str)
        .map(|m| m.len() as usize)
        .unwrap_or(0);

    if is_abc_file(path_str) {
        let (song, score) = load_abc(path_str, AbcChoice::default())?;
        return Ok((song, "ABC".into(), Some(score)));
    }

    // MSCZ archives are handled first so their larger size budget applies.
    let looks_like_mscz = ext == "MSCZ" || (looks_like_zip(path_str) && is_mscz_archive(path_str)?);
    if looks_like_mscz {
        if size > MAX_MSCZ_FILE_SIZE {
            anyhow::bail!("MSCZ file is too large (> 32 MB)");
        }
        let data = fs::read(path_str)?;
        let file = read_mscz_bytes(&data)
            .map_err(|e| anyhow::anyhow!("cannot read MSCZ '{}': {}", path_str, e))?;
        // Read-only commands don't warn of import losses (the converting
        // ones, which write what was kept, do: see `load_as_song`).
        let outcome = mscx_to_loaded_score(&file.mscx);
        let song = loaded_score_to_legacy_song(&outcome.score);
        return Ok((song, "MSCZ".into(), Some(outcome.score)));
    }

    if size > MAX_LEGACY_FILE_SIZE {
        anyhow::bail!("File is too large (> 16 MB)");
    }

    let mut file = fs::File::open(path_str)?;
    let mut data = Vec::with_capacity(size);
    file.read_to_end(&mut data)?;

    // Prefer the format encoded in the file itself over the on-disk extension:
    // real-world dumps often carry the wrong extension (e.g. a v5.10 file named
    // `.gp3`), and the extension-only path fails hard with confusing offsets.
    let detected = detect_legacy_version(&data);

    let mut song = Song::default();
    let format_label: String = match (detected, ext.as_str()) {
        (Some(v), _) => {
            match v {
                // Guitar Pro 1/2 share enough of the GP3 layout that the
                // GP3 reader loads them (best-effort — some features are
                // silently dropped).
                (1 | 2, _, _) | (3, _, _) => song.read_gp3(&data)?,
                (4, _, _) => song.read_gp4(&data)?,
                (5, _, _) => song.read_gp5(&data)?,
                _ => anyhow::bail!("Unsupported Guitar Pro version v{}.{}.{}", v.0, v.1, v.2),
            };
            format!("GP{}", v.0.max(3))
        }
        (None, "GP") => {
            song.read_gp(&data)?;
            "GP".into()
        }
        (None, "GPX") => {
            song.read_gpx(&data)?;
            "GPX".into()
        }
        (None, "GP3" | "GP4" | "GP5") => {
            anyhow::bail!(
                "File extension is .{}, but content is not a legacy Guitar Pro file (missing 'FICHIER GUITAR PRO' header)",
                ext.to_lowercase()
            );
        }
        _ => anyhow::bail!(
            "Unsupported format '{}'. Supported extensions: .gp3, .gp4, .gp5, .gp, .gpx, .mscz, .abc",
            ext
        ),
    };

    Ok((song, format_label, None))
}

/// Peek the first four bytes to check for the ZIP magic. Returns `false` on
/// short files or read errors (the caller then falls back to extension).
fn looks_like_zip(path_str: &str) -> bool {
    let mut buffer = [0u8; 4];
    match fs::File::open(path_str).and_then(|mut file| file.read_exact(&mut buffer)) {
        Ok(_) => &buffer == ZIP_MAGIC,
        Err(_) => false,
    }
}

/// Distinguish MSCZ from `.gp` (both are ZIPs) by checking whether the archive
/// contains the OPC-style `META-INF/container.xml` manifest that MuseScore
/// writes but Guitar Pro does not. Short-circuits on IO errors: returns `false`
/// so the caller can proceed with the legacy path detection.
fn is_mscz_archive(path_str: &str) -> anyhow::Result<bool> {
    let data = fs::read(path_str)?;
    let cursor = std::io::Cursor::new(data);
    let mut zip = match zip::ZipArchive::new(cursor) {
        Ok(archive) => archive,
        Err(_) => return Ok(false),
    };
    Ok(zip.by_name("META-INF/container.xml").is_ok())
}

/// Peek at the header to identify the actual legacy version. Returns the
/// `(major, minor, patch)` tuple parsed from the "FICHIER GUITAR PRO vX.YZ"
/// magic string, or `None` if the header is absent (e.g. GP6/7 container or
/// non-Guitar-Pro content).
fn detect_legacy_version(data: &[u8]) -> Option<(u8, u8, u8)> {
    // Legacy header: 1 length byte (0x18 = 24) followed by
    // "FICHIER GUITAR PRO vX.YZ" (24 ASCII bytes).
    if data.len() < 30 || data[0] != 0x18 {
        return None;
    }
    let header = std::str::from_utf8(&data[1..25]).ok()?;
    let magic = "FICHIER GUITAR PRO v";
    let ver = header.strip_prefix(magic)?; // e.g. "3.00", "5.10"
    let mut parts = ver.split('.');
    let major: u8 = parts.next()?.parse().ok()?;
    let minor_raw = parts.next()?;
    // Minor is stored as two ASCII digits ("00", "10", "20", …) where the
    // second digit is the "patch". Split to match `Song::version.number`.
    if minor_raw.len() < 2 {
        return None;
    }
    let minor: u8 = minor_raw[..1].parse().ok()?;
    let patch: u8 = minor_raw[1..2].parse().ok()?;
    Some((major, minor, patch))
}

/// Warns of what an import read but did not keep.
pub(crate) fn warn_import_losses(report: &guitarpro::convert::mscz::LossReport) {
    for (feature, count) in report.iter() {
        eprintln!("warning: not imported: {feature} ×{count}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_header(version: &str) -> Vec<u8> {
        let mut out = vec![0x18];
        let body = format!("FICHIER GUITAR PRO v{version}");
        assert_eq!(body.len(), 24, "header must be exactly 24 bytes");
        out.extend_from_slice(body.as_bytes());
        // Pad so `data.len() >= 30`.
        out.extend_from_slice(&[0; 8]);
        out
    }

    #[test]
    fn detects_gp3_header() {
        assert_eq!(detect_legacy_version(&make_header("3.00")), Some((3, 0, 0)));
    }

    #[test]
    fn detects_gp5_header() {
        assert_eq!(detect_legacy_version(&make_header("5.10")), Some((5, 1, 0)));
    }

    #[test]
    fn rejects_non_gp_header() {
        // Ghost/HTML content — should not falsely register as GP.
        let html = b"                <DIV class=Section1>";
        assert_eq!(detect_legacy_version(html), None);
    }

    #[test]
    fn rejects_gp7_zip_container() {
        // .gp files start with the ZIP local-header signature "PK\x03\x04".
        let zip = b"PK\x03\x04\x14\x00\x00\x00\x08\x00\xEE\x8E\xEA\\";
        assert_eq!(detect_legacy_version(zip), None);
    }

    #[test]
    fn detects_gp5_when_extension_is_gp3() {
        // A representative user-supplied file that is v5.10 despite the .gp3
        // extension. The loader should pick up the true version from the
        // header magic rather than trust the extension.
        let path = "../test/edge_cases/gp5_mislabelled_as_gp3.gp3";
        if !std::path::Path::new(path).exists() {
            // Fixture only lives in the workspace; skip on external builds.
            return;
        }
        let data = std::fs::read(path).unwrap();
        assert!(matches!(detect_legacy_version(&data), Some((5, _, _))));
    }

    #[test]
    fn abc_is_told_by_extension_or_first_field() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let named = folder.path().join("tune.txt");
        std::fs::write(&named, "% c\nX:1\nK:C\nC|]\n").expect("written");
        assert!(is_abc_file(&named.to_string_lossy()));
        std::fs::write(&named, "X marks the spot\n").expect("written");
        assert!(!is_abc_file(&named.to_string_lossy()));
        assert!(is_abc_file("missing.ABC"));
    }

    #[test]
    fn strict_and_the_tune_number_are_applied() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("two.abc");
        std::fs::write(&path, "X:1\nT:One\nK:C\nC #|]\n\nX:2\nT:Two\nK:C\nD|]\n").expect("written");
        let path = path.to_string_lossy();
        let choice = |tune, strict| AbcChoice { tune, strict };
        let name = |choice| load_abc(&path, choice).map(|(song, _)| song.name);
        assert_eq!(name(choice(None, false)).expect("read"), "One");
        assert_eq!(name(choice(Some(2), true)).expect("read"), "Two");
        assert!(name(choice(Some(1), true)).is_err());
        assert!(name(choice(Some(0), false)).is_err());
        assert!(name(choice(Some(3), false)).is_err());
    }
}
