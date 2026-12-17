//! Changes to a song's list of tracks: their order, and removing some.
//!
//! A track keeps everything of its own when it moves (notes, instrument,
//! MIDI channel, GPIF lyrics and diagrams) and takes it along when it's
//! removed; what points at a track by its place follows it: each track's
//! and bar's number, and the GP3–5 lyrics' `track_choice` (the song's
//! lyrics go with their track when it's removed).

use thiserror::Error;

use crate::model::legacy::beat::Beat;
use crate::model::legacy::measure::Measure;
use crate::model::legacy::mix_table::{MixTableChange, MixTableItem};
use crate::model::legacy::song::Song;
use crate::model::legacy::track::Track;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TrackEditError {
    #[error("the order names {given} tracks, the song has {count}")]
    WrongLength { given: usize, count: usize },
    #[error("track {track} is not in the song")]
    NoSuchTrack { track: usize },
    #[error("track {track} is named twice")]
    Repeated { track: usize },
    #[error("no track to remove")]
    NothingToRemove,
    #[error("a song keeps at least one track")]
    AllTracks,
}

/// For each track of the song before an edit, where it is after (`None`: it
/// was removed).
pub type TrackRemap = Vec<Option<usize>>;

/// What [`remove_tracks`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovedTracks {
    pub remap: TrackRemap,
    /// The song's GP3–5 lyrics were on a removed track: they're gone too.
    pub lyrics_dropped: bool,
    /// Tempo changes of removed tracks' beats (GP3–5 mix tables) put on
    /// a kept track's beat.
    pub tempos_moved: usize,
    /// The kept tracks they went to (indexes after), in order.
    pub tempo_tracks: Vec<usize>,
    /// Those no kept track had a beat for (its bar empty everywhere).
    pub tempos_lost: usize,
}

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
    apply_remap(song, &remap);
    Ok(remap)
}

/// Removes the song's tracks `tracks` (indexes, each once; never all of
/// them); the others keep their order.
pub fn remove_tracks(song: &mut Song, tracks: &[usize]) -> Result<RemovedTracks, TrackEditError> {
    let count = song.tracks.len();
    if tracks.is_empty() {
        return Err(TrackEditError::NothingToRemove);
    }
    let mut removed = vec![false; count];
    for &track in tracks {
        let slot = removed
            .get_mut(track)
            .ok_or(TrackEditError::NoSuchTrack { track })?;
        if *slot {
            return Err(TrackEditError::Repeated { track });
        }
        *slot = true;
    }
    if tracks.len() == count {
        return Err(TrackEditError::AllTracks);
    }
    let mut kept = 0;
    let remap: TrackRemap = removed
        .iter()
        .map(|&gone| {
            (!gone).then(|| {
                kept += 1;
                kept - 1
            })
        })
        .collect();
    let tempos = move_tempos(song, &removed);
    let lyrics_dropped = apply_remap(song, &remap);
    let mut tempo_tracks: Vec<usize> = tempos
        .targets
        .iter()
        .filter_map(|&old| remap.get(old).copied().flatten())
        .collect();
    tempo_tracks.sort_unstable();
    tempo_tracks.dedup();
    Ok(RemovedTracks {
        remap,
        lyrics_dropped,
        tempos_moved: tempos.moved,
        tempo_tracks,
        tempos_lost: tempos.lost,
    })
}

/// A tempo change found on a removed track's beat.
struct TempoChange {
    bar: usize,
    start: i64,
    tempo: MixTableItem,
    name: String,
    hide: bool,
}

/// What [`move_tempos`] did.
#[derive(Default)]
struct TempoMoves {
    moved: usize,
    lost: usize,
    /// The kept tracks (indexes before) the changes went to.
    targets: Vec<usize>,
}

/// The tempo changes on the beats of the tracks `removed` says go (GP3–5
/// keep them in a beat's mix table, any track's) put on a kept track, so
/// the song keeps its tempos: on the first kept track with a beat starting
/// there in that bar, else the beat playing then. A beat holding a tempo
/// change already keeps its own.
fn move_tempos(song: &mut Song, removed: &[bool]) -> TempoMoves {
    let changes: Vec<TempoChange> = song
        .tracks
        .iter()
        .zip(removed)
        .filter(|(_, gone)| **gone)
        .flat_map(|(track, _)| track.measures.iter().enumerate())
        .flat_map(|(bar, measure)| {
            measure
                .voices
                .iter()
                .flat_map(|voice| &voice.beats)
                .filter_map(move |beat| {
                    let mix = beat.effect.mix_table_change.as_ref()?;
                    Some(TempoChange {
                        bar,
                        start: beat.start?,
                        tempo: mix.tempo.clone()?,
                        name: mix.tempo_name.clone(),
                        hide: mix.hide_tempo,
                    })
                })
        })
        .collect();
    let mut moves = TempoMoves::default();
    for change in changes {
        let target = song
            .tracks
            .iter_mut()
            .enumerate()
            .filter(|(index, _)| !removed.get(*index).copied().unwrap_or(true))
            .find_map(|(index, track)| {
                let measure = track.measures.get_mut(change.bar)?;
                let beat = beat_at(measure, change.start)?;
                Some((index, beat))
            });
        let Some((index, beat)) = target else {
            moves.lost += 1;
            continue;
        };
        let mix = beat
            .effect
            .mix_table_change
            .get_or_insert_with(MixTableChange::default);
        if mix.tempo.is_none() {
            mix.tempo = Some(change.tempo);
            mix.tempo_name = change.name;
            mix.hide_tempo = change.hide;
        }
        moves.moved += 1;
        moves.targets.push(index);
    }
    moves
}

/// The beat of `measure` starting at `start`, else the last one starting
/// before it (the one playing then); the first voice's first.
fn beat_at(measure: &mut Measure, start: i64) -> Option<&mut Beat> {
    let mut best: Option<(i64, usize, usize)> = None;
    for (voice_index, voice) in measure.voices.iter().enumerate() {
        for (beat_index, beat) in voice.beats.iter().enumerate() {
            let Some(at) = beat.start.filter(|&at| at <= start) else {
                continue;
            };
            if best.is_none_or(|(found, _, _)| at > found) {
                best = Some((at, voice_index, beat_index));
            }
        }
    }
    let (_, voice, beat) = best?;
    measure.voices.get_mut(voice)?.beats.get_mut(beat)
}
/// Moves and drops the song's tracks as `remap` says (one entry per
/// track, the kept ones naming each place once); whether the song's lyrics
/// went with a removed track.
fn apply_remap(song: &mut Song, remap: &[Option<usize>]) -> bool {
    let mut places: Vec<Option<Track>> =
        (0..remap.iter().flatten().count()).map(|_| None).collect();
    for (track, new) in std::mem::take(&mut song.tracks).into_iter().zip(remap) {
        if let Some(place) = new.and_then(|new| places.get_mut(new)) {
            *place = Some(track);
        }
    }
    song.tracks = places.into_iter().flatten().collect();
    renumber(song);

    // 1-based; 0 (or 255, -1 as read) names no track and stays so.
    let choice = usize::from(song.lyrics.track_choice);
    match choice.checked_sub(1).and_then(|old| remap.get(old)) {
        Some(Some(new)) => {
            song.lyrics.track_choice = u8::try_from(new + 1).unwrap_or(u8::MAX);
            false
        }
        Some(None) => {
            song.lyrics.track_choice = 0;
            let had_text = song
                .lyrics
                .lines
                .iter()
                .any(|(_, _, text)| !text.trim().is_empty());
            song.lyrics.lines.clear();
            had_text
        }
        None => false,
    }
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

    #[test]
    fn removed_tracks_go_and_the_others_close_up() {
        let mut song = song(&["Lead", "Rhythm", "Bass", "Drums"]);
        song.tracks[2].lyrics = vec![(0, 1, "la la".to_owned())];
        let removed = remove_tracks(&mut song, &[1, 3]);
        assert_eq!(
            removed,
            Ok(RemovedTracks {
                remap: vec![Some(0), None, Some(1), None],
                lyrics_dropped: false,
                tempos_moved: 0,
                tempo_tracks: Vec::new(),
                tempos_lost: 0,
            })
        );
        assert_eq!(names(&song), ["Lead", "Bass"]);
        assert_eq!(
            snapshot(&song)
                .iter()
                .map(|(_, number, channel, bars)| (*number, *channel, bars.clone()))
                .collect::<Vec<_>>(),
            [(1, 0, vec![0, 0]), (2, 4, vec![1, 1])]
        );
        // GPIF lyrics are the track's own: they moved with it.
        assert_eq!(song.tracks[1].lyrics, [(0, 1, "la la".to_owned())]);
    }

    #[test]
    fn the_song_s_lyrics_follow_their_track_or_go_with_it() {
        let lyrics = vec![(0, 1, "Hel-lo".to_owned())];
        let mut song = song(&["Guitar", "Voice", "Bass"]);
        song.lyrics.track_choice = 2;
        song.lyrics.lines = lyrics.clone();
        let removed = remove_tracks(&mut song, &[0]);
        assert_eq!(removed.map(|done| done.lyrics_dropped), Ok(false));
        assert_eq!((song.lyrics.track_choice, &song.lyrics.lines), (1, &lyrics));

        let removed = remove_tracks(&mut song, &[0]);
        assert_eq!(removed.map(|done| done.lyrics_dropped), Ok(true));
        assert_eq!(song.lyrics.track_choice, 0);
        assert!(song.lyrics.lines.is_empty());

        // Empty lines on the removed track: nothing worth telling.
        let mut song = self::song(&["Voice", "Bass"]);
        song.lyrics.track_choice = 1;
        song.lyrics.lines = vec![(0, 1, " ".to_owned())];
        let removed = remove_tracks(&mut song, &[0]);
        assert_eq!(removed.map(|done| done.lyrics_dropped), Ok(false));
    }

    #[test]
    fn a_removal_that_isn_t_one_is_refused() {
        let mut song = song(&["A", "B"]);
        let before = snapshot(&song);
        assert_eq!(
            remove_tracks(&mut song, &[]),
            Err(TrackEditError::NothingToRemove)
        );
        assert_eq!(
            remove_tracks(&mut song, &[0, 1]),
            Err(TrackEditError::AllTracks)
        );
        assert_eq!(
            remove_tracks(&mut song, &[2]),
            Err(TrackEditError::NoSuchTrack { track: 2 })
        );
        assert_eq!(
            remove_tracks(&mut song, &[1, 1]),
            Err(TrackEditError::Repeated { track: 1 })
        );
        assert_eq!(snapshot(&song), before);
    }

    /// A beat at `start` (ticks), with a tempo change when asked.
    fn beat(start: i64, tempo: Option<u8>) -> Beat {
        let mut beat = Beat {
            start: Some(start),
            ..Beat::default()
        };
        if let Some(value) = tempo {
            beat.effect.mix_table_change = Some(MixTableChange {
                tempo: Some(MixTableItem {
                    value,
                    ..MixTableItem::default()
                }),
                tempo_name: "Faster".to_owned(),
                hide_tempo: false,
                ..MixTableChange::default()
            });
        }
        beat
    }

    fn tempo_of(beat: &Beat) -> Option<u8> {
        beat.effect
            .mix_table_change
            .as_ref()
            .and_then(|mix| mix.tempo.as_ref())
            .map(|item| item.value)
    }

    /// Bar 2 (index 1) of a track: its beats.
    fn bar_beats(song: &mut Song, track: usize, beats: Vec<Beat>) {
        let voice = &mut song.tracks[track].measures[1].voices;
        voice.clear();
        voice.push(crate::model::legacy::beat::Voice {
            beats,
            ..Default::default()
        });
    }

    #[test]
    fn a_removed_track_s_tempo_changes_move_to_a_kept_track() {
        let mut song = song(&["Click", "Guitar", "Bass"]);
        // The click (removed) holds two tempo changes in bar 2: at 3840 and
        // at 4800, where the guitar has no beat (its beat from 4320 plays).
        bar_beats(
            &mut song,
            0,
            vec![beat(3840, Some(140)), beat(4800, Some(150))],
        );
        bar_beats(&mut song, 1, vec![beat(3840, None), beat(4320, None)]);
        let removed = remove_tracks(&mut song, &[0]);
        let removed = match removed {
            Ok(removed) => removed,
            Err(err) => panic!("{err}"),
        };
        assert_eq!(
            (
                removed.tempos_moved,
                &removed.tempo_tracks,
                removed.tempos_lost
            ),
            (2, &vec![0], 0)
        );
        let beats = &song.tracks[0].measures[1].voices[0].beats;
        assert_eq!(
            beats.iter().map(tempo_of).collect::<Vec<_>>(),
            [Some(140), Some(150)]
        );
        let mix = beats[0].effect.mix_table_change.as_ref();
        assert_eq!(
            mix.map(|mix| (mix.tempo_name.as_str(), mix.hide_tempo)),
            Some(("Faster", false))
        );
    }

    #[test]
    fn a_beat_s_own_tempo_stays_and_an_empty_bar_everywhere_loses_it() {
        let mut song = song(&["Click", "Guitar", "Bass"]);
        bar_beats(&mut song, 0, vec![beat(3840, Some(140))]);
        // The guitar's bar is empty: the bass takes it, keeping its own.
        bar_beats(&mut song, 1, Vec::new());
        bar_beats(&mut song, 2, vec![beat(3840, Some(90))]);
        let removed = remove_tracks(&mut song, &[0]).ok();
        assert_eq!(
            removed.map(|done| (done.tempos_moved, done.tempo_tracks, done.tempos_lost)),
            Some((1, vec![1], 0))
        );
        assert_eq!(
            tempo_of(&song.tracks[1].measures[1].voices[0].beats[0]),
            Some(90)
        );

        let mut song = self::song(&["Click", "Guitar"]);
        bar_beats(&mut song, 0, vec![beat(3840, Some(140))]);
        bar_beats(&mut song, 1, Vec::new());
        let removed = remove_tracks(&mut song, &[0]).ok();
        assert_eq!(
            removed.map(|done| (done.tempos_moved, done.tempos_lost)),
            Some((0, 1))
        );
    }
}
