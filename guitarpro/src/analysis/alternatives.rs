//! Chord alternatives (Roadmap-web 19.2): other ways to play a chord as it
//! is written, ranked by the fretting-hand effort of [`super::effort`].
//!
//! - **Same notes** ([`Alternatives::same_notes`]): the written pitches,
//!   each on another string and fret. The sound doesn't change; an
//!   arpeggio's notes keep their order, since each written note is moved
//!   (the answer lists them in the order asked).
//! - **Other voicings** ([`Alternatives::voicings`]): the same chord (its
//!   root, its tones, its bass) with other notes or octaves. For block
//!   chords only: an arpeggio's melody would change.
//!
//! An arpeggio is one shape, all its notes held. A candidate's effort is
//! its cheapest fingering's shape cost plus the moves from the chord before
//! and to the chord after as they are written, each in the time between
//! the onsets. Frets stop at [`FRET_LIMIT`] on the neck, capo included.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::analysis::effort::{
    MAX_SPAN_MM, Neck, Shape, ShapeFingering, ShapeNote, move_cost, shape_fingerings, skip_cost,
};

/// The highest fret on the neck, capo included.
pub const FRET_LIMIT: u8 = 24;
/// Alternatives kept in each list (the written chord comes on top of them).
pub const MAX_ALTERNATIVES: usize = 8;
/// The most strings an instrument may have.
pub const MAX_STRINGS: usize = 12;
/// A voicing's fretted notes sit within this many frets above its lowest.
const VOICING_WINDOW: u8 = 4;

/// A note in tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TabNote {
    /// 1 = the lowest string.
    pub string: u8,
    /// As written: from the capo, 0 = the open string.
    pub fret: u8,
}

/// The chord the notes make, for the other voicings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChordSpec {
    /// Pitch class (0 = C).
    pub root: u8,
    /// Every pitch class of the chord, the root included. A voicing uses
    /// only these, and at least the root and the written pitch classes.
    pub tones: Vec<u8>,
    /// The bass of a slash chord (pitch class); `None`: the root.
    #[serde(default)]
    pub bass: Option<u8>,
    /// Every note struck together: only then are other voicings offered.
    pub block: bool,
}

/// The chord before or after, as written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Neighbour {
    pub notes: Vec<TabNote>,
    /// Between its onset and the chord's (seconds).
    pub seconds: f32,
}

/// What `POST /api/chords/alternatives` asks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlternativesRequest {
    /// Open-string MIDI pitches, the lowest string first.
    pub tuning: Vec<i32>,
    #[serde(default)]
    pub capo: u8,
    /// The chord as written (an arpeggio's notes, each once).
    pub notes: Vec<TabNote>,
    pub chord: ChordSpec,
    #[serde(default)]
    pub before: Option<Neighbour>,
    #[serde(default)]
    pub after: Option<Neighbour>,
}

/// A note of an alternative, with the finger that frets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AlternativeNote {
    pub string: u8,
    /// From the capo, as written.
    pub fret: u8,
    /// 1 = index … 4 = pinky; 0 = open (or no fingering in reach).
    pub finger: u8,
}

/// A barre of an alternative.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AlternativeBarre {
    pub finger: u8,
    /// From the capo, as written.
    pub fret: u8,
    pub low_string: u8,
    pub high_string: u8,
}

/// One way to play the chord.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alternative {
    /// Same notes: each written note where it moves, in the order asked.
    /// Other voicings: by string, from the lowest.
    pub notes: Vec<AlternativeNote>,
    pub barres: Vec<AlternativeBarre>,
    /// The cheapest fingering's shape cost.
    pub shape: f32,
    /// The moves from the chord before and to the chord after, past what
    /// the neighbours cost alone.
    pub moves: f32,
    pub total: f32,
    /// No fingering in reach (as a written tab error may be).
    pub impossible: bool,
    /// Where the index finger is (from the capo, as written), one fret per
    /// finger from the lowest finger pressing; `None`: open strings only.
    pub position: Option<u8>,
    /// The chord as written.
    pub written: bool,
}

/// The answer: two lists, cheapest first.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alternatives {
    /// The written chord is always among them.
    pub same_notes: Vec<Alternative>,
    /// Empty for an arpeggio.
    pub voicings: Vec<Alternative>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AlternativesError {
    #[error("the tuning needs 1 to {MAX_STRINGS} strings, MIDI pitches 0–127")]
    Tuning,
    #[error("a capo at fret {0} is past fret {FRET_LIMIT}")]
    Capo(u8),
    #[error("the chord has no notes")]
    NoNotes,
    #[error("string {string} fret {fret} isn't on this instrument")]
    Note { string: u8, fret: u8 },
    #[error("a chord's root and tones are pitch classes, 0–11")]
    Chord,
}

/// The instrument the shapes are on.
pub(crate) struct Fretboard {
    pub(crate) tuning: Vec<i32>,
    pub(crate) capo: u8,
    pub(crate) neck: Neck,
}

impl Fretboard {
    pub(crate) fn pitch(&self, note: TabNote) -> i32 {
        self.tuning[usize::from(note.string - 1)] + i32::from(self.capo) + i32::from(note.fret)
    }

    /// Where a written note is on the neck (capo added; 0 stays open).
    pub(crate) fn on_neck(&self, note: TabNote) -> ShapeNote {
        ShapeNote {
            string: note.string,
            fret: if note.fret == 0 {
                0
            } else {
                note.fret + self.capo
            },
        }
    }

    pub(crate) fn written(&self, fret: u8) -> u8 {
        if fret == 0 { 0 } else { fret - self.capo }
    }

    /// The highest written fret.
    pub(crate) fn top(&self) -> u8 {
        FRET_LIMIT - self.capo
    }

    /// Where `pitch` is written on `string`, if within the frets.
    pub(crate) fn fret_for(&self, string: u8, pitch: i32) -> Option<u8> {
        let open = self.tuning[usize::from(string - 1)] + i32::from(self.capo);
        u8::try_from(pitch - open)
            .ok()
            .filter(|fret| *fret <= self.top())
    }

    pub(crate) fn strings(&self) -> u8 {
        u8::try_from(self.tuning.len()).unwrap_or(u8::MAX)
    }

    /// Whether the fretted notes of `notes` are within a hand's reach.
    pub(crate) fn in_reach(&self, notes: &[TabNote]) -> bool {
        let frets = notes
            .iter()
            .filter(|note| note.fret > 0)
            .map(|note| note.fret + self.capo);
        let (low, high) = frets.fold((u8::MAX, 0), |(low, high), fret| {
            (low.min(fret), high.max(fret))
        });
        low > high || self.neck.distance_mm(low, high) <= MAX_SPAN_MM
    }
}

/// The chord's fingerings from a neighbour's fingerings: the cheapest
/// move, past the neighbour's own cheapest shape. And the neighbours'
/// strings, for the picking hand's string skips.
pub(crate) struct Context {
    before: Option<(Vec<ShapeFingering>, f32)>,
    after: Option<(Vec<ShapeFingering>, f32)>,
    before_strings: Option<(Vec<u8>, f32)>,
    after_strings: Option<(Vec<u8>, f32)>,
    neck: Neck,
}

impl Context {
    pub(crate) fn new(
        board: &Fretboard,
        before: &Option<Neighbour>,
        after: &Option<Neighbour>,
    ) -> Self {
        let fingerings = |neighbour: &Option<Neighbour>| {
            let neighbour = neighbour.as_ref()?;
            let notes: Vec<ShapeNote> = neighbour
                .notes
                .iter()
                .filter(|note| valid_note(board, **note))
                .map(|note| board.on_neck(*note))
                .collect();
            let shape = Shape::new(notes);
            // Open strings leave the hand free (as `sequence_effort` has it).
            shape
                .is_fretted()
                .then(|| (shape_fingerings(&shape, board.neck), neighbour.seconds))
        };
        let strings = |neighbour: &Option<Neighbour>| {
            let neighbour = neighbour.as_ref()?;
            let mut strings: Vec<u8> = neighbour
                .notes
                .iter()
                .filter(|note| valid_note(board, **note))
                .map(|note| note.string)
                .collect();
            strings.sort_unstable();
            strings.dedup();
            Some((strings, neighbour.seconds))
        };
        Self {
            before: fingerings(before),
            after: fingerings(after),
            before_strings: strings(before),
            after_strings: strings(after),
            neck: board.neck,
        }
    }

    /// The string skip from the notes before into notes on `strings`.
    pub(crate) fn skip_in(&self, strings: &[u8]) -> f32 {
        self.before_strings
            .as_ref()
            .map_or(0.0, |(before, seconds)| {
                skip_cost(before, strings, *seconds, self.neck).total
            })
    }

    /// The string skip from notes on `strings` to the notes after.
    pub(crate) fn skip_out(&self, strings: &[u8]) -> f32 {
        self.after_strings.as_ref().map_or(0.0, |(after, seconds)| {
            skip_cost(strings, after, *seconds, self.neck).total
        })
    }

    /// The moves into and out of `fingering`.
    fn moves(&self, fingering: &ShapeFingering, neck: Neck) -> f32 {
        self.move_in(fingering, neck) + self.move_out(fingering, neck)
    }

    /// The move from the chord before into `fingering`.
    pub(crate) fn move_in(&self, fingering: &ShapeFingering, neck: Neck) -> f32 {
        Self::extra(&self.before, fingering, true, neck)
    }

    /// The move from `fingering` to the chord after.
    pub(crate) fn move_out(&self, fingering: &ShapeFingering, neck: Neck) -> f32 {
        Self::extra(&self.after, fingering, false, neck)
    }

    /// The cheapest move between `fingering` and a neighbour, past what
    /// the neighbour costs alone.
    fn extra(
        side: &Option<(Vec<ShapeFingering>, f32)>,
        fingering: &ShapeFingering,
        into: bool,
        neck: Neck,
    ) -> f32 {
        let Some((neighbours, seconds)) = side else {
            return 0.0;
        };
        let alone = neighbours
            .iter()
            .map(|other| other.cost.total)
            .fold(f32::INFINITY, f32::min);
        let with_move = neighbours
            .iter()
            .map(|other| {
                let step = if into {
                    move_cost(other, fingering, *seconds, neck)
                } else {
                    move_cost(fingering, other, *seconds, neck)
                };
                other.cost.total + step.total
            })
            .fold(f32::INFINITY, f32::min);
        if with_move.is_finite() {
            (with_move - alone).max(0.0)
        } else {
            0.0
        }
    }
}

pub(crate) fn valid_note(board: &Fretboard, note: TabNote) -> bool {
    note.string >= 1 && note.string <= board.strings() && note.fret <= board.top()
}

/// The alternatives to the chord `request` describes.
pub fn chord_alternatives(
    request: &AlternativesRequest,
) -> Result<Alternatives, AlternativesError> {
    if request.tuning.is_empty()
        || request.tuning.len() > MAX_STRINGS
        || request
            .tuning
            .iter()
            .any(|pitch| !(0..=127).contains(pitch))
    {
        return Err(AlternativesError::Tuning);
    }
    if request.capo > FRET_LIMIT {
        return Err(AlternativesError::Capo(request.capo));
    }
    let board = Fretboard {
        tuning: request.tuning.clone(),
        capo: request.capo,
        neck: Neck::for_tuning(&request.tuning),
    };
    // A written fret past the limit is still the chord as written.
    if let Some(bad) = request
        .notes
        .iter()
        .find(|note| note.string < 1 || note.string > board.strings())
    {
        return Err(AlternativesError::Note {
            string: bad.string,
            fret: bad.fret,
        });
    }
    let chord = &request.chord;
    if chord.root > 11
        || chord.tones.iter().any(|tone| *tone > 11)
        || chord.bass.is_some_and(|bass| bass > 11)
    {
        return Err(AlternativesError::Chord);
    }
    let mut written: Vec<TabNote> = Vec::new();
    for note in &request.notes {
        if !written.contains(note) {
            written.push(*note);
        }
    }
    if written.is_empty() {
        return Err(AlternativesError::NoNotes);
    }

    let context = Context::new(&board, &request.before, &request.after);
    let mut ranker = Ranker {
        board: &board,
        context: &context,
        cache: HashMap::new(),
    };

    // Same notes: each written note on another string.
    let pitches: Vec<i32> = written.iter().map(|note| board.pitch(*note)).collect();
    let mut placed = vec![TabNote { string: 0, fret: 0 }; written.len()];
    let mut layouts: Vec<Vec<TabNote>> = Vec::new();
    let mut seen: HashSet<Vec<TabNote>> = HashSet::new();
    place_notes(&board, &pitches, 0, &mut placed, &mut layouts, &mut seen);
    let written_key = sorted(&written);
    let mut same_notes = Vec::new();
    let mut written_alternative = None;
    for layout in layouts {
        let is_written = sorted(&layout) == written_key;
        let alternative = ranker.rank(&layout, is_written);
        if is_written {
            written_alternative = Some(alternative);
        } else {
            same_notes.push(alternative);
        }
    }
    // Two notes on one string, a fret past the limit: still listed.
    let written_alternative = written_alternative.unwrap_or_else(|| ranker.rank(&written, true));
    same_notes.sort_by(cheapest);
    same_notes.truncate(MAX_ALTERNATIVES);
    same_notes.push(written_alternative);
    same_notes.sort_by(cheapest);
    // Each request note where it moves, duplicates included.
    for alternative in &mut same_notes {
        alternative.notes = request
            .notes
            .iter()
            .filter_map(|note| written.iter().position(|other| other == note))
            .map(|index| alternative.notes[index])
            .collect();
    }

    let voicings = if chord.block {
        let mut found: Vec<Alternative> = other_voicings(&board, chord, &written, &pitches)
            .iter()
            .map(|voicing| ranker.rank(voicing, false))
            .collect();
        found.sort_by(cheapest);
        // The cheapest at each hand position: places on the neck, not
        // variants of one.
        let mut positions = HashSet::new();
        found.retain(|voicing| !voicing.impossible && positions.insert(voicing.position));
        found.truncate(MAX_ALTERNATIVES);
        found
    } else {
        Vec::new()
    };

    Ok(Alternatives {
        same_notes,
        voicings,
    })
}

pub(crate) fn sorted(notes: &[TabNote]) -> Vec<TabNote> {
    let mut notes = notes.to_vec();
    notes.sort_unstable();
    notes
}

/// Possible before impossible, then by effort, then the written one first.
fn cheapest(left: &Alternative, right: &Alternative) -> std::cmp::Ordering {
    left.impossible
        .cmp(&right.impossible)
        .then(left.total.total_cmp(&right.total))
        .then(right.written.cmp(&left.written))
}

/// Puts each of `pitches` (from `index` on) on a string not taken yet,
/// within reach; each layout once (unisons swapped are the same).
pub(crate) fn place_notes(
    board: &Fretboard,
    pitches: &[i32],
    index: usize,
    placed: &mut [TabNote],
    layouts: &mut Vec<Vec<TabNote>>,
    seen: &mut HashSet<Vec<TabNote>>,
) {
    if index == pitches.len() {
        if seen.insert(sorted(placed)) {
            layouts.push(placed.to_vec());
        }
        return;
    }
    for string in 1..=board.strings() {
        if placed[..index].iter().any(|note| note.string == string) {
            continue;
        }
        let Some(fret) = board.fret_for(string, pitches[index]) else {
            continue;
        };
        placed[index] = TabNote { string, fret };
        if board.in_reach(&placed[..=index]) {
            place_notes(board, pitches, index + 1, placed, layouts, seen);
        }
    }
}

/// The same chord with other notes: only its tones, all the written ones
/// and the root among them, its bass lowest; as many notes as
/// written or one more (fewer would thin it); never the written pitches
/// again.
fn other_voicings(
    board: &Fretboard,
    chord: &ChordSpec,
    written: &[TabNote],
    pitches: &[i32],
) -> Vec<Vec<TabNote>> {
    let tones: BTreeSet<u8> = chord.tones.iter().copied().chain([chord.root]).collect();
    let mut required: BTreeSet<u8> = pitches.iter().map(|pitch| pitch_class(*pitch)).collect();
    required.insert(chord.root);
    if !required.is_subset(&tones) {
        return Vec::new();
    }
    let bass = chord.bass.unwrap_or(chord.root);
    let strings = usize::from(board.strings());
    let fewest = required.len().max(written.len()).max(2);
    let most = (written.len() + 1).min(strings);
    let mut written_pitches = pitches.to_vec();
    written_pitches.sort_unstable();

    let check = VoicingCheck {
        board,
        tones: &tones,
        required: &required,
        bass,
        fewest,
        most,
        written_pitches: &written_pitches,
    };
    let mut found = Vec::new();
    // Each voicing once: by its lowest fretted fret (`None`: open strings).
    let lowest_frets = std::iter::once(None).chain((1..=board.top()).map(Some));
    for lowest in lowest_frets {
        let mut chosen: Vec<TabNote> = Vec::new();
        voice_strings(&check, lowest, 1, &mut chosen, &mut found);
    }
    found
}

struct VoicingCheck<'a> {
    board: &'a Fretboard,
    tones: &'a BTreeSet<u8>,
    required: &'a BTreeSet<u8>,
    bass: u8,
    fewest: usize,
    most: usize,
    written_pitches: &'a [i32],
}

impl VoicingCheck<'_> {
    fn accepts(&self, notes: &[TabNote], lowest: Option<u8>) -> bool {
        if notes.len() < self.fewest || notes.len() > self.most {
            return false;
        }
        let fretted_low = notes
            .iter()
            .filter(|note| note.fret > 0)
            .map(|note| note.fret)
            .min();
        if fretted_low != lowest {
            return false;
        }
        let mut pitches: Vec<i32> = notes.iter().map(|note| self.board.pitch(*note)).collect();
        pitches.sort_unstable();
        let classes: BTreeSet<u8> = pitches.iter().map(|pitch| pitch_class(*pitch)).collect();
        classes.is_superset(self.required)
            && pitch_class(pitches[0]) == self.bass
            && pitches != self.written_pitches
    }
}

/// Chooses a note (or none) on each string from `string` up: open, or a
/// fret from `lowest` to [`VOICING_WINDOW`] above it, a chord tone.
fn voice_strings(
    check: &VoicingCheck,
    lowest: Option<u8>,
    string: u8,
    chosen: &mut Vec<TabNote>,
    found: &mut Vec<Vec<TabNote>>,
) {
    if string > check.board.strings() {
        if check.accepts(chosen, lowest) {
            found.push(chosen.clone());
        }
        return;
    }
    // Not enough strings left for the fewest notes.
    let left = usize::from(check.board.strings() - string) + 1;
    if chosen.len() + left < check.fewest {
        return;
    }
    voice_strings(check, lowest, string + 1, chosen, found);
    if chosen.len() == check.most {
        return;
    }
    let mut frets = vec![0u8];
    if let Some(low) = lowest {
        let high = low.saturating_add(VOICING_WINDOW).min(check.board.top());
        frets.extend(low..=high);
    }
    for fret in frets {
        let note = TabNote { string, fret };
        if !check.tones.contains(&pitch_class(check.board.pitch(note))) {
            continue;
        }
        chosen.push(note);
        voice_strings(check, lowest, string + 1, chosen, found);
        chosen.pop();
    }
}

fn pitch_class(pitch: i32) -> u8 {
    u8::try_from(pitch.rem_euclid(12)).unwrap_or(0)
}

/// Costs layouts, each shape's fingerings computed once.
struct Ranker<'a> {
    board: &'a Fretboard,
    context: &'a Context,
    cache: HashMap<Shape, Vec<ShapeFingering>>,
}

impl Ranker<'_> {
    /// `notes` with the fingering that costs least with its moves.
    fn rank(&mut self, notes: &[TabNote], written: bool) -> Alternative {
        let board = self.board;
        let shape = Shape::new(notes.iter().map(|note| board.on_neck(*note)).collect());
        let fingerings = self
            .cache
            .entry(shape.clone())
            .or_insert_with(|| shape_fingerings(&shape, board.neck));
        let best = fingerings
            .iter()
            .map(|fingering| {
                let moves = self.context.moves(fingering, board.neck);
                (fingering, moves, fingering.cost.total + moves)
            })
            .min_by(|left, right| left.2.total_cmp(&right.2));
        let Some((fingering, moves, total)) = best else {
            // `shape_fingerings` always gives one; never reached.
            return Alternative {
                notes: notes.iter().map(|note| finger_note(*note, 0)).collect(),
                barres: Vec::new(),
                shape: 0.0,
                moves: 0.0,
                total: 0.0,
                impossible: true,
                position: None,
                written,
            };
        };
        let finger_of = |note: &TabNote| {
            let on_neck = board.on_neck(*note);
            fingering
                .notes
                .iter()
                .find(|(shape_note, _)| *shape_note == on_neck)
                .map_or(0, |(_, finger)| *finger)
        };
        Alternative {
            notes: notes
                .iter()
                .map(|note| finger_note(*note, finger_of(note)))
                .collect(),
            barres: fingering
                .barres
                .iter()
                .map(|barre| AlternativeBarre {
                    finger: barre.finger,
                    fret: board.written(barre.fret),
                    low_string: barre.low_string,
                    high_string: barre.high_string,
                })
                .collect(),
            shape: fingering.cost.total,
            moves,
            total,
            impossible: fingering.cost.impossible,
            position: fingering
                .position()
                .map(|fret| fret.saturating_sub(board.capo)),
            written,
        }
    }
}

fn finger_note(note: TabNote, finger: u8) -> AlternativeNote {
    AlternativeNote {
        string: note.string,
        fret: note.fret,
        finger,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STANDARD: [i32; 6] = [40, 45, 50, 55, 59, 64];

    fn tab(notes: &[(u8, u8)]) -> Vec<TabNote> {
        notes
            .iter()
            .map(|(string, fret)| TabNote {
                string: *string,
                fret: *fret,
            })
            .collect()
    }

    /// Frets from the lowest string, `None` = not played ("x 3 2 0 1 0").
    fn shape(frets: &str) -> Vec<TabNote> {
        frets
            .split_whitespace()
            .zip(1u8..)
            .filter_map(|(fret, string)| fret.parse().ok().map(|fret| TabNote { string, fret }))
            .collect()
    }

    fn chord(root: u8, intervals: &[u8], block: bool) -> ChordSpec {
        ChordSpec {
            root,
            tones: intervals
                .iter()
                .map(|interval| (root + interval) % 12)
                .collect(),
            bass: None,
            block,
        }
    }

    fn request(notes: Vec<TabNote>, chord: ChordSpec) -> AlternativesRequest {
        AlternativesRequest {
            tuning: STANDARD.to_vec(),
            capo: 0,
            notes,
            chord,
            before: None,
            after: None,
        }
    }

    fn alternatives(request: &AlternativesRequest) -> Alternatives {
        match chord_alternatives(request) {
            Ok(found) => found,
            Err(error) => panic!("{error}"),
        }
    }

    fn pitches_of(request: &AlternativesRequest, notes: &[AlternativeNote]) -> Vec<i32> {
        let mut pitches: Vec<i32> = notes
            .iter()
            .map(|note| {
                request.tuning[usize::from(note.string - 1)]
                    + i32::from(request.capo)
                    + i32::from(note.fret)
            })
            .collect();
        pitches.sort_unstable();
        pitches
    }

    const MAJOR: [u8; 3] = [0, 4, 7];

    #[test]
    fn the_same_notes_sound_the_same_and_the_written_one_is_listed_once() {
        // A C barre at fret 8: the open C sounds other octaves, so it isn't
        // there; but the same pitches lower on the neck are.
        let ask = request(shape("8 10 10 9 8 8"), chord(0, &MAJOR, true));
        let found = alternatives(&ask);
        let written_pitches = pitches_of(&ask, &found.same_notes[0].notes);
        assert!(found.same_notes.len() > 1);
        for alternative in &found.same_notes {
            assert_eq!(pitches_of(&ask, &alternative.notes), written_pitches);
            assert!(alternative.notes.iter().all(|note| note.fret <= FRET_LIMIT));
        }
        assert_eq!(
            found
                .same_notes
                .iter()
                .filter(|alternative| alternative.written)
                .count(),
            1
        );
        let costs: Vec<(bool, f32)> = found
            .same_notes
            .iter()
            .map(|alternative| (alternative.impossible, alternative.total))
            .collect();
        assert!(costs.windows(2).all(|pair| pair[0] <= pair[1]), "{costs:?}");
    }

    #[test]
    fn a_hard_shape_has_an_easier_one_with_the_same_notes() {
        // Three Gs an octave apart across frets 3 to 8 (a stretch): the
        // same pitches lie better elsewhere.
        let ask = request(shape("3 x 5 x 8 x"), chord(7, &MAJOR, true));
        let found = alternatives(&ask);
        let written = found
            .same_notes
            .iter()
            .find(|alternative| alternative.written)
            .map(|alternative| alternative.total);
        assert!(found.same_notes[0].total <= written.unwrap_or(f32::INFINITY));
        assert!(!found.same_notes[0].written);
    }

    #[test]
    fn same_notes_keep_the_order_asked() {
        // An arpeggio: low E, then the G string open, then the high E open.
        let notes = tab(&[(1, 0), (4, 0), (6, 0), (4, 0)]);
        let ask = request(notes, chord(4, &[0, 3, 7], false));
        let found = alternatives(&ask);
        for alternative in &found.same_notes {
            assert_eq!(alternative.notes.len(), 4);
            let pitch = |index: usize| {
                let note = alternative.notes[index];
                STANDARD[usize::from(note.string - 1)] + i32::from(note.fret)
            };
            assert_eq!([pitch(0), pitch(1), pitch(2), pitch(3)], [40, 55, 64, 55]);
            assert_eq!(alternative.notes[1], alternative.notes[3]);
        }
        assert!(
            found.voicings.is_empty(),
            "an arpeggio has no other voicing"
        );
    }

    #[test]
    fn other_voicings_are_the_same_chord_with_its_bass() {
        // Open C: x 3 2 0 1 0.
        let ask = request(shape("x 3 2 0 1 0"), chord(0, &MAJOR, true));
        let found = alternatives(&ask);
        assert!(!found.voicings.is_empty());
        let written = pitches_of(&ask, &found.same_notes[0].notes);
        for voicing in &found.voicings {
            let pitches = pitches_of(&ask, &voicing.notes);
            assert_ne!(pitches, written);
            assert_eq!(pitches[0].rem_euclid(12), 0, "C in the bass: {voicing:?}");
            let classes: BTreeSet<i32> = pitches.iter().map(|pitch| pitch.rem_euclid(12)).collect();
            assert_eq!(classes, BTreeSet::from([0, 4, 7]));
            assert!((5..=6).contains(&voicing.notes.len()));
            assert!(!voicing.written);
        }
        // One per hand position, low and high on the neck, all playable.
        let positions: Vec<Option<u8>> = found
            .voicings
            .iter()
            .map(|voicing| voicing.position)
            .collect();
        let distinct: BTreeSet<Option<u8>> = positions.iter().copied().collect();
        assert_eq!(distinct.len(), positions.len(), "{positions:?}");
        assert!(
            positions
                .iter()
                .any(|position| position.is_some_and(|fret| fret <= 3))
        );
        assert!(
            positions
                .iter()
                .any(|position| position.is_some_and(|fret| fret >= 12))
        );
        assert!(found.voicings.iter().all(|voicing| !voicing.impossible));
        assert!(found.voicings.len() <= MAX_ALTERNATIVES);
    }

    #[test]
    fn a_slash_chord_keeps_its_bass() {
        // C/G: 3 3 2 0 1 0.
        let mut spec = chord(0, &MAJOR, true);
        spec.bass = Some(7);
        let ask = request(shape("3 3 2 0 1 0"), spec);
        let found = alternatives(&ask);
        assert!(!found.voicings.is_empty());
        for voicing in &found.voicings {
            assert_eq!(pitches_of(&ask, &voicing.notes)[0].rem_euclid(12), 7);
        }
    }

    #[test]
    fn a_voicing_may_add_the_chords_missing_tone() {
        // C E only (fifthless), named C: a voicing may add the G.
        let ask = request(shape("x 3 2 x x x"), chord(0, &MAJOR, true));
        let found = alternatives(&ask);
        assert!(found.voicings.iter().any(|voicing| {
            pitches_of(&ask, &voicing.notes)
                .iter()
                .any(|pitch| pitch.rem_euclid(12) == 7)
        }));
        // Never a tone outside the chord.
        for voicing in &found.voicings {
            assert!(
                pitches_of(&ask, &voicing.notes)
                    .iter()
                    .all(|pitch| [0, 4, 7].contains(&pitch.rem_euclid(12)))
            );
        }
    }

    #[test]
    fn the_capo_moves_the_frets_not_the_limit() {
        // Capo 5, open-A shape written x 0 2 2 2 0 (sounds D).
        let mut ask = request(shape("x 0 2 2 2 0"), chord(2, &MAJOR, true));
        ask.capo = 5;
        let found = alternatives(&ask);
        for alternative in found.same_notes.iter().chain(&found.voicings) {
            assert!(
                alternative
                    .notes
                    .iter()
                    .all(|note| note.fret + 5 <= FRET_LIMIT)
            );
            for barre in &alternative.barres {
                assert!(barre.fret + 5 <= FRET_LIMIT);
            }
        }
        let written = found
            .same_notes
            .iter()
            .find(|alternative| alternative.written);
        assert!(written.is_some_and(|alternative| !alternative.impossible));
    }

    #[test]
    fn the_moves_from_the_neighbours_count() {
        // E (0 2 2 1 0 0) after an F barre at fret 1: the same E at fret 7
        // costs a long move from fret 1 in a short time.
        let mut ask = request(shape("0 2 2 1 0 0"), chord(4, &MAJOR, true));
        let alone = alternatives(&ask);
        ask.before = Some(Neighbour {
            notes: shape("1 3 3 2 1 1"),
            seconds: 0.25,
        });
        ask.after = Some(Neighbour {
            notes: shape("1 3 3 2 1 1"),
            seconds: 0.25,
        });
        let moved = alternatives(&ask);
        let written_moves = moved
            .same_notes
            .iter()
            .find(|alternative| alternative.written)
            .map_or(0.0, |alternative| alternative.moves);
        assert!(written_moves > 0.0);
        assert!(
            alone
                .same_notes
                .iter()
                .all(|alternative| alternative.moves == 0.0)
        );
        for alternative in &moved.same_notes {
            assert!((alternative.total - alternative.shape - alternative.moves).abs() < 1e-4);
        }
    }

    #[test]
    fn open_neighbours_leave_the_hand_free() {
        let mut ask = request(shape("0 2 2 1 0 0"), chord(4, &MAJOR, true));
        ask.before = Some(Neighbour {
            notes: shape("0 x x x x x"),
            seconds: 0.1,
        });
        let found = alternatives(&ask);
        assert!(
            found
                .same_notes
                .iter()
                .all(|alternative| alternative.moves == 0.0)
        );
    }

    #[test]
    fn two_notes_on_one_string_are_still_listed_as_written() {
        // An arpeggio up one string: 3 then 5 on the A string.
        let ask = request(tab(&[(2, 3), (2, 5), (3, 2)]), chord(0, &MAJOR, false));
        let found = alternatives(&ask);
        let written: Vec<&Alternative> = found
            .same_notes
            .iter()
            .filter(|alternative| alternative.written)
            .collect();
        assert_eq!(written.len(), 1);
        assert!(written[0].impossible);
        assert_eq!(
            found
                .same_notes
                .last()
                .map(|alternative| alternative.written),
            Some(true)
        );
        assert!(
            found
                .same_notes
                .iter()
                .any(|alternative| !alternative.impossible)
        );
    }

    #[test]
    fn fingers_and_barres_come_with_each_alternative() {
        let ask = request(shape("1 3 3 2 1 1"), chord(5, &MAJOR, true));
        let found = alternatives(&ask);
        let written = found
            .same_notes
            .iter()
            .find(|alternative| alternative.written);
        let Some(written) = written else {
            panic!("no written F");
        };
        assert_eq!(written.barres.len(), 1);
        assert_eq!(written.barres[0].fret, 1);
        assert_eq!(written.barres[0].finger, 1);
        assert!(written.notes.iter().all(|note| note.finger > 0));
    }

    #[test]
    fn requests_out_of_range_are_refused() {
        let good = request(shape("x 3 2 0 1 0"), chord(0, &MAJOR, true));
        let mut bad = good.clone();
        bad.tuning.clear();
        assert_eq!(chord_alternatives(&bad), Err(AlternativesError::Tuning));
        let mut bad = good.clone();
        bad.tuning[0] = 200;
        assert_eq!(chord_alternatives(&bad), Err(AlternativesError::Tuning));
        let mut bad = good.clone();
        bad.capo = 30;
        assert_eq!(chord_alternatives(&bad), Err(AlternativesError::Capo(30)));
        let mut bad = good.clone();
        bad.notes.push(TabNote { string: 7, fret: 0 });
        assert_eq!(
            chord_alternatives(&bad),
            Err(AlternativesError::Note { string: 7, fret: 0 })
        );
        let mut bad = good.clone();
        bad.notes.clear();
        assert_eq!(chord_alternatives(&bad), Err(AlternativesError::NoNotes));
        let mut bad = good;
        bad.chord.tones.push(12);
        assert_eq!(chord_alternatives(&bad), Err(AlternativesError::Chord));
    }

    #[test]
    fn a_chord_whose_notes_arent_its_tones_has_no_voicing() {
        let ask = request(shape("x 3 2 0 1 0"), chord(9, &[0, 3, 7], true));
        assert!(alternatives(&ask).voicings.is_empty());
    }

    #[test]
    fn a_bass_and_a_ukulele_work_too() {
        let mut bass = request(shape("3 5 x x"), chord(7, &[0, 7], true));
        bass.tuning = vec![28, 33, 38, 43];
        assert!(!alternatives(&bass).same_notes.is_empty());
        let mut ukulele = request(
            tab(&[(1, 0), (2, 0), (3, 0), (4, 3)]),
            chord(0, &MAJOR, true),
        );
        ukulele.tuning = vec![67, 60, 64, 69];
        let found = alternatives(&ukulele);
        assert!(!found.voicings.is_empty());
    }
}
