//! MIDI export ([`score_to_midi`]) of real files, read back with a small
//! Standard MIDI File reader.

use std::collections::BTreeMap;

use super::common::read_file;
use crate::audio::midi_export::{
    BEND_RANGE_SEMITONES, ChannelMix, DIVISION, MAX_PLAYED_BARS, MidiExportError,
    MidiExportOptions, score_to_midi,
};
use crate::convert::optimized::legacy::legacy_song_to_loaded_score;
use crate::model::legacy::song::Song;
use crate::model::optimized::{
    global::Score,
    timeline::{Arrangement, JumpKind, NavigationEvent},
};

/// One event of a read file: absolute tick and its bytes (status first;
/// a meta event as `0xff`, its type, then its data).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReadEvent {
    tick: u64,
    bytes: Vec<u8>,
}

impl ReadEvent {
    fn status(&self) -> u8 {
        self.bytes[0] & 0xf0
    }

    fn meta(&self, kind: u8) -> Option<&[u8]> {
        (self.bytes[0] == 0xff && self.bytes[1] == kind).then(|| &self.bytes[2..])
    }

    fn text(&self, kind: u8) -> Option<String> {
        self.meta(kind)
            .map(|data| String::from_utf8_lossy(data).into_owned())
    }

    fn is_note_on(&self) -> bool {
        self.status() == 0x90 && self.bytes[2] > 0
    }
}

struct ReadFile {
    format: u16,
    division: u16,
    tracks: Vec<Vec<ReadEvent>>,
}

impl ReadFile {
    /// The texts of `kind` meta events of track `track`, with their ticks.
    fn texts(&self, track: usize, kind: u8) -> Vec<(u64, String)> {
        self.tracks[track]
            .iter()
            .filter_map(|event| Some((event.tick, event.text(kind)?)))
            .collect()
    }

    fn name(&self, track: usize) -> String {
        self.texts(track, 0x03)
            .first()
            .map(|(_, name)| name.clone())
            .unwrap_or_default()
    }

    /// (tick, channel, key, velocity) of each note-on of `track`.
    fn note_ons(&self, track: usize) -> Vec<(u64, u8, u8, u8)> {
        self.tracks[track]
            .iter()
            .filter(|event| event.is_note_on())
            .map(|event| {
                (
                    event.tick,
                    event.bytes[0] & 0x0f,
                    event.bytes[1],
                    event.bytes[2],
                )
            })
            .collect()
    }

    /// (start, end, key) of each note of `track`, a note-on paired with
    /// the next note-off of its channel and key.
    fn notes(&self, track: usize) -> Vec<(u64, u64, u8)> {
        let events = &self.tracks[track];
        let mut notes = Vec::new();
        for (index, event) in events.iter().enumerate() {
            if !event.is_note_on() {
                continue;
            }
            let end = events[index + 1..]
                .iter()
                .find(|later| {
                    (later.status() == 0x80 || later.status() == 0x90 && later.bytes[2] == 0)
                        && later.bytes[0] & 0x0f == event.bytes[0] & 0x0f
                        && later.bytes[1] == event.bytes[1]
                })
                .map(|later| later.tick)
                .unwrap_or_else(|| panic!("note {event:?} never ends"));
            notes.push((event.tick, end, event.bytes[1]));
        }
        notes
    }

    fn end(&self, track: usize) -> u64 {
        let last = self.tracks[track].last().expect("an end of track");
        assert_eq!(last.meta(0x2f), Some(&[][..]));
        last.tick
    }
}

fn variable(data: &[u8], at: &mut usize) -> u64 {
    let mut value = 0u64;
    loop {
        let byte = data[*at];
        *at += 1;
        value = (value << 7) | u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return value;
        }
    }
}

/// Read a Standard MIDI File strictly: chunk lengths must match, every
/// event must have a status byte (the writer uses no running status), each
/// track must end with one end-of-track meta event.
fn read_midi(data: &[u8]) -> ReadFile {
    assert_eq!(&data[..8], b"MThd\0\0\0\x06");
    let word = |at: usize| u16::from_be_bytes([data[at], data[at + 1]]);
    let (format, count, division) = (word(8), word(10), word(12));
    let mut at = 14;
    let mut tracks = Vec::new();
    for _ in 0..count {
        assert_eq!(&data[at..at + 4], b"MTrk");
        let length =
            u32::from_be_bytes([data[at + 4], data[at + 5], data[at + 6], data[at + 7]]) as usize;
        let body = &data[at + 8..at + 8 + length];
        at += 8 + length;
        let mut events = Vec::new();
        let mut position = 0;
        let mut tick = 0;
        while position < body.len() {
            tick += variable(body, &mut position);
            let status = body[position];
            assert!(status & 0x80 != 0, "no running status expected");
            let start = position;
            position += match status {
                0xff => {
                    let mut after_type = position + 2;
                    let size = variable(body, &mut after_type) as usize;
                    events.push(ReadEvent {
                        tick,
                        bytes: [
                            &body[position..position + 2],
                            &body[after_type..after_type + size],
                        ]
                        .concat(),
                    });
                    position = after_type + size;
                    continue;
                }
                _ if status & 0xf0 == 0xc0 || status & 0xf0 == 0xd0 => 2,
                _ => 3,
            };
            events.push(ReadEvent {
                tick,
                bytes: body[start..position].to_vec(),
            });
        }
        let ends = events
            .iter()
            .filter(|event| event.meta(0x2f).is_some())
            .count();
        assert_eq!(ends, 1, "one end of track");
        tracks.push(events);
    }
    assert_eq!(at, data.len(), "nothing after the last track");
    ReadFile {
        format,
        division,
        tracks,
    }
}

fn song(path: &str) -> Song {
    let data = read_file(path.to_owned());
    let mut song = Song::default();
    match path.rsplit('.').next() {
        Some("gp3") => song.read_gp3(&data),
        Some("gp4") => song.read_gp4(&data),
        Some("gp5") => song.read_gp5(&data),
        Some("gpx") => song.read_gpx(&data),
        _ => song.read_gp(&data),
    }
    .unwrap_or_else(|err| panic!("reading {path}: {err}"));
    song
}

fn score(path: &str) -> Score {
    legacy_song_to_loaded_score(&song(path)).score
}

fn export(score: &Score, options: &MidiExportOptions) -> ReadFile {
    read_midi(&score_to_midi(score, options).expect("export"))
}

fn all(score: &Score) -> ReadFile {
    export(score, &MidiExportOptions::default())
}

#[test]
fn a_file_has_a_conductor_then_one_named_track_per_score_track() {
    let score = score("test/Demo v5.gp5");
    let file = all(&score);
    assert_eq!(file.format, 1);
    assert_eq!(file.division, DIVISION);
    assert_eq!(file.tracks.len(), score.tracks.len() + 1);
    assert_eq!(file.name(0), score.metadata.title);
    for (index, track) in score.tracks.iter().enumerate() {
        assert_eq!(file.name(index + 1), track.name.trim());
    }
    // Every track ends at the end of the song.
    let end = file.end(0);
    assert!(end > 0);
    assert!((1..file.tracks.len()).all(|track| file.end(track) == end));
    // A tempo first, in the conductor.
    assert!(
        file.tracks[0]
            .iter()
            .any(|event| event.meta(0x51).is_some())
    );
}

#[test]
fn the_song_lasts_its_played_bars() {
    let score = score("test/Demo v5.gp5");
    let file = all(&score);
    let order = Arrangement::resolve(&score.timeline).order;
    let ticks: u64 = order
        .iter()
        .map(|index| {
            let measure = &score.timeline[usize::from(index.0)];
            u64::from(measure.duration_ticks) * u64::from(DIVISION)
                / u64::from(measure.tick_resolution)
        })
        .sum();
    assert_eq!(file.end(0), ticks);
}

#[test]
fn repeats_play_their_bars_again() {
    let mut with_notes = 0;
    for path in ["test/Repeat.gp5", "test/volta.gp5"] {
        let score = score(path);
        let bars = crate::audio::midi_export::played_bars(&score).unwrap();
        assert!(bars.len() > score.timeline.len(), "the file repeats");
        let file = all(&score);
        let notes = file.notes(1);
        // A bar's notes, from its start.
        let in_bar = |bar: &crate::audio::midi_export::PlayedBar| {
            notes
                .iter()
                .filter(|(start, ..)| (bar.start..bar.start + bar.length).contains(start))
                .map(|&(start, end, key)| (start - bar.start, end - bar.start, key))
                .collect::<Vec<_>>()
        };
        let mut checked = 0;
        for (index, bar) in bars.iter().enumerate() {
            let Some(first) = bars[..index]
                .iter()
                .find(|before| before.measure == bar.measure)
            else {
                continue;
            };
            if !in_bar(first).is_empty() {
                with_notes += 1;
            }
            assert_eq!(in_bar(bar), in_bar(first), "bar {} again", bar.measure + 1);
            checked += 1;
        }
        assert!(checked >= 4, "{path}");
    }
    assert!(with_notes >= 4);
}

/// Repeat `first..=last` `count` times (the score had no repeats there).
fn add_repeat(score: &mut Score, first: usize, last: usize, count: u8) {
    let open = &mut score.timeline[first];
    open.navigation.push(NavigationEvent {
        measure_index: open.index,
        kind: JumpKind::RepeatOpen,
        repeat_count: None,
    });
    let close = &mut score.timeline[last];
    close.navigation.push(NavigationEvent {
        measure_index: close.index,
        kind: JumpKind::RepeatClose,
        repeat_count: Some(count),
    });
}

fn first_bar_ticks(score: &Score) -> u64 {
    let measure = &score.timeline[0];
    u64::from(measure.duration_ticks) * u64::from(DIVISION) / u64::from(measure.tick_resolution)
}

#[test]
fn tempo_changes_from_the_timeline_and_mix_tables() {
    // 250 BPM, then a GP5 mix table at 80 in the third bar.
    let file = all(&score("test/tempo.gp5"));
    let tempos: Vec<(u64, u32)> = file.tracks[0]
        .iter()
        .filter_map(|event| {
            let data = event.meta(0x51)?;
            Some((
                event.tick,
                u32::from_be_bytes([0, data[0], data[1], data[2]]),
            ))
        })
        .collect();
    assert_eq!(tempos, vec![(0, 240_000), (7680, 750_000)]);
    let signatures: Vec<(u64, Vec<u8>)> = file.tracks[0]
        .iter()
        .filter_map(|event| Some((event.tick, event.meta(0x58)?.to_vec())))
        .collect();
    assert_eq!(signatures, vec![(0, vec![4, 2, 24, 8])]);
}

#[test]
fn the_capo_raises_the_notes() {
    let score = score("test/capo-fret.gp5");
    let crate::model::optimized::global::InstrumentKind::Stringed { capo, .. } =
        score.instruments[0].kind
    else {
        panic!("a guitar");
    };
    assert!(capo > 0);
    let first_beat = &score.tracks[0].measures.values().next().unwrap().voices[&0].beats[0];
    let mut written: Vec<u8> = first_beat
        .notes
        .iter()
        .map(|note| (note.pitch.unwrap().midi() + i32::from(capo)) as u8)
        .collect();
    written.sort_unstable();
    let file = all(&score);
    let mut played: Vec<u8> = file
        .notes(1)
        .iter()
        .filter(|(start, ..)| *start == 0)
        .map(|(.., key)| *key)
        .collect();
    played.sort_unstable();
    assert_eq!(played, written);
}

#[test]
fn transposition_moves_pitched_notes_not_drums() {
    let score = score("test/Demo v5.gp5");
    let drums = score
        .tracks
        .iter()
        .position(|track| {
            matches!(
                score.instruments[usize::from(track.instrument.0)].kind,
                crate::model::optimized::global::InstrumentKind::Percussion
            )
        })
        .expect("a drum track");
    let pitched = (0..score.tracks.len())
        .find(|&index| index != drums && !all(&score).notes(index + 1).is_empty())
        .expect("a pitched track with notes");
    let tracks = vec![pitched, drums];
    let plain = export(
        &score,
        &MidiExportOptions {
            tracks: tracks.clone(),
            ..Default::default()
        },
    );
    let up = export(
        &score,
        &MidiExportOptions {
            tracks,
            transpose: 3,
            ..Default::default()
        },
    );
    let raised: Vec<(u64, u64, u8)> = plain
        .notes(1)
        .iter()
        .map(|&(s, e, k)| (s, e, k + 3))
        .collect();
    assert_eq!(up.notes(1), raised);
    assert_eq!(up.notes(2), plain.notes(2));
    // Drums on channel 10, the other on its own.
    assert!(up.note_ons(2).iter().all(|(_, channel, ..)| *channel == 9));
    assert!(up.note_ons(1).iter().all(|(_, channel, ..)| *channel != 9));
}

#[test]
fn tracks_come_in_the_order_picked_each_on_its_own_channel() {
    let score = score("test/Demo v5.gp5");
    let count = score.tracks.len();
    assert!(count >= 3);
    let tracks = vec![2, 0, 1];
    let file = export(
        &score,
        &MidiExportOptions {
            tracks: tracks.clone(),
            ..Default::default()
        },
    );
    assert_eq!(file.tracks.len(), 4);
    for (position, &index) in tracks.iter().enumerate() {
        assert_eq!(file.name(position + 1), score.tracks[index].name.trim());
    }
    let channels: Vec<u8> = (1..4)
        .filter_map(|track| {
            file.note_ons(track)
                .first()
                .map(|(_, channel, ..)| *channel)
        })
        .collect();
    let mut distinct = channels.clone();
    distinct.dedup();
    assert_eq!(distinct.len(), channels.len());

    let unknown = MidiExportOptions {
        tracks: vec![count],
        ..Default::default()
    };
    assert_eq!(
        score_to_midi(&score, &unknown),
        Err(MidiExportError::UnknownTrack {
            index: count,
            count
        })
    );
    let twice = MidiExportOptions {
        tracks: vec![1, 0, 1],
        ..Default::default()
    };
    assert_eq!(
        score_to_midi(&score, &twice),
        Err(MidiExportError::DuplicateTrack(1))
    );
}

#[test]
fn a_score_playing_too_many_bars_is_refused() {
    let mut score = score("test/Demo v5.gp5");
    let last = score.timeline.len() - 1;
    assert!(score.timeline.len() * 255 > MAX_PLAYED_BARS);
    for measure in &mut score.timeline {
        measure.navigation.clear();
        measure.barline_left = None;
        measure.barline_right = None;
    }
    add_repeat(&mut score, 0, last, 255);
    assert!(matches!(
        score_to_midi(&score, &MidiExportOptions::default()),
        Err(MidiExportError::TooLong {
            max: MAX_PLAYED_BARS,
            ..
        })
    ));
}

/// The values of controller `controller` set at tick 0 on `track`.
fn setup_control(file: &ReadFile, track: usize, controller: u8) -> Vec<u8> {
    file.tracks[track]
        .iter()
        .filter(|event| event.tick == 0 && event.status() == 0xb0 && event.bytes[1] == controller)
        .map(|event| event.bytes[2])
        .collect()
}

#[test]
fn a_mix_sets_the_volume_and_pan_of_its_tracks_only() {
    let score = score("test/Demo v5.gp5");
    let plain = all(&score);
    let mut mix = BTreeMap::new();
    mix.insert(1, ChannelMix { volume: 33, pan: 0 });
    let mixed = export(
        &score,
        &MidiExportOptions {
            mix,
            ..Default::default()
        },
    );
    // Track 1 is the file's second track (after the conductor).
    assert_eq!(setup_control(&mixed, 2, 7), vec![33]);
    assert_eq!(setup_control(&mixed, 2, 10), vec![0]);
    // The others keep the file's.
    for track in [1, 3] {
        assert_eq!(
            setup_control(&mixed, track, 7),
            setup_control(&plain, track, 7)
        );
        assert_eq!(
            setup_control(&mixed, track, 10),
            setup_control(&plain, track, 10)
        );
    }
    // The notes don't change.
    assert_eq!(mixed.notes(2), plain.notes(2));
}

#[test]
fn a_mix_of_a_track_not_picked_is_left_out() {
    let score = score("test/Demo v5.gp5");
    let mut mix = BTreeMap::new();
    mix.insert(0, ChannelMix { volume: 5, pan: 5 });
    let file = export(
        &score,
        &MidiExportOptions {
            tracks: vec![1],
            mix,
            ..Default::default()
        },
    );
    assert_eq!(file.tracks.len(), 2);
    assert!(!setup_control(&file, 1, 7).contains(&5));
}

#[test]
fn a_mix_out_of_range_or_of_an_unknown_track_is_refused() {
    let score = score("test/Demo v5.gp5");
    let count = score.tracks.len();
    let refused = |track: usize, volume: u8, pan: u8| {
        let mut mix = BTreeMap::new();
        mix.insert(track, ChannelMix { volume, pan });
        score_to_midi(
            &score,
            &MidiExportOptions {
                mix,
                ..Default::default()
            },
        )
    };
    assert_eq!(
        refused(0, 128, 64),
        Err(MidiExportError::MixOutOfRange {
            track: 0,
            value: 128
        })
    );
    assert_eq!(
        refused(0, 100, 200),
        Err(MidiExportError::MixOutOfRange {
            track: 0,
            value: 200
        })
    );
    assert_eq!(
        refused(count, 100, 64),
        Err(MidiExportError::UnknownTrack {
            index: count,
            count
        })
    );
    assert!(refused(0, 127, 127).is_ok());
}

#[test]
fn bends_move_the_pitch_wheel_in_range() {
    let file = all(&score("test/bend.gp5"));
    let controls: Vec<(u8, u8)> = file.tracks[1]
        .iter()
        .filter(|event| event.status() == 0xb0)
        .map(|event| (event.bytes[1], event.bytes[2]))
        .collect();
    for rpn in [(101, 0), (100, 0), (6, BEND_RANGE_SEMITONES), (38, 0)] {
        assert!(controls.contains(&rpn), "{rpn:?} in {controls:?}");
    }
    let wheel: Vec<u16> = file.tracks[1]
        .iter()
        .filter(|event| event.status() == 0xe0)
        .map(|event| u16::from(event.bytes[1]) | (u16::from(event.bytes[2]) << 7))
        .collect();
    assert!(wheel.len() > 20);
    // A full bend: a whole tone up, 2 of the 12 semitones.
    assert_eq!(wheel.iter().max(), Some(&(8192 + 1365)));
    // Back to the center in the end.
    assert_eq!(wheel.last(), Some(&8192));

    // No bend, no range or wheel.
    let plain = all(&score("test/capo-fret.gp5"));
    assert!(plain.tracks[1].iter().all(|event| event.status() != 0xe0));
    assert!(
        !plain.tracks[1]
            .iter()
            .any(|event| event.status() == 0xb0 && event.bytes[1] == 101)
    );
}

#[test]
fn palm_muted_and_dead_notes_are_short() {
    // 120 BPM: a palm mute sounds 160 ticks (83 ms), a dead note 60.
    let palm = all(&score("test/palm-mute.gp5")).notes(1);
    assert_eq!(palm[0], (0, 160, palm[0].2));
    assert_eq!(palm[1].1 - palm[1].0, 960);
    let dead = all(&score("test/dead-note.gp")).notes(1);
    assert!(
        dead.iter().any(|(start, end, _)| end - start < 100),
        "{dead:?}"
    );
}

#[test]
fn grace_notes_play_before_or_on_their_beat() {
    let notes = all(&score("test/grace.gp5")).notes(1);
    // On the beat: the grace at the beat's onset, the note after it.
    assert!(notes.contains(&(1920, 2040, 0x44)), "{notes:?}");
    assert!(
        notes
            .iter()
            .any(|&(start, end, _)| start == 2040 && end == 2880)
    );
    // Before the beat: the grace ends where the note starts.
    assert!(notes.contains(&(3720, 3840, 0x3d)), "{notes:?}");
    assert!(
        notes
            .iter()
            .any(|&(start, _, key)| start == 3840 && key == 0x3e)
    );
}

#[test]
fn lyrics_are_written_only_when_asked() {
    let score = score("test/test.gp");
    assert!(all(&score).texts(1, 0x05).is_empty());
    let file = export(
        &score,
        &MidiExportOptions {
            lyrics: true,
            ..Default::default()
        },
    );
    let lyrics = file.texts(1, 0x05);
    let texts: Vec<&str> = lyrics.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(texts[..3], ["bla ", "bla ", "1 "]);
    // Each at a note's onset.
    let onsets: Vec<u64> = file.note_ons(1).iter().map(|(tick, ..)| *tick).collect();
    assert!(lyrics.iter().all(|(tick, _)| onsets.contains(tick)));
}

#[test]
fn gp5_song_lyrics_sing_on_their_track() {
    // "hi here is an e-xam-ple ple of+lyrics" on the Melody (track 3).
    let score = score("test/Demo v5.gp5");
    let file = export(
        &score,
        &MidiExportOptions {
            lyrics: true,
            ..Default::default()
        },
    );
    let lyrics = file.texts(3, 0x05);
    let texts: Vec<&str> = lyrics.iter().map(|(_, text)| text.as_str()).collect();
    // Its bars are repeated: sung again on the second pass.
    assert_eq!(
        texts[..7],
        ["hi ", "here ", "is ", "an ", "e-", "xam-", "ple "]
    );
    assert_eq!(texts[7..14], texts[..7]);
    assert_eq!(texts.last(), Some(&"of lyrics "));
    let onsets: Vec<u64> = file.note_ons(3).iter().map(|(tick, ..)| *tick).collect();
    assert!(lyrics.iter().all(|(tick, _)| onsets.contains(tick)));
    assert!(file.texts(1, 0x05).is_empty());
}

#[test]
fn a_repeat_sings_its_verses_in_turn() {
    use crate::model::optimized::{
        beat::LyricAnchor,
        global::{LyricLine, LyricLineId, LyricSyllable},
    };
    let mut score = score("test/test.gp");
    // Only its first line: the file has 5.
    let first_line = score
        .lyric_lines
        .iter()
        .position(|line| line.number == Some(0))
        .unwrap();
    for data in score.tracks[0].measures.values_mut() {
        for voice in data.voices.values_mut() {
            for beat in &mut voice.beats {
                beat.lyrics
                    .retain(|anchor| usize::from(anchor.lyric_line_id.0) == first_line);
            }
        }
    }
    let first = file_lyric_count(&score);
    // A second verse on the first bar's beats, and a repeat of that bar.
    let second = LyricLineId(score.lyric_lines.len() as u8);
    let data = score.tracks[0].measures.values_mut().next().unwrap();
    let beats = &mut data.voices.get_mut(&0).unwrap().beats;
    let mut syllables = Vec::new();
    for beat in beats.iter_mut().filter(|beat| !beat.lyrics.is_empty()) {
        beat.lyrics.push(LyricAnchor {
            lyric_line_id: second,
            syllable_index: syllables.len() as u16,
        });
        syllables.push(LyricSyllable {
            text: "two".into(),
            ..LyricSyllable::default()
        });
    }
    let verse = syllables.len();
    assert!(verse > 0);
    score.lyric_lines.push(LyricLine {
        label: None,
        language: None,
        syllables,
        number: Some(1),
        raw_text: None,
        start: None,
    });
    add_repeat(&mut score, 0, 0, 3);
    let file = export(
        &score,
        &MidiExportOptions {
            lyrics: true,
            ..Default::default()
        },
    );
    let texts: Vec<String> = file
        .texts(1, 0x05)
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    let bar = first_bar_ticks(&score);
    let in_bar = |pass: u64| {
        file.texts(1, 0x05)
            .into_iter()
            .filter(|(tick, _)| (pass * bar..(pass + 1) * bar).contains(tick))
            .map(|(_, text)| text)
            .collect::<Vec<_>>()
    };
    // Pass 1 the first verse, pass 2 the second, pass 3 (no third) the first.
    assert!(in_bar(0).iter().all(|text| text != "two "));
    assert_eq!(in_bar(1), vec!["two ".to_string(); verse]);
    assert_eq!(in_bar(2), in_bar(0));
    assert_eq!(texts.len(), first + 2 * verse);
}

/// How many syllables the export of `score` writes.
fn file_lyric_count(score: &Score) -> usize {
    export(
        score,
        &MidiExportOptions {
            lyrics: true,
            ..Default::default()
        },
    )
    .texts(1, 0x05)
    .len()
}

#[test]
fn every_section_pass_gets_a_marker() {
    let score = score("test/Demo v5.gp5");
    let file = all(&score);
    let markers = file.texts(0, 0x06);
    let expected: Vec<(u64, String)> = crate::audio::midi_export::played_bars(&score)
        .unwrap()
        .iter()
        .filter_map(|bar| {
            let label = score.timeline[bar.measure]
                .marker
                .as_ref()?
                .label
                .trim()
                .to_owned();
            let label: String = label.chars().filter(|c| !c.is_control()).collect();
            (!label.is_empty()).then_some((bar.start, label))
        })
        .collect();
    assert!(!expected.is_empty());
    assert_eq!(markers, expected);
}

/// Every Guitar Pro test file exports to a well-formed file: every note
/// ends, all tracks end together.
#[test]
fn every_test_file_exports() {
    let mut exported = 0;
    let mut paths: Vec<_> = std::fs::read_dir("../test")
        .expect("the test folder")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ["gp3", "gp4", "gp5", "gp", "gpx"].contains(&ext))
        })
        .collect();
    paths.sort();
    for path in paths {
        let name = format!("test/{}", path.file_name().unwrap().to_string_lossy());
        let data = read_file(name.clone());
        let mut song = Song::default();
        let read = match path.extension().and_then(|ext| ext.to_str()) {
            Some("gp3") => song.read_gp3(&data),
            Some("gp4") => song.read_gp4(&data),
            Some("gp5") => song.read_gp5(&data),
            Some("gpx") => song.read_gpx(&data),
            _ => song.read_gp(&data),
        };
        if read.is_err() {
            continue;
        }
        let score = legacy_song_to_loaded_score(&song).score;
        let options = MidiExportOptions {
            lyrics: true,
            ..Default::default()
        };
        let bytes = match score_to_midi(&score, &options) {
            Ok(bytes) => bytes,
            Err(MidiExportError::TooLong { .. }) => continue,
            Err(err) => panic!("{name}: {err}"),
        };
        let file = read_midi(&bytes);
        assert_eq!(file.tracks.len(), score.tracks.len() + 1, "{name}");
        let end = file.end(0);
        for track in 1..file.tracks.len() {
            assert_eq!(file.end(track), end, "{name} track {track}");
            for (start, stop, _) in file.notes(track) {
                assert!(start < stop, "{name}: a note of no length at {start}");
            }
        }
        exported += 1;
    }
    assert!(exported > 200, "{exported} files");
}
