//! Which staves a track shows: the file's, or the option's; a tab only for
//! an instrument with strings.

use guitarpro::model::optimized::global::{InstrumentKind, Score};
use guitarpro::model::optimized::track::{Clef, StaffDisplay, Track};

use crate::options::{RenderOptions, StaffChoice, TabRhythm};

/// The tab of a staff plan.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TabPlan {
    /// Its lines, one per string (string 1, the highest, on top).
    pub strings: u8,
    /// Stems, beams, flags and rests drawn on it.
    pub rhythm: bool,
}

/// The shown staves: the standard one or not, the tab or not (at least one
/// of the two).
pub(crate) fn shown_staves(
    score: &Score,
    track_index: usize,
    track: &Track,
    options: &RenderOptions,
) -> (bool, Option<TabPlan>) {
    let strings = string_count(score, track);
    let (notation, tab) = match options.staves {
        StaffChoice::FromFile => file_staves(score, track_index, track),
        StaffChoice::Score => (true, false),
        StaffChoice::Tab => (false, true),
        StaffChoice::Both => (true, true),
    };
    let tab = tab && strings > 0;
    let notation = notation || !tab;
    let plan = tab.then_some(TabPlan {
        strings,
        rhythm: match options.tab_rhythm {
            TabRhythm::Auto => !notation,
            TabRhythm::Always => true,
            TabRhythm::Never => false,
        },
    });
    (notation, plan)
}

/// The instrument's string count; 0 without strings.
pub(super) fn string_count(score: &Score, track: &Track) -> u8 {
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
fn file_staves(score: &Score, track_index: usize, track: &Track) -> (bool, bool) {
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
