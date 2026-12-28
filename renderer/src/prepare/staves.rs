//! Which staves a track shows: the file's, or the option's; a tab only for
//! an instrument with strings.

pub(super) use guitarpro::analysis::staves::{
    clef_rule, file_staves, staff_clef, string_count, strings_from_lowest,
};
use guitarpro::model::optimized::global::Score;
use guitarpro::model::optimized::track::Track;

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
