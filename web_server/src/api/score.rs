use std::sync::Arc;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::{attachment, blocking, session};
use crate::error::ApiError;
use crate::scores::{ExportFormat, LoadedFile, encode};
use crate::state::AppState;
use crate::track_info;
use crate::userdata::favorites;

#[derive(Serialize)]
struct ScoreInfo {
    /// The session's file name (as uploaded or opened), e.g. for keeping
    /// per-file preferences in the browser.
    file_name: String,
    /// Where the file was opened from on disk; `null` for an upload.
    path: Option<String>,
    /// The file is one of the user's favorites.
    favorite: bool,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    tempo: f32,
    time_signature: TimeSigInfo,
    tracks: Vec<TrackInfo>,
    markers: Vec<MarkerInfo>,
    /// Whether the score bundles a backing-track audio file (GP8 feature).
    has_audio: bool,
    /// SyncPoint anchors (bar → audio frame offset), when present.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sync_points: Vec<SyncPointInfo>,
}

#[derive(Serialize)]
struct SyncPointInfo {
    bar: i32,
    bar_occurrence: i32,
    frame_offset: Option<i64>,
    modified_tempo: Option<f64>,
}

#[derive(Serialize)]
struct MarkerInfo {
    measure: u16,
    title: String,
}

#[derive(Serialize)]
struct TimeSigInfo {
    numerator: u8,
    denominator: u8,
}

#[derive(Serialize, Debug)]
struct TrackInfo {
    index: u8,
    name: String,
    string_count: u8,
    /// MIDI note numbers, low string first (e.g. [40,45,50,55,59,64] for standard guitar)
    tuning: Vec<i16>,
    /// The tuning's name ("Standard", "Drop D", …); `null` when not a known one.
    tuning_name: Option<&'static str>,
    /// Capo fret, 0 for none.
    capo: u8,
    is_percussion: bool,
    /// Stringed, so shown as tablature too.
    has_tab: bool,
    /// `null` when the format's lyrics aren't read (MuseScore).
    has_lyrics: Option<bool>,
    /// A chord symbol or diagram on some beat. `null` when the format's
    /// chords aren't read (none today).
    has_chords: Option<bool>,
    /// Measures the track sounds in (a note that isn't a rest, a tied-over
    /// note, or a `%` measure repeat).
    filled_measures: u16,
    /// `filled_measures` over the song's measures (0–1).
    fill_ratio: f32,
    /// The filled measures as inclusive 1-based ranges, e.g. `[[1, 32], [57, 64]]`.
    occupancy: Vec<[u16; 2]>,
}

/// The `/info` track list of a session.
fn track_infos(loaded: &LoadedFile) -> Vec<TrackInfo> {
    let score = &loaded.score.score;
    let measure_count = u16::try_from(score.timeline.len()).unwrap_or(u16::MAX);
    let lyrics_detected = track_info::lyrics_detected(&loaded.ext);
    score
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let facts = track_info::instrument_facts(score, track);
            let occupancy = track_info::occupancy(track, measure_count);
            TrackInfo {
                index: u8::try_from(index).unwrap_or(u8::MAX),
                name: track.name.clone(),
                string_count: facts.string_count,
                tuning: facts.tuning,
                tuning_name: facts.tuning_name,
                capo: facts.capo,
                is_percussion: facts.is_percussion,
                has_tab: facts.has_tab,
                has_lyrics: lyrics_detected.then(|| track_info::track_has_lyrics(score, index)),
                has_chords: Some(track_info::track_has_chords(track)),
                filled_measures: occupancy.filled_measures,
                fill_ratio: occupancy.fill_ratio,
                occupancy: occupancy.ranges,
            }
        })
        .collect()
}

/// The file for the viewer.
///
/// AlphaTab (frontend renderer) parses GP3–GP7 / GPX / MusicXML but does not
/// understand MSCZ, so serving MSCZ bytes verbatim leaves the viewer blank.
/// For MSCZ sessions we transcode the parsed `Song` to GPX under the same
/// filename stem (off the async workers); other sessions get their original
/// bytes back, without a copy.
pub async fn raw(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let loaded = session(&state, id).await?;
    if loaded.ext != "mscz" {
        return attachment(loaded.bytes.clone(), &loaded.file_name);
    }
    let gpx = blocking({
        let loaded = Arc::clone(&loaded);
        move || Ok(encode(&loaded.song, ExportFormat::Gpx)?)
    })
    .await?;
    attachment(gpx, &format!("{}.gpx", loaded.stem()))
}

#[derive(Deserialize)]
pub struct DownloadQuery {
    format: ExportFormat,
}

/// `GET /api/score/:id/download?format=gp5|gpx|mscz`: the score converted.
pub async fn download(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<DownloadQuery>,
) -> Result<Response, ApiError> {
    let loaded = session(&state, id).await?;
    // Encoded straight from the shared session (no copy of the song), off
    // the async workers.
    let encoded = blocking({
        let loaded = Arc::clone(&loaded);
        move || Ok(encode(&loaded.song, query.format)?)
    })
    .await?;
    attachment(
        encoded,
        &format!("{}.{}", loaded.stem(), query.format.extension()),
    )
}

/// Serve the PNG thumbnail embedded in the source MSCZ archive.
/// Returns 404 if the session was not created from an MSCZ (or the archive
/// carried no thumbnail).
pub async fn thumbnail(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let png = session(&state, id)
        .await?
        .thumbnail
        .clone()
        .ok_or_else(|| ApiError::not_found("No thumbnail available for this session"))?;

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/png")
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        .body(Body::from(png))
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// `GET /api/score/:id/info`. The track occupancy walks every measure and
/// the favorite lookup hits the database: both run off the async workers.
pub async fn info(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, ApiError> {
    let loaded = session(&state, id).await?;
    let userdata = state.userdata.clone();
    let info = blocking(move || {
        let mut info = score_info(&loaded);
        if let (Some(path), Some(userdata)) = (info.path.as_deref(), userdata) {
            info.favorite = userdata
                .connect()
                .and_then(|conn| favorites::get(&conn, path))
                .is_ok_and(|favorite| favorite.is_some());
        }
        Ok(info)
    })
    .await?;
    Ok(Json(info))
}

/// The `/info` of a session (`favorite` left `false`).
fn score_info(loaded: &LoadedFile) -> ScoreInfo {
    let meta = &loaded.score.score.metadata;
    let tracks = track_infos(loaded);

    let markers: Vec<MarkerInfo> = loaded
        .score
        .score
        .timeline
        .iter()
        .filter_map(|md| {
            md.marker.as_ref().map(|m| MarkerInfo {
                measure: md.index.0 + 1, // 1-based
                title: m.label.clone(),
            })
        })
        .collect();

    ScoreInfo {
        file_name: loaded.file_name.clone(),
        path: loaded
            .source_path
            .as_deref()
            .and_then(|path| path.to_str())
            .map(str::to_owned),
        favorite: false,
        title: meta.title.clone(),
        artist: meta.artist.clone(),
        album: meta.album.clone(),
        tempo: meta.master_tempo,
        time_signature: TimeSigInfo {
            numerator: meta.time_signature.numerator,
            denominator: meta.time_signature.denominator,
        },
        tracks,
        markers,
        has_audio: loaded.song.backing_track_audio.is_some(),
        sync_points: loaded
            .song
            .sync_points
            .iter()
            .map(|sp| SyncPointInfo {
                bar: sp.bar_index,
                bar_occurrence: sp.bar_occurrence,
                frame_offset: sp.frame_offset,
                modified_tempo: sp.modified_tempo,
            })
            .collect(),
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

/// What a `Range` request header asks of a body of a given length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ByteRange {
    /// No range, or one we ignore (bad syntax, several ranges): the whole body.
    Full,
    /// Inclusive byte offsets, both within the body.
    Partial { start: usize, end: usize },
    /// A valid range that lies past the end of the body (416).
    Unsatisfiable,
}

/// Read a `Range` header (RFC 9110 §14.2) against a body of `len` bytes.
/// Only a single `bytes=` range is honoured; anything else is ignored, which
/// the RFC allows, and the whole body is sent.
fn byte_range(header: Option<&str>, len: usize) -> ByteRange {
    let Some(spec) = header.and_then(|value| {
        let (unit, spec) = value.trim().split_once('=')?;
        unit.trim().eq_ignore_ascii_case("bytes").then_some(spec)
    }) else {
        return ByteRange::Full;
    };
    if spec.contains(',') {
        return ByteRange::Full;
    }
    let Some((first, last)) = spec.split_once('-') else {
        return ByteRange::Full;
    };
    let (first, last) = (first.trim(), last.trim());
    let parse = |text: &str| text.parse::<usize>().ok();
    match (first.is_empty(), last.is_empty()) {
        // `bytes=-n`: the last n bytes.
        (true, false) => match parse(last) {
            Some(0) => ByteRange::Unsatisfiable,
            Some(_) if len == 0 => ByteRange::Unsatisfiable,
            Some(suffix) => ByteRange::Partial {
                start: len.saturating_sub(suffix),
                end: len - 1,
            },
            None => ByteRange::Full,
        },
        // `bytes=a-`: from a to the end.
        (false, true) => match parse(first) {
            Some(start) if start >= len => ByteRange::Unsatisfiable,
            Some(start) => ByteRange::Partial {
                start,
                end: len - 1,
            },
            None => ByteRange::Full,
        },
        // `bytes=a-b`: an end past the body is clamped to it.
        (false, false) => match (parse(first), parse(last)) {
            (Some(start), Some(end)) if start <= end => {
                if start >= len {
                    ByteRange::Unsatisfiable
                } else {
                    ByteRange::Partial {
                        start,
                        end: end.min(len - 1),
                    }
                }
            }
            _ => ByteRange::Full,
        },
        (true, true) => ByteRange::Full,
    }
}

/// Serve the embedded backing-track audio (MP3) for a GP7/GP8 session.
/// Returns 404 when the score carries no audio. Honours a single-range
/// `Range` header (206 / 416), which Safari needs to play and seek.
pub async fn audio(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let loaded = session(&state, id).await?;
    if loaded.song.backing_track_audio.is_none() {
        return Err(ApiError::not_found("No embedded audio for this session"));
    }
    // A view into the session's audio: no copy, even of a range.
    let mp3 = Bytes::from_owner(BackingTrack(loaded));
    let len = mp3.len();
    let range = byte_range(
        headers
            .get(header::RANGE)
            .and_then(|value| value.to_str().ok()),
        len,
    );

    let builder = Response::builder()
        .header(header::CONTENT_TYPE, "audio/mpeg")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        // Keep `CompressionLayer` off: a compressed body wouldn't match the
        // byte offsets in `Content-Range` (and MP3 doesn't compress anyway).
        .header(header::CONTENT_ENCODING, "identity");
    let response = match range {
        ByteRange::Full => builder.status(StatusCode::OK).body(Body::from(mp3)),
        ByteRange::Partial { start, end } => builder
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"))
            .body(Body::from(mp3.slice(start..=end))),
        ByteRange::Unsatisfiable => builder
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{len}"))
            .body(Body::empty()),
    };
    response.map_err(|e| ApiError::internal(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scores::{LoadedFile, load_file_from_disk};
    use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;

    fn fixture(name: &str) -> LoadedFile {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name);
        load_file_from_disk(&path).unwrap_or_else(|err| panic!("{name}: {err:#}"))
    }

    fn infos(name: &str) -> Vec<TrackInfo> {
        track_infos(&fixture(name))
    }

    #[test]
    fn demo_tracks_report_their_content() {
        let tracks = infos("Demo v5.gp5");
        assert_eq!(tracks.len(), 5);
        let (rhythm, melody, bass, drums) = (&tracks[0], &tracks[2], &tracks[3], &tracks[4]);

        assert_eq!(rhythm.has_chords, Some(true));
        assert_eq!(rhythm.has_lyrics, Some(false));
        assert_eq!(
            rhythm.tuning,
            vec![40, 45, 50, 55, 59, 64],
            "low string first"
        );
        assert_eq!(rhythm.tuning_name, Some("Standard"));
        assert!(rhythm.has_tab && !rhythm.is_percussion);

        // GP5 lyrics bound to track 3 (1-based).
        assert_eq!(melody.has_lyrics, Some(true));
        assert_eq!(melody.has_chords, Some(false));

        assert_eq!(bass.tuning, vec![28, 33, 38, 43]);
        assert_eq!(bass.tuning_name, Some("Standard"));
        assert_eq!(bass.string_count, 4);

        assert!(drums.is_percussion && !drums.has_tab);
        assert_eq!(drums.string_count, 0);
        assert!(drums.tuning.is_empty());
        assert_eq!(drums.tuning_name, None);
    }

    #[test]
    fn a_solo_part_fills_few_measures() {
        let tracks = infos("Demo v5.gp5");
        let melody = &tracks[2];
        assert_eq!(melody.filled_measures, 4);
        assert!((melody.fill_ratio - 4.0 / 49.0).abs() < 1e-6);
        let covered: u16 = melody
            .occupancy
            .iter()
            .map(|[first, last]| last - first + 1)
            .sum();
        assert_eq!(covered, melody.filled_measures);
        assert!(
            melody
                .occupancy
                .windows(2)
                .all(|pair| pair[0][1] + 1 < pair[1][0]),
            "ranges are ordered and apart: {:?}",
            melody.occupancy
        );
        // The rhythm guitar plays much more of the song.
        assert!(tracks[0].filled_measures > melody.filled_measures);
    }

    #[test]
    fn gp7_tunings_are_named() {
        let bass = &infos("slur-notes-effect-mask.gp")[0];
        assert_eq!((bass.string_count, bass.tuning_name), (4, Some("Standard")));
        assert_eq!(
            infos("beams-stems-ledger-lines.gp")[0].tuning_name,
            Some("DADGAD")
        );
        assert_eq!(infos("fret-diagram.gp")[0].tuning_name, Some("Standard"));
        assert_eq!(infos("fret-diagram.gp")[0].string_count, 7);
        assert_eq!(infos("high-pitch.gp")[0].tuning_name, None);
    }

    #[test]
    fn gp7_chords_and_lyrics_are_detected() {
        assert_eq!(infos("fret-diagram.gp")[0].has_chords, Some(true));
        assert_eq!(infos("test.gp")[0].has_lyrics, Some(true));
        let plain = &infos("let-ring.gp")[0];
        assert_eq!(
            (plain.has_lyrics, plain.has_chords),
            (Some(false), Some(false))
        );
        assert_eq!(plain.fill_ratio, 1.0);
        assert_eq!(plain.occupancy, vec![[1, 1]]);
    }

    #[test]
    fn mscz_sessions_cannot_tell_lyrics() {
        let mut loaded = fixture("test.gp");
        loaded.ext = "mscz".to_string();
        let tracks = track_infos(&loaded);
        assert_eq!(tracks[0].has_lyrics, None);
        assert_eq!(tracks[0].has_chords, Some(false));
    }

    #[test]
    fn capo_comes_from_the_track() {
        let source = fixture("let-ring.gp");
        let mut song = source.song.clone();
        song.tracks[0].offset = 3;
        let score = legacy_song_to_loaded_score(&song);
        let loaded = LoadedFile::new(
            source.bytes.clone(),
            song,
            score,
            source.file_name.clone(),
            source.ext.clone(),
            Some((7, 0, 0)),
        );
        assert_eq!(track_infos(&loaded)[0].capo, 3);
        assert_eq!(infos("let-ring.gp")[0].capo, 0);
    }

    #[test]
    fn track_info_json_shape() {
        let json = serde_json::to_value(&infos("Demo v5.gp5")[4]).expect("serialize");
        for key in [
            "index",
            "name",
            "string_count",
            "tuning",
            "tuning_name",
            "capo",
            "is_percussion",
            "has_tab",
            "has_lyrics",
            "has_chords",
            "filled_measures",
            "fill_ratio",
            "occupancy",
        ] {
            assert!(json.get(key).is_some(), "missing {key}: {json}");
        }
        assert!(json["tuning_name"].is_null());
        assert!(json["occupancy"].is_array());
    }

    // ── Range requests on /audio ─────────────────────────────────────────────

    #[test]
    fn byte_ranges_follow_rfc_9110() {
        let partial = |start, end| ByteRange::Partial { start, end };
        assert_eq!(byte_range(None, 100), ByteRange::Full);
        assert_eq!(byte_range(Some("bytes=0-9"), 100), partial(0, 9));
        assert_eq!(byte_range(Some("bytes=90-"), 100), partial(90, 99));
        assert_eq!(byte_range(Some("bytes=-10"), 100), partial(90, 99));
        // A suffix longer than the body is the whole body.
        assert_eq!(byte_range(Some("bytes=-500"), 100), partial(0, 99));
        // An end past the body is clamped.
        assert_eq!(byte_range(Some("bytes=50-500"), 100), partial(50, 99));
        // Unit and spaces are lenient.
        assert_eq!(byte_range(Some(" BYTES = 1 - 2 "), 100), partial(1, 2));
    }

    #[test]
    fn unsatisfiable_and_ignored_ranges() {
        assert_eq!(
            byte_range(Some("bytes=100-"), 100),
            ByteRange::Unsatisfiable
        );
        assert_eq!(
            byte_range(Some("bytes=100-200"), 100),
            ByteRange::Unsatisfiable
        );
        assert_eq!(byte_range(Some("bytes=-0"), 100), ByteRange::Unsatisfiable);
        assert_eq!(byte_range(Some("bytes=0-"), 0), ByteRange::Unsatisfiable);
        assert_eq!(byte_range(Some("bytes=-5"), 0), ByteRange::Unsatisfiable);
        // Syntax we don't honour: the whole body, as the RFC allows.
        for header in [
            "bytes=0-1,5-6",
            "items=0-1",
            "bytes=5-2",
            "bytes=a-b",
            "bytes=-",
            "bytes",
        ] {
            assert_eq!(byte_range(Some(header), 100), ByteRange::Full, "{header}");
        }
    }

    /// A state holding one session whose song carries `audio`.
    async fn state_with_audio(audio: Option<Vec<u8>>) -> (AppState, Uuid) {
        let song = guitarpro::Song {
            backing_track_audio: audio,
            ..guitarpro::Song::default()
        };
        let score = legacy_song_to_loaded_score(&song);
        let file = LoadedFile::new(
            Bytes::new(),
            song,
            score,
            "a.gp".to_owned(),
            "gp".to_owned(),
            Some((7, 0, 0)),
        );
        let state = AppState::new("/".into());
        let id = Uuid::new_v4();
        state.sessions.insert(id, file).await;
        (state, id)
    }

    async fn audio_response(state: &AppState, id: Uuid, range: Option<&str>) -> Response {
        let mut headers = HeaderMap::new();
        if let Some(range) = range.and_then(|range| range.parse().ok()) {
            headers.insert(header::RANGE, range);
        }
        match audio(State(state.clone()), Path(id), headers).await {
            Ok(response) => response,
            Err(err) => err.into_response(),
        }
    }

    async fn body_of(response: Response) -> Vec<u8> {
        axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .map(|bytes| bytes.to_vec())
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn audio_serves_the_whole_track_or_a_range() {
        let mp3: Vec<u8> = (0..=99).collect();
        let (state, id) = state_with_audio(Some(mp3.clone())).await;

        let full = audio_response(&state, id, None).await;
        assert_eq!(full.status(), StatusCode::OK);
        assert_eq!(full.headers()[header::ACCEPT_RANGES], "bytes");
        assert_eq!(full.headers()[header::CONTENT_ENCODING], "identity");
        assert_eq!(body_of(full).await, mp3);

        let part = audio_response(&state, id, Some("bytes=10-19")).await;
        assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(part.headers()[header::CONTENT_RANGE], "bytes 10-19/100");
        assert_eq!(body_of(part).await, mp3[10..=19]);

        let past = audio_response(&state, id, Some("bytes=200-")).await;
        assert_eq!(past.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(past.headers()[header::CONTENT_RANGE], "bytes */100");
        assert!(body_of(past).await.is_empty());
    }

    #[tokio::test]
    async fn audio_is_404_without_a_track_or_a_session() {
        let (state, id) = state_with_audio(None).await;
        assert_eq!(
            audio_response(&state, id, None).await.status(),
            StatusCode::NOT_FOUND
        );
        let unknown = Uuid::new_v4();
        assert_eq!(
            audio_response(&state, unknown, None).await.status(),
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn the_backing_track_view_is_the_session_audio() {
        let song = guitarpro::Song {
            backing_track_audio: Some(vec![7, 8, 9]),
            ..guitarpro::Song::default()
        };
        let score = legacy_song_to_loaded_score(&song);
        let file = std::sync::Arc::new(LoadedFile::new(
            Bytes::new(),
            song,
            score,
            "a.gp".to_owned(),
            "gp".to_owned(),
            None,
        ));
        let view = Bytes::from_owner(BackingTrack(file));
        assert_eq!(&view[..], &[7, 8, 9]);
        assert_eq!(&view.slice(1..)[..], &[8, 9]);
    }
}
