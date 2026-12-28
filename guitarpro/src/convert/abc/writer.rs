//! [`LoadedScore`] → a melody-only ABC tune: one voice per pitched track,
//! the first voice of each bar. What ABC (or this reader) has no place for
//! is counted in a [`LossReport`].

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use super::header;
use crate::convert::loss::LossReport;
use crate::model::optimized::{
    LoadedScore,
    beat::{Beat, Dynamic, SlurKind, TupletMarkKind, Voice},
    global::{Instrument, InstrumentKind, MeasureIndex},
    metadata::{KeySignature, Mode, TimeSignature},
    note::{Articulation, Note, Ornament, Pitch, PitchStep, TechniqueKind},
    timeline::{BarlineStyle, JumpKind, MeasureDef, ending_spans},
    track::{Clef, Track},
};

/// The largest tuplet the reader takes (the standard stops at 9, but Guitar
/// Pro files hold 13 notes in the time of 8).
const LARGEST_TUPLET: u8 = 64;
/// Bars on one line of music.
const BARS_PER_LINE: usize = 4;
/// Standard guitar and bass tunings, whose loss goes without saying.
const STANDARD_TUNINGS: [&[i32]; 2] = [&[64, 59, 55, 50, 45, 40], &[43, 38, 33, 28]];

/// What [`loaded_score_to_abc`] writes.
#[derive(Debug, Clone, Copy, Default)]
pub struct AbcOptions {
    /// The one track to write, from 0; `None`: every pitched track.
    pub track: Option<usize>,
    /// Only these bars (from 0, both ends included), as an excerpt; `None`:
    /// the whole score.
    pub bars: Option<(usize, usize)>,
}

/// The score as one ABC tune, and what of it isn't written.
pub fn loaded_score_to_abc(score: &LoadedScore, options: &AbcOptions) -> (String, LossReport) {
    let mut losses = LossReport::new();
    let tracks: Vec<(&Track, Option<&Instrument>)> = score
        .score
        .tracks
        .iter()
        .enumerate()
        .filter(|&(index, _)| options.track.is_none_or(|wanted| wanted == index))
        .filter_map(|(_, track)| {
            let instrument = score.score.instruments.get(usize::from(track.instrument.0));
            if instrument.is_some_and(|found| matches!(found.kind, InstrumentKind::Percussion)) {
                losses.note("percussion track");
                return None;
            }
            Some((track, instrument))
        })
        .collect();

    let single = tracks.len() == 1;
    let range = bar_range(score.score.timeline.len(), options.bars);
    let opening = Opening::at(score, range.start);
    let mut text = header_fields(score, &opening);
    for (number, &(track, instrument)) in tracks.iter().enumerate() {
        if !single {
            text.push_str(&format!("V:{}", number + 1));
            if !track.name.is_empty() {
                text.push_str(&format!(
                    " name=\"{}\"",
                    clean(&track.name).replace('"', "'")
                ));
            }
            if let Some(clef) = clef_name(clef_at(score, track, range.start))
                && clef != "treble"
            {
                text.push_str(&format!(" clef={clef}"));
            }
            text.push('\n');
        }
        if let Some(instrument) = instrument {
            if instrument.midi_program != 0 {
                text.push_str(&format!("%%MIDI program {}\n", instrument.midi_program));
            }
            note_instrument_losses(instrument, &mut losses);
        }
    }

    let mut key_field = key_name(opening.key);
    if single
        && let Some(&(track, _)) = tracks.first()
        && let Some(clef) = clef_name(clef_at(score, track, range.start))
        && clef != "treble"
    {
        key_field.push_str(&format!(" clef={clef}"));
    }
    text.push_str(&format!("K:{key_field}\n"));

    for (number, &(track, instrument)) in tracks.iter().enumerate() {
        if !single {
            text.push_str(&format!("V:{}\n", number + 1));
        }
        VoiceWriter::new(score, track, instrument, &opening, &mut losses)
            .over(range.clone())
            .write(&mut text);
    }
    (text, losses)
}

/// The bars written: the ones asked for that the score has.
fn bar_range(length: usize, bars: Option<(usize, usize)>) -> Range<usize> {
    match bars {
        Some((first, last)) => first.min(length)..last.saturating_add(1).min(length),
        None => 0..length,
    }
}

/// The meter, tempo and key in force at the first bar written.
struct Opening {
    time: Option<TimeSignature>,
    tempo: f32,
    key: KeySignature,
}

impl Opening {
    fn at(score: &LoadedScore, bar: usize) -> Self {
        let score = &score.score;
        let mut opening = Opening {
            time: None,
            tempo: score.metadata.master_tempo,
            key: score.metadata.key_signature,
        };
        for (position, measure) in score.timeline.iter().enumerate().take(bar + 1) {
            opening.time = measure.time_signature.or(opening.time);
            opening.tempo = measure.tempo.unwrap_or(opening.tempo);
            opening.key = measure.key_signature.unwrap_or(opening.key);
            // Guitar Pro also changes the tempo on a beat.
            if position == bar {
                break;
            }
            let index = MeasureIndex(position as u16);
            for beat in score
                .tracks
                .iter()
                .filter_map(|track| track.measures.get(&index))
                .flat_map(|data| data.voices.values())
                .flat_map(|voice| &voice.beats)
            {
                if let Some(tempo) = beat
                    .gp_mix_table
                    .as_ref()
                    .and_then(|mix| mix.tempo.as_ref())
                {
                    opening.tempo = f32::from(tempo.value);
                }
            }
        }
        opening
    }
}

/// The clef of the track at a bar: its staff's, or the last change.
fn clef_at(score: &LoadedScore, track: &Track, bar: usize) -> Clef {
    (1..=bar)
        .rev()
        .filter_map(|position| track.measures.get(&MeasureIndex(position as u16)))
        .find_map(|data| data.clef.filter(|&clef| clef_name(clef).is_some()))
        .unwrap_or_else(|| staff_clef(score, track))
}

/// A field's value on its one line, without what would start a comment.
fn clean(value: &str) -> String {
    value.replace(['\n', '\r'], " ").replace('%', "")
}

/// `X:` to the last header field before the voices and the key.
fn header_fields(score: &LoadedScore, opening: &Opening) -> String {
    let metadata = &score.score.metadata;
    let identification = metadata.identification.as_ref();
    let misc = |name: String| {
        identification
            .into_iter()
            .flat_map(|found| &found.miscellaneous)
            .filter(move |(key, _)| *key == name)
            .map(|(_, value)| value.as_str())
    };
    let mut text = String::new();
    let mut field = |letter: char, value: &str| {
        for line in value.lines().filter(|line| !line.trim().is_empty()) {
            // `B:|` would be music.
            let space = if line.starts_with(['|', ':']) {
                " "
            } else {
                ""
            };
            text.push_str(&format!("{letter}:{space}{}\n", clean(line)));
        }
    };
    let number = misc("abc.x".to_string())
        .next()
        .filter(|number| !number.is_empty())
        .unwrap_or("1");
    field('X', number);
    let title = metadata.title.trim();
    field('T', if title.is_empty() { "Untitled" } else { title });
    for credit in &metadata.credits {
        if credit.credit_type.as_deref() == Some("subtitle") {
            field('T', &credit.text);
        }
    }
    misc("gp.subtitle".to_string()).for_each(|value| field('T', value));
    field('C', metadata.composer.as_deref().unwrap_or_default());
    if let Some(artist) = &metadata.artist
        && !artist.is_empty()
    {
        field('N', &format!("artist: {artist}"));
    }
    let transcriber = identification
        .into_iter()
        .flat_map(|found| &found.creators)
        .find(|creator| creator.role == "transcriber")
        .map(|creator| creator.name.as_str());
    field('Z', transcriber.unwrap_or_default());
    field(
        'S',
        identification
            .and_then(|found| found.source.as_deref())
            .unwrap_or_default(),
    );
    for (name, letter) in [
        ("rhythm", 'R'),
        ("origin", 'O'),
        ("notes", 'N'),
        ("area", 'A'),
        ("book", 'B'),
        ("discography", 'D'),
        ("file", 'F'),
        ("history", 'H'),
        ("words", 'W'),
    ] {
        misc(format!("abc.{name}")).for_each(|value| field(letter, value));
    }
    match opening.time {
        Some(time) => field('M', &meter(time)),
        None => field('M', "none"),
    }
    field('L', "1/8");
    if opening.tempo > 0.0 {
        field('Q', &format!("1/4={}", opening.tempo));
    }
    text
}

fn meter(time: TimeSignature) -> String {
    format!("{}/{}", time.numerator, time.denominator)
}

/// `Em`, `Bbmix`.
fn key_name(key: KeySignature) -> String {
    let accidental = match key.root.alter {
        1.. => "#",
        0 => "",
        _ => "b",
    };
    let mode = match key.mode {
        Mode::Major => "",
        Mode::Minor => "m",
        Mode::Dorian => "dor",
        Mode::Phrygian => "phr",
        Mode::Lydian => "lyd",
        Mode::Mixolydian => "mix",
        Mode::Locrian => "loc",
    };
    format!("{}{accidental}{mode}", letter(key.root.step))
}

fn letter(step: PitchStep) -> char {
    match step {
        PitchStep::C => 'C',
        PitchStep::D => 'D',
        PitchStep::E => 'E',
        PitchStep::F => 'F',
        PitchStep::G => 'G',
        PitchStep::A => 'A',
        PitchStep::B => 'B',
    }
}

fn clef_name(clef: Clef) -> Option<&'static str> {
    Some(match clef {
        Clef::Treble => "treble",
        Clef::Treble8vb => "treble-8",
        Clef::Treble8va => "treble+8",
        Clef::Bass => "bass",
        Clef::Bass8vb => "bass-8",
        Clef::Bass8va => "bass+8",
        Clef::Alto => "alto",
        Clef::Tenor => "tenor",
        _ => return None,
    })
}

/// The clef of the track's first notation staff.
fn staff_clef(score: &LoadedScore, track: &Track) -> Clef {
    track
        .staves
        .iter()
        .filter_map(|id| score.score.staves.get(usize::from(id.0)))
        .map(|staff| staff.clef)
        .find(|&clef| clef != Clef::Tab)
        .unwrap_or(Clef::Treble)
}

fn note_instrument_losses(instrument: &Instrument, losses: &mut LossReport) {
    let InstrumentKind::Stringed { tuning, capo, .. } = &instrument.kind else {
        return;
    };
    losses.note("tab");
    let open: Vec<i32> = tuning.iter().map(|pitch| pitch.midi()).collect();
    if !STANDARD_TUNINGS.contains(&open.as_slice()) {
        losses.note("tuning");
    }
    if *capo != 0 {
        losses.note("capo (notes written as they sound)");
    }
}

/// A length of `ticks` as a multiple of the default length: `2`, `/`, `3/2`.
fn length(ticks: u32, unit: u32) -> String {
    let (mut high, mut low) = (ticks.max(1), unit.max(1));
    while low != 0 {
        (high, low) = (low, high % low);
    }
    let (top, bottom) = (ticks.max(1) / high, unit.max(1) / high);
    match (top, bottom) {
        (1, 1) => String::new(),
        (_, 1) => top.to_string(),
        (1, 2) => "/".to_string(),
        (1, _) => format!("/{bottom}"),
        _ => format!("{top}/{bottom}"),
    }
}

/// What the writer keeps along one track, as the reader will along its voice.
struct VoiceWriter<'a> {
    /// The bars written.
    range: Range<usize>,
    score: &'a LoadedScore,
    track: &'a Track,
    losses: &'a mut LossReport,
    capo: i32,
    /// Spell the notes' black keys as flats (GP files only have sharps).
    respell: bool,
    key: KeySignature,
    alters: [i8; 7],
    /// Accidentals written in this bar, by step.
    accidentals: HashMap<i32, i8>,
    /// The tied notes of the last item, by step and octave.
    tied: HashMap<(i32, i32), i8>,
    slur: bool,
    dynamic: Option<String>,
    time: Option<TimeSignature>,
    tempo: f32,
}

/// A beat that takes its time of the bar.
struct Timed<'a> {
    bar: usize,
    beat: &'a Beat,
    /// Its start, in ticks from the bar's.
    start: u32,
    /// The grace notes before it.
    graces: Vec<(&'a Note, bool)>,
}

/// One bar's text and the syllables its notes take.
#[derive(Default)]
struct WrittenBar {
    music: String,
    /// Per note or chord written: the beat.
    sung: Vec<usize>,
}

impl<'a> VoiceWriter<'a> {
    fn new(
        score: &'a LoadedScore,
        track: &'a Track,
        instrument: Option<&Instrument>,
        opening: &Opening,
        losses: &'a mut LossReport,
    ) -> Self {
        let capo = match instrument.map(|found| &found.kind) {
            Some(InstrumentKind::Stringed { capo, .. }) => i32::from(*capo),
            _ => 0,
        };
        let mut writer = VoiceWriter {
            range: 0..score.score.timeline.len(),
            score,
            track,
            losses,
            capo,
            respell: score.score.is_gp_sourced(),
            key: opening.key,
            alters: [0; 7],
            accidentals: HashMap::new(),
            tied: HashMap::new(),
            slur: false,
            dynamic: None,
            time: opening.time,
            tempo: opening.tempo,
        };
        writer.set_key(opening.key);
        writer
    }

    fn over(mut self, range: Range<usize>) -> Self {
        self.range = range;
        self
    }

    /// The bars written, with their positions in the score.
    fn measures(&self) -> impl Iterator<Item = (usize, &'a MeasureDef)> + use<'a> {
        let range = self.range.clone();
        self.score
            .score
            .timeline
            .iter()
            .enumerate()
            .skip(range.start)
            .take(range.len())
    }

    fn set_key(&mut self, key: KeySignature) {
        self.key = key;
        self.alters = header::key(&key_name(key)).alters;
    }

    /// The voice written for a bar: the first with notes, else the first.
    fn voice(&mut self, position: usize) -> Option<&'a Voice> {
        let data = self.track.measures.get(&MeasureIndex(position as u16))?;
        if data.repeat.is_some() {
            self.losses.note("measure repeat sign");
        }
        let mut voices: Vec<&Voice> = data.voices.values().collect();
        voices.sort_by_key(|voice| voice.voice_id);
        let has_notes = |voice: &&Voice| voice.beats.iter().any(|beat| !beat.notes.is_empty());
        let chosen = voices
            .iter()
            .copied()
            .find(has_notes)
            .or_else(|| voices.first().copied())?;
        let others = voices
            .iter()
            .filter(|voice| voice.voice_id != chosen.voice_id && has_notes(voice))
            .count();
        self.losses.note_n("extra voice (bars)", others);
        Some(chosen)
    }

    /// The track's beats in time order, grace beats put on the beat after.
    fn timed(&mut self) -> Vec<Timed<'a>> {
        let mut timed = Vec::new();
        let mut graces: Vec<(&Note, bool)> = Vec::new();
        for (bar, measure) in self.measures() {
            let Some(voice) = self.voice(bar) else {
                continue;
            };
            for (beat, start) in voice.beats.iter().zip(voice.beat_starts(measure.quarter())) {
                if beat.gp_empty {
                    continue;
                }
                if beat.is_grace_beat() {
                    graces.extend(beat.notes.iter().map(|note| (note, false)));
                    continue;
                }
                for grace in &beat.grace_notes {
                    if grace.after {
                        self.losses.note("grace note after a beat");
                    } else {
                        graces.push((&grace.note, grace.slash));
                    }
                }
                timed.push(Timed {
                    bar,
                    beat,
                    start,
                    graces: std::mem::take(&mut graces),
                });
            }
        }
        self.losses.note_n("grace note after a beat", graces.len());
        timed
    }

    /// The note's pitch as ABC writes it: sounding, so with the capo.
    fn sounding(&self, note: &Note) -> Option<Pitch> {
        let pitch = note.pitch?;
        let flats = self.respell && self.key.fifths() < 0;
        Some(if self.capo != 0 || flats {
            Pitch::spelled(pitch.midi() + self.capo, self.key.fifths() < 0)
        } else {
            pitch
        })
    }

    /// The note's name, with its accidental when the key and the bar don't
    /// already give it.
    fn note_name(&mut self, pitch: Pitch) -> String {
        let step = pitch.step.index();
        let octave = i32::from(pitch.octave);
        let effective = self
            .tied
            .get(&(step, octave))
            .or_else(|| self.accidentals.get(&step))
            .copied()
            .unwrap_or(self.alters[step as usize]);
        let mut name = String::new();
        if pitch.alter != effective {
            name.push_str(match pitch.alter {
                2.. => "^^",
                1 => "^",
                0 => "=",
                -1 => "_",
                _ => "__",
            });
            self.accidentals.insert(step, pitch.alter);
        }
        if octave >= 5 {
            name.push(letter(pitch.step).to_ascii_lowercase());
            name.extend(std::iter::repeat_n('\'', (octave - 5) as usize));
        } else {
            name.push(letter(pitch.step));
            name.extend(std::iter::repeat_n(',', (4 - octave) as usize));
        }
        name
    }

    fn note_losses(&mut self, beat: &Beat) {
        for note in &beat.notes {
            for technique in &note.techniques {
                let name = match technique.kind {
                    TechniqueKind::UpBow | TechniqueKind::DownBow => continue,
                    TechniqueKind::Bend => "bend",
                    TechniqueKind::HammerOn | TechniqueKind::PullOff => "hammer-on or pull-off",
                    TechniqueKind::SlideUp
                    | TechniqueKind::SlideDown
                    | TechniqueKind::SlideLegato
                    | TechniqueKind::SlideOutUp
                    | TechniqueKind::SlideIntoAbove
                    | TechniqueKind::SlideIntoBelow
                    | TechniqueKind::Glissando => "slide",
                    TechniqueKind::Harmonic => "harmonic",
                    TechniqueKind::Vibrato => "vibrato",
                    TechniqueKind::LetRing => "let ring",
                    TechniqueKind::HalfMuted => "palm mute",
                    _ => "playing technique",
                };
                self.losses.note(name);
            }
            if note.gp_ghost {
                self.losses.note("ghost note");
            }
            if note.notehead.is_some() {
                self.losses.note("notehead (dead notes written as pitched)");
            }
        }
        if beat.gp_slap_effect.is_some() || beat.gp_tremolo_bar.is_some() || beat.gp_vibrato {
            self.losses.note("beat effect");
        }
        if let Some(change) = &beat.gp_mix_table
            && (change.instrument.is_some()
                || change.volume.is_some()
                || change.balance.is_some()
                || change.chorus.is_some()
                || change.reverb.is_some()
                || change.phaser.is_some()
                || change.tremolo.is_some())
        {
            self.losses.note("mixer change");
        }
    }

    /// The decorations of the beat's notes, each once.
    fn decorations(&mut self, beat: &Beat) -> String {
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for note in &beat.notes {
            for articulation in &note.articulations {
                names.insert(match articulation {
                    Articulation::Staccato => "staccato",
                    Articulation::Accent | Articulation::Marcato => "accent",
                    Articulation::Tenuto => "tenuto",
                    Articulation::BreathMark => "breath",
                    Articulation::Fermata => "fermata",
                    _ => {
                        self.losses.note("articulation");
                        continue;
                    }
                });
            }
            for ornament in &note.ornaments {
                names.insert(match ornament {
                    Ornament::Trill => "trill",
                    Ornament::Turn => "roll",
                    Ornament::InvertedTurn => "invertedturn",
                    Ornament::Mordent => "mordent",
                    Ornament::InvertedMordent { .. } => "uppermordent",
                    _ => {
                        self.losses.note("ornament");
                        continue;
                    }
                });
            }
            match note.gp_ornament.as_deref() {
                Some("Turn") => names.insert("roll"),
                Some("InvertedTurn") => names.insert("invertedturn"),
                Some("LowerMordent") => names.insert("mordent"),
                Some("UpperMordent") => names.insert("uppermordent"),
                _ => false,
            };
            if note.gp_trill.is_some() {
                names.insert("trill");
            }
            for technique in &note.techniques {
                match technique.kind {
                    TechniqueKind::UpBow => names.insert("upbow"),
                    TechniqueKind::DownBow => names.insert("downbow"),
                    _ => false,
                };
            }
        }
        if beat.fermata {
            names.insert("fermata");
        }
        names
            .into_iter()
            .map(|name| match name {
                "staccato" => ".".to_string(),
                "roll" => "~".to_string(),
                name => format!("!{name}!"),
            })
            .collect()
    }

    /// The grace notes `{…}` before a beat, the GP3–5 ones of its notes
    /// included.
    fn graces(&mut self, item: &Timed<'a>) -> String {
        let mut text = String::new();
        let mut slash = false;
        for &(note, slashed) in &item.graces {
            slash |= slashed;
            if let Some(pitch) = self.sounding(note) {
                text.push_str(&self.note_name(pitch));
            }
        }
        let instrument = self
            .score
            .score
            .instruments
            .get(usize::from(self.track.instrument.0));
        for note in &item.beat.notes {
            let (Some(grace), Some(string), Some(instrument)) =
                (&note.gp_grace, note.string, instrument)
            else {
                continue;
            };
            let Some(&open) = usize::from(string)
                .checked_sub(1)
                .and_then(|at| instrument.gp_strings.get(at))
            else {
                continue;
            };
            let midi = i32::from(open) + i32::from(grace.fret) + self.capo;
            let pitch = Pitch::spelled(midi, self.key.fifths() < 0);
            text.push_str(&self.note_name(pitch));
        }
        if text.is_empty() {
            return text;
        }
        let slash = if slash { "/" } else { "" };
        format!("{{{slash}{text}}}")
    }

    /// A beat's note, chord or rest. `next` is the beat after it, which a
    /// tie goes to.
    fn event(&mut self, beat: &Beat, next: Option<&Beat>, ticks: u32, unit: u32) -> String {
        let pitches: Vec<(Pitch, bool)> = beat
            .notes
            .iter()
            .filter_map(|note| {
                let pitch = note.pitch?;
                let tied = next.is_some_and(|next| {
                    next.notes.iter().any(|other| {
                        other
                            .pitch
                            .is_some_and(|found| found.midi() == pitch.midi())
                            && (other.tie.is_some_and(|tie| tie.ends_tie())
                                || note.tie.is_some_and(|tie| tie.starts_tie()))
                    })
                });
                Some((self.sounding(note)?, tied))
            })
            .collect();
        let length = length(ticks, unit);
        let mut tied = Vec::new();
        let chord = pitches.len() > 1;
        let mut text = String::new();
        for &(pitch, ties) in &pitches {
            text.push_str(&self.note_name(pitch));
            if !chord {
                text.push_str(&length);
            }
            if ties {
                text.push('-');
                tied.push(((pitch.step.index(), i32::from(pitch.octave)), pitch.alter));
            }
        }
        self.tied = tied.into_iter().collect();
        match pitches.len() {
            0 => format!("z{length}"),
            1 => text,
            _ => format!("[{text}]{length}"),
        }
    }

    /// `"Am"`, `"^text"` and `!mf!` before a beat.
    fn annotations(&mut self, beat: &Beat) -> String {
        let mut text = String::new();
        let quoted = |value: &str| clean(value).replace('"', "'");
        let chord = beat
            .chord
            .as_ref()
            .map(|chord| chord.name().replace('♭', "b").replace('♯', "#"))
            .or_else(|| beat.gp_chord.as_ref().map(|chord| chord.name.clone()))
            .filter(|name| !name.trim().is_empty());
        if let Some(chord) = chord {
            text.push_str(&format!("\"{}\"", quoted(&chord)));
        }
        for staff_text in &beat.staff_texts {
            let place = if staff_text.below { '_' } else { '^' };
            text.push_str(&format!("\"{place}{}\"", quoted(&staff_text.text)));
        }
        if !beat.gp_text.trim().is_empty() {
            text.push_str(&format!("\"^{}\"", quoted(&beat.gp_text)));
        }
        if let Some(dynamic) = &beat.dynamic
            && !matches!(dynamic, Dynamic::Other(_))
            && self.dynamic.as_deref() != Some(dynamic.name())
        {
            self.dynamic = Some(dynamic.name().to_string());
            text.push_str(&format!("!{}!", dynamic.name()));
        }
        text
    }

    /// The fields and signs at the start of a bar.
    fn opening(&mut self, position: usize, measure: &MeasureDef) -> String {
        let mut text = String::new();
        if position > self.range.start {
            if let Some(time) = measure.time_signature
                && Some(time) != self.time
            {
                self.time = Some(time);
                text.push_str(&format!("[M:{}]", meter(time)));
            }
            if let Some(key) = measure.key_signature
                && key != self.key
            {
                self.set_key(key);
                text.push_str(&format!("[K:{}]", key_name(key)));
            }
            if let Some(tempo) = measure.tempo {
                text.push_str(&self.tempo_change(tempo));
            }
            if let Some(clef) = self
                .track
                .measures
                .get(&MeasureIndex(position as u16))
                .and_then(|data| data.clef)
                .and_then(clef_name)
            {
                text.push_str(&format!("[K:clef={clef}]"));
            }
        }
        if let Some(marker) = &measure.marker {
            let label = clean(&marker.label).replace(']', ")");
            if !label.trim().is_empty() {
                text.push_str(&format!("[P:{label}]"));
            }
        }
        for (kind, sign) in [(JumpKind::Segno, "!segno!"), (JumpKind::Coda, "!coda!")] {
            if measure.has_navigation(kind) {
                text.push_str(sign);
            }
        }
        text
    }

    fn tempo_change(&mut self, tempo: f32) -> String {
        if tempo <= 0.0 || tempo == self.tempo {
            return String::new();
        }
        self.tempo = tempo;
        format!("[Q:1/4={tempo}]")
    }

    /// The jumps at the end of a bar.
    fn closing(&mut self, measure: &MeasureDef) -> String {
        let mut text = String::new();
        for event in &measure.navigation {
            text.push_str(match event.kind {
                JumpKind::Fine => "!fine!",
                JumpKind::DaCapo => "!D.C.!",
                JumpKind::DalSegno => "!D.S.!",
                JumpKind::DaCapoAlCoda => "!D.C.alcoda!",
                JumpKind::DaCapoAlFine => "!D.C.alfine!",
                JumpKind::DalSegnoAlCoda => "!D.S.alcoda!",
                JumpKind::DalSegnoAlFine => "!D.S.alfine!",
                JumpKind::ToCoda => {
                    self.losses.note("\"To Coda\" sign");
                    continue;
                }
                JumpKind::RepeatOpen | JumpKind::RepeatClose | JumpKind::Segno | JumpKind::Coda => {
                    continue;
                }
            });
        }
        text
    }

    /// Every bar's music.
    fn bars(&mut self, timed: &[Timed<'a>]) -> Vec<WrittenBar> {
        let mut written = Vec::with_capacity(self.range.len());
        let mut at = 0;
        for (position, measure) in self.measures() {
            let quarter = measure.quarter();
            let unit = quarter / 2;
            let mut bar = WrittenBar {
                music: self.opening(position, measure),
                sung: Vec::new(),
            };
            self.accidentals.clear();
            let first = at;
            while timed.get(at).is_some_and(|item| item.bar == position) {
                at += 1;
            }
            // A bar needs something in it, or its barline joins the last.
            if first == at {
                let ticks = measure.duration_ticks.max(unit);
                bar.music.push_str(&format!("z{}", length(ticks, unit)));
                self.tied.clear();
            }
            let mut cursor = 0;
            let mut in_tuplet = 0;
            for index in first..at {
                let item = &timed[index];
                let beat = item.beat;
                let tuplet = beat.duration.tuplet.or(beat.tuplet);
                let gap = item.start.saturating_sub(cursor);
                if in_tuplet == 0 && gap >= quarter / 32 {
                    bar.music.push_str(&format!("x{}", length(gap, unit)));
                }
                // Beams break at the beats.
                let beat_ticks = match self.time {
                    Some(time) if time.denominator == 8 && time.numerator % 3 == 0 => {
                        quarter * 3 / 2
                    }
                    _ => quarter,
                };
                if in_tuplet == 0 && item.start.is_multiple_of(beat_ticks) && item.start > 0 {
                    bar.music.push(' ');
                }
                if let Some(mix) = &beat.gp_mix_table
                    && let Some(tempo) = &mix.tempo
                {
                    bar.music
                        .push_str(&self.tempo_change(f32::from(tempo.value)));
                }

                let mut ticks = beat.duration.written_ticks(quarter);
                if let Some(tuplet) = tuplet {
                    if !(2..=LARGEST_TUPLET).contains(&tuplet.actual) || tuplet.normal == 0 {
                        self.losses.note("tuplet out of range");
                        ticks = beat.duration.ticks(quarter);
                    } else if in_tuplet == 0 {
                        in_tuplet = tuplet_size(&timed[index..at], quarter);
                        if (tuplet.actual, tuplet.normal) == (3, 2) && in_tuplet == 3 {
                            bar.music.push_str("(3");
                        } else {
                            bar.music.push_str(&format!(
                                "({}:{}:{in_tuplet}",
                                tuplet.actual, tuplet.normal
                            ));
                        }
                    }
                }

                self.note_losses(beat);
                let slur = beat.slur.as_ref().map(|slur| slur.kind);
                let ends = self.slur && matches!(slur, Some(SlurKind::End | SlurKind::EndStart));
                let starts = matches!(slur, Some(SlurKind::Start | SlurKind::EndStart));
                if starts {
                    bar.music.push('(');
                }
                bar.music.push_str(&self.annotations(beat));
                bar.music.push_str(&self.decorations(beat));
                bar.music.push_str(&self.graces(item));
                let next = timed.get(index + 1).map(|item| item.beat);
                bar.music.push_str(&self.event(beat, next, ticks, unit));
                if ends {
                    bar.music.push(')');
                }
                self.slur = starts || (self.slur && !ends);
                if beat.notes.iter().any(|note| note.pitch.is_some()) {
                    bar.sung.push(index);
                }
                in_tuplet = in_tuplet.saturating_sub(1);
                cursor = item.start.saturating_add(beat.duration.ticks(quarter));
            }
            if position + 1 == self.range.end && self.slur {
                bar.music.push(')');
            }
            bar.music.push_str(&self.closing(measure));
            written.push(bar);
        }
        written
    }

    fn write(mut self, text: &mut String) {
        let timed = self.timed();
        let bars = self.bars(&timed);
        let timeline = &self.score.score.timeline;
        let lines = Barlines::new(&timeline[self.range.clone()]);
        let mut verses = Verses::new(self.score, &timed);
        for (number, chunk) in bars.chunks(BARS_PER_LINE).enumerate() {
            let start = number * BARS_PER_LINE;
            if start == 0 {
                text.push_str(&lines.before_first());
            }
            for (offset, bar) in chunk.iter().enumerate() {
                text.push_str(&bar.music);
                text.push(' ');
                text.push_str(&lines.after(start + offset));
                if offset + 1 < chunk.len() {
                    text.push(' ');
                }
            }
            text.push('\n');
            let sung: Vec<&Beat> = chunk
                .iter()
                .flat_map(|bar| &bar.sung)
                .map(|&index| timed[index].beat)
                .collect();
            verses.write(&sung, text);
        }
    }
}

/// How many beats the tuplet starting `items` takes: to its stop mark, else
/// until they fill it.
fn tuplet_size(items: &[Timed<'_>], quarter: u32) -> usize {
    let Some(first) = items.first() else {
        return 0;
    };
    let tuplet = first.beat.duration.tuplet.or(first.beat.tuplet);
    let full = first.beat.duration.written_ticks(quarter)
        * tuplet.map_or(1, |tuplet| u32::from(tuplet.actual));
    let mut filled = 0;
    let mut size = 0;
    for item in items {
        if item.beat.duration.tuplet.or(item.beat.tuplet) != tuplet || filled >= full {
            break;
        }
        filled += item.beat.duration.written_ticks(quarter);
        size += 1;
        let stops = item
            .beat
            .tuplet_marks
            .iter()
            .any(|mark| mark.level == 1 && mark.kind == TupletMarkKind::Stop);
        if stops {
            break;
        }
    }
    size
}

/// The barlines, repeats and volta numbers between bars.
struct Barlines<'a> {
    timeline: &'a [MeasureDef],
    /// Per bar: the volta starting on it.
    voltas: HashMap<usize, String>,
    /// The bars a volta ends on.
    ends: BTreeSet<usize>,
}

impl<'a> Barlines<'a> {
    fn new(timeline: &'a [MeasureDef]) -> Self {
        let mut voltas = HashMap::new();
        let mut ends = BTreeSet::new();
        for span in ending_spans(timeline) {
            let numbers: Vec<String> = span.numbers.iter().map(u8::to_string).collect();
            voltas.insert(span.first, format!("[{}", numbers.join(",")));
            ends.insert(span.last);
        }
        Barlines {
            timeline,
            voltas,
            ends,
        }
    }

    fn opens(&self, position: usize) -> bool {
        self.timeline
            .get(position)
            .is_some_and(|measure| measure.has_navigation(JumpKind::RepeatOpen))
    }

    fn before_first(&self) -> String {
        let mut text = String::new();
        if self.opens(0) {
            text.push_str("|: ");
        }
        if let Some(volta) = self.voltas.get(&0) {
            text.push_str(volta);
            text.push(' ');
        }
        text
    }

    /// What follows bar `position`, up to the next bar's music.
    fn after(&self, position: usize) -> String {
        let measure = &self.timeline[position];
        let style = measure.barline_right.as_ref().map(|barline| barline.style);
        let close = measure
            .navigation
            .iter()
            .find(|event| event.kind == JumpKind::RepeatClose);
        let last = position + 1 == self.timeline.len();
        let heavy_start = self.timeline.get(position + 1).is_some_and(|next| {
            next.barline_left
                .as_ref()
                .is_some_and(|barline| barline.style == BarlineStyle::HeavyLight)
        });
        let mut text = if let Some(close) = close {
            let passes = close.repeat_count.unwrap_or(2).max(2);
            format!("{}|", ":".repeat(usize::from(passes - 1)))
        } else if style == Some(BarlineStyle::LightHeavy) || last {
            "|]".to_string()
        } else if style == Some(BarlineStyle::LightLight) || self.ends.contains(&position) {
            // An ending reaches the next double bar.
            "||".to_string()
        } else if style == Some(BarlineStyle::Dotted) {
            ".|".to_string()
        } else if heavy_start {
            "[|".to_string()
        } else {
            "|".to_string()
        };
        if self.opens(position + 1) {
            if text == "|" {
                text = "|:".to_string();
            } else {
                text.push_str(" |:");
            }
        }
        if let Some(volta) = self.voltas.get(&(position + 1)) {
            text.push(' ');
            text.push_str(volta);
        }
        text
    }
}

/// The `w:` lines: one per verse under each line of music.
struct Verses<'a> {
    score: &'a LoadedScore,
    /// The track's lyric lines, in verse order.
    lines: Vec<usize>,
    /// Per verse: the last syllable written holds on.
    holding: Vec<bool>,
    /// Sung notes from the last one with a syllable on need no `w:`.
    remaining: usize,
}

impl<'a> Verses<'a> {
    fn new(score: &'a LoadedScore, timed: &[Timed<'_>]) -> Self {
        let mut lines: Vec<usize> = timed
            .iter()
            .flat_map(|item| &item.beat.lyrics)
            .map(|anchor| usize::from(anchor.lyric_line_id.0))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        lines.sort_by_key(|&id| {
            let number = score.score.lyric_lines.get(id).and_then(|line| line.number);
            (number.unwrap_or(u8::MAX), id)
        });
        let remaining = timed.iter().map(|item| item.beat.lyrics.len()).sum();
        Verses {
            score,
            holding: vec![false; lines.len()],
            lines,
            remaining,
        }
    }

    /// The verses of the notes `sung` of one line of music.
    fn write(&mut self, sung: &[&Beat], text: &mut String) {
        // The reader gives a `w:` the notes not sung yet: every line needs
        // one while syllables remain.
        if (self.remaining == 0 && !self.holding.contains(&true)) || sung.is_empty() {
            return;
        }
        let mut verses = Vec::with_capacity(self.lines.len());
        for (verse, &id) in self.lines.iter().enumerate() {
            let mut words = String::new();
            // The text's length up to its last syllable or hold.
            let mut used = 0;
            for beat in sung {
                let syllable = beat
                    .lyrics
                    .iter()
                    .find(|anchor| usize::from(anchor.lyric_line_id.0) == id)
                    .and_then(|anchor| {
                        self.remaining = self.remaining.saturating_sub(1);
                        self.score
                            .score
                            .lyric_lines
                            .get(id)?
                            .syllables
                            .get(usize::from(anchor.syllable_index))
                    });
                let written = syllable.map(|syllable| (escaped(&syllable.text), syllable));
                match written {
                    Some((mut word, syllable)) if !word.is_empty() => {
                        if syllable.hyphen {
                            word.push('-');
                        }
                        words.push_str(&word);
                        used = words.len();
                        self.holding[verse] = syllable.extend;
                    }
                    _ if self.holding[verse] => {
                        words.truncate(words.trim_end().len());
                        words.push('_');
                        used = words.len();
                    }
                    _ => words.push('*'),
                }
                // Syllables of one word are written together.
                if !words.ends_with('-') || words.ends_with("\\-") {
                    words.push(' ');
                }
            }
            words.truncate(used);
            verses.push(words);
        }
        // Verses past the last with words need no line.
        let kept = verses
            .iter()
            .rposition(|words| !words.is_empty())
            .map_or(1, |last| last + 1);
        for words in verses.iter().take(kept) {
            let words = if words.is_empty() { "*" } else { words };
            text.push_str(&format!("w: {words}\n"));
        }
    }
}

/// A syllable as `w:` takes it.
fn escaped(syllable: &str) -> String {
    clean(syllable.trim())
        .replace(['_', '*', '|'], "")
        .replace('-', "\\-")
        .replace([' ', '\t'], "~")
}
