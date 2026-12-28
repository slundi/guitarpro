//! Phase 3: system breaking, justification, pages and continuous layouts,
//! the layout file's breaks, several tracks in a system.

mod common;

use common::{TestResult, musicxml, score};
use guitarpro::model::optimized::LoadedScore;
use guitarpro::model::optimized::display::{DisplayHint, DisplayHintKind, LayoutFile};
use guitarpro::model::optimized::global::{MeasureIndex, TrackId};
use renderer::scene::StaffKind;
use renderer::{
    DEFAULT_STAFF_SPACE_MM, LayoutMode, PageSize, RenderError, RenderOptions, Scene, SmuflFont,
    StaffChoice, layout_scene, render_svg,
};

fn scene(loaded: &LoadedScore, options: &RenderOptions) -> TestResult<Scene> {
    Ok(layout_scene(loaded, &SmuflFont::bravura()?, options)?)
}

/// The number of bars in each system.
fn counts(scene: &Scene) -> Vec<usize> {
    scene
        .systems
        .iter()
        .map(|system| system.bars.len())
        .collect()
}

/// Each system's first bar.
fn starts(scene: &Scene) -> Vec<u16> {
    scene
        .systems
        .iter()
        .filter_map(|system| system.bars.first().map(|bar| bar.index))
        .collect()
}

fn with_hints(
    mut loaded: LoadedScore,
    hints: &[(u16, Option<u8>, DisplayHintKind)],
) -> LoadedScore {
    loaded.layout = Some(LayoutFile::new(
        0,
        hints
            .iter()
            .map(|(bar, track, kind)| DisplayHint {
                measure_index: MeasureIndex(*bar),
                track_id: track.map(TrackId),
                kind: kind.clone(),
            })
            .collect(),
    ));
    loaded
}

/// A4 at the default staff space: the width between the margins.
fn a4_line() -> f32 {
    PageSize::A4.content_width() / DEFAULT_STAFF_SPACE_MM
}

#[test]
fn pages_break_and_justify_systems() -> TestResult {
    let loaded = score("Demo v5.gp5")?;
    let scene = scene(&loaded, &RenderOptions::default())?;
    let line = a4_line();
    assert!(scene.systems.len() > 3, "{:?}", counts(&scene));
    assert_eq!(scene.millimetres_per_space, Some(DEFAULT_STAFF_SPACE_MM));
    let (last, full) = scene.systems.split_last().ok_or("no system")?;
    for system in full {
        // Every system but the last fills the line exactly.
        assert!((system.width - line).abs() < 0.01, "{}", system.width);
        assert!((system.origin.x - 10.0 / DEFAULT_STAFF_SPACE_MM).abs() < 0.001);
    }
    // The last is stretched when at least 30% full, else natural.
    assert!(last.width <= line + 0.01);
    // Every bar is drawn once, in order.
    let indices: Vec<u16> = scene
        .systems
        .iter()
        .flat_map(|system| system.bars.iter().map(|bar| bar.index))
        .collect();
    let expected: Vec<u16> = (0..loaded.score.timeline.len() as u16).collect();
    assert_eq!(indices, expected);
    Ok(())
}

#[test]
fn a_short_last_system_keeps_its_width() -> TestResult {
    let loaded = score("keysig.gp5")?;
    // One bar on the last line of 4-bar lines: far below 30% of A4.
    let total = loaded.score.timeline.len();
    let options = RenderOptions {
        bars_per_system: Some(4),
        bar_count: Some(
            u16::try_from(4 * (total / 4).max(1) + 1)
                .unwrap_or(5)
                .min(total as u16),
        ),
        ..RenderOptions::default()
    };
    let scene = scene(&loaded, &options)?;
    let line = a4_line();
    let (last, full) = scene.systems.split_last().ok_or("no system")?;
    if last.bars.len() == 1 {
        assert!(last.width < 0.3 * line, "{}", last.width);
    }
    for system in full {
        assert!((system.width - line).abs() < 0.01);
    }
    Ok(())
}

#[test]
fn continuous_layouts_wrap_or_keep_one_line() -> TestResult {
    let loaded = score("Demo v5.gp5")?;
    let one_line = RenderOptions {
        layout: LayoutMode::Continuous { width: None },
        bar_count: Some(12),
        ..RenderOptions::default()
    };
    let line = scene(&loaded, &one_line)?;
    assert_eq!(counts(&line), vec![12]);
    assert_eq!(line.pages.len(), 1);
    assert_eq!(line.millimetres_per_space, None);
    let page = &line.pages[0];
    assert!(page.width > line.systems[0].width);

    let wrapped = RenderOptions {
        layout: LayoutMode::Continuous { width: Some(80.0) },
        ..one_line
    };
    let wrapped = scene(&loaded, &wrapped)?;
    assert!(wrapped.systems.len() > 1);
    assert_eq!(wrapped.pages.len(), 1);
    assert_eq!(wrapped.pages[0].width, 80.0);
    for system in &wrapped.systems[..wrapped.systems.len() - 1] {
        assert!((system.width - 78.0).abs() < 0.01, "{}", system.width);
    }
    // Lower systems don't overlap.
    let font = SmuflFont::bravura()?;
    for pair in wrapped.systems.windows(2) {
        let (_, bottom) = pair[0].vertical_extent(&font);
        let (top, _) = pair[1].vertical_extent(&font);
        assert!(pair[0].origin.y + bottom < pair[1].origin.y + top);
    }
    Ok(())
}

#[test]
fn a_fixed_bar_count_is_justified_on_pages() -> TestResult {
    let loaded = score("keysig.gp5")?;
    let options = RenderOptions {
        bars_per_system: Some(2),
        bar_count: Some(6),
        ..RenderOptions::default()
    };
    let scene = scene(&loaded, &options)?;
    assert_eq!(counts(&scene), vec![2, 2, 2]);
    for system in &scene.systems {
        assert!((system.width - a4_line()).abs() < 0.01);
    }
    Ok(())
}

#[test]
fn layout_file_breaks() -> TestResult {
    let loaded = with_hints(
        score("keysig.gp5")?,
        &[
            (2, None, DisplayHintKind::SystemBreak),
            (5, None, DisplayHintKind::PageBreak),
            // Another track's break: this one isn't shown.
            (3, Some(4), DisplayHintKind::SystemBreak),
            // The shown track's own break counts.
            (7, Some(0), DisplayHintKind::SystemBreak),
            // Other hints are not breaks.
            (4, None, DisplayHintKind::HideStaff),
        ],
    );
    let options = RenderOptions {
        bar_count: Some(9),
        ..RenderOptions::default()
    };
    let pages = scene(&loaded, &options)?;
    assert_eq!(starts(&pages), vec![0, 2, 5, 7]);
    assert_eq!(pages.pages.len(), 2);
    assert_eq!(pages.pages[1].systems, 2..4);

    // Wrapped: a page break is a system break.
    let wrapped = RenderOptions {
        layout: LayoutMode::Continuous { width: Some(500.0) },
        ..options.clone()
    };
    let wrapped = scene(&loaded, &wrapped)?;
    assert_eq!(starts(&wrapped), vec![0, 2, 5, 7]);
    assert_eq!(wrapped.pages.len(), 1);

    // A fixed count restarts at each break.
    let fixed = RenderOptions {
        bars_per_system: Some(2),
        ..options.clone()
    };
    assert_eq!(starts(&scene(&loaded, &fixed)?), vec![0, 2, 4, 5, 7]);

    // One line: no breaks.
    let one_line = RenderOptions {
        layout: LayoutMode::Continuous { width: None },
        ..options.clone()
    };
    assert_eq!(counts(&scene(&loaded, &one_line)?), vec![9]);

    // A break at the first drawn bar starts nothing.
    let from_two = RenderOptions {
        first_bar: 2,
        bar_count: Some(4),
        ..options
    };
    assert_eq!(starts(&scene(&loaded, &from_two)?), vec![2, 5]);
    Ok(())
}

#[test]
fn pages_fill_down_then_start_a_new_one() -> TestResult {
    let loaded = score("Demo v5.gp5")?;
    let font = SmuflFont::bravura()?;
    // A small page: a few systems each.
    let options = RenderOptions {
        page: Some(PageSize::new(120.0, 100.0)),
        ..RenderOptions::default()
    };
    let scene = scene(&loaded, &options)?;
    assert!(scene.pages.len() > 2);
    let mut next = 0;
    for page in &scene.pages {
        assert_eq!(page.systems.start, next);
        next = page.systems.end;
        assert!((page.width - 120.0 / DEFAULT_STAFF_SPACE_MM).abs() < 0.001);
        let systems = &scene.systems[page.systems.clone()];
        let first = systems.first().ok_or("an empty page")?;
        let (top, _) = first.vertical_extent(&font);
        let above = first.origin.y + top - 15.0 / DEFAULT_STAFF_SPACE_MM;
        if page.systems.start == 0 {
            // Under the title and the track's tuning.
            assert!(above > 1.0);
        } else {
            assert!(above.abs() < 0.01);
        }
        if systems.len() > 1 {
            let last = systems.last().ok_or("an empty page")?;
            let (_, bottom) = last.vertical_extent(&font);
            assert!(last.origin.y + bottom <= page.height - 10.0 / DEFAULT_STAFF_SPACE_MM);
        }
    }
    assert_eq!(next, scene.systems.len());

    // One SVG per page, sized in millimetres.
    let svgs = render_svg(&loaded, &font, &options)?;
    assert_eq!(svgs.len(), scene.pages.len());
    assert!(svgs[1].contains("width=\"120mm\" height=\"100mm\""));
    Ok(())
}

#[test]
fn staff_space_and_page_from_options_and_file() -> TestResult {
    let loaded = score("keysig.gp5")?;
    let options = RenderOptions {
        staff_space_mm: Some(2.0),
        page: Some(PageSize::LETTER),
        bar_count: Some(2),
        ..RenderOptions::default()
    };
    let scene = scene(&loaded, &options)?;
    assert_eq!(scene.millimetres_per_space, Some(2.0));
    assert!((scene.pages[0].width - 215.9 / 2.0).abs() < 0.001);

    // MusicXML gives tenths: Letter, a staff space of 5.1153 / 4 mm.
    let telemann = musicxml("Telemann.xml")?;
    let file = scene_of(&telemann)?;
    let millimetres = file.millimetres_per_space.ok_or("no scale")?;
    assert!((millimetres - 5.1153 / 4.0).abs() < 0.0001);
    assert!((file.pages[0].width * millimetres - 215.9).abs() < 0.1);
    assert!((file.pages[0].height * millimetres - 279.4).abs() < 0.1);

    // A page with no room is refused.
    let tiny = RenderOptions {
        page: Some(PageSize::new(15.0, 15.0)),
        ..RenderOptions::default()
    };
    assert!(matches!(
        layout_scene(&loaded, &SmuflFont::bravura()?, &tiny),
        Err(RenderError::PageTooSmall { .. })
    ));
    Ok(())
}

fn scene_of(loaded: &LoadedScore) -> TestResult<Scene> {
    scene(
        loaded,
        &RenderOptions {
            bar_count: Some(2),
            ..RenderOptions::default()
        },
    )
}

#[test]
fn several_tracks_share_columns_and_stack() -> TestResult {
    let loaded = score("Demo v5.gp5")?;
    let font = SmuflFont::bravura()?;
    let options = RenderOptions {
        tracks: vec![0, 1, 3, 1],
        bar_count: Some(8),
        staves: StaffChoice::Both,
        ..RenderOptions::default()
    };
    let scene = scene(&loaded, &options)?;
    let system = scene.systems.first().ok_or("no system")?;
    // Three tracks (the repeated one once), a score and a tab each.
    let kinds: Vec<StaffKind> = system.staves.iter().map(|staff| staff.kind).collect();
    assert_eq!(
        kinds,
        [StaffKind::Score, StaffKind::Tab].repeat(3),
        "{kinds:?}"
    );
    // Each track starts at least 6 spaces under the one before.
    for pair in system.staves.chunks(2).collect::<Vec<_>>().windows(2) {
        let above = pair[0].last().ok_or("no staff")?;
        let below = pair[1].first().ok_or("no staff")?;
        assert!(below.top >= above.bottom() + 6.0 - 0.001);
    }
    // Barlines: each track draws its own, at the same x.
    let bar = system.bars.first().ok_or("no bar")?;
    let mut tops: Vec<f32> = Vec::new();
    for item in &bar.items {
        if let renderer::scene::Item::Line { from, to, .. } = item
            && (from.x - to.x).abs() < 0.001
            && to.y - from.y > 3.9
        {
            tops.push(from.y);
        }
    }
    assert!(tops.len() >= 3, "{tops:?}");
    // The same file alone is narrower than with its two other tracks.
    let alone = scene_with(&loaded, vec![1], 8)?;
    let together = scene_with(&loaded, vec![0, 1, 3], 8)?;
    assert!(starts(&alone).len() <= starts(&together).len());
    // The whole page stays inside.
    let (_, bottom) = system.vertical_extent(&font);
    assert!(system.origin.y + bottom < scene.pages[0].height);
    Ok(())
}

fn scene_with(loaded: &LoadedScore, tracks: Vec<usize>, bars: u16) -> TestResult<Scene> {
    scene(
        loaded,
        &RenderOptions {
            tracks,
            bar_count: Some(bars),
            ..RenderOptions::default()
        },
    )
}

#[test]
fn tracks_are_checked_and_default_to_the_first() -> TestResult {
    let loaded = score("Demo v5.gp5")?;
    let font = SmuflFont::bravura()?;
    let none = RenderOptions {
        tracks: Vec::new(),
        bar_count: Some(1),
        ..RenderOptions::default()
    };
    let first = RenderOptions {
        tracks: vec![0],
        ..none.clone()
    };
    assert_eq!(scene(&loaded, &none)?, scene(&loaded, &first)?);
    let missing = RenderOptions {
        tracks: vec![0, 42],
        ..none
    };
    assert!(matches!(
        layout_scene(&loaded, &font, &missing),
        Err(RenderError::NoTrack { index: 42, .. })
    ));
    Ok(())
}
