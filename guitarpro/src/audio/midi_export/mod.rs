//! A Standard MIDI File (format 1) from an optimized [`Score`], as it plays:
//! repeats, endings and jumps unrolled ([`Arrangement`]), ties joined,
//! tuplets timed, the written tempo.
//!
//! The file holds a conductor track (the title, the copyright, the tempo
//! map, the time signatures, a marker where each played pass of a section
//! starts), then one named track per picked score track, in the order
//! picked, all ending together. Each track gets its own channel where it
//! can (drums on channel 10), with its program, bank, volume and pan (or the mix asked, [`ChannelMix`]).
//!
//! What a note plays ([`notes`]): its velocity (the note's own, else the
//! dynamic in effect; ghost notes softer, accents louder), dead and palm
//! muted notes short, staccato halved, let ring held over the next beats,
//! grace notes before (or on) their beat, bends and the whammy bar as
//! pitch wheel (a bend bends the whole channel), the capo and the asked
//! transposition (not on drums). Optionally the lyrics: each syllable as a
//! lyric event on the track that sings it ([`lyrics`]).

mod lyrics;
mod notes;
mod smf;

use std::collections::{BTreeMap, HashSet};

use thiserror::Error;

use crate::analysis::fingering::voice_onsets;
use crate::model::optimized::{
    effect::BeatEvent,
    global::{Instrument, InstrumentKind, MeasureIndex, Score},
    metadata::TimeSignature,
    timeline::{Arrangement, MeasureDef},
};

use smf::{Event, META_COPYRIGHT, META_MARKER, META_TEMPO, META_TIME_SIGNATURE, TrackChunk};

/// Ticks a quarter note in the file (alphaTab's and Guitar Pro's).
pub const DIVISION: u16 = 960;

/// The most bars an export plays: long repeat counts in nested repeats can
/// make a short score play a million.
pub const MAX_PLAYED_BARS: usize = 10_000;

/// The pitch wheel's range in semitones each way, set on the channels of
/// tracks with bends or whammy (RPN 0).
pub const BEND_RANGE_SEMITONES: u8 = 12;

/// The channel General MIDI keeps for drums (channel 10).
const DRUM_CHANNEL: u8 = 9;

/// What to export.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MidiExportOptions {
    /// The score tracks (0-based) to write, in this order; empty for all
    /// of them in the score's order.
    pub tracks: Vec<usize>,
    /// Write the lyrics of the tracks that have them (lyric meta events).
    pub lyrics: bool,
    /// Semitones to move every pitched note by (drums stay).
    pub transpose: i8,
    /// By score track (0-based): the channel volume and pan to set instead
    /// of the file's (a mixer's). A track not picked is left out.
    pub mix: BTreeMap<usize, ChannelMix>,
}

/// A track's channel volume (CC 7) and pan (CC 10, 64 the center), 0–127.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelMix {
    pub volume: u8,
    pub pan: u8,
}

/// Why a score can't be exported.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum MidiExportError {
    #[error("track {index} doesn't exist: the score has {count} track(s)")]
    UnknownTrack { index: usize, count: usize },
    #[error("track {0} is picked twice")]
    DuplicateTrack(usize),
    #[error("the score plays {played} bars, more than the {max} an export writes")]
    TooLong { played: usize, max: usize },
    #[error("track {track}'s mix value {value} is out of the MIDI range 0–127")]
    MixOutOfRange { track: usize, value: u8 },
}

/// One bar as the score plays it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlayedBar {
    /// The written measure (0-based).
    pub measure: usize,
    /// The pass of the innermost repeat it plays in (1-based).
    pub pass: u8,
    /// Where it starts in the file, in ticks.
    pub start: u64,
    /// How long it is, in ticks.
    pub length: u64,
}

/// The tempo in effect along the file: changes at ticks, in order.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TempoMap {
    changes: Vec<(u64, f32)>,
}

impl TempoMap {
    /// The tempo (BPM) at `tick`.
    pub fn at(&self, tick: u64) -> f32 {
        let after = self.changes.partition_point(|(start, _)| *start <= tick);
        after
            .checked_sub(1)
            .and_then(|index| self.changes.get(index))
            .or(self.changes.first())
            .map_or(120.0, |(_, bpm)| *bpm)
    }
}

/// `score` as a Standard MIDI File (format 1, [`DIVISION`] ticks a
/// quarter): see the module doc.
pub fn score_to_midi(
    score: &Score,
    options: &MidiExportOptions,
) -> Result<Vec<u8>, MidiExportError> {
    let picked = picked_tracks(score, &options.tracks)?;
    check_mix(score, &options.mix)?;
    let bars = played_bars(score)?;
    let (conductor, tempo) = conductor_events(score, &bars);
    let instruments: Vec<Option<&Instrument>> = picked
        .iter()
        .map(|&index| {
            score
                .tracks
                .get(index)
                .and_then(|track| score.instruments.get(usize::from(track.instrument.0)))
        })
        .collect();
    let channels = assign_channels(&instruments);

    let mut chunks = vec![TrackChunk {
        name: score.metadata.title.clone(),
        events: conductor,
    }];
    for ((&index, instrument), channel) in picked.iter().zip(&instruments).zip(channels) {
        let Some(track) = score.tracks.get(index) else {
            continue;
        };
        let context = notes::TrackContext {
            score,
            track,
            instrument: *instrument,
            channel,
            transpose: options.transpose,
            lyrics: options.lyrics,
            mix: options.mix.get(&index).copied(),
        };
        let name = if track.name.trim().is_empty() {
            instrument
                .map(|instrument| instrument.name.trim())
                .filter(|name| !name.is_empty())
                .map_or_else(|| format!("Track {}", index + 1), str::to_owned)
        } else {
            track.name.clone()
        };
        chunks.push(TrackChunk {
            name,
            events: notes::track_events(&context, &bars, &tempo),
        });
    }

    let song_end = bars.last().map_or(0, |bar| bar.start + bar.length);
    let last_event = chunks
        .iter()
        .flat_map(|chunk| chunk.events.last())
        .map(|event| event.tick)
        .max()
        .unwrap_or(0);
    let end = song_end.max(last_event);
    if end > smf::MAX_DELTA {
        return Err(MidiExportError::TooLong {
            played: bars.len(),
            max: MAX_PLAYED_BARS,
        });
    }
    Ok(smf::write_file(DIVISION, &chunks, end))
}

/// The mix's tracks exist and its values are MIDI data bytes.
fn check_mix(score: &Score, mix: &BTreeMap<usize, ChannelMix>) -> Result<(), MidiExportError> {
    let count = score.tracks.len();
    for (&track, levels) in mix {
        if track >= count {
            return Err(MidiExportError::UnknownTrack {
                index: track,
                count,
            });
        }
        if let Some(value) = [levels.volume, levels.pan]
            .into_iter()
            .find(|&value| value > 127)
        {
            return Err(MidiExportError::MixOutOfRange { track, value });
        }
    }
    Ok(())
}

/// The tracks to write, checked: `tracks`, or all of them when empty.
fn picked_tracks(score: &Score, tracks: &[usize]) -> Result<Vec<usize>, MidiExportError> {
    let count = score.tracks.len();
    if tracks.is_empty() {
        return Ok((0..count).collect());
    }
    let mut seen = HashSet::new();
    for &index in tracks {
        if index >= count {
            return Err(MidiExportError::UnknownTrack { index, count });
        }
        if !seen.insert(index) {
            return Err(MidiExportError::DuplicateTrack(index));
        }
    }
    Ok(tracks.to_vec())
}

/// The bars in the order the score plays them, placed end to end.
pub(crate) fn played_bars(score: &Score) -> Result<Vec<PlayedBar>, MidiExportError> {
    let timeline = &score.timeline;
    let arrangement = Arrangement::resolve_first(timeline, MAX_PLAYED_BARS);
    if arrangement.played > MAX_PLAYED_BARS {
        return Err(MidiExportError::TooLong {
            played: arrangement.played,
            max: MAX_PLAYED_BARS,
        });
    }
    let lengths = bar_lengths(timeline, score.metadata.time_signature);
    let mut start = 0u64;
    Ok(arrangement
        .order
        .iter()
        .zip(&arrangement.passes)
        .map(|(index, &pass)| {
            let measure = usize::from(index.0);
            let length = lengths.get(measure).copied().unwrap_or(0);
            let bar = PlayedBar {
                measure,
                pass,
                start,
                length,
            };
            start += length;
            bar
        })
        .collect())
}

/// Each written measure's time signature, carried from the one before
/// (the score's own for the first).
fn time_signatures(timeline: &[MeasureDef], first: TimeSignature) -> Vec<TimeSignature> {
    let mut current = first;
    timeline
        .iter()
        .map(|measure| {
            if let Some(signature) = measure.time_signature {
                current = signature;
            }
            current
        })
        .collect()
}

/// Each written measure's length in file ticks: its own length (a pickup
/// bar's may be short), else its time signature's.
fn bar_lengths(timeline: &[MeasureDef], first: TimeSignature) -> Vec<u64> {
    let quarter = u64::from(DIVISION);
    timeline
        .iter()
        .zip(time_signatures(timeline, first))
        .map(|(measure, signature)| {
            let resolution = u64::from(measure.tick_resolution);
            if measure.duration_ticks > 0 && resolution > 0 {
                u64::from(measure.duration_ticks) * quarter / resolution
            } else {
                signature.measure_ticks(quarter).unwrap_or(4 * quarter)
            }
        })
        .collect()
}

/// Per written measure: the tempo changes inside it (ticks from its start,
/// BPM), from any track's beats: tempo events and Guitar Pro mix tables.
pub(crate) fn tempo_changes(score: &Score) -> Vec<Vec<(u64, f32)>> {
    let mut changes = vec![Vec::new(); score.timeline.len()];
    for track in &score.tracks {
        for (index, data) in &track.measures {
            let Some(slot) = changes.get_mut(usize::from(index.0)) else {
                continue;
            };
            for voice in data.voices.values() {
                let onsets = voice_onsets(voice, *index, &score.timeline);
                for (beat, onset) in voice.beats.iter().zip(onsets) {
                    let mix = beat
                        .gp_mix_table
                        .as_ref()
                        .and_then(|mix| mix.tempo.as_ref())
                        .map(|item| f32::from(item.value));
                    let events = beat.events.iter().filter_map(|event| match event {
                        BeatEvent::Tempo(tempo) => Some(tempo.bpm),
                        _ => None,
                    });
                    slot.extend(
                        mix.into_iter()
                            .chain(events)
                            .filter(|bpm| *bpm > 0.0)
                            .map(|bpm| (u64::from(onset), bpm)),
                    );
                }
            }
        }
    }
    for list in &mut changes {
        list.sort_by_key(|(onset, _)| *onset);
    }
    changes
}

/// The conductor track's events and the tempo map: the copyright, tempo
/// and time signature changes along the played bars, a marker where each
/// played bar opens a section.
///
/// The tempo a bar starts at is the one in effect where it's written (its
/// own, else the last before it in the score), so a D.C. back to the start
/// plays the opening tempo again.
fn conductor_events(score: &Score, bars: &[PlayedBar]) -> (Vec<Event>, TempoMap) {
    let timeline = &score.timeline;
    let mut events = Vec::new();
    if let Some(copyright) = score
        .metadata
        .copyright
        .as_deref()
        .filter(|text| !text.trim().is_empty())
    {
        events.push(Event::text(0, META_COPYRIGHT, copyright));
    }

    let inside = tempo_changes(score);
    let mut written = if score.metadata.master_tempo > 0.0 {
        score.metadata.master_tempo
    } else {
        120.0
    };
    let starts: Vec<f32> = timeline
        .iter()
        .zip(&inside)
        .map(|(measure, changes)| {
            if let Some(bpm) = measure.tempo.filter(|bpm| *bpm > 0.0) {
                written = bpm;
            }
            let start = written;
            if let Some((_, bpm)) = changes.last() {
                written = *bpm;
            }
            start
        })
        .collect();
    let signatures = time_signatures(timeline, score.metadata.time_signature);

    let mut tempo = TempoMap {
        changes: Vec::new(),
    };
    let mut current_tempo: Option<f32> = None;
    let mut current_signature: Option<TimeSignature> = None;
    for bar in bars {
        let bar_tempos = std::iter::once((0, starts.get(bar.measure).copied().unwrap_or(120.0)))
            .chain(inside.get(bar.measure).into_iter().flatten().copied());
        for (onset, bpm) in bar_tempos {
            let tick = bar.start + onset.min(bar.length);
            if current_tempo == Some(bpm) {
                continue;
            }
            current_tempo = Some(bpm);
            // A later change at the same tick replaces the earlier one.
            if tempo.changes.last().is_some_and(|(at, _)| *at == tick) {
                tempo.changes.pop();
                events.retain(|event: &Event| {
                    !(event.tick == tick
                        && matches!(&event.message, smf::Message::Meta { kind, .. } if *kind == META_TEMPO))
                });
            }
            tempo.changes.push((tick, bpm));
            events.push(tempo_event(tick, bpm));
        }
        if let Some(signature) = signatures.get(bar.measure).copied()
            && current_signature != Some(signature)
        {
            current_signature = Some(signature);
            if let Some(event) = time_signature_event(bar.start, signature) {
                events.push(event);
            }
        }
        if let Some(marker) = timeline
            .get(bar.measure)
            .and_then(|measure| measure.marker.as_ref())
            .filter(|marker| {
                marker
                    .label
                    .chars()
                    .any(|c| !c.is_whitespace() && !c.is_control())
            })
        {
            events.push(Event::text(bar.start, META_MARKER, marker.label.trim()));
        }
    }
    smf::sort_events(&mut events);
    (events, tempo)
}

/// A tempo meta event: microseconds a quarter note.
fn tempo_event(tick: u64, bpm: f32) -> Event {
    let micros = (60_000_000.0 / f64::from(bpm))
        .round()
        .clamp(1.0, 16_777_215.0) as u32;
    Event::meta(tick, META_TEMPO, micros.to_be_bytes()[1..].to_vec())
}

/// A time signature meta event; `None` for a denominator that isn't a
/// power of two (MIDI can't write it).
fn time_signature_event(tick: u64, signature: TimeSignature) -> Option<Event> {
    let denominator = signature.denominator;
    if denominator == 0 || !denominator.is_power_of_two() {
        return None;
    }
    Some(Event::meta(
        tick,
        META_TIME_SIGNATURE,
        vec![
            signature.numerator,
            denominator.trailing_zeros() as u8,
            24,
            8,
        ],
    ))
}

/// A channel per track, in order: drums on channel 10; the others on
/// their own channel from the score when it's free, else the first free
/// one (past 15 pitched tracks, they share, round the channels).
fn assign_channels(instruments: &[Option<&Instrument>]) -> Vec<u8> {
    let mut taken = [false; 16];
    taken[usize::from(DRUM_CHANNEL)] = true;
    let mut shared = 0usize;
    instruments
        .iter()
        .map(|instrument| {
            if instrument.is_some_and(is_percussion) {
                return DRUM_CHANNEL;
            }
            let own = instrument.map_or(0, |instrument| instrument.midi_channel & 0x0f);
            let free = if taken[usize::from(own)] {
                (0..16u8).find(|channel| !taken[usize::from(*channel)])
            } else {
                Some(own)
            };
            match free {
                Some(channel) => {
                    taken[usize::from(channel)] = true;
                    channel
                }
                None => {
                    let melodic: Vec<u8> = (0..16u8).filter(|c| *c != DRUM_CHANNEL).collect();
                    let channel = melodic[shared % melodic.len()];
                    shared += 1;
                    channel
                }
            }
        })
        .collect()
}

/// Whether it's a drum kit. A pitched instrument the score put on the drum
/// channel gets another channel ([`assign_channels`]).
pub(crate) fn is_percussion(instrument: &Instrument) -> bool {
    matches!(instrument.kind, InstrumentKind::Percussion)
}

/// The written measure a played bar takes its content from: itself, or
/// for a measure repeat (`%`) or a Guitar Pro simile mark on an empty
/// bar, the bar it repeats. `None` when there's none to repeat.
pub(crate) fn content_measure(
    track: &crate::model::optimized::track::Track,
    measure: usize,
) -> Option<MeasureIndex> {
    use crate::model::optimized::track::MeasureRepeatKind;
    let mut current = measure;
    // A repeat of a repeat is followed back; each step goes earlier.
    loop {
        let index = MeasureIndex(u16::try_from(current).ok()?);
        let data = track.measures.get(&index)?;
        let back = match (&data.repeat, data.gp_simile_mark.as_deref()) {
            // MusicXML writes repeated bars out: they play as written.
            (Some(_), _) if has_notes(data) => return Some(index),
            (Some(repeat), _) => match repeat.kind {
                MeasureRepeatKind::Single => 1,
                MeasureRepeatKind::Double => 2,
                MeasureRepeatKind::Fourth => 4,
                MeasureRepeatKind::Slash => return None,
            },
            (None, Some(mark)) if !has_notes(data) => match mark {
                "Simple" => 1,
                "FirstOfDouble" | "SecondOfDouble" => 2,
                _ => return Some(index),
            },
            _ => return Some(index),
        };
        current = current.checked_sub(back)?;
    }
}

fn has_notes(data: &crate::model::optimized::track::MeasureData) -> bool {
    data.voices
        .values()
        .flat_map(|voice| &voice.beats)
        .any(|beat| !beat.notes.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instrument(kind: InstrumentKind, channel: u8) -> Instrument {
        Instrument {
            name: String::new(),
            abbreviation: None,
            instrument_sound: None,
            midi_channel: channel,
            midi_port: 0,
            midi_program: 0,
            midi_bank: None,
            volume: None,
            pan: None,
            kind,
            transpose: None,
            gp_strings: Vec::new(),
        }
    }

    #[test]
    fn each_track_gets_its_own_channel_and_drums_channel_ten() {
        let guitar = instrument(InstrumentKind::Pitched, 0);
        let bass = instrument(InstrumentKind::Pitched, 0);
        let drums = instrument(InstrumentKind::Percussion, 9);
        let on_drums = instrument(InstrumentKind::Pitched, 9);
        let keys = instrument(InstrumentKind::Pitched, 4);
        let picked = [
            Some(&guitar),
            Some(&bass),
            Some(&drums),
            Some(&on_drums),
            Some(&keys),
            Some(&drums),
        ];
        assert_eq!(assign_channels(&picked), vec![0, 1, 9, 2, 4, 9]);
    }

    #[test]
    fn past_fifteen_pitched_tracks_channels_are_shared() {
        let guitar = instrument(InstrumentKind::Pitched, 0);
        let picked = vec![Some(&guitar); 17];
        let channels = assign_channels(&picked);
        assert!(!channels[..15].contains(&DRUM_CHANNEL));
        let mut first: Vec<u8> = channels[..15].to_vec();
        first.sort_unstable();
        first.dedup();
        assert_eq!(first.len(), 15);
        assert_eq!(channels[15..], [0, 1]);
    }

    #[test]
    fn tempo_and_time_signature_events() {
        assert_eq!(
            tempo_event(0, 120.0),
            Event::meta(0, META_TEMPO, vec![0x07, 0xa1, 0x20])
        );
        let six_eight = TimeSignature {
            numerator: 6,
            denominator: 8,
        };
        assert_eq!(
            time_signature_event(5, six_eight),
            Some(Event::meta(5, META_TIME_SIGNATURE, vec![6, 3, 24, 8]))
        );
        let odd = TimeSignature {
            numerator: 3,
            denominator: 6,
        };
        assert_eq!(time_signature_event(0, odd), None);
    }

    #[test]
    fn the_tempo_map_gives_the_last_change() {
        let tempo = TempoMap {
            changes: vec![(0, 100.0), (960, 140.0)],
        };
        assert_eq!(tempo.at(0), 100.0);
        assert_eq!(tempo.at(959), 100.0);
        assert_eq!(tempo.at(960), 140.0);
        assert_eq!(tempo.at(10_000), 140.0);
        let empty = TempoMap {
            changes: Vec::new(),
        };
        assert_eq!(empty.at(5), 120.0);
    }

    #[test]
    fn measure_repeats_play_the_bars_they_repeat() {
        use crate::model::optimized::{
            global::TrackId,
            track::{MeasureData, MeasureRepeat, MeasureRepeatKind, Track},
        };
        let bar = |index: u16, repeat: Option<MeasureRepeatKind>| {
            (
                MeasureIndex(index),
                MeasureData {
                    measure_index: MeasureIndex(index),
                    track_id: TrackId(0),
                    repeat: repeat.map(|kind| MeasureRepeat { kind }),
                    voices: Default::default(),
                    clef: None,
                    barline_right: None,
                    gp_line_break: 0,
                    gp_simile_mark: None,
                },
            )
        };
        let track = Track {
            id: TrackId(0),
            name: String::new(),
            instrument: crate::model::optimized::global::InstrumentId(0),
            staves: Vec::new(),
            measures: [
                bar(0, None),
                bar(1, None),
                bar(2, Some(MeasureRepeatKind::Single)),
                bar(3, Some(MeasureRepeatKind::Double)),
                bar(4, Some(MeasureRepeatKind::Slash)),
            ]
            .into(),
            gp_diagrams: Vec::new(),
        };
        assert_eq!(content_measure(&track, 1), Some(MeasureIndex(1)));
        assert_eq!(content_measure(&track, 2), Some(MeasureIndex(1)));
        assert_eq!(content_measure(&track, 3), Some(MeasureIndex(1)));
        assert_eq!(content_measure(&track, 4), None);
        assert_eq!(content_measure(&track, 9), None);
    }
}
