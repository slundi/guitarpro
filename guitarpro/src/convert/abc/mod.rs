//! ABC notation (folk and trad tunes) to and from [`LoadedScore`].
//!
//! The reader is forgiving: what it can't read gives an [`AbcWarning`] and is
//! skipped. A file holds one tune per `X:`; a tune's voices (`V:`) become
//! its tracks. ABC has no tab: tracks are pitched, on a standard staff
//! (`docs/Roadmap-abc.md`).

mod body;
mod header;
mod legacy;
mod lexer;
mod merge;
mod tune;
mod voice;
mod writer;

use std::borrow::Cow;

use crate::model::optimized::LoadedScore;

pub use legacy::to_legacy_song;
pub use writer::{AbcOptions, loaded_score_to_abc};

/// Why a text holds no readable tune.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AbcError {
    #[error("no tune: no line starting with X:")]
    NoTune,
    #[error("line {line}: the tune's header ends without a K: field")]
    MissingKey { line: usize },
    #[error("no tune number {number}: the file holds {count}")]
    NoSuchTune { number: usize, count: usize },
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

/// Whether these bytes look like an ABC file: its first line that isn't
/// blank or a comment is an `X:`.
pub fn is_abc(data: &[u8]) -> bool {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    data.split(|&byte| byte == b'\n')
        .map(<[u8]>::trim_ascii)
        .find(|line| !line.is_empty() && !line.starts_with(b"%"))
        .is_some_and(|line| line.starts_with(b"X:"))
}

/// A file's text: UTF-8, or Latin-1 (as old collections are) with a warning.
pub fn decode(data: &[u8]) -> (Cow<'_, str>, Option<AbcWarning>) {
    match std::str::from_utf8(data) {
        Ok(text) => (Cow::Borrowed(text), None),
        Err(error) => {
            let good = &data[..error.valid_up_to()];
            let warning = AbcWarning {
                line: 1 + good.iter().filter(|&&byte| byte == b'\n').count(),
                column: 1,
                message: "not UTF-8: read as Latin-1".to_string(),
            };
            // Latin-1's bytes are the first 256 code points.
            let text = data.iter().map(|&byte| char::from(byte)).collect();
            (Cow::Owned(text), Some(warning))
        }
    }
}

/// The lines of each tune, with their numbers in the file.
fn tunes(text: &str) -> Vec<Vec<(usize, &str)>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut found: Vec<Vec<(usize, &str)>> = Vec::new();
    for (at, line) in text.lines().enumerate() {
        if field_line(line).is_some_and(|field| field.0 == 'X') {
            found.push(Vec::new());
        }
        // Lines before the first tune are the file's header.
        if let Some(tune) = found.last_mut() {
            tune.push((at + 1, line));
        }
    }
    found
}

/// One tune's place in a file, told apart without reading its music.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbcHead {
    /// The `X:` value, as written.
    pub number: String,
    /// The first `T:`, `""` without one.
    pub title: String,
    /// The tune's own lines: what reads as this tune alone.
    pub text: String,
}

/// Every tune of a file's bytes (see [`decode`]), in its order.
pub fn abc_tunes(data: &[u8]) -> Vec<AbcHead> {
    let (text, _) = decode(data);
    tunes(&text)
        .into_iter()
        .map(|lines| {
            let value = |wanted: char| {
                lines
                    .iter()
                    .filter_map(|(_, line)| field_line(line))
                    .find(|&(letter, _)| letter == wanted)
                    .map_or_else(String::new, |(_, value)| value.to_string())
            };
            let mut text = lines
                .iter()
                .map(|(_, line)| *line)
                .collect::<Vec<_>>()
                .join("\n");
            text.push('\n');
            AbcHead {
                number: value('X'),
                title: value('T'),
                text,
            }
        })
        .collect()
}

/// How many tunes `text` holds.
pub fn tune_count(text: &str) -> usize {
    tunes(text).len()
}

/// Reads the tune at `index` (0 the first) of `text`.
pub fn abc_tune(text: &str, index: usize) -> Result<AbcTune, AbcError> {
    let found = tunes(text);
    match found.get(index) {
        Some(lines) => tune::tune(lines),
        None if found.is_empty() => Err(AbcError::NoTune),
        None => Err(AbcError::NoSuchTune {
            number: index + 1,
            count: found.len(),
        }),
    }
}

/// Reads the tune at `index` of a file's bytes (see [`decode`]).
pub fn read_abc_tune(data: &[u8], index: usize) -> Result<AbcTune, AbcError> {
    let (text, warning) = decode(data);
    let mut tune = abc_tune(&text, index)?;
    tune.warnings.splice(0..0, warning);
    Ok(tune)
}

/// Reads every tune of `text`. A tune that can't be read is left out, with a
/// warning on the first one read; the error of the first when none can.
pub fn abc_to_loaded_score(text: &str) -> Result<Vec<AbcTune>, AbcError> {
    let mut read = Vec::new();
    let mut failed = Vec::new();
    for lines in tunes(text) {
        match tune::tune(&lines) {
            Ok(tune) => read.push(tune),
            Err(error) => failed.push((lines.first().map_or(1, |line| line.0), error)),
        }
    }
    match read.first_mut() {
        Some(first) => {
            first
                .warnings
                .extend(failed.into_iter().map(|(line, error)| AbcWarning {
                    line,
                    column: 1,
                    message: format!("tune left out: {error}"),
                }));
            Ok(read)
        }
        None => Err(failed
            .into_iter()
            .next()
            .map_or(AbcError::NoTune, |(_, error)| error)),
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
    fn voices_become_tracks() {
        let text = "X:1\nM:4/4\nL:1/8\nV:1 name=\"Flute\"\n%%MIDI program 73\nV:2 clef=bass octave=-1\nK:C\n\
                    V:1\n|:c8|\nw:la\nV:2\n%%MIDI program 42\n|:C8|C8:|\nw:lo\n[V:1]d8:|[V:2]\n";
        let read = abc_to_loaded_score(text).expect("tune").remove(0);
        let score = &read.score.score;
        let names: Vec<&str> = score.tracks.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Flute", "Voice 2"]);
        let programs: Vec<u8> = score.instruments.iter().map(|i| i.midi_program).collect();
        assert_eq!(programs, [73, 42]);
        assert_eq!(
            score.staves[1].clef,
            crate::model::optimized::track::Clef::Bass
        );
        assert_eq!(score.timeline.len(), 2);
        assert!(score.timeline[1].has_navigation(JumpKind::RepeatClose));
        let pitches = |track: usize| -> Vec<i32> {
            score.tracks[track]
                .measures
                .values()
                .flat_map(|data| &data.voices[&0].beats)
                .flat_map(|beat| &beat.notes)
                .filter_map(|note| Some(note.pitch?.midi()))
                .collect()
        };
        assert_eq!(pitches(0), [72, 74]);
        assert_eq!(pitches(1), [48, 48]);
        assert_eq!(score.lyric_lines.len(), 2);
        assert_eq!(score.lyric_projections[1].anchor_track.0, 1);
        assert_eq!(read.warnings, []);
    }

    #[test]
    fn a_voice_stopping_early_rests_and_an_unused_one_is_left_out() {
        let read = abc_to_loaded_score("X:1\nL:1/8\nV:1\nV:2\nV:3\nK:C\nV:1\nc8|c8|\nV:2\nC8|\n")
            .expect("tune")
            .remove(0);
        let tracks = &read.score.score.tracks;
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[1].measures.len(), 2);
        let second = &tracks[1].measures[&crate::model::optimized::global::MeasureIndex(1)];
        assert!(second.voices[&0].beats[0].is_rest());
    }

    #[test]
    fn several_tunes() {
        let text = "%abc-2.1\n\nX:1\nT:First\nK:C\nc8|\n\nfree text\n\nX:2\nT:Cut off\n\nX:3\nT:Third\nZ:me\nW:a verse\nK:C\nd8|\n";
        assert_eq!(tune_count(text), 3);
        let all = abc_to_loaded_score(text).expect("tunes");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].warnings[0].line, 10);
        let third = abc_tune(text, 2).expect("third");
        assert_eq!(third.score.score.metadata.title, "Third");
        let identification = third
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
        assert_eq!(
            abc_tune(text, 3).err(),
            Some(AbcError::NoSuchTune {
                number: 4,
                count: 3
            })
        );
        assert_eq!(
            abc_tune(text, 1).err(),
            Some(AbcError::MissingKey { line: 12 })
        );
    }

    #[test]
    fn detection_and_latin_1() {
        assert!(is_abc(b"\xEF\xBB\xBF% a comment\r\n\r\nX:1\r\n"));
        assert!(!is_abc(b"<?xml version=\"1.0\"?>"));
        assert!(!is_abc(b""));
        let read = read_abc_tune(b"X:1\nT:Caf\xE9\nK:C\nc8|\n", 0).expect("tune");
        assert_eq!(read.score.score.metadata.title, "Caf\u{e9}");
        assert_eq!(read.warnings[0].line, 2);
        assert_eq!(read.warnings.len(), 1);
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
