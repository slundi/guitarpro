//! Fretting-hand effort (Roadmap-web 19.1): how hard a shape is for the hand
//! that frets the notes, and how hard it is to move between shapes in the
//! time the music gives. For fretted tracks with tab (guitar, bass,
//! ukulele…). Of the picking hand, only its jumps over strings count: a
//! string between two picked notes may be hit on the way.
//!
//! ## Model
//!
//! - **Neck**: frets sit where an equal-tempered string puts them, so the
//!   same number of frets is wider low on the neck, and wider on a bass.
//!   Distances are in millimetres from the scale length ([`Neck::for_tuning`]).
//! - **Shape** ([`Shape`]): the notes starting together, strings counted from
//!   the lowest, frets on the neck (capo included; 0 = open). Its playable
//!   fingerings come from a search ([`shape_fingerings`]): each fretted note
//!   gets a finger (1 = index … 4 = pinky), a higher fret never a lower
//!   finger, one finger flat on one fret as a barre. A fingering costs
//!   ([`ShapeCost`]) its fingers, its barres (more strings, more effort; not
//!   the index, more again), the stretch between neighbouring fingers past
//!   what they spread to at rest, fingers cramped high on the neck, high
//!   positions, in a chord the strings inside it that must be muted and in
//!   a double stop the strings between its two notes. A shape spanning more than [`MAX_SPAN_MM`], or with no fingering at all
//!   (five fingers, an open string under a barre…), is flagged impossible.
//! - **Move** ([`move_cost`]): the hand's travel and the fingers lifted and
//!   placed between two fingerings, scaled by the time between their onsets:
//!   the same move in half the time costs twice as much.
//! - **String skip** ([`skip_cost`]): from picked notes (one note or a
//!   double stop; three or more are strummed) to the next, the strings the
//!   picking hand jumps, scaled by the time like a move. Dead (x) notes
//!   move the pick; a jump into one is free (it's muted anyway).
//! - **Track** ([`track_effort`]): the fingering of each shape is the one on
//!   the cheapest path through the whole track (shape costs plus moves), as
//!   a player would choose it. A beat's effort is its shape plus the move
//!   and the string skip into it; a bar's the mean of its beats; the track's score the
//!   [`TRACK_PERCENTILE`] of its bars, with the hardest bar apart.
//!
//! The weights below are first guesses, kept together so they can be tuned
//! on tabs known easy and hard.

use std::collections::{BTreeMap, HashMap};

use crate::analysis::fingering::{ONSET_TICKS_PER_QUARTER, voice_onsets};
use crate::model::optimized::{
    beat::Beat,
    global::{InstrumentKind, MeasureIndex, Score, StringOrder},
    note::{Note, Notehead, TechniqueKind, TieType},
    timeline::MeasureDef,
    track::Track,
};

// ---------------------------------------------------------------------------
// Weights
// ---------------------------------------------------------------------------

/// How far apart two neighbouring fingers spread without a stretch (mm):
/// index–middle, middle–ring, ring–pinky. The ring and the pinky are the
/// least independent. One fret at the nut is about 36 mm on a guitar.
const REST_SPREAD_MM: [f32; 3] = [45.0, 36.0, 30.0];
/// The unit of a stretch and of a hand shift (mm): one fret at the nut.
const STRETCH_UNIT_MM: f32 = 36.0;
/// The widest span from the lowest to the highest fretted note a hand
/// reaches (mm): about frets 1 to 5 at a guitar's nut.
pub const MAX_SPAN_MM: f32 = 140.0;
/// Fingers on neighbouring frets closer than this get in each other's way.
const CRAMP_MM: f32 = 14.0;
/// Each finger pressing a string.
const FINGER_COST: f32 = 0.5;
/// How much weaker each finger is (index … pinky): a tie between two
/// fingerings goes to the stronger fingers.
const FINGER_WEAKNESS: [f32; 4] = [0.0, 0.02, 0.05, 0.1];
/// A barre, plus each string it covers past two, plus when it isn't the
/// index.
const BARRE_COST: f32 = 1.0;
const BARRE_STRING_COST: f32 = 0.2;
const NON_INDEX_BARRE_COST: f32 = 0.75;
/// × the squared stretch, in [`STRETCH_UNIT_MM`], of each pair of fingers.
const STRETCH_COST: f32 = 3.0;
/// × how much too close fingers are, in [`CRAMP_MM`].
const CRAMP_COST: f32 = 0.5;
/// Each finger past two on one fret (a barre is one): side by side, they
/// crowd.
const CROWD_COST: f32 = 0.3;
/// Each fret the hand sits above [`HIGH_FRET`].
const HIGH_FRET: u8 = 12;
const HIGH_FRET_COST: f32 = 0.04;
/// Each string inside a chord (3+ notes) that isn't played.
const MUTED_COST: f32 = 0.3;
/// Each string between the two notes of a double stop: struck together,
/// the pick (or the fingers) must reach past them.
const DOUBLE_STOP_SKIP_COST: f32 = 0.3;
/// A jump of the picking hand over strings to the next picked notes: to
/// jump at all, then per string jumped; scaled by the time like a move
/// ([`MOVE_TIME_S`]).
const SKIP_FIXED_COST: f32 = 0.25;
const SKIP_STRING_COST: f32 = 0.25;
/// The most notes struck together that are picked; more are strummed.
const MAX_PICKED: usize = 2;
/// Added to a shape flagged impossible: a tab error, a tapped or a
/// two-handed part. Counted, not ignored, so the track still has a score.
pub const IMPOSSIBLE_COST: f32 = 8.0;
/// A hand shift: to move at all, then per [`STRETCH_UNIT_MM`] travelled.
const SHIFT_FIXED_COST: f32 = 0.5;
const SHIFT_COST: f32 = 0.5;
/// Each finger put down somewhere new; each finger only lifted.
const PLACE_COST: f32 = 0.5;
const LIFT_COST: f32 = 0.1;
/// A move costs its work as is when it has this long; twice when it has
/// half of it. Never less time than [`MIN_MOVE_S`].
const MOVE_TIME_S: f32 = 0.5;
const MIN_MOVE_S: f32 = 0.05;
/// Fingerings kept per shape for the path through a track.
const MAX_CANDIDATES: usize = 6;
/// The bar effort a track's score is taken at: its hardest 10 % of bars
/// reach it, one freak bar doesn't decide.
pub const TRACK_PERCENTILE: f32 = 0.9;
/// Tempo when the score has none (BPM).
const DEFAULT_BPM: f32 = 120.0;
/// Changes when the model gives other numbers for the same track, so that
/// efforts stored before are computed again. 2: string skips.
pub const EFFORT_VERSION: u32 = 2;

// ---------------------------------------------------------------------------
// Neck
// ---------------------------------------------------------------------------

/// The fretboard: its scale length (nut to bridge) places the frets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Neck {
    pub scale_mm: f32,
}

impl Neck {
    pub const GUITAR: Neck = Neck { scale_mm: 648.0 };
    /// A 7- or 8-string guitar, a baritone.
    pub const EXTENDED_GUITAR: Neck = Neck { scale_mm: 686.0 };
    pub const BASS: Neck = Neck { scale_mm: 864.0 };
    /// A ukulele (concert), a mandolin.
    pub const SHORT: Neck = Neck { scale_mm: 380.0 };

    /// The neck an instrument tuned so (open MIDI pitches, any order)
    /// likely has: a bass when its lowest string is A1 or lower on 6
    /// strings or fewer, an extended guitar when D2 or lower on more, a
    /// short neck when G3 or higher, else a guitar.
    pub fn for_tuning(tuning: &[i32]) -> Neck {
        let Some(lowest) = tuning.iter().copied().min() else {
            return Neck::GUITAR;
        };
        match (lowest, tuning.len()) {
            (..=33, ..=6) => Neck::BASS,
            (..=38, 7..) => Neck::EXTENDED_GUITAR,
            (55.., _) => Neck::SHORT,
            _ => Neck::GUITAR,
        }
    }

    /// Where fret `fret`'s wire is, from the nut (mm); a fingertip presses
    /// just behind it.
    pub fn fret_mm(self, fret: f32) -> f32 {
        self.scale_mm * (1.0 - 2f32.powf(-fret.max(0.0) / 12.0))
    }

    /// How much a string skip weighs: half on a bass, plucked with two
    /// fingers that rarely hit a string between.
    pub fn skip_weight(self) -> f32 {
        if self == Neck::BASS { 0.5 } else { 1.0 }
    }

    /// How far apart frets `low` and `high` are (mm).
    pub fn distance_mm(self, low: u8, high: u8) -> f32 {
        (self.fret_mm(f32::from(high)) - self.fret_mm(f32::from(low))).abs()
    }
}

// ---------------------------------------------------------------------------
// Shapes and their fingerings
// ---------------------------------------------------------------------------

/// A note of a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShapeNote {
    /// 1 = the lowest string.
    pub string: u8,
    /// On the neck, capo included; 0 = an open string, nothing pressed.
    pub fret: u8,
}

/// Notes starting together, by string.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Shape {
    notes: Vec<ShapeNote>,
}

impl Shape {
    /// The notes sorted by string, the same note twice kept once. Two frets
    /// on one string stay: that shape has no fingering.
    pub fn new(mut notes: Vec<ShapeNote>) -> Self {
        notes.sort_unstable();
        notes.dedup();
        Self { notes }
    }

    pub fn notes(&self) -> &[ShapeNote] {
        &self.notes
    }

    /// Whether a finger presses any of its notes.
    pub fn is_fretted(&self) -> bool {
        self.notes.iter().any(|note| note.fret > 0)
    }
}

/// One finger flat across strings on one fret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Barre {
    pub finger: u8,
    pub fret: u8,
    /// From the lowest string it covers to the highest (1 = the lowest).
    pub low_string: u8,
    pub high_string: u8,
}

/// What a fingering of a shape costs, and why.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ShapeCost {
    /// Fingers pressing (a barre is one).
    pub fingers: u8,
    pub barres: u8,
    /// From the lowest fretted note to the highest.
    pub span_frets: u8,
    pub span_mm: f32,
    /// Squared spread past rest of each pair of neighbouring fingers, in
    /// one fret at the nut ([`STRETCH_UNIT_MM`]).
    pub stretch: f32,
    /// Strings inside a chord that aren't played.
    pub muted: u8,
    /// Strings between the two notes of a double stop.
    pub skipped: u8,
    pub impossible: bool,
    pub total: f32,
}

/// A way to finger a shape.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeFingering {
    /// Each note of the shape with its finger: 1 = index … 4 = pinky, 0 for
    /// an open string (and for every note of a shape with no fingering).
    pub notes: Vec<(ShapeNote, u8)>,
    pub barres: Vec<Barre>,
    pub cost: ShapeCost,
}

impl ShapeFingering {
    /// The fret the index finger is at, or would be from the lowest finger
    /// pressing (one fret per finger); `None` when nothing is pressed.
    pub fn position(&self) -> Option<u8> {
        self.notes
            .iter()
            .filter(|(note, finger)| note.fret > 0 && *finger > 0)
            .min_by_key(|(_, finger)| *finger)
            .map(|(note, finger)| {
                let position = i16::from(note.fret) - i16::from(*finger - 1);
                u8::try_from(position.max(0)).unwrap_or(0)
            })
    }

    /// Where each finger presses: its fret and its strings.
    fn finger_spots(&self) -> BTreeMap<u8, (u8, Vec<u8>)> {
        let mut spots: BTreeMap<u8, (u8, Vec<u8>)> = BTreeMap::new();
        for (note, finger) in &self.notes {
            if *finger > 0 && note.fret > 0 {
                spots
                    .entry(*finger)
                    .or_insert((note.fret, Vec::new()))
                    .1
                    .push(note.string);
            }
        }
        spots
    }
}

/// The playable fingerings of `shape` on `neck`, cheapest first (at most a
/// few). A shape with no fingering, or none in reach, gets one flagged
/// [`ShapeCost::impossible`].
pub fn shape_fingerings(shape: &Shape, neck: Neck) -> Vec<ShapeFingering> {
    let notes = shape.notes();
    let mut fretted: Vec<usize> = (0..notes.len()).filter(|&i| notes[i].fret > 0).collect();
    if fretted.is_empty() {
        let skipped = skipped_inside(notes.iter().map(|note| note.string));
        let fingering = ShapeFingering {
            notes: notes.iter().map(|note| (*note, 0)).collect(),
            barres: Vec::new(),
            cost: ShapeCost {
                skipped,
                total: DOUBLE_STOP_SKIP_COST * f32::from(skipped) * neck.skip_weight(),
                ..ShapeCost::default()
            },
        };
        return vec![fingering];
    }
    let one_per_string = notes
        .windows(2)
        .all(|pair| pair[0].string != pair[1].string);
    let mut found: Vec<ShapeFingering> = Vec::new();
    if one_per_string {
        fretted.sort_by_key(|&i| (notes[i].fret, notes[i].string));
        let mut fingers = vec![0u8; fretted.len()];
        search(notes, &fretted, &mut fingers, 0, neck, &mut found);
    }
    let any_possible = found.iter().any(|fingering| !fingering.cost.impossible);
    if any_possible {
        found.retain(|fingering| !fingering.cost.impossible);
    }
    if found.is_empty() {
        return vec![no_fingering(shape, neck)];
    }
    found.sort_by(|left, right| left.cost.total.total_cmp(&right.cost.total));
    found.truncate(MAX_CANDIDATES);
    found
}

/// Gives the `index`-th fretted note (by fret) each finger that keeps the
/// order: a higher fret, a higher finger; the same finger twice only on
/// one fret (a barre).
fn search(
    notes: &[ShapeNote],
    fretted: &[usize],
    fingers: &mut [u8],
    index: usize,
    neck: Neck,
    found: &mut Vec<ShapeFingering>,
) {
    if index == fretted.len() {
        if let Some(fingering) = build_fingering(notes, fretted, fingers, neck) {
            found.push(fingering);
        }
        return;
    }
    let fret = notes[fretted[index]].fret;
    for finger in 1..=4u8 {
        let keeps_order = (0..index).all(|earlier| {
            let earlier_fret = notes[fretted[earlier]].fret;
            if earlier_fret < fret {
                fingers[earlier] < finger
            } else {
                true
            }
        });
        if keeps_order {
            fingers[index] = finger;
            search(notes, fretted, fingers, index + 1, neck, found);
        }
    }
}

/// The fingering with `fingers` on the `fretted` notes, if its barres can
/// lie flat: no string under one open, on a lower fret or pressed on its
/// fret by another finger, and no two barres on one fret.
fn build_fingering(
    notes: &[ShapeNote],
    fretted: &[usize],
    fingers: &[u8],
    neck: Neck,
) -> Option<ShapeFingering> {
    let mut assigned = vec![0u8; notes.len()];
    for (slot, &note_index) in fretted.iter().enumerate() {
        assigned[note_index] = fingers[slot];
    }
    let mut barres = Vec::new();
    for finger in 1..=4u8 {
        let covered: Vec<&ShapeNote> = notes
            .iter()
            .zip(&assigned)
            .filter(|(_, assigned)| **assigned == finger)
            .map(|(note, _)| note)
            .collect();
        if covered.len() < 2 {
            continue;
        }
        let fret = covered[0].fret;
        let low_string = covered.iter().map(|note| note.string).min().unwrap_or(0);
        let high_string = covered.iter().map(|note| note.string).max().unwrap_or(0);
        let lies_flat = notes.iter().zip(&assigned).all(|(note, other)| {
            let under = (low_string..=high_string).contains(&note.string);
            !under || *other == finger || note.fret > fret
        });
        let second_on_fret = barres.iter().any(|barre: &Barre| barre.fret == fret);
        if !lies_flat || second_on_fret {
            return None;
        }
        barres.push(Barre {
            finger,
            fret,
            low_string,
            high_string,
        });
    }
    let notes: Vec<(ShapeNote, u8)> = notes.iter().copied().zip(assigned).collect();
    let cost = shape_cost(&notes, &barres, neck);
    Some(ShapeFingering {
        notes,
        barres,
        cost,
    })
}

/// What `notes` (each with its finger) and `barres` cost on `neck`.
fn shape_cost(notes: &[(ShapeNote, u8)], barres: &[Barre], neck: Neck) -> ShapeCost {
    let mut by_finger: BTreeMap<u8, u8> = BTreeMap::new();
    for (note, finger) in notes {
        if *finger > 0 {
            by_finger.insert(*finger, note.fret);
        }
    }
    let frets: Vec<u8> = notes
        .iter()
        .filter(|(note, _)| note.fret > 0)
        .map(|(note, _)| note.fret)
        .collect();
    let lowest = frets.iter().copied().min().unwrap_or(0);
    let highest = frets.iter().copied().max().unwrap_or(0);
    let span_mm = neck.distance_mm(lowest, highest);

    let (mut stretch, mut cramp) = (0.0f32, 0.0f32);
    let used: Vec<(u8, u8)> = by_finger
        .iter()
        .map(|(finger, fret)| (*finger, *fret))
        .collect();
    for pair in used.windows(2) {
        let ((low_finger, low_fret), (high_finger, high_fret)) = (pair[0], pair[1]);
        let rest: f32 = (low_finger..high_finger)
            .map(|finger| REST_SPREAD_MM[usize::from(finger - 1)])
            .sum();
        let distance = neck.distance_mm(low_fret, high_fret);
        let excess = (distance - rest).max(0.0) / STRETCH_UNIT_MM;
        stretch += excess * excess;
        let gaps = f32::from(high_finger - low_finger);
        if high_fret > low_fret && distance < gaps * CRAMP_MM {
            cramp += (gaps * CRAMP_MM - distance) / CRAMP_MM;
        }
    }

    let barre_cost: f32 = barres
        .iter()
        .map(|barre| {
            let strings = f32::from(barre.high_string - barre.low_string + 1);
            let extra = if barre.finger == 1 {
                0.0
            } else {
                NON_INDEX_BARRE_COST
            };
            BARRE_COST + BARRE_STRING_COST * (strings - 2.0).max(0.0) + extra
        })
        .sum();
    let weakness: f32 = by_finger
        .keys()
        .map(|finger| FINGER_WEAKNESS[usize::from(finger - 1)])
        .sum();
    let mut per_fret: BTreeMap<u8, u8> = BTreeMap::new();
    for fret in by_finger.values() {
        *per_fret.entry(*fret).or_default() += 1;
    }
    let crowded: u8 = per_fret
        .values()
        .map(|fingers| fingers.saturating_sub(2))
        .sum();
    let muted = muted_inside(notes.iter().map(|(note, _)| note.string));
    let skipped = skipped_inside(notes.iter().map(|(note, _)| note.string));
    let high = f32::from(lowest.saturating_sub(HIGH_FRET)) * HIGH_FRET_COST;
    let impossible = span_mm > MAX_SPAN_MM;
    let fingers = u8::try_from(by_finger.len()).unwrap_or(u8::MAX);
    let mut total = FINGER_COST * f32::from(fingers)
        + barre_cost
        + STRETCH_COST * stretch
        + CRAMP_COST * cramp
        + CROWD_COST * f32::from(crowded)
        + MUTED_COST * f32::from(muted)
        + DOUBLE_STOP_SKIP_COST * f32::from(skipped) * neck.skip_weight()
        + high
        + weakness;
    if impossible {
        total += IMPOSSIBLE_COST;
    }
    ShapeCost {
        fingers,
        barres: u8::try_from(barres.len()).unwrap_or(u8::MAX),
        span_frets: highest - lowest,
        span_mm,
        stretch,
        muted,
        skipped,
        impossible,
        total,
    }
}

/// Strings between the two notes of a double stop (two strings struck
/// together, the same string once); 0 for anything else.
fn skipped_inside(strings: impl Iterator<Item = u8>) -> u8 {
    let mut strings: Vec<u8> = strings.collect();
    strings.sort_unstable();
    strings.dedup();
    match strings.as_slice() {
        [low, high] => high.saturating_sub(*low).saturating_sub(1),
        _ => 0,
    }
}

/// Strings inside a chord (3+ notes) that aren't played, between its lowest
/// string and its highest: strummed, they must be muted. Single notes and
/// double stops may be picked, so they count none.
fn muted_inside(strings: impl Iterator<Item = u8>) -> u8 {
    let strings: Vec<u8> = strings.collect();
    if strings.len() < 3 {
        return 0;
    }
    let (Some(low), Some(high)) = (strings.iter().min(), strings.iter().max()) else {
        return 0;
    };
    let inside = (low + 1..*high)
        .filter(|string| !strings.contains(string))
        .count();
    u8::try_from(inside).unwrap_or(u8::MAX)
}

/// The fingering of a shape that has none: nothing pressed, flagged.
fn no_fingering(shape: &Shape, neck: Neck) -> ShapeFingering {
    let notes: Vec<(ShapeNote, u8)> = shape.notes().iter().map(|note| (*note, 0)).collect();
    let fretted: Vec<u8> = shape
        .notes()
        .iter()
        .filter(|note| note.fret > 0)
        .map(|note| note.fret)
        .collect();
    let lowest = fretted.iter().copied().min().unwrap_or(0);
    let highest = fretted.iter().copied().max().unwrap_or(0);
    let fingers = u8::try_from(fretted.len()).unwrap_or(u8::MAX);
    let skipped = skipped_inside(shape.notes().iter().map(|note| note.string));
    ShapeFingering {
        notes,
        barres: Vec::new(),
        cost: ShapeCost {
            fingers,
            barres: 0,
            span_frets: highest - lowest,
            span_mm: neck.distance_mm(lowest, highest),
            stretch: 0.0,
            muted: muted_inside(shape.notes().iter().map(|note| note.string)),
            skipped,
            impossible: true,
            total: IMPOSSIBLE_COST
                + FINGER_COST * f32::from(fingers)
                + DOUBLE_STOP_SKIP_COST * f32::from(skipped) * neck.skip_weight(),
        },
    }
}

// ---------------------------------------------------------------------------
// Moves
// ---------------------------------------------------------------------------

/// What going from one fingering to the next costs, and why.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MoveCost {
    /// How far the hand travels, in frets (signed: up the neck > 0).
    pub shift_frets: i16,
    /// Fingers put down somewhere new.
    pub placed: u8,
    /// Fingers only lifted.
    pub lifted: u8,
    pub total: f32,
}

/// The move from `from` to `to` with `seconds` between their onsets on
/// `neck`. A finger staying on its fret and strings costs nothing.
pub fn move_cost(from: &ShapeFingering, to: &ShapeFingering, seconds: f32, neck: Neck) -> MoveCost {
    let before = from.finger_spots();
    let after = to.finger_spots();
    let placed = after
        .iter()
        .filter(|(finger, spot)| before.get(*finger) != Some(*spot))
        .count();
    let lifted = before
        .keys()
        .filter(|finger| !after.contains_key(*finger))
        .count();
    let (shift_frets, shift_units) = match (from.position(), to.position()) {
        (Some(start), Some(end)) => {
            let travel = (neck.fret_mm(f32::from(end)) - neck.fret_mm(f32::from(start))).abs();
            (i16::from(end) - i16::from(start), travel / STRETCH_UNIT_MM)
        }
        _ => (0, 0.0),
    };
    let shift_fixed = if shift_frets == 0 {
        0.0
    } else {
        SHIFT_FIXED_COST
    };
    let work = shift_fixed
        + SHIFT_COST * shift_units
        + PLACE_COST * placed as f32
        + LIFT_COST * lifted as f32;
    MoveCost {
        shift_frets,
        placed: u8::try_from(placed).unwrap_or(u8::MAX),
        lifted: u8::try_from(lifted).unwrap_or(u8::MAX),
        total: work * MOVE_TIME_S / seconds.max(MIN_MOVE_S),
    }
}

// ---------------------------------------------------------------------------
// String skips
// ---------------------------------------------------------------------------

/// What the picking hand's jump over strings to the next picked notes
/// costs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SkipCost {
    /// Strings jumped, between the nearest two of the notes before and
    /// after.
    pub strings: u8,
    pub total: f32,
}

/// Whether notes struck on `strings` (each once) are picked: one note or a
/// double stop. More are strummed.
pub fn is_picked(strings: &[u8]) -> bool {
    (1..=MAX_PICKED).contains(&strings.len())
}

/// The jump from notes picked on `from` to notes picked on `to` (strings,
/// each once), `seconds` later on `neck`: none when either is strummed or
/// when the nearest two are on one string or neighbours.
pub fn skip_cost(from: &[u8], to: &[u8], seconds: f32, neck: Neck) -> SkipCost {
    if !is_picked(from) || !is_picked(to) {
        return SkipCost::default();
    }
    let nearest = from
        .iter()
        .flat_map(|before| to.iter().map(move |after| before.abs_diff(*after)))
        .min()
        .unwrap_or(0);
    let strings = nearest.saturating_sub(1);
    if strings == 0 {
        return SkipCost::default();
    }
    let work = (SKIP_FIXED_COST + SKIP_STRING_COST * f32::from(strings)) * neck.skip_weight();
    SkipCost {
        strings,
        total: work * MOVE_TIME_S / seconds.max(MIN_MOVE_S),
    }
}

// ---------------------------------------------------------------------------
// Sequences of shapes
// ---------------------------------------------------------------------------

/// Notes starting together somewhere in a track.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeEvent {
    pub bar: MeasureIndex,
    /// Ticks from the bar start, 960 per quarter.
    pub onset: u32,
    /// From the start of the track (written order, repeats not unrolled).
    pub seconds: f32,
    /// The fretting hand's notes; empty when only dead notes start here
    /// (the event then only moves the pick).
    pub shape: Shape,
    /// Notes struck (not held over from a tie).
    pub attacks: u8,
    /// The strings struck (1 = the lowest, each once, sorted), dead notes
    /// included: what the picking hand plays. Empty when every note is
    /// held over from a tie.
    pub struck: Vec<u8>,
}

/// The effort of one shape in its place.
#[derive(Debug, Clone, PartialEq)]
pub struct BeatEffort {
    pub bar: MeasureIndex,
    pub onset: u32,
    /// The fingering on the cheapest path; its cost is the shape's.
    pub fingering: ShapeFingering,
    /// From the fretted shape before (none for the first, or open strings).
    pub movement: MoveCost,
    /// From the notes picked before (none after a strum or into dead
    /// notes).
    pub skip: SkipCost,
    /// The shape plus the move and the skip into it.
    pub total: f32,
}

/// The fingering of each event on the cheapest path through them all
/// (shape costs plus moves), as a player would choose it. Open-string
/// shapes leave the fretting hand free: the next move has the time since
/// the last fretted shape. String skips don't depend on the fingering:
/// each picked event jumps from the one picked before (a strum ends the
/// chain, held notes keep it).
pub fn sequence_effort(events: &[ShapeEvent], neck: Neck) -> Vec<BeatEffort> {
    let mut cache: HashMap<&Shape, Vec<ShapeFingering>> = HashMap::new();
    for event in events {
        cache
            .entry(&event.shape)
            .or_insert_with(|| shape_fingerings(&event.shape, neck));
    }
    let candidates = |event: &ShapeEvent| -> &[ShapeFingering] {
        cache.get(&event.shape).map_or(&[], Vec::as_slice)
    };

    // Best path over the fretted events: per candidate, the cheapest total
    // to reach it and the candidate before.
    let fretted: Vec<usize> = (0..events.len())
        .filter(|&index| events[index].shape.is_fretted())
        .collect();
    let mut totals: Vec<Vec<f32>> = Vec::with_capacity(fretted.len());
    let mut from: Vec<Vec<usize>> = Vec::with_capacity(fretted.len());
    for (step, &index) in fretted.iter().enumerate() {
        let here = candidates(&events[index]);
        let mut step_totals = Vec::with_capacity(here.len());
        let mut step_from = Vec::with_capacity(here.len());
        for fingering in here {
            if step == 0 {
                step_totals.push(fingering.cost.total);
                step_from.push(0);
                continue;
            }
            let previous = fretted[step - 1];
            let seconds = events[index].seconds - events[previous].seconds;
            let (best, best_from) = candidates(&events[previous])
                .iter()
                .enumerate()
                .map(|(earlier, before)| {
                    let reach = totals[step - 1][earlier]
                        + move_cost(before, fingering, seconds, neck).total;
                    (reach, earlier)
                })
                .fold((f32::INFINITY, 0), |best, next| {
                    if next.0 < best.0 { next } else { best }
                });
            step_totals.push(best + fingering.cost.total);
            step_from.push(best_from);
        }
        totals.push(step_totals);
        from.push(step_from);
    }

    // Walk back from the cheapest last candidate.
    let mut chosen = vec![0usize; fretted.len()];
    if let Some(last) = totals.last() {
        let mut pick = last
            .iter()
            .enumerate()
            .min_by(|left, right| left.1.total_cmp(right.1))
            .map_or(0, |(pick, _)| pick);
        for step in (0..fretted.len()).rev() {
            chosen[step] = pick;
            pick = from[step][pick];
        }
    }

    let mut beats = Vec::with_capacity(events.len());
    let mut step = 0;
    let mut last_fretted: Option<(usize, &ShapeFingering)> = None;
    let mut last_picked: Option<(f32, &[u8])> = None;
    for (index, event) in events.iter().enumerate() {
        // Into dead notes only: muted, a string hit on the way can't ring.
        let skip = match last_picked {
            Some((seconds, strings)) if !event.shape.notes().is_empty() => {
                skip_cost(strings, &event.struck, event.seconds - seconds, neck)
            }
            _ => SkipCost::default(),
        };
        if is_picked(&event.struck) {
            last_picked = Some((event.seconds, event.struck.as_slice()));
        } else if !event.struck.is_empty() {
            last_picked = None;
        }
        let here = candidates(event);
        let fingering = if fretted.get(step) == Some(&index) {
            let picked = &here[chosen[step]];
            step += 1;
            picked
        } else {
            &here[0]
        };
        let movement = match (event.shape.is_fretted(), last_fretted) {
            (true, Some((previous, before))) => move_cost(
                before,
                fingering,
                event.seconds - events[previous].seconds,
                neck,
            ),
            _ => MoveCost::default(),
        };
        if event.shape.is_fretted() {
            last_fretted = Some((index, fingering));
        }
        beats.push(BeatEffort {
            bar: event.bar,
            onset: event.onset,
            total: fingering.cost.total + movement.total + skip.total,
            fingering: fingering.clone(),
            movement,
            skip,
        });
    }
    beats
}

// ---------------------------------------------------------------------------
// Tracks
// ---------------------------------------------------------------------------

/// The effort of one bar.
#[derive(Debug, Clone, PartialEq)]
pub struct BarEffort {
    pub bar: MeasureIndex,
    /// The mean of its beats' efforts.
    pub mean: f32,
    /// Its hardest beat.
    pub peak: f32,
    pub beats: u16,
    pub attacks: u16,
    /// Shapes with no fingering in reach.
    pub impossible: u16,
    pub seconds: f32,
}

/// What makes a track hard, for showing next to its score.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EffortDrivers {
    /// The widest span of a fingering, from its lowest fretted note to its
    /// highest.
    pub widest_span_mm: f32,
    pub widest_span_frets: u8,
    /// Hand position changes per minute of the bars played.
    pub shifts_per_minute: f32,
    /// String skips per minute of the bars played: jumps over strings to
    /// the next picked notes, and double stops with strings between.
    pub skips_per_minute: f32,
    /// Of the fretted shapes, the share with a barre (0–1).
    pub barre_share: f32,
    /// Notes struck per second in the busiest bar.
    pub peak_notes_per_second: f32,
    pub impossible_shapes: u32,
}

/// The fretting-hand effort of a track.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackEffort {
    /// The bar effort its hardest [`1 − TRACK_PERCENTILE`](TRACK_PERCENTILE)
    /// of played bars reach; 0 without a note.
    pub score: f32,
    /// The bar with the highest mean, and that mean.
    pub hardest_bar: Option<MeasureIndex>,
    pub hardest: f32,
    pub drivers: EffortDrivers,
    /// The bars with a note, in order.
    pub bars: Vec<BarEffort>,
    pub beats: Vec<BeatEffort>,
}

/// The fretting-hand effort of `track` of `score`; `None` without tab
/// (drums, keys…).
pub fn track_effort(score: &Score, track: &Track) -> Option<TrackEffort> {
    let Some(
        kind @ InstrumentKind::Stringed {
            tuning,
            string_count,
            capo,
        },
    ) = score
        .instruments
        .get(usize::from(track.instrument.0))
        .map(|instrument| &instrument.kind)
    else {
        return None;
    };
    if *string_count == 0 {
        return None;
    }
    let neck = Neck::for_tuning(&tuning.iter().map(|pitch| pitch.midi()).collect::<Vec<_>>());
    let clock = Clock::new(&score.timeline, score.metadata.master_tempo);
    let events = track_events(track, &score.timeline, &clock, kind.string_order(), *capo);
    let beats = sequence_effort(&events, neck);
    Some(summarize(&events, beats, &clock))
}

/// When each bar starts and how long it lasts, from the tempo in force.
struct Clock {
    /// Per timeline bar: (start seconds, seconds per quarter, length seconds).
    bars: Vec<(f32, f32, f32)>,
}

impl Clock {
    fn new(timeline: &[MeasureDef], master_tempo: f32) -> Self {
        let mut bpm = if master_tempo > 0.0 {
            master_tempo
        } else {
            DEFAULT_BPM
        };
        let mut start = 0.0f32;
        let bars = timeline
            .iter()
            .map(|def| {
                if let Some(tempo) = def.tempo.filter(|tempo| *tempo > 0.0) {
                    bpm = tempo;
                }
                let quarter_s = 60.0 / bpm;
                let resolution = f32::from(def.tick_resolution.max(1));
                let quarters = if def.duration_ticks > 0 {
                    def.duration_ticks as f32 / resolution
                } else {
                    4.0
                };
                let bar = (start, quarter_s, quarters * quarter_s);
                start += quarters * quarter_s;
                bar
            })
            .collect();
        Self { bars }
    }

    /// Seconds from the start at `onset` (960 per quarter) of bar `bar`.
    fn at(&self, bar: MeasureIndex, onset: u32) -> f32 {
        let (start, quarter_s, _) = self.bar(bar);
        start + onset as f32 / ONSET_TICKS_PER_QUARTER as f32 * quarter_s
    }

    fn length(&self, bar: MeasureIndex) -> f32 {
        self.bar(bar).2
    }

    fn bar(&self, bar: MeasureIndex) -> (f32, f32, f32) {
        let index = usize::from(bar.0);
        match self.bars.get(index) {
            Some(bar) => *bar,
            // Past the timeline: bars of 4 quarters at the default tempo.
            None => {
                let quarter_s = 60.0 / DEFAULT_BPM;
                let last_end = self.bars.last().map_or(0.0, |last| last.0 + last.2);
                let past = (index - self.bars.len()) as f32;
                (
                    last_end + past * 4.0 * quarter_s,
                    quarter_s,
                    4.0 * quarter_s,
                )
            }
        }
    }
}

/// The notes starting at one onset: the fretting hand's, how many are
/// struck, and the strings struck.
#[derive(Default)]
struct OnsetNotes {
    notes: Vec<ShapeNote>,
    attacks: u8,
    struck: Vec<u8>,
}

/// The shapes of `track` in order: the notes starting at each onset of a
/// bar, across voices. Left out: rests, empty and grace beats and tapped
/// notes (the other hand). Dead (x) notes are no part of a shape but are
/// struck: an onset of dead notes only is an event with an empty shape.
fn track_events(
    track: &Track,
    timeline: &[MeasureDef],
    clock: &Clock,
    order: StringOrder,
    capo: u8,
) -> Vec<ShapeEvent> {
    let mut events = Vec::new();
    for (index, measure) in &track.measures {
        let mut by_onset: BTreeMap<u32, OnsetNotes> = BTreeMap::new();
        for voice in measure.voices.values() {
            let onsets = voice_onsets(voice, *index, timeline);
            for (beat, onset) in voice.beats.iter().zip(onsets) {
                if !is_played(beat) {
                    continue;
                }
                for note in beat.notes.iter().filter(|note| is_picked_note(note)) {
                    let Some(string) = note.string.map(|string| order.from_lowest(string)) else {
                        continue;
                    };
                    let tied = matches!(note.tie, Some(TieType::End | TieType::Continue));
                    let fretted = match note.fret {
                        Some(fret) if !is_dead(note) => Some(fret),
                        _ => None,
                    };
                    if fretted.is_none() && (tied || !is_dead(note)) {
                        continue;
                    }
                    let slot = by_onset.entry(onset).or_default();
                    if let Some(fret) = fretted {
                        slot.notes.push(ShapeNote {
                            string,
                            fret: if fret == 0 {
                                0
                            } else {
                                fret.saturating_add(capo)
                            },
                        });
                    }
                    if !tied {
                        slot.struck.push(string);
                        if fretted.is_some() {
                            slot.attacks = slot.attacks.saturating_add(1);
                        }
                    }
                }
            }
        }
        for (onset, mut found) in by_onset {
            found.struck.sort_unstable();
            found.struck.dedup();
            events.push(ShapeEvent {
                bar: *index,
                onset,
                seconds: clock.at(*index, onset),
                shape: Shape::new(found.notes),
                attacks: found.attacks,
                struck: found.struck,
            });
        }
    }
    events
}

fn is_played(beat: &Beat) -> bool {
    !(beat.gp_empty || beat.gp_rest || beat.is_grace_beat())
}

/// A note the picking hand strikes: not a rest, not tapped by it on the
/// fretboard.
fn is_picked_note(note: &Note) -> bool {
    !note.gp_is_rest
        && !note
            .techniques
            .iter()
            .any(|technique| technique.kind == TechniqueKind::Tapping)
}

/// A dead (x) note: struck, not fretted.
fn is_dead(note: &Note) -> bool {
    matches!(note.notehead, Some(Notehead::X))
}

/// Bars, drivers and the score from the beats of `events`. Events of dead
/// notes only (they move the pick) aren't beats.
fn summarize(events: &[ShapeEvent], beats: Vec<BeatEffort>, clock: &Clock) -> TrackEffort {
    let (events, beats): (Vec<&ShapeEvent>, Vec<BeatEffort>) = events
        .iter()
        .zip(beats)
        .filter(|(event, _)| !event.shape.notes().is_empty())
        .unzip();
    let mut bars: Vec<BarEffort> = Vec::new();
    for (event, beat) in events.iter().zip(&beats) {
        if bars.last().is_none_or(|bar| bar.bar != event.bar) {
            bars.push(BarEffort {
                bar: event.bar,
                mean: 0.0,
                peak: 0.0,
                beats: 0,
                attacks: 0,
                impossible: 0,
                seconds: clock.length(event.bar),
            });
        }
        if let Some(bar) = bars.last_mut() {
            bar.mean += beat.total;
            bar.peak = bar.peak.max(beat.total);
            bar.beats += 1;
            bar.attacks += u16::from(event.attacks);
            bar.impossible += u16::from(beat.fingering.cost.impossible);
        }
    }
    for bar in &mut bars {
        bar.mean /= f32::from(bar.beats.max(1));
    }

    let fretted: Vec<&BeatEffort> = beats
        .iter()
        .filter(|beat| beat.fingering.cost.fingers > 0 || beat.fingering.cost.impossible)
        .collect();
    let widest = fretted
        .iter()
        .filter(|beat| !beat.fingering.cost.impossible)
        .map(|beat| &beat.fingering.cost)
        .max_by(|left, right| left.span_mm.total_cmp(&right.span_mm));
    let shifts = beats
        .iter()
        .filter(|beat| beat.movement.shift_frets != 0)
        .count();
    let skips = beats
        .iter()
        .filter(|beat| beat.skip.strings > 0 || beat.fingering.cost.skipped > 0)
        .count();
    let played_seconds: f32 = bars.iter().map(|bar| bar.seconds).sum();
    let per_minute = |count: usize| {
        if played_seconds > 0.0 {
            count as f32 * 60.0 / played_seconds
        } else {
            0.0
        }
    };
    let drivers = EffortDrivers {
        widest_span_mm: widest.map_or(0.0, |cost| cost.span_mm),
        widest_span_frets: widest.map_or(0, |cost| cost.span_frets),
        shifts_per_minute: per_minute(shifts),
        skips_per_minute: per_minute(skips),
        barre_share: if fretted.is_empty() {
            0.0
        } else {
            fretted
                .iter()
                .filter(|beat| beat.fingering.cost.barres > 0)
                .count() as f32
                / fretted.len() as f32
        },
        peak_notes_per_second: bars
            .iter()
            .filter(|bar| bar.seconds > 0.0)
            .map(|bar| f32::from(bar.attacks) / bar.seconds)
            .fold(0.0, f32::max),
        impossible_shapes: bars.iter().map(|bar| u32::from(bar.impossible)).sum(),
    };

    let hardest = bars
        .iter()
        .max_by(|left, right| left.mean.total_cmp(&right.mean));
    TrackEffort {
        score: percentile(bars.iter().map(|bar| bar.mean), TRACK_PERCENTILE),
        hardest_bar: hardest.map(|bar| bar.bar),
        hardest: hardest.map_or(0.0, |bar| bar.mean),
        drivers,
        bars,
        beats,
    }
}

/// The nearest-rank `share` percentile of `values`; 0 for none.
fn percentile(values: impl Iterator<Item = f32>, share: f32) -> f32 {
    let mut values: Vec<f32> = values.collect();
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f32::total_cmp);
    let rank = (share * values.len() as f32).ceil() as usize;
    values[rank.clamp(1, values.len()) - 1]
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// A guitar shape written as in chord charts, low E first: `x` muted,
    /// digits frets.
    fn chart(frets: &str) -> Shape {
        Shape::new(
            frets
                .split_whitespace()
                .enumerate()
                .filter_map(|(index, fret)| {
                    let fret: u8 = fret.parse().ok()?;
                    Some(ShapeNote {
                        string: u8::try_from(index + 1).ok()?,
                        fret,
                    })
                })
                .collect(),
        )
    }

    fn best(shape: &Shape) -> ShapeFingering {
        shape_fingerings(shape, Neck::GUITAR).remove(0)
    }

    fn fingers_of(fingering: &ShapeFingering) -> Vec<u8> {
        fingering.notes.iter().map(|(_, finger)| *finger).collect()
    }

    // --- Neck ---------------------------------------------------------------

    #[test]
    fn frets_get_narrower_up_the_neck_and_wider_on_a_bass() {
        let guitar = Neck::GUITAR;
        assert!((guitar.fret_mm(12.0) - 324.0).abs() < 0.01);
        assert!(guitar.distance_mm(1, 4) > 2.0 * guitar.distance_mm(13, 16) * 0.9);
        assert!(Neck::BASS.distance_mm(1, 4) > guitar.distance_mm(1, 4));
    }

    #[test]
    fn the_neck_follows_the_tuning() {
        assert_eq!(Neck::for_tuning(&[40, 45, 50, 55, 59, 64]), Neck::GUITAR);
        assert_eq!(Neck::for_tuning(&[28, 33, 38, 43]), Neck::BASS);
        assert_eq!(Neck::for_tuning(&[23, 28, 33, 38, 43]), Neck::BASS);
        assert_eq!(
            Neck::for_tuning(&[35, 40, 45, 50, 55, 59, 64]),
            Neck::EXTENDED_GUITAR
        );
        assert_eq!(Neck::for_tuning(&[67, 60, 64, 69]), Neck::SHORT);
        assert_eq!(Neck::for_tuning(&[]), Neck::GUITAR);
    }

    // --- Shapes -------------------------------------------------------------

    #[test]
    fn open_c_is_easier_than_an_f_barre_easier_than_a_wide_voicing() {
        let open_c = best(&chart("x 3 2 0 1 0"));
        let f_barre = best(&chart("1 3 3 2 1 1"));
        // A spread voicing over frets 1 to 5 near the nut: the ring and the
        // pinky two frets apart.
        let wide = best(&chart("1 x 2 3 5 x"));
        assert!(
            open_c.cost.total < f_barre.cost.total,
            "{open_c:?} {f_barre:?}"
        );
        assert!(f_barre.cost.total < wide.cost.total, "{f_barre:?} {wide:?}");
        assert!(!wide.cost.impossible);
    }

    #[test]
    fn open_c_takes_ring_middle_index() {
        let open_c = best(&chart("x 3 2 0 1 0"));
        assert_eq!(fingers_of(&open_c), vec![3, 2, 0, 1, 0]);
        assert_eq!(open_c.cost.fingers, 3);
        assert_eq!(open_c.cost.barres, 0);
        assert_eq!(open_c.position(), Some(1));
    }

    #[test]
    fn an_f_barre_lays_the_index_across_all_strings() {
        let f_barre = best(&chart("1 3 3 2 1 1"));
        assert_eq!(
            f_barre.barres,
            vec![Barre {
                finger: 1,
                fret: 1,
                low_string: 1,
                high_string: 6
            }]
        );
        assert_eq!(fingers_of(&f_barre), vec![1, 3, 4, 2, 1, 1]);
        assert_eq!(f_barre.cost.fingers, 4);
    }

    #[test]
    fn the_same_shape_is_easier_higher_up_the_neck() {
        let low = best(&chart("1 x 2 3 5 x"));
        let high = best(&chart("8 x 9 10 12 x"));
        assert!(high.cost.span_mm < low.cost.span_mm);
        assert!(high.cost.total < low.cost.total);
    }

    #[test]
    fn five_frets_for_five_fingers_is_impossible() {
        let shape = chart("1 2 3 4 5 x");
        let fingerings = shape_fingerings(&shape, Neck::GUITAR);
        assert_eq!(fingerings.len(), 1);
        assert!(fingerings[0].cost.impossible);
        assert!(fingerings[0].cost.total >= IMPOSSIBLE_COST);
    }

    #[test]
    fn an_open_string_under_a_barre_is_impossible() {
        // Frets 2, 3 and 4 take the middle, ring and pinky: the index must
        // lie across fret 1 from the low E to the G, over the open A.
        let shape = chart("1 0 1 2 3 4");
        assert!(best(&shape).cost.impossible);
    }

    #[test]
    fn a_span_out_of_reach_is_impossible_low_but_not_high() {
        assert!(best(&chart("1 x x x x 7")).cost.impossible);
        assert!(!best(&chart("12 x x x x 18")).cost.impossible);
    }

    #[test]
    fn two_frets_on_one_string_is_impossible() {
        let shape = Shape::new(vec![
            ShapeNote { string: 2, fret: 3 },
            ShapeNote { string: 2, fret: 5 },
        ]);
        assert!(best(&shape).cost.impossible);
    }

    #[test]
    fn open_strings_cost_nothing_and_a_single_note_little() {
        let open = best(&chart("0 0 x x x x"));
        assert_eq!(open.cost.total, 0.0);
        assert_eq!(open.position(), None);
        let single = best(&chart("x x 5 x x x"));
        assert_eq!(fingers_of(&single), vec![1]);
        assert!(single.cost.total <= FINGER_COST);
    }

    #[test]
    fn strings_inside_a_chord_must_be_muted() {
        let muted = best(&chart("3 x 0 0 0 3"));
        assert_eq!(muted.cost.muted, 1);
        assert_eq!(best(&chart("3 x x x x 3")).cost.muted, 0);
    }

    #[test]
    fn a_double_stop_costs_the_strings_between_its_notes() {
        let neighbours = best(&chart("x x 5 5 x x"));
        let apart = best(&chart("x x 5 x x 5"));
        assert_eq!(neighbours.cost.skipped, 0);
        assert_eq!(apart.cost.skipped, 2);
        assert!(apart.cost.total > neighbours.cost.total);
        // Open strings too: the picking hand still jumps.
        let open = best(&chart("0 x x x x 0"));
        assert_eq!(open.cost.skipped, 4);
        assert!((open.cost.total - 4.0 * DOUBLE_STOP_SKIP_COST).abs() < 1e-4);
        // A chord's inside strings are muted, not skipped.
        assert_eq!(best(&chart("3 x 0 0 0 3")).cost.skipped, 0);
    }

    #[test]
    fn high_on_the_neck_costs_a_little() {
        let low = best(&chart("x x 5 x x x"));
        let high = best(&chart("x x 17 x x x"));
        assert!(high.cost.total > low.cost.total);
    }

    #[test]
    fn a_mini_barre_with_the_ring_finger_costs_more_than_with_the_index() {
        let index = shape_cost(
            &[
                (ShapeNote { string: 3, fret: 2 }, 1),
                (ShapeNote { string: 4, fret: 2 }, 1),
            ],
            &[Barre {
                finger: 1,
                fret: 2,
                low_string: 3,
                high_string: 4,
            }],
            Neck::GUITAR,
        );
        let ring = shape_cost(
            &[
                (ShapeNote { string: 3, fret: 2 }, 3),
                (ShapeNote { string: 4, fret: 2 }, 3),
            ],
            &[Barre {
                finger: 3,
                fret: 2,
                low_string: 3,
                high_string: 4,
            }],
            Neck::GUITAR,
        );
        assert!(ring.total > index.total);
    }

    // --- Moves --------------------------------------------------------------

    #[test]
    fn staying_on_a_shape_costs_nothing() {
        let c = best(&chart("x 3 2 0 1 0"));
        assert_eq!(move_cost(&c, &c, 0.25, Neck::GUITAR).total, 0.0);
    }

    #[test]
    fn a_move_in_half_the_time_costs_twice_as_much() {
        let c = best(&chart("x 3 2 0 1 0"));
        let g = best(&chart("3 2 0 0 0 3"));
        let slow = move_cost(&c, &g, 1.0, Neck::GUITAR);
        let fast = move_cost(&c, &g, 0.5, Neck::GUITAR);
        assert!(slow.total > 0.0);
        assert!((fast.total - 2.0 * slow.total).abs() < 1e-4);
        assert!(move_cost(&c, &g, 0.001, Neck::GUITAR).total <= slow.total / MIN_MOVE_S + 1e-3);
    }

    #[test]
    fn a_longer_shift_costs_more() {
        let start = best(&chart("x x 3 x x x"));
        let near = best(&chart("x x 5 x x x"));
        let far = best(&chart("x x 12 x x x"));
        let to_near = move_cost(&start, &near, 0.5, Neck::GUITAR);
        let to_far = move_cost(&start, &far, 0.5, Neck::GUITAR);
        assert_eq!(to_near.shift_frets, 2);
        assert_eq!(to_far.shift_frets, 9);
        assert!(to_far.total > to_near.total);
    }

    #[test]
    fn fingers_staying_down_are_not_placed_again() {
        let c = best(&chart("x 3 2 0 1 0"));
        // Am: index and middle stay, the ring moves.
        let am = shape_fingerings(&chart("x 0 2 2 1 0"), Neck::GUITAR)
            .into_iter()
            .find(|fingering| fingers_of(fingering) == vec![0, 2, 3, 1, 0])
            .unwrap_or_else(|| best(&chart("x 0 2 2 1 0")));
        let movement = move_cost(&c, &am, 0.5, Neck::GUITAR);
        assert_eq!(movement.placed, 1);
        assert_eq!(movement.lifted, 0);
    }

    // --- String skips -------------------------------------------------------

    #[test]
    fn neighbouring_strings_are_no_skip() {
        assert_eq!(
            skip_cost(&[3], &[3], 0.1, Neck::GUITAR),
            SkipCost::default()
        );
        assert_eq!(
            skip_cost(&[3], &[4], 0.1, Neck::GUITAR),
            SkipCost::default()
        );
        // The nearest two decide: from the double stop's 3 to 2.
        assert_eq!(
            skip_cost(&[3, 6], &[2], 0.1, Neck::GUITAR),
            SkipCost::default()
        );
    }

    #[test]
    fn a_wider_skip_in_less_time_costs_more() {
        let one = skip_cost(&[1], &[3], 0.25, Neck::GUITAR);
        let three = skip_cost(&[1], &[5], 0.25, Neck::GUITAR);
        assert_eq!((one.strings, three.strings), (1, 3));
        assert!(three.total > one.total && one.total > 0.0);
        let faster = skip_cost(&[1], &[3], 0.125, Neck::GUITAR);
        assert!((faster.total - 2.0 * one.total).abs() < 1e-4);
        // Downwards the same as upwards.
        assert_eq!(skip_cost(&[5], &[1], 0.25, Neck::GUITAR), three);
    }

    #[test]
    fn a_bass_skip_weighs_half() {
        let guitar = skip_cost(&[1], &[3], 0.25, Neck::GUITAR);
        let bass = skip_cost(&[1], &[3], 0.25, Neck::BASS);
        assert_eq!(bass.strings, guitar.strings);
        assert!((bass.total - guitar.total / 2.0).abs() < 1e-4);
        // Open strings: the double stop's skip is all it costs.
        let apart = Shape::new(vec![
            ShapeNote { string: 1, fret: 0 },
            ShapeNote { string: 3, fret: 0 },
        ]);
        let on_bass = shape_fingerings(&apart, Neck::BASS).remove(0);
        assert_eq!(on_bass.cost.skipped, 1);
        assert!((on_bass.cost.total - DOUBLE_STOP_SKIP_COST / 2.0).abs() < 1e-4);
    }

    #[test]
    fn strummed_chords_are_no_skip() {
        assert!(is_picked(&[2]) && is_picked(&[2, 5]) && !is_picked(&[1, 2, 3]));
        assert_eq!(
            skip_cost(&[1], &[4, 5, 6], 0.1, Neck::GUITAR),
            SkipCost::default()
        );
        assert_eq!(
            skip_cost(&[1, 2, 3], &[6], 0.1, Neck::GUITAR),
            SkipCost::default()
        );
        assert_eq!(skip_cost(&[], &[6], 0.1, Neck::GUITAR), SkipCost::default());
    }

    // --- Sequences ----------------------------------------------------------

    fn event(frets: &str, index: usize, seconds: f32) -> ShapeEvent {
        let shape = chart(frets);
        let struck: Vec<u8> = shape.notes().iter().map(|note| note.string).collect();
        ShapeEvent {
            bar: MeasureIndex(0),
            onset: u32::try_from(index).unwrap_or(0) * 240,
            seconds,
            attacks: u8::try_from(struck.len()).unwrap_or(0),
            struck,
            shape,
        }
    }

    fn events(shapes: &[&str], seconds_apart: f32) -> Vec<ShapeEvent> {
        shapes
            .iter()
            .enumerate()
            .map(|(index, frets)| event(frets, index, index as f32 * seconds_apart))
            .collect()
    }

    fn path_cost(beats: &[BeatEffort]) -> f32 {
        beats.iter().map(|beat| beat.total).sum()
    }

    #[test]
    fn a_run_in_one_position_takes_one_finger_per_fret() {
        let run = ["x x 5 x x x", "x x 6 x x x", "x x 7 x x x", "x x 8 x x x"];
        let beats = sequence_effort(&events(&run, 0.125), Neck::GUITAR);
        let fingers: Vec<u8> = beats.iter().map(|beat| beat.fingering.notes[0].1).collect();
        assert_eq!(fingers, vec![1, 2, 3, 4]);
        assert!(beats.iter().all(|beat| beat.movement.shift_frets == 0));
    }

    #[test]
    fn jumping_around_the_neck_is_harder_than_staying() {
        let staying = ["x x 5 x x x", "x x 7 x x x", "x x 5 x x x", "x x 7 x x x"];
        let jumping = ["x x 1 x x x", "x x 12 x x x", "x x 1 x x x", "x x 12 x x x"];
        let neck = Neck::GUITAR;
        let calm = path_cost(&sequence_effort(&events(&staying, 0.25), neck));
        let wild = path_cost(&sequence_effort(&events(&jumping, 0.25), neck));
        assert!(wild > calm, "{wild} vs {calm}");
    }

    #[test]
    fn the_same_run_faster_is_harder() {
        let run = ["x x 5 x x x", "x 7 x x x x", "x x 7 x x x", "x 5 x x x x"];
        let neck = Neck::GUITAR;
        let slow = path_cost(&sequence_effort(&events(&run, 0.5), neck));
        let fast = path_cost(&sequence_effort(&events(&run, 0.1), neck));
        assert!(fast > slow);
    }

    #[test]
    fn open_strings_between_shapes_give_the_hand_time() {
        let neck = Neck::GUITAR;
        let direct = sequence_effort(&events(&["x x 2 x x x", "x x 9 x x x"], 0.2), neck);
        // The open string on the same string: no skip either.
        let with_open = sequence_effort(
            &events(&["x x 2 x x x", "x x 0 x x x", "x x 9 x x x"], 0.2),
            neck,
        );
        assert_eq!(with_open[1].total, 0.0);
        assert!(with_open[2].movement.total < direct[1].movement.total);
    }

    #[test]
    fn chord_changes_keep_common_fingers() {
        // C → Am → C: the path keeps the index and middle down.
        let beats = sequence_effort(
            &events(&["x 3 2 0 1 0", "x 0 2 2 1 0", "x 3 2 0 1 0"], 0.5),
            Neck::GUITAR,
        );
        assert_eq!(fingers_of(&beats[1].fingering), vec![0, 2, 3, 1, 0]);
        assert_eq!(beats[1].movement.placed, 1);
    }

    #[test]
    fn skipping_strings_is_harder_than_crossing_to_the_next() {
        let neck = Neck::GUITAR;
        let crossing = ["x x 5 x x x", "x x x 5 x x", "x x 5 x x x", "x x x 5 x x"];
        let skipping = ["x x 5 x x x", "x x x x x 5", "x x 5 x x x", "x x x x x 5"];
        let calm = sequence_effort(&events(&crossing, 0.125), neck);
        let wild = sequence_effort(&events(&skipping, 0.125), neck);
        assert!(calm.iter().all(|beat| beat.skip == SkipCost::default()));
        assert_eq!(
            wild.iter()
                .map(|beat| beat.skip.strings)
                .collect::<Vec<_>>(),
            vec![0, 2, 2, 2]
        );
        assert!(path_cost(&wild) > path_cost(&calm));
        // Open strings are picked too.
        let open = sequence_effort(&events(&["0 x x x x x", "x x x x x 0"], 0.25), neck);
        assert_eq!(open[1].skip.strings, 4);
        assert!(open[1].total > 0.0);
    }

    #[test]
    fn a_strum_ends_the_chain_and_held_notes_keep_it() {
        let neck = Neck::GUITAR;
        let strummed = sequence_effort(
            &events(&["0 x x x x x", "x 3 2 0 1 0", "x x x x x 0"], 0.25),
            neck,
        );
        assert_eq!(strummed[2].skip, SkipCost::default());
        // A beat of tied notes only strikes nothing: the pick stays on the
        // low E and the jump to the high E counts from it.
        let mut held = events(&["0 x x x x x", "x x x 2 x x", "x x x x x 0"], 0.25);
        held[1].struck.clear();
        let beats = sequence_effort(&held, neck);
        assert_eq!(beats[2].skip.strings, 4);
    }

    #[test]
    fn dead_notes_move_the_pick_and_a_jump_into_them_is_free() {
        let neck = Neck::GUITAR;
        // Low E, x on the A, the D: crossing string by string.
        let mut riff = events(&["0 x x x x x", "x x x x x x", "x x 2 x x x"], 0.125);
        riff[1].struck = vec![2];
        let beats = sequence_effort(&riff, neck);
        assert_eq!(beats[2].skip, SkipCost::default());
        // Low E, then x on the B: free, then the G next to it.
        let mut riff = events(&["0 x x x x x", "x x x x x x", "x x x 2 x x"], 0.125);
        riff[1].struck = vec![5];
        let beats = sequence_effort(&riff, neck);
        assert_eq!(beats[1].skip, SkipCost::default());
        assert_eq!(beats[2].skip, SkipCost::default());
    }

    // --- Summaries ----------------------------------------------------------

    #[test]
    fn the_track_score_is_the_ninetieth_percentile() {
        let values = [1.0, 1.0, 2.0, 2.0, 2.0, 3.0, 3.0, 4.0, 4.5, 9.0];
        assert_eq!(percentile(values.iter().copied(), 0.9), 4.5);
        assert_eq!(percentile([5.0].into_iter(), 0.9), 5.0);
        assert_eq!(percentile(std::iter::empty(), 0.9), 0.0);
    }

    #[test]
    fn bars_average_their_beats_and_drivers_add_up() {
        let mut track = events(&["1 3 3 2 1 1", "1 3 3 2 1 1", "x x 5 x x x"], 0.5);
        track[2].bar = MeasureIndex(1);
        track[2].onset = 0;
        let clock = Clock::new(&[], 120.0);
        let beats = sequence_effort(&track, Neck::GUITAR);
        let summary = summarize(&track, beats, &clock);
        assert_eq!(summary.bars.len(), 2);
        assert_eq!(summary.bars[0].beats, 2);
        assert_eq!(summary.bars[0].attacks, 12);
        assert_eq!(summary.hardest_bar, Some(MeasureIndex(0)));
        assert!((summary.drivers.barre_share - 2.0 / 3.0).abs() < 1e-4);
        assert_eq!(summary.drivers.widest_span_frets, 2);
        // 12 notes in a 2 s bar (4 quarters at 120 bpm).
        assert!((summary.drivers.peak_notes_per_second - 6.0).abs() < 1e-4);
        assert!(summary.score >= summary.bars[1].mean);
    }

    #[test]
    fn skips_are_counted_and_dead_notes_are_no_beats() {
        // D, x on the A, high E: the jump from the A counts, and a double
        // stop with strings between counts too.
        let mut track = events(
            &["x x 2 x x x", "x x x x x x", "x x x x x 0", "x 3 x x x 3"],
            0.5,
        );
        track[1].struck = vec![2];
        let clock = Clock::new(&[], 120.0);
        let beats = sequence_effort(&track, Neck::GUITAR);
        assert_eq!(beats[2].skip.strings, 3);
        let summary = summarize(&track, beats, &clock);
        assert_eq!(summary.bars[0].beats, 3);
        assert_eq!(summary.beats.len(), 3);
        // 2 skips in a 2 s bar.
        assert!((summary.drivers.skips_per_minute - 60.0).abs() < 1e-4);
    }

    #[test]
    fn the_clock_follows_tempo_changes() {
        let def = |index: u16, tempo: Option<f32>| MeasureDef {
            index: MeasureIndex(index),
            tempo,
            time_signature: None,
            key_signature: None,
            marker: None,
            navigation: Vec::new(),
            tick_resolution: 960,
            duration_ticks: 3840,
            barline_left: None,
            barline_right: None,
            gp_beams: None,
            gp_fermatas: Vec::new(),
            gp_free_time: false,
        };
        let clock = Clock::new(&[def(0, None), def(1, Some(60.0))], 120.0);
        assert_eq!(clock.at(MeasureIndex(0), 960), 0.5);
        assert_eq!(clock.at(MeasureIndex(1), 960), 3.0);
        assert_eq!(clock.length(MeasureIndex(1)), 4.0);
        // Past the timeline: 4 quarters at the default tempo.
        assert_eq!(clock.at(MeasureIndex(2), 0), 6.0);
    }
}
