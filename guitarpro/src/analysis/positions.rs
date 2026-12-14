//! Other positions for a passage (Roadmap-web 20.3): the same notes, in
//! the same order, played elsewhere on the neck, with the fretting-hand
//! effort of [`super::effort`] and a finger for each note.
//!
//! The options, in this order:
//!
//! - **Best path**: the cheapest placement of every event anywhere on the
//!   neck (shapes plus the moves between them).
//! - **As written**, when it isn't the best path.
//! - **Open position**: fretted notes on frets 1–4, open strings anywhere.
//! - **Positions**, up the neck: with the index finger at fret N, the
//!   fretted notes on frets N to N+3, one fret of stretch either side
//!   (N−1 and N+4); open strings anywhere. A position where a note doesn't
//!   fit is not offered; two windows giving the same notes are one option,
//!   named by where the index finger mostly is; a place the best path or
//!   the written notes already show is listed again only when cheaper than
//!   them.
//!
//! Each option's effort takes in the move from the chord before the
//! passage and to the chord after it, as written. Linked notes
//! (hammer-on, pull-off, legato slide) stay together on one string: across
//! two events in a row any string will do as long as both share it; else
//! both keep their written string. Frets are as written: from the capo.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::analysis::alternatives::{
    AlternativeNote, Context, FRET_LIMIT, Fretboard, MAX_STRINGS, Neighbour, TabNote, place_notes,
    sorted, valid_note,
};
use crate::analysis::effort::{
    Neck, Shape, ShapeFingering, move_cost, shape_fingerings, skip_cost,
};

/// The most events a passage may have.
pub const MAX_EVENTS: usize = 256;
/// The placements of an event the best path picks from (the cheapest
/// shapes, the written one besides).
const BEST_PLACEMENTS: usize = 16;
/// The fingerings of each placement tried.
const FINGERINGS_PER_PLACEMENT: usize = 4;
/// The fretted notes of the open position sit on frets 1 to this.
const OPEN_TOP: u8 = 4;
/// Frets past the index finger's that a position reaches, stretch included.
const POSITION_REACH: u8 = 4;

/// Notes struck together in the passage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassageEvent {
    /// As written (each note once).
    pub notes: Vec<TabNote>,
    /// From the start of the passage.
    pub seconds: f32,
}

/// A note of the passage: its event, its place in that event's notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NoteRef {
    pub event: u16,
    pub note: u16,
}

/// Two notes played on one string (a hammer-on, a pull-off, a legato
/// slide): they move together or not at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub from: NoteRef,
    pub to: NoteRef,
}

/// What `POST /api/passage/positions` asks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassageRequest {
    /// Open-string MIDI pitches, the lowest string first.
    pub tuning: Vec<i32>,
    #[serde(default)]
    pub capo: u8,
    pub events: Vec<PassageEvent>,
    #[serde(default)]
    pub links: Vec<Link>,
    /// The chord before the passage, as written.
    #[serde(default)]
    pub before: Option<Neighbour>,
    /// The chord after the passage, as written.
    #[serde(default)]
    pub after: Option<Neighbour>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PositionKind {
    /// The cheapest path anywhere on the neck.
    Best,
    /// The passage as written.
    Written,
    /// Fretted notes on frets 1–4.
    Open,
    /// One hand position.
    Position,
}

/// One way to play the passage.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PassageOption {
    pub kind: PositionKind,
    /// Where the index finger is most of the time (from the capo, as
    /// written); `None`: open strings only.
    pub position: Option<u8>,
    /// Each event's notes, in the order asked, with their fingers.
    pub events: Vec<Vec<AlternativeNote>>,
    /// Shapes plus moves, the moves in and out included.
    pub total: f32,
    /// `total` per event.
    pub effort: f32,
    /// Hand moves to another position.
    pub shifts: u16,
    /// A shape out of reach somewhere (as a written tab error may be).
    pub impossible: bool,
    /// The passage as written (the best path may be too).
    pub written: bool,
    /// The cheapest option.
    pub cheapest: bool,
}

/// The answer, in the order of the module comment.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PassagePositions {
    pub options: Vec<PassageOption>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PositionsError {
    #[error("the tuning needs 1 to {MAX_STRINGS} strings, MIDI pitches 0–127")]
    Tuning,
    #[error("a capo at fret {0} is past fret {FRET_LIMIT}")]
    Capo(u8),
    #[error("the passage has no notes")]
    NoEvents,
    #[error("the passage has {0} events, at most {MAX_EVENTS}")]
    TooManyEvents(usize),
    #[error("event {0} has no notes")]
    EmptyEvent(usize),
    #[error("event {0} starts before the one ahead of it")]
    Time(usize),
    #[error("string {string} fret {fret} isn't on this instrument")]
    Note { string: u8, fret: u8 },
    #[error("a link names a note the passage doesn't have")]
    Link,
}

/// A placement of an event's notes with one fingering.
struct Candidate {
    /// Index-aligned with the event's notes (each once).
    layout: Vec<TabNote>,
    fingering: ShapeFingering,
    fretted: bool,
    /// The strings it strikes (each once, sorted), for the string skips.
    strings: Vec<u8>,
}

/// A passage checked: each event's notes once, links resolved.
struct Passage<'a> {
    board: Fretboard,
    request: &'a PassageRequest,
    /// Each event's notes, each once.
    notes: Vec<Vec<TabNote>>,
    /// Per event pair (`i`, `i + 1`): the note pairs sharing a string.
    joined: Vec<Vec<(usize, usize)>>,
    /// Per event: the notes that keep their written string.
    pinned: Vec<HashSet<usize>>,
}

/// The other positions of the passage `request` describes.
pub fn passage_positions(request: &PassageRequest) -> Result<PassagePositions, PositionsError> {
    let passage = Passage::check(request)?;
    let context = Context::new(&passage.board, &request.before, &request.after);
    let mut cache: HashMap<Shape, Vec<ShapeFingering>> = HashMap::new();
    let layouts: Vec<Vec<Vec<TabNote>>> = (0..passage.notes.len())
        .map(|event| passage.layouts(event))
        .collect();

    let mut options: Vec<PassageOption> = Vec::new();
    let mut seen: HashSet<Vec<Vec<TabNote>>> = HashSet::new();
    let written_key: Vec<Vec<TabNote>> = passage.notes.iter().map(|notes| sorted(notes)).collect();

    // Best path: the cheapest placements anywhere.
    let best_candidates: Vec<Vec<Candidate>> = layouts
        .iter()
        .enumerate()
        .map(|(event, found)| {
            let mut ranked: Vec<(f32, &Vec<TabNote>)> = found
                .iter()
                .map(|layout| (cheapest_cost(&passage.board, layout, &mut cache), layout))
                .collect();
            ranked.sort_by(|left, right| left.0.total_cmp(&right.0));
            let mut kept: Vec<Vec<TabNote>> = ranked
                .iter()
                .take(BEST_PLACEMENTS)
                .map(|(_, layout)| (*layout).clone())
                .collect();
            let written = &passage.notes[event];
            if !kept
                .iter()
                .any(|layout| sorted(layout) == written_key[event])
            {
                kept.push(written.clone());
            }
            candidates(&passage.board, &kept, &mut cache, false)
        })
        .collect();
    if let Some(path) = cheapest_path(&passage, &context, &best_candidates) {
        let option = passage.option(PositionKind::Best, &best_candidates, &path, &written_key);
        seen.insert(option_key(&option));
        options.push(option);
    }

    // As written.
    let written_candidates: Vec<Vec<Candidate>> = passage
        .notes
        .iter()
        .map(|notes| {
            candidates(
                &passage.board,
                std::slice::from_ref(notes),
                &mut cache,
                false,
            )
        })
        .collect();
    if let Some(path) = cheapest_path(&passage, &context, &written_candidates) {
        let option = passage.option(
            PositionKind::Written,
            &written_candidates,
            &path,
            &written_key,
        );
        if seen.insert(option_key(&option)) {
            options.push(option);
        }
    }

    // The open position, then each position up the neck.
    let mut windows = vec![(PositionKind::Open, 1, OPEN_TOP)];
    let top = passage.board.top();
    for index in 1..=top.saturating_sub(POSITION_REACH - 1) {
        windows.push((
            PositionKind::Position,
            index.saturating_sub(1).max(1),
            index.saturating_add(POSITION_REACH).min(top),
        ));
    }
    let mut positions: Vec<PassageOption> = Vec::new();
    for (kind, low, high) in windows {
        let fits = |note: &TabNote| note.fret == 0 || (low..=high).contains(&note.fret);
        let window_candidates: Vec<Vec<Candidate>> = layouts
            .iter()
            .map(|found| {
                let inside: Vec<Vec<TabNote>> = found
                    .iter()
                    .filter(|layout| layout.iter().all(fits))
                    .cloned()
                    .collect();
                candidates(&passage.board, &inside, &mut cache, true)
            })
            .collect();
        if window_candidates.iter().any(Vec::is_empty) {
            continue;
        }
        let Some(path) = cheapest_path(&passage, &context, &window_candidates) else {
            continue;
        };
        let option = passage.option(kind, &window_candidates, &path, &written_key);
        if seen.insert(option_key(&option)) {
            positions.push(option);
        }
    }
    // One option per name: the cheaper.
    let mut named: Vec<PassageOption> = Vec::new();
    for option in positions {
        let same = named.iter_mut().find(|other| {
            other.kind == option.kind
                && (option.kind == PositionKind::Open || other.position == option.position)
        });
        match same {
            Some(other) if option.total < other.total => *other = option,
            Some(_) => {}
            None => named.push(option),
        }
    }
    named.sort_by_key(|option| (option.kind != PositionKind::Open, option.position));
    // A place the best path or the written row already names: only when
    // cheaper than that row.
    named.retain(|option| {
        !options
            .iter()
            .any(|shown| place_of(shown) == place_of(option) && option.total >= shown.total)
    });
    options.extend(named);

    let cheapest = options
        .iter()
        .enumerate()
        .filter(|(_, option)| !option.impossible)
        .min_by(|left, right| left.1.total.total_cmp(&right.1.total))
        .map(|(index, _)| index);
    if let Some(index) = cheapest {
        options[index].cheapest = true;
    }
    Ok(PassagePositions { options })
}

impl<'a> Passage<'a> {
    fn check(request: &'a PassageRequest) -> Result<Self, PositionsError> {
        if request.tuning.is_empty()
            || request.tuning.len() > MAX_STRINGS
            || request
                .tuning
                .iter()
                .any(|pitch| !(0..=127).contains(pitch))
        {
            return Err(PositionsError::Tuning);
        }
        if request.capo > FRET_LIMIT {
            return Err(PositionsError::Capo(request.capo));
        }
        if request.events.is_empty() {
            return Err(PositionsError::NoEvents);
        }
        if request.events.len() > MAX_EVENTS {
            return Err(PositionsError::TooManyEvents(request.events.len()));
        }
        let board = Fretboard {
            tuning: request.tuning.clone(),
            capo: request.capo,
            neck: Neck::for_tuning(&request.tuning),
        };
        let mut notes: Vec<Vec<TabNote>> = Vec::with_capacity(request.events.len());
        let mut previous = f32::NEG_INFINITY;
        for (index, event) in request.events.iter().enumerate() {
            if event.notes.is_empty() {
                return Err(PositionsError::EmptyEvent(index));
            }
            if !event.seconds.is_finite() || event.seconds < previous {
                return Err(PositionsError::Time(index));
            }
            previous = event.seconds;
            if let Some(bad) = event.notes.iter().find(|note| !valid_note(&board, **note)) {
                return Err(PositionsError::Note {
                    string: bad.string,
                    fret: bad.fret,
                });
            }
            let mut unique: Vec<TabNote> = Vec::new();
            for note in &event.notes {
                if !unique.contains(note) {
                    unique.push(*note);
                }
            }
            notes.push(unique);
        }

        let mut joined = vec![Vec::new(); notes.len().saturating_sub(1)];
        let mut pinned = vec![HashSet::new(); notes.len()];
        let resolve = |at: NoteRef| -> Option<(usize, usize, TabNote)> {
            let event = usize::from(at.event);
            let note = *request.events.get(event)?.notes.get(usize::from(at.note))?;
            let index = notes.get(event)?.iter().position(|other| *other == note)?;
            Some((event, index, note))
        };
        for link in &request.links {
            let (Some(from), Some(to)) = (resolve(link.from), resolve(link.to)) else {
                return Err(PositionsError::Link);
            };
            // Notes on two strings aren't linked as played: nothing to keep.
            if from.2.string != to.2.string || from.0 == to.0 {
                continue;
            }
            let (first, second) = if from.0 < to.0 {
                (from, to)
            } else {
                (to, from)
            };
            if second.0 == first.0 + 1 {
                joined[first.0].push((first.1, second.1));
            } else {
                pinned[first.0].insert(first.1);
                pinned[second.0].insert(second.1);
            }
        }
        Ok(Self {
            board,
            request,
            notes,
            joined,
            pinned,
        })
    }

    /// Every placement of an event's notes on distinct strings within
    /// reach (pinned notes on their written string), the written one too.
    fn layouts(&self, event: usize) -> Vec<Vec<TabNote>> {
        let written = &self.notes[event];
        let pitches: Vec<i32> = written.iter().map(|note| self.board.pitch(*note)).collect();
        let mut placed = vec![TabNote { string: 0, fret: 0 }; written.len()];
        let mut found: Vec<Vec<TabNote>> = Vec::new();
        let mut seen: HashSet<Vec<TabNote>> = HashSet::new();
        place_notes(&self.board, &pitches, 0, &mut placed, &mut found, &mut seen);
        let pins = &self.pinned[event];
        found.retain(|layout| {
            pins.iter()
                .all(|index| layout[*index].string == written[*index].string)
        });
        let written_key = sorted(written);
        if !found.iter().any(|layout| sorted(layout) == written_key) {
            found.push(written.clone());
        }
        found
    }

    /// Whether `next` (event `event + 1`) keeps the linked notes of
    /// `here` (event `event`) on their string.
    fn joins(&self, event: usize, here: &Candidate, next: &Candidate) -> bool {
        self.joined[event]
            .iter()
            .all(|(from, to)| here.layout[*from].string == next.layout[*to].string)
    }

    fn option(
        &self,
        kind: PositionKind,
        candidates: &[Vec<Candidate>],
        path: &Path,
        written_key: &[Vec<TabNote>],
    ) -> PassageOption {
        let chosen: Vec<&Candidate> = path
            .picks
            .iter()
            .enumerate()
            .map(|(event, pick)| &candidates[event][*pick])
            .collect();
        let events: Vec<Vec<AlternativeNote>> = chosen
            .iter()
            .enumerate()
            .map(|(event, candidate)| {
                let unique = &self.notes[event];
                self.request.events[event]
                    .notes
                    .iter()
                    .filter_map(|note| unique.iter().position(|other| other == note))
                    .map(|index| {
                        let note = candidate.layout[index];
                        AlternativeNote {
                            string: note.string,
                            fret: note.fret,
                            finger: finger_of(&self.board, &candidate.fingering, note),
                        }
                    })
                    .collect()
            })
            .collect();
        let written = chosen
            .iter()
            .zip(written_key)
            .all(|(candidate, key)| sorted(&candidate.layout) == *key);
        let mut counts: BTreeMap<u8, usize> = BTreeMap::new();
        for candidate in &chosen {
            if let Some(fret) = candidate.fingering.position() {
                *counts
                    .entry(fret.saturating_sub(self.board.capo))
                    .or_default() += 1;
            }
        }
        // The most frequent; the lowest among equals.
        let position = counts
            .iter()
            .max_by(|left, right| left.1.cmp(right.1).then(right.0.cmp(left.0)))
            .map(|(fret, _)| *fret);
        let count = chosen.len().max(1) as f32;
        PassageOption {
            kind,
            position,
            events,
            total: path.total,
            effort: path.total / count,
            shifts: path.shifts,
            impossible: chosen
                .iter()
                .any(|candidate| candidate.fingering.cost.impossible),
            written,
            cheapest: false,
        }
    }
}

/// Where an option is, as its name says it: `None` for the open position.
fn place_of(option: &PassageOption) -> Option<u8> {
    match (option.kind, option.position) {
        (PositionKind::Open, _) | (_, None | Some(0)) => None,
        (_, position) => position,
    }
}

/// The notes of an option, to tell options apart.
fn option_key(option: &PassageOption) -> Vec<Vec<TabNote>> {
    option
        .events
        .iter()
        .map(|notes| {
            let mut key: Vec<TabNote> = notes
                .iter()
                .map(|note| TabNote {
                    string: note.string,
                    fret: note.fret,
                })
                .collect();
            key.sort_unstable();
            key.dedup();
            key
        })
        .collect()
}

fn shape_of(board: &Fretboard, layout: &[TabNote]) -> Shape {
    Shape::new(layout.iter().map(|note| board.on_neck(*note)).collect())
}

fn cheapest_cost(
    board: &Fretboard,
    layout: &[TabNote],
    cache: &mut HashMap<Shape, Vec<ShapeFingering>>,
) -> f32 {
    let shape = shape_of(board, layout);
    cache
        .entry(shape.clone())
        .or_insert_with(|| shape_fingerings(&shape, board.neck))
        .first()
        .map_or(f32::INFINITY, |fingering| fingering.cost.total)
}

/// Each layout with its cheapest fingerings; `possible`: only those in
/// reach.
fn candidates(
    board: &Fretboard,
    layouts: &[Vec<TabNote>],
    cache: &mut HashMap<Shape, Vec<ShapeFingering>>,
    possible: bool,
) -> Vec<Candidate> {
    let mut found = Vec::new();
    for layout in layouts {
        let shape = shape_of(board, layout);
        let fretted = shape.is_fretted();
        let fingerings = cache
            .entry(shape.clone())
            .or_insert_with(|| shape_fingerings(&shape, board.neck));
        // A finger on fret n leaves the index n−1 frets lower: past the nut
        // (or the capo) is out, unless nothing else is left.
        let on_the_neck = |fingering: &&ShapeFingering| {
            fingering.notes.iter().all(|(note, finger)| {
                note.fret == 0 || *finger == 0 || note.fret >= board.capo + *finger
            })
        };
        let usable: Vec<&ShapeFingering> = match fingerings.iter().filter(on_the_neck).count() {
            0 => fingerings.iter().collect(),
            _ => fingerings.iter().filter(on_the_neck).collect(),
        };
        for fingering in usable.into_iter().take(FINGERINGS_PER_PLACEMENT) {
            if possible && fingering.cost.impossible {
                continue;
            }
            found.push(Candidate {
                layout: layout.clone(),
                fingering: fingering.clone(),
                fretted,
                strings: strings_of(layout),
            });
        }
    }
    found
}

/// The strings `layout` strikes, each once, sorted.
fn strings_of(layout: &[TabNote]) -> Vec<u8> {
    let mut strings: Vec<u8> = layout.iter().map(|note| note.string).collect();
    strings.sort_unstable();
    strings.dedup();
    strings
}

/// The finger on `note` in `fingering` (0: open or none).
fn finger_of(board: &Fretboard, fingering: &ShapeFingering, note: TabNote) -> u8 {
    let on_neck = board.on_neck(note);
    fingering
        .notes
        .iter()
        .find(|(shape_note, _)| *shape_note == on_neck)
        .map_or(0, |(_, finger)| *finger)
}

/// A path through the candidates.
struct Path {
    /// The candidate of each event.
    picks: Vec<usize>,
    total: f32,
    shifts: u16,
}

/// The cheapest way to reach one candidate with one hand.
#[derive(Clone, Copy)]
struct Cell {
    candidate: usize,
    total: f32,
    /// The cell before, in the row of the event before.
    from: usize,
    /// The last fretted candidate on the way (event, candidate): open
    /// strings leave the hand where it was, as in `sequence_effort`, so an
    /// open candidate has a cell per hand that reaches it.
    hand: Option<(usize, usize)>,
    shifts: u16,
}

/// The cells kept per event (the cheapest).
const MAX_CELLS: usize = 96;

/// The cheapest path (shapes, moves and string skips, those in and out
/// included), linked notes kept on their string; `None` when the links
/// leave no way through.
fn cheapest_path(
    passage: &Passage,
    context: &Context,
    candidates: &[Vec<Candidate>],
) -> Option<Path> {
    let neck = passage.board.neck;
    let seconds = |event: usize| passage.request.events[event].seconds;
    // The move into a fretted candidate from the hand before (none: from
    // the chord before the passage).
    let step = |hand: Option<(usize, usize)>, event: usize, candidate: &Candidate| match hand {
        Some((hand_event, hand_index)) => {
            let movement = move_cost(
                &candidates[hand_event][hand_index].fingering,
                &candidate.fingering,
                seconds(event) - seconds(hand_event),
                neck,
            );
            (movement.total, movement.shift_frets != 0)
        }
        None => (context.move_in(&candidate.fingering, neck), false),
    };
    // The picking hand's jump into a candidate from the one before (the
    // chord before the passage for the first).
    let skip = |event: usize, earlier: &Cell, candidate: &Candidate| match event {
        0 => context.skip_in(&candidate.strings),
        _ => {
            skip_cost(
                &candidates[event - 1][earlier.candidate].strings,
                &candidate.strings,
                seconds(event) - seconds(event - 1),
                neck,
            )
            .total
        }
    };
    let start = Cell {
        candidate: 0,
        total: 0.0,
        from: 0,
        hand: None,
        shifts: 0,
    };
    let mut rows: Vec<Vec<Cell>> = Vec::with_capacity(candidates.len());
    for (event, here) in candidates.iter().enumerate() {
        let previous: Vec<Cell> = match event {
            0 => vec![start],
            _ => rows[event - 1].clone(),
        };
        let mut row: Vec<Cell> = Vec::new();
        for (index, candidate) in here.iter().enumerate() {
            let own = candidate.fingering.cost.total;
            let reachable = previous.iter().enumerate().filter(|(_, cell)| {
                event == 0
                    || passage.joins(event - 1, &candidates[event - 1][cell.candidate], candidate)
            });
            if candidate.fretted {
                let best = reachable
                    .map(|(earlier, cell)| {
                        let (cost, shifted) = step(cell.hand, event, candidate);
                        Cell {
                            candidate: index,
                            total: cell.total + cost + skip(event, cell, candidate) + own,
                            from: earlier,
                            hand: Some((event, index)),
                            shifts: cell.shifts + u16::from(shifted),
                        }
                    })
                    .min_by(|left, right| left.total.total_cmp(&right.total));
                row.extend(best);
            } else {
                // One cell per hand: the cheapest way to have it here.
                let mut by_hand: HashMap<Option<(usize, usize)>, Cell> = HashMap::new();
                for (earlier, cell) in reachable {
                    let through = Cell {
                        candidate: index,
                        total: cell.total + skip(event, cell, candidate) + own,
                        from: earlier,
                        hand: cell.hand,
                        shifts: cell.shifts,
                    };
                    by_hand
                        .entry(cell.hand)
                        .and_modify(|kept| {
                            if through.total < kept.total {
                                *kept = through;
                            }
                        })
                        .or_insert(through);
                }
                row.extend(by_hand.into_values());
            }
        }
        if row.is_empty() {
            return None;
        }
        row.sort_by(|left, right| left.total.total_cmp(&right.total));
        row.truncate(MAX_CELLS);
        rows.push(row);
    }

    let last_event = candidates.len() - 1;
    let (mut cell_index, total, shifts) = rows[last_event]
        .iter()
        .enumerate()
        .map(|(index, cell)| {
            let out = cell.hand.map_or(0.0, |(hand_event, hand_index)| {
                context.move_out(&candidates[hand_event][hand_index].fingering, neck)
            });
            let skip_out = context.skip_out(&candidates[last_event][cell.candidate].strings);
            (index, cell.total + out + skip_out, cell.shifts)
        })
        .min_by(|left, right| left.1.total_cmp(&right.1))?;
    let mut picks = vec![0usize; candidates.len()];
    for event in (0..candidates.len()).rev() {
        let cell = rows[event][cell_index];
        picks[event] = cell.candidate;
        cell_index = cell.from;
    }
    Some(Path {
        picks,
        total,
        shifts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STANDARD: [i32; 6] = [40, 45, 50, 55, 59, 64];

    fn note(string: u8, fret: u8) -> TabNote {
        TabNote { string, fret }
    }

    fn event(notes: &[(u8, u8)], seconds: f32) -> PassageEvent {
        PassageEvent {
            notes: notes
                .iter()
                .map(|(string, fret)| note(*string, *fret))
                .collect(),
            seconds,
        }
    }

    /// One note per event, a quarter second apart.
    fn melody(notes: &[(u8, u8)]) -> PassageRequest {
        PassageRequest {
            tuning: STANDARD.to_vec(),
            capo: 0,
            events: notes
                .iter()
                .enumerate()
                .map(|(index, played)| event(&[*played], index as f32 * 0.25))
                .collect(),
            links: Vec::new(),
            before: None,
            after: None,
        }
    }

    fn positions(request: &PassageRequest) -> Vec<PassageOption> {
        match passage_positions(request) {
            Ok(found) => found.options,
            Err(err) => panic!("no positions: {err}"),
        }
    }

    fn pitch(request: &PassageRequest, played: &AlternativeNote) -> i32 {
        request.tuning[usize::from(played.string - 1)]
            + i32::from(request.capo)
            + i32::from(played.fret)
    }

    fn assert_same_pitches(request: &PassageRequest, option: &PassageOption) {
        for (asked, found) in request.events.iter().zip(&option.events) {
            let asked: Vec<i32> = asked
                .notes
                .iter()
                .map(|played| {
                    request.tuning[usize::from(played.string - 1)]
                        + i32::from(request.capo)
                        + i32::from(played.fret)
                })
                .collect();
            let found: Vec<i32> = found.iter().map(|played| pitch(request, played)).collect();
            assert_eq!(asked, found, "{option:?}");
        }
    }

    #[test]
    fn every_option_keeps_the_pitches_in_order() {
        // A minor pentatonic run, high on the neck.
        let request = melody(&[(4, 7), (4, 10), (3, 7), (3, 9), (2, 8), (2, 10)]);
        let options = positions(&request);
        assert!(options.len() >= 3, "{options:?}");
        for option in &options {
            assert_same_pitches(&request, option);
            assert_eq!(option.events.len(), request.events.len());
        }
    }

    #[test]
    fn the_best_path_comes_first_and_is_the_cheapest() {
        let request = melody(&[(4, 7), (4, 10), (3, 7), (3, 9), (2, 8), (2, 10)]);
        let options = positions(&request);
        assert_eq!(options[0].kind, PositionKind::Best);
        let cheapest: Vec<&PassageOption> =
            options.iter().filter(|option| option.cheapest).collect();
        assert_eq!(cheapest.len(), 1);
        for option in &options {
            assert!(option.total >= options[0].total - 1e-4, "{option:?}");
        }
    }

    #[test]
    fn positions_go_up_the_neck_and_stay_in_their_window() {
        let request = melody(&[(4, 7), (4, 10), (3, 7), (3, 9), (2, 8), (2, 10)]);
        let options = positions(&request);
        let windows: Vec<&PassageOption> = options
            .iter()
            .filter(|option| option.kind == PositionKind::Position)
            .collect();
        assert!(windows.len() >= 2, "{options:?}");
        let labels: Vec<Option<u8>> = windows.iter().map(|option| option.position).collect();
        let mut ascending = labels.clone();
        ascending.sort();
        ascending.dedup();
        assert_eq!(labels, ascending);
        for option in windows {
            let frets: Vec<u8> = option
                .events
                .iter()
                .flatten()
                .filter(|played| played.fret > 0)
                .map(|played| played.fret)
                .collect();
            let low = frets.iter().min().copied().unwrap_or(0);
            let high = frets.iter().max().copied().unwrap_or(0);
            assert!(high - low <= POSITION_REACH + 1, "{option:?}");
        }
    }

    #[test]
    fn the_open_position_uses_the_first_frets() {
        // A pentatonic run at fret 7, played open instead.
        let request = melody(&[(4, 7), (4, 10), (3, 7), (3, 9), (2, 8), (2, 10)]);
        let options = positions(&request);
        // The best path may be the open position itself: then it isn't
        // listed twice.
        let in_open = |option: &&PassageOption| {
            option.kind == PositionKind::Open
                || (option.kind == PositionKind::Best
                    && option
                        .events
                        .iter()
                        .flatten()
                        .all(|played| played.fret <= OPEN_TOP))
        };
        let Some(open) = options.iter().find(in_open) else {
            panic!("no open position: {options:?}");
        };
        assert!(
            open.events
                .iter()
                .flatten()
                .all(|played| played.fret <= OPEN_TOP),
            "{open:?}"
        );
        assert!(open.events.iter().flatten().any(|played| played.fret == 0));
    }

    #[test]
    fn string_skips_count_inside_and_around_the_passage() {
        let cheapest = |request: &PassageRequest| {
            positions(request)
                .into_iter()
                .find(|option| option.cheapest)
                .map_or(f32::INFINITY, |option| option.total)
        };
        // An A2 (low E fret 5 or the open A) after a note on the low E or
        // on the high E: the high E is three strings or more away.
        let neighbour = |string: u8| Neighbour {
            notes: vec![note(string, 0)],
            seconds: 0.25,
        };
        let mut near = melody(&[(1, 5)]);
        near.before = Some(neighbour(1));
        let mut far = near.clone();
        far.before = Some(neighbour(6));
        assert!(cheapest(&far) > cheapest(&near));
        let mut far_after = melody(&[(1, 5)]);
        far_after.after = Some(neighbour(6));
        assert!(cheapest(&far_after) > cheapest(&melody(&[(1, 5)])));
        // Inside: the same open strings, jumping or one by one.
        let jumping = melody(&[(1, 0), (4, 0), (1, 0), (4, 0)]);
        let crossing = melody(&[(1, 0), (2, 0), (1, 0), (2, 0)]);
        assert!(cheapest(&jumping) > cheapest(&crossing));
    }

    #[test]
    fn played_as_written_has_no_written_row() {
        // Open strings and frets 2-3 on the low strings: as good as it gets.
        let request = melody(&[(1, 0), (1, 3), (2, 0), (2, 2), (3, 0), (3, 2)]);
        let options = positions(&request);
        assert!(options[0].written, "{options:?}");
        assert_eq!(
            options
                .iter()
                .filter(|option| option.kind == PositionKind::Written)
                .count(),
            0
        );
        // One finger per fret: no shift.
        assert_eq!(options[0].shifts, 0, "{:?}", options[0]);
    }

    #[test]
    fn no_finger_reaches_past_the_nut() {
        let request = melody(&[(2, 3), (6, 1), (3, 2)]);
        for option in positions(&request) {
            for played in option.events.iter().flatten() {
                assert!(
                    played.finger <= played.fret || played.fret == 0,
                    "{option:?}"
                );
            }
        }
    }

    #[test]
    fn the_written_option_is_offered_when_not_the_best() {
        // Jumping across the neck for each note.
        let request = melody(&[(6, 5), (1, 12), (6, 5), (1, 12)]);
        let options = positions(&request);
        let written = options.iter().find(|option| option.written);
        let Some(written) = written else {
            panic!("no written option: {options:?}");
        };
        assert_eq!(written.events[1][0].fret, 12);
        assert!(written.shifts >= 2, "{written:?}");
        assert!(written.total > options[0].total, "{options:?}");
    }

    #[test]
    fn a_place_already_named_is_not_repeated() {
        let request = melody(&[(4, 7), (4, 10), (3, 7), (3, 9), (2, 8), (2, 10)]);
        let options = positions(&request);
        let shown: Vec<&PassageOption> = options
            .iter()
            .filter(|option| matches!(option.kind, PositionKind::Best | PositionKind::Written))
            .collect();
        for option in options
            .iter()
            .filter(|option| matches!(option.kind, PositionKind::Open | PositionKind::Position))
        {
            for other in &shown {
                assert!(
                    place_of(option) != place_of(other) || option.total < other.total,
                    "{option:?} repeats {other:?}"
                );
            }
        }
    }

    #[test]
    fn fingers_follow_the_frets() {
        // One position: index on 5, then 7 and 8.
        let request = melody(&[(1, 5), (1, 7), (1, 8)]);
        let options = positions(&request);
        for option in &options {
            for played in option.events.iter().flatten() {
                if played.fret == 0 {
                    assert_eq!(played.finger, 0);
                } else {
                    assert!((1..=4).contains(&played.finger), "{option:?}");
                }
            }
        }
    }

    #[test]
    fn linked_notes_share_a_string() {
        // Hammer-on 5h7 on the B string, then a note elsewhere.
        let mut request = melody(&[(2, 5), (2, 7), (1, 5)]);
        request.links.push(Link {
            from: NoteRef { event: 0, note: 0 },
            to: NoteRef { event: 1, note: 0 },
        });
        for option in positions(&request) {
            assert_eq!(
                option.events[0][0].string, option.events[1][0].string,
                "{option:?}"
            );
        }
    }

    #[test]
    fn links_across_events_keep_the_written_string() {
        // A pull-off across a bass note in another voice.
        let mut request = PassageRequest {
            events: vec![
                event(&[(2, 7)], 0.0),
                event(&[(6, 0)], 0.1),
                event(&[(2, 5)], 0.25),
            ],
            ..melody(&[(1, 0)])
        };
        request.links.push(Link {
            from: NoteRef { event: 0, note: 0 },
            to: NoteRef { event: 2, note: 0 },
        });
        for option in positions(&request) {
            assert_eq!(option.events[0][0].string, 2, "{option:?}");
            assert_eq!(option.events[2][0].string, 2, "{option:?}");
        }
    }

    #[test]
    fn chords_move_whole_and_keep_their_order() {
        // A power chord, then the same one two frets up.
        let request = PassageRequest {
            events: vec![event(&[(6, 3), (5, 5)], 0.0), event(&[(6, 5), (5, 7)], 0.5)],
            ..melody(&[(1, 0)])
        };
        let options = positions(&request);
        for option in &options {
            assert_same_pitches(&request, option);
            assert_eq!(option.events[0].len(), 2);
        }
    }

    #[test]
    fn a_capo_keeps_frets_written() {
        let mut request = melody(&[(3, 2), (3, 4), (2, 2)]);
        request.capo = 2;
        let options = positions(&request);
        for option in &options {
            assert_same_pitches(&request, option);
        }
        // The written one is at its written frets (from the capo).
        let written = options.iter().find(|option| option.written);
        assert!(written.is_some_and(|option| option.events[0][0].fret == 2));
    }

    #[test]
    fn the_neighbours_count_in_the_effort() {
        let alone = melody(&[(1, 12), (1, 14)]);
        let mut framed = alone.clone();
        framed.before = Some(Neighbour {
            notes: vec![note(6, 1)],
            seconds: 0.25,
        });
        let total = |request: &PassageRequest| {
            positions(request)
                .into_iter()
                .find(|option| option.written)
                .map_or(0.0, |option| option.total)
        };
        assert!(total(&framed) > total(&alone));
    }

    #[test]
    fn bad_requests_are_refused() {
        let good = melody(&[(1, 0)]);
        let mut bad = good.clone();
        bad.tuning.clear();
        assert_eq!(passage_positions(&bad), Err(PositionsError::Tuning));
        let mut bad = good.clone();
        bad.capo = 30;
        assert_eq!(passage_positions(&bad), Err(PositionsError::Capo(30)));
        let mut bad = good.clone();
        bad.events.clear();
        assert_eq!(passage_positions(&bad), Err(PositionsError::NoEvents));
        let mut bad = good.clone();
        bad.events[0].notes.clear();
        assert_eq!(passage_positions(&bad), Err(PositionsError::EmptyEvent(0)));
        let mut bad = good.clone();
        bad.events[0].notes[0].string = 9;
        assert!(matches!(
            passage_positions(&bad),
            Err(PositionsError::Note { string: 9, .. })
        ));
        let mut bad = melody(&[(1, 0), (1, 2)]);
        bad.events[1].seconds = -1.0;
        assert_eq!(passage_positions(&bad), Err(PositionsError::Time(1)));
        let mut bad = good.clone();
        bad.links.push(Link {
            from: NoteRef { event: 0, note: 0 },
            to: NoteRef { event: 4, note: 0 },
        });
        assert_eq!(passage_positions(&bad), Err(PositionsError::Link));
        let mut bad = good;
        bad.events = vec![event(&[(1, 0)], 0.0); MAX_EVENTS + 1];
        assert_eq!(
            passage_positions(&bad),
            Err(PositionsError::TooManyEvents(MAX_EVENTS + 1))
        );
    }

    #[test]
    fn a_long_passage_answers_quickly() {
        // 128 three-note chords and single notes, alternating.
        let mut request = melody(&[(1, 0)]);
        request.events = (0..128)
            .map(|index| {
                let seconds = index as f32 * 0.2;
                if index % 2 == 0 {
                    event(&[(5, 3), (4, 5), (3, 5)], seconds)
                } else {
                    event(&[(2, 3 + (index % 5) as u8)], seconds)
                }
            })
            .collect();
        let started = std::time::Instant::now();
        let options = positions(&request);
        assert!(!options.is_empty());
        assert!(
            started.elapsed().as_secs_f32() < 5.0,
            "{:?}",
            started.elapsed()
        );
    }
}
