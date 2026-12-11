//! A score track's MIDI events along the played bars: its channel setup,
//! notes, pitch wheel and lyrics.

use std::collections::{BTreeMap, HashMap};

use crate::analysis::fingering::voice_onsets;
use crate::model::optimized::{
    beat::Beat,
    global::{Instrument, InstrumentKind, Score},
    note::{Articulation, GpBendEffect, Note, Notehead, TechniqueKind},
    track::Track,
};

use super::smf::{self, Event, Message, WHEEL_CENTER};
use super::{BEND_RANGE_SEMITONES, DIVISION, PlayedBar, TempoMap, content_measure, is_percussion};

/// The velocity of a note with nothing to say (alphaTab's and Guitar
/// Pro's forte).
const DEFAULT_VELOCITY: u8 = 95;
/// One dynamic level, in velocity: ghost notes are one softer, accents
/// one louder, heavy accents two.
const VELOCITY_STEP: i16 = 16;
/// How long dead and palm muted notes sound, in alphaTab's unit (ticks at
/// 60 BPM, so a fixed time at any tempo).
const DEAD_LENGTH: f64 = 30.0;
const PALM_MUTE_LENGTH: f64 = 80.0;
/// A MusicXML/MuseScore grace note's length: a 32nd.
const GRACE_LENGTH: u64 = DIVISION as u64 / 8;
/// The positions a Guitar Pro bend's points spread over a note.
const BEND_POSITIONS: u64 = 12;

/// What a track's events are made with.
pub(crate) struct TrackContext<'a> {
    pub score: &'a Score,
    pub track: &'a Track,
    pub instrument: Option<&'a Instrument>,
    pub channel: u8,
    pub transpose: i8,
    pub lyrics: bool,
    /// The volume and pan asked instead of the instrument's.
    pub mix: Option<super::ChannelMix>,
}

impl TrackContext<'_> {
    fn percussion(&self) -> bool {
        self.instrument.is_some_and(is_percussion)
    }

    fn capo(&self) -> u8 {
        match self.instrument.map(|instrument| &instrument.kind) {
            Some(InstrumentKind::Stringed { capo, .. }) => *capo,
            _ => 0,
        }
    }

    /// The key `note` sounds: its pitch, the capo and the transposition
    /// on (a drum's pitch, or its fret, as it is); `None` without one or
    /// out of MIDI's range.
    fn key(&self, note: &Note) -> Option<u8> {
        if self.percussion() {
            let key = note
                .pitch
                .map(|pitch| pitch.midi())
                .or_else(|| note.fret.map(i32::from))?;
            return u8::try_from(key).ok().filter(|key| *key < 128);
        }
        let key = note.pitch?.midi() + i32::from(self.capo()) + i32::from(self.transpose);
        u8::try_from(key).ok().filter(|key| *key < 128)
    }
}

/// A note as it will sound.
#[derive(Debug, Clone)]
struct Sounding {
    key: u8,
    velocity: u8,
    start: u64,
    end: u64,
    /// For let ring: the string, the voice, and its beat in the voice's
    /// played beats; the longest it may ring.
    string: Option<u8>,
    let_ring: Option<(u8, usize, u64)>,
}

/// A beat of a voice as played: what let ring looks at.
struct PlayedBeat {
    end: u64,
    rest: bool,
    strings: Vec<u8>,
}

/// Everything a track plays, gathered bar by bar.
#[derive(Default)]
struct Performance {
    soundings: Vec<Sounding>,
    /// Pitch wheel and lyric events.
    events: Vec<Event>,
    /// Per voice: its played beats, in order.
    beats: HashMap<u8, Vec<PlayedBeat>>,
    /// Per (voice, key): the sounding a tie goes on from.
    open: HashMap<(u8, u8), usize>,
    /// Per voice: the velocity of the dynamic in effect.
    dynamics: HashMap<u8, u8>,
}

/// The track's events, sorted: its setup at the start (program, bank,
/// volume, pan, the bend range if it bends), its notes, pitch wheel and
/// (with the option) lyrics.
pub(crate) fn track_events(
    context: &TrackContext<'_>,
    bars: &[PlayedBar],
    tempo: &TempoMap,
) -> Vec<Event> {
    let bends = track_bends(context.track);
    let mut performance = Performance::default();
    let lines = if context.lyrics {
        super::lyrics::track_lines(context.score, context.track)
    } else {
        Vec::new()
    };
    for bar in bars {
        play_bar(context, bar, tempo, bends, &mut performance);
        if !lines.is_empty() {
            super::lyrics::bar_lyrics(context, bar, &lines, &mut performance.events);
        }
    }
    let Performance {
        mut soundings,
        events: mut extra,
        beats,
        ..
    } = performance;
    ring_on(&mut soundings, &beats);
    cut_overlaps(&mut soundings);

    let channel = context.channel;
    let mut events = setup_events(context, bends);
    for sounding in &soundings {
        events.push(Event::new(
            sounding.start,
            Message::NoteOn {
                channel,
                key: sounding.key,
                velocity: sounding.velocity,
            },
        ));
        events.push(Event::new(
            sounding.end,
            Message::NoteOff {
                channel,
                key: sounding.key,
            },
        ));
    }
    events.append(&mut extra);
    smf::sort_events(&mut events);
    smf::drop_idle_wheel(&mut events);
    events
}

/// Whether any of the track's notes bends or beats use the whammy bar.
fn track_bends(track: &Track) -> bool {
    track
        .measures
        .values()
        .flat_map(|data| data.voices.values())
        .flat_map(|voice| &voice.beats)
        .any(|beat| {
            beat_whammy(beat).is_some() || beat.notes.iter().any(|note| note_bend(note).is_some())
        })
}

fn note_bend(note: &Note) -> Option<&GpBendEffect> {
    note.gp_bend.as_ref().filter(|bend| !bend.points.is_empty())
}

fn beat_whammy(beat: &Beat) -> Option<&GpBendEffect> {
    beat.gp_tremolo_bar
        .as_ref()
        .filter(|bend| !bend.points.is_empty())
}

/// The channel setup at the start of the track.
fn setup_events(context: &TrackContext<'_>, bends: bool) -> Vec<Event> {
    let channel = context.channel;
    let control = |controller: u8, value: u8| {
        Event::new(
            0,
            Message::Control {
                channel,
                controller,
                value,
            },
        )
    };
    let mut events = Vec::new();
    let Some(instrument) = context.instrument else {
        if let Some(mix) = context.mix {
            events.extend([control(7, mix.volume), control(10, mix.pan)]);
        }
        return events;
    };
    if let Some(bank) = instrument.midi_bank {
        events.push(control(0, ((bank >> 7) & 0x7f) as u8));
        events.push(control(32, (bank & 0x7f) as u8));
    }
    events.push(Event::new(
        0,
        Message::Program {
            channel,
            program: instrument.midi_program & 0x7f,
        },
    ));
    let volume = context.mix.map(|mix| mix.volume).or_else(|| {
        instrument
            .volume
            .map(|volume| channel_level(volume * 127.0))
    });
    if let Some(volume) = volume {
        events.push(control(7, volume));
    }
    let pan = context
        .mix
        .map(|mix| mix.pan)
        .or_else(|| instrument.pan.map(|pan| channel_level(pan * 64.0 + 64.0)));
    if let Some(pan) = pan {
        events.push(control(10, pan));
    }
    if bends {
        // RPN 0 (pitch bend sensitivity), then RPN null.
        events.extend([
            control(101, 0),
            control(100, 0),
            control(6, BEND_RANGE_SEMITONES),
            control(38, 0),
            control(101, 127),
            control(100, 127),
        ]);
    }
    events
}

/// A channel volume or balance (0–127) from the instrument's. Guitar Pro
/// 3–5 files keep theirs on a 0–16 scale, which the import passes on as
/// is: a value that low is read on that scale, ×8 as alphaTab plays it
/// (a balance of 8 is the center).
fn channel_level(level: f32) -> u8 {
    let level = level.round().clamp(0.0, 127.0) as u8;
    if level <= 16 {
        (level * 8).min(127)
    } else {
        level
    }
}

/// One played bar of the track: each voice's beats.
fn play_bar(
    context: &TrackContext<'_>,
    bar: &PlayedBar,
    tempo: &TempoMap,
    bends: bool,
    performance: &mut Performance,
) {
    let Some(index) = content_measure(context.track, bar.measure) else {
        return;
    };
    let Some(data) = context.track.measures.get(&index) else {
        return;
    };
    let voices: BTreeMap<u8, _> = data.voices.iter().map(|(id, voice)| (*id, voice)).collect();
    for (&voice_id, voice) in &voices {
        let onsets = voice_onsets(voice, index, &context.score.timeline);
        // How far a grace on the beat pushes the next beat's notes.
        let mut delay = 0u64;
        for (position, (beat, onset)) in voice.beats.iter().zip(onsets).enumerate() {
            // An overfull bar's beats past its end (a misread file) would
            // play over the bars after it.
            if u64::from(onset) >= bar.length {
                break;
            }
            let start = bar.start + u64::from(onset);
            let length = u64::from(beat.duration.ticks(u32::from(DIVISION)));
            let grace_beat = beat.is_grace_beat()
                && voice.beats[position + 1..]
                    .iter()
                    .any(|next| !next.is_grace_beat());
            if let Some(velocity) = beat.dynamic.as_ref().and_then(|d| d.playback_velocity()) {
                performance.dynamics.insert(voice_id, velocity);
            }
            if grace_beat {
                delay = delay.max(play_grace_beat(context, beat, start, voice_id, performance));
                continue;
            }
            let shift = std::mem::take(&mut delay).min(length.saturating_sub(1));
            let beat_play = BeatPlay {
                voice: voice_id,
                start: start + shift,
                length: length - shift,
                bar_length: bar.length,
                bpm: tempo.at(start),
            };
            play_beat(context, beat, &beat_play, bends, performance);
        }
    }
}

/// Where and how long a beat plays.
struct BeatPlay {
    voice: u8,
    start: u64,
    length: u64,
    bar_length: u64,
    bpm: f32,
}

/// A grace note's length from Guitar Pro's (1 a 64th, 2 a 32nd, 3 a 16th).
fn gp_grace_length(duration: u8) -> u64 {
    let sixty_fourth = u64::from(DIVISION) / 16;
    match duration {
        1..=3 => sixty_fourth * u64::from(duration),
        _ => sixty_fourth * 2,
    }
}

/// A Guitar Pro 6–7 grace beat: its notes just before the next beat's
/// onset, or on it (then pushing that beat's notes later by the returned
/// ticks).
fn play_grace_beat(
    context: &TrackContext<'_>,
    beat: &Beat,
    onset: u64,
    voice: u8,
    performance: &mut Performance,
) -> u64 {
    let grace = beat.notes.iter().find_map(|note| note.gp_grace.as_ref());
    let length = grace.map_or(gp_grace_length(0), |grace| gp_grace_length(grace.duration));
    let on_beat = grace.is_some_and(|grace| grace.is_on_beat);
    let start = if on_beat {
        onset
    } else {
        onset.saturating_sub(length)
    };
    let dynamic = performance.dynamics.get(&voice).copied();
    for note in &beat.notes {
        if let Some(key) = context.key(note) {
            performance.soundings.push(Sounding {
                key,
                velocity: note_velocity(note, dynamic),
                start,
                end: start + length,
                string: note.string,
                let_ring: None,
            });
        }
    }
    if on_beat { length } else { 0 }
}

/// A beat's notes, their graces and bends, and its place for let ring.
fn play_beat(
    context: &TrackContext<'_>,
    beat: &Beat,
    play: &BeatPlay,
    bends: bool,
    performance: &mut Performance,
) {
    let voice = play.voice;
    let played = performance.beats.entry(voice).or_default();
    let position = played.len();
    played.push(PlayedBeat {
        end: play.start + play.length,
        rest: beat.is_rest(),
        strings: beat.notes.iter().filter_map(|note| note.string).collect(),
    });

    play_grace_notes(context, beat, play, performance);
    let dynamic = performance.dynamics.get(&voice).copied();
    let mut bent = false;
    for note in &beat.notes {
        let Some(key) = context.key(note) else {
            continue;
        };
        // A Guitar Pro 3–5 grace sits on the note it leads to.
        let (start, length) = match &note.gp_grace {
            Some(grace) if !beat.is_grace_beat() => {
                play_gp_grace(context, note, key, grace, play, performance)
            }
            _ => (play.start, play.length),
        };
        let end = start + sounding_length(note, length, play.bpm).max(1);
        if bends && !bent {
            bent = true;
            performance.events.extend(wheel_events(
                context.channel,
                start,
                length,
                note_bend(note).or_else(|| beat_note_bend(beat)),
                beat_whammy(beat),
            ));
        }
        let tied = note.tie.is_some_and(|tie| tie.ends_tie());
        if tied && let Some(&index) = performance.open.get(&(voice, key)) {
            if let Some(sounding) = performance.soundings.get_mut(index) {
                sounding.end = sounding.end.max(end);
            }
            continue;
        }
        let let_ring = note
            .techniques
            .iter()
            .any(|technique| technique.kind == TechniqueKind::LetRing);
        performance
            .open
            .insert((voice, key), performance.soundings.len());
        performance.soundings.push(Sounding {
            key,
            velocity: note_velocity(note, dynamic),
            start,
            end,
            string: note.string,
            let_ring: let_ring.then_some((voice, position, play.bar_length)),
        });
    }
}

/// The first bend among a beat's notes (the wheel bends them all).
fn beat_note_bend(beat: &Beat) -> Option<&GpBendEffect> {
    beat.notes.iter().find_map(note_bend)
}

/// A Guitar Pro 3–5 grace note before (or on) `note`: plays it and gives
/// where and how long the note itself then plays.
fn play_gp_grace(
    context: &TrackContext<'_>,
    note: &Note,
    key: u8,
    grace: &crate::model::optimized::note::GpGraceEffect,
    play: &BeatPlay,
    performance: &mut Performance,
) -> (u64, u64) {
    let length = gp_grace_length(grace.duration).min(play.length.saturating_sub(1).max(1));
    let fret = i32::from(note.fret.unwrap_or(0));
    let grace_key = u8::try_from(i32::from(key) - fret + i32::from(grace.fret))
        .ok()
        .filter(|key| *key < 128 && !context.percussion());
    let start = if grace.is_on_beat {
        play.start
    } else {
        play.start.saturating_sub(length)
    };
    if let Some(grace_key) = grace_key {
        let sounds = if grace.is_dead {
            static_length(DEAD_LENGTH, play.bpm).min(length)
        } else {
            length
        };
        performance.soundings.push(Sounding {
            key: grace_key,
            velocity: clamp_velocity(grace.velocity),
            start,
            end: start + sounds.max(1),
            string: note.string,
            let_ring: None,
        });
    }
    if grace.is_on_beat {
        (play.start + length, play.length.saturating_sub(length))
    } else {
        (play.start, play.length)
    }
}

/// MusicXML/MuseScore grace notes: those before the beat end at its onset,
/// those after it at its end; a grace chord's notes sound together.
fn play_grace_notes(
    context: &TrackContext<'_>,
    beat: &Beat,
    play: &BeatPlay,
    performance: &mut Performance,
) {
    let dynamic = performance.dynamics.get(&play.voice).copied();
    for after in [false, true] {
        // Each grace's place in its run: chords share one.
        let mut places = Vec::new();
        let mut count = 0u64;
        for grace in beat.grace_notes.iter().filter(|grace| grace.after == after) {
            if !grace.with_previous || count == 0 {
                count += 1;
            }
            places.push((grace, count - 1));
        }
        let run_start = if after {
            (play.start + play.length).saturating_sub(count * GRACE_LENGTH)
        } else {
            play.start.saturating_sub(count * GRACE_LENGTH)
        };
        for (grace, place) in places {
            let Some(key) = context.key(&grace.note) else {
                continue;
            };
            let start = run_start + place * GRACE_LENGTH;
            performance.soundings.push(Sounding {
                key,
                velocity: note_velocity(&grace.note, dynamic),
                start,
                end: start + GRACE_LENGTH,
                string: grace.note.string,
                let_ring: None,
            });
        }
    }
}

/// How long a note of `length` ticks sounds: dead and palm muted notes
/// short, staccato half.
fn sounding_length(note: &Note, length: u64, bpm: f32) -> u64 {
    let has = |kind| {
        note.techniques
            .iter()
            .any(|technique| technique.kind == kind)
    };
    if note.notehead == Some(Notehead::X) {
        static_length(DEAD_LENGTH, bpm).min(length)
    } else if has(TechniqueKind::HalfMuted) {
        static_length(PALM_MUTE_LENGTH, bpm).min(length)
    } else if note
        .articulations
        .iter()
        .any(|mark| matches!(mark, Articulation::Staccato | Articulation::Staccatissimo))
    {
        length / 2
    } else {
        length
    }
}

/// `length` in alphaTab's fixed-time unit, in ticks at `bpm`.
fn static_length(length: f64, bpm: f32) -> u64 {
    (f64::from(bpm) * length / 60.0).round().max(1.0) as u64
}

/// A note's velocity: its own (Guitar Pro keeps one per note), else the
/// dynamic in effect, else forte; a ghost note one level softer, an
/// accent one louder, a heavy accent two.
fn note_velocity(note: &Note, dynamic: Option<u8>) -> u8 {
    let base = note
        .gp_velocity
        .unwrap_or_else(|| i16::from(dynamic.unwrap_or(DEFAULT_VELOCITY)));
    let mut change = 0;
    if note.gp_ghost {
        change -= VELOCITY_STEP;
    }
    for mark in &note.articulations {
        change += match mark {
            Articulation::Accent => VELOCITY_STEP,
            Articulation::Marcato => 2 * VELOCITY_STEP,
            _ => 0,
        };
    }
    clamp_velocity(base + change)
}

fn clamp_velocity(velocity: i16) -> u8 {
    velocity.clamp(1, 127) as u8
}

/// A Guitar Pro bend curve's value (quarter tones) at `position` (0–12):
/// its points joined by straight lines, flat past the ends.
fn curve_at(bend: &GpBendEffect, position: f64) -> f64 {
    let points = &bend.points;
    let Some(first) = points.first() else {
        return 0.0;
    };
    if position <= f64::from(first.position) {
        return f64::from(first.value);
    }
    for pair in points.windows(2) {
        let (from, to) = (&pair[0], &pair[1]);
        let (start, end) = (f64::from(from.position), f64::from(to.position));
        if position <= end {
            if end <= start {
                return f64::from(to.value);
            }
            let fraction = (position - start) / (end - start);
            return f64::from(from.value) + fraction * f64::from(to.value - from.value);
        }
    }
    points.last().map_or(0.0, |point| f64::from(point.value))
}

/// A wheel position for `quarter_tones` of bend.
fn wheel_value(quarter_tones: f64) -> u16 {
    let semitones = quarter_tones / 2.0;
    let offset = semitones / f64::from(BEND_RANGE_SEMITONES) * 8192.0;
    (f64::from(WHEEL_CENTER) + offset)
        .round()
        .clamp(0.0, 16383.0) as u16
}

/// The pitch wheel along a note at `start` lasting `length`: the bend and
/// the whammy added up, in small steps between their points; back at the
/// center for a note with neither.
fn wheel_events(
    channel: u8,
    start: u64,
    length: u64,
    bend: Option<&GpBendEffect>,
    whammy: Option<&GpBendEffect>,
) -> Vec<Event> {
    let wheel = |tick, value| Event::new(tick, Message::PitchWheel { channel, value });
    if bend.is_none() && whammy.is_none() {
        return vec![wheel(start, WHEEL_CENTER)];
    }
    let value = |position: f64| {
        wheel_value(
            bend.map_or(0.0, |bend| curve_at(bend, position))
                + whammy.map_or(0.0, |whammy| curve_at(whammy, position)),
        )
    };
    let mut positions: Vec<u8> = bend
        .into_iter()
        .chain(whammy)
        .flat_map(|effect| effect.points.iter().map(|point| point.position))
        .chain([0])
        .map(|position| position.min(BEND_POSITIONS as u8))
        .collect();
    positions.sort_unstable();
    positions.dedup();
    let tick_at = |position: f64| start + (length as f64 * position / BEND_POSITIONS as f64) as u64;

    let mut events = vec![wheel(start, value(0.0))];
    for pair in positions.windows(2) {
        let (from, to) = (f64::from(pair[0]), f64::from(pair[1]));
        let span = value(to).abs_diff(value(from));
        // About a step per 1/16 of a semitone moved, at most 32.
        let steps = (u64::from(span) / 64).clamp(1, 32);
        for step in 1..=steps {
            let position = from + (to - from) * step as f64 / steps as f64;
            events.push(wheel(tick_at(position), value(position)));
        }
    }
    events
}

/// Let ring: each such note sounds on over the beats after its own until
/// a rest or a note on its string, at most a bar (as alphaTab plays it).
fn ring_on(soundings: &mut [Sounding], beats: &HashMap<u8, Vec<PlayedBeat>>) {
    for sounding in soundings.iter_mut() {
        let (Some((voice, position, most)), Some(string)) = (sounding.let_ring, sounding.string)
        else {
            continue;
        };
        let Some(played) = beats.get(&voice) else {
            continue;
        };
        let limit = sounding.start + most;
        let mut end = sounding.end;
        for beat in played.iter().skip(position + 1) {
            if beat.rest || beat.strings.contains(&string) {
                break;
            }
            end = beat.end.min(limit);
            if end >= limit {
                break;
            }
        }
        sounding.end = sounding.end.max(end);
    }
}

/// A key struck again while it still sounds stops sounding there (one
/// channel can't hold a key twice: the first note-off would end both).
fn cut_overlaps(soundings: &mut [Sounding]) {
    soundings.sort_by_key(|sounding| sounding.start);
    let mut last: HashMap<u8, usize> = HashMap::new();
    for index in 0..soundings.len() {
        let (key, start) = (soundings[index].key, soundings[index].start);
        if let Some(&before) = last.get(&key) {
            let earlier = &mut soundings[before];
            if earlier.end > start {
                earlier.end = start.max(earlier.start + 1);
            }
        }
        last.insert(key, index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::optimized::note::GpBendPoint;

    fn bend(points: &[(u8, i8)]) -> GpBendEffect {
        GpBendEffect {
            kind: 1,
            value: 0,
            points: points
                .iter()
                .map(|&(position, value)| GpBendPoint {
                    position,
                    value,
                    vibrato: false,
                })
                .collect(),
        }
    }

    #[test]
    fn a_curve_joins_its_points() {
        let full = bend(&[(0, 0), (6, 4), (12, 4)]);
        assert_eq!(curve_at(&full, 0.0), 0.0);
        assert_eq!(curve_at(&full, 3.0), 2.0);
        assert_eq!(curve_at(&full, 6.0), 4.0);
        assert_eq!(curve_at(&full, 12.0), 4.0);
        assert_eq!(curve_at(&bend(&[(3, 2)]), 0.0), 2.0);
        assert_eq!(curve_at(&bend(&[]), 5.0), 0.0);
    }

    #[test]
    fn a_whole_tone_is_a_sixth_of_the_wheel_range() {
        assert_eq!(wheel_value(0.0), WHEEL_CENTER);
        // 4 quarter tones = 2 semitones = 2/12 of 8192.
        assert_eq!(wheel_value(4.0), 8192 + 1365);
        assert_eq!(wheel_value(-48.0), 0);
        assert_eq!(wheel_value(100.0), 16383);
    }

    #[test]
    fn a_bend_rises_in_steps_and_holds() {
        let full = bend(&[(0, 0), (6, 4), (12, 4)]);
        let events = wheel_events(0, 1000, 1200, Some(&full), None);
        let values: Vec<(u64, u16)> = events
            .iter()
            .map(|event| match event.message {
                Message::PitchWheel { value, .. } => (event.tick, value),
                _ => panic!("not a wheel"),
            })
            .collect();
        assert_eq!(values.first(), Some(&(1000, WHEEL_CENTER)));
        assert!(values.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        assert!(values.windows(2).all(|pair| pair[0].1 <= pair[1].1));
        assert!(values.contains(&(1600, 8192 + 1365)));
        assert_eq!(values.last(), Some(&(2200, 8192 + 1365)));
        assert!(values.len() > 10);
    }

    #[test]
    fn a_plain_note_recenters_the_wheel() {
        assert_eq!(
            wheel_events(3, 50, 100, None, None),
            vec![Event::new(
                50,
                Message::PitchWheel {
                    channel: 3,
                    value: WHEEL_CENTER
                }
            )]
        );
    }

    #[test]
    fn dead_and_palm_muted_notes_last_a_fixed_time() {
        // At 120 BPM: 60 and 160 ticks (31 and 83 ms).
        assert_eq!(static_length(DEAD_LENGTH, 120.0), 60);
        assert_eq!(static_length(PALM_MUTE_LENGTH, 120.0), 160);
        assert_eq!(gp_grace_length(1), 60);
        assert_eq!(gp_grace_length(3), 180);
        assert_eq!(gp_grace_length(0), 120);
    }

    #[test]
    fn velocities_follow_the_note_then_the_dynamic() {
        let mut note = Note {
            pitch: None,
            string: None,
            fret: None,
            tie: None,
            techniques: Vec::new(),
            ornaments: Vec::new(),
            articulations: Vec::new(),
            left_finger: None,
            right_finger: None,
            notehead: None,
            stem: None,
            accidental: None,
            arpeggiate: None,
            display_pitch: None,
            gp_harmonic: None,
            gp_grace: None,
            gp_bend: None,
            gp_trill: None,
            gp_ghost: false,
            gp_duration_percent: 1.0,
            gp_swap_accidentals: false,
            gp_velocity: None,
            gp_note_type_raw: None,
            gp_is_rest: false,
            gp_ornament: None,
            gp_note_duration: None,
            gp_note_tuplet: None,
            fingerings: Vec::new(),
        };
        assert_eq!(note_velocity(&note, None), DEFAULT_VELOCITY);
        assert_eq!(note_velocity(&note, Some(49)), 49);
        note.gp_velocity = Some(79);
        assert_eq!(note_velocity(&note, Some(49)), 79);
        note.articulations.push(Articulation::Accent);
        assert_eq!(note_velocity(&note, None), 95);
        note.gp_ghost = true;
        note.articulations = vec![Articulation::Marcato];
        assert_eq!(note_velocity(&note, None), 95);
        note.gp_velocity = Some(127);
        assert_eq!(note_velocity(&note, None), 127);
    }

    fn sounding(key: u8, start: u64, end: u64) -> Sounding {
        Sounding {
            key,
            velocity: 90,
            start,
            end,
            string: Some(1),
            let_ring: None,
        }
    }

    #[test]
    fn a_key_struck_again_cuts_the_one_before() {
        let mut soundings = vec![
            sounding(60, 0, 500),
            sounding(60, 200, 400),
            sounding(62, 0, 900),
        ];
        cut_overlaps(&mut soundings);
        let ends: Vec<(u8, u64, u64)> = soundings.iter().map(|s| (s.key, s.start, s.end)).collect();
        assert_eq!(ends, vec![(60, 0, 200), (62, 0, 900), (60, 200, 400)]);
    }

    #[test]
    fn let_ring_holds_until_the_string_plays_again() {
        let played = |end, strings: &[u8]| PlayedBeat {
            end,
            rest: false,
            strings: strings.to_vec(),
        };
        let beats = HashMap::from([(
            1u8,
            vec![
                played(240, &[1]),
                played(480, &[2]),
                played(720, &[3]),
                played(960, &[1]),
            ],
        )]);
        let mut ringing = sounding(64, 0, 240);
        ringing.let_ring = Some((1, 0, 3840));
        let mut capped = sounding(64, 0, 240);
        capped.let_ring = Some((1, 0, 600));
        let mut soundings = vec![ringing, capped];
        ring_on(&mut soundings, &beats);
        assert_eq!(soundings[0].end, 720);
        assert_eq!(soundings[1].end, 600);
    }
}
