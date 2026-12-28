//! Score files: reading and parsing them into a [`LoadedFile`], and writing
//! a song back out. Shared by the API, the CLI preload, the library index
//! and favorites. CPU-heavy: call from blocking code.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bytes::Bytes;
use guitarpro::Song;
use guitarpro::audio::midi_export::{MidiExportError, MidiExportOptions, score_to_midi};
use guitarpro::convert::abc::{abc_tunes, read_abc_tune, to_legacy_song};
use guitarpro::convert::legacy::loaded_score_to_legacy_song;
use guitarpro::convert::lilypond::score_to_lilypond;
use guitarpro::convert::mscz::{loaded_score_to_mscx, mscx_to_loaded_score};
use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::io::mscz::{read_mscz_bytes, write_mscz};
use guitarpro::model::mscz::{MsczArchive, MsczEntry, MsczFile};
use guitarpro::model::optimized::LoadedScore;
use guitarpro::model::optimized::global::Score;
use renderer::{RenderOptions, SmuflFont, render_pdf};
use serde::Deserialize;

use crate::service::error::ServiceError;
use crate::service::tune_path;

/// Legacy per-file cap for GP3/GP4/GP5/GP/GPX inputs.
pub const MAX_FILE_SIZE: usize = 16 * 1024 * 1024; // 16 MB
/// MSCZ archives bundle thumbnails and (optionally) soundfont overrides, so
/// they need a larger cap than GP inputs.
pub const MAX_MSCZ_FILE_SIZE: usize = 32 * 1024 * 1024; // 32 MB
pub const SUPPORTED_EXTENSIONS: &[&str] = &["gp3", "gp4", "gp5", "gp", "gpx", "mscz", "abc"];
/// In the instructions of the GPX the viewer is given for a score without a
/// tab (ABC): the frontend shows its standard notation only.
pub const NOTATION_ONLY_MARKER: &str = "guitar-io:notation-only";

/// Return the byte cap for a given lowercase extension. Unknown extensions
/// fall back to the smaller [`MAX_FILE_SIZE`] to stay conservative.
pub fn max_size_for(ext: &str) -> usize {
    if ext.eq_ignore_ascii_case("mscz") {
        MAX_MSCZ_FILE_SIZE
    } else {
        MAX_FILE_SIZE
    }
}

/// The lowercase extension of `name` (a path or a file name), when it's a
/// supported score format.
pub fn score_extension(name: impl AsRef<Path>) -> Result<String, ServiceError> {
    let (file, _) = tune_path::split(name.as_ref());
    let ext = file
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    if SUPPORTED_EXTENSIONS.contains(&ext.as_str()) {
        Ok(ext)
    } else {
        Err(ServiceError::UnsupportedFormat(ext))
    }
}

/// Whether `path` has a score extension (any case).
pub fn is_score_file(path: &Path) -> bool {
    score_extension(path).is_ok()
}

/// `size` bytes is within the cap for `.ext`.
pub fn check_size(ext: &str, size: usize) -> Result<(), ServiceError> {
    let max = max_size_for(ext);
    if size > max {
        return Err(ServiceError::TooLarge {
            ext: ext.to_owned(),
            size,
            max,
        });
    }
    Ok(())
}

/// Read the score file at `path`: its extension and its bytes, within the
/// format's size cap.
///
/// Checked before anything is read: it must be a regular file (opening a
/// FIFO or a device could block forever) no larger than the cap (a 4 GB
/// file named `film.mscz` isn't loaded into memory). The read itself stops
/// one byte past the cap, so a file growing after the check can't get
/// through either.
/// Of a tune of a file (`book.abc#3`, see [`tune_path`]), the bytes of
/// that tune alone.
pub fn read_score_file(path: &Path) -> Result<(String, Bytes), ServiceError> {
    let ext = score_extension(path)?;
    let (path, tune) = tune_path::split(path);
    let path = path.as_ref();
    let read_error = |source| ServiceError::Read {
        path: path.to_path_buf(),
        source,
    };

    let metadata = std::fs::metadata(path).map_err(read_error)?;
    if !metadata.is_file() {
        return Err(ServiceError::NotAScore(path.display().to_string()));
    }
    let size = usize::try_from(metadata.len()).unwrap_or(usize::MAX);
    check_size(&ext, size)?;

    let max = max_size_for(&ext);
    let mut bytes = Vec::with_capacity(size);
    std::fs::File::open(path)
        .map_err(read_error)?
        .take(u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(read_error)?;
    check_size(&ext, bytes.len())?;
    if let Some(id) = tune {
        let heads = abc_tunes(&bytes);
        let head = tune_path::find(&heads, id)
            .ok_or_else(|| ServiceError::NotFound(format!("No tune {id} in this file")))?;
        return Ok((ext, Bytes::from(head.text.clone())));
    }
    Ok((ext, Bytes::from(bytes)))
}

/// A parsed score, as held by a session.
pub struct LoadedFile {
    /// The file as uploaded or read (`Bytes`: handing it out is a refcount
    /// bump, not a copy).
    pub bytes: Bytes,
    pub song: Song,
    pub score: LoadedScore,
    pub file_name: String,
    pub ext: String,
    /// The Guitar Pro version the song was read from; `None` for one from
    /// another format (set by whoever builds the session, which knows).
    gp_version: Option<(u8, u8, u8)>,
    /// Preserved MSCZ thumbnail (embedded PNG), if the source was `.mscz`
    /// and the archive contained one. Enables `GET /api/score/:id/thumbnail`
    /// without re-reading the archive.
    pub thumbnail: Option<Bytes>,
    /// Where the file was opened from on disk (canonical); `None` for an
    /// upload. Lets the open score be starred.
    pub source_path: Option<PathBuf>,
    /// Interior-mutable so read-only handlers can refresh it under a shared
    /// read lock instead of taking the global write lock for the whole request.
    last_accessed: Mutex<Instant>,
}

impl LoadedFile {
    pub fn new(
        bytes: impl Into<Bytes>,
        song: Song,
        score: LoadedScore,
        file_name: String,
        ext: String,
        gp_version: Option<(u8, u8, u8)>,
    ) -> Self {
        Self {
            bytes: bytes.into(),
            song,
            score,
            file_name,
            ext,
            gp_version,
            thumbnail: None,
            source_path: None,
            last_accessed: Mutex::new(Instant::now()),
        }
    }

    /// Record where on disk the session's file was opened from.
    #[must_use]
    pub fn with_source_path(mut self, path: PathBuf) -> Self {
        self.source_path = Some(path);
        self
    }

    /// The Guitar Pro version of a song read from a GP file; `None` for
    /// one read from another format (MSCZ).
    pub fn gp_version(&self) -> Option<(u8, u8, u8)> {
        self.gp_version
    }

    /// Construct a session with an embedded thumbnail (MSCZ path).
    #[must_use]
    pub fn with_thumbnail(mut self, thumbnail: Option<Bytes>) -> Self {
        self.thumbnail = thumbnail;
        self
    }

    /// The file name without its extension (for naming exports).
    pub fn stem(&self) -> &str {
        self.file_name
            .rsplit_once('.')
            .map_or(self.file_name.as_str(), |(stem, _)| stem)
    }

    /// Number of tracks; fits a `u8` for any session built by
    /// [`session_from_bytes`] (saturates otherwise).
    pub fn track_count(&self) -> u8 {
        u8::try_from(self.song.tracks.len()).unwrap_or(u8::MAX)
    }

    /// Number of measures; fits a `u16` for any session built by
    /// [`session_from_bytes`] (saturates otherwise).
    pub fn measure_count(&self) -> u16 {
        u16::try_from(self.song.measure_headers.len()).unwrap_or(u16::MAX)
    }

    /// Mark the session as accessed now. Callable through a shared reference.
    pub fn touch(&self) {
        if let Ok(mut guard) = self.last_accessed.lock() {
            *guard = Instant::now();
        }
    }

    /// Time since the last access. A poisoned lock is treated as freshly
    /// accessed so a wedged session is not swept away prematurely.
    pub fn age(&self) -> Duration {
        self.last_accessed
            .lock()
            .map(|guard| guard.elapsed())
            .unwrap_or(Duration::ZERO)
    }
}

// ── Parsing ───────────────────────────────────────────────────────────────────

/// Run `work` (a parser or converter), turning a panic into a parse error
/// so one malformed file can't take down a request or an index run.
pub fn catch_parser_panic<T>(
    work: impl FnOnce() -> Result<T, ServiceError>,
) -> Result<T, ServiceError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|payload| {
        Err(ServiceError::Parse(format!(
            "parser panic: {}",
            panic_message(payload.as_ref())
        )))
    })
}

/// The text a panic was raised with (`panic!("…")` payloads are a `&str`
/// or a `String`).
pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown cause".to_owned())
}

/// Parse a score's bytes into a legacy `Song`.
pub fn parse_song(ext: &str, data: &[u8]) -> Result<Song, ServiceError> {
    catch_parser_panic(|| {
        let mut song = Song::default();
        let parsed = match ext.to_uppercase().as_str() {
            "GP3" => song.read_gp3(data),
            "GP4" => song.read_gp4(data),
            "GP5" => song.read_gp5(data),
            "GP" => song.read_gp(data),
            "GPX" => song.read_gpx(data),
            // The thumbnail isn't wanted here: skip `parse_mscz`'s copy of
            // it. The LoadedScore is the only route from MSCX to a Song, so
            // it's still built (then dropped).
            "MSCZ" => return Ok(mscz_to_song_and_score(&read_mscz(data)?).0),
            "ABC" => return Ok(abc_to_song_and_score(data)?.0),
            _ => return Err(ServiceError::UnsupportedFormat(ext.to_lowercase())),
        };
        parsed.map_err(|err| ServiceError::Parse(err.to_string()))?;
        Ok(song)
    })
}

/// Reject a song whose track or measure count doesn't fit the session
/// summary (`u8` tracks, `u16` measures).
fn check_song_limits(song: &Song) -> Result<(), ServiceError> {
    if u8::try_from(song.tracks.len()).is_err() {
        return Err(ServiceError::ScoreTooLarge(format!(
            "{} tracks (max {})",
            song.tracks.len(),
            u8::MAX
        )));
    }
    if u16::try_from(song.measure_headers.len()).is_err() {
        return Err(ServiceError::ScoreTooLarge(format!(
            "{} measures (max {})",
            song.measure_headers.len(),
            u16::MAX
        )));
    }
    Ok(())
}

/// Bundle produced by [`parse_mscz`].
pub struct MsczSession {
    pub song: Song,
    pub score: LoadedScore,
    pub thumbnail: Option<Bytes>,
}

fn read_mscz(data: &[u8]) -> Result<MsczFile, ServiceError> {
    read_mscz_bytes(data).map_err(|err| ServiceError::Parse(format!("MSCZ parse: {err}")))
}

/// MSCX → LoadedScore (via the guitarpro converter), then LoadedScore →
/// Song so downstream handlers keep working on the legacy model.
fn mscz_to_song_and_score(file: &MsczFile) -> (Song, LoadedScore) {
    let outcome = mscx_to_loaded_score(&file.mscx);
    (loaded_score_to_legacy_song(&outcome.score), outcome.score)
}

/// The first tune of an ABC file: the score as read, and the song made of it.
fn abc_to_song_and_score(data: &[u8]) -> Result<(Song, LoadedScore), ServiceError> {
    let mut tune =
        read_abc_tune(data, 0).map_err(|err| ServiceError::Parse(format!("ABC: {err}")))?;
    for warning in &tune.warnings {
        tracing::debug!("ABC: {warning}");
    }
    let song = to_legacy_song(&mut tune.score);
    Ok((song, tune.score))
}

/// Parse MSCZ bytes into a `Song` + `LoadedScore` + optional embedded PNG
/// thumbnail.
pub fn parse_mscz(data: &[u8]) -> Result<MsczSession, ServiceError> {
    let file = read_mscz(data)?;
    let thumbnail = file
        .archive
        .thumbnail_entry()
        .map(|entry| Bytes::copy_from_slice(&entry.data));
    let (song, score) = mscz_to_song_and_score(&file);
    Ok(MsczSession {
        song,
        score,
        thumbnail,
    })
}

/// Turn raw bytes + a source filename into a session-ready [`LoadedFile`].
///
/// Centralises the parsing pipeline shared by the upload and open handlers:
/// picks the correct parser from the extension, enforces the per-format size
/// cap and the track (255) / measure (65 535) limits, turns a parser panic
/// into an error, and — for MSCZ inputs — hangs on to the embedded thumbnail
/// so the `/api/score/:id/thumbnail` endpoint can serve it without
/// re-reading the archive.
pub fn session_from_bytes(bytes: Bytes, file_name: String) -> Result<LoadedFile, ServiceError> {
    let ext = score_extension(&file_name)?;
    check_size(&ext, bytes.len())?;

    if ext == "mscz" {
        let session = catch_parser_panic(|| parse_mscz(&bytes))?;
        check_song_limits(&session.song)?;
        return Ok(
            LoadedFile::new(bytes, session.song, session.score, file_name, ext, None)
                .with_thumbnail(session.thumbnail),
        );
    }

    if ext == "abc" {
        let (song, score) = catch_parser_panic(|| abc_to_song_and_score(&bytes))?;
        check_song_limits(&song)?;
        return Ok(LoadedFile::new(bytes, song, score, file_name, ext, None));
    }

    let song = parse_song(&ext, &bytes)?;
    check_song_limits(&song)?;
    let score = catch_parser_panic(|| Ok(legacy_song_to_loaded_score(&song)))?;
    let gp_version = Some(song.version.number);
    Ok(LoadedFile::new(
        bytes, song, score, file_name, ext, gp_version,
    ))
}

/// Read and parse the score at `path` (the same checks as an upload).
/// Used by the CLI preload, `/api/score/open` and the library index.
pub fn load_file_from_disk(path: &Path) -> Result<LoadedFile, ServiceError> {
    let (_, bytes) = read_score_file(path)?;
    session_from_bytes(bytes, session_name(path))
}

/// The name a session of `path` goes by; a tune's keeps the file's
/// extension, its number before it: `book #3.abc`.
pub fn session_name(path: &Path) -> String {
    let (file, tune) = tune_path::split(path);
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("unknown");
    match (tune, name.rsplit_once('.')) {
        (Some(id), Some((stem, ext))) => format!("{stem} #{id}.{ext}"),
        _ => name.to_owned(),
    }
}

// ── Export ────────────────────────────────────────────────────────────────────

/// A format a song can be written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Gp5,
    Gpx,
    Mscz,
    /// A Standard MIDI File, as the score plays ([`encode_midi`]).
    Mid,
    /// Drawn on pages ([`encode_drawn`]).
    Pdf,
    /// For LilyPond, its notes ([`encode_drawn`]).
    Ly,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Gp5 => "gp5",
            Self::Gpx => "gpx",
            Self::Mscz => "mscz",
            Self::Mid => "mid",
            Self::Pdf => "pdf",
            Self::Ly => "ly",
        }
    }
}

/// Write `song` as `format`. The song was parsed fine, so a failure is
/// the server's ([`ServiceError::Encode`]); a MIDI export can also refuse
/// a score that plays too long ([`encode_midi`]).
pub fn encode(song: &Song, format: ExportFormat) -> Result<Vec<u8>, ServiceError> {
    let encoded = match format {
        ExportFormat::Gp5 => song.write((5, 1, 0), None).map_err(|err| err.to_string()),
        ExportFormat::Gpx => song.write_gpx().map_err(|err| err.to_string()),
        ExportFormat::Mscz => encode_mscz(song),
        ExportFormat::Mid => {
            return encode_midi(
                &legacy_song_to_loaded_score(song).score,
                &MidiExportOptions::default(),
            );
        }
        ExportFormat::Pdf | ExportFormat::Ly => {
            return encode_drawn(&legacy_song_to_loaded_score(song), &[], format);
        }
    };
    encoded.map_err(ServiceError::Encode)
}

/// The most semitones a MIDI export transposes by, either way (as the
/// viewer does).
pub const MAX_MIDI_TRANSPOSE: i8 = 12;

/// `score` as a Standard MIDI File with `options` (tracks, lyrics,
/// transposition). A score playing too long is refused, as is a track
/// that isn't there or a transposition past [`MAX_MIDI_TRANSPOSE`] (400).
pub fn encode_midi(score: &Score, options: &MidiExportOptions) -> Result<Vec<u8>, ServiceError> {
    if options.transpose.unsigned_abs() > MAX_MIDI_TRANSPOSE.unsigned_abs() {
        return Err(ServiceError::invalid(
            "Invalid transposition",
            format!(
                "transpose must be between -{MAX_MIDI_TRANSPOSE} and {MAX_MIDI_TRANSPOSE} semitones"
            ),
        ));
    }
    score_to_midi(score, options).map_err(|err| match err {
        MidiExportError::TooLong { .. } => ServiceError::ScoreTooLarge(err.to_string()),
        MidiExportError::MixOutOfRange { .. } => {
            ServiceError::invalid("Invalid mix", err.to_string())
        }
        _ => ServiceError::invalid("Invalid track selection", err.to_string()),
    })
}

/// `score` as a PDF, or for LilyPond, with `tracks` in their order (every
/// track when empty).
pub fn encode_drawn(
    score: &LoadedScore,
    tracks: &[usize],
    format: ExportFormat,
) -> Result<Vec<u8>, ServiceError> {
    let tracks: Vec<usize> = match tracks {
        [] => (0..score.score.tracks.len()).collect(),
        tracks => tracks.to_vec(),
    };
    if format == ExportFormat::Ly {
        return Ok(score_to_lilypond(&score.score, &tracks).text.into_bytes());
    }
    let options = RenderOptions {
        tracks,
        ..RenderOptions::default()
    };
    let font = SmuflFont::bravura().map_err(|err| ServiceError::Encode(err.to_string()))?;
    render_pdf(score, &font, &options).map_err(|err| ServiceError::Encode(err.to_string()))
}

/// A song as an MSCZ archive. The archive contains only
/// `META-INF/container.xml` and `score.mscx` — no thumbnail or style file —
/// because the source song may come from GP input that never carried those.
fn encode_mscz(song: &Song) -> Result<Vec<u8>, String> {
    let loaded = legacy_song_to_loaded_score(song);
    let mscx = loaded_score_to_mscx(&loaded);
    let manifest =
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<container><rootfiles><rootfile full-path=\"score.mscx\"/></rootfiles></container>\n";
    let archive = MsczArchive {
        rootfiles: vec!["score.mscx".to_string()],
        entries: vec![
            MsczEntry {
                path: "META-INF/container.xml".to_string(),
                data: manifest.to_vec(),
            },
            MsczEntry {
                path: "score.mscx".to_string(),
                data: mscx.raw_xml.as_bytes().to_vec(),
            },
        ],
    };
    let file = MsczFile { archive, mscx };
    write_mscz(&file).map_err(|err| format!("MSCZ write failed: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name)
    }

    /// `LoadedFile` deliberately doesn't implement `Debug` (its `Song` field
    /// is noisy), so `.unwrap_err()` won't compile.
    fn expect_err<T>(result: Result<T, ServiceError>) -> ServiceError {
        match result {
            Ok(_) => panic!("expected an error, got Ok"),
            Err(err) => err,
        }
    }

    #[test]
    fn load_file_from_disk_rejects_unsupported_extension() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("song.txt");
        std::fs::write(&path, b"not a score")?;
        let err = expect_err(load_file_from_disk(&path));
        assert!(
            matches!(&err, ServiceError::UnsupportedFormat(ext) if ext == "txt"),
            "{err}"
        );
        assert!(err.to_string().contains("not supported"));
        Ok(())
    }

    #[test]
    fn load_file_from_disk_rejects_missing_extension() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("no_extension");
        std::fs::write(&path, b"bytes")?;
        let err = expect_err(load_file_from_disk(&path));
        assert!(matches!(err, ServiceError::UnsupportedFormat(_)), "{err}");
        Ok(())
    }

    #[test]
    fn load_file_from_disk_rejects_oversized() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("huge.gp5");
        // 16 MB + 1 byte: the size check rejects it before any parser
        // is asked to look at it.
        std::fs::write(&path, vec![0u8; MAX_FILE_SIZE + 1])?;
        let err = expect_err(load_file_from_disk(&path));
        assert!(matches!(err, ServiceError::TooLarge { .. }), "{err}");
        assert!(err.to_string().contains("exceeds"), "{err}");
        Ok(())
    }

    /// A huge (sparse: nothing written) file is refused from its metadata:
    /// were it read first, this test would allocate 4 GB.
    #[test]
    fn a_huge_file_is_refused_before_reading() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("film.mscz");
        std::fs::File::create(&path)?.set_len(4 * 1024 * 1024 * 1024)?;
        let err = expect_err(read_score_file(&path));
        assert!(
            matches!(&err, ServiceError::TooLarge { size, max, .. } if *size > *max),
            "{err}"
        );
        Ok(())
    }

    #[test]
    fn a_file_at_the_cap_is_read_whole() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("full.gp5");
        std::fs::write(&path, vec![7u8; MAX_FILE_SIZE])?;
        let (ext, bytes) = read_score_file(&path).map_err(std::io::Error::other)?;
        assert_eq!((ext.as_str(), bytes.len()), ("gp5", MAX_FILE_SIZE));
        Ok(())
    }

    #[test]
    fn a_folder_named_like_a_score_is_refused() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("album.gp5");
        std::fs::create_dir(&path)?;
        let err = expect_err(read_score_file(&path));
        assert!(matches!(err, ServiceError::NotAScore(_)), "{err}");
        Ok(())
    }

    /// Opening a FIFO blocks until a writer comes: it must be refused from
    /// its metadata. Run on a thread with a timeout, so a regression fails
    /// instead of hanging the test suite.
    #[cfg(unix)]
    #[test]
    fn a_fifo_named_like_a_score_is_refused_without_blocking() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("pipe.gp5");
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        if !made.is_ok_and(|status| status.success()) {
            eprintln!("skipping: mkfifo unavailable");
            return Ok(());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let fifo = path.clone();
        std::thread::spawn(move || {
            let _ = tx.send(read_score_file(&fifo).map(|_| ()));
        });
        let outcome = rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| std::io::Error::other("reading a FIFO blocked"))?;
        assert!(
            matches!(outcome, Err(ServiceError::NotAScore(_))),
            "{outcome:?}"
        );
        Ok(())
    }

    #[test]
    fn load_file_from_disk_missing_file_is_a_read_error() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("missing.gp5");
        let err = expect_err(load_file_from_disk(&path));
        assert!(matches!(err, ServiceError::Read { .. }), "{err}");
        assert!(err.to_string().contains("missing.gp5"), "{err}");
        Ok(())
    }

    #[test]
    fn load_file_from_disk_parses_real_gp5_fixture() -> Result<(), ServiceError> {
        let loaded = load_file_from_disk(&fixture("001_Funky_Guy.gp5"))?;
        assert_eq!(loaded.ext, "gp5");
        assert_eq!(loaded.file_name, "001_Funky_Guy.gp5");
        assert_eq!(loaded.stem(), "001_Funky_Guy");
        assert!(!loaded.bytes.is_empty());
        assert!(
            !loaded.song.tracks.is_empty(),
            "expected at least one track"
        );
        assert_eq!(loaded.gp_version().map(|version| version.0), Some(5));
        Ok(())
    }

    #[test]
    fn garbage_is_a_parse_error() {
        let err = expect_err(session_from_bytes(
            Bytes::from_static(b"not a score"),
            "broken.gp5".to_owned(),
        ));
        assert!(matches!(err, ServiceError::Parse(_)), "{err}");
    }

    #[test]
    fn a_panic_becomes_a_parse_error() {
        let err = expect_err(catch_parser_panic::<()>(|| panic!("index out of bounds")));
        assert!(
            matches!(&err, ServiceError::Parse(message) if message == "parser panic: index out of bounds"),
            "{err}"
        );
        let formatted = expect_err(catch_parser_panic::<()>(|| panic!("bad {}", 42)));
        assert!(formatted.to_string().contains("bad 42"), "{formatted}");
    }

    #[test]
    fn too_many_tracks_or_measures_are_rejected() {
        let mut song = Song::default();
        assert!(check_song_limits(&song).is_ok());
        song.tracks = vec![guitarpro::Track::default(); 256];
        let err = check_song_limits(&song).expect_err("256 tracks");
        assert!(err.to_string().contains("256 tracks"), "{err}");
        song.tracks.clear();
        song.measure_headers = vec![guitarpro::MeasureHeader::default(); 65_536];
        let err = check_song_limits(&song).expect_err("65 536 measures");
        assert!(matches!(err, ServiceError::ScoreTooLarge(_)), "{err}");
    }

    #[test]
    fn extensions_and_sizes() {
        assert_eq!(score_extension("a/Song.GPX").ok().as_deref(), Some("gpx"));
        assert!(matches!(
            score_extension("notes.txt"),
            Err(ServiceError::UnsupportedFormat(ext)) if ext == "txt"
        ));
        assert!(is_score_file(Path::new("x.mscz")));
        assert!(!is_score_file(Path::new("x")));
        assert!(check_size("gp5", MAX_FILE_SIZE).is_ok());
        assert!(check_size("gp5", MAX_FILE_SIZE + 1).is_err());
        assert!(check_size("mscz", MAX_FILE_SIZE + 1).is_ok());
        assert!(check_size("mscz", MAX_MSCZ_FILE_SIZE + 1).is_err());
    }

    #[test]
    fn a_song_encodes_to_every_export_format() -> Result<(), ServiceError> {
        let loaded = load_file_from_disk(&fixture("Demo v5.gp5"))?;
        for format in [ExportFormat::Gp5, ExportFormat::Gpx, ExportFormat::Mscz] {
            let bytes = encode(&loaded.song, format)?;
            assert!(!bytes.is_empty(), "{format:?}");
            // Each export reads back as the same format.
            let reread =
                session_from_bytes(Bytes::from(bytes), format!("out.{}", format.extension()))?;
            assert_eq!(
                reread.song.tracks.len(),
                loaded.song.tracks.len(),
                "{format:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_song_encodes_to_midi_within_the_transposition_range() -> Result<(), ServiceError> {
        let loaded = load_file_from_disk(&fixture("Demo v5.gp5"))?;
        let bytes = encode(&loaded.song, ExportFormat::Mid)?;
        assert_eq!(&bytes[..4], b"MThd");
        // A conductor track and the five score tracks.
        assert_eq!(u16::from_be_bytes([bytes[10], bytes[11]]), 6);
        let mut options = MidiExportOptions {
            transpose: -MAX_MIDI_TRANSPOSE,
            ..MidiExportOptions::default()
        };
        assert!(encode_midi(&loaded.score.score, &options).is_ok());
        options.transpose = MAX_MIDI_TRANSPOSE + 1;
        assert!(matches!(
            encode_midi(&loaded.score.score, &options),
            Err(ServiceError::Invalid { .. })
        ));
        options.transpose = 0;
        options.tracks = vec![9];
        assert!(matches!(
            encode_midi(&loaded.score.score, &options),
            Err(ServiceError::Invalid { .. })
        ));
        Ok(())
    }

    #[test]
    fn stem_without_an_extension_is_the_name() {
        let song = Song::default();
        let score = legacy_song_to_loaded_score(&song);
        let file = LoadedFile::new(
            Bytes::new(),
            song,
            score,
            "plain".to_owned(),
            String::new(),
            None,
        );
        assert_eq!(file.stem(), "plain");
    }
}
