//! Score session endpoints: opening (by path or upload) is in `open.rs` and
//! `upload.rs`; these read from or write out an open session.

use axum::Json;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use super::attachment;
use super::extract::Session;
use crate::http::error::ApiError;
use crate::service::abc::{AbcText, abc_text};
use crate::service::blocking;
use crate::service::error::ServiceError;
use crate::service::lyrics_export::{LyricsFrom, parse_pairs};
use crate::service::score_file::ExportFormat;
use crate::service::scores::{Download, ExportChoices};
use crate::state::AppState;
use guitarpro::audio::midi_export::ChannelMix;
use guitarpro::convert::abc::AbcOptions;

/// `GET /api/score/:id/raw`: the file for the viewer.
pub async fn raw(State(state): State<AppState>, session: Session) -> Result<Response, ApiError> {
    let file = state.scores.viewer_file(session.into_inner()).await?;
    attachment(file.bytes, &file.file_name)
}

#[derive(Deserialize)]
pub struct DownloadQuery {
    format: ExportFormat,
    /// The tracks written, 0-based (`2,0`); every track when empty.
    #[serde(default)]
    tracks: String,
    /// MIDI: write the lyrics of the tracks that sing them.
    #[serde(default)]
    lyrics: bool,
    /// Lyrics shown on other tracks, as `target:source` pairs (`2:0,3:0`).
    #[serde(default)]
    lyrics_from: String,
}

/// The header telling what became of lyrics put on other tracks (a JSON
/// `LyricsNotice`), when some were asked for.
pub const LYRICS_NOTICE_HEADER: &str = "x-lyrics-notice";

/// The file as an attachment, with the lyrics notice when there is one.
fn download_response(file: Download) -> Result<Response, ApiError> {
    let mut response = attachment(file.bytes, &file.file_name)?;
    if let Some(notice) = file.lyrics {
        let json =
            serde_json::to_string(&notice).map_err(|err| ApiError::internal(err.to_string()))?;
        let value =
            HeaderValue::from_str(&json).map_err(|err| ApiError::internal(err.to_string()))?;
        response.headers_mut().insert(LYRICS_NOTICE_HEADER, value);
    }
    Ok(response)
}

/// `GET /api/score/:id/download?format=gp5|gpx|mscz|mid|pdf|ly[&tracks=2,0]
/// [&lyrics=true][&lyrics_from=2:0]`: the score converted. MIDI, PDF and
/// LilyPond files have the tracks in the order given.
pub async fn download(
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<DownloadQuery>,
) -> Result<Response, ApiError> {
    let choices = ExportChoices {
        lyrics: query.lyrics,
        lyrics_from: parse_pairs(&query.lyrics_from)?,
        ..ExportChoices::default()
    };
    let file = state
        .scores
        .export(
            session.into_inner(),
            parse_tracks(&query.tracks)?,
            query.format,
            choices,
        )
        .await?;
    download_response(file)
}

#[derive(Deserialize)]
pub struct AbcQuery {
    /// The one track to write, 0-based; every pitched track without it.
    track: Option<usize>,
}

/// `GET /api/score/:id/abc[?track=2]`: the melody as ABC text, with what
/// of the score the tune doesn't have.
pub async fn abc(
    session: Session,
    Query(query): Query<AbcQuery>,
) -> Result<Json<AbcText>, ApiError> {
    let file = session.into_inner();
    let options = AbcOptions {
        track: query.track,
        ..AbcOptions::default()
    };
    let written = blocking(move || abc_text(&file.score, &options)).await?;
    Ok(Json(written))
}

/// Comma-separated 0-based track indices.
fn parse_tracks(list: &str) -> Result<Vec<usize>, ServiceError> {
    list.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.parse().map_err(|_| {
                ServiceError::invalid(
                    "Invalid track index",
                    format!("'{part}' isn't a track index"),
                )
            })
        })
        .collect()
}

#[derive(Deserialize)]
pub struct ExtractRequest {
    /// 0-based track indices to keep (or exclude when invert=true); a
    /// MIDI file has them in this order
    tracks: Vec<usize>,
    #[serde(default)]
    invert: bool,
    format: ExportFormat,
    /// MIDI: write the lyrics of the tracks that sing them.
    #[serde(default)]
    lyrics: bool,
    /// MIDI: semitones to move the pitched notes by (−12 to 12).
    #[serde(default)]
    transpose: i8,
    /// MIDI: the mixer's volume and pan (0–127) of some tracks, set
    /// instead of the file's.
    #[serde(default)]
    mix: Vec<MixEntry>,
    /// Lyrics shown on other tracks than theirs, written so (any format).
    #[serde(default)]
    lyrics_from: Vec<LyricsFrom>,
}

/// One track of [`ExtractRequest::mix`].
#[derive(Deserialize)]
pub struct MixEntry {
    /// 0-based score track index.
    track: usize,
    volume: u8,
    pan: u8,
}

/// `POST /api/score/:id/extract`: a copy of the score with only some tracks.
pub async fn extract(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<ExtractRequest>,
) -> Result<Response, ApiError> {
    let choices = ExportChoices {
        lyrics: req.lyrics,
        lyrics_from: req.lyrics_from,
        transpose: req.transpose,
        mix: req
            .mix
            .iter()
            .map(|entry| {
                let levels = ChannelMix {
                    volume: entry.volume,
                    pan: entry.pan,
                };
                (entry.track, levels)
            })
            .collect(),
    };
    let file = state
        .scores
        .extract(
            session.into_inner(),
            req.tracks,
            req.invert,
            req.format,
            choices,
        )
        .await?;
    download_response(file)
}

/// `GET /api/score/:id/thumbnail`: the PNG embedded in the source MSCZ;
/// 404 for another format or an archive without one.
pub async fn thumbnail(
    State(state): State<AppState>,
    session: Session,
) -> Result<Response, ApiError> {
    let png = state.scores.thumbnail(&session)?;
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/png")
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        .body(Body::from(png))
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// `GET /api/score/:id/info`.
pub async fn info(
    State(state): State<AppState>,
    session: Session,
) -> Result<impl IntoResponse, ApiError> {
    Ok(Json(state.scores.info(session.into_inner()).await?))
}

/// What a `Range` request header asks of a body of a given length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ByteRange {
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
pub(crate) fn byte_range(header: Option<&str>, len: usize) -> ByteRange {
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

/// `GET /api/score/:id/audio`: the embedded backing track (MP3), 404 when
/// the score carries none. Honours a single-range `Range` header (206 /
/// 416), which Safari needs to play and seek.
pub async fn audio(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let mp3 = state.scores.backing_track(session.into_inner())?;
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
    use crate::service::score_file::LoadedFile;
    use axum::body::Bytes;
    use axum::http::Request;
    use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
    use tower::ServiceExt;
    use uuid::Uuid;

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

    /// `GET /api/score/{id}/audio` through the real router.
    async fn audio_response(state: &AppState, id: Uuid, range: Option<&str>) -> Response {
        let mut request = Request::get(format!("/api/score/{id}/audio"));
        if let Some(range) = range {
            request = request.header(header::RANGE, range);
        }
        crate::http::api_routes()
            .with_state(state.clone())
            .oneshot(request.body(Body::empty()).unwrap_or_default())
            .await
            .unwrap_or_else(|never| match never {})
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

    /// `POST /api/score/{id}/extract` with `body` through the real router.
    async fn extract_response(state: &AppState, id: Uuid, body: &str) -> Response {
        let request = Request::post(format!("/api/score/{id}/extract"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap_or_default();
        crate::http::api_routes()
            .with_state(state.clone())
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {})
    }

    #[tokio::test]
    async fn a_midi_extract_takes_the_mixers_volume_and_pan()
    -> Result<(), crate::service::error::ServiceError> {
        let state = AppState::new("/".into());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        let id = state.scores.preload(&path).await?.id;
        let mixed = extract_response(
            &state,
            id,
            r#"{"tracks":[1],"format":"mid","mix":[{"track":1,"volume":21,"pan":100}]}"#,
        )
        .await;
        assert_eq!(mixed.status(), StatusCode::OK);
        let bytes = body_of(mixed).await;
        let control = |controller: u8, value: u8| {
            bytes
                .windows(3)
                .any(|event| event[0] & 0xf0 == 0xb0 && event[1..] == [controller, value])
        };
        assert!(control(7, 21));
        assert!(control(10, 100));

        let loud = extract_response(
            &state,
            id,
            r#"{"tracks":[1],"format":"mid","mix":[{"track":1,"volume":128,"pan":64}]}"#,
        )
        .await;
        assert_eq!(loud.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }

    #[tokio::test]
    async fn lyrics_from_another_track_come_with_a_notice()
    -> Result<(), crate::service::error::ServiceError> {
        let state = AppState::new("/".into());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        let id = state.scores.preload(&path).await?.id;
        let shown = extract_response(
            &state,
            id,
            r#"{"tracks":[0],"format":"gp5","lyrics_from":[{"target":0,"source":2}]}"#,
        )
        .await;
        assert_eq!(shown.status(), StatusCode::OK);
        let notice: serde_json::Value =
            serde_json::from_slice(shown.headers()[LYRICS_NOTICE_HEADER].as_bytes())
                .unwrap_or_default();
        assert_eq!(notice["copied"], 9);
        assert_eq!(notice["kept_source"], false);

        // Without: no header.
        let plain = extract_response(&state, id, r#"{"tracks":[0],"format":"gp5"}"#).await;
        assert!(!plain.headers().contains_key(LYRICS_NOTICE_HEADER));

        // A drum track can't take them; the link form must be pairs.
        let drums = extract_response(
            &state,
            id,
            r#"{"tracks":[4],"format":"gpx","lyrics_from":[{"target":4,"source":2}]}"#,
        )
        .await;
        assert_eq!(drums.status(), StatusCode::BAD_REQUEST);
        let request = Request::get(format!(
            "/api/score/{id}/download?format=gpx&lyrics_from=0-2"
        ))
        .body(Body::empty())
        .unwrap_or_default();
        let bad_link = crate::http::api_routes()
            .with_state(state.clone())
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});
        assert_eq!(bad_link.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }

    #[tokio::test]
    async fn abc_of_a_session_comes_with_its_losses()
    -> Result<(), crate::service::error::ServiceError> {
        let state = AppState::new("/".into());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        let id = state.scores.preload(&path).await?.id;
        let get = |query: &str| {
            let request = Request::get(format!("/api/score/{id}/abc{query}"))
                .body(Body::empty())
                .unwrap_or_default();
            let app = crate::http::api_routes().with_state(state.clone());
            async move {
                app.oneshot(request)
                    .await
                    .unwrap_or_else(|never| match never {})
            }
        };
        let all = get("").await;
        assert_eq!(all.status(), StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&body_of(all).await).unwrap_or_default();
        assert!(
            body["text"]
                .as_str()
                .is_some_and(|text| text.contains("\nV:2"))
        );
        assert!(
            body["losses"]
                .as_array()
                .is_some_and(|losses| losses.iter().any(|loss| loss["name"] == "tab"))
        );
        assert_eq!(get("?track=0").await.status(), StatusCode::OK);
        assert_eq!(get("?track=99").await.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }
}
