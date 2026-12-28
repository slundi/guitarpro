//! Measure-repeat signs: the file's, and those found with `detect_repeats`.

mod common;

use common::{TestResult, score};
use guitarpro::model::optimized::LoadedScore;
use guitarpro::model::optimized::track::{MeasureRepeat, MeasureRepeatKind};
use renderer::scene::{Item, Scene};
use renderer::{Glyph, RenderOptions, SmuflFont, StaffChoice, layout_scene};

const BARS: u16 = 8;

fn options(bars_per_system: u16) -> RenderOptions {
    RenderOptions {
        bar_count: Some(BARS),
        bars_per_system: Some(bars_per_system),
        staves: StaffChoice::Score,
        ..common::base()
    }
}

/// Where `glyph` is drawn, as (system, bar in it).
fn places(scene: &Scene, wanted: Glyph) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (system, drawn) in scene.systems.iter().enumerate() {
        for (bar, content) in drawn.bars.iter().enumerate() {
            found.extend(content.items.iter().filter_map(|item| match item {
                Item::Glyph { glyph, .. } if *glyph == wanted => Some((system, bar)),
                _ => None,
            }));
        }
    }
    found
}

/// `keysig.gp5` (no two of its first bars alike) with `marks` (bar, GP6–7
/// simile mark) on bars emptied of their notes.
fn marked(marks: &[(usize, &str)]) -> TestResult<LoadedScore> {
    let mut loaded = score("keysig.gp5")?;
    let track = &mut loaded.score.tracks[0];
    for &(bar, mark) in marks {
        if let Some(data) = track.measures.values_mut().nth(bar) {
            data.voices.clear();
            data.gp_simile_mark = Some(mark.to_owned());
        }
    }
    Ok(loaded)
}

#[test]
fn draws_a_file_simile_mark() -> TestResult {
    let loaded = marked(&[(1, "Simple")])?;
    let scene = layout_scene(&loaded, &SmuflFont::bravura()?, &options(4))?;
    assert_eq!(places(&scene, Glyph::Repeat1Bar), vec![(0, 1)]);
    Ok(())
}

#[test]
fn two_bars_share_one_sign_on_their_barline() -> TestResult {
    let loaded = marked(&[(2, "FirstOfDouble"), (3, "SecondOfDouble")])?;
    let font = SmuflFont::bravura()?;
    let scene = layout_scene(&loaded, &font, &options(4))?;
    assert_eq!(places(&scene, Glyph::Repeat2Bars), vec![(0, 2)]);
    assert!(places(&scene, Glyph::TimeSig2).contains(&(0, 2)));
    // Three bars a line would part them: the line ends before the pair.
    let scene = layout_scene(&loaded, &font, &options(3))?;
    assert_eq!(scene.systems[0].bars.len(), 2);
    assert_eq!(places(&scene, Glyph::Repeat2Bars), vec![(1, 0)]);
    Ok(())
}

#[test]
fn four_bars_share_one_sign() -> TestResult {
    let mut loaded = score("keysig.gp5")?;
    for data in loaded.score.tracks[0].measures.values_mut().skip(4).take(4) {
        data.voices.clear();
        data.repeat = Some(MeasureRepeat {
            kind: MeasureRepeatKind::Fourth,
        });
    }
    let scene = layout_scene(&loaded, &SmuflFont::bravura()?, &options(8))?;
    assert_eq!(places(&scene, Glyph::Repeat4Bars), vec![(0, 5)]);
    Ok(())
}

/// Bars 2 and 3 made copies of bar 1: written out unless asked.
#[test]
fn detects_repeats_when_asked() -> TestResult {
    let mut loaded = score("keysig.gp5")?;
    let copies = [score("keysig.gp5")?, score("keysig.gp5")?];
    for (mut source, target) in copies.into_iter().zip(1u16..) {
        let index = guitarpro::model::optimized::global::MeasureIndex(target);
        let first = guitarpro::model::optimized::global::MeasureIndex(0);
        if let Some(data) = source.score.tracks[0].measures.remove(&first) {
            loaded.score.tracks[0].measures.insert(index, data);
        }
        if let Some(measure) = loaded.score.timeline.get_mut(usize::from(target)) {
            measure.key_signature = None;
            measure.time_signature = None;
        }
    }
    let font = SmuflFont::bravura()?;
    let written = layout_scene(&loaded, &font, &options(4))?;
    assert!(places(&written, Glyph::Repeat1Bar).is_empty());

    let detect = RenderOptions {
        detect_repeats: true,
        ..options(4)
    };
    let scene = layout_scene(&loaded, &font, &detect)?;
    assert_eq!(places(&scene, Glyph::Repeat1Bar), vec![(0, 1), (0, 2)]);
    // The bar they repeat isn't drawn: the first one drawn is written out.
    let from_second = RenderOptions {
        first_bar: 1,
        ..detect
    };
    let scene = layout_scene(&loaded, &font, &from_second)?;
    assert_eq!(places(&scene, Glyph::Repeat1Bar), vec![(0, 1)]);
    Ok(())
}
