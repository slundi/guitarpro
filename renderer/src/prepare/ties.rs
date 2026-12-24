//! Ties: each note tied to the next one, matched with the note of the same
//! pitch in the next beat of its voice, maybe in the next bar.

use std::collections::HashMap;

use super::{BarContent, PlannedBar};

/// A note of a staff plan: its bar (in the plan), voice, beat and note, by
/// index.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct NoteRef {
    pub bar: usize,
    pub voice: usize,
    pub beat: usize,
    pub note: usize,
}

/// A tie from a note to the next one; `end` is `None` when that note isn't
/// drawn (the end of the range, a rest, another pitch): an open tie.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct PlannedTie {
    pub start: NoteRef,
    pub end: Option<NoteRef>,
}

/// Every tie starting in `bars`.
pub(super) fn match_ties(bars: &[PlannedBar]) -> Vec<PlannedTie> {
    let mut ties = Vec::new();
    // Per voice id: the notes waiting for their tie's end, with their pitch.
    let mut pending: HashMap<u8, Vec<(NoteRef, i32)>> = HashMap::new();
    let open = |waiting: Vec<(NoteRef, i32)>, ties: &mut Vec<PlannedTie>| {
        ties.extend(
            waiting
                .into_iter()
                .map(|(start, _)| PlannedTie { start, end: None }),
        );
    };
    for (bar_position, bar) in bars.iter().enumerate() {
        let BarContent::Voices(voices) = &bar.content else {
            for (_, waiting) in pending.drain() {
                open(waiting, &mut ties);
            }
            continue;
        };
        // A voice missing from this bar ends its ties there.
        let missing: Vec<u8> = pending
            .keys()
            .filter(|id| {
                !voices
                    .iter()
                    .any(|voice| voice.id == **id && !voice.whole_rest)
            })
            .copied()
            .collect();
        for id in missing {
            if let Some(waiting) = pending.remove(&id) {
                open(waiting, &mut ties);
            }
        }
        for (voice_position, voice) in voices.iter().enumerate() {
            if voice.whole_rest {
                continue;
            }
            for (beat_position, beat) in voice.beats.iter().enumerate() {
                let mut waiting = pending.remove(&voice.id).unwrap_or_default();
                let mut starts = Vec::new();
                for (note_position, note) in beat.notes.iter().enumerate() {
                    let here = NoteRef {
                        bar: bar_position,
                        voice: voice_position,
                        beat: beat_position,
                        note: note_position,
                    };
                    if note.tie_end
                        && let Some(found) = waiting.iter().position(|(_, midi)| *midi == note.midi)
                    {
                        let (start, _) = waiting.swap_remove(found);
                        ties.push(PlannedTie {
                            start,
                            end: Some(here),
                        });
                    }
                    if note.tie_start {
                        starts.push((here, note.midi));
                    }
                }
                open(waiting, &mut ties);
                if !starts.is_empty() {
                    pending.insert(voice.id, starts);
                }
            }
        }
    }
    for (_, waiting) in pending.drain() {
        open(waiting, &mut ties);
    }
    ties.sort_by_key(|tie| {
        (
            tie.start.bar,
            tie.start.voice,
            tie.start.beat,
            tie.start.note,
        )
    });
    ties
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prepare::{PlannedBeat, PlannedNote, PlannedVoice};
    use guitarpro::model::optimized::metadata::TimeSignature;
    use guitarpro::model::optimized::note::{NoteValue, Notehead};
    use guitarpro::model::optimized::timeline::BarlineStyle;
    use guitarpro::model::optimized::track::Clef;

    fn note(midi: i32, tie_start: bool, tie_end: bool) -> PlannedNote {
        PlannedNote {
            line: 30,
            accidental: None,
            head: Notehead::Normal,
            midi,
            tie_start,
            tie_end,
            string: None,
            fret: None,
            marks: crate::prepare::guitar::NoteMarks::default(),
        }
    }

    fn beat(notes: Vec<PlannedNote>) -> PlannedBeat {
        PlannedBeat {
            source: 0,
            onset: 0,
            ticks: 960,
            written: 960,
            value: NoteValue::Quarter,
            dots: 0,
            tuplet: None,
            notes,
            stem: None,
            beam: None,
            tuplet_marks: Vec::new(),
            graces: Vec::new(),
            dynamic: None,
            marks: crate::prepare::LineMarks::default(),
            extras: crate::prepare::guitar::BeatMarks::default(),
        }
    }

    fn bar(content: BarContent) -> PlannedBar {
        PlannedBar {
            index: 0,
            clef: Clef::Treble,
            clef_changed: false,
            key_fifths: 0,
            key_changed: false,
            previous_key: 0,
            time: TimeSignature {
                numerator: 4,
                denominator: 4,
            },
            time_changed: false,
            content,
            repeat_open: false,
            repeat_close: false,
            right_barline: BarlineStyle::Regular,
            last: false,
            quarter: 960,
            length: 3840,
        }
    }

    fn voice(id: u8, beats: Vec<PlannedBeat>) -> PlannedVoice {
        PlannedVoice {
            id,
            stem_up: None,
            whole_rest: false,
            beats,
            beams: Vec::new(),
            beam_from_previous: false,
            beam_to_next: false,
            tuplets: Vec::new(),
        }
    }

    fn at(bar: usize, voice: usize, beat: usize, note: usize) -> NoteRef {
        NoteRef {
            bar,
            voice,
            beat,
            note,
        }
    }

    #[test]
    fn ties_within_and_across_bars() {
        let bars = vec![
            bar(BarContent::Voices(vec![voice(
                0,
                vec![
                    beat(vec![note(60, true, false), note(64, true, false)]),
                    beat(vec![note(60, true, true), note(64, false, true)]),
                ],
            )])),
            bar(BarContent::Voices(vec![voice(
                0,
                vec![beat(vec![note(60, false, true)])],
            )])),
        ];
        let ties = match_ties(&bars);
        assert_eq!(
            ties,
            vec![
                PlannedTie {
                    start: at(0, 0, 0, 0),
                    end: Some(at(0, 0, 1, 0))
                },
                PlannedTie {
                    start: at(0, 0, 0, 1),
                    end: Some(at(0, 0, 1, 1))
                },
                PlannedTie {
                    start: at(0, 0, 1, 0),
                    end: Some(at(1, 0, 0, 0))
                },
            ]
        );
    }

    #[test]
    fn open_ties() {
        // Another pitch, a rest bar, a missing voice, the end of the range.
        let bars = vec![
            bar(BarContent::Voices(vec![voice(
                0,
                vec![
                    beat(vec![note(60, true, false)]),
                    beat(vec![note(62, true, true)]),
                ],
            )])),
            bar(BarContent::Rest),
            bar(BarContent::Voices(vec![
                voice(0, vec![beat(vec![note(60, false, false)])]),
                voice(1, vec![beat(vec![note(48, true, false)])]),
            ])),
            bar(BarContent::Voices(vec![voice(
                0,
                vec![beat(vec![note(60, true, false)])],
            )])),
        ];
        let ties = match_ties(&bars);
        assert_eq!(ties.len(), 4);
        assert!(ties.iter().all(|tie| tie.end.is_none()), "{ties:?}");
    }
}
