//! Which beats are beamed together, and which form a tuplet.

use guitarpro::model::optimized::beat::BeamKind;
use guitarpro::model::optimized::metadata::TimeSignature;
use guitarpro::model::optimized::note::NoteValue;

use super::PlannedBeat;

/// How many flags (or beams) a value has.
pub(crate) fn flag_count(value: NoteValue) -> u8 {
    match value {
        NoteValue::Whole | NoteValue::Half | NoteValue::Quarter => 0,
        NoteValue::Eighth => 1,
        NoteValue::Sixteenth => 2,
        NoteValue::ThirtySecond => 3,
        NoteValue::SixtyFourth => 4,
        NoteValue::HundredTwentyEighth => 5,
        NoteValue::Other(denominator) => match denominator {
            0..=4 => 0,
            5..=8 => 1,
            9..=16 => 2,
            17..=32 => 3,
            33..=64 => 4,
            _ => 5,
        },
    }
}

/// Where beam groups end in a bar (ticks from its start), the last at its
/// end: Guitar Pro's groups of eighths for the time signature when the
/// file has them, else by the meter (a beat each; dotted quarters in 6/8,
/// 9/8, 12/8; the whole bar in 2/8 to 4/8; 3+2 in 5/8, 2+2+3 in 7/8).
pub(super) fn meter_bounds(
    time: TimeSignature,
    gp_beams: Option<[u8; 4]>,
    quarter: u32,
    length: u32,
) -> Vec<u32> {
    let eighth = quarter / 2;
    let sizes: Vec<u32> = match gp_beams {
        Some(eighths) if eighths.iter().any(|count| *count > 0) => eighths
            .iter()
            .filter(|count| **count > 0)
            .map(|count| u32::from(*count) * eighth)
            .collect(),
        _ => {
            let beat = quarter * 4 / u32::from(time.denominator.max(1));
            match (time.numerator, time.denominator) {
                (numerator, 8) if numerator > 3 && numerator % 3 == 0 => vec![beat * 3],
                (2..=4, 8) => vec![length],
                (5, 8) => vec![beat * 3, beat * 2],
                (7, 8) => vec![beat * 2, beat * 2, beat * 3],
                (_, 8) => vec![beat * 2],
                (_, 16) => vec![beat * 4],
                _ => vec![beat],
            }
        }
    };
    let mut bounds = Vec::new();
    let mut cursor = 0;
    // The sizes repeat until the bar's end.
    for size in sizes.iter().cycle() {
        if *size == 0 || cursor >= length {
            break;
        }
        cursor += size;
        bounds.push(cursor.min(length));
    }
    bounds
}

/// A beat that can take a beam: an eighth or shorter with notes.
fn beamable(beat: &PlannedBeat) -> bool {
    flag_count(beat.value) > 0 && !beat.notes.is_empty()
}

/// The beam groups of a voice's beats (two or more each): as the file
/// marks them when it does, else runs of beamable beats within one of the
/// meter's groups (`bounds`).
pub(super) fn beam_groups(beats: &[PlannedBeat], bounds: &[u32]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut flush = |current: &mut Vec<usize>| {
        if current.len() > 1 {
            groups.push(std::mem::take(current));
        } else {
            current.clear();
        }
    };
    let marked = beats.iter().any(|beat| beat.beam.is_some());
    let mut current_group = usize::MAX;
    for (index, beat) in beats.iter().enumerate() {
        if !beamable(beat) {
            flush(&mut current);
            continue;
        }
        if marked {
            match beat.beam {
                Some(BeamKind::Begin) => {
                    flush(&mut current);
                    current.push(index);
                }
                Some(BeamKind::Continue) if !current.is_empty() => current.push(index),
                Some(BeamKind::End) if !current.is_empty() => {
                    current.push(index);
                    flush(&mut current);
                }
                _ => flush(&mut current),
            }
        } else {
            let group = bounds
                .iter()
                .position(|bound| beat.onset < *bound)
                .unwrap_or(bounds.len());
            if group != current_group {
                flush(&mut current);
                current_group = group;
            }
            current.push(index);
        }
    }
    flush(&mut current);
    groups
}

/// Runs of beats in the same tuplet, each closed once its written length
/// is `actual` times a plain note value no shorter than its shortest
/// beat (three eighths for an eighth triplet, a quarter and an eighth
/// too).
pub(super) fn tuplet_groups(beats: &[PlannedBeat]) -> Vec<super::PlannedTuplet> {
    let mut groups = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut ratio: Option<(u8, u8)> = None;
    let mut written = 0;
    let mut shortest = u32::MAX;
    for (index, beat) in beats.iter().enumerate() {
        if beat.tuplet != ratio || beat.tuplet.is_none() {
            if let (Some((actual, _)), false) = (ratio, current.is_empty()) {
                groups.push(super::PlannedTuplet {
                    actual,
                    beats: std::mem::take(&mut current),
                });
            }
            current.clear();
            written = 0;
            shortest = u32::MAX;
            ratio = beat.tuplet;
        }
        let Some((actual, _)) = beat.tuplet else {
            continue;
        };
        current.push(index);
        written += beat.written;
        let base = beat.written * 2 / (2 + u32::from(beat.dots.min(1)));
        shortest = shortest.min(base.max(1));
        let unit = written / u32::from(actual.max(1));
        let complete = written % u32::from(actual.max(1)) == 0
            && unit >= shortest
            && power_of_two_multiple(unit, shortest);
        if complete {
            groups.push(super::PlannedTuplet {
                actual,
                beats: std::mem::take(&mut current),
            });
            written = 0;
            shortest = u32::MAX;
        }
    }
    if let (Some((actual, _)), false) = (ratio, current.is_empty()) {
        groups.push(super::PlannedTuplet {
            actual,
            beats: current,
        });
    }
    groups
}

/// Whether `value` is `base` times 1, 2, 4…
fn power_of_two_multiple(value: u32, base: u32) -> bool {
    base > 0 && value.is_multiple_of(base) && (value / base).is_power_of_two()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prepare::PlannedNote;
    use guitarpro::model::optimized::note::Notehead;

    const QUARTER: u32 = 960;

    fn time(numerator: u8, denominator: u8) -> TimeSignature {
        TimeSignature {
            numerator,
            denominator,
        }
    }

    fn beat(onset: u32, value: NoteValue, rest: bool) -> PlannedBeat {
        let written = value.ticks(QUARTER);
        PlannedBeat {
            onset,
            ticks: written,
            written,
            value,
            dots: 0,
            tuplet: None,
            notes: if rest {
                Vec::new()
            } else {
                vec![PlannedNote {
                    line: 34,
                    accidental: None,
                    head: Notehead::Normal,
                    midi: 71,
                    tie_start: false,
                    tie_end: false,
                    string: None,
                    fret: None,
                }]
            },
            stem: None,
            beam: None,
            graces: Vec::new(),
        }
    }

    fn eighths(count: u32) -> Vec<PlannedBeat> {
        (0..count)
            .map(|index| beat(index * 480, NoteValue::Eighth, false))
            .collect()
    }

    #[test]
    fn bounds_by_meter() {
        assert_eq!(
            meter_bounds(time(4, 4), None, QUARTER, 3840),
            vec![960, 1920, 2880, 3840]
        );
        assert_eq!(
            meter_bounds(time(6, 8), None, QUARTER, 2880),
            vec![1440, 2880]
        );
        assert_eq!(meter_bounds(time(3, 8), None, QUARTER, 1440), vec![1440]);
        assert_eq!(
            meter_bounds(time(5, 8), None, QUARTER, 2400),
            vec![1440, 2400]
        );
        assert_eq!(
            meter_bounds(time(7, 8), None, QUARTER, 3360),
            vec![960, 1920, 3360]
        );
        assert_eq!(meter_bounds(time(11, 8), None, QUARTER, 5280).len(), 6);
        assert_eq!(meter_bounds(time(4, 16), None, QUARTER, 960), vec![960]);
        assert_eq!(
            meter_bounds(time(2, 2), None, QUARTER, 3840),
            vec![1920, 3840]
        );
        // Guitar Pro's groups: 3+3+2 eighths in 4/4.
        assert_eq!(
            meter_bounds(time(4, 4), Some([3, 3, 2, 0]), QUARTER, 3840),
            vec![1440, 2880, 3840]
        );
        assert_eq!(
            meter_bounds(time(4, 4), Some([0; 4]), QUARTER, 3840).len(),
            4
        );
    }

    #[test]
    fn beams_by_meter_and_rests() {
        let bounds = meter_bounds(time(4, 4), None, QUARTER, 3840);
        assert_eq!(
            beam_groups(&eighths(8), &bounds),
            vec![vec![0, 1], vec![2, 3], vec![4, 5], vec![6, 7]]
        );
        // A rest breaks a group; a lone eighth keeps its flag.
        let mut beats = eighths(4);
        beats[1].notes.clear();
        assert_eq!(beam_groups(&beats, &bounds), vec![vec![2, 3]]);
        let six = meter_bounds(time(6, 8), None, QUARTER, 2880);
        assert_eq!(
            beam_groups(&eighths(6), &six),
            vec![vec![0, 1, 2], vec![3, 4, 5]]
        );
        // Quarters take no beam.
        let quarters = vec![
            beat(0, NoteValue::Quarter, false),
            beat(960, NoteValue::Quarter, false),
        ];
        assert!(beam_groups(&quarters, &bounds).is_empty());
    }

    #[test]
    fn beams_as_the_file_marks_them() {
        let bounds = meter_bounds(time(4, 4), None, QUARTER, 3840);
        let mut beats = eighths(4);
        beats[0].beam = Some(BeamKind::Begin);
        beats[1].beam = Some(BeamKind::Continue);
        beats[2].beam = Some(BeamKind::End);
        assert_eq!(beam_groups(&beats, &bounds), vec![vec![0, 1, 2]]);
        beats[3].beam = Some(BeamKind::Continue);
        assert_eq!(beam_groups(&beats, &bounds), vec![vec![0, 1, 2]]);
    }

    #[test]
    fn tuplets_close_when_full() {
        let triplet = |onset, value: NoteValue| {
            let mut planned = beat(onset, value, false);
            planned.tuplet = Some((3, 2));
            planned
        };
        let beats = vec![
            triplet(0, NoteValue::Eighth),
            triplet(320, NoteValue::Eighth),
            triplet(640, NoteValue::Eighth),
            triplet(960, NoteValue::Quarter),
            triplet(1600, NoteValue::Eighth),
            beat(1920, NoteValue::Half, false),
        ];
        let groups = tuplet_groups(&beats);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].beats, vec![0, 1, 2]);
        assert_eq!(groups[1].beats, vec![3, 4]);
        assert_eq!(groups[1].actual, 3);
        // One cut short still forms a group.
        let cut = vec![
            triplet(0, NoteValue::Eighth),
            beat(320, NoteValue::Half, false),
        ];
        assert_eq!(tuplet_groups(&cut)[0].beats, vec![0]);
    }

    #[test]
    fn flag_counts() {
        assert_eq!(flag_count(NoteValue::Quarter), 0);
        assert_eq!(flag_count(NoteValue::HundredTwentyEighth), 5);
        assert_eq!(flag_count(NoteValue::Other(256)), 5);
        assert_eq!(flag_count(NoteValue::Other(16)), 2);
        assert_eq!(flag_count(NoteValue::Other(2)), 0);
    }
}
