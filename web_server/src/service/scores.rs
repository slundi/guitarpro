//! Open scores: opening and uploading them as sessions, and everything
//! read from or written out of a session (the viewer's file, conversions,
//! track extraction, `/info`, the thumbnail and the backing track).

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bytes::Bytes;
use guitarpro::Song;
use guitarpro::audio::midi_export::{ChannelMix, MidiExportOptions};
use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::model::optimized::LoadedScore;
use serde::Serialize;
use uuid::Uuid;

use super::blocking;
use super::favorites::record_recent;
use super::lyrics_export::{LyricsFrom, LyricsNotice, apply_to_song, midi_song};
use super::paths::RootedPath;
use super::score_file::{
    ExportFormat, LoadedFile, NOTATION_ONLY_MARKER, encode, encode_drawn, encode_midi,
    load_file_from_disk, session_from_bytes,
};
use super::score_info::{ScoreInfo, score_info};
use super::sessions::SessionStore;
use crate::service::error::ServiceError;
use crate::store::userdata::{UserLibrary, favorite_tracks, favorites};

/// A newly opened session, as the client is told about it.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ScoreSummary {
    pub id: Uuid,
    pub name: String,
    pub track_count: u8,
    pub measure_count: u16,
}

/// A file to hand to the client, with the name to save it under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub bytes: Bytes,
    pub file_name: String,
    /// With lyrics put on other tracks: what became of them.
    pub lyrics: Option<LyricsNotice>,
}

pub struct ScoreService {
    sessions: Arc<SessionStore>,
    root: PathBuf,
    userdata: Option<Arc<UserLibrary>>,
}

impl ScoreService {
    pub fn new(
        sessions: Arc<SessionStore>,
        root: PathBuf,
        userdata: Option<Arc<UserLibrary>>,
    ) -> Self {
        Self {
            sessions,
            root,
            userdata,
        }
    }

    /// The open session `id` (marked as accessed). The `Arc` is the
    /// caller's own: no lock is held while it's used.
    pub async fn session(&self, id: Uuid) -> Result<Arc<LoadedFile>, ServiceError> {
        self.sessions
            .get(id)
            .await
            .ok_or_else(|| ServiceError::NotFound("Score session not found".to_owned()))
    }

    async fn add(&self, file: LoadedFile) -> ScoreSummary {
        let summary = ScoreSummary {
            id: Uuid::new_v4(),
            name: file.file_name.clone(),
            track_count: file.track_count(),
            measure_count: file.measure_count(),
        };
        self.sessions.insert(summary.id, file).await;
        summary
    }

    /// Open an uploaded file as a session (the format and size are checked
    /// before any parsing).
    pub async fn upload(
        &self,
        file_name: String,
        bytes: Bytes,
    ) -> Result<ScoreSummary, ServiceError> {
        let file = blocking(move || session_from_bytes(bytes, file_name)).await?;
        Ok(self.add(file).await)
    }

    /// Open the score at `raw_path` (under the root) as a session, and note
    /// it as a recent file.
    pub async fn open(&self, raw_path: &str) -> Result<ScoreSummary, ServiceError> {
        let path = RootedPath::resolve(&self.root, raw_path)?.into_path_buf();
        let file = self.load_and_record(path).await?;
        Ok(self.add(file).await)
    }

    /// Open the score passed on the command line (anywhere: the root only
    /// limits what clients can ask for).
    pub async fn preload(&self, path: &Path) -> Result<ScoreSummary, ServiceError> {
        let file = match path.canonicalize() {
            Ok(canonical) => self.load_and_record(canonical).await?,
            Err(_) => {
                let path = path.to_path_buf();
                blocking(move || load_file_from_disk(&path)).await?
            }
        };
        Ok(self.add(file).await)
    }

    /// Read and parse `path` (canonical): opened from disk, it can be
    /// starred, and it counts as recent.
    async fn load_and_record(&self, path: PathBuf) -> Result<LoadedFile, ServiceError> {
        let userdata = self.userdata.clone();
        blocking(move || {
            let file = load_file_from_disk(&path)?;
            if let Some(userdata) = userdata {
                record_recent(&userdata, &path, &file.song.name, &file.song.artist);
            }
            Ok(file.with_source_path(path))
        })
        .await
    }

    /// The file for the viewer.
    ///
    /// AlphaTab (the frontend renderer) parses GP3–GP7 / GPX / MusicXML but
    /// neither MSCZ nor ABC, so such a session's song is transcoded to GPX under the
    /// same file stem; other sessions get their original bytes back,
    /// without a copy.
    pub async fn viewer_file(&self, file: Arc<LoadedFile>) -> Result<Download, ServiceError> {
        if !matches!(file.ext.as_str(), "mscz" | "abc") {
            return Ok(Download {
                bytes: file.bytes.clone(),
                file_name: file.file_name.clone(),
                lyrics: None,
            });
        }
        let file_name = format!("{}.gpx", file.stem());
        let bytes = blocking(move || {
            if file.ext != "abc" {
                return encode(&file.song, ExportFormat::Gpx);
            }
            // ABC has no tab: tell the viewer to draw the notation only.
            let mut song = file.song.clone();
            song.comments = NOTATION_ONLY_MARKER.to_owned();
            encode(&song, ExportFormat::Gpx)
        })
        .await?;
        Ok(Download {
            bytes: bytes.into(),
            file_name,
            lyrics: None,
        })
    }

    /// The score converted to `format` with `choices`: `tracks` (0-based), or
    /// every track when empty (encoded from the shared session, without
    /// copying the song unless tracks are left out or lyrics put on other
    /// ones). MIDI, PDF and LilyPond files have the tracks in the order
    /// given.
    pub async fn export(
        &self,
        file: Arc<LoadedFile>,
        tracks: Vec<usize>,
        format: ExportFormat,
        choices: ExportChoices,
    ) -> Result<Download, ServiceError> {
        let file_name = format!("{}.{}", file.stem(), format.extension());
        let total = file.song.tracks.len();
        let keep = if tracks.is_empty() {
            vec![true; total]
        } else {
            selection(&tracks, false, total)?
        };
        let picked = midi_order(&tracks, false, &keep);
        let (bytes, lyrics) =
            blocking(move || write_tracks(&file, &keep, picked, format, choices)).await?;
        Ok(Download {
            bytes: bytes.into(),
            file_name,
            lyrics,
        })
    }

    /// A copy of the score with only some tracks: `tracks` (0-based), or
    /// all the others with `invert`. MIDI, PDF and LilyPond files have
    /// them in the order given (with `invert`, the score's), with `choices`.
    pub async fn extract(
        &self,
        file: Arc<LoadedFile>,
        tracks: Vec<usize>,
        invert: bool,
        format: ExportFormat,
        choices: ExportChoices,
    ) -> Result<Download, ServiceError> {
        let keep = selection(&tracks, invert, file.song.tracks.len())?;
        let file_name = format!("{}_extracted.{}", file.stem(), format.extension());
        let picked = midi_order(&tracks, invert, &keep);
        let (bytes, lyrics) =
            blocking(move || write_tracks(&file, &keep, picked, format, choices)).await?;
        Ok(Download {
            bytes: bytes.into(),
            file_name,
            lyrics,
        })
    }

    /// The `/info` of a session. The track occupancy walks every measure
    /// and the favorite lookup hits the database: both off the async
    /// workers.
    pub async fn info(&self, file: Arc<LoadedFile>) -> Result<ScoreInfo, ServiceError> {
        let userdata = self.userdata.clone();
        blocking(move || {
            let mut info = score_info(&file);
            if let (Some(path), Some(userdata)) = (info.path.clone(), userdata) {
                match userdata.connect() {
                    Ok(conn) => {
                        info.favorite =
                            favorites::get(&conn, &path).is_ok_and(|favorite| favorite.is_some());
                        info.favorite_tracks =
                            favorite_tracks::of(&conn, &path).unwrap_or_else(|err| {
                                tracing::warn!(
                                    "reading the favorite tracks of {path} failed: {err}"
                                );
                                Vec::new()
                            });
                    }
                    Err(err) => tracing::warn!("reading the favorite of {path} failed: {err}"),
                }
            }
            Ok(info)
        })
        .await
    }

    /// The PNG thumbnail of an MSCZ session.
    pub fn thumbnail(&self, file: &LoadedFile) -> Result<Bytes, ServiceError> {
        file.thumbnail.clone().ok_or_else(|| {
            ServiceError::NotFound("No thumbnail available for this session".to_owned())
        })
    }

    /// The session's backing-track audio (MP3), as a view into the shared
    /// session: no copy, even of a range.
    pub fn backing_track(&self, file: Arc<LoadedFile>) -> Result<Bytes, ServiceError> {
        if file.song.backing_track_audio.is_none() {
            return Err(ServiceError::NotFound(
                "No embedded audio for this session".to_owned(),
            ));
        }
        Ok(Bytes::from_owner(BackingTrack(file)))
    }
}

/// A session's backing-track audio as a byte slice, so a response body can
/// borrow it from the shared session (empty when there's none).
struct BackingTrack(Arc<LoadedFile>);

impl AsRef<[u8]> for BackingTrack {
    fn as_ref(&self) -> &[u8] {
        self.0
            .song
            .backing_track_audio
            .as_deref()
            .unwrap_or_default()
    }
}

/// Which of `total` tracks to keep: those in `tracks`, or all the others
/// with `invert`. Refuses an empty selection, an index out of range and a
/// selection that keeps nothing.
fn selection(tracks: &[usize], invert: bool, total: usize) -> Result<Vec<bool>, ServiceError> {
    if tracks.is_empty() && !invert {
        return Err(ServiceError::invalid(
            "No tracks selected",
            "tracks must not be empty when invert is false",
        ));
    }
    if let Some(index) = tracks.iter().find(|&&index| index >= total) {
        return Err(ServiceError::invalid(
            "Invalid track index",
            format!(
                "index {index} out of range (score has {total} track(s), indices 0..{})",
                total.saturating_sub(1)
            ),
        ));
    }
    let selected: HashSet<usize> = tracks.iter().copied().collect();
    let keep: Vec<bool> = (0..total)
        .map(|index| selected.contains(&index) != invert)
        .collect();
    if !keep.contains(&true) {
        return Err(ServiceError::invalid(
            "Empty result",
            "The given selection leaves no tracks in the output",
        ));
    }
    Ok(keep)
}

/// What a MIDI export takes besides its tracks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportChoices {
    /// Write the lyrics of the tracks that sing them.
    pub lyrics: bool,
    /// Semitones to move the pitched notes by (the viewer's transposition).
    pub transpose: i8,
    /// By score track: the channel volume and pan (0–127) set instead of
    /// the file's (the viewer's mixer).
    pub mix: BTreeMap<usize, ChannelMix>,
    /// Lyrics shown on other tracks than theirs (the viewer's "🎤 from"),
    /// written so ([`lyrics_export`](super::lyrics_export)); any format.
    pub lyrics_from: Vec<LyricsFrom>,
}

impl ExportChoices {
    fn options(self, tracks: Vec<usize>) -> MidiExportOptions {
        MidiExportOptions {
            tracks,
            lyrics: self.lyrics,
            transpose: self.transpose,
            mix: self.mix,
        }
    }
}

/// The tracks a MIDI, PDF or LilyPond file has, in order: `tracks` as given (each
/// once), or with `invert` the kept ones in the score's order. `keep` is
/// the checked [`selection`].
fn midi_order(tracks: &[usize], invert: bool, keep: &[bool]) -> Vec<usize> {
    if invert {
        return (0..keep.len()).filter(|&index| keep[index]).collect();
    }
    let mut seen = HashSet::new();
    tracks
        .iter()
        .copied()
        .filter(|index| seen.insert(*index))
        .collect()
}

/// `file`'s song written as `format` with the tracks `keep` flags (MIDI,
/// PDF and LilyPond: `picked`, in order; empty for all), with `choices`. With lyrics
/// put on other tracks, what became of them.
fn write_tracks(
    file: &LoadedFile,
    keep: &[bool],
    picked: Vec<usize>,
    format: ExportFormat,
    mut choices: ExportChoices,
) -> Result<(Vec<u8>, Option<LyricsNotice>), ServiceError> {
    let lyrics_from = std::mem::take(&mut choices.lyrics_from);
    // A MuseScore session has no lyrics to show elsewhere (not read yet).
    let projected = !lyrics_from.is_empty() && file.ext != "mscz";
    if matches!(
        format,
        ExportFormat::Mid | ExportFormat::Pdf | ExportFormat::Ly
    ) {
        let write = |score: &LoadedScore, picked: Vec<usize>, choices: ExportChoices| match format {
            ExportFormat::Mid => encode_midi(&score.score, &choices.options(picked)),
            _ => encode_drawn(score, &picked, format),
        };
        if !projected {
            return Ok((write(&file.score, picked, choices)?, None));
        }
        let sung: Vec<usize> = if picked.is_empty() {
            (0..file.song.tracks.len()).collect()
        } else {
            picked.clone()
        };
        let (song, notice) = midi_song(&file.song, &lyrics_from, &sung)?;
        let score = legacy_song_to_loaded_score(&song);
        return Ok((write(&score, picked, choices)?, Some(notice)));
    }
    if !projected && keep.iter().all(|&kept| kept) {
        return Ok((encode(&file.song, format)?, None));
    }
    // The song is copied (it's changed), off the async workers.
    let mut song = file.song.clone();
    let notice = if projected {
        Some(apply_to_song(&mut song, &lyrics_from, keep, format)?)
    } else {
        None
    };
    keep_tracks(&mut song, keep);
    Ok((encode(&song, format)?, notice))
}

/// Keep the tracks whose `keep` flag is set, renumbered from 1. The lyrics'
/// `track_choice` (1-based) follows its track to its new number, or becomes
/// 0 (no track) when that track is dropped.
fn keep_tracks(song: &mut Song, keep: &[bool]) {
    let lyrics_track = usize::from(song.lyrics.track_choice);
    let mut new_lyrics_track = 0u8;
    let mut kept = Vec::new();
    for (old_index, mut track) in std::mem::take(&mut song.tracks).into_iter().enumerate() {
        if !keep.get(old_index).copied().unwrap_or(false) {
            continue;
        }
        let number = kept.len() + 1;
        if old_index + 1 == lyrics_track {
            new_lyrics_track = u8::try_from(number).unwrap_or(0);
        }
        track.number = i32::try_from(number).unwrap_or(i32::MAX);
        kept.push(track);
    }
    song.tracks = kept;
    song.lyrics.track_choice = new_lyrics_track;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::track_info;

    fn fixture_path(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name)
    }

    /// `Demo v5.gp5`: 5 tracks, lyrics on track 3 ("Melody").
    fn demo() -> Song {
        match load_file_from_disk(&fixture_path("Demo v5.gp5")) {
            Ok(loaded) => loaded.song,
            Err(err) => panic!("Demo v5.gp5: {err}"),
        }
    }

    fn keep_only(indices: &[usize], total: usize) -> Vec<bool> {
        (0..total).map(|index| indices.contains(&index)).collect()
    }

    fn service(root: &Path) -> ScoreService {
        ScoreService::new(Arc::new(SessionStore::default()), root.to_path_buf(), None)
    }

    // ── Extraction ────────────────────────────────────────────────────────────

    #[test]
    fn the_demo_has_its_lyrics_on_the_melody() {
        let song = demo();
        assert_eq!(song.lyrics.track_choice, 3);
        assert_eq!(song.tracks[2].name, "Melody");
    }

    #[test]
    fn lyrics_follow_their_track_to_its_new_number() {
        let mut song = demo();
        keep_tracks(&mut song, &keep_only(&[2], 5));
        assert_eq!(song.tracks.len(), 1);
        assert_eq!(song.tracks[0].name, "Melody");
        assert_eq!(song.tracks[0].number, 1);
        assert_eq!(song.lyrics.track_choice, 1);
    }

    #[test]
    fn lyrics_of_a_dropped_track_are_bound_to_none() {
        let mut song = demo();
        keep_tracks(&mut song, &keep_only(&[0, 1, 3, 4], 5));
        let numbers: Vec<i32> = song.tracks.iter().map(|track| track.number).collect();
        assert_eq!(numbers, [1, 2, 3, 4]);
        // Track 3 is now the bass: the lyrics must not land on it.
        assert_eq!(song.lyrics.track_choice, 0);
    }

    #[test]
    fn an_extracted_gpx_keeps_the_lyrics_on_their_track() -> Result<(), ServiceError> {
        let mut song = demo();
        keep_tracks(&mut song, &keep_only(&[2, 4], 5));
        let bytes = encode(&song, ExportFormat::Gpx)?;
        let reread = session_from_bytes(bytes.into(), "out.gpx".to_owned())?;
        let has_lyrics: Vec<bool> = (0..reread.score.score.tracks.len())
            .map(|index| track_info::track_has_lyrics(&reread.score.score, index))
            .collect();
        assert_eq!(has_lyrics, [true, false]);
        Ok(())
    }

    #[test]
    fn a_selection_keeps_the_listed_tracks_or_the_others() {
        assert_eq!(
            selection(&[0, 2], false, 3).ok(),
            Some(vec![true, false, true])
        );
        assert_eq!(
            selection(&[0, 2], true, 3).ok(),
            Some(vec![false, true, false])
        );
        // Inverting nothing keeps everything.
        assert_eq!(selection(&[], true, 2).ok(), Some(vec![true, true]));
    }

    #[test]
    fn bad_selections_are_refused_with_their_title() {
        let title = |result: Result<Vec<bool>, ServiceError>| match result {
            Err(ServiceError::Invalid { title, .. }) => Some(title),
            _ => None,
        };
        assert_eq!(
            title(selection(&[], false, 3)).as_deref(),
            Some("No tracks selected")
        );
        assert_eq!(
            title(selection(&[3], false, 3)).as_deref(),
            Some("Invalid track index")
        );
        assert_eq!(
            title(selection(&[0, 1], true, 2)).as_deref(),
            Some("Empty result")
        );
    }

    // ── Sessions ──────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn an_opened_score_is_a_session_and_exports() -> Result<(), ServiceError> {
        let root = fixture_path("")
            .canonicalize()
            .map_err(|source| ServiceError::Read {
                path: fixture_path(""),
                source,
            })?;
        let scores = service(&root);
        let summary = scores
            .open(&root.join("Demo v5.gp5").to_string_lossy())
            .await?;
        assert_eq!(
            (
                summary.name.as_str(),
                summary.track_count,
                summary.measure_count
            ),
            ("Demo v5.gp5", 5, 49)
        );

        let file = scores.session(summary.id).await?;
        assert_eq!(
            file.source_path.as_deref(),
            Some(root.join("Demo v5.gp5").as_path())
        );
        let viewer = scores.viewer_file(Arc::clone(&file)).await?;
        assert_eq!(viewer.file_name, "Demo v5.gp5");
        assert_eq!(viewer.bytes, file.bytes);

        let gpx = scores
            .export(
                Arc::clone(&file),
                Vec::new(),
                ExportFormat::Gpx,
                ExportChoices::default(),
            )
            .await?;
        assert_eq!(gpx.file_name, "Demo v5.gpx");
        let extracted = scores
            .extract(
                Arc::clone(&file),
                vec![2],
                false,
                ExportFormat::Gp5,
                ExportChoices::default(),
            )
            .await?;
        assert_eq!(extracted.file_name, "Demo v5_extracted.gp5");
        let info = scores.info(file).await?;
        assert_eq!((info.path.is_some(), info.favorite), (true, false));
        Ok(())
    }

    /// The track count in a MIDI file's header (the conductor included).
    fn midi_tracks(bytes: &[u8]) -> u16 {
        assert_eq!(&bytes[..4], b"MThd");
        u16::from_be_bytes([bytes[10], bytes[11]])
    }

    fn has_lyric(bytes: &[u8]) -> bool {
        bytes.windows(2).any(|pair| pair == [0xff, 0x05])
    }

    #[tokio::test]
    async fn the_guitar_alone_sings_the_melody_s_lyrics() -> Result<(), ServiceError> {
        let root = fixture_path("")
            .canonicalize()
            .map_err(|source| ServiceError::Read {
                path: fixture_path(""),
                source,
            })?;
        let scores = service(&root);
        let demo = scores
            .open(&root.join("Demo v5.gp5").to_string_lossy())
            .await?;
        let demo = scores.session(demo.id).await?;
        // Track 1 (rhythm guitar) shows track 3's (melody) lyrics.
        let choices = || ExportChoices {
            lyrics: true,
            lyrics_from: vec![LyricsFrom {
                target: 0,
                source: 2,
            }],
            ..ExportChoices::default()
        };
        let plain = scores
            .extract(
                Arc::clone(&demo),
                vec![0],
                false,
                ExportFormat::Mid,
                ExportChoices {
                    lyrics: true,
                    ..ExportChoices::default()
                },
            )
            .await?;
        assert!(!has_lyric(&plain.bytes));
        assert_eq!(plain.lyrics, None);
        let sung = scores
            .extract(
                Arc::clone(&demo),
                vec![0],
                false,
                ExportFormat::Mid,
                choices(),
            )
            .await?;
        assert!(has_lyric(&sung.bytes));
        assert_eq!(sung.lyrics.map(|notice| notice.copied), Some(9));

        // A GP5 of the guitar alone: its lyrics.
        let gp5 = scores
            .extract(
                Arc::clone(&demo),
                vec![0],
                false,
                ExportFormat::Gp5,
                choices(),
            )
            .await?;
        let reread = session_from_bytes(gp5.bytes, "out.gp5".to_owned())?;
        assert_eq!(reread.song.lyrics.track_choice, 1);
        // The whole score as GP5: the melody keeps them.
        let whole = scores
            .export(Arc::clone(&demo), Vec::new(), ExportFormat::Gp5, choices())
            .await?;
        assert_eq!(whole.lyrics.map(|notice| notice.kept_source), Some(true));
        Ok(())
    }

    /// PDF and LilyPond: the tracks asked, in their order, with the lyrics
    /// as shown.
    #[tokio::test]
    async fn a_score_exports_drawn() -> Result<(), ServiceError> {
        let root = fixture_path("")
            .canonicalize()
            .map_err(|source| ServiceError::Read {
                path: fixture_path(""),
                source,
            })?;
        let scores = service(&root);
        let demo = scores
            .open(&root.join("Demo v5.gp5").to_string_lossy())
            .await?;
        let demo = scores.session(demo.id).await?;
        let export = async |tracks: Vec<usize>, format, choices| {
            scores
                .export(Arc::clone(&demo), tracks, format, choices)
                .await
        };
        let pdf = export(vec![3], ExportFormat::Pdf, ExportChoices::default()).await?;
        assert_eq!(pdf.file_name, "Demo v5.pdf");
        assert!(pdf.bytes.starts_with(b"%PDF-"));

        let text = |file: &Download| String::from_utf8_lossy(&file.bytes).into_owned();
        let every = export(Vec::new(), ExportFormat::Ly, ExportChoices::default()).await?;
        assert_eq!(every.file_name, "Demo v5.ly");
        assert!(text(&every).contains("% Track 5:"));
        let two = export(vec![3, 0], ExportFormat::Ly, ExportChoices::default()).await?;
        let two = text(&two);
        assert!(two.find("% Track 4:") < two.find("% Track 1:"));
        assert!(!two.contains("\\lyricmode"));
        let choices = ExportChoices {
            lyrics_from: vec![LyricsFrom {
                target: 0,
                source: 2,
            }],
            ..ExportChoices::default()
        };
        let sung = export(vec![0], ExportFormat::Ly, choices).await?;
        assert!(text(&sung).contains("\\lyricmode"));
        assert!(sung.lyrics.is_some_and(|notice| !notice.unsupported));

        let missing = export(vec![9], ExportFormat::Pdf, ExportChoices::default()).await;
        assert!(matches!(missing, Err(ServiceError::Invalid { .. })));
        Ok(())
    }

    #[tokio::test]
    async fn a_score_exports_as_midi() -> Result<(), ServiceError> {
        let root = fixture_path("")
            .canonicalize()
            .map_err(|source| ServiceError::Read {
                path: fixture_path(""),
                source,
            })?;
        let scores = service(&root);
        let sung = scores.open(&root.join("test.gp").to_string_lossy()).await?;
        let sung = scores.session(sung.id).await?;
        let lyrics = ExportChoices {
            lyrics: true,
            ..ExportChoices::default()
        };
        let plain = scores
            .export(
                Arc::clone(&sung),
                Vec::new(),
                ExportFormat::Mid,
                ExportChoices::default(),
            )
            .await?;
        assert_eq!(plain.file_name, "test.mid");
        assert_eq!(midi_tracks(&plain.bytes), 2);
        assert!(!has_lyric(&plain.bytes));
        let with_lyrics = scores
            .export(Arc::clone(&sung), Vec::new(), ExportFormat::Mid, lyrics)
            .await?;
        assert!(has_lyric(&with_lyrics.bytes));

        let demo = scores
            .open(&root.join("Demo v5.gp5").to_string_lossy())
            .await?;
        let demo = scores.session(demo.id).await?;
        let picked = scores
            .extract(
                Arc::clone(&demo),
                vec![4, 0, 4],
                false,
                ExportFormat::Mid,
                ExportChoices::default(),
            )
            .await?;
        assert_eq!(picked.file_name, "Demo v5_extracted.mid");
        assert_eq!(midi_tracks(&picked.bytes), 3);
        // Track names in the order picked: the drums first.
        let drums = picked
            .bytes
            .windows(b"Percussions".len())
            .position(|window| window == b"Percussions");
        let guitar = picked
            .bytes
            .windows(b"Rhythm Guitar".len())
            .position(|window| window == b"Rhythm Guitar");
        assert!(drums < guitar, "{drums:?} {guitar:?}");
        let others = scores
            .extract(
                Arc::clone(&demo),
                vec![0],
                true,
                ExportFormat::Mid,
                ExportChoices::default(),
            )
            .await?;
        assert_eq!(midi_tracks(&others.bytes), 5);

        let too_far = ExportChoices {
            transpose: 13,
            ..ExportChoices::default()
        };
        assert!(matches!(
            scores
                .extract(
                    Arc::clone(&demo),
                    vec![0],
                    false,
                    ExportFormat::Mid,
                    too_far
                )
                .await,
            Err(ServiceError::Invalid { .. })
        ));

        // The mixer's volume and pan go to the channel setup.
        let mixed = ExportChoices {
            mix: BTreeMap::from([(0, ChannelMix { volume: 42, pan: 7 })]),
            ..ExportChoices::default()
        };
        let mixed = scores
            .extract(Arc::clone(&demo), vec![0], false, ExportFormat::Mid, mixed)
            .await?;
        assert!(
            mixed
                .bytes
                .windows(3)
                .any(|event| event[1..] == [7, 42] && event[0] & 0xf0 == 0xb0)
        );
        assert!(
            mixed
                .bytes
                .windows(3)
                .any(|event| event[1..] == [10, 7] && event[0] & 0xf0 == 0xb0)
        );
        let loud = ExportChoices {
            mix: BTreeMap::from([(
                0,
                ChannelMix {
                    volume: 128,
                    pan: 64,
                },
            )]),
            ..ExportChoices::default()
        };
        assert!(matches!(
            scores
                .extract(demo, vec![0], false, ExportFormat::Mid, loud)
                .await,
            Err(ServiceError::Invalid { .. })
        ));
        Ok(())
    }

    #[test]
    fn midi_order_keeps_the_order_given() {
        let keep = [true, false, true, true];
        assert_eq!(midi_order(&[3, 0, 3, 2], false, &keep), vec![3, 0, 2]);
        assert_eq!(midi_order(&[1], true, &keep), vec![0, 2, 3]);
    }

    #[tokio::test]
    async fn opening_outside_the_root_and_unknown_sessions_are_refused() {
        let dir = tempfile::tempdir()
            .map(|dir| dir.path().to_path_buf())
            .unwrap_or_default();
        let scores = service(&dir);
        let outside = fixture_path("Demo v5.gp5");
        assert!(matches!(
            scores.open(&outside.to_string_lossy()).await,
            Err(ServiceError::OutsideRoot)
        ));
        assert!(matches!(
            scores.session(Uuid::new_v4()).await,
            Err(ServiceError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn an_upload_and_a_preload_are_sessions() -> Result<(), ServiceError> {
        let scores = service(Path::new("/nowhere"));
        let path = fixture_path("let-ring.gp");
        let bytes = std::fs::read(&path).map_err(|source| ServiceError::Read {
            path: path.clone(),
            source,
        })?;
        let uploaded = scores
            .upload("let-ring.gp".to_owned(), bytes.into())
            .await?;
        assert!(scores.session(uploaded.id).await?.source_path.is_none());
        // The CLI file may be outside the root.
        let preloaded = scores.preload(&path).await?;
        assert!(scores.session(preloaded.id).await?.source_path.is_some());
        assert!(matches!(
            scores
                .upload("notes.txt".to_owned(), Bytes::from_static(b"x"))
                .await,
            Err(ServiceError::UnsupportedFormat(_))
        ));
        Ok(())
    }

    #[test]
    fn the_backing_track_view_is_the_session_audio() {
        let song = Song {
            backing_track_audio: Some(vec![7, 8, 9]),
            ..Song::default()
        };
        let score = guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score(&song);
        let file = Arc::new(LoadedFile::new(
            Bytes::new(),
            song,
            score,
            "a.gp".to_owned(),
            "gp".to_owned(),
            None,
        ));
        let scores = service(Path::new("/"));
        let view = scores.backing_track(Arc::clone(&file)).unwrap_or_default();
        assert_eq!(&view[..], &[7, 8, 9]);
        assert_eq!(&view.slice(1..)[..], &[8, 9]);
        assert!(matches!(
            scores.thumbnail(&file),
            Err(ServiceError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn an_abc_tune_opens_and_is_viewed_as_notation() -> Result<(), ServiceError> {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../guitarpro/tests/fixtures/abc");
        let root = folder.canonicalize().map_err(|source| ServiceError::Read {
            path: folder.clone(),
            source,
        })?;
        let scores = service(&root);
        let summary = scores
            .open(&root.join("waltz.abc").to_string_lossy())
            .await?;
        assert_eq!((summary.track_count, summary.measure_count), (1, 9));
        let file = scores.session(summary.id).await?;
        assert!(file.song.anacrusis);
        assert!(file.gp_version().is_none());

        let viewer = scores.viewer_file(file).await?;
        assert_eq!(viewer.file_name, "waltz.gpx");
        let song = crate::service::score_file::parse_song("gpx", &viewer.bytes)?;
        assert_eq!(song.comments, NOTATION_ONLY_MARKER);
        assert!(song.anacrusis, "the pickup survives GPX");
        let chords = song.tracks[0]
            .measures
            .iter()
            .flat_map(|measure| &measure.voices)
            .flat_map(|voice| &voice.beats)
            .filter(|beat| beat.effect.chord.is_some())
            .count();
        assert_eq!(chords, 4);
        Ok(())
    }
}
