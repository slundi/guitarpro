//! The tab: which staves are shown, fret numbers, the tab under the score
//! with a bracket and shared barlines, tied notes, and the tab's rhythm.

mod common;

use common::{TestResult, musicxml, score};
use guitarpro::model::optimized::LoadedScore;
use renderer::scene::{Item, StaffKind, SystemScene, TextStyle};
use renderer::{
    Glyph, RenderOptions, Scene, SmuflFont, StaffChoice, TabRhythm, TabStems, layout_scene,
};

fn scene(loaded: &LoadedScore, options: &RenderOptions) -> TestResult<Scene> {
    Ok(layout_scene(loaded, &SmuflFont::bravura()?, options)?)
}

fn options(bars: u16) -> RenderOptions {
    RenderOptions {
        bar_count: Some(bars),
        ..common::base()
    }
}

fn items(system: &SystemScene) -> impl Iterator<Item = &Item> {
    system
        .items
        .iter()
        .chain(system.bars.iter().flat_map(|bar| &bar.items))
}

/// The fret numbers.
fn texts(scene: &Scene) -> Vec<String> {
    scene
        .systems
        .iter()
        .flat_map(items)
        .filter_map(|item| match item {
            Item::Text { text, style, .. } if *style == TextStyle::Digits => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn has_glyph(scene: &Scene, wanted: Glyph) -> bool {
    scene.systems.iter().flat_map(items).any(|item| {
        matches!(item, Item::Glyph { glyph, .. } | Item::Scaled { glyph, .. } if *glyph == wanted)
    })
}

fn kinds(scene: &Scene) -> Vec<StaffKind> {
    scene.systems[0]
        .staves
        .iter()
        .map(|staff| staff.kind)
        .collect()
}

/// Vertical lines (stems, barlines) wholly between `top` and `bottom`.
fn verticals_within(system: &SystemScene, top: f32, bottom: f32) -> usize {
    items(system)
        .filter(|item| match item {
            Item::Line { from, to, .. } => {
                from.x == to.x
                    && from.y.min(to.y) >= top - 0.001
                    && from.y.max(to.y) <= bottom + 0.001
            }
            _ => false,
        })
        .count()
}

#[test]
fn guitar_pro_tracks_show_score_and_tab() -> TestResult {
    let loaded = score("keysig.gp5")?;
    let scene = scene(&loaded, &options(4))?;
    assert_eq!(kinds(&scene), vec![StaffKind::Score, StaffKind::Tab]);
    let system = &scene.systems[0];
    let tab = system.staves[1];
    assert_eq!((tab.lines, tab.spacing), (6, 1.5));
    // Under the staff, clear of its notes.
    assert!(tab.top >= 7.0);
    assert!(has_glyph(&scene, Glyph::N6stringTabClef));
    assert!(has_glyph(&scene, Glyph::BracketTop) && has_glyph(&scene, Glyph::BracketBottom));
    // A fret number for every note.
    let numbers = texts(&scene);
    assert!(!numbers.is_empty());
    assert!(numbers.iter().all(|text| text.parse::<u8>().is_ok()));
    // Barlines go through both staves.
    let through = items(system)
        .filter(|item| {
            matches!(item, Item::Line { from, to, .. }
                if from.x == to.x && from.y == 0.0 && (to.y - tab.bottom()).abs() < 0.001)
        })
        .count();
    assert!(through >= 4, "{through}");
    // No rhythm on the tab while the score shows it.
    assert_eq!(
        verticals_within(system, tab.top + 0.1, tab.bottom() + 6.0),
        0
    );
    Ok(())
}

#[test]
fn the_option_overrides_the_file() -> TestResult {
    let loaded = score("keysig.gp5")?;
    let score_only = scene(
        &loaded,
        &RenderOptions {
            staves: StaffChoice::Score,
            ..options(2)
        },
    )?;
    assert_eq!(kinds(&score_only), vec![StaffKind::Score]);
    assert!(texts(&score_only).is_empty());
    assert!(!has_glyph(&score_only, Glyph::BracketTop));

    let tab_only = scene(
        &loaded,
        &RenderOptions {
            staves: StaffChoice::Tab,
            ..options(2)
        },
    )?;
    assert_eq!(kinds(&tab_only), vec![StaffKind::Tab]);
    assert_eq!(tab_only.systems[0].staves[0].top, 0.0);
    assert!(!has_glyph(&tab_only, Glyph::GClef8vb));
    assert!(!has_glyph(&tab_only, Glyph::BracketTop));
    assert!(!texts(&tab_only).is_empty());

    // A part without strings keeps its standard staff only.
    let piano = musicxml("01a-Pitches-Pitches.xml")?;
    for staves in [StaffChoice::Both, StaffChoice::Tab] {
        let shown = scene(
            &piano,
            &RenderOptions {
                staves,
                ..options(2)
            },
        )?;
        assert_eq!(kinds(&shown), vec![StaffKind::Score]);
    }
    Ok(())
}

/// The score with its first track's Guitar Pro 3–5 settings flags set.
fn with_flags(mut loaded: LoadedScore, flags: &str) -> LoadedScore {
    if let Some(identification) = loaded.score.metadata.identification.as_mut() {
        for (name, value) in &mut identification.miscellaneous {
            if name == "gp.track.0.settings_flags" {
                *value = flags.to_string();
            }
        }
    }
    loaded
}

#[test]
fn guitar_pro_5_track_flags() -> TestResult {
    // 0x01 shows the tab, 0x02 the standard notation.
    let notation = with_flags(score("keysig.gp5")?, "2");
    assert_eq!(
        kinds(&scene(&notation, &options(2))?),
        vec![StaffKind::Score]
    );
    let tab = with_flags(score("keysig.gp5")?, "1");
    assert_eq!(kinds(&scene(&tab, &options(2))?), vec![StaffKind::Tab]);
    // Neither: the standard staff.
    let neither = with_flags(score("keysig.gp5")?, "0");
    assert_eq!(
        kinds(&scene(&neither, &options(2))?),
        vec![StaffKind::Score]
    );
    // The option still wins.
    let both = scene(
        &notation,
        &RenderOptions {
            staves: StaffChoice::Both,
            ..options(2)
        },
    )?;
    assert_eq!(kinds(&both), vec![StaffKind::Score, StaffKind::Tab]);
    // A drum track (no strings, notation only in this file) never gets one.
    let drums = scene(
        &score("001_Funky_Guy.gp5")?,
        &RenderOptions {
            tracks: vec![1],
            staves: StaffChoice::Both,
            ..options(2)
        },
    )?;
    assert_eq!(kinds(&drums), vec![StaffKind::Score]);
    Ok(())
}

#[test]
fn tied_notes_on_tab() -> TestResult {
    // Bar 1 ends with a note tied into bar 2.
    let loaded = score("tuplets2.gpx")?;
    let one_line = scene(
        &loaded,
        &RenderOptions {
            bars_per_system: Some(2),
            ..options(2)
        },
    )?;
    let two_lines = scene(
        &loaded,
        &RenderOptions {
            bars_per_system: Some(1),
            ..options(2)
        },
    )?;
    let in_line = texts(&one_line);
    let at_start = texts(&two_lines);
    // Hidden on the same line; in parentheses at the next line's start.
    assert!(in_line.iter().all(|text| !text.starts_with('(')));
    assert_eq!(at_start.len(), in_line.len() + 1);
    assert_eq!(
        at_start.iter().filter(|text| text.starts_with('(')).count(),
        1
    );
    Ok(())
}

#[test]
fn rhythm_on_the_tab() -> TestResult {
    let loaded = score("Duration.gp3")?;
    // Auto: with the score hidden, stems below the tab.
    let tab_only = scene(
        &loaded,
        &RenderOptions {
            staves: StaffChoice::Tab,
            ..options(3)
        },
    )?;
    let system = &tab_only.systems[0];
    let tab = system.staves[0];
    assert!(verticals_within(system, tab.bottom() + 0.1, tab.bottom() + 4.0) > 4);

    // Never: no stems.
    let never = scene(
        &loaded,
        &RenderOptions {
            staves: StaffChoice::Tab,
            tab_rhythm: TabRhythm::Never,
            ..options(3)
        },
    )?;
    let system = &never.systems[0];
    assert_eq!(
        verticals_within(system, tab.bottom() + 0.1, tab.bottom() + 4.0),
        0
    );

    // Always, above: stems over the tab, under the score's notes.
    let above = scene(
        &loaded,
        &RenderOptions {
            staves: StaffChoice::Both,
            tab_rhythm: TabRhythm::Always,
            tab_stems: TabStems::Above,
            ..options(3)
        },
    )?;
    let system = &above.systems[0];
    let tab = system.staves[1];
    assert!(verticals_within(system, tab.top - 4.0, tab.top - 0.1) > 4);

    // Through: stems start inside the tab, under notes on upper strings.
    let through = scene(
        &score("tuplets2.gpx")?,
        &RenderOptions {
            staves: StaffChoice::Tab,
            tab_stems: TabStems::Through,
            first_bar: 1,
            ..options(1)
        },
    )?;
    let system = &through.systems[0];
    let tab = system.staves[0];
    let inside = items(system)
        .filter(|item| {
            matches!(item, Item::Line { from, to, .. }
                if from.x == to.x && from.y < tab.bottom() && to.y > tab.bottom() + 1.0)
        })
        .count();
    assert!(inside > 4, "{inside}");
    Ok(())
}

#[test]
fn tab_rests_and_beams_when_shown() -> TestResult {
    let loaded = score("beams-stems-ledger-lines.gp5")?;
    let tab_only = scene(
        &loaded,
        &RenderOptions {
            staves: StaffChoice::Tab,
            ..options(1)
        },
    )?;
    let beams = tab_only.systems[0]
        .bars
        .iter()
        .flat_map(|bar| &bar.items)
        .filter(|item| matches!(item, Item::Shape { .. }))
        .count();
    assert_eq!(beams, 8);
    let rests = score("rest-centered.gp5")?;
    let tab_rests = scene(
        &rests,
        &RenderOptions {
            staves: StaffChoice::Tab,
            ..options(3)
        },
    )?;
    assert!(has_glyph(&tab_rests, Glyph::RestWhole));
    Ok(())
}

#[test]
fn other_string_counts_and_spacing() -> TestResult {
    let bass = score("Demo v5.gp5")?;
    let scene_bass = scene(
        &bass,
        &RenderOptions {
            tracks: vec![3],
            tab_line_spacing: 2.0,
            ..options(2)
        },
    )?;
    let tab = scene_bass.systems[0].staves[1];
    assert_eq!((tab.lines, tab.spacing), (4, 2.0));
    assert!(has_glyph(&scene_bass, Glyph::N4stringTabClef));
    // Repeat dots on both staves.
    let dots = scene_bass.systems[0]
        .bars
        .iter()
        .flat_map(|bar| &bar.items)
        .filter(|item| {
            matches!(
                item,
                Item::Glyph {
                    glyph: Glyph::RepeatDot,
                    ..
                }
            )
        })
        .count();
    assert_eq!(dots % 4, 0);
    assert!(dots >= 4);
    let seven = score("fret-diagram.gp5")?;
    let scene_seven = scene(&seven, &options(2))?;
    assert_eq!(scene_seven.systems[0].staves[1].lines, 7);
    Ok(())
}
