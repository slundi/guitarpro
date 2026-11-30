//! `POST /api/score/:id/extract`: a copy of the score with only some tracks.

use std::collections::HashSet;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::response::Response;
use guitarpro::Song;
use serde::Deserialize;
use uuid::Uuid;

use crate::api::{attachment, blocking, session};
use crate::error::ApiError;
use crate::scores::{ExportFormat, encode};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct ExtractRequest {
    /// 0-based track indices to keep (or exclude when invert=true)
    tracks: Vec<usize>,
    #[serde(default)]
    invert: bool,
    format: ExportFormat,
}

pub async fn handler(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<ExtractRequest>,
) -> Result<Response, ApiError> {
    let loaded = session(&state, id).await?;
    let keep = selection(&req.tracks, req.invert, loaded.song.tracks.len())?;

    // The song is copied (it's changed) and encoded off the async workers.
    let format = req.format;
    let encoded = blocking({
        let loaded = Arc::clone(&loaded);
        move || {
            let mut song = loaded.song.clone();
            keep_tracks(&mut song, &keep);
            Ok(encode(&song, format)?)
        }
    })
    .await?;

    attachment(
        encoded,
        &format!("{}_extracted.{}", loaded.stem(), format.extension()),
    )
}

/// Which of `total` tracks to keep: those in `tracks`, or all the others
/// with `invert`. Refuses an empty selection, an index out of range and a
/// selection that keeps nothing.
fn selection(tracks: &[usize], invert: bool, total: usize) -> Result<Vec<bool>, ApiError> {
    if tracks.is_empty() && !invert {
        return Err(ApiError::bad_request(
            "No tracks selected",
            "tracks must not be empty when invert is false",
        ));
    }
    if let Some(index) = tracks.iter().find(|&&index| index >= total) {
        return Err(ApiError::bad_request(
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
        return Err(ApiError::bad_request(
            "Empty result",
            "The given selection leaves no tracks in the output",
        ));
    }
    Ok(keep)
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
    use crate::scores::load_file_from_disk;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;

    /// `Demo v5.gp5`: 5 tracks, lyrics on track 3 ("Melody").
    fn demo() -> Song {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        match load_file_from_disk(&path) {
            Ok(loaded) => loaded.song,
            Err(err) => panic!("Demo v5.gp5: {err}"),
        }
    }

    fn keep_only(indices: &[usize], total: usize) -> Vec<bool> {
        (0..total).map(|index| indices.contains(&index)).collect()
    }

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
    fn an_extracted_gpx_keeps_the_lyrics_on_their_track() -> Result<(), crate::error::ServiceError>
    {
        let mut song = demo();
        keep_tracks(&mut song, &keep_only(&[2, 4], 5));
        let bytes = encode(&song, ExportFormat::Gpx)?;
        let reread = crate::scores::session_from_bytes(bytes.into(), "out.gpx".to_owned())?;
        let has_lyrics: Vec<bool> = (0..reread.score.score.tracks.len())
            .map(|index| crate::track_info::track_has_lyrics(&reread.score.score, index))
            .collect();
        assert_eq!(has_lyrics, [true, false]);
        Ok(())
    }

    fn status(result: Result<Vec<bool>, ApiError>) -> Option<StatusCode> {
        result.err().map(|err| err.into_response().status())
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
    fn bad_selections_are_refused() {
        assert_eq!(
            status(selection(&[], false, 3)),
            Some(StatusCode::BAD_REQUEST)
        );
        assert_eq!(
            status(selection(&[3], false, 3)),
            Some(StatusCode::BAD_REQUEST)
        );
        assert_eq!(
            status(selection(&[0, 1], true, 2)),
            Some(StatusCode::BAD_REQUEST)
        );
    }
}
