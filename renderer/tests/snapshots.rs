//! SVG snapshots (insta) of small test files, one notation topic each.
//! Review changes with `cargo insta review`, or accept them all with
//! `INSTA_UPDATE=always cargo test -p renderer --test snapshots`.

mod common;

use common::{TestResult, musicxml, render, render_with, score};
use guitarpro::model::optimized::display::{DisplayHintKind, LayoutFile};
use renderer::{LayoutMode, PageSize, RenderOptions, StaffChoice, TabStems};

#[test]
fn key_signatures_and_accidentals_gp5() -> TestResult {
    insta::assert_snapshot!(render(&score("keysig.gp5")?, 8)?);
    Ok(())
}

#[test]
fn durations_flags_and_dots_gp3() -> TestResult {
    insta::assert_snapshot!(render(&score("Duration.gp3")?, 6)?);
    Ok(())
}

#[test]
fn chords_seconds_and_ledger_lines_gp5() -> TestResult {
    insta::assert_snapshot!(render(&score("beams-stems-ledger-lines.gp5")?, 1)?);
    Ok(())
}

#[test]
fn whole_bar_rests_gp5() -> TestResult {
    insta::assert_snapshot!(render(&score("rest-centered.gp5")?, 3)?);
    Ok(())
}

#[test]
fn clefs_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("12a-Clefs.xml")?, 20)?);
    Ok(())
}

#[test]
fn pitches_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("01a-Pitches-Pitches.xml")?, 26)?);
    Ok(())
}

#[test]
fn rests_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("02a-Rests-Durations.xml")?, 8)?);
    Ok(())
}

#[test]
fn repeats_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("45a-SimpleRepeat.xml")?, 8)?);
    Ok(())
}

#[test]
fn ties_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("33i-Ties-NotEnded.xml")?, 5)?);
    Ok(())
}

#[test]
fn grace_notes_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("24a-GraceNotes.xml")?, 3)?);
    Ok(())
}

#[test]
fn tuplets_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("23a-Tuples.xml")?, 2)?);
    Ok(())
}

#[test]
fn voices_gp5() -> TestResult {
    insta::assert_snapshot!(render(&score("Voices.gp5")?, 3)?);
    Ok(())
}

#[test]
fn key_cancels_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("13e-KeySignatures-Cancel.xml")?, 5)?);
    Ok(())
}

#[test]
fn barlines_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("46a-Barlines.xml")?, 12)?);
    Ok(())
}

#[test]
fn clefs_gp7() -> TestResult {
    insta::assert_snapshot!(render(&score("clefs.gp")?, 7)?);
    Ok(())
}

#[test]
fn score_and_tab_gpx() -> TestResult {
    let options = RenderOptions {
        bar_count: Some(2),
        bars_per_system: Some(1),
        ..common::base()
    };
    insta::assert_snapshot!(render_with(&score("tuplets2.gpx")?, &options)?);
    Ok(())
}

#[test]
fn tab_with_rhythm_gp3() -> TestResult {
    let options = RenderOptions {
        bar_count: Some(6),
        staves: StaffChoice::Tab,
        ..common::base()
    };
    insta::assert_snapshot!(render_with(&score("Duration.gp3")?, &options)?);
    Ok(())
}

#[test]
fn bass_tab_stems_through_gp5() -> TestResult {
    let options = RenderOptions {
        tracks: vec![3],
        bar_count: Some(2),
        staves: StaffChoice::Tab,
        tab_stems: TabStems::Through,
        ..common::base()
    };
    insta::assert_snapshot!(render_with(&score("Demo v5.gp5")?, &options)?);
    Ok(())
}

#[test]
fn three_tracks_wrapped_gp5() -> TestResult {
    let options = RenderOptions {
        tracks: vec![0, 1, 3],
        bar_count: Some(4),
        bars_per_system: None,
        layout: LayoutMode::Continuous { width: Some(90.0) },
        ..common::base()
    };
    insta::assert_snapshot!(render_with(&score("Demo v5.gp5")?, &options)?);
    Ok(())
}

#[test]
fn small_pages_with_breaks_gp5() -> TestResult {
    let mut loaded = score("keysig.gp5")?;
    let mut layout = LayoutFile::new(0, Vec::new());
    layout.add_break(1, DisplayHintKind::SystemBreak);
    layout.add_break(3, DisplayHintKind::PageBreak);
    loaded.layout = Some(layout);
    let options = RenderOptions {
        bar_count: Some(4),
        staves: StaffChoice::Score,
        page: Some(PageSize::new(120.0, 60.0)),
        ..RenderOptions::default()
    };
    insta::assert_snapshot!(render_with(&loaded, &options)?);
    Ok(())
}

#[test]
fn beams_across_barlines_musicxml() -> TestResult {
    let mut loaded = musicxml("beams-across-barlines.xml")?;
    let mut layout = LayoutFile::new(0, Vec::new());
    layout.add_break(3, DisplayHintKind::SystemBreak);
    loaded.layout = Some(layout);
    let options = RenderOptions {
        bars_per_system: None,
        layout: LayoutMode::Continuous { width: Some(60.0) },
        ..common::base()
    };
    insta::assert_snapshot!(render_with(&loaded, &options)?);
    Ok(())
}

#[test]
fn nested_tuplets_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("23d-Tuples-Nested.xml")?, 2)?);
    Ok(())
}

#[test]
fn pickup_chords_and_lyrics_abc() -> TestResult {
    let tune = score("../guitarpro/tests/fixtures/abc/waltz.abc")?;
    insta::assert_snapshot!(render(&tune, 9)?);
    Ok(())
}

#[test]
fn repeats_and_voltas_abc() -> TestResult {
    let tune = score("../guitarpro/tests/fixtures/abc/voltas.abc")?;
    insta::assert_snapshot!(render(&tune, 8)?);
    Ok(())
}
