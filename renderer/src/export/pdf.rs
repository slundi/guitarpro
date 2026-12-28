//! SVG pages → one PDF file.

use std::collections::HashMap;

use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, TextStr};
use svg2pdf::ConversionOptions;

use crate::options::RenderError;

/// PDF's unit is the point.
const POINTS_PER_MM: f32 = 72.0 / 25.4;

pub(super) struct PdfPage {
    pub svg: String,
    pub width_mm: f32,
    pub height_mm: f32,
}

/// A PDF of `pages`, with its title and author when given.
pub(super) fn write_pdf(
    pages: &[PdfPage],
    title_and_author: Option<(&str, &str)>,
) -> Result<Vec<u8>, RenderError> {
    let mut next = Ref::new(1);
    let catalog = next.bump();
    let tree = next.bump();
    let page_ids: Vec<Ref> = pages.iter().map(|_| next.bump()).collect();
    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree)
        .kids(page_ids.iter().copied())
        .count(i32::try_from(pages.len()).unwrap_or(i32::MAX));
    for (page, id) in pages.iter().zip(page_ids) {
        let svg = super::text::parse(&page.svg)?;
        let (chunk, drawing) = svg2pdf::to_chunk(&svg, ConversionOptions::default())
            .map_err(|error| RenderError::Export(error.to_string()))?;
        // The page's objects, numbered after those already written.
        let mut numbers = HashMap::new();
        let mut number = |old: Ref| *numbers.entry(old).or_insert_with(|| next.bump());
        let drawing = number(drawing);
        pdf.extend(&chunk.renumber(number));

        let (width, height) = (
            page.width_mm * POINTS_PER_MM,
            page.height_mm * POINTS_PER_MM,
        );
        let content = next.bump();
        let mut writer = pdf.page(id);
        writer.media_box(Rect::new(0.0, 0.0, width, height));
        writer.parent(tree);
        writer.contents(content);
        let mut resources = writer.resources();
        resources.x_objects().pair(Name(b"Music"), drawing);
        resources.finish();
        writer.finish();
        // The drawing is one point wide and high.
        let mut stream = Content::new();
        stream.transform([width, 0.0, 0.0, height, 0.0, 0.0]);
        stream.x_object(Name(b"Music"));
        pdf.stream(content, &stream.finish());
    }
    let mut info = pdf.document_info(next.bump());
    info.creator(TextStr("guitar-io"));
    if let Some((title, author)) = title_and_author {
        if !title.is_empty() {
            info.title(TextStr(title));
        }
        if !author.is_empty() {
            info.author(TextStr(author));
        }
    }
    info.finish();
    Ok(pdf.finish())
}
