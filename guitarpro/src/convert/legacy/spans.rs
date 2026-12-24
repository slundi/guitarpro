//! Slurs and hairpins between the models: GP6–7 mark every beat under one
//! (`<Legato>`, `<Hairpin>`), the optimized model only their ends.

use std::collections::{BTreeMap, HashMap};

use crate::model::{
    legacy::{
        beat::{Beat as LBeat, Hairpin},
        measure::Measure as LMeasure,
    },
    optimized::{
        beat::{Beat, Slur, SlurKind},
        effect::{BeatEvent, HairpinEvent, HairpinKind},
        global::MeasureIndex,
        spans::{BeatRef, hairpin_spans, slur_spans},
        track::{MeasureData, Track},
    },
};

fn beat_mut(measures: &mut BTreeMap<MeasureIndex, MeasureData>, at: BeatRef) -> Option<&mut Beat> {
    measures
        .get_mut(&at.measure)?
        .voices
        .get_mut(&at.voice)?
        .beats
        .get_mut(at.beat)
}

/// Marks the ends of the slurs and hairpins `legacy` measures have on
/// their beats. The spans of
/// a voice never overlap, so its number is their id.
pub(crate) fn mark_span_ends(
    legacy: &[LMeasure],
    measures: &mut BTreeMap<MeasureIndex, MeasureData>,
) {
    let voice_count = legacy
        .iter()
        .map(|measure| measure.voices.len())
        .max()
        .unwrap_or(0);
    for voice_index in 0..voice_count {
        let Ok(voice) = u8::try_from(voice_index) else {
            break;
        };
        let beats: Vec<(BeatRef, &LBeat)> = legacy
            .iter()
            .enumerate()
            .filter_map(|(index, measure)| {
                Some((
                    MeasureIndex(u16::try_from(index).ok()?),
                    measure.voices.get(voice_index)?,
                ))
            })
            .flat_map(|(measure, content)| {
                content.beats.iter().enumerate().map(move |(beat, marks)| {
                    (
                        BeatRef {
                            measure,
                            voice,
                            beat,
                        },
                        marks,
                    )
                })
            })
            .collect();
        mark_slurs(&beats, voice, measures);
        mark_hairpins(&beats, voice, measures);
    }
}

/// A chain goes on while each beat is the destination of the one before. Its
/// last beat may still be an `origin` with nothing after it (as Guitar Pro
/// writes a slur up to the voice's end): a slur starts there that never
/// ends, so writing the file again keeps it.
fn mark_slurs(
    beats: &[(BeatRef, &LBeat)],
    voice: u8,
    measures: &mut BTreeMap<MeasureIndex, MeasureData>,
) {
    let chains = beats.chunk_by(|(_, one), (_, next)| one.legato.origin && next.legato.destination);
    for chain in chains {
        let (Some((start, _)), Some((end, last))) = (chain.first(), chain.last()) else {
            continue;
        };
        let ends = if start == end {
            [
                last.legato.origin.then_some((*start, SlurKind::Start)),
                None,
            ]
        } else {
            let last = if last.legato.origin {
                SlurKind::EndStart
            } else {
                SlurKind::End
            };
            [Some((*start, SlurKind::Start)), Some((*end, last))]
        };
        for (at, kind) in ends.into_iter().flatten() {
            if let Some(beat) = beat_mut(measures, at) {
                beat.slur = Some(Slur {
                    slur_id: voice,
                    kind,
                });
            }
        }
    }
}

fn mark_hairpins(
    beats: &[(BeatRef, &LBeat)],
    voice: u8,
    measures: &mut BTreeMap<MeasureIndex, MeasureData>,
) {
    let runs = beats.chunk_by(|(_, one), (_, next)| one.hairpin == next.hairpin);
    for run in runs {
        let (Some((start, first)), Some((end, _))) = (run.first(), run.last()) else {
            continue;
        };
        let kind = match first.hairpin {
            Some(Hairpin::Crescendo) => HairpinKind::CrescendoStart,
            Some(Hairpin::Decrescendo) => HairpinKind::DecrescendoStart,
            None => continue,
        };
        for (at, kind) in [(*start, kind), (*end, HairpinKind::Stop)] {
            if let Some(beat) = beat_mut(measures, at) {
                beat.events.push(BeatEvent::Hairpin(HairpinEvent {
                    id: voice.saturating_add(1),
                    kind,
                    line: false,
                }));
            }
        }
    }
}

/// Inverse of [`mark_span_ends`]: marks every beat under the track's slurs
/// and hairpins, those that start and end in one voice (GP has no others;
/// it draws two that touch or overlap as one). `slots`: each voice id's
/// place in the measures.
pub(crate) fn mark_span_beats(track: &Track, slots: &HashMap<u8, u8>, measures: &mut [LMeasure]) {
    // The start voice's beats from one to the other, both included.
    let mut each_between =
        |start: BeatRef, end: BeatRef, mark: &mut dyn FnMut(&mut LBeat, BeatRef)| {
            let Some(slot) = slots.get(&start.voice) else {
                return;
            };
            for index in start.measure.0..=end.measure.0 {
                let Some(voice) = measures
                    .get_mut(usize::from(index))
                    .and_then(|measure| measure.voices.get_mut(usize::from(*slot)))
                else {
                    continue;
                };
                for (beat, content) in voice.beats.iter_mut().enumerate() {
                    let at = BeatRef {
                        measure: MeasureIndex(index),
                        voice: start.voice,
                        beat,
                    };
                    if at >= start && at <= end {
                        mark(content, at);
                    }
                }
            }
        };
    for span in slur_spans(track) {
        // One that never ends still leaves its beat.
        if span.end.is_none() {
            each_between(span.start, span.start, &mut |beat, _| {
                beat.legato.origin = true;
            });
        }
        let Some(end) = span.end.filter(|end| end.voice == span.start.voice) else {
            continue;
        };
        each_between(span.start, end, &mut |beat, at| {
            beat.legato.origin |= at != end;
            beat.legato.destination |= at != span.start;
        });
    }
    for span in hairpin_spans(track) {
        let Some(end) = span.end.filter(|end| end.voice == span.start.voice) else {
            continue;
        };
        let hairpin = if span.kind.crescendo {
            Hairpin::Crescendo
        } else {
            Hairpin::Decrescendo
        };
        each_between(span.start, end, &mut |beat, _| beat.hairpin = Some(hairpin));
    }
}
