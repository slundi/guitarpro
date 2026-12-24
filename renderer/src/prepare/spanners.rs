//! Slurs, octave lines, hairpins, dynamics, volta brackets, and the runs of
//! beats under a line (let ring, palm mute, vibrato, trills): what they
//! cover, in the drawn bars.

use std::collections::{HashMap, HashSet};

use guitarpro::model::optimized::beat::{Beat, Dynamic};
use guitarpro::model::optimized::effect::OctaveShiftKind;
use guitarpro::model::optimized::global::MeasureIndex;
use guitarpro::model::optimized::note::{Ornament, TechniqueKind};
use guitarpro::model::optimized::spans::{
    BeatRef, HairpinShape, hairpin_spans, octave_spans, slur_spans,
};
use guitarpro::model::optimized::timeline::{MeasureDef, ending_spans};
use guitarpro::model::optimized::track::Track;

use super::guitar::{HarmonicKind, harmonic};
use super::{BarContent, NoteRef, PlannedBar, PlannedTie};

/// A time in the drawn bars: a bar's position in the plan and a tick in it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Position {
    pub bar: usize,
    pub tick: u32,
}

/// The beats a line covers.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Stretch {
    /// Its first beat; `None` before the drawn bars.
    pub start: Option<Position>,
    /// Its last beat, and that beat's end tick; `None` after the drawn bars.
    pub last: Option<(Position, u32)>,
}

/// A line over a run of beats.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LineKind {
    /// "N.H." and the like.
    Harmonic(HarmonicKind),
    Rasgueado,
    LetRing,
    PalmMute,
    Vibrato {
        wide: bool,
    },
    /// "tr" or not, a wavy line or not (at least one).
    Trill {
        mark: bool,
        wavy: bool,
    },
}

/// A beat of a plan, by index.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct PlanBeat {
    pub bar: usize,
    pub voice: usize,
    pub beat: usize,
}

/// One end of a slur.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum SlurEnd {
    At(PlanBeat),
    /// Outside the drawn bars: it runs to their edge.
    Outside,
    /// Nowhere to go (never ended, or through a repeat): a stub.
    Open,
}

/// A slur; at least one end is a drawn beat.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct PlannedSlur {
    pub start: SlurEnd,
    pub end: SlurEnd,
}

/// A volta bracket over drawn bars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PlannedVolta {
    pub first: usize,
    pub last: usize,
    pub text: String,
    /// Its start and end are drawn, the end with a hook.
    pub starts: bool,
    pub closes: bool,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Spanners {
    pub slurs: Vec<PlannedSlur>,
    pub lines: Vec<(LineKind, Stretch)>,
    pub octaves: Vec<(OctaveShiftKind, Stretch)>,
    pub hairpins: Vec<(HairpinShape, Stretch)>,
    pub dynamics: Vec<(Position, Dynamic)>,
    pub voltas: Vec<PlannedVolta>,
}

/// A beat's marks that make lines.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineMarks {
    pub let_ring: bool,
    pub palm_mute: bool,
    pub vibrato: bool,
    pub wide_vibrato: bool,
    pub trill: bool,
    pub wavy: bool,
    pub harmonic: Option<HarmonicKind>,
    pub rasgueado: bool,
}

impl LineMarks {
    pub(super) fn of(beat: &Beat) -> Self {
        let technique = |kind: TechniqueKind| {
            beat.notes
                .iter()
                .flat_map(|note| &note.techniques)
                .any(|technique| technique.kind == kind)
        };
        let ornament = |ornament: Ornament| {
            beat.notes
                .iter()
                .any(|note| note.ornaments.contains(&ornament))
        };
        let gp_trill = beat.notes.iter().any(|note| note.gp_trill.is_some());
        LineMarks {
            let_ring: technique(TechniqueKind::LetRing),
            palm_mute: technique(TechniqueKind::HalfMuted),
            vibrato: technique(TechniqueKind::Vibrato),
            wide_vibrato: beat.gp_vibrato,
            trill: gp_trill || ornament(Ornament::Trill),
            // Guitar Pro draws a trill's line over its note.
            wavy: gp_trill || ornament(Ornament::WavyLine),
            harmonic: beat.notes.iter().find_map(harmonic),
            rasgueado: beat.gp_rasgueado,
        }
    }
}

/// How many octaves above what is written the beats under octave lines
/// sound, by beat. A line from a file's events covers its staff: the voices
/// numbered in its start's group of four (MusicXML's habit for a staff's
/// voices); Guitar Pro marks each beat itself.
pub(super) fn octave_shifts(
    track: &Track,
    quarter: impl Fn(MeasureIndex) -> u32,
) -> HashMap<BeatRef, i8> {
    let mut shifts = HashMap::new();
    let starts = Starts::new(track, quarter);
    for span in octave_spans(track) {
        let end = span.end.unwrap_or(span.start);
        let staff = |voice: u8| voice.saturating_sub(1) / 4;
        let (from, to) = (
            (span.start.measure, starts.of(span.start)),
            (end.measure, starts.of(end)),
        );
        for (&measure, data) in track.measures.range(span.start.measure..=end.measure) {
            for (&voice, content) in &data.voices {
                for (beat, marks) in content.beats.iter().enumerate() {
                    let at = BeatRef {
                        measure,
                        voice,
                        beat,
                    };
                    let time = (measure, starts.of(at));
                    let covered = if span.start.voice == voice {
                        at >= span.start && at <= end
                    } else {
                        marks.gp_octave_shift().is_none()
                            && !gp_marked(track, span.start)
                            && staff(voice) == staff(span.start.voice)
                            && time >= from
                            && time <= to
                    };
                    if covered {
                        shifts.insert(at, span.kind.octaves());
                    }
                }
            }
        }
    }
    shifts
}

fn gp_marked(track: &Track, at: BeatRef) -> bool {
    beat_at(track, at).is_some_and(|beat| beat.gp_octave_shift().is_some())
}

fn beat_at(track: &Track, at: BeatRef) -> Option<&Beat> {
    track
        .measures
        .get(&at.measure)?
        .voices
        .get(&at.voice)?
        .beats
        .get(at.beat)
}

/// Every beat's start tick in its bar.
struct Starts {
    ticks: HashMap<(MeasureIndex, u8), Vec<u32>>,
}

impl Starts {
    fn new(track: &Track, quarter: impl Fn(MeasureIndex) -> u32) -> Self {
        let mut ticks = HashMap::new();
        for (&measure, data) in &track.measures {
            for (&voice, content) in &data.voices {
                ticks.insert((measure, voice), content.beat_starts(quarter(measure)));
            }
        }
        Starts { ticks }
    }

    fn of(&self, at: BeatRef) -> u32 {
        self.ticks
            .get(&(at.measure, at.voice))
            .and_then(|starts| starts.get(at.beat))
            .copied()
            .unwrap_or(0)
    }
}

/// The endings the drawn bars are in, to tell which spans go through one
/// ending into another.
pub(super) struct Endings<'score> {
    /// Per drawn bar.
    numbers: Vec<Option<&'score [u8]>>,
}

impl<'score> Endings<'score> {
    pub(super) fn new(timeline: &'score [MeasureDef], bars: &[PlannedBar], first: usize) -> Self {
        let mut numbers = vec![None; bars.len()];
        for span in ending_spans(timeline) {
            for bar in span.first..=span.last {
                if let Some(slot) = bar
                    .checked_sub(first)
                    .and_then(|position| numbers.get_mut(position))
                {
                    *slot = Some(span.numbers);
                }
            }
        }
        Endings { numbers }
    }

    /// Whether the bars from `start` to `end` aren't played on after the
    /// other: `end` is in an ending, after bars of another one.
    pub(super) fn between(&self, start: usize, end: usize) -> bool {
        let Some(Some(ending)) = self.numbers.get(end) else {
            return false;
        };
        self.numbers
            .get(start..end)
            .unwrap_or_default()
            .iter()
            .flatten()
            .any(|other| other != ending)
    }
}

/// Opens the ties going from one ending into another; the notes tied from
/// before their ending (its first beat's), each drawn with a stub.
pub(super) fn open_ties(
    bars: &[PlannedBar],
    ties: &mut [PlannedTie],
    endings: &Endings,
) -> Vec<NoteRef> {
    let mut incoming = Vec::new();
    for tie in ties.iter_mut() {
        if let Some(end) = tie.end
            && endings.between(tie.start.bar, end.bar)
        {
            tie.end = None;
        }
    }
    let matched: HashSet<NoteRef> = ties.iter().filter_map(|tie| tie.end).collect();
    for (bar, content) in bars.iter().enumerate() {
        let BarContent::Voices(voices) = &content.content else {
            continue;
        };
        if bar == 0 || !endings.between(bar - 1, bar) {
            continue;
        }
        for (voice, content) in voices.iter().enumerate() {
            let first = content.beats.first().filter(|_| !content.whole_rest);
            for (note, tied) in first.iter().flat_map(|beat| &beat.notes).enumerate() {
                let at = NoteRef {
                    bar,
                    voice,
                    beat: 0,
                    note,
                };
                if tied.tie_end && !matched.contains(&at) {
                    incoming.push(at);
                }
            }
        }
    }
    incoming
}

/// Everything over the beats of `bars` (from the track's bar `first`).
pub(super) fn plan(
    track: &Track,
    timeline: &[MeasureDef],
    bars: &[PlannedBar],
    first: usize,
    endings: &Endings,
) -> Spanners {
    let quarter = |measure: MeasureIndex| super::quarter_of(timeline, measure);
    let starts = Starts::new(track, quarter);
    let bar_of = |measure: MeasureIndex| usize::from(measure.0).checked_sub(first);
    let stretch = |start: BeatRef, end: Option<BeatRef>| -> Option<Stretch> {
        // One never ended covers its first beat.
        let end = end.unwrap_or(start);
        let last_bar = bar_of(end.measure)?;
        let start_bar = bar_of(start.measure);
        if start_bar.is_some_and(|bar| bar >= bars.len()) {
            return None;
        }
        let ticks = beat_at(track, end).map_or(0, |beat| beat.duration.ticks(quarter(end.measure)));
        let onset = starts.of(end);
        Some(Stretch {
            start: start_bar.map(|bar| Position {
                bar,
                tick: starts.of(start),
            }),
            last: (last_bar < bars.len()).then_some((
                Position {
                    bar: last_bar,
                    tick: onset,
                },
                onset + ticks,
            )),
        })
    };
    let mut octaves: Vec<(OctaveShiftKind, Stretch)> = octave_spans(track)
        .into_iter()
        .filter_map(|span| Some((span.kind, stretch(span.start, span.end)?)))
        .collect();
    drop_repeated(&mut octaves, |(kind, stretch)| (kind.octaves(), *stretch));
    let hairpins = hairpin_spans(track)
        .into_iter()
        .filter_map(|span| Some((span.kind, stretch(span.start, span.end)?)))
        .collect::<Vec<_>>();
    Spanners {
        slurs: slurs(track, bars, first, endings),
        lines: lines(bars),
        octaves,
        hairpins,
        dynamics: dynamics(bars),
        voltas: voltas(timeline, bars.len(), first),
    }
}

/// Keeps the first of the elements with the same key (two voices marked
/// alike).
fn drop_repeated<Element, Key: Eq + std::hash::Hash>(
    elements: &mut Vec<Element>,
    key: impl Fn(&Element) -> Key,
) {
    let mut seen = HashSet::new();
    elements.retain(|element| seen.insert(key(element)));
}

fn slurs(track: &Track, bars: &[PlannedBar], first: usize, endings: &Endings) -> Vec<PlannedSlur> {
    // The drawn beat a slur's end is on: itself, or the one its grace beat
    // comes before (a start) or after (an end). `Err` outside the bars.
    let find = |at: BeatRef, start: bool| -> Result<Option<PlanBeat>, ()> {
        let bar = usize::from(at.measure.0)
            .checked_sub(first)
            .filter(|bar| *bar < bars.len())
            .ok_or(())?;
        let Some(BarContent::Voices(voices)) = bars.get(bar).map(|bar| &bar.content) else {
            return Ok(None);
        };
        let Some((voice, content)) = voices
            .iter()
            .enumerate()
            .find(|(_, voice)| voice.id == at.voice && !voice.whole_rest)
        else {
            return Ok(None);
        };
        let beat = content
            .beats
            .iter()
            .position(|beat| beat.source >= at.beat)
            .or_else(|| {
                (!start)
                    .then(|| content.beats.len().checked_sub(1))
                    .flatten()
            });
        Ok(beat.map(|beat| PlanBeat { bar, voice, beat }))
    };
    let spans = slur_spans(track);
    let ends: HashSet<BeatRef> = spans.iter().filter_map(|span| span.end).collect();
    let mut slurs = Vec::new();
    for span in spans {
        let start = match find(span.start, true) {
            Ok(Some(beat)) => SlurEnd::At(beat),
            Ok(None) => continue,
            Err(()) => SlurEnd::Outside,
        };
        let end = match span.end.map(|end| find(end, false)) {
            Some(Ok(Some(beat))) => SlurEnd::At(beat),
            Some(Ok(None)) => continue,
            Some(Err(())) => SlurEnd::Outside,
            // A slur's last beat marked as going on (Guitar Pro) isn't
            // another slur.
            None if ends.contains(&span.start) => continue,
            None => SlurEnd::Open,
        };
        match (start, end) {
            (SlurEnd::At(from), SlurEnd::At(to)) if from == to => {}
            (SlurEnd::At(from), SlurEnd::At(to)) if endings.between(from.bar, to.bar) => {
                slurs.push(PlannedSlur {
                    start,
                    end: SlurEnd::Open,
                });
                slurs.push(PlannedSlur {
                    start: SlurEnd::Open,
                    end,
                });
            }
            (SlurEnd::At(_), _) | (SlurEnd::Outside, SlurEnd::At(_)) => {
                slurs.push(PlannedSlur { start, end });
            }
            _ => {}
        }
    }
    slurs
}

/// A run being built: its first beat, its last one and that one's end.
#[derive(Copy, Clone)]
struct Run {
    kind: LineKind,
    start: Position,
    last: (Position, u32),
}

/// The runs of beats under a line, voice by voice; a rest, an unmarked beat
/// or a bar without the voice ends one.
fn lines(bars: &[PlannedBar]) -> Vec<(LineKind, Stretch)> {
    let mut finished: Vec<Run> = Vec::new();
    // Open runs by voice id and slot: let ring, palm mute, vibrato,
    // trill, harmonic, rasgueado.
    let mut open: HashMap<u8, [Option<Run>; 6]> = HashMap::new();
    for (bar, planned) in bars.iter().enumerate() {
        let voices = match &planned.content {
            BarContent::Voices(voices) => voices.as_slice(),
            _ => &[],
        };
        let absent: Vec<u8> = open
            .keys()
            .filter(|id| {
                !voices
                    .iter()
                    .any(|voice| voice.id == **id && !voice.whole_rest)
            })
            .copied()
            .collect();
        for id in absent {
            finished.extend(open.remove(&id).into_iter().flatten().flatten());
        }
        for voice in voices.iter().filter(|voice| !voice.whole_rest) {
            let slots = open.entry(voice.id).or_default();
            for beat in &voice.beats {
                let marks = beat.marks;
                let here = Position {
                    bar,
                    tick: beat.onset,
                };
                let last = (here, beat.onset + beat.ticks);
                let vibrato = (marks.vibrato || marks.wide_vibrato).then_some(LineKind::Vibrato {
                    wide: marks.wide_vibrato,
                });
                let trill = (marks.trill || marks.wavy).then_some(LineKind::Trill {
                    mark: marks.trill,
                    wavy: marks.wavy,
                });
                let kinds = [
                    marks.let_ring.then_some(LineKind::LetRing),
                    marks.palm_mute.then_some(LineKind::PalmMute),
                    vibrato,
                    trill,
                    marks.harmonic.map(LineKind::Harmonic),
                    marks.rasgueado.then_some(LineKind::Rasgueado),
                ];
                for (slot, kind) in slots.iter_mut().zip(kinds) {
                    match (slot.as_mut(), kind) {
                        (Some(run), Some(kind)) if goes_on(run.kind, kind) => run.last = last,
                        (_, kind) => {
                            finished.extend(slot.take());
                            *slot = kind.map(|kind| Run {
                                kind,
                                start: here,
                                last,
                            });
                        }
                    }
                }
            }
        }
    }
    finished.extend(open.into_values().flatten().flatten());
    finished.sort_by_key(|run| (run.start, run.last, format!("{:?}", run.kind)));
    let mut lines: Vec<(LineKind, Stretch)> = finished
        .into_iter()
        .map(|run| {
            (
                run.kind,
                Stretch {
                    start: Some(run.start),
                    last: Some(run.last),
                },
            )
        })
        .collect();
    drop_repeated(&mut lines, |line| *line);
    lines
}

/// Whether a beat of `kind` carries on a run: a new "tr" starts its own.
fn goes_on(run: LineKind, kind: LineKind) -> bool {
    match (run, kind) {
        (
            LineKind::Trill { wavy: true, .. },
            LineKind::Trill {
                mark: false,
                wavy: true,
            },
        ) => true,
        (LineKind::Trill { .. }, _) => false,
        _ => run == kind,
    }
}

/// The dynamics as written, once where voices share them. A later voice's
/// first one is left out when it's the level in effect: Guitar Pro files
/// give each voice its own.
fn dynamics(bars: &[PlannedBar]) -> Vec<(Position, Dynamic)> {
    let mut shown: Vec<(Position, Dynamic)> = Vec::new();
    let mut heard: HashSet<u8> = HashSet::new();
    for (bar, planned) in bars.iter().enumerate() {
        let BarContent::Voices(voices) = &planned.content else {
            continue;
        };
        let mut marks: Vec<(u32, u8, &Dynamic)> = voices
            .iter()
            .filter(|voice| !voice.whole_rest)
            .flat_map(|voice| {
                voice
                    .beats
                    .iter()
                    .filter_map(|beat| Some((beat.onset, voice.id, beat.dynamic.as_ref()?)))
            })
            .collect();
        marks.sort_by_key(|(onset, voice, _)| (*onset, *voice));
        for (tick, voice, dynamic) in marks {
            let position = Position { bar, tick };
            let first = heard.insert(voice) && heard.len() > 1;
            let in_effect = shown.last().is_some_and(|(_, last)| last == dynamic);
            let twice = shown
                .iter()
                .rev()
                .take_while(|(at, _)| *at == position)
                .any(|(_, other)| other == dynamic);
            if !(twice || first && in_effect) {
                shown.push((position, dynamic.clone()));
            }
        }
    }
    shown
}

/// The volta brackets over the drawn bars.
fn voltas(timeline: &[MeasureDef], bar_count: usize, first: usize) -> Vec<PlannedVolta> {
    ending_spans(timeline)
        .into_iter()
        .filter(|span| span.last >= first && span.first < first + bar_count)
        .map(|span| {
            let end = first + bar_count - 1;
            let text = span
                .text
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map_or_else(
                    || {
                        let numbers: Vec<String> = span
                            .numbers
                            .iter()
                            .map(|number| format!("{number}."))
                            .collect();
                        numbers.join(", ")
                    },
                    str::to_string,
                );
            PlannedVolta {
                first: span.first.saturating_sub(first),
                last: span.last.min(end) - first,
                text,
                starts: span.first >= first,
                closes: span.closed && span.last <= end,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_trill_starts_its_own_line() {
        let trill = |mark, wavy| LineKind::Trill { mark, wavy };
        assert!(goes_on(trill(true, true), trill(false, true)));
        assert!(!goes_on(trill(true, true), trill(true, true)));
        assert!(!goes_on(trill(true, false), trill(false, true)));
        assert!(goes_on(LineKind::PalmMute, LineKind::PalmMute));
        let vibrato = |wide| LineKind::Vibrato { wide };
        assert!(!goes_on(vibrato(false), vibrato(true)));
    }

    #[test]
    fn endings_are_not_played_on_from_each_other() {
        let (one, two): (&[u8], &[u8]) = (&[1], &[2]);
        let endings = Endings {
            numbers: vec![None, Some(one), Some(one), Some(two), None],
        };
        assert!(!endings.between(0, 1));
        assert!(!endings.between(1, 2));
        assert!(endings.between(2, 3));
        assert!(endings.between(0, 3));
        assert!(!endings.between(3, 4));
        assert!(!endings.between(0, 9));
    }
}
