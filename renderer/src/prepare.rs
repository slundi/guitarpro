//! Model → what one staff shows: per bar, the clef, key and time in effect,
//! the barlines and the beats of the first voice, with the accidentals each
//! note shows already decided.

use std::collections::HashMap;

use guitarpro::model::optimized::beat::Beat;
use guitarpro::model::optimized::global::{InstrumentKind, Score};
use guitarpro::model::optimized::metadata::TimeSignature;
use guitarpro::model::optimized::note::{Note, NoteValue, Notehead, StemDirection};
use guitarpro::model::optimized::timeline::{BarlineStyle, JumpKind, MeasureDef};
use guitarpro::model::optimized::track::{Clef, MeasureData, MeasureRepeatKind, Track};

use crate::options::{RenderError, RenderOptions};

/// One staff, ready to lay out.
#[derive(Debug, PartialEq)]
pub(crate) struct StaffPlan {
    pub bars: Vec<PlannedBar>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct PlannedBar {
    /// The bar's 0-based index in the score.
    pub index: u16,
    /// The clef in effect, and whether it changes at this bar.
    pub clef: Clef,
    pub clef_changed: bool,
    /// The key signature in effect (sharps > 0, flats < 0), and whether it
    /// changes at this bar.
    pub key_fifths: i8,
    pub key_changed: bool,
    /// The time signature in effect, and whether it changes at this bar.
    pub time: TimeSignature,
    pub time_changed: bool,
    pub content: BarContent,
    pub repeat_open: bool,
    pub repeat_close: bool,
    pub right_barline: BarlineStyle,
    /// The score's last bar: a plain right barline becomes a final one.
    pub last: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) enum BarContent {
    Beats(Vec<PlannedBeat>),
    /// No notes: a whole-bar rest.
    Rest,
    /// A measure-repeat sign.
    Repeat(MeasureRepeatKind),
}

#[derive(Debug, PartialEq)]
pub(crate) struct PlannedBeat {
    pub value: NoteValue,
    pub dots: u8,
    /// Its notes from the lowest; empty for a rest.
    pub notes: Vec<PlannedNote>,
    pub stem: Option<StemDirection>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct PlannedNote {
    /// Diatonic number: octave × 7 + step (C4 = 28).
    pub line: i32,
    pub accidental: Option<ShownAccidental>,
    pub head: Notehead,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct ShownAccidental {
    /// −2 (double flat) … +2 (double sharp); 0 is a natural.
    pub alter: i8,
    pub parentheses: bool,
    pub brackets: bool,
}

const DEFAULT_TIME: TimeSignature = TimeSignature {
    numerator: 4,
    denominator: 4,
};

/// Steps sharpened by a key, in order (F C G D A E B), as step indices.
const SHARP_ORDER: [i32; 7] = [3, 0, 4, 1, 5, 2, 6];
/// Steps flattened by a key, in order (B E A D G C F).
const FLAT_ORDER: [i32; 7] = [6, 2, 5, 1, 4, 0, 3];

/// The alteration a key gives a step (0 = C … 6 = B).
pub(crate) fn key_alter(fifths: i8, step: i32) -> i8 {
    let count = usize::from(fifths.unsigned_abs()).min(7);
    if fifths > 0 && SHARP_ORDER[..count].contains(&step) {
        1
    } else if fifths < 0 && FLAT_ORDER[..count].contains(&step) {
        -1
    } else {
        0
    }
}

/// The plan for the track and bars in `options`.
pub(crate) fn plan_staff(score: &Score, options: &RenderOptions) -> Result<StaffPlan, RenderError> {
    let track = score
        .tracks
        .get(options.track)
        .ok_or(RenderError::NoTrack {
            index: options.track,
            count: score.tracks.len(),
        })?;
    let bar_total = score.timeline.len();
    let first = usize::from(options.first_bar);
    if first >= bar_total {
        return Err(RenderError::NoBar {
            first: options.first_bar,
            count: bar_total,
        });
    }
    let end = options.bar_count.map_or(bar_total, |count| {
        (first + usize::from(count)).min(bar_total)
    });

    let mut clef = staff_clef(score, track);
    let mut key_fifths = 0;
    let mut time = DEFAULT_TIME;
    let mut bars = Vec::with_capacity(end - first);
    for (position, measure) in score.timeline.iter().enumerate().take(end) {
        let data = track.measures.get(&measure.index);
        let clef_changed = data
            .and_then(|data| data.clef)
            .is_some_and(|new| std::mem::replace(&mut clef, new) != new);
        let key_changed = measure
            .key_signature
            .map(|key| key.fifths())
            .is_some_and(|new| std::mem::replace(&mut key_fifths, new) != new);
        let time_changed = measure
            .time_signature
            .is_some_and(|new| std::mem::replace(&mut time, new) != new);
        if position < first {
            continue;
        }
        bars.push(PlannedBar {
            index: measure.index.0,
            clef,
            clef_changed: clef_changed && position > first,
            key_fifths,
            key_changed: key_changed && position > first,
            time,
            time_changed: time_changed || position == first,
            content: bar_content(data, key_fifths),
            repeat_open: measure.has_navigation(JumpKind::RepeatOpen),
            repeat_close: measure.has_navigation(JumpKind::RepeatClose),
            right_barline: right_barline(measure, data),
            last: position + 1 == bar_total,
        });
    }
    Ok(StaffPlan { bars })
}

/// The clef of the track's first staff. A fretted instrument in a plain
/// treble or bass clef (as Guitar Pro files give) is shown the way its
/// music is written, an octave above its sound: a guitar's lowest string
/// is below C3, a bass guitar's below C2.
fn staff_clef(score: &Score, track: &Track) -> Clef {
    let clef = track
        .staves
        .first()
        .and_then(|staff| score.staves.get(usize::from(staff.0)))
        .map_or(Clef::Treble, |staff| staff.clef);
    let lowest_string = score
        .instruments
        .get(usize::from(track.instrument.0))
        .and_then(|instrument| match &instrument.kind {
            InstrumentKind::Stringed { tuning, .. } => {
                tuning.iter().map(|pitch| pitch.midi()).min()
            }
            _ => None,
        });
    match (clef, lowest_string) {
        (Clef::Tab, Some(lowest)) | (Clef::Treble | Clef::Bass, Some(lowest)) if lowest < 36 => {
            Clef::Bass8vb
        }
        (Clef::Tab, Some(lowest)) | (Clef::Treble, Some(lowest)) if lowest < 48 => Clef::Treble8vb,
        (Clef::Tab, _) => Clef::Treble,
        _ => clef,
    }
}

fn right_barline(measure: &MeasureDef, data: Option<&MeasureData>) -> BarlineStyle {
    data.and_then(|data| data.barline_right.as_ref())
        .or(measure.barline_right.as_ref())
        .map_or(BarlineStyle::Regular, |barline| barline.style)
}

/// The first voice's beats, with their accidentals.
fn bar_content(data: Option<&MeasureData>, key_fifths: i8) -> BarContent {
    let Some(data) = data else {
        return BarContent::Rest;
    };
    if let Some(repeat) = &data.repeat {
        return BarContent::Repeat(repeat.kind);
    }
    let Some(voice) = data
        .voices
        .iter()
        .filter(|(_, voice)| !voice.beats.is_empty())
        .min_by_key(|(voice_id, _)| **voice_id)
        .map(|(_, voice)| voice)
    else {
        return BarContent::Rest;
    };
    let beats: Vec<&Beat> = voice
        .beats
        .iter()
        .filter(|beat| !beat.gp_empty && !beat.is_grace_beat())
        .collect();
    if beats.iter().all(|beat| beat.is_staff_rest()) && beats.len() <= 1 {
        return BarContent::Rest;
    }

    let mut alters: HashMap<i32, i8> = HashMap::new();
    let planned = beats
        .iter()
        .map(|beat| plan_beat(beat, key_fifths, &mut alters))
        .collect();
    BarContent::Beats(planned)
}

fn plan_beat(beat: &Beat, key_fifths: i8, alters: &mut HashMap<i32, i8>) -> PlannedBeat {
    let mut notes: Vec<PlannedNote> = Vec::new();
    if !beat.is_staff_rest() {
        let mut pitched: Vec<&Note> = beat
            .notes
            .iter()
            .filter(|note| note.pitch.is_some())
            .collect();
        pitched.sort_by_key(|note| {
            note.pitch
                .map(|pitch| line_of(pitch.octave, pitch.step.index()))
        });
        for note in pitched {
            if let Some(planned) = plan_note(note, key_fifths, alters) {
                notes.push(planned);
            }
        }
    }
    PlannedBeat {
        value: beat.duration.base,
        dots: beat.duration.dots,
        stem: beat.notes.iter().find_map(|note| note.stem),
        notes,
    }
}

fn line_of(octave: u8, step: i32) -> i32 {
    i32::from(octave) * 7 + step
}

/// The note's line and the accidental it shows: one when the model asks
/// for it, else when its alteration differs from the key's or from an
/// earlier note on the same line in the bar. A note tied from the one
/// before shows none.
fn plan_note(note: &Note, key_fifths: i8, alters: &mut HashMap<i32, i8>) -> Option<PlannedNote> {
    let pitch = note.pitch?;
    let step = pitch.step.index();
    let line = line_of(pitch.octave, step);
    let current = alters
        .get(&line)
        .copied()
        .unwrap_or_else(|| key_alter(key_fifths, step));
    let tied_from = note.tie.is_some_and(|tie| tie.ends_tie());
    let accidental = match note.accidental {
        Some(display) => Some(ShownAccidental {
            alter: pitch.alter,
            parentheses: display.parentheses || display.cautionary,
            brackets: display.editorial,
        }),
        None if !tied_from && pitch.alter != current => Some(ShownAccidental {
            alter: pitch.alter,
            parentheses: false,
            brackets: false,
        }),
        None => None,
    };
    alters.insert(line, pitch.alter);
    Some(PlannedNote {
        line,
        accidental,
        head: note.notehead.unwrap_or(Notehead::Normal),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_alterations() {
        // G major: F♯ only.
        assert_eq!(key_alter(1, 3), 1);
        assert_eq!(key_alter(1, 0), 0);
        // E♭ major: B♭ E♭ A♭.
        assert_eq!(key_alter(-3, 6), -1);
        assert_eq!(key_alter(-3, 5), -1);
        assert_eq!(key_alter(-3, 1), 0);
        // C major, and out-of-range counts clamp to seven.
        assert_eq!(key_alter(0, 3), 0);
        assert_eq!(key_alter(9, 6), 1);
    }

    #[test]
    fn lines() {
        assert_eq!(line_of(4, 0), 28); // C4
        assert_eq!(line_of(5, 3), 38); // F5, the treble staff's top line
    }
}
