//! What goes with the notes: articulations, techniques, fingerings and
//! texts on one beat; slurs, slides, ties and lines from beat to beat.

use std::collections::HashMap;

use super::syntax::quoted;
use super::voices::{Placed, Sound, Voice};
use crate::convert::loss::LossReport;
use crate::model::optimized::beat::{Beat, Dynamic};
use crate::model::optimized::effect::{BeatEvent, PedalKind};
use crate::model::optimized::note::{
    ArpeggiateDirection, ArpeggiateKind, Articulation, Finger, FingeringKind, GpBendEffect, Note,
    NoteValue, Notehead, Ornament, TechniqueKind, TechniqueParams,
};
use crate::model::optimized::spans::{BeatRef, hairpin_spans, octave_spans, slur_spans};
use crate::model::optimized::timeline::MeasureDef;
use crate::model::optimized::track::Track;

/// The detected chords' names, by the beat (the model's) they are over.
pub(super) type DetectedNames = HashMap<*const Beat, String>;

/// What's written around one beat.
#[derive(Clone, Debug, Default)]
pub(super) struct BeatMarks {
    /// Commands before it, those ending something first.
    pub ending: Vec<String>,
    pub before: Vec<String>,
    /// Per note: what's before its pitch, and after.
    pub heads: Vec<(String, String)>,
    /// `:32` after its length.
    pub tremolo: Option<u32>,
    pub after: Vec<String>,
    pub fermata: bool,
}

impl BeatMarks {
    fn say(&mut self, text: &str) {
        self.after.push(format!("^{}", quoted(text)));
    }

    fn say_small(&mut self, text: &str) {
        let text = quoted(text);
        self.after
            .push(format!("^\\markup \\small \\italic {text}"));
    }

    fn once(&mut self, mark: &str) {
        if !self.after.iter().any(|known| known == mark) {
            self.after.push(mark.to_string());
        }
    }
}

/// A voice's marks, beat by beat, and what ends after its last one.
#[derive(Debug, Default)]
pub(super) struct VoiceMarks {
    pub beats: Vec<BeatMarks>,
    pub tail: Vec<String>,
}

impl VoiceMarks {
    /// Where something ending with the beat at `index` is stopped: on the
    /// next beat, else after the voice.
    fn stop_after(&mut self, index: usize, command: &str) {
        match self.beats.get_mut(index + 1) {
            Some(next) => next.ending.push(command.to_string()),
            None => self.tail.push(command.to_string()),
        }
    }
}

/// LilyPond's dynamics; the others are spelled out.
const DYNAMICS: [&str; 20] = [
    "ppppp", "pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff", "fffff", "fp", "sf",
    "sff", "sfz", "sfp", "fz", "rfz", "n",
];

fn dynamic(dynamic: &Dynamic) -> String {
    let name = dynamic.name().trim();
    if DYNAMICS.contains(&name) {
        format!("\\{name}")
    } else if !name.is_empty() && name.chars().all(|letter| "fmprszn".contains(letter)) {
        format!("_\\markup \\dynamic {}", quoted(name))
    } else {
        format!("_\\markup \\italic {}", quoted(name))
    }
}

/// How far a bend goes, in quarters of a whole tone: "½", "full", "1½".
fn bend_amount(quarters: i32) -> String {
    let whole = quarters / 4;
    let part = ["", "¼", "½", "¾"]
        .get(usize::try_from(quarters % 4).unwrap_or(0))
        .copied()
        .unwrap_or_default();
    match (whole, part) {
        (1, "") => "full".to_string(),
        (0, part) => part.to_string(),
        (whole, part) => format!("{whole}{part}"),
    }
}

fn gp_bend(effect: &GpBendEffect) -> Option<String> {
    let first = effect.points.first().map(|point| i32::from(point.value))?;
    let last = effect.points.last().map(|point| i32::from(point.value))?;
    let most = effect.points.iter().map(|point| i32::from(point.value));
    let most = most.max().filter(|most| *most > 0)?;
    let start = if first == most { "pre-bend" } else { "bend" };
    let end = if last < most { ", release" } else { "" };
    Some(format!("{start} {}{end}", bend_amount(most)))
}

/// Everything on one beat, whatever is around it.
pub(super) fn beat_marks(
    placed: &Placed,
    detected: Option<&DetectedNames>,
    losses: &mut LossReport,
) -> BeatMarks {
    let beat = placed.beat;
    let mut marks = BeatMarks {
        fermata: beat.fermata,
        ..BeatMarks::default()
    };
    let name = match detected {
        Some(names) => names.get(&std::ptr::from_ref(beat)).cloned(),
        None => chord_name(beat),
    };
    if let Some(name) = name {
        let name = quoted(&name);
        marks.after.push(format!("^\\markup \\bold {name}"));
        let diagram = detected.is_none()
            && (beat
                .chord
                .as_ref()
                .is_some_and(|chord| chord.frame.is_some())
                || beat.gp_chord.is_some());
        losses.note_n("Chord diagram (name kept)", usize::from(diagram));
    }
    for head in &placed.heads {
        let texts = note_marks(head.note, head.string, head.sound, &mut marks, losses);
        marks.heads.push(texts);
    }
    let several = placed.heads.len() > 1;
    roll(beat, several, &mut marks, losses);
    match beat.gp_slap_effect {
        Some(1) => marks.say_small("T"),
        Some(2) => marks.say_small("S"),
        Some(3) => marks.say_small("P"),
        _ => {}
    }
    match beat.gp_pick_stroke {
        Some(true) => marks.once("\\upbow"),
        Some(false) => marks.once("\\downbow"),
        None => {}
    }
    if beat.gp_fade_in {
        marks.say_small("fade in");
    }
    if beat.gp_tremolo_bar.is_some() {
        marks.say_small("w/bar");
        losses.note("Whammy bar curve (text kept)");
    }
    losses.note_n("Cue note size", usize::from(beat.cue));
    texts(beat, &mut marks);
    events(beat, &mut marks, losses);
    marks
}

fn chord_name(beat: &Beat) -> Option<String> {
    let name = match &beat.chord {
        Some(symbol) => symbol.name(),
        None => beat.gp_chord.as_ref()?.name.trim().to_string(),
    };
    (!name.is_empty()).then_some(name)
}

fn texts(beat: &Beat, marks: &mut BeatMarks) {
    if !beat.gp_text.trim().is_empty() {
        marks.say(&beat.gp_text);
    }
    for text in &beat.staff_texts {
        if text.text.trim().is_empty() {
            continue;
        }
        if text.below {
            marks.after.push(format!("_{}", quoted(&text.text)));
        } else {
            marks.say(&text.text);
        }
    }
}

fn events(beat: &Beat, marks: &mut BeatMarks, losses: &mut LossReport) {
    for event in &beat.events {
        match event {
            BeatEvent::Words(words) if !words.text.trim().is_empty() => marks.say(&words.text),
            BeatEvent::Pedal(pedal) => marks.after.push(
                match pedal.kind {
                    PedalKind::Start => "\\sustainOn",
                    PedalKind::Stop => "\\sustainOff",
                    PedalKind::Change => "\\sustainOff\\sustainOn",
                    PedalKind::SostenutoStart => "\\sostenutoOn",
                }
                .to_string(),
            ),
            BeatEvent::Effect(_) => losses.note("Sound effect change"),
            BeatEvent::SpanLine(_) => losses.note("Bracket line"),
            BeatEvent::Swing(_) => losses.note("Swing feel"),
            BeatEvent::Scordatura(_) => losses.note("Retuning on the way"),
            // Written with the bars, or as lines.
            BeatEvent::Words(_)
            | BeatEvent::Tempo(_)
            | BeatEvent::Metronome(_)
            | BeatEvent::Rehearsal(_)
            | BeatEvent::Hairpin(_)
            | BeatEvent::OctaveShift(_) => {}
        }
    }
}

/// A rolled or brushed chord.
fn roll(beat: &Beat, several: bool, marks: &mut BeatMarks, losses: &mut LossReport) {
    // GP's strokes go by the hand: up is from the highest string.
    let mut direction = beat.gp_stroke.map(|(_, up)| Some(!up));
    let mut bracket = false;
    for note in &beat.notes {
        match note.arpeggiate {
            Some(ArpeggiateKind::Arpeggiate(way)) => {
                direction = Some(way.map(|way| way == ArpeggiateDirection::Up));
            }
            Some(ArpeggiateKind::NonArpeggiate) => bracket = true,
            None => {}
        }
    }
    if direction.is_none() && !bracket {
        return;
    }
    if !several {
        losses.note("Arpeggio on a single note");
        return;
    }
    let kind = match direction {
        Some(Some(true)) => "\\arpeggioArrowUp",
        Some(Some(false)) => "\\arpeggioArrowDown",
        Some(None) => "",
        None => "\\arpeggioBracket",
    };
    if !kind.is_empty() {
        marks.before.push(format!("\\once {kind}"));
    }
    marks.after.push("\\arpeggio".to_string());
}

/// Is it struck again and again: how many strokes on its stem.
fn tremolo(slashes: u8, value: NoteValue) -> u32 {
    let flags = value.denominator().max(4).ilog2() - 2;
    1 << (2 + u32::from(slashes.clamp(1, 5)) + flags).min(8)
}

/// What goes before the note's pitch and after it; the rest goes on its
/// beat.
fn note_marks(
    note: &Note,
    string: Option<u8>,
    sound: Sound,
    marks: &mut BeatMarks,
    losses: &mut LossReport,
) -> (String, String) {
    let mut before = String::new();
    let mut after = String::new();
    let drums = matches!(sound, Sound::Drum(_));
    if let Some(string) = string {
        after.push_str(&format!("\\{string}"));
    }
    if note.gp_ghost {
        before.push_str("\\parenthesize ");
    }
    let harmonic = harmonic(note);
    match note.notehead {
        _ if drums || harmonic.is_some() => {}
        Some(Notehead::X) => before.push_str("\\deadNote "),
        Some(Notehead::None) => before.push_str("\\tweak transparent ##t "),
        Some(head) => {
            if let Some(style) = head_style(head) {
                before.push_str(&format!("\\tweak style #'{style} "));
            }
        }
        None => {}
    }
    if let Some(label) = harmonic {
        after.push_str("\\harmonic");
        if !label.is_empty() {
            marks.say_small(label);
        }
    }
    fingers(note, string.is_some(), &mut after, marks, losses);
    techniques(note, marks, losses);
    for articulation in &note.articulations {
        articulate(articulation, marks, losses);
    }
    let gp_ornament = note.gp_ornament.as_deref().and_then(|name| match name {
        "Turn" => Some(Ornament::Turn),
        "InvertedTurn" => Some(Ornament::InvertedTurn),
        "LowerMordent" => Some(Ornament::Mordent),
        "UpperMordent" => Some(Ornament::InvertedMordent { long: false }),
        _ => None,
    });
    for ornament in note.ornaments.iter().chain(&gp_ornament) {
        match ornament {
            Ornament::Tremolo(slashes) => marks.tremolo = Some(u32::from(*slashes)),
            Ornament::Trill => marks.once("\\trill"),
            Ornament::Turn | Ornament::DelayedTurn | Ornament::VerticalTurn => {
                marks.once("\\turn");
            }
            Ornament::InvertedTurn
            | Ornament::DelayedInvertedTurn
            | Ornament::InvertedVerticalTurn => marks.once("\\reverseturn"),
            Ornament::Mordent => marks.once("\\mordent"),
            Ornament::InvertedMordent { long: false } => marks.once("\\prall"),
            Ornament::InvertedMordent { long: true } | Ornament::Shake => {
                marks.once("\\prallprall");
            }
            Ornament::Haydn => marks.once("\\haydnturn"),
            // Part of the trill's.
            Ornament::WavyLine => {}
            Ornament::Schleifer | Ornament::Other(_) => losses.note("Ornament"),
        }
    }
    (before, after)
}

fn head_style(head: Notehead) -> Option<&'static str> {
    Some(match head {
        Notehead::Normal | Notehead::X | Notehead::None => return None,
        Notehead::CircleX => "xcircle",
        Notehead::Diamond => "harmonic",
        Notehead::Square => "la",
        Notehead::Slash => "slash",
        Notehead::Triangle | Notehead::ArrowUp | Notehead::ArrowDown => "triangle",
    })
}

/// A harmonic, and the letters over it when it isn't a natural one.
fn harmonic(note: &Note) -> Option<&'static str> {
    if let Some(harmonic) = &note.gp_harmonic {
        return Some(match harmonic.kind {
            2 => "A.H.",
            3 => "T.H.",
            4 => "P.H.",
            5 => "S.H.",
            _ => "",
        });
    }
    let technique = note
        .techniques
        .iter()
        .find(|technique| technique.kind == TechniqueKind::Harmonic)?;
    Some(match technique.params {
        TechniqueParams::Harmonic { natural: false } => "A.H.",
        _ => "",
    })
}

fn fingers(
    note: &Note,
    on_string: bool,
    after: &mut String,
    marks: &mut BeatMarks,
    losses: &mut LossReport,
) {
    let mut left = |text: &str, marks: &mut BeatMarks| {
        let text = text.trim();
        if text.len() == 1 && text.chars().all(|digit| ('0'..='5').contains(&digit)) {
            after.push_str(&format!("-{text}"));
        } else if !text.is_empty() {
            marks
                .after
                .push(format!("^\\markup \\small {}", quoted(text)));
        }
    };
    for fingering in &note.fingerings {
        match fingering.kind {
            FingeringKind::Plain | FingeringKind::LeftHand => left(&fingering.text, marks),
            FingeringKind::RightHand => {
                let letter = fingering.text.trim();
                let place = ["p", "i", "m", "a", "c"]
                    .iter()
                    .position(|known| *known == letter);
                match place {
                    Some(place) => marks.after.push(right_hand(place + 1)),
                    None => losses.note("Right-hand fingering"),
                }
            }
            // The note's own string is written already.
            FingeringKind::StringNumber => {
                losses.note_n("String number", usize::from(!on_string));
            }
        }
    }
    if !note.fingerings.is_empty() {
        return;
    }
    if let Some(finger) = note.left_finger {
        let text = match finger {
            Finger::Thumb => "T",
            Finger::Index => "1",
            Finger::Middle => "2",
            Finger::Ring => "3",
            Finger::Pinky => "4",
            Finger::Open => "0",
        };
        left(text, marks);
    }
    let place = note.right_finger.and_then(|finger| match finger {
        Finger::Thumb => Some(1),
        Finger::Index => Some(2),
        Finger::Middle => Some(3),
        Finger::Ring => Some(4),
        Finger::Pinky => Some(5),
        Finger::Open => None,
    });
    if let Some(place) = place {
        marks.after.push(right_hand(place));
    }
}

fn right_hand(finger: usize) -> String {
    format!("\\rightHandFinger #{finger} ")
}

fn techniques(note: &Note, marks: &mut BeatMarks, losses: &mut LossReport) {
    if let Some(bend) = note.gp_bend.as_ref().and_then(gp_bend) {
        marks.say_small(&bend);
        losses.note("Bend curve (text kept)");
    }
    if note.gp_trill.is_some() {
        marks.once("\\trill");
    }
    for technique in &note.techniques {
        match (technique.kind, &technique.params) {
            (TechniqueKind::Bend, TechniqueParams::Bend { value, .. })
                if note.gp_bend.is_none() && *value > 0.0 =>
            {
                let amount = bend_amount((value * 2.0).round() as i32);
                marks.say_small(&format!("bend {amount}"));
                losses.note("Bend curve (text kept)");
            }
            (TechniqueKind::SlideDown, _) => marks.once("\\bendAfter #-3 "),
            (TechniqueKind::SlideOutUp, _) => marks.once("\\bendAfter #3 "),
            (TechniqueKind::SlideIntoAbove | TechniqueKind::SlideIntoBelow, _) => {
                losses.note("Slide into a note");
            }
            (TechniqueKind::Tapping, _) => marks.say_small("T"),
            (TechniqueKind::TremoloPicking, params) => {
                marks.tremolo = Some(match params {
                    TechniqueParams::Tremolo {
                        speed: NoteValue::Eighth,
                    } => 1,
                    TechniqueParams::Tremolo {
                        speed: NoteValue::ThirtySecond,
                    } => 3,
                    _ => 2,
                });
            }
            (TechniqueKind::OpenString, _) => marks.once("\\open"),
            (TechniqueKind::Stopped, _) => marks.once("\\stopped"),
            (TechniqueKind::SnapPizzicato, _) => marks.once("\\snappizzicato"),
            (TechniqueKind::UpBow, _) => marks.once("\\upbow"),
            (TechniqueKind::DownBow, _) => marks.once("\\downbow"),
            (TechniqueKind::Whammy, _) => losses.note("Whammy bar curve (text kept)"),
            (TechniqueKind::HarmonMute, _) => losses.note("Harmon mute"),
            (TechniqueKind::Fingernails, _) => losses.note("Fingernails"),
            // Lines, slurs and slides are written from beat to beat.
            _ => {}
        }
    }
}

fn articulate(articulation: &Articulation, marks: &mut BeatMarks, losses: &mut LossReport) {
    match articulation {
        Articulation::Staccato => marks.once("-."),
        Articulation::Accent => marks.once("->"),
        Articulation::Tenuto => marks.once("--"),
        Articulation::Marcato => marks.once("-^"),
        Articulation::Staccatissimo | Articulation::Spiccato => marks.once("-!"),
        Articulation::DetachedLegato => marks.once("-_"),
        Articulation::SoftAccent => marks.once("\\espressivo"),
        Articulation::Doit => marks.once("\\bendAfter #4 "),
        Articulation::Falloff => marks.once("\\bendAfter #-4 "),
        Articulation::Fermata => marks.fermata = true,
        Articulation::BreathMark | Articulation::Caesura => {
            if !marks.after.iter().any(|mark| mark.contains("\\breathe")) {
                marks.after.push(" \\breathe".to_string());
            }
        }
        Articulation::Scoop | Articulation::Plop => losses.note("Slide into a note"),
        Articulation::Stress | Articulation::Unstress | Articulation::Other(_) => {
            losses.note("Articulation");
        }
    }
}

/// How a note goes on to the next one.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Join {
    Hammer,
    Slide,
    LegatoSlide,
}

fn join(note: &Note) -> Option<Join> {
    note.techniques
        .iter()
        .find_map(|technique| match technique.kind {
            TechniqueKind::HammerOn | TechniqueKind::PullOff => Some(Join::Hammer),
            TechniqueKind::SlideUp | TechniqueKind::Glissando => Some(Join::Slide),
            TechniqueKind::SlideLegato => Some(Join::LegatoSlide),
            _ => None,
        })
}

/// Which slot each stretch gets, so that two in one slot never overlap
/// (one may start where another ends). `stretches` are sorted.
fn slots(stretches: &[(usize, usize)]) -> Vec<usize> {
    let mut ends: Vec<usize> = Vec::new();
    let mut slots = Vec::with_capacity(stretches.len());
    for (start, end) in stretches {
        let slot = ends.iter().position(|last| last <= start);
        let slot = slot.unwrap_or_else(|| {
            ends.push(0);
            ends.len() - 1
        });
        if let Some(last) = ends.get_mut(slot) {
            *last = *end;
        }
        slots.push(slot);
    }
    slots
}

/// The marks of every voice of a track.
pub(super) fn track_marks(
    track: &Track,
    timeline: &[MeasureDef],
    voices: &[Voice],
    detected: Option<&DetectedNames>,
    losses: &mut LossReport,
) -> Vec<VoiceMarks> {
    let mut marks: Vec<VoiceMarks> = voices
        .iter()
        .map(|voice| VoiceMarks {
            beats: voice
                .beats
                .iter()
                .map(|placed| beat_marks(placed, detected, losses))
                .collect(),
            tail: Vec::new(),
        })
        .collect();
    let places: HashMap<BeatRef, (usize, usize)> = voices
        .iter()
        .enumerate()
        .flat_map(|(voice, content)| {
            let beats = content.beats.iter().enumerate();
            beats.filter_map(move |(index, placed)| Some((placed.source?, (voice, index))))
        })
        .collect();
    let mut slurs: Vec<Vec<(usize, usize)>> = vec![Vec::new(); voices.len()];
    for span in slur_spans(track) {
        let start = places.get(&span.start).copied();
        let end = span.end.and_then(|end| places.get(&end).copied());
        match (start, end) {
            (Some((voice, start)), Some((other, end))) if voice == other && start < end => {
                slurs[voice].push((start, end));
            }
            _ => losses.note("Slur without two notes in one voice"),
        }
    }
    for ((voice, marks), slurs) in voices.iter().zip(&mut marks).zip(slurs) {
        joins(voice, marks, slurs);
        ties(voice, marks);
        lines(voice, marks, losses);
    }
    dynamics(voices, &mut marks);
    hairpins(track, voices, &places, &mut marks, losses);
    octaves(track, voices, &places, &mut marks);
    fermatas(timeline, voices, &mut marks);
    for (voice, marks) in voices.iter().zip(&mut marks) {
        for (placed, marks) in voice.beats.iter().zip(&mut marks.beats) {
            marks.tremolo = marks
                .tremolo
                .filter(|_| !placed.heads.is_empty())
                .map(|slashes| {
                    let slashes = u8::try_from(slashes).unwrap_or(u8::MAX);
                    tremolo(slashes, placed.beat.duration.base)
                });
        }
    }
    marks
}

/// The beat after the one at `index`, if it's a note right after it: in
/// the same bar or the next one.
fn next_notes<'voice, 'score>(
    voice: &'voice Voice<'score>,
    index: usize,
) -> Option<&'voice Placed<'score>> {
    let bar = voice.beats.get(index)?.bar;
    let next = voice.beats.get(index + 1)?;
    (next.bar <= bar + 1 && !next.heads.is_empty()).then_some(next)
}

/// The head of `next` a note goes on to: on its string, else (without
/// strings) the one at its place.
fn target(placed: &Placed, head: usize, next: &Placed) -> Option<usize> {
    match placed.heads.get(head)?.note.string {
        Some(string) => next
            .heads
            .iter()
            .position(|head| head.note.string == Some(string)),
        None => Some(head.min(next.heads.len().checked_sub(1)?)),
    }
}

/// Slides, and slurs: the file's, and those of hammer-ons, pull-offs and
/// legato slides that aren't under one.
fn joins(voice: &Voice, marks: &mut VoiceMarks, mut slurs: Vec<(usize, usize)>) {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (index, placed) in voice.beats.iter().enumerate() {
        let Some(next) = next_notes(voice, index) else {
            continue;
        };
        let mut slides: Vec<(usize, usize)> = Vec::new();
        let mut slurred = false;
        for (head, content) in placed.heads.iter().enumerate() {
            let Some(join) = join(content.note) else {
                continue;
            };
            let Some(target) = target(placed, head, next) else {
                continue;
            };
            slurred |= join != Join::Slide;
            if join != Join::Hammer {
                slides.push((head, target));
            }
        }
        if slurred {
            match runs.last_mut().filter(|run| run.1 == index) {
                Some(run) => run.1 = index + 1,
                None => runs.push((index, index + 1)),
            }
        }
        if let Some(beat) = marks.beats.get_mut(index).filter(|_| !slides.is_empty()) {
            if placed.heads.len() > 1 || next.heads.len() > 1 {
                let pairs: Vec<String> = slides
                    .iter()
                    .map(|(from, to)| format!("({from} . {to})"))
                    .collect();
                beat.before.push(format!(
                    "\\once \\set glissandoMap = #'({})",
                    pairs.join(" ")
                ));
            }
            beat.after.push("\\glissando".to_string());
        }
    }
    runs.retain(|run| !slurs.iter().any(|slur| slur.0 <= run.0 && slur.1 >= run.1));
    slurs.extend(runs);
    slurs.sort_unstable_by_key(|(start, end)| (*start, std::cmp::Reverse(*end)));
    slurs.dedup();
    let slots = slots(&slurs);
    // A slur ends before another starts on the same note.
    let name = |slot: usize| match slot {
        0 => String::new(),
        slot => format!("\\={slot}"),
    };
    for ((_, end), slot) in slurs.iter().zip(&slots) {
        if let Some(beat) = marks.beats.get_mut(*end) {
            beat.after.push(format!("{})", name(*slot)));
        }
    }
    for ((start, _), slot) in slurs.iter().zip(&slots) {
        if let Some(beat) = marks.beats.get_mut(*start) {
            beat.after.push(format!("{}(", name(*slot)));
        }
    }
}

/// Ties, open when the next note isn't the same one.
fn ties(voice: &Voice, marks: &mut VoiceMarks) {
    for (index, placed) in voice.beats.iter().enumerate() {
        for (head, content) in placed.heads.iter().enumerate() {
            if !content.note.tie.is_some_and(|tie| tie.starts_tie()) {
                continue;
            }
            let same = |next: &Placed| {
                next.heads
                    .iter()
                    .any(|other| match (content.sound, other.sound) {
                        (Sound::Pitch(pitch), Sound::Pitch(other)) => pitch.midi() == other.midi(),
                        (Sound::Drum(name), Sound::Drum(other)) => name == other,
                        _ => false,
                    })
            };
            // Right after it, as far as its bar tells.
            let follows = |next: &&Placed| {
                next.bar == placed.bar && next.at == placed.end() || next.at.is_zero()
            };
            let held = next_notes(voice, index).filter(follows).is_some_and(same);
            let tie = if held { "~" } else { "\\laissezVibrer" };
            if let Some((_, after)) = marks
                .beats
                .get_mut(index)
                .and_then(|beat| beat.heads.get_mut(head))
            {
                after.push_str(tie);
            }
        }
    }
}

/// The lines over beats played alike, by the word they start with.
const LINES: [(&str, TechniqueKind); 3] = [
    ("P.M.", TechniqueKind::HalfMuted),
    ("let ring", TechniqueKind::LetRing),
    ("vib.", TechniqueKind::Vibrato),
];

fn lines(voice: &Voice, marks: &mut VoiceMarks, losses: &mut LossReport) {
    let has = |placed: &Placed, kind: TechniqueKind| {
        kind == TechniqueKind::Vibrato && placed.beat.gp_vibrato
            || placed.heads.iter().any(|head| {
                let techniques = &head.note.techniques;
                techniques.iter().any(|technique| technique.kind == kind)
            })
    };
    let mut stretches: Vec<(usize, usize, &str)> = Vec::new();
    for (word, kind) in LINES {
        stretches.extend(runs(voice, |placed| has(placed, kind)).map(|run| (run.0, run.1, word)));
    }
    stretches
        .extend(runs(voice, |placed| placed.beat.gp_rasgueado).map(|run| (run.0, run.1, "rasg.")));
    stretches.sort_unstable();
    // LilyPond has one text line at a time in a voice.
    let mut busy = None;
    for (start, end, word) in stretches {
        let line = word != "vib." && start < end && busy.is_none_or(|last| last < start);
        let Some(beat) = marks.beats.get_mut(start) else {
            continue;
        };
        if !line {
            beat.say_small(word);
            let short = word != "vib." && start < end;
            losses.note_n("Line over notes (its word kept)", usize::from(short));
            continue;
        }
        busy = Some(end);
        beat.after.push(format!(
            "-\\tweak bound-details.left.text {} \\startTextSpan",
            quoted(&format!("{word} "))
        ));
        if let Some(beat) = marks.beats.get_mut(end) {
            beat.after.push("\\stopTextSpan".to_string());
        }
    }
}

/// The runs of beats that `are` something: the first one and the last.
fn runs<'voice>(
    voice: &'voice Voice,
    are: impl Fn(&Placed) -> bool + 'voice,
) -> impl Iterator<Item = (usize, usize)> + 'voice {
    let mut index = 0;
    std::iter::from_fn(move || {
        while voice.beats.get(index).is_some_and(|placed| !are(placed)) {
            index += 1;
        }
        let start = index;
        let mut bar = voice.beats.get(start)?.bar;
        while let Some(placed) = voice.beats.get(index) {
            if !are(placed) || placed.bar > bar + 1 {
                break;
            }
            bar = placed.bar;
            index += 1;
        }
        Some((start, index - 1))
    })
}

/// The dynamics as written, once where voices share them; a later voice's
/// first one not at all when it's the level in effect.
fn dynamics(voices: &[Voice], marks: &mut [VoiceMarks]) {
    let mut written: Vec<_> = voices
        .iter()
        .enumerate()
        .flat_map(|(voice, content)| {
            let beats = content.beats.iter().enumerate();
            beats.filter_map(move |(index, placed)| {
                let dynamic = placed.beat.dynamic.as_ref()?;
                Some(((placed.bar, placed.at, voice), index, dynamic))
            })
        })
        .collect();
    written.sort_by_key(|(time, ..)| *time);
    let mut heard = std::collections::HashSet::new();
    let mut shown: Option<(usize, super::length::Length, &Dynamic)> = None;
    for ((bar, at, voice), index, level) in written {
        let late = heard.insert(voice) && heard.len() > 1;
        let known = shown.is_some_and(|(last_bar, last_at, last)| {
            last == level && (late || (last_bar, last_at) == (bar, at))
        });
        if known {
            continue;
        }
        shown = Some((bar, at, level));
        if let Some(beat) = marks
            .get_mut(voice)
            .and_then(|marks| marks.beats.get_mut(index))
        {
            beat.after.push(dynamic(level));
        }
    }
}

fn hairpins(
    track: &Track,
    voices: &[Voice],
    places: &HashMap<BeatRef, (usize, usize)>,
    marks: &mut [VoiceMarks],
    losses: &mut LossReport,
) {
    let mut busy: HashMap<usize, usize> = HashMap::new();
    for span in hairpin_spans(track) {
        let start = places.get(&span.start).copied();
        let end = span.end.and_then(|end| places.get(&end).copied());
        let (Some((voice, start)), Some((other, end))) = (start, end) else {
            losses.note("Hairpin without an end");
            continue;
        };
        // Its end in the voice it starts in.
        let end = if voice == other {
            Some(end)
        } else {
            let time = voices[other]
                .beats
                .get(end)
                .map(|placed| (placed.bar, placed.at));
            voices[voice]
                .beats
                .iter()
                .rposition(|placed| Some((placed.bar, placed.at)) <= time)
        };
        let Some(end) = end.filter(|end| *end >= start) else {
            losses.note("Hairpin without an end");
            continue;
        };
        if busy.get(&voice).is_some_and(|last| *last >= start) {
            losses.note("Hairpin over another one");
            continue;
        }
        busy.insert(voice, end);
        let Some(marks) = marks.get_mut(voice) else {
            continue;
        };
        if let Some(beat) = marks.beats.get_mut(start) {
            let mark = match (span.kind.crescendo, span.kind.line) {
                (true, false) => "\\<",
                (false, false) => "\\>",
                (true, true) => "\\cresc",
                (false, true) => "\\dim",
            };
            beat.after.push(mark.to_string());
        }
        match marks.beats.get_mut(end + 1) {
            Some(next) => next.after.insert(0, "\\!".to_string()),
            None => marks.tail.push("<>\\!".to_string()),
        }
    }
}

/// Octave lines, one at a time: they're the staff's.
fn octaves(
    track: &Track,
    voices: &[Voice],
    places: &HashMap<BeatRef, (usize, usize)>,
    marks: &mut [VoiceMarks],
) {
    let time = |(voice, index): (usize, usize)| {
        let placed = voices.get(voice)?.beats.get(index)?;
        Some((placed.bar, placed.at))
    };
    let mut spans: Vec<_> = octave_spans(track)
        .into_iter()
        .filter_map(|span| {
            let start = *places.get(&span.start)?;
            let end = places.get(&span.end.unwrap_or(span.start)).copied();
            let end = end.filter(|end| end.0 == start.0 && end.1 >= start.1);
            let end = end.unwrap_or(start);
            Some((time(start)?, time(end)?, start, end, span.kind.octaves()))
        })
        .collect();
    spans.sort_by_key(|(start, ..)| *start);
    let mut busy = None;
    for (from, to, start, end, octaves) in spans {
        if busy.is_some_and(|last| last >= from) || octaves == 0 {
            continue;
        }
        busy = Some(to);
        let Some(marks) = marks.get_mut(start.0) else {
            continue;
        };
        if let Some(beat) = marks.beats.get_mut(start.1) {
            beat.before.push(format!("\\ottava #{octaves}"));
        }
        marks.stop_after(end.1, "\\ottava #0");
    }
}

/// Guitar Pro 6–7's fermatas: a bar's, at a time in quarters (`3/2`), on
/// the first voice's beat there.
fn fermatas(timeline: &[MeasureDef], voices: &[Voice], marks: &mut [VoiceMarks]) {
    for (bar, measure) in timeline.iter().enumerate() {
        for (_, offset) in &measure.gp_fermatas {
            let (number, unit) = offset.split_once('/').unwrap_or((offset, "1"));
            let (Ok(number), Ok(unit)) = (number.trim().parse(), unit.trim().parse::<u64>()) else {
                continue;
            };
            let time = super::length::Length::new(number, unit.max(1).saturating_mul(4));
            let found = voices.iter().enumerate().find_map(|(voice, content)| {
                let range = content.bars.get(bar)?.clone();
                let first = range.start;
                let beats = content.beats.get(range)?;
                let index = beats
                    .iter()
                    .position(|placed| placed.at <= time && time < placed.end())?;
                Some((voice, first + index))
            });
            if let Some(beat) =
                found.and_then(|(voice, index)| marks.get_mut(voice)?.beats.get_mut(index))
            {
                beat.fermata = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::optimized::note::GpBendPoint;

    fn bend(values: &[i8]) -> GpBendEffect {
        GpBendEffect {
            kind: 1,
            value: 0,
            points: values
                .iter()
                .map(|value| GpBendPoint {
                    position: 0,
                    value: *value,
                    vibrato: false,
                })
                .collect(),
        }
    }

    #[test]
    fn bends_in_words() {
        assert_eq!(gp_bend(&bend(&[0, 4])).as_deref(), Some("bend full"));
        assert_eq!(
            gp_bend(&bend(&[0, 6, 0])).as_deref(),
            Some("bend 1½, release")
        );
        assert_eq!(gp_bend(&bend(&[2, 2])).as_deref(), Some("pre-bend ½"));
        assert_eq!(gp_bend(&bend(&[0, 0])), None);
        assert_eq!(gp_bend(&bend(&[])), None);
        assert_eq!(bend_amount(8), "2");
    }

    #[test]
    fn dynamics_have_names_or_letters() {
        assert_eq!(dynamic(&Dynamic::MF), "\\mf");
        assert_eq!(dynamic(&Dynamic::SFFZ), "_\\markup \\dynamic \"sffz\"");
        assert_eq!(
            dynamic(&Dynamic::Other("loud".to_string())),
            "_\\markup \\italic \"loud\""
        );
    }

    #[test]
    fn overlapping_slurs_get_their_own_slot() {
        assert_eq!(slots(&[(0, 4), (1, 2), (2, 3), (4, 5)]), [0, 1, 1, 0]);
        assert_eq!(slots(&[]), Vec::<usize>::new());
    }

    #[test]
    fn strokes_add_to_the_flags() {
        assert_eq!(tremolo(3, NoteValue::Quarter), 32);
        assert_eq!(tremolo(2, NoteValue::Eighth), 32);
        assert_eq!(tremolo(1, NoteValue::Whole), 8);
        assert_eq!(tremolo(5, NoteValue::SixtyFourth), 256);
    }
}
