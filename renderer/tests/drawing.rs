//! The drawing for a screen: a system at a time, and where its bars and
//! notes are.
#![cfg(feature = "bravura")]

mod common;

use common::{TestResult, base, musicxml, score};
use guitarpro::model::optimized::LoadedScore;
use renderer::{
    Area, ChordDisplay, ChordMark, ChordSource, FingerColoring, FingerMark, FingerSource,
    LayoutMode, RenderOptions, ScaleDiagrams, ScaleDisplay, ScaleMark, ScaleSource, ScoreDrawing,
    SmuflFont, StaffChoice, SystemPlaces, draw_score, render_svg,
};

const SCALE: f32 = 10.0;

fn options() -> RenderOptions {
    RenderOptions {
        staves: StaffChoice::Both,
        bars_per_system: None,
        layout: LayoutMode::Continuous { width: Some(90.0) },
        staff_space_px: SCALE,
        ..base()
    }
}

fn drawn(
    score: &LoadedScore,
    options: &RenderOptions,
) -> TestResult<(ScoreDrawing, Vec<SystemPlaces>)> {
    let font = SmuflFont::bravura()?;
    let drawing = draw_score(score, &font, options)?;
    let places = drawing.places(&font);
    Ok((drawing, places))
}

fn within(inner: &Area, outer: &Area) -> bool {
    inner.x >= outer.x - 0.1
        && inner.y >= outer.y - 0.1
        && inner.x + inner.w <= outer.x + outer.w + 0.1
        && inner.y + inner.h <= outer.y + outer.h + 0.1
}

#[test]
fn every_bar_and_note_has_its_place() -> TestResult {
    let (drawing, systems) = drawn(&score("Demo v5.gp5")?, &options())?;
    assert_eq!(systems.len(), drawing.system_count());
    assert!(systems.len() > 3);
    let mut next = 0;
    for pair in systems.windows(2) {
        assert!(pair[1].area.y > pair[0].area.y);
    }
    for system in &systems {
        assert!(system.area.x + system.area.w <= drawing.width() + 0.1);
        assert_eq!(system.staves.len(), 2);
        assert!(!system.staves[0].tab && system.staves[1].tab);
        assert!((system.staves[0].area.h - 4.0 * SCALE).abs() < 0.1);
        let mut right = 0.0;
        for bar in &system.bars {
            assert_eq!(bar.index, next);
            next += 1;
            assert!(within(&bar.area, &system.area));
            assert!(bar.area.x >= right - 0.1);
            right = bar.area.x + bar.area.w;
            assert!(
                bar.columns
                    .windows(2)
                    .all(|pair| pair[0].0 < pair[1].0 && pair[0].1 < pair[1].1)
            );
            assert!(
                bar.columns
                    .iter()
                    .all(|(_, x)| *x > bar.area.x && *x < right)
            );
            for note in &bar.notes {
                assert!(within(&note.area, &system.area), "{note:?}");
                // Its middle is about its beat's x.
                let (_, x) = bar
                    .columns
                    .iter()
                    .find(|(tick, _)| *tick == note.tick)
                    .ok_or("a note without its column")?;
                let middle = note.area.x + note.area.w / 2.0;
                assert!((middle - x).abs() < 1.6 * SCALE, "{note:?} {x}");
            }
        }
    }
    Ok(())
}

#[test]
fn notes_tell_their_string_and_pitch() -> TestResult {
    let (_, systems) = drawn(&score("Demo v5.gp5")?, &options())?;
    let bar = &systems[0].bars[0];
    // C5 with its strings from the highest: 5, 5, 3 on strings 3, 4, 5.
    let mut tab: Vec<_> = bar
        .notes
        .iter()
        .filter(|note| note.tab && note.tick == 0)
        .map(|note| (note.string, note.fret))
        .collect();
    tab.sort_unstable();
    assert_eq!(
        tab,
        [(Some(3), Some(5)), (Some(4), Some(5)), (Some(5), Some(3))]
    );
    assert_eq!(
        bar.notes
            .iter()
            .filter(|note| !note.tab && note.tick == 0)
            .count(),
        3
    );
    Ok(())
}

#[test]
fn staves_keep_their_track() -> TestResult {
    let tracks = RenderOptions {
        tracks: vec![2, 0],
        ..options()
    };
    let (_, systems) = drawn(&score("Demo v5.gp5")?, &tracks)?;
    let of: Vec<usize> = systems[0].staves.iter().map(|staff| staff.track).collect();
    assert_eq!(of.first(), Some(&2));
    assert_eq!(of.last(), Some(&0));
    let notes = systems
        .iter()
        .flat_map(|system| &system.bars)
        .flat_map(|bar| &bar.notes);
    for note in notes {
        assert!(of.contains(&note.track));
    }
    Ok(())
}

#[test]
fn ticks_are_960_a_quarter_whatever_the_file_counts_in() -> TestResult {
    let (_, systems) = drawn(&musicxml("61a-Lyrics.xml")?, &options())?;
    let ticks: Vec<u32> = systems[0].bars[0]
        .columns
        .iter()
        .map(|(tick, _)| *tick)
        .collect();
    assert_eq!(ticks, [0, 960, 1920, 2880]);
    Ok(())
}

#[test]
fn systems_are_drawn_apart_from_their_glyphs() -> TestResult {
    let font = SmuflFont::bravura()?;
    // Pages have no sense on a screen: one line.
    let pages = RenderOptions {
        layout: LayoutMode::Pages,
        ..options()
    };
    let (drawing, systems) = drawn(&score("keysig.gp5")?, &pages)?;
    assert_eq!(systems.len(), 1);
    let glyphs = drawing.glyphs_svg(&font)?;
    let svg = drawing.system_svg(0, &font);
    assert!(glyphs.contains("<path id=\"smufl-gClef8vb\"") && !glyphs.contains("<use"));
    assert!(svg.contains("href=\"#smufl-gClef8vb\"") && !svg.contains("<defs>"));
    // Its staff lines apart, to be coloured: 5 and 6.
    let lines = svg
        .split("class=\"staff-lines\">")
        .nth(1)
        .and_then(|rest| rest.split("</g>").next())
        .ok_or("no staff lines")?;
    assert!(lines.matches("<line").count() >= 11);
    assert_eq!(lines.matches("<use").count(), 0);
    // Every glyph used is defined.
    for used in svg.split("href=\"#").skip(1) {
        let id = used.split('"').next().unwrap_or_default();
        assert!(glyphs.contains(&format!("id=\"{id}\"")), "{id}");
    }
    Ok(())
}

#[test]
fn detected_and_given_chords_replace_the_files() -> TestResult {
    let font = SmuflFont::bravura()?;
    let score = score("Demo v5.gp5")?;
    let svg = |source: ChordSource, chords: ChordDisplay| {
        let options = RenderOptions {
            chord_source: source,
            chords,
            bar_count: Some(4),
            ..RenderOptions::default()
        };
        render_svg(&score, &font, &options).map(|pages| pages.concat())
    };
    let detected = svg(ChordSource::Detected, ChordDisplay::Names)?;
    assert!(detected.contains(">C5</text>"), "{detected}");
    let with_diagrams = svg(ChordSource::Detected, ChordDisplay::Diagrams)?;
    assert!(with_diagrams.len() > detected.len());
    assert!(!svg(ChordSource::Detected, ChordDisplay::Off)?.contains(">C5</text>"));
    let mark = ChordMark {
        track: 0,
        bar: 1,
        onset: 0,
        name: "Xyz".to_string(),
        frets: Some(vec![0, 1, 2, 2, 0, -1]),
        first_fret: 1,
    };
    let given = svg(ChordSource::Given(vec![mark]), ChordDisplay::Names)?;
    assert!(given.contains(">Xyz</text>") && !given.contains(">C5</text>"));
    Ok(())
}

#[test]
fn notes_are_colored_by_finger() -> TestResult {
    let font = SmuflFont::bravura()?;
    let score = score("Demo v5.gp5")?;
    let svg = |fingering: Option<FingerColoring>| {
        let options = RenderOptions {
            fingering,
            staves: StaffChoice::Both,
            bar_count: Some(4),
            ..RenderOptions::default()
        };
        render_svg(&score, &font, &options).map(|pages| pages.concat())
    };
    assert!(!svg(None)?.contains("<g fill="));
    // The opening C5 power chord: index on the A string, then ring, pinky.
    let computed = svg(Some(FingerColoring::default()))?;
    assert!(computed.contains("<g fill=\"#3498db\">"), "{computed}");
    let colors = "#010203,#040506,#070809,#0a0b0c".parse()?;
    let mark = FingerMark {
        track: 0,
        bar: 0,
        onset: 0,
        string: 2,
        fret: 3,
        finger: 2,
    };
    let given = svg(Some(FingerColoring {
        colors,
        source: FingerSource::Given(vec![mark]),
    }))?;
    assert!(given.contains("<g fill=\"#040506\">") && !given.contains("#010203"));
    Ok(())
}

#[test]
fn scales_name_their_bars_draw_necks_and_color_the_rest() -> TestResult {
    let font = SmuflFont::bravura()?;
    let score = score("Demo v5.gp5")?;
    let svg = |scales: Option<ScaleDisplay>| {
        let options = RenderOptions {
            scales,
            staves: StaffChoice::Both,
            bar_count: Some(4),
            ..RenderOptions::default()
        };
        render_svg(&score, &font, &options).map(|pages| pages.concat())
    };
    let plain = svg(None)?;
    let named = svg(Some(ScaleDisplay::default()))?;
    assert!(named.contains(">C Dorian</text>"), "{named}");
    assert!(!named.contains("<g fill="));

    let forced = ScaleSource::Forced("A minor pentatonic".parse()?);
    let marked = svg(Some(ScaleDisplay {
        outside: Some("#010203".parse()?),
        source: forced.clone(),
        ..ScaleDisplay::default()
    }))?;
    assert!(marked.contains(">A minor pentatonic</text>"));
    assert!(marked.contains("<g fill=\"#010203\">"));

    // A diagram brings its fret numbers, and in place of the name its title.
    for diagrams in [ScaleDiagrams::Once, ScaleDiagrams::Changes] {
        let drawn = svg(Some(ScaleDisplay {
            names: false,
            diagrams,
            source: forced.clone(),
            ..ScaleDisplay::default()
        }))?;
        assert_eq!(drawn.matches(">A minor pentatonic</text>").count(), 1);
        assert!(drawn.contains(">12</text>") && drawn.len() > plain.len());
    }

    let mark = ScaleMark {
        track: 0,
        first: 1,
        last: 2,
        name: "Xyz".to_string(),
        root: 0,
        intervals: vec![0, 2, 4, 5, 7, 9, 11],
    };
    let given = svg(Some(ScaleDisplay {
        source: ScaleSource::Given(vec![mark]),
        ..ScaleDisplay::default()
    }))?;
    assert!(given.contains(">Xyz</text>") && !given.contains("Dorian"));
    Ok(())
}
