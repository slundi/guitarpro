//! `export-pdf`, `export-typst` and `export-latex`.

use std::path::Path;

use anyhow::Context;
use bpaf::Bpaf;

use renderer::{DocumentFormat, SmuflFont, export_document, render_pdf};

use crate::drawing::{DrawArgs, default_output, draw_args, load, options, write};

/// Draw tracks (standard staves and/or tabs) as a PDF file, ready to print
#[derive(Bpaf, Debug)]
#[bpaf(command("export-pdf"))]
pub struct ExportPdfArgs {
    /// Output .pdf file (default: the input's name with .pdf)
    #[bpaf(short, long, argument("PATH"))]
    pub output: Option<String>,

    #[bpaf(external(draw_args))]
    pub draw: DrawArgs,
}

/// Write a Typst document (.typ) with an SVG image per line of music, in a
/// folder beside it
#[derive(Bpaf, Debug)]
#[bpaf(command("export-typst"))]
pub struct ExportTypstArgs {
    /// Output .typ file (default: the input's name with .typ); its images
    /// go to the folder NAME-music
    #[bpaf(short, long, argument("PATH"))]
    pub output: Option<String>,

    #[bpaf(external(draw_args))]
    pub draw: DrawArgs,
}

/// Write a LaTeX document (.tex) with a PDF image per line of music, in a
/// folder beside it
#[derive(Bpaf, Debug)]
#[bpaf(command("export-latex"))]
pub struct ExportLatexArgs {
    /// Output .tex file (default: the input's name with .tex); its images
    /// go to the folder NAME-music
    #[bpaf(short, long, argument("PATH"))]
    pub output: Option<String>,

    #[bpaf(external(draw_args))]
    pub draw: DrawArgs,
}

pub fn run_pdf(args: &ExportPdfArgs) -> anyhow::Result<()> {
    let loaded = load(&args.draw)?;
    let options = options(&args.draw, &loaded)?;
    let pdf = render_pdf(&loaded, &SmuflFont::bravura()?, &options)?;
    let output = args.output.clone();
    let output = output.unwrap_or_else(|| default_output(&args.draw.input, "pdf"));
    write(&output, &pdf)
}

pub fn run_typst(args: &ExportTypstArgs) -> anyhow::Result<()> {
    run_document(
        &args.draw,
        args.output.as_deref(),
        DocumentFormat::Typst,
        "typ",
    )
}

pub fn run_latex(args: &ExportLatexArgs) -> anyhow::Result<()> {
    run_document(
        &args.draw,
        args.output.as_deref(),
        DocumentFormat::Latex,
        "tex",
    )
}

fn run_document(
    draw: &DrawArgs,
    output: Option<&str>,
    format: DocumentFormat,
    extension: &str,
) -> anyhow::Result<()> {
    let loaded = load(draw)?;
    let options = options(draw, &loaded)?;
    let output = output.map_or_else(|| default_output(&draw.input, extension), str::to_string);
    let folder = image_folder(&output);
    let document = export_document(&loaded, &SmuflFont::bravura()?, &options, format, &folder)?;
    let folder = Path::new(&output).with_file_name(folder);
    std::fs::create_dir_all(&folder)
        .with_context(|| format!("cannot make the folder '{}'", folder.display()))?;
    for (name, image) in &document.images {
        let path = folder.join(name);
        std::fs::write(&path, image)
            .with_context(|| format!("cannot write '{}'", path.display()))?;
    }
    eprintln!(
        "Written: {} images in {}",
        document.images.len(),
        folder.display()
    );
    write(&output, document.source.as_bytes())
}

/// The folder of a document's images: its name in characters Typst and
/// LaTeX take as they are, and `-music`.
fn image_folder(output: &str) -> String {
    let stem = Path::new(output).file_stem().unwrap_or_default();
    let plain: String = stem
        .to_string_lossy()
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() {
                letter
            } else {
                '-'
            }
        })
        .collect();
    format!("{plain}-music")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::tests::args;

    #[test]
    fn writes_a_pdf() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let output = dir.path().join("out.pdf");
        run_pdf(&ExportPdfArgs {
            output: Some(output.to_string_lossy().into_owned()),
            draw: args("../test/keysig.gp5"),
        })?;
        assert!(std::fs::read(&output)?.starts_with(b"%PDF-"));
        Ok(())
    }

    #[test]
    fn writes_documents_and_their_images() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        run_typst(&ExportTypstArgs {
            output: Some(path("My song.typ")),
            draw: args("../test/keysig.gp5"),
        })?;
        run_latex(&ExportLatexArgs {
            output: Some(path("My song.tex")),
            draw: args("../test/keysig.gp5"),
        })?;
        let typst = std::fs::read_to_string(path("My song.typ"))?;
        let latex = std::fs::read_to_string(path("My song.tex"))?;
        assert!(typst.contains("My-song-music/01.svg"));
        assert!(latex.contains("\\music{My-song-music/01.pdf}"));
        assert!(dir.path().join("My-song-music/01.svg").exists());
        assert!(dir.path().join("My-song-music/01.pdf").exists());
        Ok(())
    }
}
