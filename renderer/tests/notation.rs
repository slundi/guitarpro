//! Notation drawn from real files: beams, voices, ties, grace notes,
//! tuplets, key changes, barline styles and Guitar Pro clefs.

mod common;

use common::{TestResult, musicxml, render, score};
use guitarpro::model::optimized::LoadedScore;
use renderer::scene::Item;
use renderer::{Glyph, RenderOptions, Scene, SmuflFont, layout_scene};

fn scene(loaded: &LoadedScore, options: &RenderOptions) -> TestResult<Scene> {
    Ok(layout_scene(loaded, &SmuflFont::bravura()?, options)?)
}

fn items(scene: &Scene) -> impl Iterator<Item = &Item> {
    scene.systems.iter().flat_map(|system| {
        system
            .items
            .iter()
            .chain(system.bars.iter().flat_map(|bar| &bar.items))
    })
}

fn glyphs(scene: &Scene) -> Vec<Glyph> {
    items(scene)
        .filter_map(|item| match item {
            Item::Glyph { glyph, .. } | Item::Scaled { glyph, .. } => Some(*glyph),
            _ => None,
        })
        .collect()
}

fn count(scene: &Scene, wanted: Glyph) -> usize {
    glyphs(scene)
        .iter()
        .filter(|glyph| **glyph == wanted)
        .count()
}

fn shapes(items: &[Item]) -> usize {
    items
        .iter()
        .filter(|item| matches!(item, Item::Shape { .. }))
        .count()
}

#[test]
fn eighths_and_sixteenths_are_beamed() -> TestResult {
    let scene = scene(
        &score("beams-stems-ledger-lines.gp5")?,
        &RenderOptions::default(),
    )?;
    // 12/8 in four groups of eighth, two sixteenths, eighth: no flag left.
    assert_eq!(count(&scene, Glyph::Flag8thUp), 0);
    assert_eq!(count(&scene, Glyph::Flag16thUp), 0);
    // A primary beam and a 16th beam per group.
    assert_eq!(shapes(&scene.systems[0].bars[0].items), 8);
    Ok(())
}

#[test]
fn two_voices_share_columns() -> TestResult {
    let loaded = score("Voices.gp5")?;
    let scene = scene(&loaded, &RenderOptions::default())?;
    let bar = &scene.systems[0].bars[0].items;
    // Four quarters and three dotted notes: seven heads.
    let heads = bar
        .iter()
        .filter(|item| {
            matches!(
                item,
                Item::Glyph {
                    glyph: Glyph::NoteheadBlack,
                    ..
                }
            )
        })
        .count();
    assert_eq!(heads, 7);
    // Stems both ways: some end above their start, some below.
    let stems: Vec<(f32, f32)> = bar
        .iter()
        .filter_map(|item| match item {
            Item::Line {
                from,
                to,
                thickness,
            } if from.x == to.x && *thickness < 0.2 => Some((from.y, to.y)),
            _ => None,
        })
        .collect();
    assert!(stems.iter().any(|(from, to)| to < from));
    assert!(stems.iter().any(|(from, to)| to > from));
    // The last bar's rests move apart, off the middle line.
    let rests: Vec<f32> = scene.systems[0].bars[2]
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Glyph {
                glyph: Glyph::RestQuarter,
                at,
            } => Some(at.y),
            _ => None,
        })
        .collect();
    assert!(rests.iter().any(|y| *y < 2.0) && rests.iter().any(|y| *y > 2.0));
    Ok(())
}

#[test]
fn ties_within_across_and_open() -> TestResult {
    // A whole note tied over the barline.
    let tied = scene(
        &musicxml("33b-Spanners-Tie.xml")?,
        &RenderOptions::default(),
    )?;
    assert_eq!(shapes(&tied.systems[0].bars[0].items), 1);
    // In SVG: a filled path of its own, not a glyph.
    assert!(render(&musicxml("33b-Spanners-Tie.xml")?, 2)?.contains("    <path d=\"M "));
    // Ties not ended, and one over the line break (four bars a line).
    let open = scene(
        &musicxml("33i-Ties-NotEnded.xml")?,
        &RenderOptions::default(),
    )?;
    let first: usize = open.systems[0]
        .bars
        .iter()
        .map(|bar| shapes(&bar.items))
        .sum();
    assert!(first >= 3, "{first}");
    assert_eq!(shapes(&open.systems[1].bars[0].items), 1);
    // Every tie goes from left to right inside its system.
    for system in &open.systems {
        let font = SmuflFont::bravura()?;
        for item in system.bars.iter().flat_map(|bar| &bar.items) {
            if let Item::Shape { .. } = item {
                let bounds = item.bounds(&font);
                assert!(bounds.south_west.x >= 0.0 && bounds.north_east.x <= system.width);
            }
        }
    }
    Ok(())
}

#[test]
fn grace_notes_are_small_and_slashed() -> TestResult {
    let scene = scene(&musicxml("24a-GraceNotes.xml")?, &RenderOptions::default())?;
    let small = items(&scene)
        .filter(|item| matches!(item, Item::Scaled { glyph: Glyph::NoteheadBlack, scale, .. } if *scale < 1.0))
        .count();
    assert!(small >= 10, "{small}");
    // Guitar Pro grace notes: a GP5 grace effect and GP7 grace beats.
    for name in ["grace.gp5", "grace-before-beat.gp", "grace-on-beat.gp"] {
        let scene = scene_of(name)?;
        assert!(
            items(&scene).any(|item| matches!(item, Item::Scaled { .. })),
            "{name}"
        );
    }
    Ok(())
}

fn scene_of(name: &str) -> TestResult<Scene> {
    scene(&score(name)?, &RenderOptions::default())
}

#[test]
fn tuplets_show_their_number() -> TestResult {
    let scene = scene(&musicxml("23a-Tuples.xml")?, &RenderOptions::default())?;
    for glyph in [
        Glyph::Tuplet3,
        Glyph::Tuplet4,
        Glyph::Tuplet6,
        Glyph::Tuplet7,
    ] {
        assert!(count(&scene, glyph) > 0, "{glyph} missing");
    }
    // Beamed GP triplets: a number.
    assert!(count(&scene_of("dotted-tuplets.gp5")?, Glyph::Tuplet3) >= 2);
    Ok(())
}

#[test]
fn key_changes_cancel_with_naturals() -> TestResult {
    let scene = scene(
        &musicxml("13e-KeySignatures-Cancel.xml")?,
        &RenderOptions::default(),
    )?;
    // 3 sharps → 5 flats: 3 naturals; → 3 flats: 2; → 2 sharps: 3;
    // → 2 flats: 2; and the C♮ notes of the first and fourth bars.
    assert_eq!(count(&scene, Glyph::AccidentalNatural), 12);
    Ok(())
}

#[test]
fn barline_styles_from_the_font() -> TestResult {
    let scene = scene(&musicxml("46a-Barlines.xml")?, &RenderOptions::default())?;
    for glyph in [
        Glyph::BarlineDotted,
        Glyph::BarlineDashed,
        Glyph::BarlineTick,
    ] {
        assert_eq!(count(&scene, glyph), 1, "{glyph}");
    }
    Ok(())
}

#[test]
fn guitar_pro_clefs() -> TestResult {
    // GP7 bar clefs, piano: plain treble, then 8vb, 8va, 15ma, bass, alto,
    // tenor.
    let scene = scene_of("clefs.gp")?;
    let found = glyphs(&scene);
    for glyph in [
        Glyph::GClef,
        Glyph::GClef8vb,
        Glyph::GClef8va,
        Glyph::GClef15ma,
        Glyph::FClef,
        Glyph::CClefChange,
    ] {
        assert!(found.contains(&glyph), "{glyph} missing");
    }
    assert_eq!(count(&scene, Glyph::GClef8vb), 1);
    // A GP7 guitar (Transpose octave −1): treble 8vb.
    assert!(glyphs(&scene_of("keysig.gp")?).contains(&Glyph::GClef8vb));
    // A GP5 track with a piano sound: as given.
    let piano = glyphs(&scene_of("grace.gp5")?);
    assert!(piano.contains(&Glyph::GClef) && !piano.contains(&Glyph::GClef8vb));
    Ok(())
}
