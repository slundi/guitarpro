//! The scale a track plays, passage by passage: the same reading as the web
//! page's Scales overlay (`scales.ts`).
//!
//! 1. The bars are cut into passages: a Viterbi path over every scale, where
//!    a note outside the scale costs, and a change of scale costs about two
//!    bars of notes outside. A passage shorter than two bars joins its
//!    neighbour.
//! 2. Each passage is named: the scale holding its notes, using them all, on
//!    the tonic (long, bass and strong-beat notes, and the last one).

use std::str::FromStr;

use super::chords::PitchClass;
use super::scales::{Scale, scale_intervals};
use crate::model::optimized::global::{InstrumentKind, Score};
use crate::model::optimized::metadata::TimeSignature;
use crate::model::optimized::note::Notehead;

/// A scale on a root (0 = C).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ScaleId {
    pub root: u8,
    pub scale: Scale,
}

/// Bars in one scale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScalePassage {
    /// First bar, 0-based, and last one (included).
    pub first: u16,
    pub last: u16,
    /// `None`: too few notes to tell.
    pub scale: Option<ScaleId>,
    /// The key signature at its first bar has flats.
    pub key_flats: bool,
}

/// The scales in the web page's order (ties go to the first), their names,
/// priors (rare ones pay a little) and where their parent major key is, in
/// semitones up from the root (`None`: symmetric, no key).
const KINDS: [(Scale, &str, f64, Option<u8>); 14] = [
    (Scale::Major, "major", 0.0, Some(0)),
    (Scale::NaturalMinor, "minor", 0.0, Some(3)),
    (Scale::HarmonicMinor, "harmonic minor", -0.2, Some(3)),
    (Scale::MelodicMinor, "melodic minor", -0.3, Some(3)),
    (Scale::PentatonicMajor, "major pentatonic", 0.0, Some(0)),
    (Scale::PentatonicMinor, "minor pentatonic", 0.0, Some(3)),
    (Scale::Blues, "blues", -0.2, Some(3)),
    (Scale::Dorian, "Dorian", -0.3, Some(10)),
    (Scale::Phrygian, "Phrygian", -0.4, Some(8)),
    (Scale::Lydian, "Lydian", -0.4, Some(7)),
    (Scale::Mixolydian, "Mixolydian", -0.3, Some(5)),
    (Scale::Locrian, "Locrian", -0.6, Some(1)),
    (Scale::WholeTone, "whole tone", -0.8, None),
    (Scale::Diminished, "diminished", -0.8, None),
];

/// Where each major key is on the circle of fifths.
const MAJOR_FIFTHS: [i8; 12] = [0, -5, 2, -3, 4, -1, 6, 1, -4, 3, -2, 5];

const MIN_BARS: usize = 2;
const MIN_PITCH_CLASSES: usize = 3;
const PATH_OUTSIDE: f64 = 3.0;
const CHANGE_COST: f64 = 6.0;
const PATH_SIZE: f64 = 0.1;
const RANK_OUTSIDE: f64 = 25.0;
const RANK_UNUSED: f64 = 0.35;
const UNUSED_SHARE: f64 = 0.02;
const RANK_ROOT: f64 = 1.5;
const RANK_FIFTH: f64 = 0.5;
const LAST_NOTE_SHARE: f64 = 0.15;
const LONGEST_BEATS: f64 = 4.0;

impl ScaleId {
    /// Its pitch classes, from the root up.
    pub fn pitch_classes(self) -> impl Iterator<Item = u8> {
        scale_intervals(self.scale)
            .iter()
            .map(move |interval| (self.root + interval) % 12)
    }

    pub fn contains(self, midi: i32) -> bool {
        let class = midi.rem_euclid(12);
        self.pitch_classes().any(|pitch| i32::from(pitch) == class)
    }

    /// "A minor pentatonic", spelled as its parent key would, else as
    /// `key_flats` says.
    pub fn name(self, key_flats: bool) -> String {
        let Some((_, kind, _, parent)) = KINDS.iter().find(|(scale, ..)| *scale == self.scale)
        else {
            return String::new();
        };
        let flats = parent.map_or(key_flats, |parent| {
            MAJOR_FIFTHS[usize::from((self.root + parent) % 12)] < 0
        });
        let root = PitchClass(self.root);
        let root = if flats {
            root.name_flat()
        } else {
            root.name_sharp()
        };
        format!("{root} {kind}")
    }
}

/// A scale's name as [`ScaleId::name`] writes it, in any case: "Bb major",
/// "f# harmonic minor".
impl FromStr for ScaleId {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let error = || format!("{value:?} is not a scale such as \"A minor pentatonic\"");
        let (root, kind) = value
            .trim()
            .split_once(char::is_whitespace)
            .ok_or_else(error)?;
        let root = (0..12u8)
            .find(|&class| {
                let class = PitchClass(class);
                root.eq_ignore_ascii_case(class.name_sharp())
                    || root.eq_ignore_ascii_case(class.name_flat())
            })
            .ok_or_else(error)?;
        let kind = kind.split_whitespace().collect::<Vec<_>>().join(" ");
        let (scale, ..) = KINDS
            .iter()
            .find(|(_, name, ..)| name.eq_ignore_ascii_case(&kind))
            .ok_or_else(error)?;
        Ok(ScaleId {
            root,
            scale: *scale,
        })
    }
}

/// A sounding note of a bar.
#[derive(Copy, Clone)]
struct Note {
    pitch: i32,
    /// File ticks from the bar's start, and how long.
    onset: u32,
    duration: u32,
}

struct Bar {
    /// One beat of its time signature, in ticks.
    beat: u32,
    notes: Vec<Note>,
}

/// Weights per pitch class: how much of each sounds, and how much it sounds
/// like a tonic.
#[derive(Copy, Clone, Default)]
struct Weights {
    notes: [f64; 12],
    tonic: [f64; 12],
}

impl Weights {
    fn of(bar: &Bar) -> Self {
        let mut weights = Weights::default();
        let beat = bar.beat.max(1);
        for note in &bar.notes {
            let length = (f64::from(note.duration) / f64::from(beat)).clamp(0.25, LONGEST_BEATS);
            let strong = match note.onset {
                0 => 2.0,
                onset if onset % beat == 0 => 1.25,
                _ => 1.0,
            };
            let lowest = bar
                .notes
                .iter()
                .filter(|other| other.onset == note.onset)
                .all(|other| note.pitch <= other.pitch);
            let bass = if lowest { 1.5 } else { 1.0 };
            let class = class_of(note.pitch);
            weights.notes[class] += length;
            weights.tonic[class] += length * strong * bass;
        }
        weights
    }

    fn has_notes(&self) -> bool {
        self.notes.iter().any(|&weight| weight > 0.0)
    }
}

fn class_of(pitch: i32) -> usize {
    usize::try_from(pitch.rem_euclid(12)).unwrap_or(0)
}

struct Candidate {
    id: ScaleId,
    members: [bool; 12],
    size: usize,
    prior: f64,
}

fn candidates() -> Vec<Candidate> {
    KINDS
        .iter()
        .flat_map(|&(scale, _, prior, _)| {
            (0..12u8).map(move |root| {
                let id = ScaleId { root, scale };
                let mut members = [false; 12];
                for class in id.pitch_classes() {
                    members[usize::from(class)] = true;
                }
                Candidate {
                    id,
                    members,
                    size: scale_intervals(scale).len(),
                    prior,
                }
            })
        })
        .collect()
}

/// The passages of track `track_index`, in order; none for percussion or a
/// track that isn't there.
pub fn detect_scales(score: &Score, track_index: usize) -> Vec<ScalePassage> {
    let Some((bars, key_flats)) = bars_of(score, track_index) else {
        return Vec::new();
    };
    let flats = |bar: usize| key_flats.get(bar).copied().unwrap_or(false);
    passages(&bars)
        .into_iter()
        .map(|(first, last, scale)| ScalePassage {
            first: u16::try_from(first).unwrap_or(u16::MAX),
            last: u16::try_from(last).unwrap_or(u16::MAX),
            scale,
            key_flats: flats(first),
        })
        .collect()
}

/// Each bar's sounding notes (a tied one sounds on, so it counts), and
/// whether its key signature has flats.
fn bars_of(score: &Score, track_index: usize) -> Option<(Vec<Bar>, Vec<bool>)> {
    let track = score.tracks.get(track_index)?;
    let instrument = score.instruments.get(usize::from(track.instrument.0));
    let capo = match instrument.map(|instrument| &instrument.kind) {
        Some(InstrumentKind::Percussion) => return None,
        Some(InstrumentKind::Stringed { capo, .. }) => i32::from(*capo),
        _ => 0,
    };
    let mut time = TimeSignature {
        numerator: 4,
        denominator: 4,
    };
    let mut fifths = 0;
    let mut flats = Vec::with_capacity(score.timeline.len());
    let mut bars = Vec::with_capacity(score.timeline.len());
    for measure in &score.timeline {
        time = measure.time_signature.unwrap_or(time);
        fifths = measure.key_signature.map_or(fifths, |key| key.fifths());
        flats.push(fifths < 0);
        let quarter = measure.quarter();
        let denominator = u32::from(time.denominator.max(1));
        let unit = (quarter * 4 / denominator).max(1);
        let compound = denominator == 8 && time.numerator.is_multiple_of(3) && time.numerator > 3;
        let mut notes = Vec::new();
        let voices = track
            .measures
            .get(&measure.index)
            .into_iter()
            .flat_map(|data| data.voices.values());
        for voice in voices {
            for (beat, onset) in voice.beats.iter().zip(voice.beat_starts(quarter)) {
                if beat.gp_empty || beat.gp_rest || beat.is_grace_beat() {
                    continue;
                }
                let duration = beat.duration.ticks(quarter);
                let sounding = beat
                    .notes
                    .iter()
                    .filter(|note| !note.gp_is_rest && !matches!(note.notehead, Some(Notehead::X)));
                notes.extend(sounding.filter_map(|note| {
                    Some(Note {
                        pitch: note.pitch?.midi() + capo,
                        onset,
                        duration,
                    })
                }));
            }
        }
        bars.push(Bar {
            beat: if compound { unit * 3 } else { unit },
            notes,
        });
    }
    Some((bars, flats))
}

/// `(first, last, scale)` of each passage.
fn passages(bars: &[Bar]) -> Vec<(usize, usize, Option<ScaleId>)> {
    let candidates = candidates();
    let weights: Vec<Weights> = bars.iter().map(Weights::of).collect();
    let path = best_path(&candidates, &weights);
    let runs = join_short(runs_of(&path, &weights));
    let name = |first: usize, last: usize| {
        rank(
            &candidates,
            &weights,
            first,
            last,
            last_pitch(bars, first, last),
        )
    };
    let mut found: Vec<(usize, usize, Option<ScaleId>)> = Vec::new();
    for (first, last, _) in runs {
        let scale = name(first, last);
        match found.last_mut() {
            // Ranked on their own, two runs may name the same scale: one.
            Some(previous) if previous.2 == scale => {
                previous.1 = last;
                previous.2 = name(previous.0, last);
            }
            _ => found.push((first, last, scale)),
        }
    }
    found
}

/// Each bar's candidate on the path explaining the bars best.
fn best_path(candidates: &[Candidate], bars: &[Weights]) -> Vec<usize> {
    let highest = |totals: &[f64]| {
        (1..totals.len()).fold(0, |best, index| {
            if totals[index] > totals[best] {
                index
            } else {
                best
            }
        })
    };
    let mut totals = vec![0.0_f64; candidates.len()];
    let mut from: Vec<Vec<usize>> = Vec::with_capacity(bars.len());
    for weights in bars {
        let best = highest(&totals);
        let switched = totals[best] - CHANGE_COST;
        let mut came = Vec::with_capacity(candidates.len());
        totals = candidates
            .iter()
            .enumerate()
            .map(|(index, candidate)| {
                // Staying wins ties: a change needs the notes to ask for it.
                let stay = totals[index] >= switched;
                came.push(if stay { index } else { best });
                let inside = -PATH_SIZE * (candidate.size as f64).ln();
                let score: f64 = weights
                    .notes
                    .iter()
                    .zip(candidate.members)
                    .map(|(&weight, member)| weight * if member { inside } else { -PATH_OUTSIDE })
                    .sum();
                if stay {
                    totals[index] + score
                } else {
                    switched + score
                }
            })
            .collect();
        from.push(came);
    }
    let mut state = highest(&totals);
    let mut path = vec![0; bars.len()];
    for (slot, came) in path.iter_mut().zip(&from).rev() {
        *slot = state;
        state = came[state];
    }
    path
}

/// Runs of equal candidates; bars before the first note belong to none.
fn runs_of(path: &[usize], weights: &[Weights]) -> Vec<(usize, usize, usize)> {
    let mut runs: Vec<(usize, usize, usize)> = Vec::new();
    let Some(start) = weights.iter().position(Weights::has_notes) else {
        return runs;
    };
    for (bar, &state) in path.iter().enumerate().skip(start) {
        match runs.last_mut() {
            Some(run) if run.2 == state => run.1 = bar,
            _ => runs.push((bar, bar, state)),
        }
    }
    runs
}

/// Runs shorter than [`MIN_BARS`] join the one before (the first joins the
/// one after); one between two runs of the same scale joins them.
fn join_short(mut runs: Vec<(usize, usize, usize)>) -> Vec<(usize, usize, usize)> {
    while runs.len() > 1 {
        let Some(short) = runs.iter().position(|run| run.1 - run.0 + 1 < MIN_BARS) else {
            break;
        };
        let after = runs.get(short + 1).map(|run| (run.1, run.2));
        if short == 0 {
            runs[1].0 = runs[0].0;
            runs.remove(0);
        } else if let Some((end, state)) = after
            && runs[short - 1].2 == state
        {
            runs[short - 1].1 = end;
            runs.drain(short..=short + 1);
        } else {
            runs[short - 1].1 = runs[short].1;
            runs.remove(short);
        }
    }
    runs
}

/// The best name for bars `first..=last`.
fn rank(
    candidates: &[Candidate],
    bars: &[Weights],
    first: usize,
    last: usize,
    last_pitch: Option<i32>,
) -> Option<ScaleId> {
    let mut sum = Weights::default();
    for bar in bars.get(first..=last)? {
        for class in 0..12 {
            sum.notes[class] += bar.notes[class];
            sum.tonic[class] += bar.tonic[class];
        }
    }
    if sum.notes.iter().filter(|&&weight| weight > 0.0).count() < MIN_PITCH_CLASSES {
        return None;
    }
    let total: f64 = sum.notes.iter().sum();
    let tonic_total: f64 = sum.tonic.iter().sum();
    let mut tonic = sum.tonic.map(|weight| weight / tonic_total);
    // The passage ends on its tonic, more often than not.
    if let Some(pitch) = last_pitch {
        tonic[class_of(pitch)] += LAST_NOTE_SHARE;
    }
    let score = |candidate: &Candidate| {
        let mut outside = 0.0;
        let mut unused = 0.0;
        for (class, &weight) in sum.notes.iter().enumerate() {
            let share = weight / total;
            if !candidate.members[class] {
                outside += share;
            } else if share < UNUSED_SHARE {
                unused += 1.0;
            }
        }
        let root = usize::from(candidate.id.root);
        let fifth = (root + 7) % 12;
        let on_fifth = if candidate.members[fifth] {
            RANK_FIFTH * tonic[fifth]
        } else {
            0.0
        };
        -RANK_OUTSIDE * outside - RANK_UNUSED * unused
            + RANK_ROOT * tonic[root]
            + on_fifth
            + candidate.prior
    };
    // Ties: the lowest root, then the table's order.
    candidates
        .iter()
        .map(|candidate| (score(candidate), candidate.id))
        .reduce(|best, next| {
            let better = next.0 > best.0 || (next.0 == best.0 && next.1.root < best.1.root);
            if better { next } else { best }
        })
        .map(|(_, id)| id)
}

/// The last note sounding in bars `first..=last` (the lowest struck then).
fn last_pitch(bars: &[Bar], first: usize, last: usize) -> Option<i32> {
    bars.get(first..=last)?.iter().rev().find_map(|bar| {
        let onset = bar.notes.iter().map(|note| note.onset).max()?;
        let struck = bar.notes.iter().filter(|note| note.onset == onset);
        struck.map(|note| note.pitch).min()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 4/4 bar of `(pitch, onset, length)` in beats.
    fn bar(notes: &[(i32, f32, f32)]) -> Bar {
        Bar {
            beat: 960,
            notes: notes
                .iter()
                .map(|&(pitch, onset, length)| Note {
                    pitch,
                    onset: (onset * 960.0) as u32,
                    duration: (length * 960.0) as u32,
                })
                .collect(),
        }
    }

    /// A minor pentatonic riff resting on a low A, `times` over.
    fn riff(times: usize) -> Vec<Bar> {
        (0..times)
            .flat_map(|_| {
                [
                    bar(&[
                        (45, 0.0, 2.0),
                        (60, 2.0, 0.5),
                        (62, 2.5, 0.5),
                        (64, 3.0, 0.5),
                        (67, 3.5, 0.5),
                    ]),
                    bar(&[
                        (45, 0.0, 1.0),
                        (67, 1.0, 1.0),
                        (64, 2.0, 1.0),
                        (57, 3.0, 1.0),
                    ]),
                ]
            })
            .collect()
    }

    fn names(bars: &[Bar]) -> Vec<(usize, usize, String)> {
        passages(bars)
            .into_iter()
            .map(|(first, last, scale)| {
                (
                    first,
                    last,
                    scale.map_or_else(String::new, |id| id.name(false)),
                )
            })
            .collect()
    }

    #[test]
    fn a_riff_is_one_pentatonic_and_a_change_is_found() {
        assert_eq!(names(&riff(4)), [(0, 7, "A minor pentatonic".to_string())]);
        let mut bars = riff(4);
        for _ in 0..4 {
            bars.push(bar(&[
                (52, 0.0, 0.5),
                (54, 0.5, 0.5),
                (56, 1.0, 0.5),
                (57, 1.5, 0.5),
                (59, 2.0, 0.5),
                (61, 2.5, 0.5),
                (63, 3.0, 0.5),
                (64, 3.5, 0.5),
            ]));
            bars.push(bar(&[(40, 0.0, 2.0), (56, 2.0, 1.0), (59, 3.0, 1.0)]));
        }
        assert_eq!(
            names(&bars),
            [
                (0, 7, "A minor pentatonic".to_string()),
                (8, 15, "E major".to_string())
            ]
        );
    }

    #[test]
    fn too_few_notes_name_nothing() {
        assert_eq!(names(&[bar(&[(45, 0.0, 4.0)])]), [(0, 0, String::new())]);
        assert!(passages(&[bar(&[])]).is_empty());
    }

    #[test]
    fn reads_and_spells_names() -> Result<(), String> {
        let id: ScaleId = "bb  Major".parse()?;
        assert_eq!(id.name(false), "Bb major");
        assert_eq!("A# major".parse::<ScaleId>()?, id);
        assert!("H major".parse::<ScaleId>().is_err());
        assert!("A".parse::<ScaleId>().is_err());
        Ok(())
    }
}
