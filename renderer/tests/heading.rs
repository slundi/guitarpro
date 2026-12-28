//! What pages say around the music.

mod common;

use common::{TestResult, score};
use renderer::scene::{Item, TextAnchor};
use renderer::{LayoutMode, RenderOptions, Scene, SmuflFont, layout_scene};

fn texts(items: &[Item]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn scene(options: &RenderOptions) -> TestResult<Scene> {
    Ok(layout_scene(
        &score("Demo v5.gp5")?,
        &SmuflFont::bravura()?,
        options,
    )?)
}

#[test]
fn the_first_page_has_a_title_and_every_page_its_number() -> TestResult {
    let scene = scene(&RenderOptions::default())?;
    let first = texts(&scene.pages[0].items);
    assert_eq!(first[..2], ["Demo for Guitar Pro 5", "Franck Duhamel"]);
    assert!(first.contains(&"Music by Franck Duhamel"));
    assert!(first.contains(&"Rhythm Guitar – Standard tuning"));
    assert!(first.contains(&"1 / 2"));
    assert_eq!(texts(&scene.pages[1].items), ["2 / 2"]);
    Ok(())
}

#[test]
fn lines_start_with_their_bar_number_but_the_first() -> TestResult {
    let scene = scene(&RenderOptions::default())?;
    assert!(!texts(&scene.systems[0].items).contains(&"1"));
    for system in &scene.systems[1..] {
        let number = (system.bars[0].index + 1).to_string();
        assert!(texts(&system.items).contains(&number.as_str()), "{number}");
    }
    Ok(())
}

#[test]
fn several_tracks_are_named_before_the_first_line() -> TestResult {
    let scene = scene(&RenderOptions {
        tracks: vec![0, 3],
        ..RenderOptions::default()
    })?;
    let first = &scene.systems[0];
    let names: Vec<(&str, f32)> = first
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text {
                text,
                at,
                anchor: TextAnchor::End,
                ..
            } => Some((text.as_str(), at.y)),
            _ => None,
        })
        .collect();
    assert_eq!(names.len(), 2);
    assert_eq!((names[0].0, names[1].0), ("Rhythm Guitar", "Bass"));
    assert!(names[0].1 < names[1].1);
    // The line is shorter, and ends where the others do.
    let second = &scene.systems[1];
    assert!(first.origin.x > second.origin.x);
    let end = |system: &renderer::scene::SystemScene| system.origin.x + system.width;
    assert!((end(first) - end(second)).abs() < 0.1);
    Ok(())
}

#[test]
fn each_part_can_be_left_out_and_a_screen_has_none() -> TestResult {
    let bare = scene(&RenderOptions {
        title: false,
        track_names: false,
        bar_numbers: false,
        page_numbers: false,
        ..RenderOptions::default()
    })?;
    let screen = scene(&RenderOptions {
        tracks: vec![0, 3],
        layout: LayoutMode::Continuous { width: Some(100.0) },
        ..RenderOptions::default()
    })?;
    for scene in [&bare, &screen] {
        assert!(scene.pages.iter().all(|page| page.items.is_empty()));
        let number = (scene.systems[1].bars[0].index + 1).to_string();
        assert!(!texts(&scene.systems[1].items).contains(&number.as_str()));
        let left = scene.systems[0].origin.x;
        assert_eq!(left, scene.systems[1].origin.x);
    }
    Ok(())
}
