//! A score's selected bars as the exact-bars search reads them
//! (Roadmap-web 20.5; the search is `store::index::bars`).

use guitarpro::analysis::bars::{BarShape, track_bars};
use serde::Serialize;

use super::family::instrument_family;
use crate::service::score_file::LoadedFile;
use crate::service::track_info;
use crate::store::index::bars::BarSearch;

/// Some bars of an open score's track, to search for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PassageBars {
    /// Each bar's shape and base pitch, as the search's `bars` reads them.
    pub bars: String,
    /// Bars with a note among them (0: nothing to search).
    pub with_notes: usize,
    /// The track's instrument family, as the index writes it.
    pub family: String,
}

/// Bars `first_bar..=last_bar` (0-based) of `file`'s track `track`, as the
/// index reads them (drums have none); `None` for a track the score hasn't.
pub fn passage_bars(
    file: &LoadedFile,
    track: usize,
    first_bar: u16,
    last_bar: u16,
) -> Option<PassageBars> {
    let score = &file.score.score;
    let scored = score.tracks.get(track)?;
    let facts = track_info::instrument_facts(score, scored);
    let program = score
        .instruments
        .get(usize::from(scored.instrument.0))
        .map_or(0, |instrument| instrument.midi_program);
    let shapes = if facts.is_percussion {
        Vec::new()
    } else {
        track_bars(scored)
    };
    let bars: Vec<BarShape> = (first_bar..=last_bar)
        .map(|bar| shapes.get(usize::from(bar)).copied().unwrap_or_default())
        .collect();
    Some(PassageBars {
        bars: BarSearch::bars_text(&bars),
        with_notes: bars.iter().filter(|bar| !bar.is_empty()).count(),
        family: instrument_family(program, facts.is_percussion).to_owned(),
    })
}
