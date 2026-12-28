//! A score's mood over time (the moodbar): the song as played, repeats and
//! jumps unrolled, cut into slices of equal duration, each with
//!
//! - an **energy**: how intense it is compared with the rest of the song,
//!   from the share of tracks playing, the notes and drum hits per second,
//!   the dynamics, distortion and palm muting, and the tempo;
//! - a **register**: how low or high its pitched notes are (drums left
//!   out), a dark/light cue rather than an emotion;
//! - per track, how **busy** it is (where a track plays at all).

use std::collections::HashSet;

use crate::analysis::fingering::voice_onsets;
use crate::audio::midi_export::{
    DIVISION, content_measure, is_percussion, played_bars, tempo_changes,
};
use crate::model::optimized::beat::Dynamic;
use crate::model::optimized::global::{InstrumentKind, Score};
use crate::model::optimized::note::{Articulation, TechniqueKind, TieType};

/// Bump whenever the numbers change: a stored mood of another version must
/// be computed again.
pub const MOOD_VERSION: u32 = 1;

/// The slices a stored or served mood is cut into.
pub const MOOD_SLICES: usize = 48;

/// The pitches (MIDI) shown as the darkest and the lightest register.
const LOW_PITCH: f32 = 40.0;
const HIGH_PITCH: f32 = 76.0;

const DEFAULT_BPM: f32 = 120.0;
/// The velocity of a voice before its first dynamic (GP's forte).
const DEFAULT_VELOCITY: u8 = 96;
/// What an accent adds to a note's velocity.
const ACCENT_VELOCITY: u8 = 16;

/// One slice of the song.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MoodSlice {
    /// 1 (calmest) to 255 (most intense); 0 when nothing plays.
    pub energy: u8,
    /// 1 (lowest) to 255 (highest); 0 without a pitched note.
    pub register: u8,
    /// The written bar (0-based) playing in the middle of the slice.
    pub bar: u16,
    /// Which time through its repeat that bar is (1-based).
    pub pass: u8,
}

/// How busy a track is in a slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord)]
pub enum Busy {
    #[default]
    Silent,
    /// Up to one onset per beat, or notes held over.
    Low,
    /// Up to two.
    Medium,
    /// Up to four.
    High,
    Full,
}

impl Busy {
    fn of(sounding: bool, onsets: usize, quarters: f32) -> Busy {
        if !sounding {
            return Busy::Silent;
        }
        // A little slack: a slice boundary rarely falls on a beat.
        let per_quarter = onsets as f32 / quarters.max(f32::EPSILON);
        match per_quarter {
            rate if rate <= 1.1 => Busy::Low,
            rate if rate <= 2.2 => Busy::Medium,
            rate if rate <= 4.4 => Busy::High,
            _ => Busy::Full,
        }
    }
}

/// The mood of a score.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mood {
    /// Empty when nothing plays (or the song is too long to unroll).
    pub slices: Vec<MoodSlice>,
    /// Per score track, how busy it is in each slice.
    pub tracks: Vec<Vec<Busy>>,
    /// How long the song plays.
    pub seconds: f32,
}

impl Mood {
    /// The slices as stored: (energy, register) byte pairs.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.slices
            .iter()
            .flat_map(|slice| [slice.energy, slice.register])
            .collect()
    }
}

/// The colour of a slice: the hue from its register (violet, blue, green,
/// yellow, orange; grey without a pitch), the brightness from its energy.
/// The web viewer's `moodColor` (`mood.ts`) does the same.
pub fn mood_color(energy: u8, register: u8) -> [u8; 3] {
    const STOPS: [[f32; 3]; 5] = [
        [110.0, 70.0, 190.0],
        [60.0, 120.0, 220.0],
        [60.0, 190.0, 110.0],
        [230.0, 205.0, 60.0],
        [255.0, 145.0, 40.0],
    ];
    let hue = if register == 0 {
        [150.0; 3]
    } else {
        let place = f32::from(register - 1) / 254.0 * 4.0;
        let below = (place as usize).min(3);
        let part = place - below as f32;
        std::array::from_fn(|channel| {
            STOPS[below][channel] * (1.0 - part) + STOPS[below + 1][channel] * part
        })
    };
    let brightness = 0.3 + 0.7 * f32::from(energy) / 255.0;
    hue.map(|channel| (channel * brightness).round() as u8)
}

/// A note as it plays.
struct Sounding {
    track: usize,
    start: f32,
    end: f32,
    /// MIDI pitch; `None` for a drum hit.
    pitch: Option<i32>,
    /// How much it counts as a drum hit (0 for a pitched note).
    drum: f32,
    velocity: u8,
    heavy: bool,
    attack: bool,
}

/// One played bar on the clock.
struct Bar {
    start: f32,
    end: f32,
    /// Its length in quarter notes.
    quarters: f32,
    measure: usize,
    pass: u8,
    /// (tick from the bar start, seconds from the song start, BPM) where
    /// each tempo in the bar starts.
    tempos: Vec<(u64, f32, f32)>,
}

impl Bar {
    /// Seconds from the song start at `tick` from the bar start.
    fn seconds_at(&self, tick: u64) -> f32 {
        let (from, seconds, bpm) = self
            .tempos
            .iter()
            .rev()
            .find(|(from, _, _)| *from <= tick)
            .copied()
            .unwrap_or((0, self.start, DEFAULT_BPM));
        seconds + (tick - from) as f32 / f32::from(DIVISION) * 60.0 / bpm
    }

    fn bpm(&self) -> f32 {
        let seconds = self.end - self.start;
        if seconds > 0.0 {
            self.quarters * 60.0 / seconds
        } else {
            DEFAULT_BPM
        }
    }
}

/// The played bars on the clock.
fn clock(score: &Score) -> Vec<Bar> {
    let Ok(played) = played_bars(score) else {
        return Vec::new();
    };
    let changes = tempo_changes(score);
    // The tempo each written bar starts at: the last set before it.
    let mut current = if score.metadata.master_tempo > 0.0 {
        score.metadata.master_tempo
    } else {
        DEFAULT_BPM
    };
    let opening: Vec<f32> = score
        .timeline
        .iter()
        .zip(&changes)
        .map(|(def, inside)| {
            if let Some(tempo) = def.tempo.filter(|tempo| *tempo > 0.0) {
                current = tempo;
            }
            let at_start = current;
            if let Some((_, last)) = inside.last() {
                current = *last;
            }
            at_start
        })
        .collect();
    let mut seconds = 0.0f32;
    played
        .iter()
        .map(|bar| {
            let start = seconds;
            let mut tick = 0u64;
            let mut bpm = opening.get(bar.measure).copied().unwrap_or(current);
            let mut tempos = vec![(0, start, bpm)];
            for &(at, next) in changes.get(bar.measure).into_iter().flatten() {
                let at = at.min(bar.length);
                seconds += (at - tick) as f32 / f32::from(DIVISION) * 60.0 / bpm;
                tick = at;
                bpm = next;
                tempos.push((at, seconds, bpm));
            }
            seconds += (bar.length - tick) as f32 / f32::from(DIVISION) * 60.0 / bpm;
            Bar {
                start,
                end: seconds,
                quarters: bar.length as f32 / f32::from(DIVISION),
                measure: bar.measure,
                pass: bar.pass,
                tempos,
            }
        })
        .collect()
}

/// How much a drum key drives the song: crashes and the open hi-hat more.
fn drum_weight(key: i32) -> f32 {
    match key {
        49 | 52 | 55 | 57 => 3.0,
        46 => 2.0,
        _ => 1.0,
    }
}

/// Every note of the score as played.
fn soundings(score: &Score, bars: &[Bar]) -> Vec<Sounding> {
    let mut notes = Vec::new();
    for (track_index, track) in score.tracks.iter().enumerate() {
        let instrument = score.instruments.get(usize::from(track.instrument.0));
        let drums = instrument.is_some_and(is_percussion);
        // General MIDI's overdriven and distortion guitars.
        let distorted = instrument.is_some_and(|found| matches!(found.midi_program, 29 | 30));
        let capo = match instrument.map(|found| &found.kind) {
            Some(InstrumentKind::Stringed { capo, .. }) => i32::from(*capo),
            _ => 0,
        };
        let mut dynamics: [u8; 16] = [DEFAULT_VELOCITY; 16];
        for bar in bars {
            let Some(index) = content_measure(track, bar.measure) else {
                continue;
            };
            let Some(data) = track.measures.get(&index) else {
                continue;
            };
            let mut voices: Vec<_> = data.voices.iter().collect();
            voices.sort_unstable_by_key(|(voice, _)| **voice);
            for (&voice_id, voice) in voices {
                let dynamic = &mut dynamics[usize::from(voice_id) % 16];
                let onsets = voice_onsets(voice, index, &score.timeline);
                for (beat, onset) in voice.beats.iter().zip(onsets) {
                    if let Some(found) = beat.dynamic.as_ref().and_then(Dynamic::playback_velocity)
                    {
                        *dynamic = found;
                    }
                    if beat.gp_empty || beat.gp_rest || beat.is_grace_beat() {
                        continue;
                    }
                    let onset = u64::from(onset);
                    let start = bar.seconds_at(onset);
                    let end =
                        bar.seconds_at(onset + u64::from(beat.duration.ticks(DIVISION.into())));
                    for note in beat.notes.iter().filter(|note| !note.gp_is_rest) {
                        let pitch = note.pitch.map(|pitch| pitch.midi());
                        let key = if drums {
                            pitch.or_else(|| note.fret.map(i32::from))
                        } else {
                            pitch
                        };
                        let Some(key) = key else { continue };
                        let accent = note.articulations.iter().any(|articulation| {
                            matches!(articulation, Articulation::Accent | Articulation::Marcato)
                        });
                        let muted = note
                            .techniques
                            .iter()
                            .any(|technique| technique.kind == TechniqueKind::HalfMuted);
                        notes.push(Sounding {
                            track: track_index,
                            start,
                            end,
                            pitch: (!drums).then(|| key + capo),
                            drum: if drums { drum_weight(key) } else { 0.0 },
                            velocity: dynamic.saturating_add(if accent {
                                ACCENT_VELOCITY
                            } else {
                                0
                            }),
                            heavy: !drums && (distorted || muted),
                            attack: !matches!(note.tie, Some(TieType::End | TieType::Continue)),
                        });
                    }
                }
            }
        }
    }
    notes
}

/// What is heard in one slice.
#[derive(Default)]
struct Heard {
    /// Per track: the moments a note starts (microseconds).
    onsets: Vec<HashSet<u64>>,
    sounding: Vec<bool>,
    pitched_attacks: u32,
    drum_hits: f32,
    attacks: u32,
    heavy_attacks: u32,
    velocity_sum: u32,
    pitch_sum: f32,
    pitch_weight: f32,
}

/// The signals mixed into the energy: (weight, the least spread it is
/// measured against, so that a nearly constant signal stays quiet).
const SIGNALS: [(f32, f32); 6] = [
    (1.0, 0.15), // share of tracks playing
    (1.0, 1.0),  // pitched notes per second
    (1.0, 1.0),  // drum hits per second
    (0.75, 8.0), // velocity
    (0.5, 0.15), // share of heavy notes
    (0.5, 10.0), // tempo (BPM)
];

/// Each slice's energy, from its signals against the song's own average.
fn energies(signals: &[Option<[f32; SIGNALS.len()]>]) -> Vec<u8> {
    let heard: Vec<&[f32; SIGNALS.len()]> = signals.iter().flatten().collect();
    let count = heard.len().max(1) as f32;
    // Per signal that changes at all: its mean and spread.
    let stats: [Option<(f32, f32)>; SIGNALS.len()] = std::array::from_fn(|signal| {
        let mean = heard.iter().map(|values| values[signal]).sum::<f32>() / count;
        let variance = heard
            .iter()
            .map(|values| (values[signal] - mean).powi(2))
            .sum::<f32>()
            / count;
        let spread = variance.sqrt();
        (spread > 1e-3).then(|| (mean, spread.max(SIGNALS[signal].1)))
    });
    let weights: f32 = SIGNALS
        .iter()
        .zip(&stats)
        .filter(|(_, stat)| stat.is_some())
        .map(|((weight, _), _)| weight)
        .sum();
    signals
        .iter()
        .map(|values| {
            let Some(values) = values else { return 0 };
            let score: f32 = stats
                .iter()
                .enumerate()
                .filter_map(|(signal, stat)| {
                    let (mean, spread) = (*stat)?;
                    Some(SIGNALS[signal].0 * (values[signal] - mean) / spread)
                })
                .sum::<f32>()
                / weights.max(f32::EPSILON);
            // Half for an average slice; 1.5 spreads off reaches an end.
            let level = (0.5 + score / 3.0).clamp(0.0, 1.0);
            1 + (level * 254.0).round() as u8
        })
        .collect()
}

/// The mood of `score`, cut into `count` slices.
pub fn score_mood(score: &Score, count: usize) -> Mood {
    let bars = clock(score);
    let notes = soundings(score, &bars);
    let seconds = bars.last().map_or(0.0, |bar| bar.end);
    if notes.is_empty() || count == 0 || seconds <= 0.0 {
        return Mood {
            slices: Vec::new(),
            tracks: vec![Vec::new(); score.tracks.len()],
            seconds,
        };
    }
    let length = seconds / count as f32;
    let slice_of = |time: f32| ((time / length).max(0.0) as usize).min(count - 1);
    let track_count = score.tracks.len();
    let mut heard: Vec<Heard> = (0..count)
        .map(|_| Heard {
            onsets: vec![HashSet::new(); track_count],
            sounding: vec![false; track_count],
            ..Heard::default()
        })
        .collect();
    let mut playing_tracks = HashSet::new();
    // A note's edge on a slice boundary doesn't spill over it.
    let edge = length * 1e-3;
    for note in &notes {
        playing_tracks.insert(note.track);
        let first = slice_of(note.start + edge);
        let last = slice_of(note.end - edge).max(first);
        if note.attack {
            let slice = &mut heard[first];
            slice.onsets[note.track].insert((note.start * 1e6) as u64);
            slice.attacks += 1;
            slice.velocity_sum += u32::from(note.velocity);
            slice.heavy_attacks += u32::from(note.heavy);
            slice.drum_hits += note.drum;
            slice.pitched_attacks += u32::from(note.pitch.is_some());
        }
        for (index, slice) in heard.iter_mut().enumerate().take(last + 1).skip(first) {
            slice.sounding[note.track] = true;
            if let Some(pitch) = note.pitch {
                let from = index as f32 * length;
                let overlap = (note.end.min(from + length) - note.start.max(from)).max(edge);
                slice.pitch_sum += pitch as f32 * overlap;
                slice.pitch_weight += overlap;
            }
        }
    }

    // The quarter notes and the tempo of each slice.
    let mut quarters = vec![0.0f32; count];
    let mut tempo = vec![0.0f32; count];
    for bar in &bars {
        let duration = bar.end - bar.start;
        if duration <= 0.0 {
            continue;
        }
        let last = slice_of(bar.end - edge);
        for index in slice_of(bar.start + edge)..=last {
            let from = index as f32 * length;
            let overlap = (bar.end.min(from + length) - bar.start.max(from)).max(0.0);
            quarters[index] += bar.quarters * overlap / duration;
            tempo[index] += bar.bpm() * overlap / length;
        }
    }

    let signals: Vec<Option<[f32; SIGNALS.len()]>> = heard
        .iter()
        .zip(&tempo)
        .map(|(slice, &bpm)| {
            let tracks = slice.sounding.iter().filter(|playing| **playing).count();
            (tracks > 0).then(|| {
                let attacks = slice.attacks.max(1) as f32;
                [
                    tracks as f32 / playing_tracks.len().max(1) as f32,
                    slice.pitched_attacks as f32 / length,
                    slice.drum_hits / length,
                    if slice.attacks > 0 {
                        slice.velocity_sum as f32 / attacks
                    } else {
                        f32::from(DEFAULT_VELOCITY)
                    },
                    slice.heavy_attacks as f32 / attacks,
                    bpm,
                ]
            })
        })
        .collect();

    let slices = energies(&signals)
        .into_iter()
        .zip(&heard)
        .enumerate()
        .map(|(index, (energy, slice))| {
            let middle = (index as f32 + 0.5) * length;
            let bar = bars
                .get(bars.partition_point(|bar| bar.end <= middle))
                .or_else(|| bars.last());
            let register = if slice.pitch_weight > 0.0 {
                let pitch = slice.pitch_sum / slice.pitch_weight;
                let level = ((pitch - LOW_PITCH) / (HIGH_PITCH - LOW_PITCH)).clamp(0.0, 1.0);
                1 + (level * 254.0).round() as u8
            } else {
                0
            };
            MoodSlice {
                energy,
                register,
                bar: bar.map_or(0, |bar| u16::try_from(bar.measure).unwrap_or(u16::MAX)),
                pass: bar.map_or(1, |bar| bar.pass),
            }
        })
        .collect();
    let tracks = (0..track_count)
        .map(|track| {
            heard
                .iter()
                .zip(&quarters)
                .map(|(slice, &length)| {
                    Busy::of(slice.sounding[track], slice.onsets[track].len(), length)
                })
                .collect()
        })
        .collect();
    Mood {
        slices,
        tracks,
        seconds,
    }
}
