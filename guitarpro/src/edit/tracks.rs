//! Changes to a song's list of tracks: their order.
//!
//! A track keeps everything of its own when it moves (notes, instrument,
//! MIDI channel, GPIF lyrics and diagrams); what points at a track by its
//! place follows it: each track's and bar's number, and the GP3–5 lyrics'
//! `track_choice`.

use thiserror::Error;

use crate::model::legacy::song::Song;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TrackEditError {
    #[error("the order names {given} tracks, the song has {count}")]
    WrongLength { given: usize, count: usize },
    #[error("track {track} is not in the song")]
    NoSuchTrack { track: usize },
    #[error("track {track} is named twice in the order")]
    Repeated { track: usize },
}

/// For each track of the song before an edit, where it is after (`None`: it
/// was removed).
pub type TrackRemap = Vec<Option<usize>>;

/// Puts the song's tracks in `order`: `order[new] = old`, every track named
/// once. Returns where each track went (`remap[old] = Some(new)`).
pub fn reorder_tracks(song: &mut Song, order: &[usize]) -> Result<TrackRemap, TrackEditError> {
    let count = song.tracks.len();
    if order.len() != count {
        return Err(TrackEditError::WrongLength {
            given: order.len(),
            count,
        });
    }
    let mut remap: TrackRemap = vec![None; count];
    for (new, &old) in order.iter().enumerate() {
        let slot = remap
            .get_mut(old)
            .ok_or(TrackEditError::NoSuchTrack { track: old })?;
        if slot.is_some() {
            return Err(TrackEditError::Repeated { track: old });
        }
        *slot = Some(new);
    }

    let mut taken: Vec<_> = std::mem::take(&mut song.tracks)
        .into_iter()
        .map(Some)
        .collect();
    song.tracks = order
        .iter()
        .filter_map(|&old| taken.get_mut(old).and_then(Option::take))
        .collect();
    renumber(song);

    // 1-based; 0 (or 255, -1 as read) names no track and stays so.
    let choice = usize::from(song.lyrics.track_choice);
    if let Some(Some(new)) = choice.checked_sub(1).and_then(|old| remap.get(old)) {
        song.lyrics.track_choice = u8::try_from(new + 1).unwrap_or(u8::MAX);
    }
    Ok(remap)
}

/// Each track's number (1-based) and its bars' track index from its place.
fn renumber(song: &mut Song) {
    for (index, track) in song.tracks.iter_mut().enumerate() {
        track.number = i32::try_from(index + 1).unwrap_or(i32::MAX);
        for measure in &mut track.measures {
            measure.track_index = index;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::legacy::measure::Measure;
    use crate::model::legacy::track::Track;

    fn song(names: &[&str]) -> Song {
        let tracks = names
            .iter()
            .enumerate()
            .map(|(index, name)| Track {
                number: i32::try_from(index + 1).unwrap_or(0),
                name: (*name).to_owned(),
                channel_index: index * 2,
                measures: vec![
                    Measure {
                        track_index: index,
                        ..Measure::default()
                    };
                    2
                ],
                ..Track::default()
            })
            .collect();
        Song {
            tracks,
            ..Song::default()
        }
    }

    fn names(song: &Song) -> Vec<&str> {
        song.tracks
            .iter()
            .map(|track| track.name.as_str())
            .collect()
    }

    /// Each track's name, number and channel, and its bars' track index.
    fn snapshot(song: &Song) -> Vec<(String, i32, usize, Vec<usize>)> {
        song.tracks
            .iter()
            .map(|track| {
                (
                    track.name.clone(),
                    track.number,
                    track.channel_index,
                    track
                        .measures
                        .iter()
                        .map(|measure| measure.track_index)
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    fn tracks_move_with_their_channel_and_numbers_follow_the_place() {
        let mut song = song(&["Lead", "Rhythm", "Bass"]);
        let remap = reorder_tracks(&mut song, &[2, 0, 1]);
        assert_eq!(remap, Ok(vec![Some(1), Some(2), Some(0)]));
        assert_eq!(names(&song), ["Bass", "Lead", "Rhythm"]);
        assert_eq!(
            song.tracks
                .iter()
                .map(|track| (track.number, track.channel_index))
                .collect::<Vec<_>>(),
            [(1, 4), (2, 0), (3, 2)]
        );
        assert!(song.tracks.iter().enumerate().all(|(index, track)| {
            track
                .measures
                .iter()
                .all(|measure| measure.track_index == index)
        }));
    }

    #[test]
    fn the_lyrics_track_follows() {
        let mut song = song(&["Voice", "Guitar", "Bass"]);
        song.lyrics.track_choice = 1;
        reorder_tracks(&mut song, &[1, 2, 0]).ok();
        assert_eq!(song.lyrics.track_choice, 3);

        for none in [0, 255] {
            let mut song = self::song(&["Voice", "Guitar"]);
            song.lyrics.track_choice = none;
            reorder_tracks(&mut song, &[1, 0]).ok();
            assert_eq!(song.lyrics.track_choice, none);
        }
    }

    #[test]
    fn the_same_order_changes_nothing() {
        let mut song = song(&["A", "B"]);
        let before = snapshot(&song);
        assert_eq!(
            reorder_tracks(&mut song, &[0, 1]),
            Ok(vec![Some(0), Some(1)])
        );
        assert_eq!(snapshot(&song), before);
    }

    #[test]
    fn an_order_that_isn_t_one_of_the_tracks_is_refused() {
        let mut song = song(&["A", "B", "C"]);
        let before = snapshot(&song);
        assert_eq!(
            reorder_tracks(&mut song, &[0, 1]),
            Err(TrackEditError::WrongLength { given: 2, count: 3 })
        );
        assert_eq!(
            reorder_tracks(&mut song, &[0, 1, 3]),
            Err(TrackEditError::NoSuchTrack { track: 3 })
        );
        assert_eq!(
            reorder_tracks(&mut song, &[0, 2, 0]),
            Err(TrackEditError::Repeated { track: 0 })
        );
        assert_eq!(snapshot(&song), before);
    }
}
