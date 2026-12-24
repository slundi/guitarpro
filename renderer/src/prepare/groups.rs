//! Which beats are beamed together, and which form a tuplet.

use guitarpro::model::optimized::beat::{BeamKind, TupletMarkKind, TupletNumberShown};
use guitarpro::model::optimized::metadata::TimeSignature;
use guitarpro::model::optimized::note::NoteValue;

use super::{BarContent, PlannedBar, PlannedBeat, PlannedTuplet, PlannedVoice};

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

/// A voice's beam groups in a bar, and whether its first and last run on
/// across the barlines (file marks only).
#[derive(Debug, Default, PartialEq)]
pub(super) struct BeamGroups {
    /// Beats beamed together, by index: two or more, or one whose beam
    /// crosses a barline.
    pub groups: Vec<Vec<usize>>,
    /// The first group goes on from the bar before: its first beat (the
    /// voice's first) continues or ends a beam none began here.
    pub from_previous: bool,
    /// The last group goes on into the next bar: its last beat (the
    /// voice's last) begins or continues a beam none ended.
    pub to_next: bool,
}

/// The beam groups of a voice's beats: as the file marks them when it
/// does, else runs of beamable beats within one of the meter's groups
/// (`bounds`).
pub(super) fn beam_groups(beats: &[PlannedBeat], bounds: &[u32]) -> BeamGroups {
    let mut result = BeamGroups::default();
    let mut current: Vec<usize> = Vec::new();
    // The current group goes on from the bar before.
    let mut continued = false;
    let mut flush = |current: &mut Vec<usize>, continued: &mut bool| {
        if current.len() > 1 || (*continued && !current.is_empty()) {
            result.groups.push(std::mem::take(current));
        } else {
            current.clear();
        }
        *continued = false;
    };
    let marked = beats.iter().any(|beat| beat.beam.is_some());
    let mut current_group = usize::MAX;
    for (index, beat) in beats.iter().enumerate() {
        if !beamable(beat) {
            flush(&mut current, &mut continued);
            continue;
        }
        if marked {
            match beat.beam {
                Some(BeamKind::Begin) => {
                    flush(&mut current, &mut continued);
                    current.push(index);
                }
                Some(BeamKind::Continue) if !current.is_empty() => current.push(index),
                Some(BeamKind::End) if !current.is_empty() => {
                    current.push(index);
                    flush(&mut current, &mut continued);
                }
                // The voice's first beat, in a beam begun in the bar before.
                Some(kind @ (BeamKind::Continue | BeamKind::End)) if index == 0 => {
                    current.push(index);
                    continued = true;
                    result.from_previous = true;
                    if kind == BeamKind::End {
                        flush(&mut current, &mut continued);
                    }
                }
                _ => flush(&mut current, &mut continued),
            }
        } else {
            let group = bounds
                .iter()
                .position(|bound| beat.onset < *bound)
                .unwrap_or(bounds.len());
            if group != current_group {
                flush(&mut current, &mut continued);
                current_group = group;
            }
            current.push(index);
        }
    }
    // A beam left open on the voice's last beat goes on in the next bar.
    let open = marked
        && current.last() == Some(&beats.len().saturating_sub(1))
        && matches!(
            beats.last().and_then(|beat| beat.beam),
            Some(BeamKind::Begin | BeamKind::Continue)
        );
    if open {
        result.to_next = true;
        continued = true;
    }
    flush(&mut current, &mut continued);
    result
}

/// Keeps a beam across a barline only where both bars agree: a voice's
/// last group going on, and the next bar's voice of the same id taking it
/// up. A group left alone keeps its beats (one alone gets its flag).
pub(super) fn link_beams(bars: &mut [PlannedBar]) {
    let ids = |wanted: fn(&PlannedVoice) -> bool| -> Vec<Vec<u8>> {
        bars.iter()
            .map(|bar| match &bar.content {
                BarContent::Voices(voices) => voices
                    .iter()
                    .filter(|voice| wanted(voice))
                    .map(|voice| voice.id)
                    .collect(),
                _ => Vec::new(),
            })
            .collect()
    };
    let to_next = ids(|voice| voice.beam_to_next);
    let from_previous = ids(|voice| voice.beam_from_previous);
    for (position, bar) in bars.iter_mut().enumerate() {
        let BarContent::Voices(voices) = &mut bar.content else {
            continue;
        };
        for voice in voices {
            voice.beam_to_next &= from_previous
                .get(position + 1)
                .is_some_and(|next| next.contains(&voice.id));
            voice.beam_from_previous &= position
                .checked_sub(1)
                .and_then(|previous| to_next.get(previous))
                .is_some_and(|previous| previous.contains(&voice.id));
        }
    }
}

/// The tuplets of a voice's beats: as the file marks them when any beat
/// has marks ([`marked_tuplets`]), else inferred from the ratios
/// ([`inferred_tuplets`]).
pub(super) fn tuplet_groups(beats: &[PlannedBeat]) -> Vec<PlannedTuplet> {
    if beats.iter().any(|beat| !beat.tuplet_marks.is_empty()) {
        marked_tuplets(beats)
    } else {
        inferred_tuplets(beats)
    }
}

impl PlannedTuplet {
    /// A tuplet with no marks: its number, a bracket unless beamed alone.
    pub(crate) fn plain(actual: u8, normal: u8, beats: Vec<usize>) -> Self {
        Self {
            actual,
            normal,
            beats,
            depth: 0,
            bracket: None,
            number: TupletNumberShown::Actual,
        }
    }
}

/// The tuplets the file marks: each from its start mark's beat to the stop
/// mark of the same level, nested by the order they open. One left open
/// ends with the bar; a stop with no start is left out.
fn marked_tuplets(beats: &[PlannedBeat]) -> Vec<PlannedTuplet> {
    let mut open: Vec<(u8, PlannedTuplet)> = Vec::new();
    let mut done: Vec<PlannedTuplet> = Vec::new();
    for (index, beat) in beats.iter().enumerate() {
        for mark in beat
            .tuplet_marks
            .iter()
            .filter(|mark| mark.kind == TupletMarkKind::Start)
        {
            let depth = u8::try_from(open.len()).unwrap_or(u8::MAX);
            open.push((
                mark.level,
                PlannedTuplet {
                    actual: mark.actual,
                    normal: mark.normal,
                    beats: Vec::new(),
                    depth,
                    bracket: mark.bracket,
                    number: mark.number,
                },
            ));
        }
        for (_, tuplet) in &mut open {
            tuplet.beats.push(index);
        }
        for mark in beat
            .tuplet_marks
            .iter()
            .filter(|mark| mark.kind == TupletMarkKind::Stop)
        {
            if let Some(position) = open.iter().rposition(|(level, _)| *level == mark.level) {
                done.push(open.remove(position).1);
            }
        }
    }
    done.extend(open.into_iter().map(|(_, tuplet)| tuplet));
    done
}

/// Runs of beats in the same tuplet, each closed once its written length
/// is `actual` times a plain note value no shorter than its shortest
/// beat (three eighths for an eighth triplet, a quarter and an eighth
/// too).
fn inferred_tuplets(beats: &[PlannedBeat]) -> Vec<PlannedTuplet> {
    let mut groups = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut ratio: Option<(u8, u8)> = None;
    let mut written = 0;
    let mut shortest = u32::MAX;
    for (index, beat) in beats.iter().enumerate() {
        if beat.tuplet != ratio || beat.tuplet.is_none() {
            if let (Some((actual, normal)), false) = (ratio, current.is_empty()) {
                groups.push(PlannedTuplet::plain(
                    actual,
                    normal,
                    std::mem::take(&mut current),
                ));
            }
            current.clear();
            written = 0;
            shortest = u32::MAX;
            ratio = beat.tuplet;
        }
        let Some((actual, normal)) = beat.tuplet else {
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
            groups.push(PlannedTuplet::plain(
                actual,
                normal,
                std::mem::take(&mut current),
            ));
            written = 0;
            shortest = u32::MAX;
        }
    }
    if let (Some((actual, normal)), false) = (ratio, current.is_empty()) {
        groups.push(PlannedTuplet::plain(actual, normal, current));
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
            source: 0,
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
                    marks: crate::prepare::guitar::NoteMarks::default(),
                }]
            },
            stem: None,
            beam: None,
            tuplet_marks: Vec::new(),
            graces: Vec::new(),
            dynamic: None,
            marks: crate::prepare::LineMarks::default(),
            extras: crate::prepare::guitar::BeatMarks::default(),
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
            beam_groups(&eighths(8), &bounds).groups,
            vec![vec![0, 1], vec![2, 3], vec![4, 5], vec![6, 7]]
        );
        // A rest breaks a group; a lone eighth keeps its flag.
        let mut beats = eighths(4);
        beats[1].notes.clear();
        assert_eq!(beam_groups(&beats, &bounds).groups, vec![vec![2, 3]]);
        let six = meter_bounds(time(6, 8), None, QUARTER, 2880);
        assert_eq!(
            beam_groups(&eighths(6), &six).groups,
            vec![vec![0, 1, 2], vec![3, 4, 5]]
        );
        // Quarters take no beam.
        let quarters = vec![
            beat(0, NoteValue::Quarter, false),
            beat(960, NoteValue::Quarter, false),
        ];
        assert!(beam_groups(&quarters, &bounds).groups.is_empty());
    }

    #[test]
    fn beams_as_the_file_marks_them() {
        let bounds = meter_bounds(time(4, 4), None, QUARTER, 3840);
        let mut beats = eighths(4);
        beats[0].beam = Some(BeamKind::Begin);
        beats[1].beam = Some(BeamKind::Continue);
        beats[2].beam = Some(BeamKind::End);
        assert_eq!(beam_groups(&beats, &bounds).groups, vec![vec![0, 1, 2]]);
        beats[3].beam = Some(BeamKind::Continue);
        assert_eq!(beam_groups(&beats, &bounds).groups, vec![vec![0, 1, 2]]);
    }

    #[test]
    fn beams_across_barlines() {
        let bounds = meter_bounds(time(4, 4), None, QUARTER, 3840);
        // Ends a beam from the bar before, then begins one into the next.
        let mut beats = eighths(4);
        beats[0].beam = Some(BeamKind::End);
        beats[1].beam = Some(BeamKind::Begin);
        beats[2].beam = Some(BeamKind::End);
        beats[3].beam = Some(BeamKind::Begin);
        let groups = beam_groups(&beats, &bounds);
        assert_eq!(groups.groups, vec![vec![0], vec![1, 2], vec![3]]);
        assert!(groups.from_previous && groups.to_next);
        // One beam through the whole bar, both ways.
        let mut beats = eighths(3);
        for beat in &mut beats {
            beat.beam = Some(BeamKind::Continue);
        }
        let groups = beam_groups(&beats, &bounds);
        assert_eq!(groups.groups, vec![vec![0, 1, 2]]);
        assert!(groups.from_previous && groups.to_next);
        // A continue after a rest is no carry; a lone begin before a rest
        // is no beam.
        let mut beats = eighths(4);
        beats[0].notes.clear();
        beats[1].beam = Some(BeamKind::Continue);
        beats[2].beam = Some(BeamKind::Begin);
        beats[3].notes.clear();
        let groups = beam_groups(&beats, &bounds);
        assert_eq!(groups, BeamGroups::default());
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
