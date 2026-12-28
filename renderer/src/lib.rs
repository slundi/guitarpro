//! Score and tab renderer for the `guitarpro` optimized model, drawn with
//! SMuFL music fonts. See `docs/Roadmap-renderer.md`.
//!
//! Phases 1–6: the shown tracks' standard staves and/or tabs
//! ([`StaffChoice`]), every voice, systems broken by width (or a fixed
//! number of bars) and justified, on pages or in a continuous layout
//! ([`LayoutMode`]), with the layout file's system and page breaks; slurs,
//! octave lines, hairpins, dynamics, volta brackets, let ring, palm mute,
//! vibrato and trill lines; bends, slides and the other guitar notation,
//! chords, lyrics and headings; to SVG ([`render_svg`]). Phase 7: for a
//! screen, system by system, with where everything is ([`draw_score`]).

mod drawing;
#[cfg(feature = "export")]
mod export;
mod heading;
mod layout;
mod options;
mod prepare;
pub mod scene;
pub mod smufl;
mod svg;

use guitarpro::model::optimized::LoadedScore;

pub use drawing::{Area, BarPlace, NoteArea, ScoreDrawing, StaffArea, SystemPlaces};
#[cfg(feature = "export")]
pub use export::{Document, DocumentFormat, export_document, render_pdf};
pub use guitarpro::analysis::scale_track::ScaleId;
pub use options::{
    ChordDisplay, ChordMark, ChordSource, DEFAULT_OUTSIDE_COLOR, DEFAULT_STAFF_SPACE_MM,
    DEFAULT_TAB_LINE_SPACING, FingerColoring, FingerColors, FingerMark, FingerSource, LayoutMode,
    OptionParseError, PageSize, RenderError, RenderOptions, ScaleDiagrams, ScaleDisplay, ScaleMark,
    ScaleSource, StaffChoice, TAB_LINE_SPACING_RANGE, TabRhythm, TabStems,
};
pub use scene::{Page, Rgb, Scene};
pub use smufl::{
    Anchor, BBox, EngravingDefaults, FontMetadata, Glyph, Path, PathCommand, Point, SmuflError,
    SmuflFont,
};

/// Lays out the tracks and bars in `options` (staff spaces, y down), with
/// the system and page breaks of the score's layout file.
pub fn layout_scene(
    score: &LoadedScore,
    font: &SmuflFont,
    options: &RenderOptions,
) -> Result<Scene, RenderError> {
    let tracks = prepare::shown_tracks(&score.score, options)?;
    let plans = tracks
        .iter()
        .map(|track| prepare::plan_staff(&score.score, *track, options))
        .collect::<Result<Vec<_>, _>>()?;
    let breaks = plans
        .first()
        .map(|plan| prepare::break_hints(score, &tracks, &plan.bars))
        .unwrap_or_default();
    let frame = frame(score, options)?;
    let headings = heading::Headings::new(&score.score, &tracks, options);
    Ok(layout::layout(
        &plans, font, options, &frame, &breaks, &headings,
    ))
}

/// Draws the tracks and bars in `options` as SVG documents: one per page,
/// a single one in a continuous layout.
pub fn render_svg(
    score: &LoadedScore,
    font: &SmuflFont,
    options: &RenderOptions,
) -> Result<Vec<String>, RenderError> {
    let scene = layout_scene(score, font, options)?;
    Ok(svg::write_svg(&scene, font, options.staff_space_px)?)
}

/// Lays out the tracks and bars in `options` for a screen: in a continuous
/// layout (one line when the options ask for pages), to be shown system by
/// system.
pub fn draw_score(
    score: &LoadedScore,
    font: &SmuflFont,
    options: &RenderOptions,
) -> Result<ScoreDrawing, RenderError> {
    let mut options = options.clone();
    if options.layout == LayoutMode::Pages {
        options.layout = LayoutMode::Continuous { width: None };
    }
    let scene = layout_scene(score, font, &options)?;
    Ok(ScoreDrawing::new(scene, options.staff_space_px))
}

/// The millimetres per staff space: the options', the file's scaling, or
/// [`DEFAULT_STAFF_SPACE_MM`].
fn staff_space_mm(score: &LoadedScore, options: &RenderOptions) -> f32 {
    let valid = |millimetres: &f32| millimetres.is_finite() && *millimetres > 0.0;
    options
        .staff_space_mm
        .filter(valid)
        .or_else(|| {
            score
                .score
                .defaults
                .as_ref()
                .and_then(|defaults| defaults.scaling)
                .filter(|scaling| scaling.tenths > 0.0)
                // A staff space is 10 tenths.
                .map(|scaling| scaling.millimeters / scaling.tenths * 10.0)
                .filter(valid)
        })
        .unwrap_or(DEFAULT_STAFF_SPACE_MM)
}

/// The page: the options', the file's or A4.
fn page_size(score: &LoadedScore, options: &RenderOptions) -> PageSize {
    options
        .page
        .or_else(|| {
            let defaults = score.score.defaults.as_ref()?;
            PageSize::from_file(defaults.page_layout.as_ref()?, defaults.scaling.as_ref()?)
        })
        .unwrap_or(PageSize::A4)
}

/// Where the systems go, from the layout mode: the page (the options', the
/// file's or A4) in staff spaces, or a continuous width.
fn frame(score: &LoadedScore, options: &RenderOptions) -> Result<layout::Frame, RenderError> {
    match options.layout {
        LayoutMode::Pages => {
            let page = page_size(score, options);
            if !page.has_room() {
                return Err(RenderError::PageTooSmall {
                    width: page.content_width(),
                    height: page.content_height(),
                });
            }
            let millimetres = staff_space_mm(score, options);
            Ok(layout::Frame::Pages(layout::PageFrame {
                width: page.width_mm / millimetres,
                height: page.height_mm / millimetres,
                top: page.margin_top / millimetres,
                bottom: page.margin_bottom / millimetres,
                left: page.margin_left / millimetres,
                right: page.margin_right / millimetres,
                millimetres,
            }))
        }
        LayoutMode::Continuous { width: Some(width) } if width.is_finite() && width > 0.0 => {
            Ok(layout::Frame::Wrapped(width))
        }
        LayoutMode::Continuous { .. } => Ok(layout::Frame::Line),
    }
}
