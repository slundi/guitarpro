//! A track's slurs, hairpins, octave shifts and wavy lines as MusicXML
//! starts and stops, by beat.

use std::collections::HashMap;

use crate::model::{
    musicxml::{
        direction::{Direction, DirectionType, DirectionTypeWrapper, Dynamics, OctaveShift, Wedge},
        measure::MusicData,
        note::{DynamicMark, Slur, WavyLine},
    },
    optimized::{
        beat::{Beat, Dynamic},
        effect::OctaveShiftKind,
        note::Ornament,
        spans::{BeatRef, BeatSpan, HairpinShape, hairpin_spans, octave_spans, slur_spans},
        track::Track,
    },
};

/// What starts and stops on a beat.
#[derive(Debug, Default)]
pub(super) struct BeatMarks {
    pub slurs: Vec<Slur>,
    pub wavy_lines: Vec<WavyLine>,
    before: Vec<DirectionType>,
    after: Vec<DirectionType>,
}

/// The marks of a track's beats (those with any).
pub(super) type TrackMarks = HashMap<BeatRef, BeatMarks>;

/// Numbers spans so that none has the number of one still open: `(kind,
/// start, end, number)`, in order. One that never ends keeps its number to
/// the end; one that ends before it starts in the document's order (measure,
/// voice, beat) is left out, as readers can't pair it.
fn numbered<Kind: Copy>(
    spans: &[BeatSpan<Kind>],
    most: u8,
) -> Vec<(Kind, BeatRef, Option<BeatRef>, u8)> {
    let mut spans: Vec<BeatSpan<Kind>> = spans
        .iter()
        .filter(|span| span.end.is_none_or(|end| span.start <= end))
        .copied()
        .collect();
    spans.sort_by_key(|span| span.start);
    let mut open: Vec<(Option<BeatRef>, u8)> = Vec::new();
    let mut result = Vec::new();
    for BeatSpan { kind, start, end } in spans {
        open.retain(|(other, _)| other.is_none_or(|other| other >= start));
        let Some(number) = (1..=most).find(|number| open.iter().all(|(_, used)| used != number))
        else {
            continue;
        };
        open.push((end, number));
        result.push((kind, start, end, number));
    }
    result
}

/// The marks of a track's beats.
pub(super) fn track_marks(track: &Track) -> TrackMarks {
    let mut marks = TrackMarks::new();
    for ((), start, end, number) in numbered(&slur_spans(track), 16) {
        let slur = |slur_type: &str| Slur {
            slur_type: slur_type.to_string(),
            number: Some(number),
            line_type: None,
            placement: None,
            orientation: None,
        };
        marks.entry(start).or_default().slurs.push(slur("start"));
        if let Some(end) = end {
            // Stops go before starts.
            marks.entry(end).or_default().slurs.insert(0, slur("stop"));
        }
    }
    for (shape, start, end, number) in numbered(&hairpin_spans(track), 6) {
        let HairpinShape { crescendo, .. } = shape;
        let start_type = if crescendo { "crescendo" } else { "diminuendo" };
        let start_marks = marks.entry(start).or_default();
        start_marks.before.push(wedge(start_type, number));
        if let Some(end) = end {
            let end_marks = marks.entry(end).or_default();
            end_marks.after.push(wedge("stop", number));
        }
    }
    for (kind, start, end, number) in numbered(&octave_spans(track), 6) {
        let start_marks = marks.entry(start).or_default();
        start_marks.before.push(octave_shift(kind, number));
        if let Some(end) = end {
            let end_marks = marks.entry(end).or_default();
            end_marks
                .after
                .push(octave_shift(OctaveShiftKind::Stop, number));
        }
    }
    for (start, end) in wavy_runs(track) {
        let wavy = |wavy_type: &str| WavyLine {
            wavy_type: wavy_type.to_string(),
            number: None,
            placement: None,
        };
        let start_marks = marks.entry(start).or_default();
        start_marks.wavy_lines.push(wavy("start"));
        marks.entry(end).or_default().wavy_lines.push(wavy("stop"));
    }
    marks
}

/// Whether a wavy line runs over the beat.
fn is_wavy(beat: &Beat) -> bool {
    beat.notes
        .iter()
        .any(|note| note.ornaments.contains(&Ornament::WavyLine))
}

/// The runs of beats under a wavy line, in each voice.
fn wavy_runs(track: &Track) -> Vec<(BeatRef, BeatRef)> {
    let mut open: HashMap<u8, (BeatRef, BeatRef)> = HashMap::new();
    let mut runs = Vec::new();
    for (&measure, data) in &track.measures {
        for (voice, beat, content) in data.beats_in_time_order() {
            let at = BeatRef {
                measure,
                voice,
                beat,
            };
            if is_wavy(content) {
                open.entry(voice).or_insert((at, at)).1 = at;
            } else {
                runs.extend(open.remove(&voice));
            }
        }
    }
    runs.extend(open.into_values());
    runs
}

fn wedge(wedge_type: &str, number: u8) -> DirectionType {
    DirectionType::Wedge(Wedge {
        wedge_type: wedge_type.to_string(),
        number: Some(number),
        spread: None,
        niente: None,
        line_type: None,
        default_x: None,
        default_y: None,
        color: None,
        id: None,
    })
}

/// An 8va is a shift `down`: from the sound to what is written.
fn octave_shift(kind: OctaveShiftKind, number: u8) -> DirectionType {
    let octaves = kind.octaves();
    DirectionType::OctaveShift(OctaveShift {
        shift_type: match octaves {
            0 => "stop",
            1.. => "down",
            _ => "up",
        }
        .to_string(),
        number: Some(number),
        size: match octaves.unsigned_abs() {
            0 => None,
            1 => Some(8),
            2 => Some(15),
            _ => Some(22),
        },
        default_x: None,
        default_y: None,
        color: None,
        id: None,
        dash_length: None,
        space_length: None,
    })
}

fn direction(content: DirectionType, voice: &str) -> MusicData {
    MusicData::Direction(Direction {
        placement: None,
        directive: None,
        id: None,
        direction_types: vec![DirectionTypeWrapper { content }],
        offset: None,
        footnote: None,
        level: None,
        voice: Some(voice.to_string()),
        staff: None,
        sound: None,
        listening: None,
        wavy_line: None,
        dashes: None,
        bracket: None,
        pedal: None,
    })
}

/// The directions before a beat: its dynamic, then what starts on it.
pub(super) fn directions_before(
    beat: &Beat,
    marks: Option<&mut BeatMarks>,
    voice: &str,
) -> Vec<MusicData> {
    let dynamic = beat.dynamic.as_ref().map(|dynamic| {
        DirectionType::Dynamics(Dynamics {
            default_x: None,
            default_y: None,
            placement: None,
            halign: None,
            valign: None,
            enclosure: None,
            marks: vec![dynamic_mark(dynamic)],
        })
    });
    let starts = marks.map(|marks| std::mem::take(&mut marks.before));
    dynamic
        .into_iter()
        .chain(starts.into_iter().flatten())
        .map(|content| direction(content, voice))
        .collect()
}

/// The directions after a beat: what stops with it.
pub(super) fn directions_after(marks: Option<&mut BeatMarks>, voice: &str) -> Vec<MusicData> {
    marks
        .map(|marks| std::mem::take(&mut marks.after))
        .into_iter()
        .flatten()
        .map(|content| direction(content, voice))
        .collect()
}

fn dynamic_mark(dynamic: &Dynamic) -> DynamicMark {
    match dynamic {
        Dynamic::PPPPPP => DynamicMark::Pppppp(()),
        Dynamic::PPPPP => DynamicMark::Ppppp(()),
        Dynamic::PPPP => DynamicMark::Pppp(()),
        Dynamic::PPP => DynamicMark::Ppp(()),
        Dynamic::PP => DynamicMark::Pp(()),
        Dynamic::P => DynamicMark::P(()),
        Dynamic::MP => DynamicMark::Mp(()),
        Dynamic::MF => DynamicMark::Mf(()),
        Dynamic::F => DynamicMark::F(()),
        Dynamic::FF => DynamicMark::Ff(()),
        Dynamic::FFF => DynamicMark::Fff(()),
        Dynamic::FFFF => DynamicMark::Ffff(()),
        Dynamic::FFFFF => DynamicMark::Fffff(()),
        Dynamic::FFFFFF => DynamicMark::Ffffff(()),
        Dynamic::FP => DynamicMark::Fp(()),
        Dynamic::PF => DynamicMark::Pf(()),
        Dynamic::SF => DynamicMark::Sf(()),
        Dynamic::SFP => DynamicMark::Sfp(()),
        Dynamic::SFPP => DynamicMark::Sfpp(()),
        Dynamic::SFZ => DynamicMark::Sfz(()),
        Dynamic::SFFZ => DynamicMark::Sffz(()),
        Dynamic::SFZP => DynamicMark::Sfzp(()),
        Dynamic::RF => DynamicMark::Rf(()),
        Dynamic::RFZ => DynamicMark::Rfz(()),
        Dynamic::FZ => DynamicMark::Fz(()),
        Dynamic::N => DynamicMark::N(()),
        // No element of its own: `sff`.
        Dynamic::SFF | Dynamic::Other(_) => DynamicMark::Other(dynamic.name().to_string()),
    }
}
