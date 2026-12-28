//! Scales over the planned bars: their names, their neck diagrams and the
//! notes outside them.

use guitarpro::analysis::scale_track::{ScaleId, detect_scales};
use guitarpro::model::optimized::global::{InstrumentKind, Score};

use super::{BarContent, Neck, PlannedBar, PlannedBeat};
use crate::options::{RenderOptions, ScaleDiagrams, ScaleSource};

/// The frets a neck diagram shows.
pub(crate) const NECK_FRETS: u8 = 12;

/// Bars in one scale.
struct Span {
    first: u16,
    last: u16,
    name: String,
    root: u8,
    /// The pitch classes in it.
    classes: [bool; 12],
}

impl Span {
    fn new(
        first: u16,
        last: u16,
        name: String,
        root: u8,
        classes: impl Iterator<Item = u8>,
    ) -> Self {
        let mut members = [false; 12];
        for class in classes {
            members[usize::from(class % 12)] = true;
        }
        Span {
            first,
            last,
            name,
            root: root % 12,
            classes: members,
        }
    }

    fn holds(&self, pitch: i32) -> bool {
        usize::try_from(pitch.rem_euclid(12)).is_ok_and(|class| self.classes[class])
    }
}

/// The open strings' pitches from the lowest, capo included.
struct Strings(Vec<i32>);

pub(super) fn put(bars: &mut [PlannedBar], score: &Score, track: usize, options: &RenderOptions) {
    let Some(display) = &options.scales else {
        return;
    };
    let kind = score
        .tracks
        .get(track)
        .and_then(|track| score.instruments.get(usize::from(track.instrument.0)))
        .map(|instrument| &instrument.kind);
    let (strings, capo) = match kind {
        None | Some(InstrumentKind::Percussion) => return,
        Some(InstrumentKind::Pitched) => (None, 0),
        Some(
            kind @ InstrumentKind::Stringed {
                tuning,
                string_count,
                capo,
                ..
            },
        ) => {
            let order = kind.string_order();
            let mut open: Vec<(u8, i32)> = (1..=*string_count)
                .zip(tuning)
                .map(|(string, pitch)| (order.from_lowest(string), pitch.midi() + i32::from(*capo)))
                .collect();
            open.sort_unstable();
            let open = open.into_iter().map(|(_, pitch)| pitch).collect();
            (Some(Strings(open)), i32::from(*capo))
        }
    };
    let spans = spans(score, track, &display.source);

    for span in &spans {
        for bar in bars
            .iter_mut()
            .filter(|bar| (span.first..=span.last).contains(&bar.index))
        {
            let Some(color) = display.outside else {
                break;
            };
            let BarContent::Voices(voices) = &mut bar.content else {
                continue;
            };
            for beat in voices.iter_mut().flat_map(|voice| &mut voice.beats) {
                let graces = beat.graces.iter_mut().flat_map(|grace| &mut grace.notes);
                for note in beat.notes.iter_mut().chain(graces) {
                    if !span.holds(note.midi + capo) {
                        note.marks.color = Some(color);
                    }
                }
            }
        }
    }

    let diagrams = strings
        .as_ref()
        .map_or(ScaleDiagrams::Off, |_| display.diagrams);
    let neck = |span: &Span| strings.as_ref().map(|strings| neck(span, &strings.0));
    // Each scale once, on the first bar drawn.
    let mut once: Vec<Neck> = Vec::new();
    for span in &spans {
        // Its first bar drawn with beats: where it starts, or the window does.
        let Some(beat) = bars
            .iter_mut()
            .filter(|bar| (span.first..=span.last).contains(&bar.index))
            .find_map(first_beat)
        else {
            continue;
        };
        match (diagrams, neck(span)) {
            (ScaleDiagrams::Changes, Some(neck)) => beat.extras.necks.push(neck),
            (kind, neck) => {
                if display.names {
                    beat.extras.above.push(span.name.clone());
                }
                if let (ScaleDiagrams::Once, Some(neck)) = (kind, neck)
                    && !once.contains(&neck)
                {
                    once.push(neck);
                }
            }
        }
    }
    if let Some(beat) = bars.iter_mut().find_map(first_beat) {
        beat.extras.necks.splice(0..0, once);
    }
}

fn first_beat(bar: &mut PlannedBar) -> Option<&mut PlannedBeat> {
    match &mut bar.content {
        BarContent::Voices(voices) => voices.first_mut()?.beats.first_mut(),
        BarContent::Rest | BarContent::Repeat(_) => None,
    }
}

fn spans(score: &Score, track: usize, source: &ScaleSource) -> Vec<Span> {
    let span = |first, last, id: ScaleId, key_flats| {
        Span::new(first, last, id.name(key_flats), id.root, id.pitch_classes())
    };
    match source {
        ScaleSource::Detected => detect_scales(score, track)
            .into_iter()
            .filter_map(|passage| {
                Some(span(
                    passage.first,
                    passage.last,
                    passage.scale?,
                    passage.key_flats,
                ))
            })
            .collect(),
        ScaleSource::Forced(id) => {
            let last = u16::try_from(score.timeline.len().saturating_sub(1)).unwrap_or(u16::MAX);
            let flats = score
                .timeline
                .first()
                .and_then(|measure| measure.key_signature)
                .is_some_and(|key| key.fifths() < 0);
            vec![span(0, last, *id, flats)]
        }
        ScaleSource::Given(marks) => marks
            .iter()
            .filter(|mark| mark.track == track)
            .map(|mark| {
                let root = mark.root % 12;
                let classes = mark
                    .intervals
                    .iter()
                    .map(|interval| (root + interval % 12) % 12);
                Span::new(mark.first, mark.last, mark.name.clone(), root, classes)
            })
            .collect(),
    }
}

/// `span`'s notes up to the twelfth fret of `strings`.
fn neck(span: &Span, strings: &[i32]) -> Neck {
    let dots = (0..)
        .zip(strings)
        .flat_map(|(string, &open)| {
            (0..=NECK_FRETS).filter_map(move |fret| {
                let pitch = open + i32::from(fret);
                let root = pitch.rem_euclid(12) == i32::from(span.root);
                span.holds(pitch).then_some((string, fret, root))
            })
        })
        .collect();
    Neck {
        title: span.name.clone(),
        strings: u8::try_from(strings.len()).unwrap_or(0),
        dots,
    }
}
