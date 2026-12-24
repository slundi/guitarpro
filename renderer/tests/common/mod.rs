//! Test scores from the repository's `test/` folder.
// Each test crate uses only some of these helpers.
#![allow(dead_code)]

use std::error::Error;
use std::path::PathBuf;

use guitarpro::convert::optimized::score_partwise_to_loaded_score;
use guitarpro::model::musicxml::ScorePartwise;
use guitarpro::model::optimized::LoadedScore;
use renderer::{LayoutMode, RenderOptions, SmuflFont, StaffChoice, render_svg};

pub type TestResult<T = ()> = Result<T, Box<dyn Error>>;

fn test_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../test")
        .join(name)
}

/// A Guitar Pro or MuseScore file, read by content.
pub fn score(name: &str) -> TestResult<LoadedScore> {
    let data = std::fs::read(test_file(name))?;
    Ok(guitarpro::io::any::read_score_bytes(&data)?.0)
}

/// A MusicXML (partwise) file, without its DTD declaration, which
/// quick-xml can't parse.
pub fn musicxml(name: &str) -> TestResult<LoadedScore> {
    parse_musicxml(&std::fs::read_to_string(test_file(name))?)
}

/// [`musicxml`] from text.
pub fn parse_musicxml(raw: &str) -> TestResult<LoadedScore> {
    let raw = match raw.find("<!DOCTYPE") {
        Some(start) => match raw[start..].find('>') {
            Some(end) => format!("{}{}", &raw[..start], &raw[start + end + 1..]),
            None => raw.to_string(),
        },
        None => raw.to_string(),
    };
    let partwise: ScorePartwise = quick_xml::de::from_str(&raw)?;
    Ok(score_partwise_to_loaded_score(&partwise))
}

/// The options the phase 1–2 tests were written for: four bars a line,
/// one continuous drawing (no justification).
pub fn base() -> RenderOptions {
    RenderOptions {
        bars_per_system: Some(4),
        layout: LayoutMode::Continuous { width: None },
        ..RenderOptions::default()
    }
}

/// The first `bars` bars of the first track's standard staff, four a
/// line.
pub fn render(score: &LoadedScore, bars: u16) -> TestResult<String> {
    let options = RenderOptions {
        bar_count: Some(bars),
        staves: StaffChoice::Score,
        ..base()
    };
    render_with(score, &options)
}

/// The SVG of `options`, its pages one after the other.
pub fn render_with(score: &LoadedScore, options: &RenderOptions) -> TestResult<String> {
    Ok(render_svg(score, &SmuflFont::bravura()?, options)?.concat())
}
