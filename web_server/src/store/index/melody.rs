//! Searching by notes: each track's melody line (its top note per beat) is
//! kept as text, one letter per note, so a search is a SQL `instr`.
//!
//! - `pitches`: the pitch class of each note (`a` = C … `l` = B).
//! - `intervals`: the semitones up from the note before (mod 12, same
//!   letters), [`SEPARATOR`] for a voice's first note — the same melody in
//!   any key reads the same.
//!
//! Both texts have one character per note, and every voice ends with a
//! [`SEPARATOR`], so a position in either is the same note and a match
//! never spans two voices. `bar_marks` tells each note's bar.

use thiserror::Error;

/// Ends a voice in both texts; never in a pattern.
pub const SEPARATOR: char = '|';
/// Fewer notes would match nearly every track.
pub const MIN_PATTERN_NOTES: usize = 2;
pub const MAX_PATTERN_NOTES: usize = 32;
/// Typed notes searched for their longest shared run (not as a whole) can
/// be many more.
pub const MAX_RUN_PATTERN_NOTES: usize = 256;
/// Bytes of one [`BarMark`] in the stored blob.
const BAR_MARK_BYTES: usize = 6;

/// The letter of a pitch class or an interval (0–11).
pub(crate) fn letter(semitones: u8) -> char {
    char::from(b'a' + semitones % 12)
}

/// From this note on (until the next mark), notes are in bar `bar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarMark {
    /// Position of the note in the texts.
    pub offset: u32,
    /// 0-based measure index.
    pub bar: u16,
}

/// A track's melody as indexed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Melody {
    pub pitches: String,
    pub intervals: String,
    /// In offset order.
    pub bar_marks: Vec<BarMark>,
}

/// Builds a [`Melody`] one voice at a time.
#[derive(Debug, Default)]
pub struct MelodyBuilder {
    melody: Melody,
    /// The previous note's pitch class, in the current voice.
    previous: Option<u8>,
    last_bar: Option<u16>,
}

impl MelodyBuilder {
    /// Add a note (MIDI pitch) of the current voice, in bar `bar` (0-based).
    pub fn push(&mut self, midi: i32, bar: u16) {
        let pitch_class = u8::try_from(midi.rem_euclid(12)).unwrap_or(0);
        if self.last_bar != Some(bar) {
            let offset = u32::try_from(self.melody.pitches.len()).unwrap_or(u32::MAX);
            self.melody.bar_marks.push(BarMark { offset, bar });
            self.last_bar = Some(bar);
        }
        self.melody.pitches.push(letter(pitch_class));
        self.melody.intervals.push(match self.previous {
            Some(previous) => letter(pitch_class + 12 - previous),
            None => SEPARATOR,
        });
        self.previous = Some(pitch_class);
    }

    /// End the current voice (nothing when it had no note).
    pub fn end_voice(&mut self) {
        if self.previous.take().is_some() {
            self.melody.pitches.push(SEPARATOR);
            self.melody.intervals.push(SEPARATOR);
        }
    }

    /// The melody; `None` when no note was added.
    pub fn finish(mut self) -> Option<Melody> {
        self.end_voice();
        (!self.melody.pitches.is_empty()).then_some(self.melody)
    }
}

/// The bar marks as stored: little-endian `u32` offset + `u16` bar each.
pub fn bar_marks_to_blob(marks: &[BarMark]) -> Vec<u8> {
    let mut blob = Vec::with_capacity(marks.len() * BAR_MARK_BYTES);
    for mark in marks {
        blob.extend_from_slice(&mark.offset.to_le_bytes());
        blob.extend_from_slice(&mark.bar.to_le_bytes());
    }
    blob
}

/// The bar marks of a stored blob (a trailing partial mark is dropped).
pub fn bar_marks_from_blob(blob: &[u8]) -> Vec<BarMark> {
    blob.chunks_exact(BAR_MARK_BYTES)
        .map(|chunk| BarMark {
            offset: u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]),
            bar: u16::from_le_bytes([chunk[4], chunk[5]]),
        })
        .collect()
}

/// The bar of the note at `offset`.
pub fn bar_at(marks: &[BarMark], offset: usize) -> Option<u16> {
    let offset = u32::try_from(offset).ok()?;
    let after = marks.partition_point(|mark| mark.offset <= offset);
    after.checked_sub(1).map(|index| marks[index].bar)
}

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum NotesError {
    #[error("'{0}' isn't a note: use A to G, with # or b (C E G, F# A C#, Bb D F)")]
    Unknown(char),
    #[error("an accidental must follow a note")]
    StrayAccidental,
    #[error("at least {MIN_PATTERN_NOTES} notes are needed")]
    TooFew,
    #[error("at most {0} notes")]
    TooMany(usize),
}

/// Semitones of a note letter above C.
fn step_semitones(letter: char) -> Option<i32> {
    Some(match letter.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    })
}

/// The pitch classes (0 = C … 11 = B) of typed notes: letters A–G in either
/// case, each followed by any `#`/`♯` (sharp) or `b`/`♭` (flat); spaces,
/// commas and dashes between them are ignored. A lowercase `b` right after
/// a note is a flat, so `Bb` is B flat and `AB` is A then B.
pub fn parse_notes(text: &str) -> Result<Vec<u8>, NotesError> {
    parse_notes_up_to(text, MAX_PATTERN_NOTES)
}

/// [`parse_notes`] with at most `max` notes.
pub fn parse_notes_up_to(text: &str, max: usize) -> Result<Vec<u8>, NotesError> {
    let mut notes: Vec<i32> = Vec::new();
    // Right after a note or its accidental, with nothing in between.
    let mut after_note = false;
    for symbol in text.chars() {
        let alteration = match symbol {
            '#' | '♯' => Some(1),
            '♭' => Some(-1),
            'b' if after_note => Some(-1),
            _ => None,
        };
        if let Some(alteration) = alteration {
            match notes.last_mut() {
                Some(last) if after_note => *last += alteration,
                _ => return Err(NotesError::StrayAccidental),
            }
            continue;
        }
        if symbol.is_whitespace() || matches!(symbol, ',' | '-') {
            after_note = false;
            continue;
        }
        match step_semitones(symbol) {
            Some(semitones) => notes.push(semitones),
            None => return Err(NotesError::Unknown(symbol)),
        }
        after_note = true;
    }
    if notes.len() < MIN_PATTERN_NOTES {
        return Err(NotesError::TooFew);
    }
    if notes.len() > max {
        return Err(NotesError::TooMany(max));
    }
    Ok(notes
        .into_iter()
        .map(|note| u8::try_from(note.rem_euclid(12)).unwrap_or(0))
        .collect())
}

/// A parsed note search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotePattern {
    /// Matches the interval pattern, whatever the starting note.
    pub any_key: bool,
    /// What to find in the stored text.
    pub needle: String,
}

impl NotePattern {
    pub fn parse(text: &str, any_key: bool) -> Result<Self, NotesError> {
        let notes = parse_notes(text)?;
        let needle = if any_key {
            notes
                .windows(2)
                .map(|pair| letter(pair[1] + 12 - pair[0]))
                .collect()
        } else {
            notes.iter().map(|note| letter(*note)).collect()
        };
        Ok(Self { any_key, needle })
    }

    /// The `tracks` column the needle is searched in.
    pub fn column(&self) -> &'static str {
        if self.any_key {
            "melody_intervals"
        } else {
            "melody_pitches"
        }
    }

    /// The bars (0-based) of the first match in `text` (this pattern's
    /// column): where its first and last notes are; `None` without one.
    pub fn first_bars(&self, text: &str, marks: &[BarMark]) -> Option<(u16, u16)> {
        let found = text.find(&self.needle)?;
        // An interval match starts at the note before the first interval.
        let (first_note, notes) = if self.any_key {
            (found.checked_sub(1)?, self.needle.len() + 1)
        } else {
            (found, self.needle.len())
        };
        Some((
            bar_at(marks, first_note)?,
            bar_at(marks, first_note + notes - 1)?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C4: i32 = 60;

    /// C E G in bar 0, C (octave up) G in bar 1; then a second voice D F.
    fn sample() -> Melody {
        let mut builder = MelodyBuilder::default();
        builder.push(C4, 0);
        builder.push(C4 + 4, 0);
        builder.push(C4 + 7, 0);
        builder.push(C4 + 12, 1);
        builder.push(C4 + 7, 1);
        builder.end_voice();
        builder.push(C4 + 2, 0);
        builder.push(C4 + 5, 3);
        builder.finish().expect("notes")
    }

    #[test]
    fn a_melody_has_one_letter_per_note_and_ends_each_voice() {
        let melody = sample();
        assert_eq!(melody.pitches, "aehah|cf|");
        // C→E +4 = e, E→G +3 = d, G→C +5 = f, C→G +7 = h; D→F +3 = d.
        assert_eq!(melody.intervals, "|edfh||d|");
        assert_eq!(melody.pitches.len(), melody.intervals.len());
        assert_eq!(
            melody.bar_marks,
            [
                BarMark { offset: 0, bar: 0 },
                BarMark { offset: 3, bar: 1 },
                BarMark { offset: 6, bar: 0 },
                BarMark { offset: 7, bar: 3 },
            ]
        );
    }

    #[test]
    fn an_empty_builder_gives_nothing() {
        let mut builder = MelodyBuilder::default();
        builder.end_voice();
        assert_eq!(builder.finish(), None);
    }

    #[test]
    fn negative_and_high_pitches_fold_into_a_pitch_class() {
        let mut builder = MelodyBuilder::default();
        builder.push(-1, 0);
        builder.push(127, 0);
        let melody = builder.finish().expect("notes");
        assert_eq!(melody.pitches, "lh|");
    }

    #[test]
    fn bar_marks_round_trip_through_a_blob() {
        let marks = sample().bar_marks;
        let blob = bar_marks_to_blob(&marks);
        assert_eq!(blob.len(), marks.len() * BAR_MARK_BYTES);
        assert_eq!(bar_marks_from_blob(&blob), marks);
        // A truncated blob drops the partial mark.
        assert_eq!(bar_marks_from_blob(&blob[..blob.len() - 1]).len(), 3);
    }

    #[test]
    fn a_note_takes_the_bar_of_the_last_mark_before_it() {
        let marks = sample().bar_marks;
        assert_eq!(bar_at(&marks, 0), Some(0));
        assert_eq!(bar_at(&marks, 2), Some(0));
        assert_eq!(bar_at(&marks, 4), Some(1));
        assert_eq!(bar_at(&marks, 7), Some(3));
        assert_eq!(bar_at(&[], 0), None);
        let late = [BarMark { offset: 2, bar: 5 }];
        assert_eq!(bar_at(&late, 1), None);
    }

    #[test]
    fn notes_parse_into_pitch_classes() {
        assert_eq!(parse_notes("CEG"), Ok(vec![0, 4, 7]));
        assert_eq!(parse_notes("c e g"), Ok(vec![0, 4, 7]));
        assert_eq!(parse_notes("F# A C#"), Ok(vec![6, 9, 1]));
        assert_eq!(parse_notes("Bb, D-F"), Ok(vec![10, 2, 5]));
        assert_eq!(parse_notes("B♭ E♭ G♯"), Ok(vec![10, 3, 8]));
        // Lowercase b after a note is a flat; uppercase B is a note.
        assert_eq!(parse_notes("AB"), Ok(vec![9, 11]));
        assert_eq!(parse_notes("ab c"), Ok(vec![8, 0]));
        assert_eq!(parse_notes("bb c"), Ok(vec![10, 0]));
        assert_eq!(
            parse_notes("c a b"),
            Ok(vec![0, 9, 11]),
            "a space ends a note"
        );
        // Wrapping around the octave.
        assert_eq!(parse_notes("Cb B#"), Ok(vec![11, 0]));
        assert_eq!(parse_notes("C##D"), Ok(vec![2, 2]));
    }

    #[test]
    fn bad_notes_say_why() {
        assert_eq!(parse_notes("CXG"), Err(NotesError::Unknown('X')));
        assert_eq!(parse_notes("# C E"), Err(NotesError::StrayAccidental));
        assert_eq!(parse_notes("C # E"), Err(NotesError::StrayAccidental));
        assert_eq!(parse_notes("C"), Err(NotesError::TooFew));
        assert_eq!(parse_notes("  "), Err(NotesError::TooFew));
        assert_eq!(parse_notes(&"C".repeat(33)), Err(NotesError::TooMany(32)));
        assert!(parse_notes(&"C".repeat(32)).is_ok());
        assert!(NotesError::Unknown('X').to_string().contains("'X'"));
    }

    #[test]
    fn a_pattern_searches_pitches_or_intervals() -> Result<(), NotesError> {
        let exact = NotePattern::parse("C E G", false)?;
        assert_eq!(exact.needle, "aeh");
        assert_eq!(exact.column(), "melody_pitches");
        let any_key = NotePattern::parse("D F# A", true)?;
        assert_eq!(any_key.needle, "ed");
        assert_eq!(any_key.column(), "melody_intervals");
        // Down a semitone is up eleven.
        assert_eq!(NotePattern::parse("C B", true)?.needle, "l");
        Ok(())
    }

    #[test]
    fn the_first_match_gives_its_bar() -> Result<(), NotesError> {
        let melody = sample();
        let bar = |text: &str, any_key: bool| -> Result<Option<u16>, NotesError> {
            let pattern = NotePattern::parse(text, any_key)?;
            let haystack = if any_key {
                &melody.intervals
            } else {
                &melody.pitches
            };
            Ok(pattern
                .first_bars(haystack, &melody.bar_marks)
                .map(|(first, _)| first))
        };
        assert_eq!(bar("CEG", false)?, Some(0));
        assert_eq!(bar("GCG", false)?, Some(0));
        assert_eq!(bar("C G", false)?, Some(1));
        // The same shape a tone up: found by intervals only.
        assert_eq!(bar("D F# A", false)?, None);
        assert_eq!(bar("D F# A", true)?, Some(0));
        assert_eq!(bar("E G C", true)?, Some(0), "E→G→C is +3 +5, from bar 0");
        // Never across voices: G (voice 1 end) then D (voice 2 start).
        assert_eq!(bar("G D", false)?, None);
        assert_eq!(bar("D F", false)?, Some(0));
        // Voice 2's D→F (+3) — but voice 1's E→G comes first.
        assert_eq!(bar("D F", true)?, Some(0));
        assert_eq!(bar("C D", true)?, None, "+2 is nowhere");
        Ok(())
    }

    #[test]
    fn a_match_gives_the_bars_of_its_first_and_last_notes() -> Result<(), NotesError> {
        let melody = sample();
        let pitches = NotePattern::parse("G C G", false)?;
        assert_eq!(
            pitches.first_bars(&melody.pitches, &melody.bar_marks),
            Some((0, 1))
        );
        let intervals = NotePattern::parse("E G C", true)?;
        assert_eq!(
            intervals.first_bars(&melody.intervals, &melody.bar_marks),
            Some((0, 1))
        );
        let one_bar = NotePattern::parse("C E", false)?;
        assert_eq!(
            one_bar.first_bars(&melody.pitches, &melody.bar_marks),
            Some((0, 0))
        );
        Ok(())
    }

    #[test]
    fn a_longer_limit_takes_more_notes() {
        let many = "C ".repeat(100);
        assert_eq!(parse_notes(&many), Err(NotesError::TooMany(32)));
        assert_eq!(
            parse_notes_up_to(&many, MAX_RUN_PATTERN_NOTES).map(|notes| notes.len()),
            Ok(100)
        );
        assert_eq!(NotesError::TooMany(256).to_string(), "at most 256 notes");
    }
}
