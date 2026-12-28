//! The chords a whole track plays, struck together or as an arpeggio, bar by
//! bar. The same reading as the web page's Chords overlay (`chords.ts`): the
//! templates of [`chords`](super::chords), scored by notes left over then
//! notes missing, bigger chords first, a tie preferring the root in the bass.
//! Only notes struck together may make a power chord or a 7th chord without
//! its fifth.
//!
//! Windows are adaptive: the whole bar when its halves don't name another
//! chord, else its halves, else each beat (dotted quarters in 6/8, 9/8,
//! 12/8), else each onset struck as a block. A chord equal to the one before
//! is left out, until a bar without any.

use std::collections::{BTreeMap, BTreeSet};

use super::chords::{PitchClass, TEMPLATES};
use crate::model::optimized::global::{InstrumentKind, Score};
use crate::model::optimized::metadata::TimeSignature;
use crate::model::optimized::note::{Note, Notehead, TieType};
use crate::model::optimized::spans::BeatRef;

/// A chord found on a track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedChord {
    /// The beat its first note is on.
    pub at: BeatRef,
    /// "F5", "Am", "Dm/A".
    pub name: String,
    /// The shape it's played with on a fretted track: each string (as the
    /// notes number it) at the first fret it's played at.
    pub shape: Vec<(u8, u8)>,
}

/// A note struck in a bar.
#[derive(Copy, Clone)]
struct Struck {
    /// Sounding MIDI pitch.
    pitch: i32,
    /// File ticks from the bar's start.
    onset: u32,
    at: BeatRef,
    position: Option<(u8, u8)>,
}

struct Bar {
    notes: Vec<Struck>,
    length: u32,
    /// One beat of its time signature.
    beat: u32,
    flats: bool,
}

struct Found {
    name: String,
    /// Its notes, by onset.
    notes: Vec<Struck>,
}

/// The chords of track `track_index`, in order; none for percussion or a
/// track that isn't there.
pub fn detect_chords(score: &Score, track_index: usize) -> Vec<DetectedChord> {
    let Some(track) = score.tracks.get(track_index) else {
        return Vec::new();
    };
    let instrument = score.instruments.get(usize::from(track.instrument.0));
    let capo = match instrument.map(|instrument| &instrument.kind) {
        Some(InstrumentKind::Percussion) => return Vec::new(),
        Some(InstrumentKind::Stringed { capo, .. }) => i32::from(*capo),
        _ => 0,
    };
    let mut time = TimeSignature {
        numerator: 4,
        denominator: 4,
    };
    let mut fifths = 0;
    let mut previous: Option<String> = None;
    let mut chords = Vec::new();
    for measure in &score.timeline {
        time = measure.time_signature.unwrap_or(time);
        fifths = measure.key_signature.map_or(fifths, |key| key.fifths());
        let quarter = measure.quarter();
        let (numerator, denominator) = (
            u32::from(time.numerator),
            u32::from(time.denominator.max(1)),
        );
        let unit = (quarter * 4 / denominator).max(1);
        let compound = denominator == 8 && numerator % 3 == 0 && numerator > 3;
        let mut bar = Bar {
            notes: Vec::new(),
            length: quarter * 4 * numerator / denominator,
            beat: if compound { unit * 3 } else { unit },
            flats: fifths < 0,
        };
        let voices = track
            .measures
            .get(&measure.index)
            .into_iter()
            .flat_map(|data| &data.voices);
        for (&voice, content) in voices {
            let onsets = content.beat_starts(quarter);
            for (index, (beat, onset)) in content.beats.iter().zip(onsets).enumerate() {
                if beat.gp_empty || beat.gp_rest || beat.is_grace_beat() {
                    continue;
                }
                for note in beat.notes.iter().filter(|note| sounds(note)) {
                    let Some(pitch) = note.pitch else {
                        continue;
                    };
                    bar.length = bar.length.max(onset + 1);
                    bar.notes.push(Struck {
                        pitch: pitch.midi() + capo,
                        onset,
                        at: BeatRef {
                            measure: measure.index,
                            voice,
                            beat: index,
                        },
                        position: note.string.zip(note.fret),
                    });
                }
            }
        }
        let beats = ((bar.length + bar.beat / 2) / bar.beat).max(1);
        let found = chords_of_beats(&bar, 0, beats);
        if found.is_empty() {
            previous = None;
        }
        for chord in found {
            if previous.as_ref() == Some(&chord.name) {
                continue;
            }
            previous = Some(chord.name.clone());
            let Some(first) = chord.notes.first() else {
                continue;
            };
            let mut shape = BTreeMap::new();
            for (string, fret) in chord.notes.iter().filter_map(|note| note.position) {
                shape.entry(string).or_insert(fret);
            }
            chords.push(DetectedChord {
                at: first.at,
                name: chord.name,
                shape: shape.into_iter().collect(),
            });
        }
    }
    chords
}

/// Struck here and pitched: not a rest, a dead note or the end of a tie.
fn sounds(note: &Note) -> bool {
    !note.gp_is_rest
        && !matches!(note.notehead, Some(Notehead::X))
        && !matches!(note.tie, Some(TieType::End | TieType::Continue))
}

/// The chords of beats `first..last`: one for them all when they make one
/// that its halves don't contradict (C then G isn't one "Cmaj9"), else
/// those of each half, down to each beat, then each onset.
fn chords_of_beats(bar: &Bar, first: u32, last: u32) -> Vec<Found> {
    let start = first * bar.beat;
    let end = bar.length.min(last * bar.beat);
    let whole = chord_in(bar, start, end);
    if last - first > 1 {
        let middle = first + (last - first) / 2;
        let mut halves = chords_of_beats(bar, first, middle);
        halves.extend(chords_of_beats(bar, middle, last));
        return match whole {
            Some(whole) if halves.iter().all(|part| part.name == whole.name) => vec![whole],
            _ => halves,
        };
    }
    if let Some(whole) = whole {
        return vec![whole];
    }
    // One beat that isn't one chord: the blocks struck in it.
    let onsets: BTreeSet<u32> = bar
        .notes
        .iter()
        .map(|note| note.onset)
        .filter(|onset| (start..end).contains(onset))
        .collect();
    onsets
        .into_iter()
        .filter_map(|onset| chord_in(bar, onset, onset + 1))
        .collect()
}

/// The chord the notes of `start..end` make.
fn chord_in(bar: &Bar, start: u32, end: u32) -> Option<Found> {
    let mut notes: Vec<Struck> = bar
        .notes
        .iter()
        .filter(|note| (start..end).contains(&note.onset))
        .copied()
        .collect();
    notes.sort_by_key(|note| note.onset);
    let onset = notes.first()?.onset;
    // A power chord needs two notes struck at once somewhere in the window.
    let struck = notes.windows(2).any(|pair| pair[0].onset == pair[1].onset);
    let block = notes.iter().all(|note| note.onset == onset);
    let pitches: Vec<i32> = notes.iter().map(|note| note.pitch).collect();
    let name = name_of(&pitches, bar.flats, struck, block)?;
    Some(Found { name, notes })
}

/// How well a root and a template read the notes, the lowest best: notes
/// left over, notes missing, the fifth left out, the template's size (bigger
/// first), the root not in the bass, the template's place, the root's height
/// above the bass.
type Rank = (usize, usize, bool, usize, bool, usize, i32);

/// The name of the chord `pitches` make, `None` unless every note belongs to
/// it and none of it is missing. `struck`: some are struck together, so a
/// root and fifth alone may be a power chord. `block`: all are, so a 7th or
/// bigger chord may lack its fifth (ranked after every complete chord).
fn name_of(pitches: &[i32], flats: bool, struck: bool, block: bool) -> Option<String> {
    let present: BTreeSet<i32> = pitches.iter().map(|pitch| pitch.rem_euclid(12)).collect();
    if present.len() < 2 {
        return None;
    }
    let bass = pitches.iter().min()?.rem_euclid(12);
    let mut best: Option<(Rank, i32, usize)> = None;
    for &root in &present {
        for (order, template) in TEMPLATES.iter().enumerate() {
            let size = template.intervals.len();
            if size == 2 && !struck {
                continue;
            }
            let expected = || {
                template
                    .intervals
                    .iter()
                    .map(move |interval| (root + i32::from(*interval)) % 12)
            };
            let both = expected().filter(|pitch| present.contains(pitch)).count();
            let extra = present.len() - both;
            let missing = size - both;
            let fifth_left_out = block
                && size >= 4
                && missing == 1
                && !present.contains(&((root + 7) % 12))
                && expected().any(|pitch| pitch == (root + 7) % 12);
            let key = (
                extra,
                if fifth_left_out { 0 } else { missing },
                fifth_left_out,
                usize::MAX - size,
                root != bass,
                order,
                (root - bass).rem_euclid(12),
            );
            if best.is_none_or(|(found, ..)| key < found) {
                best = Some((key, root, order));
            }
        }
    }
    let ((extra, missing, ..), root, order) = best?;
    if extra > 0 || missing > 0 {
        return None;
    }
    let spell = |pitch: i32| {
        let class = PitchClass(u8::try_from(pitch).unwrap_or(0));
        if flats {
            class.name_flat()
        } else {
            class.name_sharp()
        }
    };
    let quality = TEMPLATES.get(order)?.quality;
    let slash = if bass == root {
        String::new()
    } else {
        format!("/{}", spell(bass))
    };
    Some(format!("{}{quality}{slash}", spell(root)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(pitches: &[i32]) -> Option<String> {
        name_of(pitches, false, true, true)
    }

    #[test]
    fn names_chords_slash_basses_and_fifthless_sevenths() {
        let cases: [(&[i32], &str); 10] = [
            (&[41, 48], "F5"),
            (&[57, 60, 64], "Am"),
            (&[45, 50, 53, 57], "Dm/A"),
            (&[48, 52, 55, 58], "C7"),
            (&[48, 52, 58], "C7"),
            (&[47, 50, 55], "G/B"),
            (&[48, 52, 55, 62], "Cadd9"),
            (&[43, 47, 50, 53, 57], "G9"),
            (&[43, 48, 50], "Gsus4"),
            (&[48, 50, 55], "Csus2"),
        ];
        for (pitches, expected) in cases {
            assert_eq!(name(pitches).as_deref(), Some(expected), "{pitches:?}");
        }
    }

    #[test]
    fn names_nothing_that_is_not_cleanly_a_chord() {
        for pitches in [&[][..], &[60], &[60, 72], &[60, 61, 64, 67]] {
            assert_eq!(name(pitches), None, "{pitches:?}");
        }
        // Root and fifth alone are a power chord only when struck together.
        assert_eq!(name_of(&[41, 48], false, false, false), None);
        assert_eq!(
            name_of(&[46, 50, 53], true, true, true).as_deref(),
            Some("Bb")
        );
    }

    /// A 4/4 bar of `(pitch, onset)` notes, 960 ticks a beat.
    fn bar(notes: &[(i32, u32)]) -> Bar {
        let at = BeatRef {
            measure: crate::model::optimized::global::MeasureIndex(0),
            voice: 0,
            beat: 0,
        };
        Bar {
            notes: notes
                .iter()
                .map(|&(pitch, onset)| Struck {
                    pitch,
                    onset,
                    at,
                    position: None,
                })
                .collect(),
            length: 3840,
            beat: 960,
            flats: false,
        }
    }

    fn names(bar: &Bar) -> Vec<(String, u32)> {
        chords_of_beats(bar, 0, 4)
            .into_iter()
            .map(|found| (found.name, found.notes.first().map_or(0, |note| note.onset)))
            .collect()
    }

    #[test]
    fn an_arpeggio_is_one_chord_and_a_change_splits_the_bar() {
        let arpeggio = bar(&[(57, 0), (60, 480), (64, 960), (69, 1440), (57, 2880)]);
        assert_eq!(names(&arpeggio), [("Am".to_string(), 0)]);
        let change = bar(&[
            (48, 0),
            (52, 480),
            (55, 960),
            (43, 1920),
            (47, 2400),
            (50, 2880),
        ]);
        assert_eq!(
            names(&change),
            [("C".to_string(), 0), ("G".to_string(), 1920)]
        );
    }

    #[test]
    fn a_bass_line_is_not_a_power_chord() {
        assert!(names(&bar(&[(48, 0), (55, 960), (48, 1920), (55, 2880)])).is_empty());
    }
}
