//! Notation fingerprints, for finding duplicate scores: what is written,
//! hashed one track at a time, so that two files compare whatever their
//! format, metadata, mixer, layout or track order.
//!
//! Counted: each track's tuning and capo, its bars' written voices — every
//! beat's duration, rest, chord name and lyric syllables, every note's
//! string (from the lowest), fret, pitch, tie, techniques, ornaments,
//! articulations, fingerings and Guitar Pro effects (grace, bend, harmonic,
//! trill, ghost, stroke, slap, tremolo bar). Shared by every track (the
//! timeline): time and key signatures, tempo changes (by bar, wherever the
//! format keeps them), markers, repeats, endings and jumps.
//!
//! Left out: titles and every other metadata text, track names and colors,
//! the mixer (programs, volume, pan, effect events), text written on beats
//! (where tab writers put their credits), velocities, dynamics, hairpins and
//! octave lines (GP3–5 keep no hairpin), beaming, stems, accidental display
//! and the ticks a format happens to count in.

use std::hash::Hasher;

use twox_hash::XxHash3_64;

use crate::model::optimized::beat::{Beat, Duration, GraceNote, Tuplet, Voice};
use crate::model::optimized::effect::BeatEvent;
use crate::model::optimized::global::{
    Instrument, InstrumentKind, LyricLine, MeasureIndex, Score, StringOrder,
};
use crate::model::optimized::note::{GpBendEffect, GpBendPoint, Note, Notehead};
use crate::model::optimized::timeline::{Barline, BarlineStyle};
use crate::model::optimized::track::Track;

/// Bump whenever what is hashed (or how) changes: a hash stored with
/// another version must be computed again before it's compared.
pub const NOTATION_HASH_VERSION: u32 = 3;

/// One track's notation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackNotation {
    pub hash: u64,
    /// Whether anything is written on it: a note, a chord name or a lyric.
    /// An empty track doesn't make two scores differ.
    pub written: bool,
}

/// A score's notation: its timeline and each track, in the score's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreNotation {
    pub timeline: u64,
    pub tracks: Vec<TrackNotation>,
}

impl ScoreNotation {
    /// The hashes of the tracks with something written, sorted.
    pub fn written_tracks(&self) -> Vec<u64> {
        let mut hashes: Vec<u64> = self
            .tracks
            .iter()
            .filter(|track| track.written)
            .map(|track| track.hash)
            .collect();
        hashes.sort_unstable();
        hashes
    }

    /// The whole score: its timeline and its written tracks, whatever
    /// their order. Two scores with the same are the same notation.
    pub fn score_hash(&self) -> u64 {
        let mut feed = Feed::new();
        feed.number(self.timeline as i64);
        for hash in self.written_tracks() {
            feed.number(hash as i64);
        }
        feed.finish()
    }
}

/// The notation of `score`.
pub fn score_notation(score: &Score) -> ScoreNotation {
    ScoreNotation {
        timeline: timeline_hash(score),
        tracks: score
            .tracks
            .iter()
            .map(|track| track_notation(score, track))
            .collect(),
    }
}

// ── The hash input ───────────────────────────────────────────────────────────

/// Structure marks, so that fields can't run into one another.
mod tag {
    pub const BAR: u8 = 1;
    pub const VOICE: u8 = 2;
    pub const BEAT: u8 = 3;
    pub const REST: u8 = 4;
    pub const NOTE: u8 = 5;
    pub const GRACE: u8 = 6;
    pub const CHORD: u8 = 7;
    pub const LYRIC: u8 = 8;
    pub const TEMPO: u8 = 9;
    pub const MARKER: u8 = 10;
    pub const JUMP: u8 = 11;
    pub const BARLINE: u8 = 12;
    pub const SIMILE: u8 = 13;
    pub const EVENT: u8 = 14;
    pub const STRINGED: u8 = 15;
    pub const PERCUSSION: u8 = 16;
    pub const PITCHED: u8 = 17;
    pub const NONE: u8 = 18;
    pub const SOME: u8 = 19;
    pub const FERMATA: u8 = 20;
    pub const TECHNIQUE: u8 = 21;
    pub const ORNAMENT: u8 = 22;
    pub const ARTICULATION: u8 = 23;
    pub const FINGERING: u8 = 24;
    pub const EFFECT: u8 = 25;
}

/// What is hashed, written field by field in a fixed byte order (the same
/// on every machine).
struct Feed {
    hasher: XxHash3_64,
    /// What was fed, readable (tests only: to see why two hashes differ).
    #[cfg(test)]
    trace: String,
}

impl Feed {
    fn new() -> Self {
        Self {
            hasher: XxHash3_64::new(),
            #[cfg(test)]
            trace: String::new(),
        }
    }

    fn tag(&mut self, tag: u8) {
        self.hasher.write_u8(tag);
        #[cfg(test)]
        self.trace.push_str(&format!("\n#{tag} "));
    }

    fn number(&mut self, value: i64) {
        self.hasher.write(&value.to_le_bytes());
        #[cfg(test)]
        self.trace.push_str(&format!("{value} "));
    }

    fn flag(&mut self, value: bool) {
        self.hasher.write_u8(u8::from(value));
        #[cfg(test)]
        self.trace.push_str(if value { "T " } else { "F " });
    }

    fn optional(&mut self, value: Option<i64>) {
        match value {
            Some(value) => {
                self.tag(tag::SOME);
                self.number(value);
            }
            None => self.tag(tag::NONE),
        }
    }

    /// A text, trimmed.
    fn text(&mut self, text: &str) {
        let text = text.trim();
        self.hasher.write(&(text.len() as u64).to_le_bytes());
        self.hasher.write(text.as_bytes());
        #[cfg(test)]
        self.trace.push_str(&format!("{text:?} "));
    }

    /// A value with data in it, through its `Debug` form (stable within a
    /// [`NOTATION_HASH_VERSION`]).
    fn debug(&mut self, value: &impl std::fmt::Debug) {
        self.text(&format!("{value:?}"));
    }

    fn finish(&self) -> u64 {
        self.hasher.finish()
    }
}

/// What the timeline and each track hash, readable: the same input as
/// [`score_notation`], to diff when two hashes differ.
#[cfg(test)]
pub(crate) fn notation_trace(score: &Score) -> (String, Vec<String>) {
    let mut timeline = Feed::new();
    write_timeline(&mut timeline, score);
    let tracks = score
        .tracks
        .iter()
        .map(|track| {
            let mut feed = Feed::new();
            write_track(&mut feed, score, track);
            feed.trace
        })
        .collect();
    (timeline.trace, tracks)
}

fn hundredths(value: f32) -> i64 {
    (f64::from(value) * 100.0).round() as i64
}

// ── Timeline ─────────────────────────────────────────────────────────────────

/// The hash of the timeline shared by every track (see [`ScoreNotation`]).
pub fn timeline_hash(score: &Score) -> u64 {
    let mut feed = Feed::new();
    write_timeline(&mut feed, score);
    feed.finish()
}

fn write_timeline(feed: &mut Feed, score: &Score) {
    let meta = &score.metadata;
    let tempos = bar_tempos(score);
    let mut time = meta.time_signature;
    let mut key = meta.key_signature;
    // The opening tempo: bar 1's own when it sets one, else the song's.
    let mut tempo = tempos
        .first()
        .and_then(|bar| bar.last().copied())
        .unwrap_or_else(|| hundredths(meta.master_tempo));
    feed.number(tempo);
    for (bar, def) in score.timeline.iter().enumerate() {
        feed.tag(tag::BAR);
        if let Some(changed) = def.time_signature {
            time = changed;
        }
        feed.number(i64::from(time.numerator));
        feed.number(i64::from(time.denominator));
        if let Some(changed) = def.key_signature {
            key = changed;
        }
        feed.number(i64::from(key.root.fifths()));
        feed.number(key.mode as i64);
        if bar > 0 {
            let changes = tempos.get(bar).map(Vec::as_slice).unwrap_or_default();
            for &change in changes.iter().filter(|&&change| change != tempo) {
                feed.tag(tag::TEMPO);
                feed.number(change);
            }
            if let Some(&last) = changes.last() {
                tempo = last;
            }
        }
        if let Some(marker) = &def.marker {
            feed.tag(tag::MARKER);
            feed.text(&marker.label);
            feed.number(marker.kind as i64);
        }
        for jump in &def.navigation {
            feed.tag(tag::JUMP);
            feed.number(jump.kind as i64);
            feed.optional(jump.repeat_count.map(i64::from));
        }
        barline(feed, def.barline_left.as_ref(), 0);
        barline(feed, def.barline_right.as_ref(), 1);
        for (name, value) in &def.gp_fermatas {
            feed.tag(tag::FERMATA);
            feed.text(name);
            feed.text(value);
        }
    }
}

/// A barline that shows something: not a plain one without an ending.
fn barline(feed: &mut Feed, barline: Option<&Barline>, side: i64) {
    let Some(barline) = barline else { return };
    if barline.style == BarlineStyle::Regular && barline.ending.is_none() {
        return;
    }
    feed.tag(tag::BARLINE);
    feed.number(side);
    feed.number(barline.style as i64);
    if let Some(ending) = &barline.ending {
        for &number in &ending.numbers {
            feed.number(i64::from(number));
        }
        feed.number(ending.kind as i64);
    }
}

/// The tempos (in hundredths of a BPM) set in each bar, sorted, whatever
/// keeps them: the bar itself (GP6–7), a beat's tempo event, or a GP3–5
/// mix table on any track's beat. A bar setting several keeps the highest
/// for the next ones: the same whatever the format.
fn bar_tempos(score: &Score) -> Vec<Vec<i64>> {
    let mut tempos: Vec<Vec<i64>> = score
        .timeline
        .iter()
        .map(|def| def.tempo.map(hundredths).into_iter().collect())
        .collect();
    for track in &score.tracks {
        for (index, measure) in &track.measures {
            let Some(bar) = tempos.get_mut(usize::from(index.0)) else {
                continue;
            };
            for beat in measure.voices.values().flat_map(|voice| &voice.beats) {
                for event in &beat.events {
                    if let BeatEvent::Tempo(change) = event {
                        bar.push(hundredths(change.bpm));
                    }
                }
                if let Some(change) = beat
                    .gp_mix_table
                    .as_ref()
                    .and_then(|mix| mix.tempo.as_ref())
                {
                    bar.push(i64::from(change.value) * 100);
                }
            }
        }
    }
    for bar in &mut tempos {
        bar.sort_unstable();
        bar.dedup();
    }
    tempos
}

// ── Tracks ───────────────────────────────────────────────────────────────────

fn track_notation(score: &Score, track: &Track) -> TrackNotation {
    let mut feed = Feed::new();
    let written = write_track(&mut feed, score, track);
    TrackNotation {
        hash: feed.finish(),
        written,
    }
}

/// Feed a track's notation; whether anything is written on it.
fn write_track(feed: &mut Feed, score: &Score, track: &Track) -> bool {
    let order = string_order(score, track);
    instrument_setup(feed, track_instrument(score, track));
    let mut written = false;
    for bar in 0..score.timeline.len() {
        written |= write_bar(feed, track, bar, order);
    }
    written | write_lyrics(feed, score, track)
}

fn track_instrument<'score>(score: &'score Score, track: &Track) -> Option<&'score Instrument> {
    score.instruments.get(usize::from(track.instrument.0))
}

fn string_order(score: &Score, track: &Track) -> StringOrder {
    track_instrument(score, track).map_or_else(StringOrder::default, |instrument| {
        instrument.kind.string_order()
    })
}

/// Feed bar `bar` (0-based) of a track; whether anything is written in it.
fn write_bar(feed: &mut Feed, track: &Track, bar: usize, order: StringOrder) -> bool {
    feed.tag(tag::BAR);
    let measure = u16::try_from(bar)
        .ok()
        .and_then(|bar| track.measures.get(&MeasureIndex(bar)));
    let Some(measure) = measure else {
        return false;
    };
    if let Some(repeat) = &measure.repeat {
        feed.tag(tag::SIMILE);
        feed.number(repeat.kind as i64);
    }
    // Voices with nothing written (GP5's empty second voice, a voice of
    // rests) are left out, so a format's padding doesn't count.
    let mut voices: Vec<&Voice> = measure
        .voices
        .values()
        .filter(|voice| voice.beats.iter().any(beat_written))
        .collect();
    voices.sort_by_key(|voice| voice.voice_id);
    let mut written = false;
    for voice in voices {
        feed.tag(tag::VOICE);
        for beat in voice.beats.iter().filter(|beat| !beat.gp_empty) {
            written |= beat_written(beat);
            write_beat(feed, beat, order);
        }
    }
    written
}

/// A track's notation in parts, each hashed on its own: to tell where two
/// differ.
struct TrackParts {
    setup: u64,
    bars: Vec<u64>,
    lyrics: u64,
}

fn track_parts(score: &Score, track: &Track) -> TrackParts {
    let order = string_order(score, track);
    let mut setup = Feed::new();
    instrument_setup(&mut setup, track_instrument(score, track));
    let bars = (0..score.timeline.len())
        .map(|bar| {
            let mut feed = Feed::new();
            write_bar(&mut feed, track, bar, order);
            feed.finish()
        })
        .collect();
    let mut lyrics = Feed::new();
    write_lyrics(&mut lyrics, score, track);
    TrackParts {
        setup: setup.finish(),
        bars,
        lyrics: lyrics.finish(),
    }
}

/// Where a track's notation changed between two scores (see
/// [`track_diff`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackDiff {
    /// Its tuning, capo or kind of instrument.
    pub setup: bool,
    /// The bars (0-based) whose notation differs, bars only one score has
    /// included.
    pub bars: Vec<u32>,
    /// Its lyric lines' text.
    pub lyrics: bool,
}

impl TrackDiff {
    pub fn is_empty(&self) -> bool {
        !self.setup && self.bars.is_empty() && !self.lyrics
    }
}

/// What differs between track `before_track` of `before` and `after_track`
/// of `after`, by the parts their notation hash is made of: empty when the
/// two hashes are the same.
pub fn track_diff(
    before: &Score,
    before_track: &Track,
    after: &Score,
    after_track: &Track,
) -> TrackDiff {
    let old = track_parts(before, before_track);
    let new = track_parts(after, after_track);
    let count = old.bars.len().max(new.bars.len());
    TrackDiff {
        setup: old.setup != new.setup,
        bars: (0..count)
            .filter(|&bar| old.bars.get(bar) != new.bars.get(bar))
            .filter_map(|bar| u32::try_from(bar).ok())
            .collect(),
        lyrics: old.lyrics != new.lyrics,
    }
}

/// The lyric lines sung on `track`: each one's verse, start bar and text
/// (its words, whitespace collapsed). Whether it has any.
///
/// The text, not the syllables' beats: a GP4–5 file keeps its lyrics as
/// one text from a start bar, where GP6–7 ones (and a GP5 saved as them)
/// also tie each syllable to a beat.
fn write_lyrics(feed: &mut Feed, score: &Score, track: &Track) -> bool {
    let mut any = false;
    let lines = score
        .lyric_projections
        .iter()
        .filter(|projection| projection.anchor_track == track.id)
        .filter_map(|projection| {
            score
                .lyric_lines
                .get(usize::from(projection.lyric_line_id.0))
        });
    for line in lines {
        let text = match &line.raw_text {
            Some(text) => words(text),
            None => words(&syllables_text(line)),
        };
        if text.is_empty() {
            continue;
        }
        any = true;
        feed.tag(tag::LYRIC);
        feed.optional(line.number.map(i64::from));
        feed.optional(line.start.map(|bar| i64::from(bar.0)));
        feed.text(&text);
    }
    any
}

/// The words of a text, one space between them.
fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A line known only by its syllables, as one text: a hyphen between the
/// syllables of a word, a space between words.
fn syllables_text(line: &LyricLine) -> String {
    let mut text = String::new();
    for syllable in &line.syllables {
        text.push_str(&syllable.text);
        text.push(if syllable.hyphen { '-' } else { ' ' });
    }
    text
}

/// The tuning (lowest string first) and capo, or what else the track is.
fn instrument_setup(feed: &mut Feed, instrument: Option<&Instrument>) {
    let Some(instrument) = instrument else {
        feed.tag(tag::NONE);
        return;
    };
    match &instrument.kind {
        InstrumentKind::Stringed { tuning, capo, .. } => {
            feed.tag(tag::STRINGED);
            let mut pitches: Vec<i32> = tuning.iter().map(|pitch| pitch.midi()).collect();
            if pitches.first() > pitches.last() {
                pitches.reverse();
            }
            feed.number(pitches.len() as i64);
            for pitch in pitches {
                feed.number(i64::from(pitch));
            }
            feed.number(i64::from(*capo));
        }
        InstrumentKind::Percussion => feed.tag(tag::PERCUSSION),
        InstrumentKind::Pitched => feed.tag(tag::PITCHED),
    }
    if let Some(transpose) = &instrument.transpose {
        feed.debug(transpose);
    }
}

/// A beat's notes, without GP3–5 rest notes (kept by the format, shown as
/// nothing).
fn shown_notes(beat: &Beat) -> impl Iterator<Item = &Note> {
    beat.notes.iter().filter(|note| !note.gp_is_rest)
}

/// Whether a beat is a rest: marked as one, or without a note shown.
fn beat_is_rest(beat: &Beat) -> bool {
    beat.gp_rest || shown_notes(beat).next().is_none()
}

/// Whether a beat holds anything: a note or a chord name.
fn beat_written(beat: &Beat) -> bool {
    !beat.gp_empty && (!beat_is_rest(beat) || chord_name(beat).is_some())
}

/// The chord name over a beat: its symbol, else the Guitar Pro diagram's
/// name (the diagram itself isn't counted).
fn chord_name(beat: &Beat) -> Option<String> {
    if let Some(chord) = &beat.chord {
        let root = chord.root.map(|pitch| pitch.fifths());
        let bass = chord.bass.map(|pitch| pitch.fifths());
        return Some(format!("{root:?}{}/{bass:?}", chord.kind.trim()));
    }
    beat.gp_chord
        .as_ref()
        .map(|chord| chord.name.trim())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

fn write_duration(feed: &mut Feed, duration: &Duration, beat_tuplet: Option<&Tuplet>) {
    feed.number(i64::from(duration.base.denominator()));
    feed.number(i64::from(duration.dots));
    match duration.tuplet.as_ref().or(beat_tuplet) {
        Some(tuplet) => {
            feed.tag(tag::SOME);
            feed.number(i64::from(tuplet.actual));
            feed.number(i64::from(tuplet.normal));
        }
        None => feed.tag(tag::NONE),
    }
}

fn write_beat(feed: &mut Feed, beat: &Beat, order: StringOrder) {
    feed.tag(tag::BEAT);
    write_duration(feed, &beat.duration, beat.tuplet.as_ref());
    if beat.fermata {
        feed.tag(tag::FERMATA);
    }
    if let Some(name) = chord_name(beat) {
        feed.tag(tag::CHORD);
        feed.text(&name);
    }
    if beat_is_rest(beat) {
        feed.tag(tag::REST);
        return;
    }
    if let Some(dynamic) = &beat.dynamic {
        feed.debug(dynamic);
    }
    let mut notes: Vec<&Note> = shown_notes(beat).collect();
    notes.sort_by_key(|note| {
        (
            note.string.map(|string| order.from_lowest(string)),
            note.fret,
            note.pitch.map(|pitch| pitch.midi()),
        )
    });
    for note in notes {
        feed.tag(tag::NOTE);
        write_note(feed, note, order);
    }
    for grace in &beat.grace_notes {
        write_grace(feed, grace, order);
    }
    beat_effects(feed, beat);
}

fn write_note(feed: &mut Feed, note: &Note, order: StringOrder) {
    feed.optional(
        note.string
            .map(|string| i64::from(order.from_lowest(string))),
    );
    feed.optional(note.tie.map(|tie| tie as i64));
    // A tied note repeats the one before: formats differ in what they keep
    // of its fret.
    if !note.tie.is_some_and(|tie| tie.ends_tie()) {
        feed.optional(note.fret.map(i64::from));
        feed.optional(note.pitch.map(|pitch| i64::from(pitch.midi())));
    }
    let mut techniques: Vec<String> = note
        .techniques
        .iter()
        .map(|technique| format!("{technique:?}"))
        .collect();
    techniques.sort_unstable();
    for technique in &techniques {
        feed.tag(tag::TECHNIQUE);
        feed.text(technique);
    }
    for ornament in &note.ornaments {
        feed.tag(tag::ORNAMENT);
        feed.debug(ornament);
    }
    for articulation in &note.articulations {
        feed.tag(tag::ARTICULATION);
        feed.debug(articulation);
    }
    feed.number(note.notehead.unwrap_or(Notehead::Normal) as i64);
    feed.optional(note.left_finger.map(|finger| finger as i64));
    feed.optional(note.right_finger.map(|finger| finger as i64));
    for fingering in &note.fingerings {
        feed.tag(tag::FINGERING);
        feed.text(&fingering.text);
        feed.number(fingering.kind as i64);
    }
    feed.flag(note.gp_ghost);
    if let Some(grace) = &note.gp_grace {
        feed.tag(tag::GRACE);
        feed.number(i64::from(grace.fret));
        feed.number(i64::from(grace.duration));
        feed.number(i64::from(grace.transition));
        feed.flag(grace.is_dead);
        feed.flag(grace.is_on_beat);
    }
    // Its kind, and a tapped one's fret: GP3–4 don't keep an artificial
    // harmonic's pitch (a GP4 read makes one up), so it isn't counted.
    if let Some(harmonic) = &note.gp_harmonic {
        feed.tag(tag::EFFECT);
        feed.number(i64::from(harmonic.kind));
        feed.optional(harmonic.fret.map(i64::from));
    }
    bend(feed, note.gp_bend.as_ref());
    if let Some(trill) = &note.gp_trill {
        feed.tag(tag::EFFECT);
        feed.number(i64::from(trill.fret));
        feed.number(i64::from(trill.period));
    }
    if let Some(ornament) = &note.gp_ornament {
        feed.tag(tag::ORNAMENT);
        feed.text(ornament);
    }
}

fn write_grace(feed: &mut Feed, grace: &GraceNote, order: StringOrder) {
    feed.tag(tag::GRACE);
    feed.flag(grace.slash);
    feed.flag(grace.with_previous);
    feed.flag(grace.after);
    match &grace.duration {
        Some(duration) => write_duration(feed, duration, None),
        None => feed.tag(tag::NONE),
    }
    write_note(feed, &grace.note, order);
}

/// A bend's first, farthest and last values: GP3–5 and GP6–7 time the same
/// bend's points differently.
fn bend(feed: &mut Feed, bend: Option<&GpBendEffect>) {
    let Some(bend) = bend else { return };
    feed.tag(tag::EFFECT);
    let value = |point: Option<&GpBendPoint>| point.map_or(0, |point| i64::from(point.value));
    let peak = bend
        .points
        .iter()
        .max_by_key(|point| point.value.unsigned_abs());
    for value in [
        value(bend.points.first()),
        value(peak),
        value(bend.points.last()),
    ] {
        feed.number(value);
    }
}

/// What a beat's effects write on the staff. Mixer changes, tempo (in the
/// timeline), text, hairpins and octave lines are left out.
fn beat_effects(feed: &mut Feed, beat: &Beat) {
    feed.flag(beat.gp_vibrato);
    feed.flag(beat.gp_fade_in);
    feed.flag(beat.gp_rasgueado);
    feed.flag(beat.cue);
    if let Some((speed, up)) = beat.gp_stroke {
        feed.tag(tag::EFFECT);
        feed.number(i64::from(speed));
        feed.flag(up);
    }
    feed.optional(beat.gp_pick_stroke.map(i64::from));
    feed.optional(beat.gp_slap_effect.map(i64::from));
    bend(feed, beat.gp_tremolo_bar.as_ref());
    for event in &beat.events {
        match event {
            BeatEvent::Effect(_)
            | BeatEvent::Tempo(_)
            | BeatEvent::Metronome(_)
            | BeatEvent::Words(_)
            | BeatEvent::Hairpin(_)
            | BeatEvent::OctaveShift(_) => {}
            other => {
                feed.tag(tag::EVENT);
                feed.debug(other);
            }
        }
    }
}
