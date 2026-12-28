//! How a track's staves are shown: standard staff or tab, in which clef,
//! and which end its strings are numbered from.

use crate::model::optimized::global::{InstrumentKind, Score};
use crate::model::optimized::track::{Clef, StaffDisplay, Track};

/// The clef of the track's first standard staff, else of its first staff.
pub fn staff_clef(score: &Score, track: &Track) -> Clef {
    let defs: Vec<_> = track
        .staves
        .iter()
        .filter_map(|staff| score.staves.get(usize::from(staff.0)))
        .collect();
    defs.iter()
        .find(|staff| staff.display != StaffDisplay::Tab && staff.clef != Clef::Tab)
        .or(defs.first())
        .map_or(Clef::Treble, |staff| staff.clef)
}

/// The MIDI pitch of a fretted instrument's lowest string.
fn lowest_string(score: &Score, track: &Track) -> Option<i32> {
    score
        .instruments
        .get(usize::from(track.instrument.0))
        .and_then(|instrument| match &instrument.kind {
            InstrumentKind::Stringed { tuning, .. } => {
                tuning.iter().map(|pitch| pitch.midi()).min()
            }
            _ => None,
        })
}

/// How a track's clefs are shown.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ClefRule {
    /// As the file gives them.
    AsGiven,
    /// With the track's own octave transposition (GP6–7: −1 for guitars
    /// and basses, written an octave above their sound).
    Octaves(i8),
    /// A fretted instrument in a plain clef, by its lowest string (see
    /// [`shown_clef`]).
    Fretted(i32),
}

impl ClefRule {
    pub fn apply(self, clef: Clef) -> Clef {
        match self {
            ClefRule::AsGiven => clef,
            ClefRule::Octaves(octaves) => with_octaves(clef, octaves),
            ClefRule::Fretted(lowest) => shown_clef(clef, Some(lowest)),
        }
    }
}

/// MIDI programs of guitars and basses.
const FRETTED_PROGRAMS: std::ops::RangeInclusive<u8> = 24..=39;

/// GP6–7 tracks (clefs on their bars, a GP octave transposition) take
/// their octave transposition; GP3–5 tracks (no clefs) the fretted rule
/// for guitar and bass sounds only, as every GP track has strings; other
/// formats' stringed instruments the fretted rule.
pub fn clef_rule(score: &Score, track_index: usize, track: &Track) -> ClefRule {
    let key = format!("gp.track.{track_index}.transpose_octave");
    let gp_octaves = score
        .metadata
        .identification
        .as_ref()
        .and_then(|identification| {
            identification
                .miscellaneous
                .iter()
                .find(|(name, _)| *name == key)
        })
        .map(|(_, value)| value.parse::<i8>().unwrap_or(0));
    let clefs_given = track
        .measures
        .values()
        .next()
        .is_some_and(|data| data.clef.is_some());
    let fretted_sound = score
        .instruments
        .get(usize::from(track.instrument.0))
        .is_some_and(|instrument| FRETTED_PROGRAMS.contains(&instrument.midi_program));
    match (gp_octaves, lowest_string(score, track)) {
        (Some(octaves), _) if clefs_given => ClefRule::Octaves(octaves),
        (Some(_), Some(lowest)) if fretted_sound => ClefRule::Fretted(lowest),
        (None, Some(lowest)) => ClefRule::Fretted(lowest),
        _ => ClefRule::AsGiven,
    }
}

/// A treble or bass clef moved by `octaves` (as far as 15ma / 15mb); a tab
/// clef reads as treble, the others stay.
fn with_octaves(clef: Clef, octaves: i8) -> Clef {
    let bass = matches!(
        clef,
        Clef::Bass | Clef::Bass8vb | Clef::Bass8va | Clef::Bass15mb | Clef::Bass15ma
    );
    let treble = matches!(
        clef,
        Clef::Treble
            | Clef::Treble8vb
            | Clef::Treble8va
            | Clef::Treble15mb
            | Clef::Treble15ma
            | Clef::Tab
    );
    if !bass && !treble {
        return clef;
    }
    match (bass, (clef.octave_change() + octaves).clamp(-2, 2)) {
        (true, -2) => Clef::Bass15mb,
        (true, -1) => Clef::Bass8vb,
        (true, 0) => Clef::Bass,
        (true, 1) => Clef::Bass8va,
        (true, _) => Clef::Bass15ma,
        (false, -2) => Clef::Treble15mb,
        (false, -1) => Clef::Treble8vb,
        (false, 0) => Clef::Treble,
        (false, 1) => Clef::Treble8va,
        (false, _) => Clef::Treble15ma,
    }
}

/// A fretted instrument in a plain treble or bass clef (as Guitar Pro
/// files give) is shown the way its music is written, an octave above its
/// sound: a guitar's lowest string is below C3, a bass guitar's below C2.
fn shown_clef(clef: Clef, lowest_string: Option<i32>) -> Clef {
    match (clef, lowest_string) {
        (Clef::Tab, Some(lowest)) | (Clef::Treble | Clef::Bass, Some(lowest)) if lowest < 36 => {
            Clef::Bass8vb
        }
        (Clef::Tab, Some(lowest)) | (Clef::Treble, Some(lowest)) if lowest < 48 => Clef::Treble8vb,
        (Clef::Tab, _) => Clef::Treble,
        _ => clef,
    }
}

/// The instrument's string count; 0 without strings.
pub fn string_count(score: &Score, track: &Track) -> u8 {
    score
        .instruments
        .get(usize::from(track.instrument.0))
        .map_or(0, |instrument| match &instrument.kind {
            InstrumentKind::Stringed { tuning, .. } => u8::try_from(tuning.len()).unwrap_or(0),
            _ => 0,
        })
}

/// Guitar Pro 3–5 track flags (`settings_flags`): show the tab, show the
/// standard notation.
const GP_TAB_FLAG: i16 = 0x0001;
const GP_NOTATION_FLAG: i16 = 0x0002;

/// The staves the file gives the track, narrowed by Guitar Pro 3–5's
/// notation and tab flags.
pub fn file_staves(score: &Score, track_index: usize, track: &Track) -> (bool, bool) {
    let mut notation = false;
    let mut tab = false;
    for staff in track
        .staves
        .iter()
        .filter_map(|id| score.staves.get(usize::from(id.0)))
    {
        match staff.display {
            StaffDisplay::Notation if staff.clef == Clef::Tab => tab = true,
            StaffDisplay::Notation => notation = true,
            StaffDisplay::Tab => tab = true,
            StaffDisplay::NotationTab => {
                notation = true;
                tab = true;
            }
        }
    }
    if let Some(flags) = gp_settings_flags(score, track_index) {
        notation &= flags & GP_NOTATION_FLAG != 0;
        tab &= flags & GP_TAB_FLAG != 0;
    }
    (notation, tab)
}

/// The track's Guitar Pro 3–5 settings flags, kept in the score's misc
/// fields.
fn gp_settings_flags(score: &Score, track_index: usize) -> Option<i16> {
    let key = format!("gp.track.{track_index}.settings_flags");
    score
        .metadata
        .identification
        .as_ref()?
        .miscellaneous
        .iter()
        .find(|(name, _)| *name == key)
        .and_then(|(_, value)| value.parse().ok())
}
/// Whether the track's strings are numbered from the lowest (Guitar Pro
/// 6–7), told by which numbering gives its notes their pitches; `false`
/// when nothing tells.
pub fn strings_from_lowest(score: &Score, track: &Track) -> bool {
    let Some(InstrumentKind::Stringed { tuning, .. }) = score
        .instruments
        .get(usize::from(track.instrument.0))
        .map(|instrument| &instrument.kind)
    else {
        return false;
    };
    let open: Vec<i32> = tuning.iter().map(|pitch| pitch.midi()).collect();
    let (Some(first), Some(last)) = (open.first(), open.last()) else {
        return false;
    };
    let low_first = first < last;
    // Notes on the string the tuning lists there, and there from its end.
    let (mut listed, mut reversed) = (0_u32, 0_u32);
    let notes = track
        .measures
        .values()
        .flat_map(|data| data.voices.values())
        .flat_map(|voice| &voice.beats)
        .flat_map(|beat| &beat.notes);
    for note in notes {
        let (Some(string), Some(fret), Some(pitch)) = (note.string, note.fret, &note.pitch) else {
            continue;
        };
        let Some(index) = usize::from(string)
            .checked_sub(1)
            .filter(|index| *index < open.len())
        else {
            continue;
        };
        let midi = pitch.midi() - i32::from(fret);
        listed += u32::from(open[index] == midi);
        reversed += u32::from(open[open.len() - 1 - index] == midi);
    }
    match listed.cmp(&reversed) {
        std::cmp::Ordering::Greater => low_first,
        std::cmp::Ordering::Less => !low_first,
        std::cmp::Ordering::Equal => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn octave_moves() {
        assert_eq!(with_octaves(Clef::Treble, -1), Clef::Treble8vb);
        assert_eq!(with_octaves(Clef::Bass, -1), Clef::Bass8vb);
        assert_eq!(with_octaves(Clef::Treble8vb, -1), Clef::Treble15mb);
        assert_eq!(with_octaves(Clef::Treble15mb, -1), Clef::Treble15mb);
        assert_eq!(with_octaves(Clef::Bass8va, 1), Clef::Bass15ma);
        assert_eq!(with_octaves(Clef::Bass15ma, -2), Clef::Bass);
        assert_eq!(with_octaves(Clef::Treble15ma, -1), Clef::Treble8va);
        assert_eq!(with_octaves(Clef::Bass15mb, 1), Clef::Bass8vb);
        assert_eq!(with_octaves(Clef::Tab, 0), Clef::Treble);
        assert_eq!(with_octaves(Clef::Alto, -1), Clef::Alto);
        assert_eq!(ClefRule::AsGiven.apply(Clef::Bass), Clef::Bass);
        assert_eq!(ClefRule::Octaves(-1).apply(Clef::Treble), Clef::Treble8vb);
        assert_eq!(ClefRule::Fretted(40).apply(Clef::Treble), Clef::Treble8vb);
    }

    #[test]
    fn fretted_clefs() {
        assert_eq!(shown_clef(Clef::Treble, Some(40)), Clef::Treble8vb);
        assert_eq!(shown_clef(Clef::Bass, Some(28)), Clef::Bass8vb);
        assert_eq!(shown_clef(Clef::Tab, Some(55)), Clef::Treble);
        assert_eq!(shown_clef(Clef::Alto, Some(40)), Clef::Alto);
        assert_eq!(shown_clef(Clef::Treble, None), Clef::Treble);
    }
}
