//! Phase 4: beams across barlines (one beam, or split by a system break),
//! nested tuplets and how they show, and three or four voices in a column.

mod common;

use common::{TestResult, musicxml, score};
use guitarpro::convert::optimized::score_partwise_to_loaded_score;
use guitarpro::model::musicxml::ScorePartwise;
use guitarpro::model::optimized::LoadedScore;
use guitarpro::model::optimized::display::{DisplayHintKind, LayoutFile};
use renderer::scene::Item;
use renderer::{Glyph, LayoutMode, RenderOptions, Scene, SmuflFont, layout_scene};

fn scene(loaded: &LoadedScore, options: &RenderOptions) -> TestResult<Scene> {
    Ok(layout_scene(loaded, &SmuflFont::bravura()?, options)?)
}

/// Every bar of the fixture on one wide line, or broken where asked.
fn wide() -> RenderOptions {
    RenderOptions {
        layout: LayoutMode::Continuous { width: Some(200.0) },
        ..RenderOptions::default()
    }
}

/// The left and right x of each filled shape (beams) in some items.
fn beams(items: &[Item]) -> Vec<(f32, f32)> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Shape { path } => path
                .bounds()
                .map(|bounds| (bounds.south_west.x, bounds.north_east.x)),
            _ => None,
        })
        .collect()
}

/// The x and y of each glyph `wanted` in some items.
fn glyphs_at(items: &[Item], wanted: Glyph) -> Vec<(f32, f32)> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Glyph { glyph, at } if *glyph == wanted => Some((at.x, at.y)),
            _ => None,
        })
        .collect()
}

fn leftmost(items: &[Item], glyph: Glyph) -> f32 {
    glyphs_at(items, glyph)
        .iter()
        .map(|(x, _)| *x)
        .fold(f32::INFINITY, f32::min)
}

#[test]
fn a_beam_crosses_the_barline() -> TestResult {
    let loaded = musicxml("beams-across-barlines.xml")?;
    let scene = scene(&loaded, &wide())?;
    assert_eq!(scene.systems.len(), 1);
    let bars = &scene.systems[0].bars;
    // Bar 1 draws the beam it begins, past bar 2's first note.
    let first = beams(&bars[0].items);
    assert_eq!(first.len(), 1);
    assert!(first[0].1 > leftmost(&bars[1].items, Glyph::NoteheadBlack));
    assert!(beams(&bars[1].items).is_empty());
    // Bar 3's last eighth and bar 4's first: one beam, no flag; bar 4's
    // second eighth alone keeps its flag.
    assert_eq!(beams(&bars[2].items).len(), 1);
    assert!(beams(&bars[3].items).is_empty());
    let flags: usize = bars
        .iter()
        .map(|bar| {
            glyphs_at(&bar.items, Glyph::Flag8thUp).len()
                + glyphs_at(&bar.items, Glyph::Flag8thDown).len()
        })
        .sum();
    assert_eq!(flags, 1);
    Ok(())
}

#[test]
fn a_system_break_splits_the_beam() -> TestResult {
    let mut loaded = musicxml("beams-across-barlines.xml")?;
    let mut layout = LayoutFile::new(0, Vec::new());
    layout.add_break(3, DisplayHintKind::SystemBreak);
    loaded.layout = Some(layout);
    let scene = scene(&loaded, &wide())?;
    assert_eq!(scene.systems.len(), 2);
    // To the end of the first system…
    let (end_system, next_system) = (&scene.systems[0], &scene.systems[1]);
    let tail = beams(&end_system.bars[2].items);
    assert_eq!(tail.len(), 1);
    assert!((tail[0].1 - end_system.width).abs() < 0.01, "{tail:?}");
    // …and on from the next one's music start.
    let head = beams(&next_system.bars[0].items);
    assert_eq!(head.len(), 1);
    assert!(
        (head[0].0 - next_system.music_start).abs() < 0.01,
        "{head:?}"
    );
    Ok(())
}

#[test]
fn a_beam_to_a_bar_not_drawn_stays_in_its_bar() -> TestResult {
    let loaded = musicxml("beams-across-barlines.xml")?;
    let options = RenderOptions {
        bar_count: Some(1),
        ..wide()
    };
    let scene = scene(&loaded, &options)?;
    let bar = &scene.systems[0].bars[0].items;
    let drawn = beams(bar);
    // Its two eighths beamed together, the beam ending at the second.
    assert_eq!(drawn.len(), 1);
    let last_head = glyphs_at(bar, Glyph::NoteheadBlack)
        .iter()
        .map(|(x, _)| *x)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(drawn[0].1 < last_head + 2.0, "{drawn:?}");
    Ok(())
}

#[test]
fn nested_tuplets_stack_outward() -> TestResult {
    let scene = scene(&musicxml("23d-Tuples-Nested.xml")?, &wide())?;
    let bar = &scene.systems[0].bars[0].items;
    let three = glyphs_at(bar, Glyph::Tuplet3);
    let five = glyphs_at(bar, Glyph::Tuplet5);
    assert_eq!((three.len(), five.len()), (1, 1));
    // Stems down, tuplets below: the outer 3 under the inner 5.
    assert!(three[0].1 > five[0].1 + 1.0, "{three:?} {five:?}");
    Ok(())
}

#[test]
fn tuplets_show_as_the_file_says() -> TestResult {
    let scene = scene(&musicxml("23b-Tuples-Styles.xml")?, &wide())?;
    let all: Vec<&Item> = scene
        .systems
        .iter()
        .flat_map(|system| system.bars.iter().flat_map(|bar| &bar.items))
        .collect();
    let count = |wanted: Glyph| {
        all.iter()
            .filter(|item| matches!(item, Item::Glyph { glyph, .. } if *glyph == wanted))
            .count()
    };
    // "3:2" (and one "4:3") where asked.
    assert_eq!(count(Glyph::TupletColon), 10);
    // Some tuplets show no number: fewer numbers than tuplets.
    let numbers = count(Glyph::Tuplet3) + count(Glyph::Tuplet4) + count(Glyph::Tuplet1);
    assert!(numbers < 17, "{numbers}");
    Ok(())
}

#[test]
fn four_voices_keep_apart() -> TestResult {
    let scene = scene(&score("multivoices.gp")?, &common::base())?;
    let bar = &scene.systems[0].bars[0].items;
    // Three half-note chords (voices 2 to 4) at each of two beats, side by
    // side: voice 3 right of voice 1, voices 2 and 4 right of them.
    let mut columns: Vec<i32> = glyphs_at(bar, Glyph::NoteheadHalf)
        .iter()
        .map(|(x, _)| (x * 10.0).round() as i32)
        .collect();
    columns.sort_unstable();
    columns.dedup();
    assert_eq!(columns.len(), 6, "{columns:?}");
    Ok(())
}

/// A 4/4 bar of four voices: rests in voices 1 and 3 (stems up), notes in
/// 2 and 4 (stems down); a whole each, or two halves.
fn four_voice_rests(halves: bool) -> TestResult<LoadedScore> {
    let (count, duration, kind) = if halves {
        (2, 2, "half")
    } else {
        (1, 4, "whole")
    };
    let voice = |voice: u8, rest: bool| {
        let pitch = if rest {
            "<rest/>"
        } else {
            "<pitch><step>D</step><octave>4</octave></pitch>"
        };
        format!(
            "<note>{pitch}<duration>{duration}</duration><voice>{voice}</voice>\
             <type>{kind}</type></note>"
        )
        .repeat(count)
    };
    let backup = "<backup><duration>4</duration></backup>";
    let xml = format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>A</part-name>\
         </score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes>\
         <divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time>\
         <clef><sign>G</sign><line>2</line></clef></attributes>\
         {}{backup}{}{backup}{}{backup}{}</measure></part></score-partwise>",
        voice(1, true),
        voice(2, false),
        voice(3, true),
        voice(4, false),
    );
    let partwise: ScorePartwise = quick_xml::de::from_str(&xml)?;
    Ok(score_partwise_to_loaded_score(&partwise))
}

/// Rests `glyph` of a bar, by column (x): each column's rests one above the
/// other, not overlapping; returns how many.
fn rests_apart(halves: bool, glyph: Glyph) -> TestResult<usize> {
    let loaded = four_voice_rests(halves)?;
    let font = SmuflFont::bravura()?;
    let scene = layout_scene(&loaded, &font, &common::base())?;
    let bar = &scene.systems[0].bars[0].items;
    let mut rests: Vec<(f32, f32, f32)> = bar
        .iter()
        .filter(|item| matches!(item, Item::Glyph { glyph: found, .. } if *found == glyph))
        .map(|item| {
            let bounds = item.bounds(&font);
            (
                bounds.south_west.x,
                bounds.south_west.y,
                bounds.north_east.y,
            )
        })
        .collect();
    rests.sort_by(|one, other| one.0.total_cmp(&other.0).then(one.1.total_cmp(&other.1)));
    for pair in rests.windows(2) {
        let (upper, lower) = (pair[0], pair[1]);
        if (upper.0 - lower.0).abs() < 0.01 {
            assert!(upper.2 <= lower.1 + 0.01, "{upper:?} {lower:?}");
        }
    }
    Ok(rests.len())
}

#[test]
fn a_third_voice_rest_goes_further_out() -> TestResult {
    assert_eq!(rests_apart(true, Glyph::RestHalf)?, 4);
    assert_eq!(rests_apart(false, Glyph::RestWhole)?, 2);
    Ok(())
}
