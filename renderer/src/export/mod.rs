//! Files made from the drawing: PDF ([`render_pdf`]), and Typst and LaTeX
//! documents with an image per line of music ([`export_document`]).

mod document;
mod pdf;
mod text;

use guitarpro::model::optimized::LoadedScore;

pub use document::{Document, DocumentFormat, export_document};

use crate::options::{LayoutMode, RenderError, RenderOptions};
use crate::smufl::SmuflFont;
use pdf::PdfPage;

/// Draws the tracks and bars in `options` as a PDF file, on pages whatever
/// the options' layout.
pub fn render_pdf(
    score: &LoadedScore,
    font: &SmuflFont,
    options: &RenderOptions,
) -> Result<Vec<u8>, RenderError> {
    let options = RenderOptions {
        layout: LayoutMode::Pages,
        ..options.clone()
    };
    let scene = crate::layout_scene(score, font, &options)?;
    let millimetres = scene.millimetres_per_space.unwrap_or(1.0);
    let sizes = scene
        .pages
        .iter()
        .map(|page| (page.width * millimetres, page.height * millimetres));
    let svgs = crate::svg::write_svg(&scene, font, options.staff_space_px)?;
    let pages: Vec<PdfPage> = svgs
        .into_iter()
        .zip(sizes)
        .map(|(svg, (width_mm, height_mm))| PdfPage {
            svg,
            width_mm,
            height_mm,
        })
        .collect();
    let metadata = &score.score.metadata;
    pdf::write_pdf(
        &pages,
        Some((
            &metadata.title,
            metadata.artist.as_deref().unwrap_or_default(),
        )),
    )
}
