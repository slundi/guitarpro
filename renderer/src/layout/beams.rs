//! Beams over a group's stems, and tuplet numbers and brackets.

use super::chord::{StemPlace, draw_stem};
use super::signs::glyph_width;
use crate::scene::Item;
use crate::smufl::{Glyph, Path, PathCommand, Point, SmuflFont};

/// The most a beam rises or falls over its group, in staff spaces.
const MAX_RISE: f32 = 1.0;
/// Shortest stem from the head nearest the beam to the primary beam, one
/// beam level (each more adds a beam and its gap).
const MIN_STEM: f32 = 2.75;
/// Ideal stem from that head to the beam at the group's ends.
const IDEAL_STEM: f32 = 3.5;
/// Length of a partial beam (a 16th beside an eighth).
const HOOK: f32 = 1.1;
/// The shortest stretch of tuplet bracket beside its number.
const MIN_BRACKET_ARM: f32 = 0.5;

/// A filled quadrilateral from the line `from`–`to` to the same line
/// moved by `dy`.
fn band(from: Point, to: Point, dy: f32) -> Item {
    let mut path = Path::default();
    path.push(PathCommand::MoveTo(from));
    path.push(PathCommand::LineTo(to));
    path.push(PathCommand::LineTo(Point::new(to.x, to.y + dy)));
    path.push(PathCommand::LineTo(Point::new(from.x, from.y + dy)));
    path.push(PathCommand::Close);
    Item::Shape { path }
}

/// Draws the stems of a group (all on one side) and the beams joining
/// them; returns each stem's tip. Fewer than two stems: plain stems.
pub(crate) fn draw_beams(font: &SmuflFont, stems: &[StemPlace], items: &mut Vec<Item>) -> Vec<f32> {
    let (Some(first), Some(last)) = (stems.first(), stems.last()) else {
        return Vec::new();
    };
    if stems.len() < 2 {
        draw_stem(font, first, first.tip, true, items);
        return vec![first.tip];
    }
    let defaults = font.engraving_defaults();
    let scale = first.scale;
    let up = first.up;
    // From the heads toward the tips.
    let toward_tips = if up { -1.0 } else { 1.0 };
    let levels = stems
        .iter()
        .map(|stem| stem.flags)
        .max()
        .unwrap_or(1)
        .max(1);
    let thickness = defaults.beam_thickness * scale;
    let step = thickness + defaults.beam_spacing * scale;
    let min_stem = MIN_STEM * scale + f32::from(levels - 1) * step;
    let ideal = (IDEAL_STEM * scale).max(min_stem);

    let width = last.x - first.x;
    let first_end = first.far + toward_tips * ideal;
    let last_end = last.far + toward_tips * ideal;
    // An inner note beyond both ends (toward the tips) flattens the beam.
    let beyond = |far: f32, than: f32| (far - than) * toward_tips > 0.01;
    let concave = stems[1..stems.len() - 1]
        .iter()
        .any(|stem| beyond(stem.far, first.far) && beyond(stem.far, last.far));
    let slope = if width <= 0.0 || concave {
        0.0
    } else {
        (last_end - first_end).clamp(-MAX_RISE * scale, MAX_RISE * scale) / width
    };
    let at = |base: f32, x: f32| base + slope * (x - first.x);

    // Every stem at least `min_stem` long.
    let mut base = first_end;
    for stem in stems {
        let needed = stem.far + toward_tips * min_stem - slope * (stem.x - first.x);
        base = if up {
            base.min(needed)
        } else {
            base.max(needed)
        };
    }
    // At full size the beam reaches the middle line.
    if scale >= 1.0 {
        let ends = [at(base, first.x), at(base, last.x)];
        if up {
            let lowest = ends[0].max(ends[1]);
            base -= (lowest - 2.0).max(0.0);
        } else {
            let highest = ends[0].min(ends[1]);
            base += (2.0 - highest).max(0.0);
        }
    }

    let tips: Vec<f32> = stems.iter().map(|stem| at(base, stem.x)).collect();
    for (stem, tip) in stems.iter().zip(&tips) {
        draw_stem(font, stem, *tip, false, items);
    }
    draw_levels(font, stems, levels, &|x| at(base, x), items);
    tips
}

/// Draws the stems of a group (all on one side) to `tip`, and flat beams
/// joining them (the tab's rhythm). Fewer than two stems: plain stems.
pub(crate) fn draw_flat_beams(
    font: &SmuflFont,
    stems: &[StemPlace],
    tip: f32,
    items: &mut Vec<Item>,
) {
    if stems.len() < 2 {
        for stem in stems {
            draw_stem(font, stem, tip, true, items);
        }
        return;
    }
    for stem in stems {
        draw_stem(font, stem, tip, false, items);
    }
    let levels = stems
        .iter()
        .map(|stem| stem.flags)
        .max()
        .unwrap_or(1)
        .max(1);
    draw_levels(font, stems, levels, &|_| tip, items);
}

/// The beams of a group: each level's runs, a hook for a lone stem; the
/// first level's outer edge on `at(x)`.
fn draw_levels(
    font: &SmuflFont,
    stems: &[StemPlace],
    levels: u8,
    at: &dyn Fn(f32) -> f32,
    items: &mut Vec<Item>,
) {
    let Some(first) = stems.first() else {
        return;
    };
    let defaults = font.engraving_defaults();
    let scale = first.scale;
    let thickness = defaults.beam_thickness * scale;
    let step = thickness + defaults.beam_spacing * scale;
    // Beam edges: from the left edge of a stem to the right edge of another.
    let half = first.thickness / 2.0;
    let toward_heads = if first.up { 1.0 } else { -1.0 };
    for level in 1..=levels {
        let offset = f32::from(level - 1) * step * toward_heads;
        let mut index = 0;
        while index < stems.len() {
            if stems[index].flags < level {
                index += 1;
                continue;
            }
            let run_start = index;
            while index + 1 < stems.len() && stems[index + 1].flags >= level {
                index += 1;
            }
            let run_end = index;
            index += 1;
            let (from_x, to_x) = if run_end > run_start {
                (stems[run_start].x - half, stems[run_end].x + half)
            } else {
                // A lone stem at this level: a hook, toward the group's
                // inside (left for its last stem).
                let x = stems[run_start].x;
                if run_start + 1 == stems.len() {
                    (x - HOOK * scale, x + half)
                } else {
                    (x - half, x + HOOK * scale)
                }
            };
            items.push(band(
                Point::new(from_x, at(from_x) + offset),
                Point::new(to_x, at(to_x) + offset),
                thickness * toward_heads,
            ));
        }
    }
}

/// What a beat of a tuplet covers.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct TupletSpan {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

fn tuplet_digits(number: u8) -> Vec<Glyph> {
    number
        .to_string()
        .chars()
        .filter_map(|digit| Glyph::from_name(&format!("tuplet{digit}")))
        .collect()
}

/// A tuplet's number over (or under) its beats, in a bracket when
/// `bracket`.
pub(crate) fn draw_tuplet(
    font: &SmuflFont,
    number: u8,
    spans: &[TupletSpan],
    above: bool,
    bracket: bool,
    items: &mut Vec<Item>,
) {
    const GAP: f32 = 0.9;
    const HOOK_LENGTH: f32 = 0.6;
    let (Some(first), Some(last)) = (spans.first(), spans.last()) else {
        return;
    };
    let edge = if above {
        spans.iter().map(|span| span.top).fold(0.0_f32, f32::min) - GAP
    } else {
        spans.iter().map(|span| span.bottom).fold(4.0_f32, f32::max) + GAP
    };
    let digits = tuplet_digits(number);
    let width: f32 = digits
        .iter()
        .map(|glyph| glyph_width(font, *glyph, 0.8))
        .sum();
    let left = first.left - 0.2;
    let right = last.right + 0.2;
    let centre = (left + right) / 2.0;
    let mut cursor = centre - width / 2.0;
    for glyph in &digits {
        let middle = font
            .bbox(*glyph)
            .map_or(0.0, |bbox| (bbox.south_west.y + bbox.north_east.y) / 2.0);
        items.push(Item::Glyph {
            glyph: *glyph,
            at: Point::new(cursor, edge + middle),
        });
        cursor += glyph_width(font, *glyph, 0.8);
    }
    if !bracket {
        return;
    }
    let thickness = font.engraving_defaults().tuplet_bracket_thickness;
    let hook = if above { HOOK_LENGTH } else { -HOOK_LENGTH };
    let number_gap = 0.25;
    let line = |from: Point, to: Point| Item::Line {
        from,
        to,
        thickness,
    };
    let number_left = centre - width / 2.0 - number_gap;
    let number_right = centre + width / 2.0 + number_gap;
    // Hardly wider than its number: the number alone.
    if number_left - left < MIN_BRACKET_ARM {
        return;
    }
    items.push(line(Point::new(left, edge), Point::new(number_left, edge)));
    items.push(line(
        Point::new(number_right, edge),
        Point::new(right, edge),
    ));
    items.push(line(Point::new(left, edge), Point::new(left, edge + hook)));
    items.push(line(
        Point::new(right, edge),
        Point::new(right, edge + hook),
    ));
}

#[cfg(all(test, feature = "bravura"))]
mod tests {
    use super::*;

    fn stem(x: f32, far: f32, up: bool, flags: u8) -> StemPlace {
        let direction = if up { -1.0 } else { 1.0 };
        StemPlace {
            x,
            up,
            start: far,
            far,
            tip: far + direction * 3.5,
            flags,
            thickness: 0.12,
            scale: 1.0,
        }
    }

    fn shapes(items: &[Item]) -> usize {
        items
            .iter()
            .filter(|item| matches!(item, Item::Shape { .. }))
            .count()
    }

    #[test]
    fn eighths_get_one_beam_and_long_enough_stems() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let mut items = Vec::new();
        // Up stems over E4 G4 B4 D5 (y 4, 3, 2, 1).
        let stems = [
            stem(0.0, 4.0, true, 1),
            stem(2.0, 3.0, true, 1),
            stem(4.0, 2.0, true, 1),
            stem(6.0, 1.0, true, 1),
        ];
        let tips = draw_beams(&font, &stems, &mut items);
        assert_eq!(shapes(&items), 1);
        // Rising, by one staff space at most.
        assert!(tips[3] < tips[0]);
        assert!(tips[0] - tips[3] <= 1.0 + 0.001);
        for (stem, tip) in stems.iter().zip(&tips) {
            assert!(stem.far - tip >= MIN_STEM - 0.001, "{tip}");
        }
        Ok(())
    }

    #[test]
    fn sixteenths_add_beams_and_hooks() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let mut items = Vec::new();
        // Dotted eighth + 16th, stems down: a primary beam and a hook.
        let stems = [stem(0.0, 0.0, false, 1), stem(2.0, 0.0, false, 2)];
        let tips = draw_beams(&font, &stems, &mut items);
        assert_eq!(shapes(&items), 2);
        assert_eq!(tips[0], tips[1]);
        // Notes high above the staff: the beam still reaches the middle line.
        assert!(tips[0] >= 2.0);
        items.clear();
        // Four sixteenths: two full beams.
        let stems = [
            stem(0.0, 3.0, true, 2),
            stem(1.5, 3.0, true, 2),
            stem(3.0, 3.0, true, 2),
            stem(4.5, 3.0, true, 2),
        ];
        draw_beams(&font, &stems, &mut items);
        assert_eq!(shapes(&items), 2);
        // 16th + eighth + 16th: hooks at both ends.
        items.clear();
        let stems = [
            stem(0.0, 3.0, true, 2),
            stem(1.5, 3.0, true, 1),
            stem(3.0, 3.0, true, 2),
        ];
        draw_beams(&font, &stems, &mut items);
        assert_eq!(shapes(&items), 3);
        Ok(())
    }

    #[test]
    fn concave_groups_are_flat_and_a_lone_stem_has_its_flag() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let mut items = Vec::new();
        let stems = [
            stem(0.0, 3.0, true, 1),
            stem(2.0, 0.0, true, 1),
            stem(4.0, 2.0, true, 1),
        ];
        let tips = draw_beams(&font, &stems, &mut items);
        assert_eq!(tips[0], tips[2]);
        items.clear();
        let tips = draw_beams(&font, &stems[..1], &mut items);
        assert_eq!(tips, vec![stems[0].tip]);
        assert!(items.iter().any(|item| matches!(item, Item::Glyph { .. })));
        assert!(draw_beams(&font, &[], &mut items).is_empty());
        Ok(())
    }

    #[test]
    fn tuplet_numbers_and_brackets() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let spans = [
            TupletSpan {
                left: 0.0,
                right: 1.2,
                top: -1.0,
                bottom: 4.0,
            },
            TupletSpan {
                left: 4.0,
                right: 5.2,
                top: 0.0,
                bottom: 4.0,
            },
        ];
        let mut items = Vec::new();
        draw_tuplet(&font, 3, &spans, true, false, &mut items);
        assert_eq!(items.len(), 1);
        let Item::Glyph { glyph, at } = items[0] else {
            panic!("a tuplet number");
        };
        assert_eq!(glyph, Glyph::Tuplet3);
        assert!(at.y < -1.0, "{at:?}");
        items.clear();
        draw_tuplet(&font, 12, &spans, false, true, &mut items);
        // Two digits, two lines, two hooks.
        assert_eq!(items.len(), 6);
        draw_tuplet(&font, 3, &[], true, true, &mut items);
        assert_eq!(items.len(), 6);
        Ok(())
    }
}
