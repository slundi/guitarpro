//! Grace notes: small chords before (or after) a beat, flagged alone or
//! beamed together, the first slashed for an acciaccatura.

use guitarpro::model::optimized::note::NoteValue;
use guitarpro::model::optimized::track::Clef;

use super::beams::draw_beams;
use super::chord::{ChordInput, GRACE_SCALE, HeadPlace, StemPlace, chord, draw_slash, draw_stem};
use crate::prepare::PlannedGrace;
use crate::scene::Item;
use crate::smufl::SmuflFont;

/// Space between grace chords.
const GRACE_GAP: f32 = 0.25;

/// Laid-out grace chords from x = 0 rightwards.
pub(crate) struct GraceLayout {
    pub items: Vec<Item>,
    pub width: f32,
    /// The last chord's lowest head.
    pub last: Option<HeadPlace>,
}

pub(crate) fn graces(
    font: &SmuflFont,
    graces: &[&PlannedGrace],
    clef: Clef,
    up: bool,
) -> GraceLayout {
    let mut items = Vec::new();
    let mut stems: Vec<StemPlace> = Vec::new();
    let mut cursor = 0.0;
    let mut last = None;
    for grace in graces {
        let mut layout = chord(
            font,
            &ChordInput {
                notes: &grace.notes,
                value: grace.value,
                dots: 0,
                up,
                has_stem: grace.value != NoteValue::Whole,
                clef,
                scale: GRACE_SCALE,
            },
        );
        layout.shift_x(cursor + layout.left);
        cursor += layout.left + layout.right + GRACE_GAP;
        items.append(&mut layout.items);
        last = layout.heads.first().copied();
        stems.extend(layout.stem);
    }
    let slash = graces.first().is_some_and(|grace| grace.slash);
    let beamed = stems.len() > 1 && stems.iter().all(|stem| stem.flags > 0);
    if beamed {
        let tips = draw_beams(font, &stems, &mut items);
        if let (true, Some(stem), Some(tip)) = (slash, stems.first(), tips.first()) {
            draw_slash(font, stem, *tip, &mut items);
        }
    } else {
        for (position, stem) in stems.iter().enumerate() {
            let reach = draw_stem(font, stem, stem.tip, true, &mut items);
            cursor = cursor.max(reach + GRACE_GAP);
            if slash && position == 0 {
                draw_slash(font, stem, stem.tip, &mut items);
            }
        }
    }
    GraceLayout {
        items,
        width: (cursor - GRACE_GAP).max(0.0),
        last,
    }
}

#[cfg(all(test, feature = "bravura"))]
mod tests {
    use super::*;
    use crate::prepare::PlannedNote;
    use guitarpro::model::optimized::note::Notehead;

    fn grace(line: i32, value: NoteValue, slash: bool) -> PlannedGrace {
        PlannedGrace {
            notes: vec![PlannedNote {
                line,
                accidental: None,
                head: Notehead::Normal,
                midi: 60,
                tie_start: false,
                tie_end: false,
                string: None,
                fret: None,
                marks: Default::default(),
            }],
            value,
            slash,
            after: false,
        }
    }

    fn count(items: &[Item], wanted: fn(&Item) -> bool) -> usize {
        items.iter().filter(|item| wanted(item)).count()
    }

    #[test]
    fn one_slashed_grace_note() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let single = grace(34, NoteValue::Eighth, true);
        let layout = graces(&font, &[&single], Clef::Treble, true);
        assert!(layout.width > 0.5 && layout.width < 1.5, "{}", layout.width);
        // Stem and slash; a small head and flag.
        assert_eq!(
            count(&layout.items, |item| matches!(item, Item::Line { .. })),
            2
        );
        assert_eq!(
            count(&layout.items, |item| matches!(item, Item::Scaled { .. })),
            2
        );
        Ok(())
    }

    #[test]
    fn several_grace_notes_are_beamed() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let first = grace(34, NoteValue::Sixteenth, false);
        let second = grace(35, NoteValue::Sixteenth, false);
        let layout = graces(&font, &[&first, &second], Clef::Treble, true);
        assert_eq!(
            count(&layout.items, |item| matches!(item, Item::Shape { .. })),
            2
        );
        let alone = graces(&font, &[&first], Clef::Treble, true);
        assert!(layout.width > alone.width);
        Ok(())
    }
}
