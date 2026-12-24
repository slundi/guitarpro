//! Slurs, hairpins and octave shifts of a track as spans: each start
//! paired with its end, from the marks and events on its beats.

use std::collections::HashMap;

use crate::model::optimized::{
    beat::{Beat, SlurKind},
    effect::{BeatEvent, HairpinKind, OctaveShiftKind},
    global::MeasureIndex,
    track::Track,
};

/// A beat of a track.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BeatRef {
    pub measure: MeasureIndex,
    /// Its voice's id.
    pub voice: u8,
    /// Its index in the voice's beats.
    pub beat: usize,
}

/// Something running from a beat to another one, both included; `end` is
/// `None` when the file never ends it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BeatSpan<Kind> {
    pub kind: Kind,
    pub start: BeatRef,
    pub end: Option<BeatRef>,
}

/// What a hairpin span draws.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct HairpinShape {
    /// Getting louder, else softer.
    pub crescendo: bool,
    /// Written "cresc." / "dim." instead of the wedge.
    pub line: bool,
}

/// Spans being paired by id, in the order they start.
struct Pairing<Kind> {
    spans: Vec<BeatSpan<Kind>>,
    /// The open spans' positions in `spans`, by id.
    open: HashMap<u8, usize>,
}

impl<Kind> Pairing<Kind> {
    fn new() -> Self {
        Pairing {
            spans: Vec::new(),
            open: HashMap::new(),
        }
    }

    fn start(&mut self, id: u8, kind: Kind, at: BeatRef) {
        self.open.insert(id, self.spans.len());
        self.spans.push(BeatSpan {
            kind,
            start: at,
            end: None,
        });
    }

    /// A stop with no start is left out.
    fn stop(&mut self, id: u8, at: BeatRef) {
        if let Some(span) = self
            .open
            .remove(&id)
            .and_then(|index| self.spans.get_mut(index))
        {
            span.end = Some(at);
        }
    }
}

/// Calls `visit` on every beat, measure by measure, in time order.
fn each_beat<'track>(track: &'track Track, mut visit: impl FnMut(BeatRef, &'track Beat)) {
    for (&measure, data) in &track.measures {
        for (voice, beat, content) in data.beats_in_time_order() {
            visit(
                BeatRef {
                    measure,
                    voice,
                    beat,
                },
                content,
            );
        }
    }
}

/// The track's slurs.
pub fn slur_spans(track: &Track) -> Vec<BeatSpan<()>> {
    let mut pairing = Pairing::new();
    each_beat(track, |at, beat| {
        let Some(slur) = beat.slur else {
            return;
        };
        if matches!(slur.kind, SlurKind::End | SlurKind::EndStart) {
            pairing.stop(slur.slur_id, at);
        }
        if matches!(slur.kind, SlurKind::Start | SlurKind::EndStart) {
            pairing.start(slur.slur_id, (), at);
        }
    });
    pairing.spans
}

/// The track's hairpins; each ends with its last beat's end.
pub fn hairpin_spans(track: &Track) -> Vec<BeatSpan<HairpinShape>> {
    let mut pairing = Pairing::new();
    each_beat(track, |at, beat| {
        for event in &beat.events {
            let BeatEvent::Hairpin(hairpin) = event else {
                continue;
            };
            match hairpin.kind {
                HairpinKind::Stop => pairing.stop(hairpin.id, at),
                HairpinKind::CrescendoStart | HairpinKind::DecrescendoStart => pairing.start(
                    hairpin.id,
                    HairpinShape {
                        crescendo: hairpin.kind == HairpinKind::CrescendoStart,
                        line: hairpin.line,
                    },
                    at,
                ),
            }
        }
    });
    pairing.spans
}

/// The track's octave shifts: its `OctaveShift` events, then the runs of
/// beats with the same Guitar Pro octave mark ([`Beat::gp_octave_shift`]),
/// voice by voice.
pub fn octave_spans(track: &Track) -> Vec<BeatSpan<OctaveShiftKind>> {
    let mut pairing = Pairing::new();
    // Per voice, its run of marked beats.
    let mut runs: HashMap<u8, BeatSpan<OctaveShiftKind>> = HashMap::new();
    let mut marked: Vec<BeatSpan<OctaveShiftKind>> = Vec::new();
    each_beat(track, |at, beat| {
        for event in &beat.events {
            let BeatEvent::OctaveShift(shift) = event else {
                continue;
            };
            match shift.kind {
                OctaveShiftKind::Stop => pairing.stop(shift.id, at),
                kind => pairing.start(shift.id, kind, at),
            }
        }
        let mark = beat.gp_octave_shift();
        match runs.get_mut(&at.voice) {
            Some(run) if mark == Some(run.kind) => run.end = Some(at),
            _ => {
                marked.extend(runs.remove(&at.voice));
                if let Some(kind) = mark {
                    runs.insert(
                        at.voice,
                        BeatSpan {
                            kind,
                            start: at,
                            end: Some(at),
                        },
                    );
                }
            }
        }
    });
    marked.extend(runs.into_values());
    marked.sort_by_key(|span| span.start);
    let mut spans = pairing.spans;
    spans.extend(marked);
    spans
}
