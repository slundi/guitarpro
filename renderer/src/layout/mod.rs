//! A staff plan → a scene: bars side by side at fixed spacing, a fixed
//! number of bars per system, systems stacked without overlapping.

mod chord;
mod signs;

use guitarpro::model::optimized::track::MeasureRepeatKind;

use crate::prepare::{BarContent, PlannedBar, StaffPlan};
use crate::scene::{BarScene, Item, Scene, SystemScene};
use crate::smufl::{Glyph, Point, SmuflFont};

/// Space around the music, in staff spaces.
const PAGE_MARGIN: f32 = 1.0;
/// Space between one system's lowest item and the next one's highest.
const SYSTEM_GAP: f32 = 2.5;
/// Space before a system's clef.
const CLEF_MARGIN: f32 = 0.5;
/// Space after the clef, the key and the time signature.
const SIGN_GAP: f32 = 0.8;
/// Space after a barline before the bar's first beat.
const BAR_PADDING: f32 = 1.0;
/// Space a bar's last beat keeps before the barline.
const BAR_END_PADDING: f32 = 0.5;
/// Space between a barline and a clef, key or time change after it.
const CHANGE_MARGIN: f32 = 0.6;
/// The narrowest bar (whole-bar rests and repeat signs are centred in it).
const MIN_BAR_WIDTH: f32 = 5.0;

pub(crate) fn layout(plan: &StaffPlan, font: &SmuflFont, bars_per_system: u16) -> Scene {
    let per_system = usize::from(bars_per_system.max(1));
    let mut scene = Scene::default();
    let mut cursor_y = PAGE_MARGIN;
    for bars in plan.bars.chunks(per_system) {
        let mut system = layout_system(bars, font);
        let (top, bottom) = system.vertical_extent(font);
        system.origin = Point::new(PAGE_MARGIN, cursor_y - top);
        cursor_y = system.origin.y + bottom + SYSTEM_GAP;
        scene.width = scene.width.max(system.width + 2.0 * PAGE_MARGIN);
        scene.systems.push(system);
    }
    scene.height = cursor_y - SYSTEM_GAP + PAGE_MARGIN;
    scene
}

fn layout_system(bars: &[PlannedBar], font: &SmuflFont) -> SystemScene {
    let mut system = SystemScene::default();
    let Some(first) = bars.first() else {
        return system;
    };
    let mut x = CLEF_MARGIN;
    x += signs::clef(font, first.clef, false, x, &mut system.items) + SIGN_GAP;
    let key = signs::key(font, first.clef, first.key_fifths, x, &mut system.items);
    if key > 0.0 {
        x += key + SIGN_GAP;
    }
    if first.time_changed {
        x += signs::time(font, first.time, x, &mut system.items) + SIGN_GAP;
    }

    for (position, bar) in bars.iter().enumerate() {
        let mut scene = BarScene {
            index: bar.index,
            items: Vec::new(),
        };
        x = layout_bar(bar, position == 0, font, x, &mut scene.items);
        system.bars.push(scene);
    }

    let thickness = font.engraving_defaults().staff_line_thickness;
    for line in 0..5 {
        let y = line as f32;
        system.items.insert(
            0,
            Item::Line {
                from: Point::new(0.0, y),
                to: Point::new(x, y),
                thickness,
            },
        );
    }
    system.width = x;
    system
}

/// Lays a bar out from `x` (just after the previous barline, or the
/// system's start signs); returns the x after its right barline.
fn layout_bar(
    bar: &PlannedBar,
    opens_system: bool,
    font: &SmuflFont,
    start: f32,
    items: &mut Vec<Item>,
) -> f32 {
    let mut x = start;
    if !opens_system {
        if bar.clef_changed {
            x += signs::clef(font, bar.clef, true, x + CHANGE_MARGIN, items)
                + CHANGE_MARGIN
                + SIGN_GAP;
        }
        if bar.key_changed {
            let key = signs::key(font, bar.clef, bar.key_fifths, x + CHANGE_MARGIN, items);
            if key > 0.0 {
                x += key + CHANGE_MARGIN + SIGN_GAP;
            }
        }
        if bar.time_changed {
            x += signs::time(font, bar.time, x + CHANGE_MARGIN, items) + CHANGE_MARGIN + SIGN_GAP;
        }
    }
    if bar.repeat_open {
        x += signs::repeat_open(font, x, items);
    }
    let content_start = x;
    x += if opens_system { 0.0 } else { BAR_PADDING };

    match &bar.content {
        BarContent::Beats(beats) => {
            for beat in beats {
                let mut layout = if beat.notes.is_empty() {
                    chord::rest(font, beat.value, beat.dots, 0.0)
                } else {
                    chord::chord(font, beat, bar.clef, 0.0)
                };
                // Room for what goes left of the head (accidentals).
                x += layout.left;
                for item in &mut layout.items {
                    item.shift_x(x);
                }
                items.extend(layout.items);
                x += chord::spacing(beat.value, beat.dots).max(layout.right + 0.4);
            }
            x += BAR_END_PADDING;
            x = x.max(content_start + MIN_BAR_WIDTH);
        }
        BarContent::Rest => {
            let end = content_start + MIN_BAR_WIDTH;
            centred(font, Glyph::RestWhole, 1.0, content_start, end, items);
            x = end;
        }
        BarContent::Repeat(kind) => {
            let glyph = match kind {
                MeasureRepeatKind::Single => Glyph::Repeat1Bar,
                MeasureRepeatKind::Double => Glyph::Repeat2Bars,
                MeasureRepeatKind::Fourth => Glyph::Repeat4Bars,
                MeasureRepeatKind::Slash => Glyph::RepeatBarSlash,
            };
            let end = content_start + MIN_BAR_WIDTH;
            centred(font, glyph, 2.0, content_start, end, items);
            x = end;
        }
    }
    x + signs::barline(
        font,
        bar.right_barline,
        bar.repeat_close,
        bar.last,
        x,
        items,
    )
}

fn centred(font: &SmuflFont, glyph: Glyph, y: f32, start: f32, end: f32, items: &mut Vec<Item>) {
    let width = signs::glyph_width(font, glyph, 1.0);
    items.push(Item::Glyph {
        glyph,
        at: Point::new((start + end - width) / 2.0, y),
    });
}
