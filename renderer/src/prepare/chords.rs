//! Chords other than the file's, put over the planned beats: those the
//! notes make, or the caller's.

use guitarpro::analysis::chord_track::detect_chords;
use guitarpro::model::optimized::global::Score;
use guitarpro::model::optimized::timeline::DEFAULT_QUARTER;

use super::guitar::diagram;
use super::{BarContent, Diagram, PlannedBar, PlannedBeat, PlannedChord};
use crate::options::{ChordDisplay, ChordMark, ChordSource, RenderOptions};

/// `strings`: the string count of a track drawn with its tab; `flip`: its
/// notes number the strings from the lowest.
pub(super) fn put(
    bars: &mut [PlannedBar],
    score: &Score,
    track: usize,
    options: &RenderOptions,
    strings: Option<u8>,
    flip: bool,
) {
    if options.chords == ChordDisplay::Off {
        return;
    }
    let diagrams = options.chords == ChordDisplay::Diagrams;
    match &options.chord_source {
        ChordSource::File => {}
        ChordSource::Detected => {
            for found in detect_chords(score, track) {
                let shape = strings
                    .filter(|_| diagrams)
                    .and_then(|count| shape_diagram(&found.shape, count, flip));
                let beat = bar_of(bars, found.at.measure.0)
                    .and_then(|bar| voices(bar).find(|(voice, _)| *voice == found.at.voice))
                    .and_then(|(_, beats)| beats.iter_mut().find(|b| b.source == found.at.beat));
                if let Some(beat) = beat {
                    beat.extras.chord = Some(PlannedChord {
                        name: found.name,
                        diagram: shape,
                    });
                }
            }
        }
        ChordSource::Given(marks) => {
            for mark in marks.iter().filter(|mark| mark.track == track) {
                let Some(bar) = bar_of(bars, mark.bar) else {
                    continue;
                };
                let onset =
                    u64::from(mark.onset) * u64::from(bar.quarter) / u64::from(DEFAULT_QUARTER);
                // Tuplets round differently from one reader to another.
                let beat = voices(bar)
                    .flat_map(|(_, beats)| beats.iter_mut())
                    .find(|beat| u64::from(beat.onset).abs_diff(onset) <= 1);
                if let Some(beat) = beat {
                    beat.extras.chord = Some(PlannedChord {
                        name: mark.name.clone(),
                        diagram: mark
                            .frets
                            .as_ref()
                            .filter(|_| diagrams)
                            .and_then(|_| given(mark)),
                    });
                }
            }
        }
    }
}

fn bar_of(bars: &mut [PlannedBar], index: u16) -> Option<&mut PlannedBar> {
    bars.iter_mut().find(|bar| bar.index == index)
}

/// Each voice's id and beats.
fn voices(bar: &mut PlannedBar) -> impl Iterator<Item = (u8, &mut Vec<PlannedBeat>)> {
    let voices = match &mut bar.content {
        BarContent::Voices(voices) => voices.as_mut_slice(),
        BarContent::Rest | BarContent::Repeat(_) => &mut [],
    };
    voices.iter_mut().map(|voice| (voice.id, &mut voice.beats))
}

/// The diagram of `(string, fret)` pairs on `count` strings.
fn shape_diagram(shape: &[(u8, u8)], count: u8, flip: bool) -> Option<Diagram> {
    let mut frets = vec![None; usize::from(count)];
    for &(string, fret) in shape {
        let from_lowest = if flip {
            usize::from(string).checked_sub(1)
        } else {
            usize::from(count).checked_sub(usize::from(string))
        };
        if let Some(slot) = from_lowest.and_then(|index| frets.get_mut(index)) {
            *slot = Some(fret);
        }
    }
    // As the web page's overlay: from the nut up to the fifth fret, else
    // from the lowest fret played.
    let fretted = || shape.iter().map(|&(_, fret)| fret).filter(|&fret| fret > 0);
    let first = match fretted().max() {
        Some(highest) if highest > 5 => fretted().min().unwrap_or(1),
        _ => 1,
    };
    diagram(frets, first, Vec::new())
}

fn given(mark: &ChordMark) -> Option<Diagram> {
    let frets = mark.frets.as_ref()?;
    let from_lowest = frets.iter().rev().map(|fret| u8::try_from(*fret).ok());
    diagram(from_lowest.collect(), mark.first_fret, Vec::new())
}
