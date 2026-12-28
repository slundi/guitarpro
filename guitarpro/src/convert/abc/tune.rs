//! One tune, from its `X:` line to its last: header, then each voice's lines.

use std::collections::{BTreeMap, HashMap};

use super::{
    AbcError, AbcTune, AbcWarning,
    body::{Body, VoiceBars, WHOLE},
    field_line, header,
    lexer::{self, Token},
    merge::{Merged, merge},
    voice::{self, MAX_VOICES, Voice},
};
use crate::model::optimized::{
    LoadedScore,
    beat::Voice as BeatVoice,
    global::{
        Instrument, InstrumentId, InstrumentKind, LyricLineId, LyricProjection, MeasureIndex,
        SCORE_FORMAT_VERSION, Score, StaffId, TrackId,
    },
    metadata::{Creator, Credit, Identification, KeySignature, Metadata, Mode, TimeSignature},
    track::{Clef, MeasureData, StaffDef, StaffDisplay, Track},
};

/// Tempo of a tune without a `Q:`.
const DEFAULT_TEMPO: f32 = 120.0;
/// MIDI's percussion channel, which no voice goes on.
const DRUMS: u8 = 9;

/// The header fields about the tune, up to `K:`.
#[derive(Default)]
struct About {
    number: String,
    titles: Vec<String>,
    composers: Vec<String>,
    transcriber: Option<String>,
    source: Option<String>,
    words: Vec<String>,
    /// Other fields, kept as `abc.<name>`.
    other: Vec<(String, String)>,
}

impl About {
    /// Takes a field about the tune; `false` for one about its music.
    fn take(&mut self, letter: char, value: &str) -> bool {
        let value = value.to_string();
        let mut keep = |name: &str, value| self.other.push((format!("abc.{name}"), value));
        match letter {
            'T' => self.titles.push(value),
            'C' => self.composers.push(value),
            'Z' => self.transcriber = Some(value),
            'S' => self.source = Some(value),
            'W' => self.words.push(value),
            'R' => keep("rhythm", value),
            'O' => keep("origin", value),
            'N' => keep("notes", value),
            'A' => keep("area", value),
            'B' => keep("book", value),
            'D' => keep("discography", value),
            'F' => keep("file", value),
            'H' => keep("history", value),
            _ => return false,
        }
        true
    }
}

/// What the header says of the music, which every voice starts from.
struct Start<'a> {
    time: Option<TimeSignature>,
    unit: Option<u32>,
    key: &'a str,
    key_line: usize,
    /// The header's other music fields: line, letter, value.
    fields: Vec<(usize, char, &'a str)>,
}

/// The voices of the tune, in the order they're named.
struct Voices<'a> {
    start: Start<'a>,
    voices: Vec<(Voice, Option<Body>)>,
    /// `%%MIDI program` before any voice.
    program: Option<u8>,
    /// The voice the lines go to.
    current: usize,
    /// Whether the current voice was named in the body.
    selected: bool,
    /// The header's warnings are kept once, not once a voice.
    header_warned: bool,
    warnings: Vec<AbcWarning>,
}

impl Voices<'_> {
    fn warn(&mut self, line: usize, message: impl Into<String>) {
        self.warnings.push(AbcWarning {
            line,
            column: 1,
            message: message.into(),
        });
    }

    /// The index of the voice `named`, added if new; `None` past
    /// [`MAX_VOICES`].
    fn declare(&mut self, line: usize, named: Voice) -> Option<usize> {
        if let Some(index) = self.voices.iter().position(|(v, _)| v.id == named.id) {
            self.voices[index].0.update(named);
            return Some(index);
        }
        if self.voices.len() >= MAX_VOICES {
            self.warn(line, "too many voices");
            return None;
        }
        self.voices.push((named, None));
        Some(self.voices.len() - 1)
    }

    /// Lines go to `named` from here.
    fn select(&mut self, line: usize, value: &str) {
        let named = voice::voice(value);
        if let Some(index) = self.declare(line, named) {
            self.current = index;
            self.selected = true;
            let (voice, body) = &mut self.voices[index];
            if let Some(body) = body {
                body.voice_octave = voice.octave.unwrap_or(0);
                if voice.clef.is_some() {
                    body.bar.clef = voice.clef;
                }
            }
        }
    }

    fn program(&mut self, program: u8) {
        match self.voices.get_mut(self.current) {
            Some((voice, _)) if self.selected => voice.program = Some(program),
            _ => self.program = Some(program),
        }
    }

    /// The current voice's body, started from the header.
    fn body(&mut self) -> Option<&mut Body> {
        if self.voices.is_empty() {
            self.voices.push((Voice::named("1"), None));
        }
        let start = &self.start;
        let (voice, body) = self.voices.get_mut(self.current)?;
        Some(body.get_or_insert_with(|| {
            let mut body = Body::new(start.time, start.unit);
            body.voice_octave = voice.octave.unwrap_or(0);
            for &(line, letter, value) in &start.fields {
                body.at(line, 1);
                body.field(letter, value);
            }
            body.at(start.key_line, 1);
            body.set_key(start.key);
            if self.header_warned {
                body.warnings.clear();
            }
            self.header_warned = true;
            body
        }))
    }

    /// A music line, which `[V:]` fields may share between voices.
    fn music(&mut self, line: usize, text: &str) {
        let mut tokens = Vec::new();
        for spanned in lexer::lex(text) {
            match &spanned.token {
                Token::Field('V', value) => {
                    if !tokens.is_empty()
                        && let Some(body) = self.body()
                    {
                        body.music(line, std::mem::take(&mut tokens));
                    }
                    self.select(line, value);
                }
                Token::Field('I', value) if voice::midi_program(value).is_some() => {
                    if let Some(program) = voice::midi_program(value) {
                        self.program(program);
                    }
                }
                _ => tokens.push(spanned),
            }
        }
        if !tokens.is_empty()
            && let Some(body) = self.body()
        {
            body.music(line, tokens);
        }
    }
}

/// Reads the tune whose lines these are, the first one its `X:`, each with
/// its number in the file.
pub(super) fn tune(lines: &[(usize, &str)]) -> Result<AbcTune, AbcError> {
    let mut lines = lines.iter().copied();
    let Some((mut last_line, number)) = lines.next() else {
        return Err(AbcError::NoTune);
    };

    let mut about = About {
        number: field_line(number).map_or_else(String::new, |f| f.1.to_string()),
        ..About::default()
    };
    // Music fields of the header are read by each voice.
    let mut fields = Vec::new();
    let mut declared: Vec<Voice> = Vec::new();
    let mut program = None;
    let mut key = None;
    for (number, line) in lines.by_ref() {
        last_line = number;
        if line.trim().is_empty() {
            break;
        }
        let midi = line
            .strip_prefix("%%")
            .or_else(|| line.strip_prefix("I:"))
            .and_then(voice::midi_program);
        if let Some(midi) = midi {
            match declared.last_mut() {
                Some(voice) => voice.program = Some(midi),
                None => program = Some(midi),
            }
            continue;
        }
        match field_line(line) {
            Some(('K', value)) => {
                key = Some((number, value));
                break;
            }
            Some(('V', value)) => declared.push(voice::voice(value)),
            Some((letter, value)) => {
                if !about.take(letter, value) {
                    fields.push((number, letter, value));
                }
            }
            None if line.starts_with('%') => {}
            None => fields.push((number, '?', line)),
        }
    }
    let Some((key_line, key)) = key else {
        return Err(AbcError::MissingKey { line: last_line });
    };

    let mut header_warnings = Vec::new();
    let mut warn = |line, message: String| {
        header_warnings.push(AbcWarning {
            line,
            column: 1,
            message,
        });
    };
    let field = |wanted| {
        fields
            .iter()
            .rev()
            .find(|&&(_, letter, _)| letter == wanted)
            .map(|&(number, _, value)| (number, value))
    };
    let mut time = Some(TimeSignature {
        numerator: 4,
        denominator: 4,
    });
    if let Some((number, value)) = field('M') {
        match header::meter(value) {
            Some(meter) => time = meter,
            None => warn(number, format!("bad meter '{value}'")),
        }
    }
    let mut unit = None;
    if let Some((number, value)) = field('L') {
        unit = header::unit_length(value, WHOLE);
        if unit.is_none() {
            warn(number, format!("bad note length '{value}'"));
        }
    }
    let mut tempo = DEFAULT_TEMPO;
    if let Some((number, value)) = field('Q') {
        let unit = unit.unwrap_or_else(|| header::default_unit(time, WHOLE));
        match header::tempo(value, unit, WHOLE) {
            Some(found) => tempo = found.unwrap_or(tempo),
            None => warn(number, format!("bad tempo '{value}'")),
        }
    }
    // Read above, or not about the bars.
    fields.retain(|&(number, letter, value)| {
        match letter {
            'm' | 'U' => warn(number, format!("macros ('{letter}:') not supported")),
            '?' => warn(number, format!("unexpected line in the header: {value}")),
            'M' | 'L' | 'Q' | 'I' => {}
            _ => return true,
        }
        false
    });

    let parsed_key = header::key(key);
    let key_signature = parsed_key
        .signature
        .unwrap_or_else(|| KeySignature::from_fifths(0, Mode::Major));
    let clef = parsed_key.clef.unwrap_or(Clef::Treble);

    let mut voices = Voices {
        start: Start {
            time,
            unit,
            key,
            key_line,
            fields,
        },
        voices: Vec::new(),
        program,
        current: 0,
        selected: false,
        header_warned: false,
        warnings: header_warnings,
    };
    for voice in declared {
        voices.declare(key_line, voice);
    }

    for (number, line) in lines {
        // A blank line ends the tune.
        if line.trim().is_empty() {
            break;
        }
        if let Some(directive) = line.strip_prefix('%') {
            let program = directive.strip_prefix('%').and_then(voice::midi_program);
            if let Some(program) = program {
                voices.program(program);
            }
            continue;
        }
        match field_line(line) {
            Some(('V', value)) => voices.select(number, value),
            Some(('W', value)) => about.words.push(value.to_string()),
            Some(('I', value)) => {
                if let Some(program) = voice::midi_program(value) {
                    voices.program(program);
                }
            }
            Some((letter, value)) => {
                if let Some(body) = voices.body() {
                    body.at(number, 1);
                    body.field(letter, value);
                }
            }
            None => voices.music(number, line),
        }
    }

    Ok(assemble(about, voices, tempo, time, key_signature, clef))
}

fn instrument(name: &str, program: u8, channel: usize) -> Instrument {
    let channel = u8::try_from(channel % 15).unwrap_or(0);
    Instrument {
        name: name.to_string(),
        abbreviation: None,
        instrument_sound: None,
        midi_channel: channel + u8::from(channel >= DRUMS),
        midi_port: 0,
        midi_program: program,
        midi_bank: None,
        volume: None,
        pan: None,
        kind: InstrumentKind::Pitched,
        transpose: None,
        gp_strings: Vec::new(),
    }
}

fn assemble(
    about: About,
    mut voices: Voices<'_>,
    tempo: f32,
    time: Option<TimeSignature>,
    key: KeySignature,
    clef: Clef,
) -> AbcTune {
    // A tune without music still has its track.
    if voices.voices.iter().all(|(_, body)| body.is_none()) {
        voices.current = 0;
        voices.body();
    }
    let program = voices.program;
    let mut warnings = voices.warnings;
    let mut named = Vec::new();
    let mut parts: Vec<VoiceBars> = Vec::new();
    for (voice, body) in voices.voices {
        // A voice declared without a line of music is left out.
        if let Some(body) = body {
            parts.push(body.into_voice());
            named.push(voice);
        }
    }
    let single = named.len() == 1;
    let finished: Merged = merge(parts, tempo, time, key);
    warnings.extend(finished.warnings);
    warnings.sort_by_key(|warning| (warning.line, warning.column));

    let mut instruments = Vec::with_capacity(named.len());
    let mut staves = Vec::with_capacity(named.len());
    let mut tracks = Vec::with_capacity(named.len());
    for (index, (voice, bars)) in named.into_iter().zip(finished.voices).enumerate() {
        // At most `MAX_VOICES`.
        let number = u8::try_from(index).unwrap_or(u8::MAX);
        let track_id = TrackId(number);
        let measures: BTreeMap<MeasureIndex, MeasureData> = bars
            .into_iter()
            .enumerate()
            .map(|(position, (beats, clef))| {
                let measure_index = MeasureIndex(position as u16);
                let voices = HashMap::from([(0, BeatVoice { voice_id: 0, beats })]);
                let data = MeasureData {
                    measure_index,
                    track_id,
                    repeat: None,
                    voices,
                    // The first bar's clef is the staff's.
                    clef: clef.filter(|_| position > 0),
                    barline_right: None,
                    gp_line_break: 0,
                    gp_simile_mark: None,
                };
                (measure_index, data)
            })
            .collect();
        let name = voice.name.unwrap_or_else(|| {
            if single {
                "Melody".to_string()
            } else {
                format!("Voice {}", voice.id)
            }
        });
        instruments.push(instrument(
            &name,
            voice.program.or(program).unwrap_or(0),
            index,
        ));
        staves.push(StaffDef {
            clef: voice.clef.unwrap_or(clef),
            display: StaffDisplay::Notation,
        });
        tracks.push(Track {
            id: track_id,
            name,
            instrument: InstrumentId(number),
            staves: vec![StaffId(number)],
            measures,
            gp_diagrams: Vec::new(),
        });
    }

    let mut lyric_lines = Vec::new();
    let mut lyric_projections = Vec::new();
    for (voice, line) in finished.lyric_lines {
        let (Ok(id), Ok(track)) = (u8::try_from(lyric_lines.len()), u8::try_from(voice)) else {
            break;
        };
        lyric_projections.push(LyricProjection {
            lyric_line_id: LyricLineId(id),
            anchor_track: TrackId(track),
            display_track: TrackId(track),
        });
        lyric_lines.push(line);
    }

    let mut titles = about.titles.into_iter();
    let title = titles.next().unwrap_or_default();
    let credits = titles
        .map(|text| Credit {
            credit_type: Some("subtitle".to_string()),
            text,
            position_x: None,
            position_y: None,
            font_size: None,
            justify: None,
            valign: None,
            page: None,
        })
        .collect();
    let composer = (!about.composers.is_empty()).then(|| about.composers.join(", "));
    let mut creators = Vec::new();
    for (role, name) in [
        ("composer", composer.clone()),
        ("transcriber", about.transcriber),
    ] {
        if let Some(name) = name {
            creators.push(Creator {
                role: role.to_string(),
                name,
            });
        }
    }
    let mut miscellaneous = vec![("abc.x".to_string(), about.number)];
    miscellaneous.extend(about.other);
    if !about.words.is_empty() {
        miscellaneous.push(("abc.words".to_string(), about.words.join("\n")));
    }

    let score = Score {
        format_version: SCORE_FORMAT_VERSION,
        metadata: Metadata {
            work: None,
            movement_number: None,
            title,
            artist: None,
            album: None,
            composer,
            lyricist: None,
            year: None,
            copyright: None,
            identification: Some(Identification {
                creators,
                rights: None,
                encoding_software: None,
                encoding_date: None,
                source: about.source,
                miscellaneous,
            }),
            credits,
            master_tempo: tempo,
            time_signature: time.unwrap_or(TimeSignature {
                numerator: 4,
                denominator: 4,
            }),
            key_signature: key,
            chords: finished.chords,
            scale_hint: None,
        },
        instruments,
        staves,
        tracks,
        groups: Vec::new(),
        timeline: finished.timeline,
        lyric_lines,
        lyric_projections,
        defaults: None,
    };
    AbcTune {
        score: LoadedScore {
            score,
            layout: None,
        },
        warnings,
    }
}
