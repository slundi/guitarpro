//! MusicXML directions that belong to beats: hairpins (`<wedge>`), octave
//! shifts, dynamics, and the wavy lines between notes. They stand at a position of the measure, not on a
//! note: collected while the part's measures are read, then put on its
//! beats.

use std::collections::{BTreeMap, HashMap};

use crate::model::{
    musicxml::{
        direction::{Direction, DirectionType, OctaveShift, Wedge},
        note::DynamicMark,
    },
    optimized::{
        beat::{Beat, Dynamic},
        effect::{BeatEvent, HairpinEvent, HairpinKind, OctaveShiftEvent, OctaveShiftKind},
        global::MeasureIndex,
        note::Ornament,
        spans::BeatRef,
        track::MeasureData,
    },
};

/// What a direction marks.
#[derive(Clone, Debug, PartialEq)]
enum Mark {
    Hairpin(HairpinKind),
    Octave(OctaveShiftKind),
    Dynamic(Dynamic),
}

/// A direction read at `tick` of a measure.
#[derive(Debug)]
struct Placed {
    measure: MeasureIndex,
    tick: u32,
    /// The voice it names, and its staff.
    voice: Option<u8>,
    staff: u8,
    /// MusicXML's `number`, pairing a stop with its start.
    number: u8,
    mark: Mark,
}

/// A part's directions, and the staff each of its voices is on.
#[derive(Default)]
pub struct PartDirections {
    placed: Vec<Placed>,
    staves: HashMap<(MeasureIndex, u8), u8>,
    /// Each measure's ticks per quarter.
    divisions: HashMap<MeasureIndex, u32>,
    /// Where the wavy lines not yet stopped start, by (voice, number).
    open_wavy: HashMap<(u8, u8), Position>,
    /// The others: voice, start and stop.
    wavy: Vec<(u8, Position, Position)>,
}

/// A measure and a tick in it.
type Position = (MeasureIndex, u32);

/// The mark's text name in MusicXML (`mf`); an `<other-dynamics>`'s text.
fn dynamic(mark: &DynamicMark) -> Dynamic {
    let name = match mark {
        DynamicMark::P(()) => "p",
        DynamicMark::Pp(()) => "pp",
        DynamicMark::Ppp(()) => "ppp",
        DynamicMark::Pppp(()) => "pppp",
        DynamicMark::Ppppp(()) => "ppppp",
        DynamicMark::Pppppp(()) => "pppppp",
        DynamicMark::F(()) => "f",
        DynamicMark::Ff(()) => "ff",
        DynamicMark::Fff(()) => "fff",
        DynamicMark::Ffff(()) => "ffff",
        DynamicMark::Fffff(()) => "fffff",
        DynamicMark::Ffffff(()) => "ffffff",
        DynamicMark::Mp(()) => "mp",
        DynamicMark::Mf(()) => "mf",
        DynamicMark::Sf(()) => "sf",
        DynamicMark::Sfp(()) => "sfp",
        DynamicMark::Sfpp(()) => "sfpp",
        DynamicMark::Fp(()) => "fp",
        DynamicMark::Rf(()) => "rf",
        DynamicMark::Rfz(()) => "rfz",
        DynamicMark::Sfz(()) => "sfz",
        DynamicMark::Sffz(()) => "sffz",
        DynamicMark::Fz(()) => "fz",
        DynamicMark::N(()) => "n",
        DynamicMark::Pf(()) => "pf",
        DynamicMark::Sfzp(()) => "sfzp",
        DynamicMark::Other(text) => text,
    };
    Dynamic::from_name(name)
}

/// The first of the marks written in a note's `<notations>`.
pub(super) fn note_dynamic(note: &crate::model::musicxml::note::Note) -> Option<Dynamic> {
    note.notations
        .iter()
        .flat_map(|notations| &notations.dynamics)
        .flat_map(|dynamics| &dynamics.marks)
        .map(dynamic)
        .next()
}

fn wedge(wedge: &Wedge) -> Option<Mark> {
    let kind = match wedge.wedge_type.as_str() {
        "crescendo" => HairpinKind::CrescendoStart,
        "diminuendo" => HairpinKind::DecrescendoStart,
        "stop" => HairpinKind::Stop,
        _ => return None,
    };
    Some(Mark::Hairpin(kind))
}

/// `down` writes the notes below their sound: an 8va.
fn octave_shift(shift: &OctaveShift) -> Option<Mark> {
    let kind = match (shift.shift_type.as_str(), shift.size.unwrap_or(8)) {
        ("stop", _) => OctaveShiftKind::Stop,
        ("down", 15) => OctaveShiftKind::Up15Start,
        ("down", 22) => OctaveShiftKind::Up22Start,
        ("down", _) => OctaveShiftKind::Up8Start,
        ("up", 15) => OctaveShiftKind::Down15Start,
        ("up", 22) => OctaveShiftKind::Down22Start,
        ("up", _) => OctaveShiftKind::Down8Start,
        _ => return None,
    };
    Some(Mark::Octave(kind))
}

/// A voice as numbered in the model.
fn voice_id(voice: &str) -> u8 {
    voice.parse().unwrap_or(1)
}

impl PartDirections {
    /// Keeps the staff `voice` is on in a measure (its first note's).
    pub(super) fn add_voice(&mut self, measure: MeasureIndex, voice: &str, staff: Option<u8>) {
        self.staves
            .entry((measure, voice_id(voice)))
            .or_insert(staff.unwrap_or(1));
    }

    pub(super) fn set_divisions(&mut self, measure: MeasureIndex, divisions: u32) {
        self.divisions.insert(measure, divisions);
    }

    /// A wavy line starting (or going on) or stopping on a note, which
    /// carries its ornament already.
    pub(super) fn wavy_line(&mut self, at: Position, voice: &str, number: u8, starts: bool) {
        let voice = voice_id(voice);
        if starts {
            self.open_wavy.entry((voice, number)).or_insert(at);
        } else if let Some(start) = self.open_wavy.remove(&(voice, number)) {
            self.wavy.push((voice, start, at));
        }
    }

    /// Puts the ornament on the notes between a wavy line's ends too, so
    /// every beat under it has it (a chord's first note).
    fn fill_wavy_lines(&self, measures: &mut BTreeMap<MeasureIndex, MeasureData>) {
        for &(voice, start, end) in &self.wavy {
            for (&measure, data) in measures.range_mut(start.0..=end.0) {
                let Some(content) = data.voices.get_mut(&voice) else {
                    continue;
                };
                for beat in &mut content.beats {
                    let at = (measure, beat.tick_offset);
                    if at > start
                        && at < end
                        && !beat
                            .notes
                            .iter()
                            .any(|note| note.ornaments.contains(&Ornament::WavyLine))
                        && let Some(first) = beat.notes.first_mut()
                    {
                        first.ornaments.push(Ornament::WavyLine);
                    }
                }
            }
        }
    }

    /// Reads a `<direction>` met at a position, `divisions` ticks per
    /// quarter. An `<offset>` moves it, unless shorter than an eighth: that
    /// one only nudges the drawing.
    pub(super) fn add(
        &mut self,
        (measure, cursor): Position,
        divisions: u32,
        direction: &Direction,
    ) {
        let offset = direction
            .offset
            .as_ref()
            .map(|offset| offset.value)
            .filter(|offset| offset.abs() * 2.0 >= f64::from(divisions))
            .unwrap_or(0.0);
        let tick = (f64::from(cursor) + offset).max(0.0).round() as u32;
        for wrapper in &direction.direction_types {
            let (mark, number) = match &wrapper.content {
                DirectionType::Wedge(content) => (wedge(content), content.number),
                DirectionType::OctaveShift(content) => (octave_shift(content), content.number),
                DirectionType::Dynamics(content) => {
                    (content.marks.first().map(dynamic).map(Mark::Dynamic), None)
                }
                _ => continue,
            };
            let Some(mark) = mark else {
                continue;
            };
            self.placed.push(Placed {
                measure,
                tick,
                voice: direction.voice.as_deref().map(voice_id),
                staff: direction.staff.unwrap_or(1),
                number: number.unwrap_or(1),
                mark,
            });
        }
    }

    /// The beats of `measure` a direction may be on, with their starts and
    /// ends: its voice's, else its staff's, else any.
    fn beats(
        &self,
        measures: &BTreeMap<MeasureIndex, MeasureData>,
        measure: MeasureIndex,
        direction: &Placed,
    ) -> Vec<(u32, u32, BeatRef)> {
        let Some(data) = measures.get(&measure) else {
            return Vec::new();
        };
        let has_voice = direction
            .voice
            .is_some_and(|voice| data.voices.contains_key(&voice));
        let divisions = self.divisions.get(&measure).copied().unwrap_or(1);
        let on_staff =
            |voice: u8| self.staves.get(&(measure, voice)).copied() == Some(direction.staff);
        let has_staff = data.voices.keys().any(|voice| on_staff(*voice));
        data.beats_in_time_order()
            .into_iter()
            .filter(|(voice, _, _)| {
                if has_voice {
                    direction.voice == Some(*voice)
                } else {
                    !has_staff || on_staff(*voice)
                }
            })
            .map(|(voice, beat, content)| {
                let written = content.duration.ticks(divisions);
                (
                    content.tick_offset,
                    content.tick_offset + written,
                    BeatRef {
                        measure,
                        voice,
                        beat,
                    },
                )
            })
            .collect()
    }

    /// The beat a start or a dynamic at a position goes on: the one
    /// starting there, else the one sounding there, else the next one.
    fn first_beat(
        &self,
        measures: &BTreeMap<MeasureIndex, MeasureData>,
        direction: &Placed,
    ) -> Option<BeatRef> {
        let beats = self.beats(measures, direction.measure, direction);
        let tick = direction.tick;
        beats
            .iter()
            .find(|(start, _, _)| *start == tick)
            .or_else(|| {
                beats
                    .iter()
                    .rev()
                    .find(|(start, end, _)| *start < tick && tick < *end)
            })
            .or_else(|| beats.iter().find(|(start, _, _)| *start > tick))
            .map(|(_, _, at)| *at)
            .or_else(|| {
                let after = MeasureIndex(direction.measure.0.checked_add(1)?);
                measures.range(after..).find_map(|(&measure, _)| {
                    self.beats(measures, measure, direction)
                        .first()
                        .map(|(_, _, at)| *at)
                })
            })
    }

    /// The last beat before a stop's position.
    fn last_beat(
        &self,
        measures: &BTreeMap<MeasureIndex, MeasureData>,
        direction: &Placed,
    ) -> Option<BeatRef> {
        self.beats(measures, direction.measure, direction)
            .iter()
            .rfind(|(start, _, _)| *start < direction.tick)
            .map(|(_, _, at)| *at)
            .or_else(|| {
                measures
                    .range(..direction.measure)
                    .rev()
                    .find_map(|(&measure, _)| {
                        self.beats(measures, measure, direction)
                            .last()
                            .map(|(_, _, at)| *at)
                    })
            })
    }

    /// Puts the directions on the beats of the part's measures. A stop with
    /// no start is dropped; one before its start's beat ends on that beat.
    pub(super) fn attach(self, measures: &mut BTreeMap<MeasureIndex, MeasureData>) {
        self.fill_wavy_lines(measures);
        // Open spans by (octave shift, number, staff): the event's id and
        // the start's beat.
        let mut open: HashMap<(bool, u8, u8), (u8, BeatRef)> = HashMap::new();
        // Closed ones: (octave shift, id) and their last beat's position. A
        // voice read later may start one that sounds with them.
        let mut closed: HashMap<(bool, u8), Position> = HashMap::new();
        for direction in &self.placed {
            let octave = matches!(direction.mark, Mark::Octave(_));
            let key = (octave, direction.number, direction.staff);
            let stops = matches!(
                direction.mark,
                Mark::Hairpin(HairpinKind::Stop) | Mark::Octave(OctaveShiftKind::Stop)
            );
            let (at, id) = if stops {
                let Some((id, start)) = open.remove(&key) else {
                    continue;
                };
                let end = self.last_beat(measures, direction);
                let end = end.filter(|end| {
                    let order = |at: BeatRef| (at.measure, start_tick(measures, at));
                    order(*end) >= order(start)
                });
                let end = end.unwrap_or(start);
                closed.insert((octave, id), (end.measure, start_tick(measures, end)));
                (end, id)
            } else {
                let Some(at) = self.first_beat(measures, direction) else {
                    continue;
                };
                let position = (at.measure, start_tick(measures, at));
                let id = (1..=u8::MAX)
                    .find(|id| {
                        !open
                            .iter()
                            .any(|((other, _, _), (used, _))| *other == octave && used == id)
                            && closed.get(&(octave, *id)).is_none_or(|end| *end < position)
                    })
                    .unwrap_or(u8::MAX);
                if !matches!(direction.mark, Mark::Dynamic(_)) {
                    open.insert(key, (id, at));
                }
                (at, id)
            };
            let Some(beat) = beat_mut(measures, at) else {
                continue;
            };
            match &direction.mark {
                Mark::Hairpin(kind) => {
                    beat.events.push(BeatEvent::Hairpin(HairpinEvent {
                        id,
                        kind: *kind,
                        line: false,
                    }));
                }
                Mark::Octave(kind) => {
                    beat.events
                        .push(BeatEvent::OctaveShift(OctaveShiftEvent { id, kind: *kind }));
                }
                Mark::Dynamic(dynamic) => beat.dynamic = Some(dynamic.clone()),
            }
        }
    }
}

fn start_tick(measures: &BTreeMap<MeasureIndex, MeasureData>, at: BeatRef) -> u32 {
    measures
        .get(&at.measure)
        .and_then(|data| data.voices.get(&at.voice))
        .and_then(|voice| voice.beats.get(at.beat))
        .map_or(0, |beat| beat.tick_offset)
}

fn beat_mut(measures: &mut BTreeMap<MeasureIndex, MeasureData>, at: BeatRef) -> Option<&mut Beat> {
    measures
        .get_mut(&at.measure)?
        .voices
        .get_mut(&at.voice)?
        .beats
        .get_mut(at.beat)
}
