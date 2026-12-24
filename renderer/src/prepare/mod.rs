//! Model → what a track shows: per bar, the clef, key and time in effect,
//! the barlines, and every voice's beats with their grace notes, beam and
//! tuplet groups, the accidentals each note shows and its string and fret;
//! across bars, the ties, slurs and lines; which staves are drawn.

mod groups;
mod guitar;
mod spanners;
mod staves;
mod texts;
mod ties;

use std::collections::{BTreeMap, HashMap};

use guitarpro::model::optimized::LoadedScore;
use guitarpro::model::optimized::beat::{
    BeamKind, Beat, Dynamic, TupletMark, TupletNumberShown, Voice,
};
use guitarpro::model::optimized::display::DisplayHintKind;
use guitarpro::model::optimized::global::{InstrumentKind, MeasureIndex, Score};
use guitarpro::model::optimized::metadata::TimeSignature;
use guitarpro::model::optimized::note::{
    AccidentalDisplay, Note, NoteValue, Notehead, Pitch, PitchStep, StemDirection,
};
use guitarpro::model::optimized::spans::BeatRef;
use guitarpro::model::optimized::timeline::{BarlineStyle, JumpKind, MeasureDef};
use guitarpro::model::optimized::track::{
    Clef, MeasureData, MeasureRepeatKind, StaffDisplay, Track,
};

pub(crate) use groups::flag_count;
pub(crate) use guitar::{BeatMarks, BendStep, Diagram, Join, Link, NoteMarks, PlannedChord, Roll};
pub(crate) use spanners::{
    LineKind, LineMarks, PlanBeat, PlannedSlur, Position, SlurEnd, Spanners, Stretch,
};
pub(crate) use staves::TabPlan;
pub(crate) use texts::{Headings, Syllable, TempoMark};
pub(crate) use ties::{NoteRef, PlannedTie};

use crate::options::{ChordDisplay, RenderError, RenderOptions};

/// A track's staves, ready to lay out.
#[derive(Debug, PartialEq)]
pub(crate) struct StaffPlan {
    /// The track's index in the score.
    pub track: usize,
    pub bars: Vec<PlannedBar>,
    /// Ties between notes of `bars`, maybe in different bars.
    pub ties: Vec<PlannedTie>,
    /// Notes tied from before their volta ending: a stub on their left.
    pub tie_ins: Vec<NoteRef>,
    /// Slurs, lines, hairpins, dynamics and volta brackets over `bars`.
    pub spanners: Spanners,
    /// Notes joined to the next one: hammer-ons, pull-offs, slides.
    pub links: Vec<Link>,
    pub headings: Headings,
    /// The syllables under the staff, a row per verse.
    pub lyrics: Vec<Vec<Syllable>>,
    /// The standard staff is drawn.
    pub score: bool,
    /// The tab, when drawn (under the standard staff).
    pub tab: Option<TabPlan>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct PlannedBar {
    /// The bar's 0-based index in the score.
    pub index: u16,
    /// The clef in effect, and whether it changes at this bar.
    pub clef: Clef,
    pub clef_changed: bool,
    /// The key signature in effect (sharps > 0, flats < 0), and whether it
    /// changes at this bar.
    pub key_fifths: i8,
    pub key_changed: bool,
    /// The key before this bar's, whose sharps or flats a change cancels.
    pub previous_key: i8,
    /// The time signature in effect, and whether it changes at this bar.
    pub time: TimeSignature,
    pub time_changed: bool,
    pub content: BarContent,
    pub repeat_open: bool,
    pub repeat_close: bool,
    pub right_barline: BarlineStyle,
    /// The score's last bar: a plain right barline becomes a final one.
    pub last: bool,
    /// Ticks per quarter note in this bar's beat positions.
    pub quarter: u32,
    /// Its length in ticks, from the time signature.
    pub length: u32,
}

#[derive(Debug, PartialEq)]
pub(crate) enum BarContent {
    Voices(Vec<PlannedVoice>),
    /// No notes: a whole-bar rest.
    Rest,
    /// A measure-repeat sign.
    Repeat(MeasureRepeatKind),
}

#[derive(Debug, PartialEq)]
pub(crate) struct PlannedVoice {
    /// The voice's id in the model (ties go on within one id).
    pub id: u8,
    /// Its stems when the bar has several voices: up for the first, third…,
    /// down for the others. `None` alone in the bar.
    pub stem_up: Option<bool>,
    /// One rest or nothing: a whole-bar rest, the beats not drawn.
    pub whole_rest: bool,
    pub beats: Vec<PlannedBeat>,
    /// Beats beamed together, by index: two or more each, or one whose
    /// beam crosses a barline.
    pub beams: Vec<Vec<usize>>,
    /// Its first beam group goes on from the same voice's last in the bar
    /// before, and its last into the next bar's first (both bars agree).
    pub beam_from_previous: bool,
    pub beam_to_next: bool,
    pub tuplets: Vec<PlannedTuplet>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct PlannedTuplet {
    /// Its own ratio (3:2 for a triplet; 5:4 inside a 3:2, not 15:8).
    pub actual: u8,
    pub normal: u8,
    /// Its beats, by index, in order.
    pub beats: Vec<usize>,
    /// How many tuplets hold it (0: none); the deepest are drawn nearest
    /// the notes.
    pub depth: u8,
    /// A bracket or not, as the file says; `None`: unless its beats are
    /// beamed together, alone.
    pub bracket: Option<bool>,
    pub number: TupletNumberShown,
}

#[derive(Debug, PartialEq)]
pub(crate) struct PlannedBeat {
    /// Its index in the model's voice.
    pub source: usize,
    /// Where it starts, in ticks from the bar's start.
    pub onset: u32,
    /// How long it plays, in ticks (tuplets scaled).
    pub ticks: u32,
    /// Its written length in ticks (dots, no tuplet).
    pub written: u32,
    pub value: NoteValue,
    pub dots: u8,
    /// `(actual, normal)` of its tuplet.
    pub tuplet: Option<(u8, u8)>,
    /// Its notes from the lowest; empty for a rest.
    pub notes: Vec<PlannedNote>,
    pub stem: Option<StemDirection>,
    /// The file's level-1 beam mark.
    pub beam: Option<BeamKind>,
    /// The file's tuplet starts and stops on it.
    pub tuplet_marks: Vec<TupletMark>,
    /// Grace notes before (or after) it, in order.
    pub graces: Vec<PlannedGrace>,
    /// A new dynamic level at it.
    pub dynamic: Option<Dynamic>,
    /// Its let ring, palm mute, vibrato and trill marks.
    pub marks: LineMarks,
    /// Its strokes, articulations, chord and words.
    pub extras: BeatMarks,
}

/// A grace chord.
#[derive(Debug, PartialEq)]
pub(crate) struct PlannedGrace {
    pub notes: Vec<PlannedNote>,
    pub value: NoteValue,
    /// Slashed (acciaccatura).
    pub slash: bool,
    /// After the beat instead of before.
    pub after: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) struct PlannedNote {
    /// Diatonic number: octave × 7 + step (C4 = 28).
    pub line: i32,
    pub accidental: Option<ShownAccidental>,
    pub head: Notehead,
    /// Its MIDI pitch, to match ties.
    pub midi: i32,
    /// Tied to the next note / from the one before.
    pub tie_start: bool,
    pub tie_end: bool,
    /// Its string (1 = the highest) and fret on the tab.
    pub string: Option<u8>,
    pub fret: Option<u8>,
    pub marks: NoteMarks,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct ShownAccidental {
    /// −2 (double flat) … +2 (double sharp); 0 is a natural.
    pub alter: i8,
    pub parentheses: bool,
    pub brackets: bool,
}

const DEFAULT_TIME: TimeSignature = TimeSignature {
    numerator: 4,
    denominator: 4,
};

/// Ticks per quarter when a bar doesn't say.
const DEFAULT_QUARTER: u32 = 960;

/// Steps sharpened by a key, in order (F C G D A E B), as step indices.
pub(crate) const SHARP_ORDER: [i32; 7] = [3, 0, 4, 1, 5, 2, 6];
/// Steps flattened by a key, in order (B E A D G C F).
pub(crate) const FLAT_ORDER: [i32; 7] = [6, 2, 5, 1, 4, 0, 3];

/// The alteration a key gives a step (0 = C … 6 = B).
pub(crate) fn key_alter(fifths: i8, step: i32) -> i8 {
    let count = usize::from(fifths.unsigned_abs()).min(7);
    if fifths > 0 && SHARP_ORDER[..count].contains(&step) {
        1
    } else if fifths < 0 && FLAT_ORDER[..count].contains(&step) {
        -1
    } else {
        0
    }
}

/// The shown tracks' indices: the options' in order, each once; the first
/// track when they name none.
pub(crate) fn shown_tracks(
    score: &Score,
    options: &RenderOptions,
) -> Result<Vec<usize>, RenderError> {
    let mut tracks: Vec<usize> = Vec::new();
    for index in &options.tracks {
        if *index >= score.tracks.len() {
            return Err(RenderError::NoTrack {
                index: *index,
                count: score.tracks.len(),
            });
        }
        if !tracks.contains(index) {
            tracks.push(*index);
        }
    }
    if tracks.is_empty() {
        if score.tracks.is_empty() {
            return Err(RenderError::NoTrack { index: 0, count: 0 });
        }
        tracks.push(0);
    }
    Ok(tracks)
}

/// Where a break hint starts a new system or page.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum BreakKind {
    System,
    Page,
}

/// The layout file's system and page breaks, by position in the drawn bars
/// (a break before the first one is left out): score-wide hints, and
/// those of a shown track. A page break wins over a system break.
pub(crate) fn break_hints(
    loaded: &LoadedScore,
    tracks: &[usize],
    bars: &[PlannedBar],
) -> BTreeMap<usize, BreakKind> {
    let mut breaks = BTreeMap::new();
    let Some(layout) = &loaded.layout else {
        return breaks;
    };
    let positions: HashMap<u16, usize> = bars
        .iter()
        .enumerate()
        .map(|(position, bar)| (bar.index, position))
        .collect();
    for hint in &layout.hints {
        let kind = match hint.kind {
            DisplayHintKind::SystemBreak => BreakKind::System,
            DisplayHintKind::PageBreak => BreakKind::Page,
            _ => continue,
        };
        if hint
            .track_id
            .is_some_and(|track| !tracks.contains(&usize::from(track.0)))
        {
            continue;
        }
        let Some(position) = positions
            .get(&hint.measure_index.0)
            .copied()
            .filter(|position| *position > 0)
        else {
            continue;
        };
        let slot = breaks.entry(position).or_insert(kind);
        if kind == BreakKind::Page {
            *slot = BreakKind::Page;
        }
    }
    breaks
}

/// The plan for one track and the bars in `options`.
pub(crate) fn plan_staff(
    score: &Score,
    track_index: usize,
    options: &RenderOptions,
) -> Result<StaffPlan, RenderError> {
    let track = score.tracks.get(track_index).ok_or(RenderError::NoTrack {
        index: track_index,
        count: score.tracks.len(),
    })?;
    let bar_total = score.timeline.len();
    let first = usize::from(options.first_bar);
    if first >= bar_total {
        return Err(RenderError::NoBar {
            first: options.first_bar,
            count: bar_total,
        });
    }
    let end = options.bar_count.map_or(bar_total, |count| {
        (first + usize::from(count)).min(bar_total)
    });

    let octaves = spanners::octave_shifts(track, |measure| quarter_of(&score.timeline, measure));
    let rule = clef_rule(score, track_index, track);
    let mut clef = rule.apply(staff_clef(score, track));
    let mut key_fifths = 0;
    let mut time = DEFAULT_TIME;
    let mut gp_beams: Option<[u8; 4]> = None;
    let flip = guitar::strings_from_lowest(score, track);
    let look = Look {
        strings: flip.then(|| staves::string_count(score, track)),
        chords: options.chords,
    };
    let mut bars = Vec::with_capacity(end - first);
    for (position, measure) in score.timeline.iter().enumerate().take(end) {
        let data = track.measures.get(&measure.index);
        let clef_changed = data
            .and_then(|data| data.clef)
            .map(|new| rule.apply(new))
            .is_some_and(|new| std::mem::replace(&mut clef, new) != new);
        let previous_key = key_fifths;
        let key_changed = measure
            .key_signature
            .map(|key| key.fifths())
            .is_some_and(|new| std::mem::replace(&mut key_fifths, new) != new);
        if measure.time_signature.is_some() {
            gp_beams = measure.gp_beams;
        }
        let time_changed = measure
            .time_signature
            .is_some_and(|new| std::mem::replace(&mut time, new) != new);
        if position < first {
            continue;
        }
        let quarter = measure_quarter(measure);
        let length = quarter * 4 * u32::from(time.numerator) / u32::from(time.denominator.max(1));
        let bounds = groups::meter_bounds(time, gp_beams, quarter, length);
        let flats = key_fifths < 0;
        bars.push(PlannedBar {
            index: measure.index.0,
            clef,
            clef_changed: clef_changed && position > first,
            key_fifths,
            key_changed: key_changed && position > first,
            previous_key,
            time,
            time_changed: time_changed || position == first,
            content: bar_content(
                data,
                key_fifths,
                quarter,
                &bounds,
                flats,
                look,
                &|voice, beat| {
                    let at = BeatRef {
                        measure: measure.index,
                        voice,
                        beat,
                    };
                    octaves.get(&at).copied().unwrap_or(0)
                },
            ),
            repeat_open: measure.has_navigation(JumpKind::RepeatOpen),
            repeat_close: measure.has_navigation(JumpKind::RepeatClose),
            right_barline: right_barline(measure, data),
            last: position + 1 == bar_total,
            quarter,
            length,
        });
    }
    add_fermatas(&score.timeline[first..end], &mut bars);
    groups::link_beams(&mut bars);
    let endings = spanners::Endings::new(&score.timeline, &bars, first);
    let mut ties = ties::match_ties(&bars);
    let tie_ins = spanners::open_ties(&bars, &mut ties, &endings);
    let mut spanners = spanners::plan(track, &score.timeline, &bars, first, &endings);
    let links = guitar::links(&bars, &endings);
    guitar::add_slurs(&links, &mut spanners.slurs);
    let (shows_score, tab) = staves::shown_staves(score, track_index, track, options);
    Ok(StaffPlan {
        track: track_index,
        bars,
        ties,
        tie_ins,
        spanners,
        links,
        headings: texts::headings(score, first, end - first),
        lyrics: texts::lyrics(score, track_index, first, end - first),
        score: shows_score,
        tab,
    })
}

/// How a track's beats are read.
#[derive(Copy, Clone)]
struct Look {
    /// The string count, when the strings are numbered from the lowest.
    strings: Option<u8>,
    chords: ChordDisplay,
}

impl Look {
    /// Numbers the notes' strings from the highest.
    fn turn(self, mut pitches: Vec<RawPitch>) -> Vec<RawPitch> {
        if let Some(count) = self.strings {
            for raw in &mut pitches {
                raw.string = raw
                    .string
                    .map(|string| match (count + 1).checked_sub(string) {
                        Some(turned) if turned > 0 => turned,
                        _ => string,
                    });
            }
        }
        pitches
    }
}

/// Puts Guitar Pro 6–7's fermatas (a bar's, at a time in quarters such as
/// `3/2`) on the first voice's beat there.
fn add_fermatas(measures: &[MeasureDef], bars: &mut [PlannedBar]) {
    for (measure, bar) in measures.iter().zip(bars) {
        let BarContent::Voices(voices) = &mut bar.content else {
            continue;
        };
        for (_, offset) in &measure.gp_fermatas {
            let (number, unit) = offset.split_once('/').unwrap_or((offset, "1"));
            let (Ok(number), Ok(unit)) = (number.trim().parse::<u32>(), unit.trim().parse::<u32>())
            else {
                continue;
            };
            let tick = number * bar.quarter / unit.max(1);
            let beat = voices
                .iter_mut()
                .flat_map(|voice| &mut voice.beats)
                .find(|beat| beat.onset <= tick && tick < beat.onset + beat.ticks);
            if let Some(beat) = beat {
                beat.extras.fermata = true;
            }
        }
    }
}

/// Ticks per quarter note in a measure's beat positions.
fn measure_quarter(measure: &MeasureDef) -> u32 {
    match u32::from(measure.tick_resolution) {
        0 => DEFAULT_QUARTER,
        resolution => resolution,
    }
}

/// [`measure_quarter`] by index.
fn quarter_of(timeline: &[MeasureDef], measure: MeasureIndex) -> u32 {
    timeline
        .get(usize::from(measure.0))
        .map_or(DEFAULT_QUARTER, measure_quarter)
}

/// The clef of the track's first standard staff, else of its first staff.
fn staff_clef(score: &Score, track: &Track) -> Clef {
    let defs: Vec<_> = track
        .staves
        .iter()
        .filter_map(|staff| score.staves.get(usize::from(staff.0)))
        .collect();
    defs.iter()
        .find(|staff| staff.display != StaffDisplay::Tab && staff.clef != Clef::Tab)
        .or(defs.first())
        .map_or(Clef::Treble, |staff| staff.clef)
}

/// The MIDI pitch of a fretted instrument's lowest string.
fn lowest_string(score: &Score, track: &Track) -> Option<i32> {
    score
        .instruments
        .get(usize::from(track.instrument.0))
        .and_then(|instrument| match &instrument.kind {
            InstrumentKind::Stringed { tuning, .. } => {
                tuning.iter().map(|pitch| pitch.midi()).min()
            }
            _ => None,
        })
}

/// How a track's clefs are shown.
#[derive(Copy, Clone, Debug, PartialEq)]
enum ClefRule {
    /// As the file gives them.
    AsGiven,
    /// With the track's own octave transposition (GP6–7: −1 for guitars
    /// and basses, written an octave above their sound).
    Octaves(i8),
    /// A fretted instrument in a plain clef, by its lowest string (see
    /// [`shown_clef`]).
    Fretted(i32),
}

impl ClefRule {
    fn apply(self, clef: Clef) -> Clef {
        match self {
            ClefRule::AsGiven => clef,
            ClefRule::Octaves(octaves) => with_octaves(clef, octaves),
            ClefRule::Fretted(lowest) => shown_clef(clef, Some(lowest)),
        }
    }
}

/// MIDI programs of guitars and basses.
const FRETTED_PROGRAMS: std::ops::RangeInclusive<u8> = 24..=39;

/// GP6–7 tracks (clefs on their bars, a GP octave transposition) take
/// their octave transposition; GP3–5 tracks (no clefs) the fretted rule
/// for guitar and bass sounds only, as every GP track has strings; other
/// formats' stringed instruments the fretted rule.
fn clef_rule(score: &Score, track_index: usize, track: &Track) -> ClefRule {
    let key = format!("gp.track.{track_index}.transpose_octave");
    let gp_octaves = score
        .metadata
        .identification
        .as_ref()
        .and_then(|identification| {
            identification
                .miscellaneous
                .iter()
                .find(|(name, _)| *name == key)
        })
        .map(|(_, value)| value.parse::<i8>().unwrap_or(0));
    let clefs_given = track
        .measures
        .values()
        .next()
        .is_some_and(|data| data.clef.is_some());
    let fretted_sound = score
        .instruments
        .get(usize::from(track.instrument.0))
        .is_some_and(|instrument| FRETTED_PROGRAMS.contains(&instrument.midi_program));
    match (gp_octaves, lowest_string(score, track)) {
        (Some(octaves), _) if clefs_given => ClefRule::Octaves(octaves),
        (Some(_), Some(lowest)) if fretted_sound => ClefRule::Fretted(lowest),
        (None, Some(lowest)) => ClefRule::Fretted(lowest),
        _ => ClefRule::AsGiven,
    }
}

/// A treble or bass clef moved by `octaves` (as far as 15ma / 15mb); a tab
/// clef reads as treble, the others stay.
fn with_octaves(clef: Clef, octaves: i8) -> Clef {
    let bass = matches!(
        clef,
        Clef::Bass | Clef::Bass8vb | Clef::Bass8va | Clef::Bass15mb | Clef::Bass15ma
    );
    let treble = matches!(
        clef,
        Clef::Treble
            | Clef::Treble8vb
            | Clef::Treble8va
            | Clef::Treble15mb
            | Clef::Treble15ma
            | Clef::Tab
    );
    if !bass && !treble {
        return clef;
    }
    match (bass, (clef.octave_change() + octaves).clamp(-2, 2)) {
        (true, -2) => Clef::Bass15mb,
        (true, -1) => Clef::Bass8vb,
        (true, 0) => Clef::Bass,
        (true, 1) => Clef::Bass8va,
        (true, _) => Clef::Bass15ma,
        (false, -2) => Clef::Treble15mb,
        (false, -1) => Clef::Treble8vb,
        (false, 0) => Clef::Treble,
        (false, 1) => Clef::Treble8va,
        (false, _) => Clef::Treble15ma,
    }
}

/// A fretted instrument in a plain treble or bass clef (as Guitar Pro
/// files give) is shown the way its music is written, an octave above its
/// sound: a guitar's lowest string is below C3, a bass guitar's below C2.
fn shown_clef(clef: Clef, lowest_string: Option<i32>) -> Clef {
    match (clef, lowest_string) {
        (Clef::Tab, Some(lowest)) | (Clef::Treble | Clef::Bass, Some(lowest)) if lowest < 36 => {
            Clef::Bass8vb
        }
        (Clef::Tab, Some(lowest)) | (Clef::Treble, Some(lowest)) if lowest < 48 => Clef::Treble8vb,
        (Clef::Tab, _) => Clef::Treble,
        _ => clef,
    }
}

fn right_barline(measure: &MeasureDef, data: Option<&MeasureData>) -> BarlineStyle {
    data.and_then(|data| data.barline_right.as_ref())
        .or(measure.barline_right.as_ref())
        .map_or(BarlineStyle::Regular, |barline| barline.style)
}

/// A pitch to show, before its accidental is decided.
struct RawPitch {
    pitch: Pitch,
    /// Octaves it sounds above where it's written (under an octave line).
    octaves: i8,
    display: Option<AccidentalDisplay>,
    head: Notehead,
    tie_start: bool,
    tie_end: bool,
    string: Option<u8>,
    fret: Option<u8>,
    marks: NoteMarks,
}

struct RawGrace {
    pitches: Vec<RawPitch>,
    value: NoteValue,
    slash: bool,
    after: bool,
}

/// A beat to show: its notes and grace notes before accidentals.
struct RawBeat<'a> {
    beat: &'a Beat,
    source: usize,
    onset: u32,
    pitches: Vec<RawPitch>,
    graces: Vec<RawGrace>,
}

/// Every shown voice's beats, with their accidentals.
fn bar_content(
    data: Option<&MeasureData>,
    key_fifths: i8,
    quarter: u32,
    bounds: &[u32],
    flats: bool,
    look: Look,
    octaves: &dyn Fn(u8, usize) -> i8,
) -> BarContent {
    let Some(data) = data else {
        return BarContent::Rest;
    };
    if let Some(repeat) = &data.repeat {
        return BarContent::Repeat(repeat.kind);
    }
    let mut ids: Vec<u8> = data
        .voices
        .iter()
        .filter(|(_, voice)| voice.beats.iter().any(|beat| !beat.gp_empty))
        .map(|(id, _)| *id)
        .collect();
    ids.sort_unstable();
    let raw: Vec<(u8, Vec<RawBeat>)> = ids
        .iter()
        .filter_map(|id| {
            data.voices.get(id).map(|voice| {
                (
                    *id,
                    raw_beats(voice, quarter, flats, look, &|beat| octaves(*id, beat)),
                )
            })
        })
        .collect();
    let whole_rest =
        |beats: &[RawBeat]| beats.len() <= 1 && beats.iter().all(|raw| raw.pitches.is_empty());
    if raw.iter().all(|(_, beats)| whole_rest(beats)) {
        return BarContent::Rest;
    }

    let several = raw.len() > 1;
    let mut voices: Vec<PlannedVoice> = raw
        .iter()
        .enumerate()
        .map(|(position, (id, beats))| PlannedVoice {
            id: *id,
            stem_up: several.then_some(position % 2 == 0),
            whole_rest: whole_rest(beats),
            beats: beats
                .iter()
                .map(|raw| empty_beat(raw, quarter, look))
                .collect(),
            beams: Vec::new(),
            beam_from_previous: false,
            beam_to_next: false,
            tuplets: Vec::new(),
        })
        .collect();

    // Accidentals hold for the rest of the bar on their line, in every
    // voice: decide them in time order (grace notes before their beat).
    let mut order: Vec<(u32, u8, usize, usize, usize)> = Vec::new();
    for (voice, (_, beats)) in raw.iter().enumerate() {
        for (beat, raw_beat) in beats.iter().enumerate() {
            for (grace, raw_grace) in raw_beat.graces.iter().enumerate() {
                let rank = if raw_grace.after { 2 } else { 0 };
                order.push((raw_beat.onset, rank, voice, beat, grace));
            }
            order.push((raw_beat.onset, 1, voice, beat, 0));
        }
    }
    order.sort_unstable();
    let mut alters: HashMap<i32, i8> = HashMap::new();
    for (_, rank, voice, beat, grace) in order {
        let raw_beat = &raw[voice].1[beat];
        let planned = &mut voices[voice].beats[beat];
        if rank == 1 {
            planned.notes = plan_notes(&raw_beat.pitches, key_fifths, &mut alters);
        } else if let (Some(raw_grace), Some(planned_grace)) =
            (raw_beat.graces.get(grace), planned.graces.get_mut(grace))
        {
            planned_grace.notes = plan_notes(&raw_grace.pitches, key_fifths, &mut alters);
        }
    }

    for voice in &mut voices {
        let beams = groups::beam_groups(&voice.beats, bounds);
        voice.beams = beams.groups;
        voice.beam_from_previous = beams.from_previous;
        voice.beam_to_next = beams.to_next;
        voice.tuplets = groups::tuplet_groups(&voice.beats);
    }
    BarContent::Voices(voices)
}

/// A planned beat without its notes yet (grace chords without theirs).
fn empty_beat(raw: &RawBeat, quarter: u32, look: Look) -> PlannedBeat {
    let duration = &raw.beat.duration;
    PlannedBeat {
        source: raw.source,
        onset: raw.onset,
        ticks: duration.ticks(quarter),
        written: duration.written_ticks(quarter),
        value: duration.base,
        dots: duration.dots,
        tuplet: duration
            .tuplet
            .filter(|tuplet| tuplet.actual > 0 && tuplet.actual != tuplet.normal)
            .map(|tuplet| (tuplet.actual, tuplet.normal)),
        notes: Vec::new(),
        stem: raw.beat.notes.iter().find_map(|note| note.stem),
        beam: raw
            .beat
            .beams
            .iter()
            .find(|beam| beam.level == 1)
            .map(|beam| beam.kind),
        tuplet_marks: raw.beat.tuplet_marks.clone(),
        graces: raw
            .graces
            .iter()
            .map(|grace| PlannedGrace {
                notes: Vec::new(),
                value: grace.value,
                slash: grace.slash,
                after: grace.after,
            })
            .collect(),
        dynamic: raw.beat.dynamic.clone(),
        marks: LineMarks::of(raw.beat),
        extras: BeatMarks::of(raw.beat, look.chords, look.strings.is_some()),
    }
}

/// A voice's shown beats: empty filler beats left out, GP6–7 grace beats
/// turned into grace notes of the beat after them.
fn raw_beats<'a>(
    voice: &'a Voice,
    quarter: u32,
    flats: bool,
    look: Look,
    octaves: &dyn Fn(usize) -> i8,
) -> Vec<RawBeat<'a>> {
    let starts = voice.beat_starts(quarter);
    let mut beats: Vec<RawBeat> = Vec::new();
    let mut pending: Vec<RawGrace> = Vec::new();
    for (source, (beat, onset)) in voice.beats.iter().zip(starts).enumerate() {
        if beat.gp_empty {
            continue;
        }
        if beat.is_grace_beat() {
            pending.push(RawGrace {
                pitches: written_at(look.turn(beat_pitches(beat, false)), octaves(source)),
                value: beat.duration.base,
                slash: beat
                    .notes
                    .iter()
                    .filter_map(|note| note.gp_grace.as_ref())
                    .all(|grace| !grace.is_on_beat),
                after: false,
            });
            continue;
        }
        let mut graces = std::mem::take(&mut pending);
        let own = model_graces(beat)
            .into_iter()
            .chain(fret_grace(beat, flats));
        graces.extend(own.map(|grace| RawGrace {
            pitches: written_at(look.turn(grace.pitches), octaves(source)),
            ..grace
        }));
        beats.push(RawBeat {
            beat,
            source,
            onset,
            pitches: if beat.is_staff_rest() {
                Vec::new()
            } else {
                written_at(look.turn(beat_pitches(beat, true)), octaves(source))
            },
            graces,
        });
    }
    // Grace beats at the end of the bar follow its last beat.
    if let Some(last) = beats.last_mut() {
        for mut grace in pending {
            grace.after = true;
            last.graces.push(grace);
        }
    }
    beats
}

/// The pitches under an octave line, sounding `octaves` above where they
/// are written.
fn written_at(mut pitches: Vec<RawPitch>, octaves: i8) -> Vec<RawPitch> {
    for raw in &mut pitches {
        raw.octaves = octaves;
    }
    pitches
}

fn raw_pitch(note: &Note, ties: bool) -> Option<RawPitch> {
    let marks = NoteMarks::of(note);
    // A harmonic is a diamond.
    let plain = if marks.harmonic.is_some() {
        Notehead::Diamond
    } else {
        Notehead::Normal
    };
    Some(RawPitch {
        pitch: note.pitch?,
        octaves: 0,
        display: note.accidental,
        head: note.notehead.unwrap_or(plain),
        tie_start: ties && note.tie.is_some_and(|tie| tie.starts_tie()),
        tie_end: ties && note.tie.is_some_and(|tie| tie.ends_tie()),
        string: note.string,
        fret: note.fret,
        marks,
    })
}

/// A beat's pitched notes, from the lowest.
fn beat_pitches(beat: &Beat, ties: bool) -> Vec<RawPitch> {
    let mut pitches: Vec<RawPitch> = beat
        .notes
        .iter()
        .filter_map(|note| raw_pitch(note, ties))
        .collect();
    pitches.sort_by_key(|raw| {
        (
            line_of(raw.pitch.octave, raw.pitch.step.index()),
            raw.pitch.alter,
        )
    });
    pitches
}

/// The model's grace notes (MusicXML, MuseScore): one chord per note, or
/// joined to the one before.
fn model_graces(beat: &Beat) -> Vec<RawGrace> {
    let mut graces: Vec<RawGrace> = Vec::new();
    for grace in &beat.grace_notes {
        let Some(pitch) = raw_pitch(&grace.note, false) else {
            continue;
        };
        match graces.last_mut() {
            Some(previous) if grace.with_previous => {
                previous.pitches.push(pitch);
                previous.pitches.sort_by_key(|raw| {
                    (
                        line_of(raw.pitch.octave, raw.pitch.step.index()),
                        raw.pitch.alter,
                    )
                });
            }
            _ => graces.push(RawGrace {
                pitches: vec![pitch],
                value: grace
                    .duration
                    .as_ref()
                    .map_or(NoteValue::Eighth, |duration| duration.base),
                slash: grace.slash,
                after: grace.after,
            }),
        }
    }
    graces
}

/// A GP3–5 grace effect on the beat's notes: a grace chord of the frets it
/// names, each on its note's string.
fn fret_grace(beat: &Beat, flats: bool) -> Option<RawGrace> {
    let mut slash = true;
    let mut pitches: Vec<RawPitch> = beat
        .notes
        .iter()
        .filter_map(|note| {
            let grace = note.gp_grace.as_ref()?;
            let fret = note.fret?;
            let pitch = note.pitch?;
            if grace.fret < 0 || i16::from(grace.fret) == i16::from(fret) {
                return None;
            }
            slash &= !grace.is_on_beat;
            let midi = pitch.midi() - i32::from(fret) + i32::from(grace.fret);
            Some(RawPitch {
                pitch: spell(midi, flats),
                octaves: 0,
                display: None,
                head: if grace.is_dead {
                    Notehead::X
                } else {
                    Notehead::Normal
                },
                tie_start: false,
                tie_end: false,
                string: note.string,
                fret: u8::try_from(grace.fret).ok(),
                marks: NoteMarks::of_grace(grace.transition),
            })
        })
        .collect();
    if pitches.is_empty() {
        return None;
    }
    pitches.sort_by_key(|raw| {
        (
            line_of(raw.pitch.octave, raw.pitch.step.index()),
            raw.pitch.alter,
        )
    });
    Some(RawGrace {
        pitches,
        value: NoteValue::Eighth,
        slash,
        after: false,
    })
}

/// A MIDI pitch spelled with sharps, or flats.
pub(crate) fn spell(midi: i32, flats: bool) -> Pitch {
    // (step, alter) per pitch class, from C.
    const SHARPS: [(i32, i8); 12] = [
        (0, 0),
        (0, 1),
        (1, 0),
        (1, 1),
        (2, 0),
        (3, 0),
        (3, 1),
        (4, 0),
        (4, 1),
        (5, 0),
        (5, 1),
        (6, 0),
    ];
    const FLATS: [(i32, i8); 12] = [
        (0, 0),
        (1, -1),
        (1, 0),
        (2, -1),
        (2, 0),
        (3, 0),
        (4, -1),
        (4, 0),
        (5, -1),
        (5, 0),
        (6, -1),
        (6, 0),
    ];
    let table = if flats { &FLATS } else { &SHARPS };
    let (step, alter) = table[midi.rem_euclid(12) as usize];
    Pitch {
        step: PitchStep::from_index(step),
        alter,
        octave: u8::try_from(midi.div_euclid(12) - 1).unwrap_or(0),
    }
}

fn line_of(octave: u8, step: i32) -> i32 {
    i32::from(octave) * 7 + step
}

fn plan_notes(
    pitches: &[RawPitch],
    key_fifths: i8,
    alters: &mut HashMap<i32, i8>,
) -> Vec<PlannedNote> {
    pitches
        .iter()
        .map(|raw| plan_note(raw, key_fifths, alters))
        .collect()
}

/// The note's line and the accidental it shows: one when the model asks
/// for it, else when its alteration differs from the key's or from an
/// earlier note on the same line in the bar. A note tied from the one
/// before shows none.
fn plan_note(raw: &RawPitch, key_fifths: i8, alters: &mut HashMap<i32, i8>) -> PlannedNote {
    let pitch = raw.pitch;
    let step = pitch.step.index();
    let line = line_of(pitch.octave, step) - 7 * i32::from(raw.octaves);
    let current = alters
        .get(&line)
        .copied()
        .unwrap_or_else(|| key_alter(key_fifths, step));
    let accidental = match raw.display {
        Some(display) => Some(ShownAccidental {
            alter: pitch.alter,
            parentheses: display.parentheses || display.cautionary,
            brackets: display.editorial,
        }),
        None if !raw.tie_end && pitch.alter != current => Some(ShownAccidental {
            alter: pitch.alter,
            parentheses: false,
            brackets: false,
        }),
        None => None,
    };
    alters.insert(line, pitch.alter);
    PlannedNote {
        line,
        accidental,
        head: raw.head,
        midi: pitch.midi(),
        tie_start: raw.tie_start,
        tie_end: raw.tie_end,
        string: raw.string,
        fret: raw.fret,
        marks: raw.marks.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_alterations() {
        // G major: F♯ only.
        assert_eq!(key_alter(1, 3), 1);
        assert_eq!(key_alter(1, 0), 0);
        // E♭ major: B♭ E♭ A♭.
        assert_eq!(key_alter(-3, 6), -1);
        assert_eq!(key_alter(-3, 5), -1);
        assert_eq!(key_alter(-3, 1), 0);
        // C major, and out-of-range counts clamp to seven.
        assert_eq!(key_alter(0, 3), 0);
        assert_eq!(key_alter(9, 6), 1);
    }

    #[test]
    fn lines() {
        assert_eq!(line_of(4, 0), 28); // C4
        assert_eq!(line_of(5, 3), 38); // F5, the treble staff's top line
    }

    #[test]
    fn spelling() {
        let sharp = spell(61, false);
        assert_eq!(
            (sharp.step, sharp.alter, sharp.octave),
            (PitchStep::C, 1, 4)
        );
        let flat = spell(61, true);
        assert_eq!((flat.step, flat.alter, flat.octave), (PitchStep::D, -1, 4));
        let low = spell(40, false);
        assert_eq!((low.step, low.alter, low.octave), (PitchStep::E, 0, 2));
        assert_eq!(spell(-5, false).octave, 0);
    }

    #[test]
    fn octave_moves() {
        assert_eq!(with_octaves(Clef::Treble, -1), Clef::Treble8vb);
        assert_eq!(with_octaves(Clef::Bass, -1), Clef::Bass8vb);
        assert_eq!(with_octaves(Clef::Treble8vb, -1), Clef::Treble15mb);
        assert_eq!(with_octaves(Clef::Treble15mb, -1), Clef::Treble15mb);
        assert_eq!(with_octaves(Clef::Bass8va, 1), Clef::Bass15ma);
        assert_eq!(with_octaves(Clef::Bass15ma, -2), Clef::Bass);
        assert_eq!(with_octaves(Clef::Treble15ma, -1), Clef::Treble8va);
        assert_eq!(with_octaves(Clef::Bass15mb, 1), Clef::Bass8vb);
        assert_eq!(with_octaves(Clef::Tab, 0), Clef::Treble);
        assert_eq!(with_octaves(Clef::Alto, -1), Clef::Alto);
        assert_eq!(ClefRule::AsGiven.apply(Clef::Bass), Clef::Bass);
        assert_eq!(ClefRule::Octaves(-1).apply(Clef::Treble), Clef::Treble8vb);
        assert_eq!(ClefRule::Fretted(40).apply(Clef::Treble), Clef::Treble8vb);
    }

    #[test]
    fn fretted_clefs() {
        assert_eq!(shown_clef(Clef::Treble, Some(40)), Clef::Treble8vb);
        assert_eq!(shown_clef(Clef::Bass, Some(28)), Clef::Bass8vb);
        assert_eq!(shown_clef(Clef::Tab, Some(55)), Clef::Treble);
        assert_eq!(shown_clef(Clef::Alto, Some(40)), Clef::Alto);
        assert_eq!(shown_clef(Clef::Treble, None), Clef::Treble);
    }
}
