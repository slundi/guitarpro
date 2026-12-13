//! Merging two tracks into a new one (a lead guitar and the solo or intro
//! written on a track of its own): bar by bar, the new track plays the
//! first track's notes, the second's, or both as separate voices.
//!
//! - The new track is the first track's copy (instrument, tuning, capo,
//!   settings) and is **appended**: the other tracks keep their numbers.
//! - It gets a MIDI channel of its own where one is free, so the two
//!   originals can be muted while it plays.
//! - The second track's notes keep their pitch: on another tuning (or capo)
//!   they move to the first track's strings, on the same string when it
//!   reaches them, else on the one nearest the fret they were written at.
//!   A note no string reaches is left out (counted).
//! - A tie into a bar whose voice comes from another track than the bar
//!   before becomes a plain note (its start isn't there to hold).
//!
//! [`plan_merge`] tells what each bar holds (for a preview); [`merge_tracks`]
//! builds the new track.

use std::collections::{BTreeMap, HashMap, HashSet};

use thiserror::Error;

use crate::audio::midi::{ChannelSlots, MidiChannel, default_channel_table};
use crate::model::gpif_chord::GpifChordItem;
use crate::model::legacy::beat::Voice;
use crate::model::legacy::enums::NoteType;
use crate::model::legacy::measure::Measure;
use crate::model::legacy::note::Note;
use crate::model::legacy::song::Song;
use crate::model::legacy::track::Track;

/// Frets assumed when a track doesn't say how many it has.
const DEFAULT_FRETS: u8 = 24;

/// Which track a bar of the merged track takes its notes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BarTake {
    First,
    Second,
    /// Both, the second track's voices in the voices the first leaves free.
    Both,
}

/// What one bar of the two tracks holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MergeBar {
    /// The first track plays a note in it.
    pub first_plays: bool,
    pub second_plays: bool,
    /// The voices both play in fit in the voices the format holds.
    pub both_fit: bool,
    /// The second track's notes no string of the first track's instrument
    /// reaches (left out when the bar takes them).
    pub out_of_range: u16,
}

impl MergeBar {
    /// Both tracks play: a choice to make.
    pub fn conflict(&self) -> bool {
        self.first_plays && self.second_plays
    }

    /// The take without a choice: the second track only where the first is
    /// silent, else the first.
    pub fn default_take(&self) -> BarTake {
        if self.second_plays && !self.first_plays {
            BarTake::Second
        } else {
            BarTake::First
        }
    }

    /// Whether the bar can take `take`.
    pub fn allows(&self, take: BarTake) -> bool {
        take != BarTake::Both || self.both_fit
    }
}

/// Every bar of a merge, for a preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergePlan {
    pub bars: Vec<MergeBar>,
    /// The second track's notes move to the first track's strings (another
    /// tuning, string count or capo).
    pub refret: bool,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MergeError {
    #[error("track {index} doesn't exist (the score has {count})")]
    NoTrack { index: usize, count: usize },
    #[error("a track can't be merged with itself")]
    SameTrack,
    #[error("a drum track can't be merged with a pitched track")]
    DrumsAndPitched,
    #[error("bar {} doesn't exist (the score has {count})", bar + 1)]
    NoBar { bar: usize, count: usize },
    #[error("bar {}: the two tracks' voices don't fit together ({limit} at most)", bar + 1)]
    VoicesDontFit { bar: usize, limit: usize },
}

/// A merge to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeRequest {
    /// 0-based track indexes.
    pub first: usize,
    pub second: usize,
    /// By bar (0-based): the take where it isn't [`MergeBar::default_take`].
    pub takes: BTreeMap<usize, BarTake>,
    /// The new track's name.
    pub name: String,
    /// The most voices a bar holds in the format the song will be written
    /// as (GP3/4: 1, GP5: 2, GP6/7: 4).
    pub voice_limit: usize,
}

/// What a merge did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeOutcome {
    /// The new track's index (the last).
    pub track: usize,
    /// The second track's notes left out: no string reaches them.
    pub dropped_notes: usize,
    /// Ties made plain notes: the bar before came from the other track.
    pub untied_notes: usize,
    /// No MIDI channel was free: the new track shares one, so muting the
    /// track that has it mutes the new one too.
    pub shared_channel: bool,
}

/// What each bar of `first` and `second` holds, written in a format whose
/// bars hold `voice_limit` voices.
pub fn plan_merge(
    song: &Song,
    first: usize,
    second: usize,
    voice_limit: usize,
) -> Result<MergePlan, MergeError> {
    let (base, other) = tracks_of(song, first, second)?;
    let frets = Fretting::new(other, base);
    let limit = voice_limit.max(1);
    let bars = base
        .measures
        .iter()
        .enumerate()
        .map(|(bar, measure)| {
            let base_voices = playing_voices(Some(measure));
            let other_measure = other.measures.get(bar);
            let other_voices = playing_voices(other_measure);
            let out_of_range = match other_measure {
                Some(measure) if !frets.same => other_voices
                    .iter()
                    .filter_map(|&voice| measure.voices.get(voice))
                    .flat_map(|voice| &voice.beats)
                    .map(|beat| frets.place(&beat.notes).1)
                    .sum::<usize>(),
                _ => 0,
            };
            MergeBar {
                first_plays: !base_voices.is_empty(),
                second_plays: !other_voices.is_empty(),
                both_fit: base_voices.len() + other_voices.len() <= limit,
                out_of_range: u16::try_from(out_of_range).unwrap_or(u16::MAX),
            }
        })
        .collect();
    Ok(MergePlan {
        bars,
        refret: !frets.same,
    })
}

/// Append the merge of `request.first` and `request.second` to `song`.
/// Nothing changes when the request is refused.
pub fn merge_tracks(song: &mut Song, request: &MergeRequest) -> Result<MergeOutcome, MergeError> {
    let plan = plan_merge(song, request.first, request.second, request.voice_limit)?;
    let limit = request.voice_limit.max(1);
    for (&bar, &take) in &request.takes {
        let Some(info) = plan.bars.get(bar) else {
            return Err(MergeError::NoBar {
                bar,
                count: plan.bars.len(),
            });
        };
        if !info.allows(take) {
            return Err(MergeError::VoicesDontFit { bar, limit });
        }
    }

    let base = &song.tracks[request.first];
    let other = &song.tracks[request.second];
    let index = song.tracks.len();
    let frets = Fretting::new(other, base);
    let mut diagrams = Diagrams::new(base, other, frets.same);
    let mut dropped_notes = 0;
    let mut untied_notes = 0;
    // By voice of the bar before: the track and voice its notes came from.
    let mut before: Vec<Option<(BarTake, usize)>> = Vec::new();
    let mut measures = Vec::with_capacity(base.measures.len());
    for (bar, template) in base.measures.iter().enumerate() {
        let take = request
            .takes
            .get(&bar)
            .copied()
            .unwrap_or_else(|| plan.bars[bar].default_take());
        let other_measure = other.measures.get(bar);
        let mut built = BarBuilder::default();
        if take != BarTake::Second {
            for (number, voice) in template.voices.iter().enumerate() {
                built.put(number, voice.clone(), (BarTake::First, number));
            }
        }
        if take != BarTake::First {
            let free: Vec<usize> = if take == BarTake::Both {
                let taken = playing_voices(Some(template));
                (0..limit).filter(|slot| !taken.contains(slot)).collect()
            } else {
                (0..other_measure.map_or(0, |measure| measure.voices.len())).collect()
            };
            let wanted = if take == BarTake::Both {
                playing_voices(other_measure)
            } else {
                free.clone()
            };
            for (&number, &slot) in wanted.iter().zip(&free) {
                let Some(voice) = other_measure.and_then(|measure| measure.voices.get(number))
                else {
                    continue;
                };
                let (moved, dropped) = frets.voice(voice, &mut diagrams);
                dropped_notes += dropped;
                built.put(slot, moved, (BarTake::Second, number));
            }
        }
        untied_notes += built.cut_ties(&before);
        before = built.origins.clone();
        measures.push(Measure {
            track_index: index,
            voices: built.voices,
            ..template.clone()
        });
    }

    let (channel_index, shared_channel) = new_channel(song, request.first);
    let base = &song.tracks[request.first];
    let track = Track {
        number: i32::try_from(index + 1).unwrap_or(i32::MAX),
        channel_index,
        port: u8::try_from(channel_index / 16 + 1).unwrap_or(1),
        solo: false,
        mute: false,
        visible: true,
        name: request.name.clone(),
        measures,
        gpif_diagrams: diagrams.items,
        // The lyrics stay on the tracks they're sung on.
        lyrics: Vec::new(),
        ..base.clone()
    };
    song.tracks.push(track);
    Ok(MergeOutcome {
        track: index,
        dropped_notes,
        untied_notes,
        shared_channel,
    })
}

fn tracks_of(song: &Song, first: usize, second: usize) -> Result<(&Track, &Track), MergeError> {
    let count = song.tracks.len();
    let track = |index: usize| {
        song.tracks
            .get(index)
            .ok_or(MergeError::NoTrack { index, count })
    };
    let (base, other) = (track(first)?, track(second)?);
    if first == second {
        return Err(MergeError::SameTrack);
    }
    if base.percussion_track != other.percussion_track {
        return Err(MergeError::DrumsAndPitched);
    }
    Ok((base, other))
}

fn is_struck(note: &Note) -> bool {
    note.kind != NoteType::Rest
}

/// The voices of a bar that play a note.
fn playing_voices(measure: Option<&Measure>) -> Vec<usize> {
    measure.map_or_else(Vec::new, |measure| {
        measure
            .voices
            .iter()
            .enumerate()
            .filter(|(_, voice)| {
                voice
                    .beats
                    .iter()
                    .any(|beat| beat.notes.iter().any(is_struck))
            })
            .map(|(number, _)| number)
            .collect()
    })
}

/// A bar of the new track being put together: its voices, and where each
/// came from.
#[derive(Default)]
struct BarBuilder {
    voices: Vec<Voice>,
    origins: Vec<Option<(BarTake, usize)>>,
}

impl BarBuilder {
    fn put(&mut self, slot: usize, voice: Voice, origin: (BarTake, usize)) {
        if self.voices.len() <= slot {
            let measure_index = voice.measure_index;
            self.voices.resize_with(slot + 1, || Voice {
                measure_index,
                ..Voice::default()
            });
            self.origins.resize(slot + 1, None);
        }
        self.voices[slot] = voice;
        self.origins[slot] = Some(origin);
    }

    /// Ties at the start of a voice whose bar before came from elsewhere
    /// (`before`: its origins) become plain notes; how many.
    fn cut_ties(&mut self, before: &[Option<(BarTake, usize)>]) -> usize {
        let mut cut = 0;
        for (slot, voice) in self.voices.iter_mut().enumerate() {
            let origin = self.origins.get(slot).copied().flatten();
            if origin.is_some() && before.get(slot).copied().flatten() == origin {
                continue;
            }
            // Only the notes before the voice's first struck beat can be
            // tied from the bar before.
            for beat in &mut voice.beats {
                let mut struck = false;
                for note in &mut beat.notes {
                    if note.kind == NoteType::Tie {
                        note.kind = NoteType::Normal;
                        cut += 1;
                    }
                    struck |= is_struck(note);
                }
                if struck {
                    break;
                }
            }
        }
        cut
    }
}

/// Moving notes from one instrument's strings to another's.
struct Fretting<'a> {
    from: &'a Track,
    to: &'a Track,
    /// Same strings and capo (or drums): notes are copied as they are.
    same: bool,
}

impl<'a> Fretting<'a> {
    fn new(from: &'a Track, to: &'a Track) -> Self {
        let same =
            from.percussion_track || (from.strings == to.strings && from.offset == to.offset);
        Self { from, to, same }
    }

    fn frets(&self) -> i32 {
        i32::from(if self.to.fret_count == 0 {
            DEFAULT_FRETS
        } else {
            self.to.fret_count
        })
    }

    /// The sounding pitch of `note` on the source instrument.
    fn pitch(&self, note: &Note) -> Option<i32> {
        let index = usize::try_from(note.string).ok()?.checked_sub(1)?;
        let tuning = self.from.strings.get(index)?.1;
        Some(i32::from(tuning) + self.from.offset + i32::from(note.value))
    }

    /// `notes` (one beat's) on the target strings, in their order, and how
    /// many found no string.
    fn place(&self, notes: &[Note]) -> (Vec<Note>, usize) {
        if self.same {
            return (notes.to_vec(), 0);
        }
        // Each struck note's strings: (string number, fret).
        let options: Vec<Vec<(i8, i32)>> = notes
            .iter()
            .map(|note| {
                let Some(pitch) = self.pitch(note).filter(|_| is_struck(note)) else {
                    return Vec::new();
                };
                self.to
                    .strings
                    .iter()
                    .map(|&(number, tuning)| (number, pitch - i32::from(tuning) - self.to.offset))
                    .filter(|&(_, fret)| (0..=self.frets()).contains(&fret))
                    .collect()
            })
            .collect();
        // The notes with the fewest strings choose first.
        let mut order: Vec<usize> = (0..notes.len()).collect();
        order.sort_by_key(|&position| (options[position].len(), position));
        let mut used = HashSet::new();
        let mut placed: Vec<Option<Note>> = vec![None; notes.len()];
        let mut dropped = 0;
        for position in order {
            let note = &notes[position];
            if !is_struck(note) {
                continue;
            }
            let wanted = i32::from(note.value);
            let best = options[position]
                .iter()
                .filter(|(number, _)| !used.contains(number))
                .min_by_key(|&&(number, fret)| {
                    (number != note.string, (fret - wanted).abs(), number)
                });
            match best {
                Some(&(number, fret)) => {
                    used.insert(number);
                    placed[position] = Some(self.moved(note, number, fret));
                }
                None => dropped += 1,
            }
        }
        (placed.into_iter().flatten().collect(), dropped)
    }

    /// `note` played on string `string` at `fret`: the frets its effects
    /// name move with it (or go, past the neck).
    fn moved(&self, note: &Note, string: i8, fret: i32) -> Note {
        let shift = fret - i32::from(note.value);
        let max = self.frets();
        let shifted = |old: i8| {
            let new = i32::from(old) + shift;
            i8::try_from(new).ok().filter(|_| (0..=max).contains(&new))
        };
        let mut moved = note.clone();
        moved.string = string;
        moved.value = fret as i16;
        if let Some(grace) = &mut moved.effect.grace {
            match shifted(grace.fret) {
                Some(new) => grace.fret = new,
                None => moved.effect.grace = None,
            }
        }
        if let Some(trill) = &mut moved.effect.trill {
            match shifted(trill.fret) {
                Some(new) => trill.fret = new,
                None => moved.effect.trill = None,
            }
        }
        if let Some(harmonic) = &mut moved.effect.harmonic
            && let Some(old) = harmonic.fret
        {
            harmonic.fret = shifted(old);
        }
        moved
    }

    /// A voice of the second track for the new track, and how many notes
    /// found no string.
    fn voice(&self, voice: &Voice, diagrams: &mut Diagrams) -> (Voice, usize) {
        let mut dropped = 0;
        let mut moved = voice.clone();
        for beat in &mut moved.beats {
            let (notes, lost) = self.place(&beat.notes);
            dropped += lost;
            beat.notes = notes;
            if let Some(chord) = &mut beat.effect.chord {
                if self.same {
                    chord.gpif_id = chord.gpif_id.and_then(|id| diagrams.adopt(id));
                } else {
                    // Its diagram is for the other tuning.
                    beat.effect.chord = None;
                }
            }
        }
        (moved, dropped)
    }
}

/// The new track's GP6/7 chord diagrams: the first track's, then those of
/// the second track's chords it takes, renumbered where an id is taken.
struct Diagrams {
    items: Vec<GpifChordItem>,
    second: Vec<GpifChordItem>,
    /// Second-track id → id in `items`.
    adopted: HashMap<i32, i32>,
}

impl Diagrams {
    fn new(base: &Track, other: &Track, same: bool) -> Self {
        Self {
            items: base.gpif_diagrams.clone(),
            second: if same {
                other.gpif_diagrams.clone()
            } else {
                Vec::new()
            },
            adopted: HashMap::new(),
        }
    }

    /// The id the second track's diagram `id` has in the new track; `None`
    /// when the second track has no such diagram (a GPIF export makes one
    /// from the chord).
    fn adopt(&mut self, id: i32) -> Option<i32> {
        if let Some(&known) = self.adopted.get(&id) {
            return Some(known);
        }
        let item = self.second.iter().find(|item| item.id == id)?.clone();
        let same_as = |other: &GpifChordItem| GpifChordItem {
            id: 0,
            ..other.clone()
        };
        let wanted = same_as(&item);
        let new_id = match self.items.iter().find(|known| same_as(known) == wanted) {
            Some(known) => known.id,
            None => {
                let free = if self.items.iter().any(|known| known.id == id) {
                    self.items
                        .iter()
                        .map(|known| known.id + 1)
                        .max()
                        .unwrap_or(0)
                } else {
                    id
                };
                self.items.push(GpifChordItem { id: free, ..item });
                free
            }
        };
        self.adopted.insert(id, new_id);
        Some(new_id)
    }
}

/// A MIDI channel for a copy of track `first`: a free one with its settings
/// (and a free effect channel), else its own, shared. The slot, and whether
/// it's shared.
fn new_channel(song: &mut Song, first: usize) -> (usize, bool) {
    if song.channels.len() < usize::from(crate::audio::midi::MIDI_CHANNEL_COUNT) {
        let table = default_channel_table();
        let from = song.channels.len();
        song.channels.extend_from_slice(&table[from..]);
    }
    let mut slots = ChannelSlots::default();
    let mut used = HashSet::new();
    for track in &song.tracks {
        let mut take = |slot: usize| {
            slots.mark(slot);
            used.insert(slot);
        };
        take(track.channel_index);
        if let Some(channel) = song.channels.get(track.channel_index) {
            take(usize::from(channel.effect_channel));
        }
    }
    let base = &song.tracks[first];
    let port = u8::try_from(base.channel_index / 16).unwrap_or(0);
    let wanted = u8::try_from(base.channel_index % 16).unwrap_or(0);
    let slot = slots.claim(port, wanted, base.percussion_track);
    if used.contains(&slot) {
        return (slot, true);
    }
    let effect = if base.percussion_track {
        slot
    } else {
        slots.claim_effect(slot)
    };
    let settings = song
        .channels
        .get(base.channel_index)
        .copied()
        .unwrap_or_default();
    if let Some(channel) = song.channels.get_mut(slot) {
        *channel = MidiChannel {
            channel: u8::try_from(slot).unwrap_or(0),
            effect_channel: u8::try_from(effect).unwrap_or(0),
            ..settings
        };
    }
    (slot, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::legacy::beat::Beat;
    use crate::model::legacy::effects::GraceEffect;

    const STANDARD: [(i8, i8); 6] = [(1, 64), (2, 59), (3, 55), (4, 50), (5, 45), (6, 40)];

    fn note(string: i8, fret: i16) -> Note {
        Note {
            string,
            value: fret,
            kind: NoteType::Normal,
            ..Note::default()
        }
    }

    fn beat(notes: Vec<Note>) -> Beat {
        Beat {
            notes,
            ..Beat::default()
        }
    }

    fn voice(beats: Vec<Beat>) -> Voice {
        Voice {
            beats,
            ..Voice::default()
        }
    }

    /// A rest-only voice, as files write an unused one.
    fn silent() -> Voice {
        voice(vec![beat(Vec::new())])
    }

    fn bar(voices: Vec<Voice>) -> Measure {
        Measure {
            voices,
            ..Measure::default()
        }
    }

    fn track(name: &str, channel: usize, measures: Vec<Measure>) -> Track {
        Track {
            name: name.to_owned(),
            channel_index: channel,
            strings: STANDARD.to_vec(),
            measures,
            ..Track::default()
        }
    }

    /// A lead (bars 1, 3 and 4) and a solo (bars 2 and 3): bar 3 clashes.
    fn lead_and_solo() -> Song {
        let lead = track(
            "Lead",
            0,
            vec![
                bar(vec![voice(vec![beat(vec![note(1, 5)])]), silent()]),
                bar(vec![silent(), silent()]),
                bar(vec![voice(vec![beat(vec![note(2, 7)])]), silent()]),
                bar(vec![voice(vec![beat(vec![note(3, 2)])]), silent()]),
            ],
        );
        let solo = track(
            "Solo",
            2,
            vec![
                bar(vec![silent(), silent()]),
                bar(vec![voice(vec![beat(vec![note(1, 12)])]), silent()]),
                bar(vec![voice(vec![beat(vec![note(1, 15)])]), silent()]),
                bar(vec![silent(), silent()]),
            ],
        );
        let mut song = Song {
            tracks: vec![lead, solo],
            channels: default_channel_table(),
            ..Song::default()
        };
        song.channels[2].effect_channel = 3;
        song
    }

    fn request(takes: &[(usize, BarTake)], voice_limit: usize) -> MergeRequest {
        MergeRequest {
            first: 0,
            second: 1,
            takes: takes.iter().copied().collect(),
            name: "Lead + Solo".to_owned(),
            voice_limit,
        }
    }

    fn frets_of(voice: &Voice) -> Vec<(i8, i16)> {
        voice
            .beats
            .iter()
            .flat_map(|beat| &beat.notes)
            .map(|note| (note.string, note.value))
            .collect()
    }

    #[test]
    fn the_plan_marks_who_plays_each_bar() -> Result<(), MergeError> {
        let plan = plan_merge(&lead_and_solo(), 0, 1, 2)?;
        let plays: Vec<(bool, bool)> = plan
            .bars
            .iter()
            .map(|bar| (bar.first_plays, bar.second_plays))
            .collect();
        assert_eq!(
            plays,
            [(true, false), (false, true), (true, true), (true, false)]
        );
        assert!(plan.bars[2].conflict() && plan.bars[2].both_fit);
        assert!(!plan.refret);
        // GP3/4 bars hold one voice.
        assert!(!plan_merge(&lead_and_solo(), 0, 1, 1)?.bars[2].both_fit);
        Ok(())
    }

    #[test]
    fn the_first_track_wins_a_clash_by_default() -> Result<(), MergeError> {
        let mut song = lead_and_solo();
        let outcome = merge_tracks(&mut song, &request(&[], 2))?;
        assert_eq!(outcome.track, 2);
        let merged = &song.tracks[2];
        assert_eq!(merged.name, "Lead + Solo");
        assert_eq!(merged.number, 3);
        let first_voices: Vec<Vec<(i8, i16)>> = merged
            .measures
            .iter()
            .map(|measure| frets_of(&measure.voices[0]))
            .collect();
        assert_eq!(
            first_voices,
            [vec![(1, 5)], vec![(1, 12)], vec![(2, 7)], vec![(3, 2)]]
        );
        assert!(
            merged
                .measures
                .iter()
                .all(|measure| measure.track_index == 2)
        );
        // The originals are untouched.
        assert_eq!(song.tracks.len(), 3);
        assert_eq!(frets_of(&song.tracks[1].measures[2].voices[0]), [(1, 15)]);
        Ok(())
    }

    #[test]
    fn a_clash_can_take_the_second_track_or_both() -> Result<(), MergeError> {
        let mut song = lead_and_solo();
        merge_tracks(&mut song, &request(&[(2, BarTake::Second)], 2))?;
        assert_eq!(frets_of(&song.tracks[2].measures[2].voices[0]), [(1, 15)]);

        let mut song = lead_and_solo();
        merge_tracks(&mut song, &request(&[(2, BarTake::Both)], 2))?;
        let both = &song.tracks[2].measures[2];
        assert_eq!(frets_of(&both.voices[0]), [(2, 7)]);
        assert_eq!(frets_of(&both.voices[1]), [(1, 15)]);
        Ok(())
    }

    #[test]
    fn both_is_refused_where_the_voices_dont_fit() {
        let mut song = lead_and_solo();
        let refused = merge_tracks(&mut song, &request(&[(2, BarTake::Both)], 1));
        assert_eq!(refused, Err(MergeError::VoicesDontFit { bar: 2, limit: 1 }));
        assert_eq!(song.tracks.len(), 2);
        assert_eq!(
            merge_tracks(&mut song, &request(&[(9, BarTake::First)], 2)),
            Err(MergeError::NoBar { bar: 9, count: 4 })
        );
    }

    #[test]
    fn bad_track_pairs_are_refused() {
        let mut song = lead_and_solo();
        assert_eq!(plan_merge(&song, 0, 0, 2), Err(MergeError::SameTrack));
        assert_eq!(
            plan_merge(&song, 0, 5, 2),
            Err(MergeError::NoTrack { index: 5, count: 2 })
        );
        song.tracks[1].percussion_track = true;
        assert_eq!(plan_merge(&song, 0, 1, 2), Err(MergeError::DrumsAndPitched));
    }

    #[test]
    fn the_new_track_gets_its_own_channels() -> Result<(), MergeError> {
        let mut song = lead_and_solo();
        song.channels[0].instrument = 30;
        song.channels[0].effect_channel = 1;
        let outcome = merge_tracks(&mut song, &request(&[], 2))?;
        assert!(!outcome.shared_channel);
        let slot = song.tracks[2].channel_index;
        // 0 and 1: the lead's; 2 and 3: the solo's.
        assert_eq!(slot, 4);
        assert_eq!(song.channels[slot].instrument, 30);
        assert_eq!(song.channels[slot].effect_channel, 5);
        assert_eq!(song.tracks[2].port, 1);
        Ok(())
    }

    #[test]
    fn with_every_channel_taken_the_first_tracks_is_shared() -> Result<(), MergeError> {
        let mut song = lead_and_solo();
        for slot in 0..64 {
            song.tracks.push(track("Filler", slot, Vec::new()));
        }
        let outcome = merge_tracks(&mut song, &request(&[], 2))?;
        assert!(outcome.shared_channel);
        assert_eq!(song.tracks[outcome.track].channel_index, 0);
        Ok(())
    }

    #[test]
    fn notes_keep_their_pitch_on_another_tuning() -> Result<(), MergeError> {
        let mut song = lead_and_solo();
        // The solo in drop D on a capo 2: low string D (38), all + 2.
        let solo = &mut song.tracks[1];
        solo.strings[5].1 = 38;
        solo.offset = 2;
        solo.measures[1].voices[0] = voice(vec![
            // High string open + capo 2: 66, the standard high string's
            // fret 2.
            beat(vec![note(1, 0)]),
            // Low string open: 38 + 2 = 40, the standard low E open.
            beat(vec![note(6, 0)]),
        ]);
        let plan = plan_merge(&song, 0, 1, 2)?;
        assert!(plan.refret);
        merge_tracks(&mut song, &request(&[], 2))?;
        assert_eq!(
            frets_of(&song.tracks[2].measures[1].voices[0]),
            [(1, 2), (6, 0)]
        );
        Ok(())
    }

    #[test]
    fn notes_no_string_reaches_are_left_out_and_counted() -> Result<(), MergeError> {
        let mut song = lead_and_solo();
        // A seven-string solo: its low B (35) is below a six-string's E.
        let solo = &mut song.tracks[1];
        solo.strings.push((7, 35));
        solo.measures[1].voices[0] = voice(vec![beat(vec![note(7, 0), note(1, 3)])]);
        let plan = plan_merge(&song, 0, 1, 2)?;
        assert_eq!(plan.bars[1].out_of_range, 1);
        let outcome = merge_tracks(&mut song, &request(&[], 2))?;
        assert_eq!(outcome.dropped_notes, 1);
        assert_eq!(frets_of(&song.tracks[2].measures[1].voices[0]), [(1, 3)]);
        Ok(())
    }

    #[test]
    fn a_chord_keeps_one_note_per_string() {
        let six = track("Six", 0, Vec::new());
        let mut low = track("Low", 1, Vec::new());
        // Tuned a whole step down: every note is 2 lower.
        for string in &mut low.strings {
            string.1 -= 2;
        }
        let frets = Fretting::new(&low, &six);
        // An open low-string D (38) has no string on standard: dropped;
        // its A (5th string open, 43) goes to the low E at fret 3.
        let (notes, dropped) = frets.place(&[note(6, 0), note(5, 0), note(4, 0)]);
        assert_eq!(dropped, 1);
        let placed: Vec<(i8, i16)> = notes.iter().map(|note| (note.string, note.value)).collect();
        assert_eq!(placed, [(6, 3), (5, 3)]);
    }

    #[test]
    fn a_grace_note_moves_with_its_note() {
        let six = track("Six", 0, Vec::new());
        let mut capo = track("Capo", 1, Vec::new());
        capo.offset = 3;
        let frets = Fretting::new(&capo, &six);
        let mut graced = note(2, 5);
        graced.effect.grace = Some(GraceEffect {
            fret: 3,
            ..GraceEffect::default()
        });
        let (notes, _) = frets.place(&[graced]);
        assert_eq!((notes[0].string, notes[0].value), (2, 8));
        assert_eq!(
            notes[0].effect.grace.as_ref().map(|grace| grace.fret),
            Some(6)
        );
    }

    #[test]
    fn a_tie_from_the_other_track_becomes_a_plain_note() -> Result<(), MergeError> {
        let mut song = lead_and_solo();
        let mut tied = note(3, 2);
        tied.kind = NoteType::Tie;
        // Bar 4 of the lead starts with a tie from bar 3 (lead's).
        song.tracks[0].measures[3].voices[0] = voice(vec![beat(vec![tied.clone()])]);
        // Bar 3 from the lead: the tie holds.
        merge_tracks(&mut song, &request(&[], 2))?;
        assert_eq!(
            song.tracks[2].measures[3].voices[0].beats[0].notes[0].kind,
            NoteType::Tie
        );
        // Bar 3 from the solo: it can't.
        let mut song = lead_and_solo();
        song.tracks[0].measures[3].voices[0] = voice(vec![beat(vec![tied])]);
        let outcome = merge_tracks(&mut song, &request(&[(2, BarTake::Second)], 2))?;
        assert_eq!(outcome.untied_notes, 1);
        assert_eq!(
            song.tracks[2].measures[3].voices[0].beats[0].notes[0].kind,
            NoteType::Normal
        );
        Ok(())
    }

    #[test]
    fn the_seconds_chord_diagrams_follow_it() -> Result<(), MergeError> {
        use crate::model::legacy::chord::Chord;
        let mut song = lead_and_solo();
        let item = |id: i32, name: &str| GpifChordItem {
            id,
            name: name.to_owned(),
            diagram: None,
            chord: None,
        };
        song.tracks[0].gpif_diagrams = vec![item(0, "Am")];
        song.tracks[1].gpif_diagrams = vec![item(0, "E"), item(1, "Am")];
        let chord = |id: i32| {
            Some(Chord {
                gpif_id: Some(id),
                ..Chord::default()
            })
        };
        let beats = &mut song.tracks[1].measures[1].voices[0].beats;
        beats[0].effect.chord = chord(0);
        beats.push(Beat {
            effect: crate::model::legacy::beat::BeatEffects {
                chord: chord(1),
                ..Default::default()
            },
            ..beat(vec![note(1, 0)])
        });
        merge_tracks(&mut song, &request(&[], 2))?;
        let merged = &song.tracks[2];
        let names: Vec<(i32, &str)> = merged
            .gpif_diagrams
            .iter()
            .map(|item| (item.id, item.name.as_str()))
            .collect();
        // "E" took a free id; "Am" is the lead's own.
        assert_eq!(names, [(0, "Am"), (1, "E")]);
        let ids: Vec<Option<i32>> = merged.measures[1].voices[0]
            .beats
            .iter()
            .map(|beat| beat.effect.chord.as_ref().and_then(|chord| chord.gpif_id))
            .collect();
        assert_eq!(ids, [Some(1), Some(0)]);
        Ok(())
    }
}
