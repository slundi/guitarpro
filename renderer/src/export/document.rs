//! Typst and LaTeX documents: the title and credits as text, and an image
//! per line of music, so that lines break across pages by themselves and
//! text can be written between them.

use std::fmt::Write as _;

use guitarpro::model::optimized::LoadedScore;
use svg2pdf::usvg::WriteOptions;

use super::pdf::{PdfPage, write_pdf};
use super::text;
use crate::heading::Headings;
use crate::options::{LayoutMode, PageSize, RenderError, RenderOptions};
use crate::scene::Scene;
use crate::smufl::SmuflFont;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DocumentFormat {
    /// `.typ`, with SVG images.
    Typst,
    /// `.tex`, with PDF images: for pdfLaTeX, LuaLaTeX and XeLaTeX.
    Latex,
}

/// A document ready to compile, and its images.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub source: String,
    /// The images' names, in the folder given for them, and contents.
    pub images: Vec<(String, Vec<u8>)>,
}

/// A document of the tracks and bars in `options`, for its images to be put
/// in `folder` beside it (a plain name: letters, digits, `-` and `_`).
pub fn export_document(
    score: &LoadedScore,
    font: &SmuflFont,
    options: &RenderOptions,
    format: DocumentFormat,
    folder: &str,
) -> Result<Document, RenderError> {
    let options = RenderOptions {
        layout: LayoutMode::Pages,
        ..options.clone()
    };
    let tracks = crate::prepare::shown_tracks(&score.score, &options)?;
    let headings = Headings::new(&score.score, &tracks, &options);
    let scene = crate::layout_scene(score, font, &options)?;
    let page = crate::page_size(score, &options);
    let extension = match format {
        DocumentFormat::Typst => "svg",
        DocumentFormat::Latex => "pdf",
    };
    let digits = scene.systems.len().to_string().len().max(2);
    let mut images = Vec::with_capacity(scene.systems.len());
    let mut lines = Vec::with_capacity(scene.systems.len());
    for (index, image) in line_images(&scene, font, &page)?.into_iter().enumerate() {
        let name = format!("{:0digits$}.{extension}", index + 1);
        let content = match format {
            // Letters as shapes: Typst may not have the fonts.
            DocumentFormat::Typst => text::parse(&image.svg)?
                .to_string(&WriteOptions {
                    preserve_text: false,
                    coordinates_precision: 4,
                    ..WriteOptions::default()
                })
                .into_bytes(),
            DocumentFormat::Latex => write_pdf(&[image], None)?,
        };
        lines.push(Line {
            image: format!("{folder}/{name}"),
            new_page: index > 0 && scene.systems.get(index).is_some_and(|line| line.new_page),
        });
        images.push((name, content));
    }
    let source = match format {
        DocumentFormat::Typst => typst(&headings, &page, options.page_numbers, &lines),
        DocumentFormat::Latex => latex(&headings, &page, options.page_numbers, &lines),
    };
    Ok(Document { source, images })
}

struct Line {
    image: String,
    /// The layout file starts a page here.
    new_page: bool,
}

/// Each system as an image as wide as the page's text, so that all of them
/// are at one scale.
fn line_images(
    scene: &Scene,
    font: &SmuflFont,
    page: &PageSize,
) -> Result<Vec<PdfPage>, RenderError> {
    let millimetres = scene.millimetres_per_space.unwrap_or(1.0);
    let left_margin = page.margin_left / millimetres;
    let text_width = page.content_width() / millimetres;
    scene
        .systems
        .iter()
        .map(|system| {
            let (top, bottom) = system.vertical_extent(font);
            let left = left_margin - system.origin.x;
            let area = [
                left - crate::drawing::EDGE,
                top - crate::drawing::EDGE,
                left + text_width + crate::drawing::EDGE,
                bottom + crate::drawing::EDGE,
            ];
            Ok(PdfPage {
                svg: crate::svg::system_image(system, font, area, millimetres)?,
                width_mm: (area[2] - area[0]) * millimetres,
                height_mm: (area[3] - area[1]) * millimetres,
            })
        })
        .collect()
}

fn typst(headings: &Headings, page: &PageSize, numbers: bool, lines: &[Line]) -> String {
    let quoted = |text: &str| {
        let text: String = text.chars().filter(|letter| !letter.is_control()).collect();
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    };
    let mut out = String::from("// Made by guitar-io. Compile with: typst compile <this file>\n");
    let _ = writeln!(
        out,
        "#set document(title: {})",
        quoted(&headings.credits.title)
    );
    let _ = writeln!(
        out,
        "#set page(\n  width: {}mm,\n  height: {}mm,\n  margin: (top: {}mm, bottom: {}mm, left: {}mm, right: {}mm),{}\n)",
        page.width_mm,
        page.height_mm,
        page.margin_top,
        page.margin_bottom.max(MIN_FOOTER_MM),
        page.margin_left,
        page.margin_right,
        if numbers {
            "\n  numbering: \"1 / 1\","
        } else {
            ""
        },
    );
    out.push_str("\n// A line of music, as wide as the text.\n");
    out.push_str("#let music(file) = block(above: 5mm, below: 5mm, image(file, width: 100%))\n\n");
    if !headings.credits.title.is_empty() {
        let title = quoted(&headings.credits.title);
        let _ = writeln!(out, "#align(center, text(22pt, {title}))");
    }
    for text in &headings.credits.under {
        let _ = writeln!(out, "#align(center, text(14pt, {}))", quoted(text));
    }
    if headings.credits.words.is_some() || headings.credits.music.is_some() {
        let words = quoted(headings.credits.words.as_deref().unwrap_or_default());
        let music = quoted(headings.credits.music.as_deref().unwrap_or_default());
        let _ = writeln!(out, "#grid(columns: (1fr, auto), {words}, {music})");
    }
    for text in &headings.tracks {
        let _ = writeln!(out, "#par({})", quoted(text));
    }
    out.push_str("\n// Write between the lines as you like.\n");
    for line in lines {
        if line.new_page {
            out.push_str("#pagebreak()\n");
        }
        let _ = writeln!(out, "#music({})", quoted(&line.image));
    }
    if let Some(copyright) = &headings.credits.copyright {
        let _ = writeln!(out, "\n#align(center, text(8pt, {}))", quoted(copyright));
    }
    out
}

/// Page numbers need some room under the text.
const MIN_FOOTER_MM: f32 = 12.0;

fn latex(headings: &Headings, page: &PageSize, numbers: bool, lines: &[Line]) -> String {
    let mut out = String::from("% Made by guitar-io. Compile with: pdflatex <this file>\n");
    out.push_str("\\documentclass{article}\n");
    let _ = writeln!(
        out,
        "\\usepackage[paperwidth={}mm,paperheight={}mm,top={}mm,bottom={}mm,left={}mm,right={}mm,footskip=7mm]{{geometry}}",
        page.width_mm,
        page.height_mm,
        page.margin_top,
        page.margin_bottom.max(MIN_FOOTER_MM),
        page.margin_left,
        page.margin_right,
    );
    out.push_str("\\usepackage{graphicx}\n\\setlength{\\parindent}{0pt}\n\\raggedbottom\n");
    if !numbers {
        out.push_str("\\pagestyle{empty}\n");
    }
    out.push_str("\n% A line of music, as wide as the text.\n");
    out.push_str(
        "\\newcommand{\\music}[1]{\\par\\includegraphics[width=\\linewidth]{#1}\\par\\vspace{5mm}}\n",
    );
    out.push_str("\n\\begin{document}\n");
    if !headings.credits.title.is_empty() || !headings.credits.under.is_empty() {
        out.push_str("\\begin{center}\n");
        if !headings.credits.title.is_empty() {
            let _ = writeln!(
                out,
                "  {{\\Huge {}\\par}}",
                latex_text(&headings.credits.title)
            );
        }
        for text in &headings.credits.under {
            let _ = writeln!(out, "  {{\\Large {}\\par}}", latex_text(text));
        }
        out.push_str("\\end{center}\n");
    }
    if headings.credits.words.is_some() || headings.credits.music.is_some() {
        let words = latex_text(headings.credits.words.as_deref().unwrap_or_default());
        let music = latex_text(headings.credits.music.as_deref().unwrap_or_default());
        let _ = writeln!(out, "{words}\\hfill {music}\\par");
    }
    for text in &headings.tracks {
        let _ = writeln!(out, "{}\\par", latex_text(text));
    }
    out.push_str("\\vspace{5mm}\n\n% Write between the lines as you like.\n");
    for line in lines {
        if line.new_page {
            out.push_str("\\newpage\n");
        }
        let _ = writeln!(out, "\\music{{{}}}", line.image);
    }
    if let Some(copyright) = &headings.credits.copyright {
        let _ = writeln!(
            out,
            "\n\\begin{{center}}\\footnotesize {}\\end{{center}}",
            latex_text(copyright)
        );
    }
    out.push_str("\\end{document}\n");
    out
}

/// `text` with LaTeX's special characters escaped.
fn latex_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' | '%' | '$' | '#' | '_' | '{' | '}' => {
                escaped.push('\\');
                escaped.push(letter);
            }
            '\\' => escaped.push_str("\\textbackslash{}"),
            '~' => escaped.push_str("\\textasciitilde{}"),
            '^' => escaped.push_str("\\textasciicircum{}"),
            control if control.is_control() => {}
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latex_special_characters() {
        assert_eq!(
            latex_text("R&B #1 100% {a_b} \\ ~^"),
            "R\\&B \\#1 100\\% \\{a\\_b\\} \\textbackslash{} \\textasciitilde{}\\textasciicircum{}"
        );
    }
}
