//! Notes colored by the fretting finger: the file's and the fingering
//! analysis's, or the caller's.

use std::collections::HashMap;

use guitarpro::analysis::fingering::suggest_fingering;
use guitarpro::model::optimized::global::{InstrumentKind, Score};
use guitarpro::model::optimized::timeline::DEFAULT_QUARTER;

use super::{BarContent, PlannedBar, PlannedNote};
use crate::options::{FingerColoring, FingerColors, FingerSource, RenderOptions};

/// A note's place: bar, onset (960 a quarter), string (1 = highest), fret.
type Place = (u16, u32, u8, u8);

/// `flip`: the track's notes number the strings from the lowest.
pub(super) fn put(
    bars: &mut [PlannedBar],
    score: &Score,
    track: usize,
    options: &RenderOptions,
    flip: bool,
) {
    let Some(FingerColoring { colors, source }) = &options.fingering else {
        return;
    };
    let Some(model) = score.tracks.get(track) else {
        return;
    };
    let Some(kind @ InstrumentKind::Stringed { string_count, .. }) = score
        .instruments
        .get(usize::from(model.instrument.0))
        .map(|instrument| &instrument.kind)
    else {
        return;
    };
    let count = *string_count;
    let turned = |string: u8| (count + 1).checked_sub(string).filter(|string| *string > 0);
    let fingers: HashMap<Place, u8> = match source {
        FingerSource::FileThenAnalysis => {
            let measures: Vec<_> = model.measures.values().collect();
            let found = suggest_fingering(&measures, &score.timeline, kind.string_order());
            measures
                .iter()
                .zip(found)
                .flat_map(|(measure, assignments)| {
                    let bar = measure.measure_index.0;
                    assignments.into_iter().filter_map(move |found| {
                        let string = u8::try_from(found.string).ok()?;
                        let string = if flip { turned(string)? } else { string };
                        let fret = u8::try_from(found.fret).ok()?;
                        Some(((bar, found.onset, string, fret), found.finger))
                    })
                })
                .collect()
        }
        FingerSource::Given(marks) => marks
            .iter()
            .filter(|mark| mark.track == track)
            .filter_map(|mark| {
                let place = (mark.bar, mark.onset, turned(mark.string)?, mark.fret);
                Some((place, mark.finger))
            })
            .collect(),
    };
    let from_file = matches!(source, FingerSource::FileThenAnalysis);
    for bar in bars {
        let BarContent::Voices(voices) = &mut bar.content else {
            continue;
        };
        let (index, quarter) = (bar.index, bar.quarter.max(1));
        for beat in voices.iter_mut().flat_map(|voice| &mut voice.beats) {
            let onset = u64::from(beat.onset) * u64::from(DEFAULT_QUARTER) / u64::from(quarter);
            let onset = u32::try_from(onset).unwrap_or(u32::MAX);
            for note in &mut beat.notes {
                let found = note
                    .string
                    .zip(note.fret)
                    .and_then(|(string, fret)| fingers.get(&(index, onset, string, fret)));
                color(note, found.copied(), from_file, *colors);
            }
            // Grace notes only get the file's: the analysis skips them.
            if from_file {
                for note in beat.graces.iter_mut().flat_map(|grace| &mut grace.notes) {
                    color(note, None, true, *colors);
                }
            }
        }
    }
}

/// Colors `note` for the file's finger (when `from_file`) or `found`, its
/// number then beside the head instead of among the fingerings.
fn color(note: &mut PlannedNote, found: Option<u8>, from_file: bool, colors: FingerColors) {
    let written = |text: &String| text.parse::<u8>().ok().filter(|f| (1..=4).contains(f));
    let file = note.marks.left.iter().find_map(written);
    // A thumb or an open string written in the file stays as it is.
    let kept = from_file
        && note
            .marks
            .left
            .iter()
            .any(|text| text == "T" || text == "0");
    let finger = match (from_file, file) {
        _ if kept => None,
        (true, Some(finger)) => Some(finger),
        _ => found,
    };
    let Some((finger, color)) = finger.and_then(|finger| {
        let color = colors.0.get(usize::from(finger).checked_sub(1)?)?;
        Some((finger, *color))
    }) else {
        return;
    };
    note.marks.left.retain(|text| written(text).is_none());
    note.marks.finger = Some(finger);
    note.marks.color = Some(color);
}
