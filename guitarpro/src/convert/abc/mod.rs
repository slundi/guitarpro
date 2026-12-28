//! ABC notation (folk and trad tunes) → [`LoadedScore`].
//!
//! The reader is forgiving: what it can't read gives an [`AbcWarning`] and is
//! skipped. It reads the first tune of a file and its first voice
//! (`docs/Roadmap-abc.md`, phase 1).

mod body;
mod header;
mod lexer;

use std::collections::{BTreeMap, HashMap};

use crate::model::optimized::{
    LoadedScore,
    beat::Voice,
    global::{
        Instrument, InstrumentId, InstrumentKind, LyricLineId, LyricProjection, MeasureIndex,
        SCORE_FORMAT_VERSION, Score, StaffId, TrackId,
    },
    metadata::{Creator, Credit, Identification, KeySignature, Metadata, Mode, TimeSignature},
    track::{Clef, MeasureData, StaffDef, StaffDisplay, Track},
};
use body::{Body, WHOLE};

/// Tempo of a tune without a `Q:`.
const DEFAULT_TEMPO: f32 = 120.0;

/// Why a text holds no readable tune.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AbcError {
    #[error("no tune: no line starting with X:")]
    NoTune,
    #[error("line {line}: the tune's header ends without a K: field")]
    MissingKey { line: usize },
}

/// Something skipped or guessed while reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbcWarning {
    /// 1-based.
    pub line: usize,
    /// 1-based, in characters.
    pub column: usize,
    pub message: String,
}

impl std::fmt::Display for AbcWarning {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "line {}, column {}: {}",
            self.line, self.column, self.message
        )
    }
}

/// One tune of a file.
pub struct AbcTune {
    pub score: LoadedScore,
    pub warnings: Vec<AbcWarning>,
}

/// The header fields, up to `K:`.
#[derive(Default)]
struct Header {
    number: String,
    titles: Vec<String>,
    composers: Vec<String>,
    transcriber: Option<String>,
    source: Option<String>,
    words: Vec<String>,
    /// Other fields, kept as `abc.<name>`.
    other: Vec<(String, String)>,
}

impl Header {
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

/// A line holding a field: `T:Title`. A note before a repeat (`B:|`) isn't.
fn field_line(line: &str) -> Option<(char, &str)> {
    let mut chars = line.chars();
    let letter = chars.next()?;
    if !(letter.is_ascii_alphabetic() || letter == '+') || chars.next() != Some(':') {
        return None;
    }
    let value = chars.as_str();
    if value.starts_with(['|', ':']) {
        return None;
    }
    // A comment ends the value.
    let end = value
        .match_indices('%')
        .find(|&(at, _)| !value[..at].ends_with('\\'))
        .map_or(value.len(), |(at, _)| at);
    Some((letter, value[..end].trim()))
}

/// Reads `text`; the returned list holds the file's first tune.
pub fn abc_to_loaded_score(text: &str) -> Result<Vec<AbcTune>, AbcError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().enumerate().map(|(at, line)| (at + 1, line));
    let start = lines
        .by_ref()
        .find_map(|(number, line)| Some((number, field_line(line).filter(|f| f.0 == 'X')?.1)));
    let Some((mut last_line, number)) = start else {
        return Err(AbcError::NoTune);
    };

    let mut header = Header {
        number: number.to_string(),
        ..Header::default()
    };
    // Music fields of the header are read once the body exists.
    let mut music_fields = Vec::new();
    let mut key = None;
    for (number, line) in lines.by_ref() {
        last_line = number;
        if line.trim().is_empty() {
            break;
        }
        match field_line(line) {
            Some(('K', value)) => {
                key = Some((number, value));
                break;
            }
            Some((letter, value)) => {
                if !header.take(letter, value) {
                    music_fields.push((number, letter, value));
                }
            }
            None if line.starts_with('%') => {}
            None => music_fields.push((number, '?', line)),
        }
    }
    let Some((key_line, key)) = key else {
        return Err(AbcError::MissingKey { line: last_line });
    };

    let field = |wanted| {
        music_fields
            .iter()
            .rev()
            .find(|&&(_, letter, _)| letter == wanted)
            .map(|&(number, _, value)| (number, value))
    };
    let mut bad = Vec::new();
    let mut time = Some(TimeSignature {
        numerator: 4,
        denominator: 4,
    });
    if let Some((number, value)) = field('M') {
        match header::meter(value) {
            Some(meter) => time = meter,
            None => bad.push((number, format!("bad meter '{value}'"))),
        }
    }
    let mut unit = None;
    if let Some((number, value)) = field('L') {
        unit = header::unit_length(value, WHOLE);
        if unit.is_none() {
            bad.push((number, format!("bad note length '{value}'")));
        }
    }
    let mut body = Body::new(time, unit);
    for (number, message) in bad {
        body.at(number, 1);
        body.warn(message);
    }

    let mut tempo = DEFAULT_TEMPO;
    if let Some((number, value)) = field('Q') {
        let unit = unit.unwrap_or_else(|| header::default_unit(time, WHOLE));
        match header::tempo(value, unit, WHOLE) {
            Some(found) => tempo = found.unwrap_or(tempo),
            None => {
                body.at(number, 1);
                body.warn(format!("bad tempo '{value}'"));
            }
        }
    }

    // The first voice named is the one read.
    let mut voice: Option<String> = None;
    for &(number, letter, value) in &music_fields {
        body.at(number, 1);
        match letter {
            'M' | 'L' | 'Q' | 'V' | 'I' | 'm' | 'U' => {
                if matches!(letter, 'm' | 'U') {
                    body.warn(format!("macros ('{letter}:') not supported"));
                }
            }
            '?' => body.warn(format!("unexpected line in the header: {value}")),
            _ => body.field(letter, value),
        }
    }

    body.at(key_line, 1);
    body.set_key(key);
    let key_signature = header::key(key)
        .signature
        .unwrap_or_else(|| KeySignature::from_fifths(0, Mode::Major));
    let clef = header::key(key).clef.unwrap_or(Clef::Treble);

    let mut in_other_voice = false;
    let mut warned_voices = false;
    for (number, line) in lines.by_ref() {
        // A blank line ends the tune.
        if line.trim().is_empty() {
            break;
        }
        body.at(number, 1);
        if line.starts_with('%') {
            continue;
        }
        let field = field_line(line);
        let inline_voice = line
            .strip_prefix("[V:")
            .and_then(|rest| rest.split_once(']'));
        let named = match (field, inline_voice) {
            (Some(('V', value)), _) => Some((value, None)),
            (_, Some((value, rest))) => Some((value, Some(rest))),
            _ => None,
        };
        let mut music = line;
        if let Some((value, rest)) = named {
            let name = value.split_whitespace().next().unwrap_or_default();
            let first = voice.get_or_insert_with(|| name.to_string());
            in_other_voice = first != name;
            if in_other_voice && !warned_voices {
                body.warn("only the first voice is read");
                warned_voices = true;
            }
            match rest {
                Some(rest) => music = rest,
                None => continue,
            }
        }
        if in_other_voice {
            continue;
        }
        match field {
            Some(('X', _)) => break,
            Some((letter, value)) if named.is_none() => {
                if letter == 'W' {
                    header.words.push(value.to_string());
                } else {
                    body.field(letter, value);
                }
            }
            _ => body.music(number, lexer::lex(music)),
        }
    }

    let skipped = lines
        .filter(|(_, line)| field_line(line).is_some_and(|f| f.0 == 'X'))
        .count();
    if skipped > 0 {
        body.at(last_line, 1);
        body.warn(format!(
            "{skipped} more tune(s) in the file: only the first is read"
        ));
    }

    Ok(vec![assemble(
        header,
        body,
        tempo,
        time,
        key_signature,
        clef,
    )])
}

fn assemble(
    header: Header,
    body: Body,
    tempo: f32,
    time: Option<TimeSignature>,
    key: KeySignature,
    clef: Clef,
) -> AbcTune {
    let finished = body.finish(tempo, time, key);
    let time_signature = time.unwrap_or(TimeSignature {
        numerator: 4,
        denominator: 4,
    });

    let track_id = TrackId(0);
    let measures: BTreeMap<MeasureIndex, MeasureData> = finished
        .content
        .into_iter()
        .enumerate()
        .map(|(position, (beats, clef))| {
            let measure_index = MeasureIndex(position as u16);
            let voices = HashMap::from([(0, Voice { voice_id: 0, beats })]);
            let data = MeasureData {
                measure_index,
                track_id,
                repeat: None,
                voices,
                clef,
                barline_right: None,
                gp_line_break: 0,
                gp_simile_mark: None,
            };
            (measure_index, data)
        })
        .collect();

    let mut titles = header.titles.into_iter();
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
    let composer = (!header.composers.is_empty()).then(|| header.composers.join(", "));
    let mut creators = Vec::new();
    for (role, name) in [
        ("composer", composer.clone()),
        ("transcriber", header.transcriber),
    ] {
        if let Some(name) = name {
            creators.push(Creator {
                role: role.to_string(),
                name,
            });
        }
    }
    let mut miscellaneous = vec![("abc.x".to_string(), header.number)];
    miscellaneous.extend(header.other);
    if !header.words.is_empty() {
        miscellaneous.push(("abc.words".to_string(), header.words.join("\n")));
    }

    let lyric_projections = (0..finished.lyric_lines.len())
        .filter_map(|line| u8::try_from(line).ok())
        .map(|line| LyricProjection {
            lyric_line_id: LyricLineId(line),
            anchor_track: track_id,
            display_track: track_id,
        })
        .collect();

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
                source: header.source,
                miscellaneous,
            }),
            credits,
            master_tempo: tempo,
            time_signature,
            key_signature: key,
            chords: finished.chords,
            scale_hint: None,
        },
        instruments: vec![Instrument {
            name: "Melody".to_string(),
            abbreviation: None,
            instrument_sound: None,
            midi_channel: 0,
            midi_port: 0,
            midi_program: 0,
            midi_bank: None,
            volume: None,
            pan: None,
            kind: InstrumentKind::Pitched,
            transpose: None,
            gp_strings: Vec::new(),
        }],
        staves: vec![StaffDef {
            clef,
            display: StaffDisplay::Notation,
        }],
        tracks: vec![Track {
            id: track_id,
            name: "Melody".to_string(),
            instrument: InstrumentId(0),
            staves: vec![StaffId(0)],
            measures,
            gp_diagrams: Vec::new(),
        }],
        groups: Vec::new(),
        timeline: finished.timeline,
        lyric_lines: finished.lyric_lines,
        lyric_projections,
        defaults: None,
    };
    AbcTune {
        score: LoadedScore {
            score,
            layout: None,
        },
        warnings: finished.warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::optimized::{
        beat::{Beat, SlurKind},
        note::{Articulation, NoteValue, Ornament, TieType},
        timeline::JumpKind,
    };

    /// A tune in C, 4/4, eighths.
    fn tune(music: &str) -> AbcTune {
        let text = format!("X:1\nL:1/8\nM:4/4\nK:C\n{music}\n");
        abc_to_loaded_score(&text).expect("tune").remove(0)
    }

    fn beats(tune: &AbcTune) -> Vec<&Beat> {
        tune.score.score.tracks[0]
            .measures
            .values()
            .flat_map(|measure| &measure.voices[&0].beats)
            .collect()
    }

    fn midis(tune: &AbcTune) -> Vec<i32> {
        beats(tune)
            .iter()
            .flat_map(|beat| &beat.notes)
            .filter_map(|note| Some(note.pitch?.midi()))
            .collect()
    }

    fn ticks(tune: &AbcTune) -> Vec<u32> {
        beats(tune)
            .iter()
            .map(|beat| beat.duration.ticks(960))
            .collect()
    }

    fn messages(tune: &AbcTune) -> Vec<&str> {
        tune.warnings.iter().map(|w| w.message.as_str()).collect()
    }

    #[test]
    fn accidentals_hold_for_the_bar_in_every_octave() {
        let read = tune("^F F f =F F4|F8|");
        assert_eq!(midis(&read), [66, 66, 78, 65, 65, 65]);
    }

    #[test]
    fn a_tied_note_keeps_its_accidental_over_the_barline() {
        let read = tune("z6 ^c2-|c2 c6|");
        assert_eq!(midis(&read), [73, 73, 72]);
        let ties: Vec<_> = beats(&read)
            .iter()
            .flat_map(|b| &b.notes)
            .map(|n| n.tie)
            .collect();
        assert_eq!(ties, [Some(TieType::Start), Some(TieType::End), None]);
        assert_eq!(read.warnings, []);
    }

    #[test]
    fn a_tie_to_another_pitch_is_dropped() {
        let read = tune("c4-d4|");
        assert_eq!(beats(&read)[0].notes[0].tie, None);
        assert_eq!(messages(&read), ["tie to a different note"]);
    }

    #[test]
    fn broken_rhythm_and_long_notes() {
        assert_eq!(
            ticks(&tune("c>d e<f c>>d e4|")),
            [720, 240, 240, 720, 840, 120, 1920]
        );
        let read = tune("c5 d3|");
        assert_eq!(ticks(&read), [1920, 480, 1440]);
        let ties: Vec<_> = beats(&read).iter().map(|b| b.notes[0].tie).collect();
        assert_eq!(ties, [Some(TieType::Start), Some(TieType::End), None]);
    }

    #[test]
    fn tuplets() {
        let read = tune("(3cde c6|");
        assert_eq!(ticks(&read), [320, 320, 320, 2880]);
        assert_eq!(beats(&read)[0].tuplet_marks.len(), 1);
        assert_eq!(beats(&read)[2].tuplet_marks.len(), 1);
        assert_eq!(read.warnings, []);
    }

    #[test]
    fn chords_graces_slurs_and_decorations() {
        let read = tune("{/g}[CEG]4 !f!(.c HTd) {ab}z2|");
        let beats = beats(&read);
        assert_eq!(beats[0].notes.len(), 3);
        assert!(beats[0].grace_notes[0].slash);
        assert_eq!(beats[1].slur.map(|s| s.kind), Some(SlurKind::Start));
        assert_eq!(beats[1].notes[0].articulations, [Articulation::Staccato]);
        assert!(beats[1].dynamic.is_some());
        assert_eq!(beats[2].slur.map(|s| s.kind), Some(SlurKind::End));
        assert_eq!(beats[2].notes[0].ornaments, [Ornament::Trill]);
        assert!(beats[3].is_rest());
        assert_eq!(beats[3].grace_notes.len(), 2);
        assert_eq!(
            beats[3].grace_notes[0].duration.map(|d| d.base),
            Some(NoteValue::Sixteenth)
        );
        assert_eq!(read.warnings, []);
    }

    #[test]
    fn multi_bar_rests_markers_jumps_and_texts() {
        let read = tune("P:A\n!segno!\"^slow\"c8|Z2|\"Coda\"c8!D.S.!|]");
        let timeline = &read.score.score.timeline;
        assert_eq!(timeline.len(), 4);
        assert_eq!(
            timeline[0].marker.as_ref().map(|m| m.label.as_str()),
            Some("A")
        );
        assert!(timeline[0].has_navigation(JumpKind::Segno));
        assert!(timeline[3].has_navigation(JumpKind::DalSegno));
        assert_eq!(beats(&read)[0].staff_texts[0].text, "slow");
        assert_eq!(beats(&read)[3].staff_texts[0].text, "Coda");
        assert_eq!(read.warnings, []);
    }

    #[test]
    fn changes_of_key_meter_length_and_tempo() {
        let read = tune("c8|[K:D][M:2/4][L:1/4][Q:1/4=60]f c|");
        let second = &read.score.score.timeline[1];
        assert_eq!(second.tempo, Some(60.0));
        assert_eq!(second.time_signature.map(|t| t.numerator), Some(2));
        assert_eq!(second.key_signature.map(|k| k.fifths()), Some(2));
        assert_eq!(midis(&read), [72, 78, 73]);
    }

    #[test]
    fn verses_skips_and_bar_advance() {
        let read = tune("c d e f|g4 a4|\nw:one * two|three four\nw:un\\-o dos-tres");
        let lines = &read.score.score.lyric_lines;
        let words = |line: usize| -> Vec<&str> {
            lines[line]
                .syllables
                .iter()
                .map(|s| s.text.as_str())
                .collect()
        };
        assert_eq!(words(0), ["one", "two", "three", "four"]);
        assert_eq!(words(1), ["un-o", "dos", "tres"]);
        assert!(lines[1].syllables[1].hyphen);
        let beats = beats(&read);
        assert_eq!(beats[0].lyrics.len(), 2);
        assert_eq!(beats[4].lyrics[0].syllable_index, 2);
        assert_eq!(read.warnings, []);
        let extra = tune("c8|\nw:too many words");
        assert_eq!(messages(&extra), ["more syllables than notes"]);
    }

    #[test]
    fn short_and_long_bars_in_the_middle_warn() {
        let read = tune("c8|c4|c8|c8 c2|c8|");
        assert_eq!(
            messages(&read),
            [
                "bar 2 is shorter than the meter",
                "bar 4 is longer than the meter"
            ]
        );
        assert_eq!(read.warnings[0].line, 5);
        assert!(read.warnings[0].to_string().starts_with("line 5, column 1"));
    }

    #[test]
    fn only_the_first_tune_and_voice_are_read() {
        let text = "%abc-2.1\nX:1\nT:First\nZ:me\nW:a verse\nK:C\nV:1\nc8|\nV:2\nC8|\n[V:1]d8|\n\nX:2\nK:C\n";
        let read = abc_to_loaded_score(text).expect("tune").remove(0);
        assert_eq!(midis(&read), [72, 74]);
        assert_eq!(
            messages(&read),
            [
                "only the first voice is read",
                "1 more tune(s) in the file: only the first is read"
            ]
        );
        let identification = read
            .score
            .score
            .metadata
            .identification
            .expect("identification");
        assert!(
            identification
                .miscellaneous
                .contains(&("abc.words".into(), "a verse".into()))
        );
        assert_eq!(identification.creators[0].role, "transcriber");
    }

    #[test]
    fn a_note_before_a_repeat_is_not_a_field() {
        assert_eq!(field_line("B:|"), None);
        assert_eq!(field_line("T: A % comment"), Some(('T', "A")));
    }

    #[test]
    fn errors() {
        assert_eq!(abc_to_loaded_score("T:x").err(), Some(AbcError::NoTune));
        assert_eq!(
            abc_to_loaded_score("X:1\n\nK:C").err(),
            Some(AbcError::MissingKey { line: 2 })
        );
    }
}
