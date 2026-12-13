//! Merging tracks (`edit::merge_tracks`) on real files: the merged track
//! survives being written in the file's own format and read back, and the
//! other tracks don't change.

use std::fs;
use std::path::Path;

use crate::edit::merge_tracks::{BarTake, MergeRequest, merge_tracks, plan_merge};
use crate::model::legacy::enums::{BeatStatus, NoteType};
use crate::model::legacy::song::Song;
use crate::model::legacy::track::Track;

/// The formats tested, and the voices their bars hold.
#[derive(Clone, Copy, Debug)]
enum Format {
    Gp3,
    Gp4,
    Gp5,
    Gpx,
    Gp,
}

impl Format {
    fn of(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()? {
            "gp3" => Some(Self::Gp3),
            "gp4" => Some(Self::Gp4),
            "gp5" => Some(Self::Gp5),
            "gpx" => Some(Self::Gpx),
            "gp" => Some(Self::Gp),
            _ => None,
        }
    }

    fn voice_limit(self) -> usize {
        match self {
            Self::Gp3 | Self::Gp4 => 1,
            Self::Gp5 => 2,
            Self::Gpx | Self::Gp => 4,
        }
    }

    fn read(self, data: &[u8]) -> Option<Song> {
        let mut song = Song::default();
        let read = match self {
            Self::Gp3 => song.read_gp3(data),
            Self::Gp4 => song.read_gp4(data),
            Self::Gp5 => song.read_gp5(data),
            Self::Gpx => song.read_gpx(data),
            Self::Gp => song.read_gp(data),
        };
        read.ok().map(|()| song)
    }

    fn write(self, song: &Song) -> Option<Vec<u8>> {
        match self {
            Self::Gp3 | Self::Gp4 | Self::Gp5 => song.write(song.version.number, None),
            Self::Gpx => song.write_gpx(),
            Self::Gp => song.write_gp(),
        }
        .ok()
    }
}

/// A track's notes, bar by bar: per playing voice, its notes as (voice,
/// string, fret, tied).
fn notes_of(track: &Track) -> Vec<Vec<(usize, i8, i16, bool)>> {
    track
        .measures
        .iter()
        .map(|measure| {
            measure
                .voices
                .iter()
                .enumerate()
                .flat_map(|(number, voice)| {
                    voice
                        .beats
                        .iter()
                        .flat_map(|beat| &beat.notes)
                        .filter(|note| note.kind != NoteType::Rest)
                        .map(move |note| {
                            (number, note.string, note.value, note.kind == NoteType::Tie)
                        })
                })
                .collect()
        })
        .collect()
}

/// The first two tracks that can be merged (both pitched).
fn pitched_pair(song: &Song) -> Option<(usize, usize)> {
    let mut pitched = song
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| !track.percussion_track)
        .map(|(index, _)| index);
    Some((pitched.next()?, pitched.next()?))
}

/// Merge the first two pitched tracks of every fixture (both voices where
/// they fit, else the second track where both play), write it in its own
/// format and read it back.
#[test]
fn a_merged_track_survives_its_own_format() {
    let mut checked = Vec::new();
    let mut both_bars = 0;
    let mut failures = Vec::new();
    let mut entries: Vec<_> = fs::read_dir("../test")
        .map(|dir| {
            dir.filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default();
    entries.sort();
    for path in entries {
        let Some(format) = Format::of(&path) else {
            continue;
        };
        let Some(song) = fs::read(&path).ok().and_then(|data| format.read(&data)) else {
            continue;
        };
        let Some((first, second)) = pitched_pair(&song) else {
            continue;
        };
        // Only files whose notes survive a plain write: the merge is what's
        // tested, not the writers.
        let Some(plain) = format.write(&song).and_then(|data| format.read(&data)) else {
            continue;
        };
        let survives = song.tracks.len() == plain.tracks.len()
            && song
                .tracks
                .iter()
                .zip(&plain.tracks)
                .all(|(before, after)| notes_of(before) == notes_of(after));
        if !survives {
            continue;
        }

        let limit = format.voice_limit();
        let name = path.display().to_string();
        let Ok(plan) = plan_merge(&song, first, second, limit) else {
            failures.push(format!("{name}: no plan"));
            continue;
        };
        let takes: std::collections::BTreeMap<usize, BarTake> = plan
            .bars
            .iter()
            .enumerate()
            .filter(|(_, bar)| bar.conflict())
            .map(|(index, bar)| {
                let take = if bar.both_fit {
                    BarTake::Both
                } else {
                    BarTake::Second
                };
                (index, take)
            })
            .collect();
        both_bars += takes
            .values()
            .filter(|&&take| take == BarTake::Both)
            .count();
        let mut merged = song.clone();
        let request = MergeRequest {
            first,
            second,
            takes,
            name: "Merged".to_owned(),
            voice_limit: limit,
        };
        let Ok(outcome) = merge_tracks(&mut merged, &request) else {
            failures.push(format!("{name}: merge refused"));
            continue;
        };
        let Some(back) = format.write(&merged).and_then(|data| format.read(&data)) else {
            failures.push(format!(
                "{name}: the merged song doesn't write or read back"
            ));
            continue;
        };
        if back.tracks.len() != song.tracks.len() + 1 {
            failures.push(format!("{name}: {} tracks read back", back.tracks.len()));
            continue;
        }
        for (index, track) in plain.tracks.iter().enumerate() {
            if notes_of(track) != notes_of(&back.tracks[index]) {
                failures.push(format!("{name}: track {index} changed"));
            }
        }
        let new_track = &back.tracks[outcome.track];
        if notes_of(new_track) != notes_of(&merged.tracks[outcome.track]) {
            failures.push(format!("{name}: the merged track's notes changed"));
        }
        if new_track.name != "Merged" {
            failures.push(format!("{name}: named {:?}", new_track.name));
        }
        checked.push(name);
    }
    assert!(failures.is_empty(), "{failures:#?}");
    assert!(both_bars > 0, "no bar took both tracks");
    // The GP3 and GP4 fixtures have one track each: see the next test.
    for extension in [".gp5", ".gpx", ".gp"] {
        assert!(
            checked.iter().any(|name| name.ends_with(extension)),
            "no {extension} fixture checked: {checked:?}"
        );
    }
}

/// `track` with the bars outside `keep` silent (rest beats).
fn only_bars(track: &Track, keep: std::ops::Range<usize>) -> Track {
    let mut copy = track.clone();
    for (index, measure) in copy.measures.iter_mut().enumerate() {
        if keep.contains(&index) {
            continue;
        }
        for beat in measure.voices.iter_mut().flat_map(|voice| &mut voice.beats) {
            beat.notes.clear();
            beat.status = BeatStatus::Rest;
        }
    }
    copy
}

/// Tied notes forgotten (a tie across the split is cut, as it should).
fn untied(notes: Vec<Vec<(usize, i8, i16, bool)>>) -> Vec<Vec<(usize, i8, i16)>> {
    notes
        .into_iter()
        .map(|bar| {
            bar.into_iter()
                .map(|(voice, string, fret, _)| (voice, string, fret))
                .collect()
        })
        .collect()
}

/// GP3 and GP4 (one voice per bar): each single-track fixture split into an
/// intro track (its first half) and a lead (the rest) merges back into the
/// track it was.
#[test]
fn a_split_track_merges_back_in_gp3_and_gp4() {
    let mut checked = Vec::new();
    let mut failures = Vec::new();
    let mut entries: Vec<_> = fs::read_dir("../test")
        .map(|dir| {
            dir.filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default();
    entries.sort();
    for path in entries {
        let Some(format @ (Format::Gp3 | Format::Gp4)) = Format::of(&path) else {
            continue;
        };
        let Some(plain) = fs::read(&path)
            .ok()
            .and_then(|data| format.read(&data))
            .and_then(|song| format.write(&song))
            .and_then(|data| format.read(&data))
        else {
            continue;
        };
        let Some(whole) = plain
            .tracks
            .first()
            .filter(|track| track.measures.len() >= 2)
        else {
            continue;
        };
        let name = path.display().to_string();
        let half = whole.measures.len() / 2;
        let mut split = plain.clone();
        let mut intro = only_bars(whole, 0..half);
        intro.number = 2;
        intro.name = "Intro".to_owned();
        split.tracks = vec![only_bars(whole, half..whole.measures.len()), intro];
        let request = MergeRequest {
            first: 0,
            second: 1,
            takes: Default::default(),
            name: "Whole".to_owned(),
            voice_limit: format.voice_limit(),
        };
        if merge_tracks(&mut split, &request).is_err() {
            failures.push(format!("{name}: merge refused"));
            continue;
        }
        let Some(back) = format.write(&split).and_then(|data| format.read(&data)) else {
            failures.push(format!("{name}: doesn't write or read back"));
            continue;
        };
        match back.tracks.get(2) {
            Some(merged) if untied(notes_of(merged)) == untied(notes_of(whole)) => {
                checked.push(name);
            }
            Some(_) => failures.push(format!("{name}: the merge isn't the whole track")),
            None => failures.push(format!("{name}: {} tracks read back", back.tracks.len())),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    for extension in [".gp3", ".gp4"] {
        assert!(
            checked.iter().any(|name| name.ends_with(extension)),
            "no {extension} fixture checked: {checked:?}"
        );
    }
}

/// `Demo v5.gp5`: the merged track has its own channel on the way back,
/// with the first track's program.
#[test]
fn the_merged_track_keeps_its_channel_in_a_gp5() {
    let Some(song) = fs::read("../test/Demo v5.gp5")
        .ok()
        .and_then(|data| Format::Gp5.read(&data))
    else {
        panic!("Demo v5.gp5 doesn't read");
    };
    let mut merged = song.clone();
    let request = MergeRequest {
        first: 0,
        second: 1,
        takes: Default::default(),
        name: "Merged".to_owned(),
        voice_limit: 2,
    };
    let outcome = merge_tracks(&mut merged, &request);
    assert!(
        matches!(outcome, Ok(ref done) if !done.shared_channel),
        "{outcome:?}"
    );
    let Some(back) = Format::Gp5
        .write(&merged)
        .and_then(|data| Format::Gp5.read(&data))
    else {
        panic!("the merged Demo v5.gp5 doesn't read back");
    };
    let new_track = &back.tracks[5];
    let used: Vec<usize> = back.tracks[..5]
        .iter()
        .map(|track| track.channel_index)
        .collect();
    assert!(!used.contains(&new_track.channel_index), "{used:?}");
    assert_eq!(
        back.channels[new_track.channel_index].instrument,
        back.channels[back.tracks[0].channel_index].instrument
    );
}
