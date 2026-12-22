//! Beams over a group's stems, and tuplet numbers and brackets.

use super::chord::{StemPlace, draw_stem};
use super::signs::glyph_width;
use crate::prepare::PlannedTuplet;
use crate::scene::Item;
use crate::smufl::{Glyph, Path, PathCommand, Point, SmuflFont};
use guitarpro::model::optimized::beat::TupletNumberShown;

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

/// Where a beam runs on past its group's end stems: to a system's music
/// start on the left, its end on the right (a beam across a barline
/// split by a system break).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) struct BeamReach {
    pub left: Option<f32>,
    pub right: Option<f32>,
}

impl BeamReach {
    fn any(self) -> bool {
        self.left.is_some() || self.right.is_some()
    }
}

/// Draws the stems of a group (all on one side) and the beams joining
/// them; returns each stem's tip. Fewer than two stems: plain stems.
pub(crate) fn draw_beams(font: &SmuflFont, stems: &[StemPlace], items: &mut Vec<Item>) -> Vec<f32> {
    draw_beams_reaching(font, stems, BeamReach::default(), items)
}

/// [`draw_beams`], the beams running on to `reach`: then one stem takes a
/// (flat) beam too.
pub(crate) fn draw_beams_reaching(
    font: &SmuflFont,
    stems: &[StemPlace],
    reach: BeamReach,
    items: &mut Vec<Item>,
) -> Vec<f32> {
    let (Some(first), Some(last)) = (stems.first(), stems.last()) else {
        return Vec::new();
    };
    if stems.len() < 2 && !reach.any() {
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
    let inner = stems.get(1..stems.len().saturating_sub(1)).unwrap_or(&[]);
    let concave = inner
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
    draw_levels(font, stems, levels, reach, &|x| at(base, x), items);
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
    draw_levels(font, stems, levels, BeamReach::default(), &|_| tip, items);
}

/// The beams of a group: each level's runs, a hook for a lone stem; the
/// first level's outer edge on `at(x)`.
fn draw_levels(
    font: &SmuflFont,
    stems: &[StemPlace],
    levels: u8,
    reach: BeamReach,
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
            let at_start = run_start == 0 && reach.left.is_some();
            let at_end = run_end + 1 == stems.len() && reach.right.is_some();
            let (from_x, to_x) = if run_end > run_start || at_start || at_end {
                (
                    reach
                        .left
                        .filter(|_| at_start)
                        .unwrap_or(stems[run_start].x - half),
                    reach
                        .right
                        .filter(|_| at_end)
                        .unwrap_or(stems[run_end].x + half),
                )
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

/// What a tuplet shows: its number ("3"), its ratio ("3:2") or nothing.
pub(crate) fn tuplet_label(actual: u8, normal: u8, shown: TupletNumberShown) -> Vec<Glyph> {
    match shown {
        TupletNumberShown::Actual => tuplet_digits(actual),
        TupletNumberShown::Both => {
            let mut glyphs = tuplet_digits(actual);
            glyphs.push(Glyph::TupletColon);
            glyphs.extend(tuplet_digits(normal));
            glyphs
        }
        TupletNumberShown::None => Vec::new(),
    }
}

/// Draws a voice's tuplets over (or under, `above` false) its beats'
/// `spans` (by beat index), the deepest first: each widens its beats'
/// spans, so a tuplet holding it goes further out. A bracket as the
/// tuplet says, else unless its beats are one of `beams`.
pub(crate) fn draw_tuplets(
    font: &SmuflFont,
    tuplets: &[PlannedTuplet],
    beams: &[Vec<usize>],
    spans: &mut [Option<TupletSpan>],
    above: &dyn Fn(&PlannedTuplet) -> bool,
    items: &mut Vec<Item>,
) {
    let mut order: Vec<&PlannedTuplet> = tuplets.iter().collect();
    order.sort_by_key(|tuplet| std::cmp::Reverse(tuplet.depth));
    for tuplet in order {
        let label = tuplet_label(tuplet.actual, tuplet.normal, tuplet.number);
        let bracket = tuplet
            .bracket
            .unwrap_or_else(|| !beams.contains(&tuplet.beats));
        if label.is_empty() && !bracket {
            continue;
        }
        let members: Vec<TupletSpan> = tuplet
            .beats
            .iter()
            .filter_map(|index| spans.get(*index).copied().flatten())
            .collect();
        let up = above(tuplet);
        let Some(reach) = draw_tuplet(font, &label, &members, up, bracket, items) else {
            continue;
        };
        for index in &tuplet.beats {
            if let Some(Some(span)) = spans.get_mut(*index) {
                if up {
                    span.top = span.top.min(reach);
                } else {
                    span.bottom = span.bottom.max(reach);
                }
            }
        }
    }
}

/// A tuplet's `label` over (or under) its beats, in a bracket when
/// `bracket`: a bracket hardly wider than its label is left out, one with
/// no label runs unbroken. Gives how far out it reaches (its top above,
/// its bottom below); `None` with no beats.
pub(crate) fn draw_tuplet(
    font: &SmuflFont,
    label: &[Glyph],
    spans: &[TupletSpan],
    above: bool,
    bracket: bool,
    items: &mut Vec<Item>,
) -> Option<f32> {
    const GAP: f32 = 0.9;
    const HOOK_LENGTH: f32 = 0.6;
    let (Some(first), Some(last)) = (spans.first(), spans.last()) else {
        return None;
    };
    let edge = if above {
        spans.iter().map(|span| span.top).fold(0.0_f32, f32::min) - GAP
    } else {
        spans.iter().map(|span| span.bottom).fold(4.0_f32, f32::max) + GAP
    };
    let width: f32 = label
        .iter()
        .map(|glyph| glyph_width(font, *glyph, 0.8))
        .sum();
    let left = first.left - 0.2;
    let right = last.right + 0.2;
    let centre = (left + right) / 2.0;
    let mut cursor = centre - width / 2.0;
    let thickness = font.engraving_defaults().tuplet_bracket_thickness;
    let mut half_height = thickness / 2.0;
    for glyph in label {
        let (middle, height) = font.bbox(*glyph).map_or((0.0, 0.0), |bbox| {
            (
                (bbox.south_west.y + bbox.north_east.y) / 2.0,
                bbox.north_east.y - bbox.south_west.y,
            )
        });
        half_height = half_height.max(height / 2.0);
        items.push(Item::Glyph {
            glyph: *glyph,
            at: Point::new(cursor, edge + middle),
        });
        cursor += glyph_width(font, *glyph, 0.8);
    }
    let reach = if above {
        edge - half_height
    } else {
        edge + half_height
    };
    if !bracket {
        return Some(reach);
    }
    let hook = if above { HOOK_LENGTH } else { -HOOK_LENGTH };
    let number_gap = 0.25;
    let line = |from: Point, to: Point| Item::Line {
        from,
        to,
        thickness,
    };
    if label.is_empty() {
        items.push(line(Point::new(left, edge), Point::new(right, edge)));
    } else {
        let number_left = centre - width / 2.0 - number_gap;
        let number_right = centre + width / 2.0 + number_gap;
        // Hardly wider than its number: the number alone.
        if number_left - left < MIN_BRACKET_ARM {
            return Some(reach);
        }
        items.push(line(Point::new(left, edge), Point::new(number_left, edge)));
        items.push(line(
            Point::new(number_right, edge),
            Point::new(right, edge),
        ));
    }
    items.push(line(Point::new(left, edge), Point::new(left, edge + hook)));
    items.push(line(
        Point::new(right, edge),
        Point::new(right, edge + hook),
    ));
    Some(reach)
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
    fn beams_reach_past_their_stems() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let bands = |items: &[Item]| -> Vec<(f32, f32)> {
            items
                .iter()
                .filter_map(|item| match item {
                    Item::Shape { path } => path
                        .bounds()
                        .map(|bounds| (bounds.south_west.x, bounds.north_east.x)),
                    _ => None,
                })
                .collect()
        };
        // One eighth at a system's end: a beam to the edge, no flag.
        let mut items = Vec::new();
        let reach = BeamReach {
            left: None,
            right: Some(5.0),
        };
        draw_beams_reaching(&font, &[stem(2.0, 3.0, true, 1)], reach, &mut items);
        assert!(!items.iter().any(|item| matches!(item, Item::Glyph { .. })));
        assert_eq!(bands(&items), vec![(2.0 - 0.06, 5.0)]);
        // Two sixteenths from a system's start: both levels from the left.
        items.clear();
        let reach = BeamReach {
            left: Some(-3.0),
            right: None,
        };
        let stems = [stem(0.0, 3.0, true, 2), stem(2.0, 3.0, true, 2)];
        draw_beams_reaching(&font, &stems, reach, &mut items);
        let found = bands(&items);
        assert_eq!(found.len(), 2);
        assert!(
            found.iter().all(|(left, _)| (*left + 3.0).abs() < 0.001),
            "{found:?}"
        );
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

    fn spans() -> [TupletSpan; 2] {
        [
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
        ]
    }

    fn lines(items: &[Item]) -> usize {
        items
            .iter()
            .filter(|item| matches!(item, Item::Line { .. }))
            .count()
    }

    #[test]
    fn tuplet_numbers_and_brackets() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let spans = spans();
        let mut items = Vec::new();
        let three = tuplet_label(3, 2, TupletNumberShown::Actual);
        let reach = draw_tuplet(&font, &three, &spans, true, false, &mut items);
        assert_eq!(items.len(), 1);
        let Item::Glyph { glyph, at } = items[0] else {
            panic!("a tuplet number");
        };
        assert_eq!(glyph, Glyph::Tuplet3);
        assert!(at.y < -1.0, "{at:?}");
        // It reaches past its number's middle.
        assert!(reach.is_some_and(|reach| reach < -1.9), "{reach:?}");
        items.clear();
        let twelve = tuplet_label(12, 8, TupletNumberShown::Actual);
        let reach = draw_tuplet(&font, &twelve, &spans, false, true, &mut items);
        assert!(reach.is_some_and(|reach| reach > 4.9), "{reach:?}");
        // Two digits, two lines, two hooks.
        assert_eq!(items.len(), 6);
        assert_eq!(
            draw_tuplet(&font, &three, &[], true, true, &mut items),
            None
        );
        assert_eq!(items.len(), 6);
        Ok(())
    }

    #[test]
    fn tuplet_ratios_and_bare_brackets() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        assert_eq!(
            tuplet_label(3, 2, TupletNumberShown::Both),
            vec![Glyph::Tuplet3, Glyph::TupletColon, Glyph::Tuplet2]
        );
        assert!(tuplet_label(3, 2, TupletNumberShown::None).is_empty());
        // No number: one unbroken line and two hooks.
        let mut items = Vec::new();
        draw_tuplet(&font, &[], &spans(), true, true, &mut items);
        assert_eq!(items.len(), 3);
        assert_eq!(lines(&items), 3);
        Ok(())
    }

    #[test]
    fn nested_tuplets_stack_outward() -> Result<(), crate::SmuflError> {
        let font = SmuflFont::bravura()?;
        let outer = PlannedTuplet {
            bracket: Some(true),
            ..PlannedTuplet::plain(3, 2, vec![0, 1])
        };
        let inner = PlannedTuplet {
            depth: 1,
            bracket: Some(true),
            ..PlannedTuplet::plain(5, 4, vec![1])
        };
        let hidden = PlannedTuplet {
            bracket: Some(false),
            number: TupletNumberShown::None,
            ..PlannedTuplet::plain(3, 2, vec![0])
        };
        let mut spans: Vec<Option<TupletSpan>> = spans().into_iter().map(Some).collect();
        let mut items = Vec::new();
        // Listed outer first: the inner one is still drawn first.
        draw_tuplets(
            &font,
            &[outer, inner, hidden],
            &[],
            &mut spans,
            &|_| true,
            &mut items,
        );
        let numbers: Vec<(Glyph, f32)> = items
            .iter()
            .filter_map(|item| match item {
                Item::Glyph { glyph, at } => Some((*glyph, at.y)),
                _ => None,
            })
            .collect();
        assert_eq!(numbers.len(), 2);
        assert_eq!(numbers[0].0, Glyph::Tuplet5);
        assert_eq!(numbers[1].0, Glyph::Tuplet3);
        // The outer number above the inner one's.
        assert!(numbers[1].1 < numbers[0].1 - 1.0, "{numbers:?}");
        // Spans widened: the inner beat now reaches the outer bracket.
        let top = spans[1].map_or(0.0, |span| span.top);
        assert!(top < numbers[1].1, "{top}");
        // A beamed group without marks: the number alone.
        items.clear();
        let mut spans: Vec<Option<TupletSpan>> = spans_of();
        draw_tuplets(
            &font,
            &[PlannedTuplet::plain(3, 2, vec![0, 1])],
            &[vec![0, 1]],
            &mut spans,
            &|_| false,
            &mut items,
        );
        assert_eq!(lines(&items), 0);
        assert_eq!(items.len(), 1);
        Ok(())
    }

    fn spans_of() -> Vec<Option<TupletSpan>> {
        spans().into_iter().map(Some).collect()
    }
}
