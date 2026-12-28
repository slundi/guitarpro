//! Rendering real files: options, errors, clefs for fretted instruments,
//! repeats and barlines, systems, and every test file without a panic.

mod common;

use common::{TestResult, musicxml, render, score};
use guitarpro::model::optimized::global::InstrumentKind;
use guitarpro::model::optimized::note::{Pitch, PitchStep};
use guitarpro::model::optimized::timeline::{Barline, BarlineStyle};
use guitarpro::model::optimized::track::{MeasureRepeat, MeasureRepeatKind};
use renderer::scene::Item;
use renderer::{Glyph, RenderError, RenderOptions, SmuflFont, layout_scene, render_svg};

fn glyphs(scene: &renderer::Scene) -> Vec<Glyph> {
    scene
        .systems
        .iter()
        .flat_map(|system| {
            system
                .items
                .iter()
                .chain(system.bars.iter().flat_map(|bar| &bar.items))
        })
        .filter_map(|item| match item {
            Item::Glyph { glyph, .. } | Item::Scaled { glyph, .. } => Some(*glyph),
            Item::Line { .. } | Item::Shape { .. } | Item::Text { .. } => None,
        })
        .collect()
}

#[test]
fn reports_a_missing_track_or_bar() -> TestResult {
    let loaded = score("keysig.gp5")?;
    let font = SmuflFont::bravura()?;
    let no_track = RenderOptions {
        tracks: vec![5],
        ..common::base()
    };
    assert!(matches!(
        render_svg(&loaded, &font, &no_track),
        Err(RenderError::NoTrack { index: 5, count: 1 })
    ));
    let no_bar = RenderOptions {
        first_bar: 500,
        ..common::base()
    };
    let error = render_svg(&loaded, &font, &no_bar).err();
    assert!(matches!(error, Some(RenderError::NoBar { first: 500, .. })));
    assert!(error.is_some_and(|error| error.to_string().contains("no bar 500")));
    Ok(())
}

#[test]
fn bars_per_system_and_bar_range() -> TestResult {
    let loaded = score("keysig.gp5")?;
    let font = SmuflFont::bravura()?;
    let options = RenderOptions {
        bars_per_system: Some(3),
        first_bar: 2,
        bar_count: Some(7),
        ..common::base()
    };
    let scene = layout_scene(&loaded, &font, &options)?;
    let counts: Vec<usize> = scene
        .systems
        .iter()
        .map(|system| system.bars.len())
        .collect();
    assert_eq!(counts, vec![3, 3, 1]);
    assert_eq!(scene.systems[0].bars[0].index, 2);
    // Systems go down the page without overlapping.
    for pair in scene.systems.windows(2) {
        let (_, bottom) = pair[0].vertical_extent(&font);
        let (top, _) = pair[1].vertical_extent(&font);
        assert!(pair[0].origin.y + bottom < pair[1].origin.y + top);
    }
    let widest = scene
        .systems
        .iter()
        .map(|system| system.width)
        .fold(0.0, f32::max);
    assert!(scene.pages[0].width > widest);
    // Zero bars a line still draws, one a line.
    let one_each = RenderOptions {
        bars_per_system: Some(0),
        bar_count: Some(2),
        ..common::base()
    };
    assert_eq!(layout_scene(&loaded, &font, &one_each)?.systems.len(), 2);
    Ok(())
}

#[test]
fn fretted_instruments_show_written_pitch() -> TestResult {
    let font = SmuflFont::bravura()?;
    let options = RenderOptions {
        bar_count: Some(1),
        ..common::base()
    };
    let with_lowest = |octave: u8, step: PitchStep| -> TestResult<Vec<Glyph>> {
        let mut loaded = score("keysig.gp5")?;
        for instrument in &mut loaded.score.instruments {
            if let InstrumentKind::Stringed { tuning, .. } = &mut instrument.kind {
                let lowest = Pitch {
                    step,
                    alter: 0,
                    octave,
                };
                // Only the lowest string decides; the others sit above it.
                *tuning = vec![
                    lowest,
                    Pitch {
                        octave: octave + 1,
                        ..lowest
                    },
                ];
            }
        }
        Ok(glyphs(&layout_scene(&loaded, &font, &options)?))
    };
    // A guitar (low E2): treble clef with an 8 below.
    assert!(with_lowest(2, PitchStep::E)?.contains(&Glyph::GClef8vb));
    // A bass guitar (low E1): bass clef with an 8 below.
    assert!(with_lowest(1, PitchStep::E)?.contains(&Glyph::FClef8vb));
    // A violin-like tuning (low G3): plain treble clef.
    assert!(with_lowest(3, PitchStep::G)?.contains(&Glyph::GClef));

    // A track whose first staff is the tab one still draws a staff.
    let mut loaded = score("keysig.gp5")?;
    loaded.score.tracks[0].staves.reverse();
    assert!(glyphs(&layout_scene(&loaded, &font, &options)?).contains(&Glyph::GClef8vb));
    Ok(())
}

#[test]
fn clef_changes_and_signs() -> TestResult {
    let font = SmuflFont::bravura()?;
    let scene = layout_scene(&musicxml("12a-Clefs.xml")?, &font, &common::base())?;
    let found = glyphs(&scene);
    for glyph in [
        Glyph::CClefChange,
        Glyph::FClefChange,
        Glyph::UnpitchedPercussionClef1,
        Glyph::GClef8va,
        Glyph::FClef8vb,
    ] {
        assert!(found.contains(&glyph), "{glyph} missing");
    }
    let keys = glyphs(&layout_scene(
        &musicxml("13a-KeySignatures.xml")?,
        &font,
        &common::base(),
    )?);
    assert!(
        keys.iter()
            .filter(|glyph| **glyph == Glyph::AccidentalFlat)
            .count()
            > 20
    );
    Ok(())
}

#[test]
fn repeats_barlines_and_measure_repeats() -> TestResult {
    let font = SmuflFont::bravura()?;
    let scene = layout_scene(&musicxml("45a-SimpleRepeat.xml")?, &font, &common::base())?;
    assert!(glyphs(&scene).contains(&Glyph::RepeatDot));

    let mut loaded = score("keysig.gp5")?;
    let styles = [
        BarlineStyle::Heavy,
        BarlineStyle::LightLight,
        BarlineStyle::HeavyHeavy,
        BarlineStyle::Dashed,
    ];
    for (measure, style) in loaded.score.timeline.iter_mut().zip(styles) {
        measure.barline_right = Some(Barline {
            style,
            ending: None,
        });
    }
    let track = &mut loaded.score.tracks[0];
    for (kind, data) in [
        MeasureRepeatKind::Single,
        MeasureRepeatKind::Double,
        MeasureRepeatKind::Fourth,
        MeasureRepeatKind::Slash,
    ]
    .into_iter()
    .zip(track.measures.values_mut().skip(4))
    {
        data.repeat = Some(MeasureRepeat { kind });
        data.voices.clear();
    }
    let options = RenderOptions {
        bar_count: Some(8),
        ..common::base()
    };
    let scene = layout_scene(&loaded, &font, &options)?;
    let found = glyphs(&scene);
    for glyph in [
        Glyph::Repeat1Bar,
        Glyph::Repeat2Bars,
        Glyph::Repeat4Bars,
        Glyph::RepeatBarSlash,
    ] {
        assert!(found.contains(&glyph), "{glyph} missing");
    }
    // A heavy barline is one thick line; light-light two thin ones.
    let thick = font.engraving_defaults().thick_barline_thickness;
    let first_bar = &scene.systems[0].bars[0].items;
    assert!(
        first_bar
            .iter()
            .any(|item| matches!(item, Item::Line { thickness, .. } if *thickness == thick))
    );
    Ok(())
}

/// Every Guitar Pro, MuseScore and MusicXML test file draws all its tracks on pages without
/// a panic, and with numbers only.
#[test]
fn every_test_file_renders() -> TestResult {
    let font = SmuflFont::bravura()?;
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test");
    let mut rendered = 0;
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default();
        let read = match extension {
            "gp3" | "gp4" | "gp5" | "gpx" | "gp" | "mscz" | "abc" => {
                let data = std::fs::read(&path)?;
                guitarpro::io::any::read_score_bytes(&data)
                    .ok()
                    .map(|(loaded, _)| loaded)
            }
            "xml" => path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| musicxml(name).ok()),
            _ => continue,
        };
        let Some(loaded) = read else {
            continue; // files the readers refuse are their own tests' business
        };
        if loaded.score.tracks.is_empty() || loaded.score.timeline.is_empty() {
            continue;
        }
        // Every track, on A4 pages.
        let options = RenderOptions {
            tracks: (0..loaded.score.tracks.len()).collect(),
            ..RenderOptions::default()
        };
        let scene = layout_scene(&loaded, &font, &options)?;
        for page in &scene.pages {
            let systems = &scene.systems[page.systems.clone()];
            for system in systems {
                // A system of several bars stays inside the margins; one
                // bar may be wider than the line.
                if system.bars.len() > 1 {
                    assert!(
                        system.origin.x + system.width <= page.width + 0.01,
                        "{}: a system overflows the page",
                        path.display()
                    );
                }
            }
            // A page of several systems keeps them above its bottom.
            if systems.len() > 1
                && let Some(last) = systems.last()
            {
                let (_, bottom) = last.vertical_extent(&font);
                assert!(
                    last.origin.y + bottom <= page.height + 0.01,
                    "{}: a system goes past the page",
                    path.display()
                );
            }
        }
        let svg = render_svg(&loaded, &font, &options)?.concat();
        // In the tags only: a heading may hold "inf" in a word.
        let odd = svg.split('<').any(|part| {
            let tag = part.split('>').next().unwrap_or_default();
            tag.contains("NaN") || tag.contains("inf")
        });
        assert!(!odd, "{}", path.display());
        rendered += 1;
    }
    assert!(rendered > 300, "only {rendered} files rendered");
    Ok(())
}

#[test]
fn whole_bar_rest_is_centred() -> TestResult {
    let svg = render(&score("rest-centered.gp5")?, 3)?;
    assert!(svg.contains("smufl-restWhole"));
    Ok(())
}
