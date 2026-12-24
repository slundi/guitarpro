//! What MusicXML tells on both of two joined notes, and lyrics on beats.

use super::common::{TestResult, read_musicxml};
use crate::convert::optimized::score_partwise_to_loaded_score;
use crate::model::optimized::LoadedScore;
use crate::model::optimized::beat::Beat;
use crate::model::optimized::note::{TechniqueKind, TechniqueParams};

/// The beats of the first voice, bar after bar.
fn beats(loaded: &LoadedScore) -> TestResult<Vec<&Beat>> {
    let track = loaded.score.tracks.first().ok_or("no track")?;
    let mut measures: Vec<_> = track.measures.iter().collect();
    measures.sort_by_key(|(index, _)| **index);
    Ok(measures
        .into_iter()
        .filter_map(|(_, measure)| measure.voices.get(&1))
        .flat_map(|voice| &voice.beats)
        .collect())
}

#[test]
fn joins_are_on_their_first_note() -> TestResult {
    // Each bar joins its first note to the second, the third to the fourth.
    let loaded = score_partwise_to_loaded_score(&read_musicxml("33h-Spanners-Glissando.xml")?);
    let kinds: Vec<_> = beats(&loaded)?
        .iter()
        .map(|beat| {
            beat.notes
                .iter()
                .flat_map(|note| &note.techniques)
                .map(|technique| match technique.params {
                    TechniqueParams::Glissando { chromatic } => (technique.kind, Some(chromatic)),
                    _ => (technique.kind, None),
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let gliss = |straight| vec![(TechniqueKind::Glissando, Some(straight))];
    let slide = || vec![(TechniqueKind::SlideUp, None)];
    // Normal, solid, dashed, dotted, wavy; then five slides.
    let starts: Vec<_> = kinds.iter().step_by(2).cloned().collect();
    let wanted = [false, true, true, true, false].map(gliss);
    assert_eq!(starts[..5], wanted);
    assert!(starts[5..].iter().all(|marks| *marks == slide()));
    assert!(kinds.iter().skip(1).step_by(2).all(Vec::is_empty));
    Ok(())
}

#[test]
fn syllables_are_on_their_beats() -> TestResult {
    let loaded = score_partwise_to_loaded_score(&read_musicxml("61b-MultipleLyrics.xml")?);
    let lines = &loaded.score.lyric_lines;
    assert_eq!(lines.len(), 3);
    let words: Vec<Vec<&str>> = beats(&loaded)?
        .iter()
        .map(|beat| {
            beat.lyrics
                .iter()
                .filter_map(|anchor| {
                    lines
                        .get(usize::from(anchor.lyric_line_id.0))?
                        .syllables
                        .get(usize::from(anchor.syllable_index))
                })
                .map(|syllable| syllable.text.as_str())
                .collect()
        })
        .collect();
    assert_eq!(words[1], ["la", "la", "LA"]);
    assert!(words[4].is_empty());
    assert_eq!(words[7], ["ra...", "ra.", "RA..."]);
    Ok(())
}
