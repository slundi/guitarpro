//! Which bars draw as measure-repeat signs: the score's own, and on demand
//! the ones found in bars that repeat.

use guitarpro::analysis::repeats::{SimileMark, detect_repeats};
use guitarpro::model::optimized::timeline::MeasureDef;
use guitarpro::model::optimized::track::{MeasureData, MeasureRepeatKind, Track};

/// A bar drawn as a measure-repeat sign.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct RepeatSign {
    pub kind: MeasureRepeatKind,
    /// The bar's place among the two or four under one sign; `None` when it
    /// draws its own (one-bar repeats, or a group missing bars).
    pub place: Option<u8>,
}

/// How many bars a sign covers.
pub(crate) fn span(kind: MeasureRepeatKind) -> usize {
    match kind {
        MeasureRepeatKind::Single | MeasureRepeatKind::Slash => 1,
        MeasureRepeatKind::Double => 2,
        MeasureRepeatKind::Fourth => 4,
    }
}

/// The sign of each bar of `timeline` on `track`. With `detect`, bars that
/// repeat get one too, when what they repeat starts at `first` or later: the
/// first bar drawn.
pub(super) fn signs(
    track: &Track,
    timeline: &[MeasureDef],
    first: usize,
    detect: bool,
) -> Vec<Option<RepeatSign>> {
    let mut kinds: Vec<Option<(MeasureRepeatKind, Option<u8>)>> = timeline
        .iter()
        .map(|measure| track.measures.get(&measure.index).and_then(written))
        .collect();
    if detect {
        let found = detect_repeats(track, timeline);
        let detected: Vec<Option<MeasureRepeatKind>> = timeline
            .iter()
            .map(|measure| {
                found.get(&measure.index).map(|mark| match mark {
                    SimileMark::Single => MeasureRepeatKind::Single,
                    SimileMark::Double => MeasureRepeatKind::Double,
                    SimileMark::Fourth => MeasureRepeatKind::Fourth,
                })
            })
            .collect();
        let mut position = 0;
        while let Some(&kind) = detected.get(position) {
            let Some(kind) = kind else {
                position += 1;
                continue;
            };
            let length = span(kind);
            // The bars repeated come right before, as many as the sign covers.
            if position >= first + length
                && let Some(group) = kinds.get_mut(position..position + length)
                && group.iter().all(Option::is_none)
            {
                group.fill(Some((kind, None)));
            }
            position += length;
        }
    }
    grouped(&kinds)
}

/// The sign the file gives a bar, and its place in its group when the file
/// says it: a measure repeat, or a Guitar Pro 6–7 simile mark on a bar
/// without notes.
fn written(data: &MeasureData) -> Option<(MeasureRepeatKind, Option<u8>)> {
    if let Some(repeat) = &data.repeat {
        return Some((repeat.kind, None));
    }
    let has_notes = data
        .voices
        .values()
        .flat_map(|voice| &voice.beats)
        .any(|beat| !beat.notes.is_empty());
    match data.gp_simile_mark.as_deref().filter(|_| !has_notes)? {
        "Simple" => Some((MeasureRepeatKind::Single, None)),
        "FirstOfDouble" => Some((MeasureRepeatKind::Double, Some(0))),
        "SecondOfDouble" => Some((MeasureRepeatKind::Double, Some(1))),
        _ => None,
    }
}

/// Numbers the bars of each complete group of two or four.
fn grouped(kinds: &[Option<(MeasureRepeatKind, Option<u8>)>]) -> Vec<Option<RepeatSign>> {
    let mut signs: Vec<Option<RepeatSign>> = kinds
        .iter()
        .map(|kind| kind.map(|(kind, _)| RepeatSign { kind, place: None }))
        .collect();
    let mut start = 0;
    while let Some(&entry) = kinds.get(start) {
        let Some((kind, _)) = entry else {
            start += 1;
            continue;
        };
        let length = span(kind);
        let complete = length > 1
            && kinds.get(start..start + length).is_some_and(|group| {
                group.iter().zip(0u8..).all(|(bar, place)| {
                    bar.is_some_and(|(other, stated)| {
                        other == kind && stated.is_none_or(|stated| stated == place)
                    })
                })
            });
        if complete {
            for (sign, place) in signs.iter_mut().skip(start).take(length).zip(0u8..) {
                if let Some(sign) = sign {
                    sign.place = Some(place);
                }
            }
            start += length;
        } else {
            start += 1;
        }
    }
    signs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(kinds: &[Option<(MeasureRepeatKind, Option<u8>)>]) -> Vec<Option<u8>> {
        grouped(kinds)
            .into_iter()
            .map(|sign| sign.and_then(|sign| sign.place))
            .collect()
    }

    #[test]
    fn complete_groups_are_numbered() {
        let double = Some((MeasureRepeatKind::Double, None));
        assert_eq!(
            places(&[None, double, double, double, double, double]),
            vec![None, Some(0), Some(1), Some(0), Some(1), None]
        );
    }

    /// A file's "second of double" alone, or before its "first", pairs with
    /// nothing.
    #[test]
    fn stated_places_are_kept() {
        let first = Some((MeasureRepeatKind::Double, Some(0)));
        let second = Some((MeasureRepeatKind::Double, Some(1)));
        assert_eq!(
            places(&[second, first, second]),
            vec![None, Some(0), Some(1)]
        );
    }
}
