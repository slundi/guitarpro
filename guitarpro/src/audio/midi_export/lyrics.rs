//! A track's lyrics as lyric meta events: each syllable at its beat's
//! onset, on every played pass.
//!
//! A track with several lines (verses) sings line n on pass n of a repeat;
//! a bar without that line (past the last line, or outside repeats) sings
//! its first line. The choice is made per bar, so a verse's melisma (a
//! beat without a syllable of its own) doesn't fall back to another line.

use std::collections::BTreeSet;

use crate::analysis::fingering::voice_onsets;
use crate::model::optimized::{
    global::{LyricLineId, LyricSyllable, Score},
    track::Track,
};

use super::notes::TrackContext;
use super::smf::{Event, META_LYRIC};
use super::{PlayedBar, content_measure};

/// The lyric lines `track`'s beats sing, in verse order (their number,
/// else their place in the score).
pub(crate) fn track_lines(score: &Score, track: &Track) -> Vec<LyricLineId> {
    let ids: BTreeSet<u8> = track
        .measures
        .values()
        .flat_map(|data| data.voices.values())
        .flat_map(|voice| &voice.beats)
        .flat_map(|beat| &beat.lyrics)
        .map(|anchor| anchor.lyric_line_id.0)
        .collect();
    let mut lines: Vec<LyricLineId> = ids.into_iter().map(LyricLineId).collect();
    lines.sort_by_key(|id| {
        let number = score
            .lyric_lines
            .get(usize::from(id.0))
            .and_then(|line| line.number);
        (number.unwrap_or(u8::MAX), id.0)
    });
    lines
}

/// The line a bar sings on `pass`: line `pass` of `lines` when the bar has
/// syllables of it, else the first of `lines` it has any of.
pub(crate) fn bar_line(
    lines: &[LyricLineId],
    in_bar: &BTreeSet<u8>,
    pass: u8,
) -> Option<LyricLineId> {
    let wanted = lines
        .get(usize::from(pass.max(1)) - 1)
        .filter(|id| in_bar.contains(&id.0));
    wanted
        .or_else(|| lines.iter().find(|id| in_bar.contains(&id.0)))
        .copied()
}

/// A syllable as the lyric event writes it: a hyphen after one a word goes
/// on from, its elision sign after one joined to the next, else a space
/// (so the texts read as words when put end to end). `None` when blank.
pub(crate) fn syllable_text(syllable: &LyricSyllable) -> Option<String> {
    let text = syllable.text.trim();
    if text.is_empty() {
        return None;
    }
    let after = if syllable.hyphen {
        "-"
    } else {
        syllable
            .elision
            .as_deref()
            .filter(|elision| !elision.is_empty())
            .unwrap_or(" ")
    };
    Some(format!("{text}{after}"))
}

/// The lyric events of one played bar of the track.
pub(crate) fn bar_lyrics(
    context: &TrackContext<'_>,
    bar: &PlayedBar,
    lines: &[LyricLineId],
    events: &mut Vec<Event>,
) {
    let score = context.score;
    let Some(index) = content_measure(context.track, bar.measure) else {
        return;
    };
    let Some(data) = context.track.measures.get(&index) else {
        return;
    };
    let in_bar: BTreeSet<u8> = data
        .voices
        .values()
        .flat_map(|voice| &voice.beats)
        .flat_map(|beat| &beat.lyrics)
        .map(|anchor| anchor.lyric_line_id.0)
        .collect();
    let Some(line) = bar_line(lines, &in_bar, bar.pass) else {
        return;
    };
    let Some(syllables) = score
        .lyric_lines
        .get(usize::from(line.0))
        .map(|line| &line.syllables)
    else {
        return;
    };
    let mut voices: Vec<_> = data.voices.iter().collect();
    voices.sort_by_key(|(id, _)| **id);
    for (_, voice) in voices {
        let onsets = voice_onsets(voice, index, &score.timeline);
        for (beat, onset) in voice.beats.iter().zip(onsets) {
            if u64::from(onset) >= bar.length {
                break;
            }
            let text = beat
                .lyrics
                .iter()
                .find(|anchor| anchor.lyric_line_id == line)
                .and_then(|anchor| syllables.get(usize::from(anchor.syllable_index)))
                .and_then(syllable_text);
            if let Some(text) = text {
                events.push(Event::text(bar.start + u64::from(onset), META_LYRIC, &text));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn syllable(text: &str, hyphen: bool) -> LyricSyllable {
        LyricSyllable {
            text: text.into(),
            hyphen,
            ..LyricSyllable::default()
        }
    }

    #[test]
    fn syllables_end_in_a_hyphen_or_a_space() {
        assert_eq!(syllable_text(&syllable("ex", true)).as_deref(), Some("ex-"));
        assert_eq!(
            syllable_text(&syllable(" am ", false)).as_deref(),
            Some("am ")
        );
        assert_eq!(syllable_text(&syllable("  ", false)), None);
        let joined = LyricSyllable {
            elision: Some("‿".into()),
            ..syllable("la", false)
        };
        assert_eq!(syllable_text(&joined).as_deref(), Some("la‿"));
    }

    #[test]
    fn pass_n_sings_line_n_else_the_first_line_of_the_bar() {
        let lines = [LyricLineId(3), LyricLineId(1), LyricLineId(2)];
        let both: BTreeSet<u8> = [1, 3].into();
        assert_eq!(bar_line(&lines, &both, 1), Some(LyricLineId(3)));
        assert_eq!(bar_line(&lines, &both, 2), Some(LyricLineId(1)));
        // No line 3 in the bar, nor a fourth line: the bar's first.
        assert_eq!(bar_line(&lines, &both, 3), Some(LyricLineId(3)));
        assert_eq!(bar_line(&lines, &both, 9), Some(LyricLineId(3)));
        let second_only: BTreeSet<u8> = [1].into();
        assert_eq!(bar_line(&lines, &second_only, 1), Some(LyricLineId(1)));
        assert_eq!(bar_line(&lines, &BTreeSet::new(), 1), None);
        assert_eq!(bar_line(&lines, &both, 0), Some(LyricLineId(3)));
    }
}
