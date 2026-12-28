//! PDF, Typst and LaTeX files.
#![cfg(feature = "export")]

mod common;

use common::{TestResult, score};
use guitarpro::model::optimized::LoadedScore;
use guitarpro::model::optimized::display::{DisplayHintKind, LayoutFile};
use renderer::{
    DocumentFormat, LayoutMode, RenderOptions, SmuflFont, export_document, layout_scene, render_pdf,
};

fn count(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .filter(|window| *window == needle)
        .count()
}

fn demo() -> TestResult<LoadedScore> {
    let mut loaded = score("Demo v5.gp5")?;
    loaded.score.metadata.title = "Rock & \"Roll\" 100%".into();
    loaded.score.metadata.copyright = Some("Someone".into());
    Ok(loaded)
}

#[test]
fn a_pdf_has_the_pages_of_the_drawing() -> TestResult {
    let loaded = demo()?;
    let font = SmuflFont::bravura()?;
    let options = RenderOptions {
        tracks: vec![0, 3],
        ..RenderOptions::default()
    };
    let pages = layout_scene(&loaded, &font, &options)?.pages.len();
    assert!(pages > 1);
    let pdf = render_pdf(&loaded, &font, &options)?;
    assert!(pdf.starts_with(b"%PDF-"));
    assert_eq!(count(&pdf, b"/Type /Page\n"), pages);
    assert_eq!(count(&pdf, b"/MediaBox [0 0 595.27"), pages);
    // Text stays text, in fonts of the file's own.
    assert!(count(&pdf, b"LiberationSerif") > 0 && count(&pdf, b"LiberationSans") > 0);
    // A continuous layout is put on pages too.
    let continuous = RenderOptions {
        layout: LayoutMode::Continuous { width: None },
        ..options
    };
    let again = render_pdf(&loaded, &font, &continuous)?;
    assert_eq!(count(&again, b"/Type /Page\n"), pages);
    Ok(())
}

#[test]
fn documents_have_an_image_per_line() -> TestResult {
    let mut loaded = demo()?;
    let mut layout = LayoutFile::new(0, Vec::new());
    layout.add_break(5, DisplayHintKind::PageBreak);
    loaded.layout = Some(layout);
    let font = SmuflFont::bravura()?;
    let options = RenderOptions::default();
    let lines = layout_scene(&loaded, &font, &options)?.systems.len();

    let typst = export_document(&loaded, &font, &options, DocumentFormat::Typst, "lines")?;
    assert_eq!(typst.images.len(), lines);
    assert_eq!(typst.source.matches("#music(\"lines/").count(), lines);
    assert_eq!(typst.source.matches("#pagebreak()").count(), 1);
    assert!(
        typst
            .source
            .contains(r#"text(22pt, "Rock & \"Roll\" 100%")"#)
    );
    assert!(typst.source.contains("Rhythm Guitar – Standard tuning"));
    assert!(typst.source.contains("© Someone"));
    for (name, image) in &typst.images {
        assert!(name.ends_with(".svg"));
        // Letters are shapes.
        assert_eq!(count(image, b"<text"), 0, "{name}");
    }

    let latex = export_document(&loaded, &font, &options, DocumentFormat::Latex, "lines")?;
    assert_eq!(latex.images.len(), lines);
    assert!(latex.source.contains(r#"Rock \& "Roll" 100\%"#));
    assert_eq!(latex.source.matches("\\newpage").count(), 1);
    assert!(
        latex
            .images
            .iter()
            .all(|(_, pdf)| pdf.starts_with(b"%PDF-"))
    );

    let bare = RenderOptions {
        title: false,
        track_names: false,
        page_numbers: false,
        ..options
    };
    let latex = export_document(&loaded, &font, &bare, DocumentFormat::Latex, "lines")?;
    assert!(!latex.source.contains("Rock") && !latex.source.contains("Rhythm"));
    assert!(latex.source.contains("\\pagestyle{empty}"));
    let typst = export_document(&loaded, &font, &bare, DocumentFormat::Typst, "lines")?;
    assert!(!typst.source.contains("numbering"));
    Ok(())
}
