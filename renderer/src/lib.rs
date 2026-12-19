//! Score and tab renderer for the `guitarpro` optimized model, drawn with
//! SMuFL music fonts. See `docs/Roadmap-renderer.md`.
//!
//! Phases 1 and 2: one track's standard staff and/or tab ([`StaffChoice`]),
//! every voice, a fixed number of bars per line, to SVG ([`render_svg`]).

mod layout;
mod options;
mod prepare;
pub mod scene;
pub mod smufl;
mod svg;

use guitarpro::model::optimized::LoadedScore;

pub use options::{
    DEFAULT_TAB_LINE_SPACING, OptionParseError, RenderError, RenderOptions, StaffChoice,
    TAB_LINE_SPACING_RANGE, TabRhythm, TabStems,
};
pub use scene::Scene;
pub use smufl::{
    Anchor, BBox, EngravingDefaults, FontMetadata, Glyph, Path, PathCommand, Point, SmuflError,
    SmuflFont,
};

/// Lays out the track and bars in `options` (staff spaces, y down).
pub fn layout_scene(
    score: &LoadedScore,
    font: &SmuflFont,
    options: &RenderOptions,
) -> Result<Scene, RenderError> {
    let plan = prepare::plan_staff(&score.score, options)?;
    Ok(layout::layout(&plan, font, options))
}

/// Draws the track and bars in `options` as an SVG document.
pub fn render_svg(
    score: &LoadedScore,
    font: &SmuflFont,
    options: &RenderOptions,
) -> Result<String, RenderError> {
    let scene = layout_scene(score, font, options)?;
    Ok(svg::write_svg(&scene, font, options.staff_space_px)?)
}
