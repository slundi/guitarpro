//! Guitar notation: what a beat's notes are played with (bends, slides,
//! harmonics, fingers…), what goes over the beat (chord, strokes, text),
//! and the notes joined to the next one on their string (hammer-ons,
//! pull-offs, slides).

use guitarpro::model::optimized::beat::{Beat, GpChord};
use guitarpro::model::optimized::effect::BeatEvent;
use guitarpro::model::optimized::global::{InstrumentKind, Score};
use guitarpro::model::optimized::metadata::{BarreKind, ChordFrame, ChordSymbol, DegreeKind};
use guitarpro::model::optimized::note::{
    ArpeggiateDirection, ArpeggiateKind, Articulation, Finger, FingeringKind, GpBendEffect, Note,
    NoteValue, Ornament, Pitch, TechniqueKind, TechniqueParams,
};
use guitarpro::model::optimized::track::Track;

use super::spanners::{Endings, PlannedSlur, SlurEnd};
use super::{BarContent, NoteRef, PlanBeat, PlannedBar, PlannedNote};
use crate::options::ChordDisplay;

/// A point of a bend or of the whammy bar.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct BendStep {
    /// Where in the note, 0 to 1.
    pub at: f32,
    /// How far, in quarters of a whole tone.
    pub amount: i32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum HarmonicKind {
    Natural,
    Artificial,
    Tapped,
    Pinch,
    Semi,
}

impl HarmonicKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            HarmonicKind::Natural => "N.H.",
            HarmonicKind::Artificial => "A.H.",
            HarmonicKind::Tapped => "T.H.",
            HarmonicKind::Pinch => "P.H.",
            HarmonicKind::Semi => "S.H.",
        }
    }
}

/// How a note goes on to the next one.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Join {
    /// A hammer-on or pull-off.
    Hammer,
    /// A slide struck again at its end.
    Shift,
    /// A slide under a slur.
    Legato,
    /// A wavy glissando.
    Wavy,
}

/// How a note is played.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NoteMarks {
    pub bend: Vec<BendStep>,
    pub join: Option<Join>,
    /// Slid into, from above or not.
    pub slide_in: Option<bool>,
    /// Slid out of, upwards or not.
    pub slide_out: Option<bool>,
    pub harmonic: Option<HarmonicKind>,
    pub ghost: bool,
    /// Left-hand fingers (and string numbers), then right-hand ones.
    pub left: Vec<String>,
    pub right: Vec<String>,
}

/// A rolled chord.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Roll {
    /// Slowly, towards the high notes or the low ones when said.
    Arpeggio(Option<bool>),
    /// With one stroke, towards the high notes or not.
    Brush(bool),
}

/// A chord over a beat.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlannedChord {
    pub name: String,
    pub diagram: Option<Diagram>,
}

/// A chord's shape on the neck.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Diagram {
    /// Each string's fret from the lowest string; `None`: not played.
    pub frets: Vec<Option<u8>>,
    /// The fret at the top.
    pub first: u8,
    /// Barres: the fret, the outer strings (indices in `frets`).
    pub barres: Vec<(u8, usize, usize)>,
}

/// What goes with a beat as a whole.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BeatMarks {
    /// Tremolo slashes (1 for eighths).
    pub tremolo: u8,
    pub roll: Option<Roll>,
    /// "T", "S" or "P": tapped, slapped or popped.
    pub hit: Option<&'static str>,
    /// Picked up or down.
    pub pick_up: Option<bool>,
    pub fade_in: bool,
    pub whammy: Vec<BendStep>,
    pub articulations: Vec<Articulation>,
    pub ornaments: Vec<Ornament>,
    pub fermata: bool,
    pub chord: Option<PlannedChord>,
    /// Words above and below the staff.
    pub above: Vec<String>,
    pub below: Vec<String>,
}

/// GP3–5's last position in a bend.
const BEND_LENGTH: f32 = 12.0;

fn gp_steps(effect: &GpBendEffect) -> Vec<BendStep> {
    let steps: Vec<BendStep> = effect
        .points
        .iter()
        .map(|point| BendStep {
            at: f32::from(point.position) / BEND_LENGTH,
            amount: i32::from(point.value),
        })
        .collect();
    // Flat at 0: nothing to draw.
    if steps.iter().all(|step| step.amount == 0) {
        return Vec::new();
    }
    steps
}

/// A bend without the points on its way: one going evenly up from 0 to a
/// whole tone is a single curve.
fn without_passing(steps: Vec<BendStep>) -> Vec<BendStep> {
    let mut kept: Vec<BendStep> = Vec::with_capacity(steps.len());
    for (index, step) in steps.iter().enumerate() {
        let passing = kept
            .last()
            .zip(steps.get(index + 1))
            .is_some_and(|(before, next)| {
                (step.amount - before.amount).signum() * (next.amount - step.amount).signum() > 0
            });
        if !passing {
            kept.push(*step);
        }
    }
    kept
}

pub(super) fn harmonic(note: &Note) -> Option<HarmonicKind> {
    if let Some(harmonic) = &note.gp_harmonic {
        return Some(match harmonic.kind {
            2 => HarmonicKind::Artificial,
            3 => HarmonicKind::Tapped,
            4 => HarmonicKind::Pinch,
            5 => HarmonicKind::Semi,
            _ => HarmonicKind::Natural,
        });
    }
    note.techniques
        .iter()
        .find(|technique| technique.kind == TechniqueKind::Harmonic)
        .map(|technique| match technique.params {
            TechniqueParams::Harmonic { natural: false } => HarmonicKind::Artificial,
            _ => HarmonicKind::Natural,
        })
}

/// A string's number in a circle.
fn circled(text: &str) -> String {
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|number| (1..=20).contains(number))
        .and_then(|number| char::from_u32(0x2460 + number - 1))
        .map_or_else(|| text.to_string(), String::from)
}

impl NoteMarks {
    pub(super) fn of(note: &Note) -> Self {
        let mut marks = NoteMarks {
            harmonic: harmonic(note),
            ghost: note.gp_ghost,
            ..NoteMarks::default()
        };
        if let Some(bend) = &note.gp_bend {
            marks.bend = without_passing(gp_steps(bend));
        }
        for technique in &note.techniques {
            match (technique.kind, &technique.params) {
                (TechniqueKind::Bend, TechniqueParams::Bend { value, .. })
                    if note.gp_bend.is_none() && *value != 0.0 =>
                {
                    let amount = (value * 2.0).round() as i32;
                    marks.bend = vec![
                        BendStep { at: 0.0, amount: 0 },
                        BendStep { at: 0.5, amount },
                    ];
                }
                (TechniqueKind::HammerOn | TechniqueKind::PullOff, _) => {
                    marks.join = Some(Join::Hammer);
                }
                (TechniqueKind::SlideUp, _) => marks.join = Some(Join::Shift),
                (TechniqueKind::SlideLegato, _) => marks.join = Some(Join::Legato),
                (TechniqueKind::Glissando, params) => {
                    marks.join = Some(match params {
                        TechniqueParams::Glissando { chromatic: false } => Join::Wavy,
                        _ => Join::Shift,
                    });
                }
                (TechniqueKind::SlideDown, _) => marks.slide_out = Some(false),
                (TechniqueKind::SlideOutUp, _) => marks.slide_out = Some(true),
                (TechniqueKind::SlideIntoAbove, _) => marks.slide_in = Some(true),
                (TechniqueKind::SlideIntoBelow, _) => marks.slide_in = Some(false),
                _ => {}
            }
        }
        for fingering in &note.fingerings {
            match fingering.kind {
                FingeringKind::Plain | FingeringKind::LeftHand => {
                    marks.left.push(fingering.text.clone());
                }
                FingeringKind::StringNumber => marks.left.push(circled(&fingering.text)),
                FingeringKind::RightHand => marks.right.push(fingering.text.clone()),
            }
        }
        if note.fingerings.is_empty() {
            marks.left.extend(note.left_finger.map(|finger| {
                let text = match finger {
                    Finger::Thumb => "T",
                    Finger::Index => "1",
                    Finger::Middle => "2",
                    Finger::Ring => "3",
                    Finger::Pinky => "4",
                    Finger::Open => "0",
                };
                text.to_string()
            }));
            marks
                .right
                .extend(note.right_finger.and_then(|finger| match finger {
                    Finger::Thumb => Some("p".to_string()),
                    Finger::Index => Some("i".to_string()),
                    Finger::Middle => Some("m".to_string()),
                    Finger::Ring => Some("a".to_string()),
                    Finger::Pinky => Some("c".to_string()),
                    Finger::Open => None,
                }));
        }
        marks
    }

    /// The marks of a GP3–5 grace note, joined to its main note by
    /// `transition` (1 a slide, 2 a bend, 3 a hammer-on).
    pub(super) fn of_grace(transition: i8) -> Self {
        NoteMarks {
            join: match transition {
                1 => Some(Join::Shift),
                2 | 3 => Some(Join::Hammer),
                _ => None,
            },
            ..NoteMarks::default()
        }
    }
}

fn slashes(speed: NoteValue) -> u8 {
    match speed {
        NoteValue::Eighth => 1,
        NoteValue::ThirtySecond => 3,
        _ => 2,
    }
}

impl BeatMarks {
    /// `flip`: the track numbers its strings from the lowest.
    pub(super) fn of(beat: &Beat, chords: ChordDisplay, flip: bool) -> Self {
        let mut marks = BeatMarks {
            fade_in: beat.gp_fade_in,
            pick_up: beat.gp_pick_stroke,
            whammy: beat
                .gp_tremolo_bar
                .as_ref()
                .map(gp_steps)
                .unwrap_or_default(),
            fermata: beat.fermata,
            hit: match beat.gp_slap_effect {
                Some(1) => Some("T"),
                Some(2) => Some("S"),
                Some(3) => Some("P"),
                _ => None,
            },
            // GP's strokes go by the hand: up is from the highest string.
            roll: beat.gp_stroke.map(|(_, up)| Roll::Brush(!up)),
            chord: planned_chord(beat, chords, flip),
            ..BeatMarks::default()
        };
        for note in &beat.notes {
            if let Some(ArpeggiateKind::Arpeggiate(direction)) = note.arpeggiate {
                marks.roll = Some(Roll::Arpeggio(
                    direction.map(|direction| direction == ArpeggiateDirection::Up),
                ));
            }
            for technique in &note.techniques {
                match (technique.kind, &technique.params) {
                    (TechniqueKind::TremoloPicking, params) => {
                        marks.tremolo = match params {
                            TechniqueParams::Tremolo { speed } => slashes(*speed),
                            _ => 2,
                        };
                    }
                    (TechniqueKind::UpBow, _) => marks.pick_up = Some(true),
                    (TechniqueKind::DownBow, _) => marks.pick_up = Some(false),
                    (TechniqueKind::Tapping, _) => marks.hit = Some("T"),
                    _ => {}
                }
            }
            for articulation in &note.articulations {
                if *articulation == Articulation::Fermata {
                    marks.fermata = true;
                } else if !marks.articulations.contains(articulation) {
                    marks.articulations.push(articulation.clone());
                }
            }
            let gp_ornament = note.gp_ornament.as_deref().and_then(|name| match name {
                "Turn" => Some(Ornament::Turn),
                "InvertedTurn" => Some(Ornament::InvertedTurn),
                "LowerMordent" => Some(Ornament::Mordent),
                "UpperMordent" => Some(Ornament::InvertedMordent { long: false }),
                _ => None,
            });
            for ornament in note.ornaments.iter().cloned().chain(gp_ornament) {
                match ornament {
                    Ornament::Tremolo(count) => marks.tremolo = count.min(5),
                    // Lines of their own.
                    Ornament::Trill | Ornament::WavyLine => {}
                    other if !marks.ornaments.contains(&other) => marks.ornaments.push(other),
                    _ => {}
                }
            }
        }
        let words = beat.events.iter().filter_map(|event| match event {
            BeatEvent::Words(words) => Some((words.text.as_str(), false)),
            _ => None,
        });
        let texts = beat
            .staff_texts
            .iter()
            .map(|text| (text.text.as_str(), text.below));
        for (text, below) in std::iter::once((beat.gp_text.as_str(), false))
            .chain(texts)
            .chain(words)
        {
            // One line each.
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if text.is_empty() {
                continue;
            }
            if below {
                marks.below.push(text);
            } else {
                marks.above.push(text);
            }
        }
        marks
    }
}

fn planned_chord(beat: &Beat, chords: ChordDisplay, flip: bool) -> Option<PlannedChord> {
    if chords == ChordDisplay::Off {
        return None;
    }
    let mut chord = if let Some(symbol) = &beat.chord {
        PlannedChord {
            name: symbol_name(symbol),
            diagram: symbol.frame.as_ref().and_then(frame_diagram),
        }
    } else {
        let chord = beat.gp_chord.as_ref()?;
        PlannedChord {
            name: chord.name.trim().to_string(),
            diagram: gp_diagram(chord, flip),
        }
    };
    if chords == ChordDisplay::Names {
        chord.diagram = None;
    }
    (!chord.name.is_empty() || chord.diagram.is_some()).then_some(chord)
}

fn pitch_name(pitch: &Pitch) -> String {
    let step = ["C", "D", "E", "F", "G", "A", "B"]
        .get(pitch.step.index() as usize)
        .copied()
        .unwrap_or_default();
    let accidental = match pitch.alter {
        i8::MIN..=-2 => "♭♭",
        -1 => "♭",
        0 => "",
        1 => "♯",
        _ => "♯♯",
    };
    format!("{step}{accidental}")
}

fn symbol_name(symbol: &ChordSymbol) -> String {
    let Some(root) = &symbol.root else {
        return "N.C.".to_string();
    };
    let mut name = format!("{}{}", pitch_name(root), symbol.kind.trim());
    for degree in &symbol.degrees {
        let kind = match degree.kind {
            DegreeKind::Add => "add",
            DegreeKind::Alter => "",
            DegreeKind::Subtract => "omit",
        };
        let alter = match degree.alter {
            alter if alter < 0.0 => "♭",
            alter if alter > 0.0 => "♯",
            _ => "",
        };
        name.push_str(&format!("({kind}{alter}{})", degree.value));
    }
    if let Some(bass) = &symbol.bass {
        name.push('/');
        name.push_str(&pitch_name(bass));
    }
    name
}

fn gp_diagram(chord: &GpChord, flip: bool) -> Option<Diagram> {
    let count = match usize::from(chord.length) {
        0 => chord.strings.len(),
        length => length.min(chord.strings.len()),
    };
    let mut frets: Vec<Option<u8>> = chord.strings[..count]
        .iter()
        .map(|fret| u8::try_from(*fret).ok())
        .collect();
    let place = |string: u8| {
        let index = usize::from(string.max(1)) - 1;
        if flip {
            index
        } else {
            (count.max(1) - 1).saturating_sub(index)
        }
    };
    if !flip {
        frets.reverse();
    }
    let barres = chord
        .barres
        .iter()
        .filter(|(fret, start, end)| *fret > 0 && start != end)
        .map(|(fret, start, end)| {
            let (start, end) = (place(*start), place(*end));
            (*fret, start.min(end), start.max(end))
        })
        .collect();
    let first = u8::try_from(chord.first_fret).unwrap_or(1);
    diagram(frets, first, barres)
}

fn frame_diagram(frame: &ChordFrame) -> Option<Diagram> {
    let count = usize::from(frame.strings);
    let mut frets = vec![None; count];
    let mut barres: Vec<(u8, usize, usize)> = Vec::new();
    for note in &frame.notes {
        let Some(place) = count.checked_sub(usize::from(note.string)) else {
            continue;
        };
        if let Some(slot) = frets.get_mut(place) {
            *slot = Some(note.fret);
        }
        match note.barre {
            Some(BarreKind::Start) => barres.push((note.fret, place, place)),
            Some(BarreKind::Stop) => {
                if let Some(barre) = barres.iter_mut().rev().find(|barre| barre.0 == note.fret) {
                    (barre.1, barre.2) = (barre.1.min(place), barre.2.max(place));
                }
            }
            None => {}
        }
    }
    diagram(frets, frame.first_fret.unwrap_or(1), barres)
}

/// How many frets a diagram shows at least.
const DIAGRAM_FRETS: u8 = 4;

/// `None` without a played string. The first fret is moved to show every
/// fretted string.
fn diagram(frets: Vec<Option<u8>>, first: u8, barres: Vec<(u8, usize, usize)>) -> Option<Diagram> {
    if frets.len() < 2 || frets.iter().all(Option::is_none) {
        return None;
    }
    let fretted = || frets.iter().flatten().copied().filter(|fret| *fret > 0);
    let lowest = fretted().min().unwrap_or(1);
    let highest = fretted().max().unwrap_or(1);
    let first = match first.max(1) {
        _ if highest <= DIAGRAM_FRETS => 1,
        first if first <= lowest => first,
        _ => lowest,
    };
    // Files let barres run over strings pressed elsewhere, or not played.
    let barres = barres
        .into_iter()
        .filter_map(|(fret, from, to)| {
            let pressed = |string: &usize| frets.get(*string) == Some(&Some(fret));
            let from = (from..=to).find(pressed)?;
            let to = (from..=to).rev().find(pressed)?;
            (from < to).then_some((fret, from, to))
        })
        .collect();
    Some(Diagram {
        frets,
        first,
        barres,
    })
}

/// Whether the track's strings are numbered from the lowest (Guitar Pro
/// 6–7), told by which numbering gives its notes their pitches; `false`
/// when nothing tells.
pub(super) fn strings_from_lowest(score: &Score, track: &Track) -> bool {
    let Some(InstrumentKind::Stringed { tuning, .. }) = score
        .instruments
        .get(usize::from(track.instrument.0))
        .map(|instrument| &instrument.kind)
    else {
        return false;
    };
    let open: Vec<i32> = tuning.iter().map(|pitch| pitch.midi()).collect();
    let (Some(first), Some(last)) = (open.first(), open.last()) else {
        return false;
    };
    let low_first = first < last;
    // Notes on the string the tuning lists there, and there from its end.
    let (mut listed, mut reversed) = (0_u32, 0_u32);
    let notes = track
        .measures
        .values()
        .flat_map(|data| data.voices.values())
        .flat_map(|voice| &voice.beats)
        .flat_map(|beat| &beat.notes);
    for note in notes {
        let (Some(string), Some(fret), Some(pitch)) = (note.string, note.fret, &note.pitch) else {
            continue;
        };
        let Some(index) = usize::from(string)
            .checked_sub(1)
            .filter(|index| *index < open.len())
        else {
            continue;
        };
        let midi = pitch.midi() - i32::from(fret);
        listed += u32::from(open[index] == midi);
        reversed += u32::from(open[open.len() - 1 - index] == midi);
    }
    match listed.cmp(&reversed) {
        std::cmp::Ordering::Greater => low_first,
        std::cmp::Ordering::Less => !low_first,
        std::cmp::Ordering::Equal => false,
    }
}

/// A note joined to the next one on its string.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Link {
    pub from: NoteRef,
    pub to: NoteRef,
    pub join: Join,
    /// The second note is higher.
    pub up: bool,
}

/// The joined notes of the drawn bars, in order.
pub(super) fn links(bars: &[PlannedBar], endings: &Endings) -> Vec<Link> {
    let mut links = Vec::new();
    for (bar, planned) in bars.iter().enumerate() {
        let BarContent::Voices(voices) = &planned.content else {
            continue;
        };
        for (voice_index, voice) in voices.iter().enumerate() {
            for (beat, content) in voice.beats.iter().enumerate() {
                let next = if beat + 1 < voice.beats.len() {
                    Some(PlanBeat {
                        bar,
                        voice: voice_index,
                        beat: beat + 1,
                    })
                } else {
                    first_beat(bars, bar + 1, voice.id)
                        .filter(|next| !endings.between(bar, next.bar))
                };
                let Some((next, notes)) = next
                    .and_then(|next| Some((next, &beat_of(bars, next)?.notes)))
                    .filter(|(_, notes)| !notes.is_empty())
                else {
                    continue;
                };
                for (note, planned) in content.notes.iter().enumerate() {
                    let Some(join) = planned.marks.join else {
                        continue;
                    };
                    let Some(target) = target_of(planned, note, notes) else {
                        continue;
                    };
                    links.push(Link {
                        from: NoteRef {
                            bar,
                            voice: voice_index,
                            beat,
                            note,
                        },
                        to: NoteRef {
                            bar: next.bar,
                            voice: next.voice,
                            beat: next.beat,
                            note: target,
                        },
                        join,
                        up: notes[target].midi >= planned.midi,
                    });
                }
            }
        }
    }
    links
}

/// The note a joined one goes to: on its string, else (no strings) the one
/// at its place in the chord.
fn target_of(from: &PlannedNote, index: usize, notes: &[PlannedNote]) -> Option<usize> {
    match from.string {
        Some(_) => notes.iter().position(|note| note.string == from.string),
        None => Some(index.min(notes.len() - 1)),
    }
}

fn first_beat(bars: &[PlannedBar], bar: usize, id: u8) -> Option<PlanBeat> {
    let BarContent::Voices(voices) = &bars.get(bar)?.content else {
        return None;
    };
    let voice = voices
        .iter()
        .position(|voice| voice.id == id && !voice.whole_rest)?;
    Some(PlanBeat {
        bar,
        voice,
        beat: 0,
    })
}

fn beat_of(bars: &[PlannedBar], at: PlanBeat) -> Option<&super::PlannedBeat> {
    let BarContent::Voices(voices) = &bars.get(at.bar)?.content else {
        return None;
    };
    voices.get(at.voice)?.beats.get(at.beat)
}

fn beat_at(note: NoteRef) -> PlanBeat {
    PlanBeat {
        bar: note.bar,
        voice: note.voice,
        beat: note.beat,
    }
}

/// Adds the slurs of hammer-ons, pull-offs and legato slides, one over
/// each run, but where a slur already covers it.
pub(super) fn add_slurs(links: &[Link], slurs: &mut Vec<PlannedSlur>) {
    let mut runs: Vec<(PlanBeat, PlanBeat)> = Vec::new();
    for link in links {
        if !matches!(link.join, Join::Hammer | Join::Legato) {
            continue;
        }
        let (from, to) = (beat_at(link.from), beat_at(link.to));
        if runs.contains(&(from, to)) {
            continue;
        }
        match runs
            .iter_mut()
            .rev()
            .find(|run| run.1 == from || run.1 == to)
        {
            Some(run) => run.1 = to,
            None => runs.push((from, to)),
        }
    }
    for (from, to) in runs {
        let covered = slurs.iter().any(|slur| {
            matches!((slur.start, slur.end), (SlurEnd::At(start), SlurEnd::At(end))
                if start.voice == from.voice && start <= from && end >= to)
        });
        if !covered {
            slurs.push(PlannedSlur {
                start: SlurEnd::At(from),
                end: SlurEnd::At(to),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_numbers_are_circled() {
        assert_eq!(circled("3"), "③");
        assert_eq!(circled("x"), "x");
        assert_eq!(circled("0"), "0");
    }

    #[test]
    fn diagrams_start_where_their_frets_are() -> Result<(), &'static str> {
        let open = diagram(vec![None, Some(3), Some(2), Some(0)], 1, Vec::new());
        assert_eq!(open.map(|open| open.first), Some(1));
        let barre =
            diagram(vec![Some(5), Some(7), Some(7), Some(6)], 1, Vec::new()).ok_or("no diagram")?;
        assert_eq!(barre.first, 1);
        let wrong = diagram(vec![Some(5), Some(7)], 9, Vec::new()).ok_or("no diagram")?;
        assert_eq!(wrong.first, 5);
        assert_eq!(diagram(vec![None, None], 1, Vec::new()), None);
        Ok(())
    }

    #[test]
    fn barres_go_over_the_strings_they_press() -> Result<(), &'static str> {
        let frets = vec![None, Some(3), Some(5), Some(3), Some(5), None];
        let barres = vec![(3, 0, 5), (5, 4, 5), (2, 0, 5)];
        let shown = diagram(frets, 3, barres).ok_or("no diagram")?;
        assert_eq!(shown.barres, [(3, 1, 3)]);
        Ok(())
    }

    #[test]
    fn chord_symbols_have_names_and_frames() -> Result<(), &'static str> {
        use guitarpro::model::optimized::metadata::{ChordDegree, FrameNote};
        use guitarpro::model::optimized::note::PitchStep;

        let pitch = |step, alter| Pitch {
            step,
            alter,
            octave: 4,
        };
        let degree = |value, alter, kind| ChordDegree { value, alter, kind };
        let note = |string, fret, barre| FrameNote {
            string,
            fret,
            fingering: None,
            barre,
        };
        let mut symbol = ChordSymbol {
            root: Some(pitch(PitchStep::B, -1)),
            kind: "7".to_string(),
            bass: Some(pitch(PitchStep::F, 1)),
            inversion: None,
            degrees: vec![
                degree(9, 0.0, DegreeKind::Add),
                degree(5, -1.0, DegreeKind::Alter),
                degree(3, 0.0, DegreeKind::Subtract),
            ],
            frame: Some(ChordFrame {
                strings: 4,
                frets: 4,
                first_fret: Some(1),
                notes: vec![
                    note(4, 1, Some(BarreKind::Start)),
                    note(3, 3, None),
                    note(1, 1, Some(BarreKind::Stop)),
                ],
            }),
        };
        assert_eq!(symbol_name(&symbol), "B♭7(add9)(♭5)(omit3)/F♯");
        let frame = symbol.frame.as_ref().and_then(frame_diagram);
        let frame = frame.ok_or("no diagram")?;
        assert_eq!(frame.frets, [Some(1), Some(3), None, Some(1)]);
        assert_eq!(frame.barres, [(1, 0, 3)]);
        symbol.root = None;
        assert_eq!(symbol_name(&symbol), "N.C.");
        Ok(())
    }

    #[test]
    fn runs_of_links_share_a_slur() {
        let note = |beat| NoteRef {
            bar: 0,
            voice: 0,
            beat,
            note: 0,
        };
        let link = |beat, join| Link {
            from: note(beat),
            to: note(beat + 1),
            join,
            up: true,
        };
        let mut slurs = Vec::new();
        let links = [
            link(0, Join::Hammer),
            link(1, Join::Legato),
            link(3, Join::Shift),
            link(5, Join::Hammer),
        ];
        add_slurs(&links, &mut slurs);
        let beats: Vec<_> = slurs.iter().map(|slur| (slur.start, slur.end)).collect();
        let at = |beat| SlurEnd::At(beat_at(note(beat)));
        assert_eq!(beats, [(at(0), at(2)), (at(5), at(6))]);
        // Already there: nothing more.
        add_slurs(&links, &mut slurs);
        assert_eq!(slurs.len(), 2);
    }
}
