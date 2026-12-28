//! A track's voices as LilyPond needs them: every beat with its exact time
//! in its bar, its notes and its grace notes.

use std::collections::HashMap;

use super::length::Length;
use super::syntax;
use crate::analysis::staves::{string_count, strings_from_lowest};
use crate::audio::midi_export::{content_measure, is_percussion};
use crate::convert::loss::LossReport;
use crate::model::optimized::beat::{Beat, Duration};
use crate::model::optimized::global::{InstrumentKind, MeasureIndex, Score};
use crate::model::optimized::note::{Note, NoteValue, Notehead, Pitch, TechniqueKind};
use crate::model::optimized::spans::BeatRef;
use crate::model::optimized::track::Track;

/// A gap shorter than this part of a quarter is a rounded position.
const ROUNDING: u32 = 32;

/// What a note head stands for.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Sound {
    Pitch(Pitch),
    Drum(&'static str),
}

impl Sound {
    /// Its place in a chord, from the bottom.
    fn height(self) -> i32 {
        match self {
            Sound::Pitch(pitch) => pitch.midi(),
            Sound::Drum(_) => 0,
        }
    }

    pub(super) fn text(self) -> String {
        match self {
            Sound::Pitch(pitch) => syntax::pitch(pitch),
            Sound::Drum(name) => name.to_string(),
        }
    }
}

#[derive(Debug)]
pub(super) struct Head<'score> {
    pub sound: Sound,
    /// From the highest, 1; `None` when its fret there isn't its pitch.
    pub string: Option<u8>,
    pub note: &'score Note,
}

#[derive(Debug)]
pub(super) struct GraceHead {
    pub sound: Sound,
    pub string: Option<u8>,
    pub dead: bool,
}

/// How a grace note goes on to its main one.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum GraceJoin {
    Slur,
    Slide,
}

#[derive(Debug)]
pub(super) struct GraceChord {
    pub heads: Vec<GraceHead>,
    pub value: NoteValue,
    pub slash: bool,
    /// Follows its beat.
    pub after: bool,
    pub join: Option<GraceJoin>,
}

impl GraceChord {
    pub(super) fn length(&self) -> Length {
        Length::new(1, u64::from(self.value.denominator()))
    }
}

/// A beat to write.
#[derive(Debug)]
pub(super) struct Placed<'score> {
    pub bar: usize,
    /// From the bar's start.
    pub at: Length,
    /// The same in the file's ticks.
    pub tick: u32,
    pub length: Length,
    pub beat: &'score Beat,
    /// Where the file has it; `None` in a bar written out again for `%`.
    pub source: Option<BeatRef>,
    /// From the lowest.
    pub heads: Vec<Head<'score>>,
    pub graces: Vec<GraceChord>,
    /// The voice's only beat in the bar, and a rest.
    pub whole_rest: bool,
}

impl Placed<'_> {
    pub(super) fn end(&self) -> Length {
        self.at.plus(self.length)
    }
}

#[derive(Debug, Default)]
pub(super) struct Voice<'score> {
    pub beats: Vec<Placed<'score>>,
    /// Its beats in each bar, as a range of `beats`.
    pub bars: Vec<std::ops::Range<usize>>,
}

/// How a track's notes are read.
struct Look {
    percussion: bool,
    /// The open strings' pitches, from the highest string.
    open: Vec<i32>,
    /// Strings numbered from the lowest.
    turned: bool,
}

/// A track's open strings from the lowest.
pub(super) fn open_strings(score: &Score, track: &Track) -> Vec<Pitch> {
    let instrument = score.instruments.get(usize::from(track.instrument.0));
    let Some(InstrumentKind::Stringed { tuning, .. }) =
        instrument.map(|instrument| &instrument.kind)
    else {
        return Vec::new();
    };
    let mut tuning = tuning.clone();
    if tuning.first().map(|pitch| pitch.midi()) > tuning.last().map(|pitch| pitch.midi()) {
        tuning.reverse();
    }
    tuning
}

pub(super) fn is_drums(score: &Score, track: &Track) -> bool {
    let instrument = score.instruments.get(usize::from(track.instrument.0));
    instrument.is_some_and(is_percussion)
}

/// The track's voices holding anything, by id.
pub(super) fn voices<'score>(
    score: &'score Score,
    track: &'score Track,
    losses: &mut LossReport,
) -> Vec<Voice<'score>> {
    let mut open: Vec<i32> = open_strings(score, track)
        .iter()
        .map(|pitch| pitch.midi())
        .collect();
    open.reverse();
    let look = Look {
        percussion: is_drums(score, track),
        turned: string_count(score, track) > 0 && strings_from_lowest(score, track),
        open,
    };
    let bar_count = score.timeline.len();
    let mut voices: std::collections::BTreeMap<u8, Voice> = std::collections::BTreeMap::new();
    let mut flats = false;
    for (bar, measure) in score.timeline.iter().enumerate() {
        if let Some(key) = &measure.key_signature {
            flats = key.fifths() < 0;
        }
        let from = content_measure(track, bar);
        let Some(data) = from.and_then(|from| track.measures.get(&from)) else {
            continue;
        };
        let own = from == Some(measure.index);
        if !own {
            losses.note("Bar repeat sign (bar written out)");
        }
        for (&id, content) in &data.voices {
            if content.beats.iter().all(|beat| beat.gp_empty) {
                continue;
            }
            let voice = voices.entry(id).or_default();
            voice.bars.resize(bar, voice.beats.len()..voice.beats.len());
            let from = voice.beats.len();
            let reader = BarReader {
                look: &look,
                flats,
                bar,
                quarter: measure.quarter(),
                source: own.then_some((data.measure_index, id)),
            };
            voice.beats.extend(reader.beats(content, losses));
            voice.bars.push(from..voice.beats.len());
        }
    }
    let mut voices: Vec<Voice> = voices.into_values().collect();
    for voice in &mut voices {
        voice
            .bars
            .resize(bar_count, voice.beats.len()..voice.beats.len());
    }
    voices.retain(|voice| !voice.beats.is_empty());
    voices
}

struct BarReader<'look> {
    look: &'look Look,
    flats: bool,
    bar: usize,
    quarter: u32,
    source: Option<(MeasureIndex, u8)>,
}

impl BarReader<'_> {
    fn beats<'score>(
        &self,
        voice: &'score crate::model::optimized::beat::Voice,
        losses: &mut LossReport,
    ) -> Vec<Placed<'score>> {
        let starts = voice.beat_starts(self.quarter);
        let mut beats: Vec<Placed> = Vec::new();
        let mut pending: Vec<GraceChord> = Vec::new();
        let mut cursor = Length::ZERO;
        let mut end = 0_u32;
        for (index, (beat, start)) in voice.beats.iter().zip(starts).enumerate() {
            if beat.gp_empty {
                continue;
            }
            if beat.is_grace_beat() {
                pending.extend(self.grace_beat(beat));
                continue;
            }
            // Written lengths are exact, ticks rounded: they only tell the
            // gaps.
            let gap = start.saturating_sub(end);
            if gap > self.quarter / ROUNDING {
                cursor = cursor.plus(Length::of_ticks(gap, self.quarter));
            }
            end = start.saturating_add(beat.duration.ticks(self.quarter));
            let length = Length::of(&beat.duration);
            let mut graces = std::mem::take(&mut pending);
            graces.extend(self.model_graces(beat));
            graces.extend(self.fret_grace(beat));
            beats.push(Placed {
                bar: self.bar,
                at: cursor,
                tick: start,
                length,
                beat,
                source: self.source.map(|(measure, voice)| BeatRef {
                    measure,
                    voice,
                    beat: index,
                }),
                heads: self.heads(beat, losses),
                graces,
                whole_rest: false,
            });
            cursor = cursor.plus(length);
        }
        if let [only] = beats.as_mut_slice()
            && only.heads.is_empty()
            && only.graces.is_empty()
            && only.at.is_zero()
        {
            only.whole_rest = true;
        }
        beats
    }

    fn heads<'score>(&self, beat: &'score Beat, losses: &mut LossReport) -> Vec<Head<'score>> {
        if beat.is_rest() {
            return Vec::new();
        }
        let mut heads: Vec<Head> = Vec::new();
        for note in &beat.notes {
            let Some(sound) = self.sound(note, losses) else {
                // MusicXML's rests are such notes, on no string.
                let rest = note.string.is_none() && note.display_pitch.is_none();
                losses.note_n("Note without a pitch", usize::from(!rest));
                continue;
            };
            let string = self.string(note, sound);
            if string.is_none() && note.string.is_some() && !self.look.percussion {
                losses.note("String whose fret isn't the note's pitch");
            }
            // The same drum twice is one.
            if self.look.percussion && heads.iter().any(|head| head.sound == sound) {
                continue;
            }
            heads.push(Head {
                sound,
                string,
                note,
            });
        }
        heads.sort_by_key(|head| head.sound.height());
        heads
    }

    fn sound(&self, note: &Note, losses: &mut LossReport) -> Option<Sound> {
        if !self.look.percussion {
            return note.pitch.map(Sound::Pitch);
        }
        let midi = note
            .pitch
            .map(|pitch| pitch.midi())
            .or_else(|| note.fret.map(i32::from));
        let name = midi.and_then(syntax::drum).unwrap_or_else(|| {
            losses.note("Drum outside General MIDI (snare instead)");
            "sn"
        });
        Some(Sound::Drum(name))
    }

    /// The note's string from the highest, if its fret there is its pitch:
    /// LilyPond works the fret out.
    fn string(&self, note: &Note, sound: Sound) -> Option<u8> {
        let string = self.turned(note.string?)?;
        let open = self.look.open.get(usize::from(string) - 1)?;
        let Sound::Pitch(pitch) = sound else {
            return None;
        };
        (open + i32::from(note.fret?) == pitch.midi()).then_some(string)
    }

    fn turned(&self, string: u8) -> Option<u8> {
        let count = u8::try_from(self.look.open.len()).unwrap_or(u8::MAX);
        if string == 0 || string > count {
            return None;
        }
        Some(if self.look.turned {
            count + 1 - string
        } else {
            string
        })
    }

    fn grace_head(&self, note: &Note) -> Option<GraceHead> {
        let sound = self.sound(note, &mut LossReport::new())?;
        Some(GraceHead {
            sound,
            string: self.string(note, sound),
            dead: note.notehead == Some(Notehead::X),
        })
    }

    /// A grace beat of its own, as GP6–7 have them.
    fn grace_beat(&self, beat: &Beat) -> Option<GraceChord> {
        let slash = beat
            .notes
            .iter()
            .filter_map(|note| note.gp_grace.as_ref())
            .all(|grace| !grace.is_on_beat);
        chord(
            beat.notes.iter().filter_map(|note| self.grace_head(note)),
            GraceChord {
                heads: Vec::new(),
                value: beat.duration.base,
                slash,
                after: false,
                join: beat.notes.iter().find_map(grace_join),
            },
        )
    }

    /// The model's own (MusicXML, MuseScore).
    fn model_graces(&self, beat: &Beat) -> Vec<GraceChord> {
        let mut graces: Vec<GraceChord> = Vec::new();
        for grace in &beat.grace_notes {
            let Some(head) = self.grace_head(&grace.note) else {
                continue;
            };
            match graces.last_mut() {
                Some(previous) if grace.with_previous => {
                    previous.heads.push(head);
                    previous.heads.sort_by_key(|head| head.sound.height());
                }
                _ => graces.push(GraceChord {
                    heads: vec![head],
                    value: grace
                        .duration
                        .as_ref()
                        .map_or(NoteValue::Eighth, |duration: &Duration| duration.base),
                    slash: grace.slash,
                    after: grace.after,
                    join: grace_join(&grace.note).filter(|_| !grace.after),
                }),
            }
        }
        graces
    }

    /// A GP3–5 grace effect: the frets it names, on their notes' strings.
    fn fret_grace(&self, beat: &Beat) -> Option<GraceChord> {
        if self.look.percussion || beat.is_rest() {
            return None;
        }
        let mut slash = true;
        let mut join = None;
        let heads: Vec<GraceHead> = beat
            .notes
            .iter()
            .filter_map(|note| {
                let grace = note.gp_grace.as_ref()?;
                let (fret, pitch) = (note.fret?, note.pitch?);
                let grace_fret = u8::try_from(grace.fret).ok().filter(|held| *held != fret)?;
                slash &= !grace.is_on_beat;
                join = join.or(match grace.transition {
                    1 => Some(GraceJoin::Slide),
                    2 | 3 => Some(GraceJoin::Slur),
                    _ => None,
                });
                let midi = pitch.midi() - i32::from(fret) + i32::from(grace_fret);
                Some(GraceHead {
                    sound: Sound::Pitch(Pitch::spelled(midi, self.flats)),
                    // Its string holds if the main note's does.
                    string: self.string(note, Sound::Pitch(pitch)),
                    dead: grace.is_dead,
                })
            })
            .collect();
        chord(
            heads.into_iter(),
            GraceChord {
                heads: Vec::new(),
                value: NoteValue::Eighth,
                slash,
                after: false,
                join,
            },
        )
    }
}

fn chord(heads: impl Iterator<Item = GraceHead>, empty: GraceChord) -> Option<GraceChord> {
    let mut heads: Vec<GraceHead> = heads.collect();
    heads.sort_by_key(|head| head.sound.height());
    (!heads.is_empty()).then_some(GraceChord { heads, ..empty })
}

fn grace_join(note: &Note) -> Option<GraceJoin> {
    note.techniques
        .iter()
        .find_map(|technique| match technique.kind {
            TechniqueKind::HammerOn | TechniqueKind::PullOff | TechniqueKind::SlideLegato => {
                Some(GraceJoin::Slur)
            }
            TechniqueKind::SlideUp | TechniqueKind::Glissando => Some(GraceJoin::Slide),
            _ => None,
        })
}

/// The exact times of the beats, by bar and tick.
#[derive(Debug, Default)]
pub(super) struct Times(HashMap<(usize, u32), Length>);

impl Times {
    pub(super) fn add(&mut self, voices: &[Voice]) {
        for beat in voices.iter().flat_map(|voice| &voice.beats) {
            self.0.entry((beat.bar, beat.tick)).or_insert(beat.at);
        }
    }

    pub(super) fn at(&self, bar: usize, tick: u32, quarter: u32) -> Length {
        let known = self.0.get(&(bar, tick)).copied();
        known.unwrap_or_else(|| Length::of_ticks(tick, quarter))
    }
}
