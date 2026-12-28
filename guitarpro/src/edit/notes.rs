//! The web editor's note operations (docs/Roadmap-editor.md, phase 3),
//! applied to a [`Song`].
//!
//! The viewer applies each operation to alphaTab's model as a preview
//! (`editOps.ts`) and sends the list to be saved; [`apply_ops`] does the
//! same to the song. `test/note_edits.json` holds cases both sides run, so
//! the two stay alike.
//!
//! Positions are alphaTab's: strings numbered from the lowest (1), and
//! beats counted without grace beats ([`GraceBeats`]). What a format can
//! hold of an edit is told by [`Target`].

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use thiserror::Error;

use crate::model::legacy::beat::{Beat, BeatStroke, Voice};
use crate::model::legacy::enums::{BeatStatus, BeatStrokeDirection, NoteType, SlapEffect};
use crate::model::legacy::key_signature::Duration;
use crate::model::legacy::note::Note;
use crate::model::legacy::song::Song;
use crate::model::legacy::track::Track;

/// The highest fret an operation may write.
const MAX_FRET: u8 = 99;

/// How far back a tie looks for the note it holds, in bars.
const TIE_REACH: usize = 3;

/// A beat's place.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Address {
    pub track: usize,
    pub staff: usize,
    /// 0-based.
    pub bar: usize,
    pub voice: usize,
    /// Grace beats not counted.
    pub beat: usize,
}

/// One edit. `duration` is a note value by its number: 1 whole, 2 half … 7
/// sixty-fourth.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Op {
    /// A fret on a string: a new note, or the one there changed. An empty
    /// beat takes `duration`.
    Fret {
        at: Address,
        string: u8,
        fret: u8,
        duration: u8,
    },
    RemoveNote {
        at: Address,
        string: u8,
    },
    /// The note on `string` played on string `to`, which has none, at
    /// `fret`: the same pitch elsewhere, or another one.
    MoveNote {
        at: Address,
        string: u8,
        to: u8,
        fret: u8,
    },
    /// The beat becomes a rest; an empty one, a rest of `duration`.
    Rest {
        at: Address,
        duration: u8,
    },
    Duration {
        at: Address,
        duration: u8,
        dots: u8,
    },
    /// Tie the string's note to the one before it, or untie it.
    Tie {
        at: Address,
        string: u8,
        on: bool,
        duration: u8,
    },
    /// A rest before beat `at.beat` (the beat count: after the last).
    InsertBeat {
        at: Address,
        duration: u8,
        dots: u8,
    },
    RemoveBeat {
        at: Address,
    },
    /// The beat split into a triplet of its length (`duration`: an empty
    /// beat's), or the triplet it is in made one beat again.
    Triplet {
        at: Address,
        duration: u8,
    },
    /// The bar shows a repeat of the `bars` (1 or 2) before it; 0 takes the
    /// sign away. Either way it holds no notes of its own.
    BarRepeat {
        at: Address,
        bars: u8,
    },
    /// The `count` bars from this one become copies of the `count` before.
    CopyBars {
        at: Address,
        count: u8,
    },
    /// A repeat opens on the bar (`|:`), for every track.
    RepeatStart {
        at: Address,
        on: bool,
    },
    /// A repeat closes on the bar (`:|`), playing `count` times; 0 takes it
    /// away.
    RepeatEnd {
        at: Address,
        count: u8,
    },
}

impl Op {
    pub fn at(&self) -> Address {
        match *self {
            Op::Fret { at, .. }
            | Op::RemoveNote { at, .. }
            | Op::MoveNote { at, .. }
            | Op::Rest { at, .. }
            | Op::Duration { at, .. }
            | Op::Tie { at, .. }
            | Op::InsertBeat { at, .. }
            | Op::RemoveBeat { at }
            | Op::Triplet { at, .. }
            | Op::BarRepeat { at, .. }
            | Op::CopyBars { at, .. }
            | Op::RepeatStart { at, .. }
            | Op::RepeatEnd { at, .. } => at,
        }
    }
}

/// How the viewer's model has the song's grace notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraceBeats {
    /// GP3–5: an effect on the note they lead to, so every beat of the song
    /// is one the viewer counts.
    OnNotes,
    /// GP6–7 (and what is shown through them): a beat of their own in the
    /// song too, not counted.
    AsBeats,
}

impl GraceBeats {
    fn counts(self, beat: &Beat) -> bool {
        match self {
            GraceBeats::OnNotes => true,
            GraceBeats::AsBeats => {
                beat.notes.is_empty() || beat.notes.iter().any(|note| note.effect.grace.is_none())
            }
        }
    }
}

/// What the file the song is written to (and the viewer's model of it) has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub grace: GraceBeats,
    /// Voices a bar can hold.
    pub voices: usize,
    /// Bar repeat signs are kept (GP6–7); else the bars are written out.
    pub bar_signs: bool,
    /// `repeat_close` counts the passes (GP6–7), not the passes after the
    /// first (GP3–5 and what is read from MuseScore).
    pub close_counts_passes: bool,
}

impl Target {
    /// For a file of extension `ext`.
    pub fn of_extension(ext: &str) -> Self {
        let gpif = matches!(ext, "gp" | "gpx");
        Target {
            // MuseScore files are shown as their GPX export.
            grace: if matches!(ext, "gp3" | "gp4" | "gp5") {
                GraceBeats::OnNotes
            } else {
                GraceBeats::AsBeats
            },
            voices: match ext {
                "gp3" | "gp4" => 1,
                "gp5" => 2,
                _ => 4,
            },
            bar_signs: gpif,
            close_counts_passes: gpif,
        }
    }
}

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum NoteEditError {
    #[error("there is no track {}", .0 + 1)]
    NoTrack(usize),
    #[error("only the first staff of a track can be saved")]
    Staff,
    #[error("track {} has no voice {} in bar {}", .0.track + 1, .0.voice + 1, .0.bar + 1)]
    NoVoice(Address),
    #[error("track {} has no beat {} in bar {}", .0.track + 1, .0.beat + 1, .0.bar + 1)]
    NoBeat(Address),
    #[error("track {} has no string {string}", .track + 1)]
    NoString { track: usize, string: u8 },
    #[error("fret {0} is too high")]
    Fret(u8),
    #[error("not a note value: {duration} with {dots} dots")]
    Duration { duration: u8, dots: u8 },
    #[error("bar {}: no note before to tie to", .0.bar + 1)]
    NoTieSource(Address),
    #[error("this format holds {0} voice(s) in a bar")]
    Voices(usize),
    #[error("bar {}: no triplet of that beat", .0.bar + 1)]
    Triplet(Address),
    #[error("bar {}: not enough bars to repeat", .0.bar + 1)]
    BarRepeat(Address),
    #[error("a repeat plays 2 to 99 times, not {0}")]
    Passes(u8),
}

/// The bars an edit changed, by track (all 0-based).
pub type EditedBars = BTreeMap<usize, BTreeSet<usize>>;

/// Whether the track numbers its strings from the highest (GP3–5 imports).
fn strings_from_highest(track: &Track) -> bool {
    match (track.strings.first(), track.strings.last()) {
        (Some(first), Some(last)) => first.1 > last.1,
        _ => false,
    }
}

/// `string` (1 = lowest) as the track numbers it.
fn track_string(track: &Track, index: usize, string: u8) -> Result<i8, NoteEditError> {
    let none = NoteEditError::NoString {
        track: index,
        string,
    };
    let count = track.strings.len();
    if track.percussion_track || !(1..=count).contains(&usize::from(string)) {
        return Err(none);
    }
    let number = if strings_from_highest(track) {
        count + 1 - usize::from(string)
    } else {
        usize::from(string)
    };
    i8::try_from(number).map_err(|_| none)
}

fn note_value(duration: u8, dots: u8) -> Result<u16, NoteEditError> {
    if (1..=7).contains(&duration) && dots <= 2 {
        Ok(1 << (duration - 1))
    } else {
        Err(NoteEditError::Duration { duration, dots })
    }
}

fn sounding(note: &Note) -> bool {
    note.kind != NoteType::Rest
}

fn note_on(beat: &Beat, string: i8) -> Option<usize> {
    beat.notes
        .iter()
        .position(|note| note.string == string && sounding(note))
}

fn voice_of(track: &Track, bar: usize, voice: usize) -> Option<&Voice> {
    track.measures.get(bar)?.voices.get(voice)
}

fn beat_of_mut(track: &mut Track, bar: usize, voice: usize, beat: usize) -> Option<&mut Beat> {
    track
        .measures
        .get_mut(bar)?
        .voices
        .get_mut(voice)?
        .beats
        .get_mut(beat)
}

/// The note on `string` after beat `beat` of a bar (`(bar, beat, note)`).
fn next_note(
    track: &Track,
    voice: usize,
    bar: usize,
    beat: usize,
    string: i8,
) -> Option<(usize, usize, usize)> {
    (bar..track.measures.len()).find_map(|at_bar| {
        let beats = &voice_of(track, at_bar, voice)?.beats;
        let from = if at_bar == bar { beat + 1 } else { 0 };
        (from..beats.len())
            .find_map(|at| note_on(&beats[at], string).map(|note| (at_bar, at, note)))
    })
}

/// The note on `string` before beat `beat` of a bar, at most `reach` bars
/// back.
fn previous_note(
    track: &Track,
    voice: usize,
    bar: usize,
    beat: usize,
    string: i8,
    reach: usize,
) -> Option<(usize, usize, usize)> {
    (bar.saturating_sub(reach)..=bar).rev().find_map(|at_bar| {
        let beats = &voice_of(track, at_bar, voice)?.beats;
        let upto = if at_bar == bar {
            beat.min(beats.len())
        } else {
            beats.len()
        };
        (0..upto)
            .rev()
            .find_map(|at| note_on(&beats[at], string).map(|note| (at_bar, at, note)))
    })
}

/// One operation on one voice.
struct Edit<'song> {
    track: &'song mut Track,
    at: Address,
    /// The beat's index in the song's voice (the voice's length: after the
    /// last).
    beat: usize,
    bars: BTreeSet<usize>,
}

impl Edit<'_> {
    fn beat_mut(&mut self) -> Result<&mut Beat, NoteEditError> {
        beat_of_mut(self.track, self.at.bar, self.at.voice, self.beat)
            .ok_or(NoteEditError::NoBeat(self.at))
    }

    /// An empty beat (a bar with nothing in it) becomes a real one.
    fn fill(&mut self, duration: u8) -> Result<(), NoteEditError> {
        let value = note_value(duration, 0)?;
        let beat = self.beat_mut()?;
        if beat.status == BeatStatus::Empty {
            beat.status = BeatStatus::Rest;
            beat.duration = Duration {
                value,
                ..Duration::default()
            };
        }
        Ok(())
    }

    /// The velocity a new note gets: its neighbors'.
    fn velocity(&self, string: i8) -> Option<i16> {
        let voice = voice_of(self.track, self.at.bar, self.at.voice)?;
        let beside = voice
            .beats
            .get(self.beat)?
            .notes
            .iter()
            .find(|n| sounding(n));
        if let Some(note) = beside {
            return Some(note.velocity);
        }
        let (bar, beat, note) = previous_note(
            self.track,
            self.at.voice,
            self.at.bar,
            self.beat,
            string,
            self.at.bar,
        )?;
        Some(voice_of(self.track, bar, self.at.voice)?.beats[beat].notes[note].velocity)
    }

    /// A new note on `string`, among the beat's by string.
    fn add_note(&mut self, string: i8, value: i16, kind: NoteType) -> Result<(), NoteEditError> {
        let velocity = self.velocity(string);
        let mut note = Note {
            string,
            value,
            kind,
            ..Note::default()
        };
        if let Some(velocity) = velocity {
            note.velocity = velocity;
        }
        let beat = self.beat_mut()?;
        beat.notes.retain(|other| other.string != string);
        let place = beat
            .notes
            .iter()
            .position(|other| other.string > string)
            .unwrap_or(beat.notes.len());
        beat.notes.insert(place, note);
        beat.status = BeatStatus::Normal;
        Ok(())
    }

    /// The notes holding the one on `string` here take its fret.
    fn follow_ties(&mut self, string: i8, value: i16) {
        let (mut bar, mut beat) = (self.at.bar, self.beat);
        while let Some((at_bar, at_beat, note)) =
            next_note(self.track, self.at.voice, bar, beat, string)
        {
            let Some(found) = beat_of_mut(self.track, at_bar, self.at.voice, at_beat) else {
                return;
            };
            let held = &mut found.notes[note];
            if held.kind != NoteType::Tie {
                return;
            }
            held.value = value;
            self.bars.insert(at_bar);
            (bar, beat) = (at_bar, at_beat);
        }
    }

    /// What was linked to the note on `string` here, which goes, lets go.
    fn unlink(&mut self, string: i8, value: i16) {
        let voice = self.at.voice;
        if let Some((bar, beat, note)) =
            next_note(self.track, voice, self.at.bar, self.beat, string)
            && let Some(found) = beat_of_mut(self.track, bar, voice, beat)
            && found.notes[note].kind == NoteType::Tie
        {
            found.notes[note].kind = NoteType::Normal;
            found.notes[note].value = value;
            self.bars.insert(bar);
        }
        if let Some((bar, beat, note)) =
            previous_note(self.track, voice, self.at.bar, self.beat, string, TIE_REACH)
            && let Some(found) = beat_of_mut(self.track, bar, voice, beat)
            && found.notes[note].effect.hammer
        {
            found.notes[note].effect.hammer = false;
            self.bars.insert(bar);
        }
    }

    /// The note on `string` goes to string `to`, when that one is free; what
    /// was linked to it stays on the old string.
    fn move_note(&mut self, string: i8, to: i8, value: i16) -> Result<(), NoteEditError> {
        let beat = self.beat_mut()?;
        let Some(found) = note_on(beat, string) else {
            return Ok(());
        };
        if note_on(beat, to).is_some() {
            return Ok(());
        }
        let mut note = beat.notes.remove(found);
        self.unlink(string, note.value);
        if note.kind == NoteType::Tie {
            note.kind = NoteType::Normal;
        }
        note.effect.hammer = false;
        (note.string, note.value) = (to, value);
        let beat = self.beat_mut()?;
        beat.notes.retain(|other| other.string != to);
        let place = beat
            .notes
            .iter()
            .position(|other| other.string > to)
            .unwrap_or(beat.notes.len());
        beat.notes.insert(place, note);
        Ok(())
    }

    /// Take the beat's notes on `strings` off; one left without any is a
    /// rest with nothing to strike.
    fn remove_notes(&mut self, strings: &[i8]) -> Result<(), NoteEditError> {
        for &string in strings {
            let beat = self.beat_mut()?;
            let Some(note) = note_on(beat, string) else {
                continue;
            };
            let value = beat.notes.remove(note).value;
            self.unlink(string, value);
        }
        let beat = self.beat_mut()?;
        if !beat.notes.iter().any(sounding) {
            beat.notes.clear();
            clear_marks(beat);
            if beat.status == BeatStatus::Normal {
                beat.status = BeatStatus::Rest;
            }
        }
        Ok(())
    }

    fn strings(&mut self) -> Result<Vec<i8>, NoteEditError> {
        Ok(self
            .beat_mut()?
            .notes
            .iter()
            .filter(|note| sounding(note))
            .map(|note| note.string)
            .collect())
    }

    fn remove_beat(&mut self) -> Result<(), NoteEditError> {
        let strings = self.strings()?;
        self.remove_notes(&strings)?;
        let (at, index) = (self.at, self.beat);
        let beats = &mut self
            .track
            .measures
            .get_mut(at.bar)
            .and_then(|measure| measure.voices.get_mut(at.voice))
            .ok_or(NoteEditError::NoVoice(at))?
            .beats;
        // A voice keeps a beat: its last one is left empty.
        if beats.len() == 1 {
            let beat = &mut beats[0];
            beat.notes.clear();
            beat.status = BeatStatus::Empty;
            beat.duration = Duration::default();
            clear_marks(beat);
            return Ok(());
        }
        let removed = beats.remove(index);
        // Instrument and tempo changes stay where they were.
        if removed.effect.mix_table_change.is_some() {
            let heir = index.min(beats.len() - 1);
            if beats[heir].effect.mix_table_change.is_none() {
                beats[heir].effect.mix_table_change = removed.effect.mix_table_change;
            }
        }
        Ok(())
    }

    fn beats_mut(&mut self) -> Result<&mut Vec<Beat>, NoteEditError> {
        let at = self.at;
        self.track
            .measures
            .get_mut(at.bar)
            .and_then(|measure| measure.voices.get_mut(at.voice))
            .map(|voice| &mut voice.beats)
            .ok_or(NoteEditError::NoVoice(at))
    }

    /// Split the beat into a triplet of its length, or make its triplet one
    /// beat again.
    fn triplet(&mut self, duration: u8) -> Result<(), NoteEditError> {
        self.fill(duration)?;
        let (at, index) = (self.at, self.beat);
        let found = self.beat_mut()?.duration.clone();
        let refused = NoteEditError::Triplet(at);
        if found.dotted || found.double_dotted {
            return Err(refused);
        }
        if (found.tuplet_enters, found.tuplet_times) == (1, 1) {
            if found.value >= 64 {
                return Err(refused);
            }
            let third = Duration {
                value: found.value * 2,
                tuplet_enters: 3,
                tuplet_times: 2,
                ..found
            };
            let beats = self.beats_mut()?;
            beats[index].duration = third.clone();
            let rest = Beat {
                status: BeatStatus::Rest,
                duration: third,
                ..Beat::default()
            };
            beats.insert(index + 1, rest.clone());
            beats.insert(index + 1, rest);
            return Ok(());
        }
        // The triplets of one value in a row, taken three by three.
        let alike = |beat: &Beat| beat.duration == found;
        let beats = self.beats_mut()?;
        let run = index - beats[..index].iter().rev().take_while(|b| alike(b)).count();
        let start = run + (index - run) / 3 * 3;
        let whole = (start..start + 3).all(|place| beats.get(place).is_some_and(alike));
        if (found.tuplet_enters, found.tuplet_times) != (3, 2) || found.value < 2 || !whole {
            return Err(refused);
        }
        for place in [start + 2, start + 1] {
            self.beat = place;
            self.remove_beat()?;
        }
        self.beat = start;
        let beat = self.beat_mut()?;
        beat.duration.value = found.value / 2;
        beat.duration.tuplet_enters = 1;
        beat.duration.tuplet_times = 1;
        Ok(())
    }

    fn run(&mut self, op: &Op) -> Result<(), NoteEditError> {
        let index = self.at.track;
        match *op {
            Op::Fret {
                string,
                fret,
                duration,
                ..
            } => {
                let string = track_string(self.track, index, string)?;
                if fret > MAX_FRET {
                    return Err(NoteEditError::Fret(fret));
                }
                let value = i16::from(fret);
                self.fill(duration)?;
                let beat = self.beat_mut()?;
                match note_on(beat, string) {
                    Some(found) => {
                        let note = &mut beat.notes[found];
                        if note.value != value {
                            // Another fret is another note: no longer held.
                            if note.kind == NoteType::Tie {
                                note.kind = NoteType::Normal;
                            }
                            note.value = value;
                            self.follow_ties(string, value);
                        }
                    }
                    None => self.add_note(string, value, NoteType::Normal)?,
                }
            }
            Op::RemoveNote { string, .. } => {
                let string = track_string(self.track, index, string)?;
                self.remove_notes(&[string])?;
            }
            Op::MoveNote {
                string, to, fret, ..
            } => {
                let string = track_string(self.track, index, string)?;
                let to = track_string(self.track, index, to)?;
                if fret > MAX_FRET {
                    return Err(NoteEditError::Fret(fret));
                }
                self.move_note(string, to, i16::from(fret))?;
            }
            Op::Rest { duration, .. } => {
                self.fill(duration)?;
                let strings = self.strings()?;
                self.remove_notes(&strings)?;
                self.beat_mut()?.status = BeatStatus::Rest;
            }
            Op::Duration { duration, dots, .. } => {
                let value = note_value(duration, dots)?;
                let beat = self.beat_mut()?;
                if beat.status != BeatStatus::Empty {
                    beat.duration.value = value;
                    beat.duration.dotted = dots == 1;
                    beat.duration.double_dotted = dots == 2;
                }
            }
            Op::Tie {
                string,
                on,
                duration,
                ..
            } => {
                let string = track_string(self.track, index, string)?;
                let source = previous_note(
                    self.track,
                    self.at.voice,
                    self.at.bar,
                    self.beat,
                    string,
                    TIE_REACH,
                )
                .and_then(|(bar, beat, note)| {
                    Some(voice_of(self.track, bar, self.at.voice)?.beats[beat].notes[note].value)
                });
                if on {
                    let value = source.ok_or(NoteEditError::NoTieSource(self.at))?;
                    self.fill(duration)?;
                    let beat = self.beat_mut()?;
                    match note_on(beat, string) {
                        Some(found) => {
                            beat.notes[found].kind = NoteType::Tie;
                            beat.notes[found].value = value;
                            self.follow_ties(string, value);
                        }
                        None => self.add_note(string, value, NoteType::Tie)?,
                    }
                } else {
                    let beat = self.beat_mut()?;
                    if let Some(found) = note_on(beat, string)
                        && beat.notes[found].kind == NoteType::Tie
                    {
                        beat.notes[found].kind = NoteType::Normal;
                    }
                }
            }
            Op::InsertBeat { duration, dots, .. } => {
                let value = note_value(duration, dots)?;
                let at = self.at;
                let beats = &mut self
                    .track
                    .measures
                    .get_mut(at.bar)
                    .and_then(|measure| measure.voices.get_mut(at.voice))
                    .ok_or(NoteEditError::NoVoice(at))?
                    .beats;
                if self.beat > beats.len() {
                    return Err(NoteEditError::NoBeat(at));
                }
                let rest = Beat {
                    status: BeatStatus::Rest,
                    duration: Duration {
                        value,
                        dotted: dots == 1,
                        double_dotted: dots == 2,
                        ..Duration::default()
                    },
                    ..Beat::default()
                };
                beats.insert(self.beat, rest);
            }
            Op::RemoveBeat { .. } => self.remove_beat()?,
            Op::Triplet { duration, .. } => self.triplet(duration)?,
            // Not of one voice: see `apply_op`.
            Op::BarRepeat { .. }
            | Op::CopyBars { .. }
            | Op::RepeatStart { .. }
            | Op::RepeatEnd { .. } => {}
        }
        Ok(())
    }
}

/// A rest has no stroke, slap or vibrato.
fn clear_marks(beat: &mut Beat) {
    let effect = &mut beat.effect;
    effect.slap_effect = SlapEffect::None;
    effect.vibrato = false;
    effect.pick_stroke = BeatStrokeDirection::None;
    effect.stroke = BeatStroke::default();
    effect.arpeggio = BeatStrokeDirection::None;
}

/// The song's index of the voice's `beat`th counted beat; its length for
/// the one after the last.
fn song_beat(voice: &Voice, grace: GraceBeats, beat: usize) -> Option<usize> {
    let mut counted = voice
        .beats
        .iter()
        .enumerate()
        .filter(|(_, found)| grace.counts(found))
        .map(|(index, _)| index);
    let count = counted.clone().count();
    if beat == count {
        Some(voice.beats.len())
    } else {
        counted.nth(beat)
    }
}

/// Take every note of the bar off, unlinking what hung on them, and leave
/// each voice one empty beat. Returns the bars changed.
fn empty_bar(track: &mut Track, at: Address) -> Result<BTreeSet<usize>, NoteEditError> {
    let mut bars = BTreeSet::from([at.bar]);
    let voices = track
        .measures
        .get(at.bar)
        .ok_or(NoteEditError::NoVoice(at))?
        .voices
        .len();
    for voice in 0..voices {
        let count = voice_of(track, at.bar, voice).map_or(0, |found| found.beats.len());
        for beat in 0..count {
            let mut edit = Edit {
                track: &mut *track,
                at: Address { voice, ..at },
                beat,
                bars: BTreeSet::new(),
            };
            let strings = edit.strings()?;
            edit.remove_notes(&strings)?;
            bars.extend(edit.bars);
        }
        let beats = &mut track.measures[at.bar].voices[voice].beats;
        // Instrument and tempo changes stay on the bar.
        let change = beats
            .iter()
            .find_map(|beat| beat.effect.mix_table_change.clone());
        beats.clear();
        let mut empty = Beat {
            status: BeatStatus::Empty,
            ..Beat::default()
        };
        empty.effect.mix_table_change = change;
        beats.push(empty);
    }
    Ok(bars)
}

/// Bar `to` gets the beats of bar `from`: its notes, not its lyrics or its
/// instrument and tempo changes.
fn copy_bar(track: &mut Track, from: usize, to: Address) -> Result<BTreeSet<usize>, NoteEditError> {
    let bars = empty_bar(track, to)?;
    let mut voices: Vec<Vec<Beat>> = track
        .measures
        .get(from)
        .ok_or(NoteEditError::BarRepeat(to))?
        .voices
        .iter()
        .map(|voice| voice.beats.clone())
        .collect();
    let measure = &mut track.measures[to.bar];
    measure.simile_mark = None;
    if measure.voices.len() < voices.len() {
        measure.voices.resize_with(voices.len(), Voice::default);
    }
    voices.resize_with(measure.voices.len(), Vec::new);
    for (voice, mut beats) in measure.voices.iter_mut().zip(voices) {
        let change = voice
            .beats
            .first()
            .and_then(|beat| beat.effect.mix_table_change.clone());
        for beat in &mut beats {
            beat.effect.mix_table_change = None;
            beat.lyrics.clear();
        }
        if let Some(first) = beats.first_mut() {
            first.effect.mix_table_change = change;
            voice.beats = beats;
        }
    }
    Ok(bars)
}

/// How many bars back the bar with this repeat sign takes its notes from.
fn repeated_back(mark: Option<&str>) -> Option<usize> {
    match mark {
        Some("Simple") => Some(1),
        Some("FirstOfDouble" | "SecondOfDouble") => Some(2),
        _ => None,
    }
}

/// The bar holding the notes bar `bar` plays: itself, or the one its repeat
/// signs lead back to.
fn played_bar(track: &Track, mut bar: usize) -> Option<usize> {
    while let Some(back) = repeated_back(track.measures.get(bar)?.simile_mark.as_deref()) {
        bar = bar.checked_sub(back)?;
    }
    Some(bar)
}

/// The edits that aren't one voice's; `None` for the others.
fn apply_bar_op(
    song: &mut Song,
    op: &Op,
    target: Target,
) -> Option<Result<BTreeSet<usize>, NoteEditError>> {
    let at = op.at();
    let done = || BTreeSet::from([at.bar]);
    Some(match *op {
        Op::RepeatStart { on, .. } => song
            .measure_headers
            .get_mut(at.bar)
            .ok_or(NoteEditError::NoBeat(at))
            .map(|header| {
                header.repeat_open = on;
                done()
            }),
        Op::RepeatEnd { count, .. } => match (count, song.measure_headers.get_mut(at.bar)) {
            (1 | 100.., _) => Err(NoteEditError::Passes(count)),
            (_, None) => Err(NoteEditError::NoBeat(at)),
            (_, Some(header)) => {
                header.repeat_close = match i8::try_from(count) {
                    Ok(0) | Err(_) => -1,
                    Ok(passes) if target.close_counts_passes => passes,
                    Ok(passes) => passes - 1,
                };
                Ok(done())
            }
        },
        Op::BarRepeat { bars, .. } => {
            let track = &mut song.tracks[at.track];
            let count = track.measures.len();
            let marks: &[&str] = match bars {
                1 => &["Simple"],
                2 => &["FirstOfDouble", "SecondOfDouble"],
                _ => &[],
            };
            if usize::from(bars) > at.bar || at.bar + marks.len() > count || bars > 2 {
                return Some(Err(NoteEditError::BarRepeat(at)));
            }
            // A double sign goes, or changes, whole.
            let mut range = at.bar..at.bar + marks.len().max(1);
            let mark = |bar: usize| {
                track
                    .measures
                    .get(bar)
                    .and_then(|m| m.simile_mark.as_deref())
            };
            if mark(at.bar) == Some("SecondOfDouble") && at.bar > 0 {
                range.start -= 1;
            }
            if mark(range.end - 1) == Some("FirstOfDouble") && range.end < count {
                range.end += 1;
            }
            let mut changed = BTreeSet::new();
            for bar in range {
                match empty_bar(track, Address { bar, ..at }) {
                    Ok(bars) => changed.extend(bars),
                    Err(err) => return Some(Err(err)),
                }
                track.measures[bar].simile_mark = bar
                    .checked_sub(at.bar)
                    .and_then(|place| marks.get(place))
                    .map(|&mark| mark.to_owned());
            }
            Ok(changed)
        }
        Op::CopyBars { count, .. } => {
            let track = &mut song.tracks[at.track];
            let count = usize::from(count);
            if count == 0 || count > at.bar || at.bar + count > track.measures.len() {
                return Some(Err(NoteEditError::BarRepeat(at)));
            }
            let mut changed = BTreeSet::new();
            for offset in 0..count {
                let to = Address {
                    bar: at.bar + offset,
                    ..at
                };
                let Some(from) = played_bar(track, to.bar - count) else {
                    return Some(Err(NoteEditError::BarRepeat(at)));
                };
                match copy_bar(track, from, to) {
                    Ok(bars) => changed.extend(bars),
                    Err(err) => return Some(Err(err)),
                }
            }
            Ok(changed)
        }
        _ => return None,
    })
}

/// Replace the repeat signs of the `edited` tracks by the bars they repeat,
/// for a format without them. Returns whether there was one; the bars
/// written join `edited`.
pub fn write_out_bar_repeats(
    song: &mut Song,
    edited: &mut EditedBars,
) -> Result<bool, NoteEditError> {
    let mut written = false;
    for (&index, bars) in edited.iter_mut() {
        let Some(track) = song.tracks.get_mut(index) else {
            continue;
        };
        // In order: a repeat of a repeat copies what was just written.
        for bar in 0..track.measures.len() {
            let Some(back) = repeated_back(track.measures[bar].simile_mark.as_deref()) else {
                continue;
            };
            let at = Address {
                track: index,
                staff: 0,
                bar,
                voice: 0,
                beat: 0,
            };
            let from = bar.checked_sub(back).ok_or(NoteEditError::BarRepeat(at))?;
            bars.extend(copy_bar(track, from, at)?);
            written = true;
        }
    }
    Ok(written)
}

fn apply_op(song: &mut Song, op: &Op, target: Target) -> Result<BTreeSet<usize>, NoteEditError> {
    let at = op.at();
    if at.track >= song.tracks.len() {
        return Err(NoteEditError::NoTrack(at.track));
    }
    if at.staff != 0 {
        return Err(NoteEditError::Staff);
    }
    if let Some(done) = apply_bar_op(song, op, target) {
        return done;
    }
    if at.voice >= target.voices {
        return Err(NoteEditError::Voices(target.voices));
    }
    let track = &mut song.tracks[at.track];
    let measure = track
        .measures
        .get_mut(at.bar)
        .ok_or(NoteEditError::NoVoice(at))?;
    if measure.voices.len() <= at.voice {
        measure.voices.resize_with(at.voice + 1, Voice::default);
    }
    let voice = &mut measure.voices[at.voice];
    // The viewer draws a voice without beats as one empty beat.
    if voice.beats.is_empty() {
        voice.beats.push(Beat {
            status: BeatStatus::Empty,
            ..Beat::default()
        });
    }
    let beat = song_beat(voice, target.grace, at.beat).ok_or(NoteEditError::NoBeat(at))?;
    let mut edit = Edit {
        track,
        at,
        beat,
        bars: BTreeSet::from([at.bar]),
    };
    edit.run(op)?;
    Ok(edit.bars)
}

/// Applies `ops` in order. Returns the bars they changed; on an error the
/// song is left part edited.
pub fn apply_ops(song: &mut Song, ops: &[Op], target: Target) -> Result<EditedBars, NoteEditError> {
    let mut edited = EditedBars::new();
    for op in ops {
        let bars = apply_op(song, op, target)?;
        edited.entry(op.at().track).or_default().extend(bars);
    }
    Ok(edited)
}

/// A beat as `4. 6:3 5:2~`: note value, dots, tuplet, then `r` or its notes
/// by string from the lowest (`~` tied, `x` dead).
fn beat_notation(track: &Track, beat: &Beat) -> String {
    let duration = &beat.duration;
    let mut text = duration.value.to_string();
    if duration.double_dotted {
        text.push_str("..");
    } else if duration.dotted {
        text.push('.');
    }
    if (duration.tuplet_enters, duration.tuplet_times) != (1, 1) {
        text.push_str(&format!(
            "/{}:{}",
            duration.tuplet_enters, duration.tuplet_times
        ));
    }
    let count = i16::try_from(track.strings.len()).unwrap_or(0);
    let mut notes: Vec<(i16, String)> = beat
        .notes
        .iter()
        .filter(|note| sounding(note) && beat.status == BeatStatus::Normal)
        .map(|note| {
            let number = i16::from(note.string);
            let string = if strings_from_highest(track) {
                count + 1 - number
            } else {
                number
            };
            let fret = match note.kind {
                NoteType::Dead => "x".to_owned(),
                NoteType::Tie => format!("{}~", note.value),
                _ => note.value.to_string(),
            };
            (string, format!(" {string}:{fret}"))
        })
        .collect();
    notes.sort();
    if notes.is_empty() {
        text.push_str(" r");
    }
    notes.iter().for_each(|(_, note)| text.push_str(note));
    text
}

/// The repeat signs of a track's bar: `|:`, `:|3` (played three times),
/// `%` and `%%` (of one bar, of two).
pub fn bar_marks(song: &Song, track: usize, bar: usize, target: Target) -> String {
    let mut marks = Vec::new();
    if let Some(header) = song.measure_headers.get(bar) {
        if header.repeat_open {
            marks.push("|:".to_owned());
        }
        let passes = i16::from(header.repeat_close) + i16::from(!target.close_counts_passes);
        if header.repeat_close >= 0 && passes > 1 {
            marks.push(format!(":|{passes}"));
        }
    }
    let simile = song
        .tracks
        .get(track)
        .and_then(|track| track.measures.get(bar))
        .and_then(|measure| measure.simile_mark.as_deref());
    match simile {
        Some("Simple") => marks.push("%".to_owned()),
        Some("FirstOfDouble" | "SecondOfDouble") => marks.push("%%".to_owned()),
        _ => {}
    }
    marks.join(" ")
}

/// What is written in a bar, voice by voice, grace beats left out. An empty
/// beat counts as the quarter rest the formats without one write; voices
/// holding only that are left out at the end.
pub fn bar_notation(track: &Track, bar: usize, grace: GraceBeats) -> Vec<Vec<String>> {
    let nothing = || vec!["4 r".to_owned()];
    let mut voices: Vec<Vec<String>> = track.measures.get(bar).map_or_else(Vec::new, |measure| {
        measure
            .voices
            .iter()
            .map(|voice| {
                let beats: Vec<String> = voice
                    .beats
                    .iter()
                    .filter(|beat| grace.counts(beat))
                    .map(|beat| beat_notation(track, beat))
                    .collect();
                if beats.is_empty() { nothing() } else { beats }
            })
            .collect()
    });
    while voices.last().is_some_and(|voice| *voice == nothing()) {
        voices.pop();
    }
    voices
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::legacy::effects::GraceEffect;
    use crate::model::legacy::note::NoteEffect;
    use std::path::Path;

    /// A case the TypeScript preview runs too (`editOps.test.ts`).
    #[derive(Deserialize)]
    struct Case {
        name: String,
        file: String,
        ops: Vec<Op>,
        /// The bars afterwards: 0-based index and voices.
        bars: Vec<(usize, Vec<Vec<String>>)>,
        /// [`bar_marks`] of some of them.
        #[serde(default)]
        marks: Vec<(usize, String)>,
    }

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn load(name: &str) -> Result<Song, Box<dyn std::error::Error>> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name);
        let data = std::fs::read(&path)?;
        let mut song = Song::default();
        match path.extension().and_then(|ext| ext.to_str()) {
            Some("gp3") => song.read_gp3(&data)?,
            Some("gp4") => song.read_gp4(&data)?,
            Some("gp5") => song.read_gp5(&data)?,
            Some("gpx") => song.read_gpx(&data)?,
            _ => song.read_gp(&data)?,
        }
        Ok(song)
    }

    fn target_of(name: &str) -> Target {
        Target::of_extension(name.rsplit('.').next().unwrap_or_default())
    }

    #[test]
    fn shared_cases() -> TestResult {
        let cases: Vec<Case> = serde_json::from_str(include_str!("../../../test/note_edits.json"))?;
        for case in cases {
            let mut song = load(&case.file)?;
            let target = target_of(&case.file);
            let grace = target.grace;
            let edited = apply_ops(&mut song, &case.ops, target)?;
            let track = case.ops.first().ok_or("a case without ops")?.at().track;
            for (bar, voices) in &case.bars {
                let read = bar_notation(&song.tracks[track], *bar, grace);
                assert_eq!(&read, voices, "{}: bar {bar}", case.name);
            }
            for (bar, marks) in &case.marks {
                let read = bar_marks(&song, track, *bar, target);
                assert_eq!(&read, marks, "{}: marks of bar {bar}", case.name);
            }
            let listed: BTreeSet<usize> = case.bars.iter().map(|(bar, _)| *bar).collect();
            assert!(
                edited[&track].is_subset(&listed),
                "{}: edited {:?}, listed {listed:?}",
                case.name,
                edited[&track]
            );
        }
        Ok(())
    }

    fn at(bar: usize, beat: usize) -> Address {
        Address {
            track: 0,
            staff: 0,
            bar,
            voice: 0,
            beat,
        }
    }

    fn fret(address: Address, string: u8) -> Op {
        Op::Fret {
            at: address,
            string,
            fret: 1,
            duration: 3,
        }
    }

    #[test]
    fn bad_addresses_and_values_are_refused() -> TestResult {
        let song = load("001_Funky_Guy.gp5")?;
        let target = Target::of_extension("gp5");
        let refused = |op: Op| apply_ops(&mut song.clone(), &[op], target).err();
        let here = at(0, 0);
        assert_eq!(
            refused(fret(Address { track: 99, ..here }, 1)),
            Some(NoteEditError::NoTrack(99))
        );
        assert_eq!(
            refused(fret(Address { staff: 1, ..here }, 1)),
            Some(NoteEditError::Staff)
        );
        let voice = Address { voice: 9, ..here };
        assert_eq!(refused(fret(voice, 1)), Some(NoteEditError::Voices(2)));
        let far = at(0, 999);
        assert_eq!(refused(fret(far, 1)), Some(NoteEditError::NoBeat(far)));
        assert_eq!(
            refused(fret(here, 9)),
            Some(NoteEditError::NoString {
                track: 0,
                string: 9
            })
        );
        assert_eq!(
            refused(Op::Fret {
                at: here,
                string: 1,
                fret: 100,
                duration: 3
            }),
            Some(NoteEditError::Fret(100))
        );
        assert_eq!(
            refused(Op::Duration {
                at: here,
                duration: 8,
                dots: 0
            }),
            Some(NoteEditError::Duration {
                duration: 8,
                dots: 0
            })
        );
        assert_eq!(
            refused(Op::Tie {
                at: here,
                string: 1,
                on: true,
                duration: 3
            }),
            Some(NoteEditError::NoTieSource(here))
        );
        Ok(())
    }

    #[test]
    fn structure_refusals() -> TestResult {
        let song = load("001_Funky_Guy.gp5")?;
        let target = Target::of_extension("gp5");
        let refused = |op: Op| apply_ops(&mut song.clone(), &[op], target).err();
        let here = at(0, 0);
        let third = Address { voice: 2, ..here };
        assert_eq!(refused(fret(third, 1)), Some(NoteEditError::Voices(2)));
        for bars in [1, 2, 3] {
            assert_eq!(
                refused(Op::BarRepeat { at: here, bars }),
                Some(NoteEditError::BarRepeat(here))
            );
        }
        assert_eq!(
            refused(Op::CopyBars { at: here, count: 4 }),
            Some(NoteEditError::BarRepeat(here))
        );
        assert_eq!(
            refused(Op::RepeatEnd { at: here, count: 1 }),
            Some(NoteEditError::Passes(1))
        );
        let far = at(99, 0);
        for op in [
            Op::RepeatStart { at: far, on: true },
            Op::RepeatEnd { at: far, count: 2 },
        ] {
            assert_eq!(refused(op), Some(NoteEditError::NoBeat(far)));
        }
        Ok(())
    }

    #[test]
    fn repeat_signs_are_written_out() -> TestResult {
        let mut song = load("001_Funky_Guy.gp5")?;
        let target = Target::of_extension("gp5");
        let before = bar_notation(&song.tracks[0], 0, target.grace);
        let op = Op::BarRepeat {
            at: at(1, 0),
            bars: 1,
        };
        let mut edited = apply_ops(&mut song, &[op], target)?;
        assert_eq!(bar_marks(&song, 0, 1, target), "%");
        assert!(write_out_bar_repeats(&mut song, &mut edited)?);
        assert_eq!(bar_marks(&song, 0, 1, target), "");
        assert_eq!(bar_notation(&song.tracks[0], 1, target.grace), before);
        assert!(!write_out_bar_repeats(&mut song, &mut edited)?);
        Ok(())
    }

    #[test]
    fn a_repeated_bar_is_copied_as_what_it_plays() -> TestResult {
        let mut song = load("keysig.gp")?;
        let target = Target::of_extension("gp");
        let first = bar_notation(&song.tracks[0], 0, target.grace);
        let ops = [
            Op::BarRepeat {
                at: at(1, 0),
                bars: 1,
            },
            Op::CopyBars {
                at: at(2, 0),
                count: 2,
            },
        ];
        apply_ops(&mut song, &ops, target)?;
        for bar in [2, 3] {
            assert_eq!(bar_notation(&song.tracks[0], bar, target.grace), first);
            assert_eq!(bar_marks(&song, 0, bar, target), "");
        }
        Ok(())
    }

    #[test]
    fn grace_beats_are_not_counted_when_they_are_beats() {
        let grace = Note {
            kind: NoteType::Normal,
            effect: NoteEffect {
                grace: Some(GraceEffect::default()),
                ..NoteEffect::default()
            },
            ..Note::default()
        };
        let voice = Voice {
            beats: vec![
                Beat {
                    notes: vec![grace],
                    ..Beat::default()
                },
                Beat::default(),
            ],
            ..Voice::default()
        };
        assert_eq!(song_beat(&voice, GraceBeats::OnNotes, 1), Some(1));
        assert_eq!(song_beat(&voice, GraceBeats::AsBeats, 0), Some(1));
        assert_eq!(song_beat(&voice, GraceBeats::AsBeats, 1), Some(2));
        assert_eq!(song_beat(&voice, GraceBeats::AsBeats, 2), None);
    }
}
