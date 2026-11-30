use std::collections::HashSet;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::response::Response;
use guitarpro::Song;
use guitarpro::convert::mscz::loaded_score_to_mscx;
use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::io::mscz::write_mscz;
use guitarpro::model::mscz::{MsczArchive, MsczEntry, MsczFile};
use serde::Deserialize;
use uuid::Uuid;

use crate::api::{attachment, blocking, session};
use crate::error::ApiError;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct ExtractRequest {
    /// 0-based track indices to keep (or exclude when invert=true)
    tracks: Vec<usize>,
    #[serde(default)]
    invert: bool,
    format: ExtractFormat,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ExtractFormat {
    Gp5,
    Gpx,
    Mscz,
}

pub async fn handler(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<ExtractRequest>,
) -> Result<Response, ApiError> {
    let loaded = session(&state, id).await?;
    let total = loaded.song.tracks.len();

    if req.tracks.is_empty() && !req.invert {
        return Err(ApiError::bad_request(
            "No tracks selected",
            "tracks must not be empty when invert is false",
        ));
    }

    for &idx in &req.tracks {
        if idx >= total {
            return Err(ApiError::bad_request(
                "Invalid track index",
                format!(
                    "index {idx} out of range (score has {total} track(s), indices 0..{})",
                    total.saturating_sub(1)
                ),
            ));
        }
    }

    let selected: HashSet<usize> = req.tracks.iter().copied().collect();

    let keep: Vec<bool> = (0..total)
        .map(|i| {
            if req.invert {
                !selected.contains(&i)
            } else {
                selected.contains(&i)
            }
        })
        .collect();

    let kept = keep.iter().filter(|&&k| k).count();
    if kept == 0 {
        return Err(ApiError::bad_request(
            "Empty result",
            "The given selection leaves no tracks in the output",
        ));
    }

    // The song is copied (it's changed) and encoded off the async workers.
    let format = req.format;
    let (encoded, ext) = blocking({
        let loaded = Arc::clone(&loaded);
        move || {
            let mut song = loaded.song.clone();
            keep_tracks(&mut song, &keep);
            // The session parsed fine, so failing to encode it is the
            // server's fault.
            let encode_failed = |err: String| ApiError::internal(format!("Encode failed: {err}"));
            Ok(match format {
                ExtractFormat::Gp5 => (
                    song.write((5, 1, 0), None)
                        .map_err(|e| encode_failed(e.to_string()))?,
                    "gp5",
                ),
                ExtractFormat::Gpx => (
                    song.write_gpx().map_err(|e| encode_failed(e.to_string()))?,
                    "gpx",
                ),
                ExtractFormat::Mscz => (
                    encode_song_as_mscz(&song).map_err(|e| encode_failed(e.to_string()))?,
                    "mscz",
                ),
            })
        }
    })
    .await?;

    let file_name = loaded.file_name.as_str();
    let stem = file_name.rsplit_once('.').map_or(file_name, |(s, _)| s);
    let download_name = format!("{stem}_extracted.{ext}");

    attachment(encoded, &download_name)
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

/// Repackage a legacy `Song` as an MSCZ archive with a minimal
/// `META-INF/container.xml` + `score.mscx`. Mirrors the helper used by the
/// `/download?format=mscz` endpoint so both paths produce identical output
/// shape.
fn encode_song_as_mscz(song: &Song) -> anyhow::Result<Vec<u8>> {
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
    write_mscz(&file).map_err(|e| anyhow::anyhow!("MSCZ write failed: {e}"))
}
