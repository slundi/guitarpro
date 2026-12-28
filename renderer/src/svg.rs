//! A scene → SVG text. Each glyph used is drawn once as a `<path>` in
//! `<defs>` (from the font's outline) and placed with `<use>`; colours are
//! `currentColor`, so CSS sets them.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::scene::{Item, Page, Rgb, Scene, SystemScene, TextAnchor, TextStyle};
#[cfg(feature = "export")]
use crate::smufl::Point;
use crate::smufl::{Glyph, Path, PathCommand, SmuflError, SmuflFont};

/// Ids of glyph definitions: `smufl-` and the SMuFL name.
const ID_PREFIX: &str = "smufl-";

/// A number with at most three decimals and no trailing zeros.
pub(crate) fn number(value: f32) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    if rounded == 0.0 {
        return "0".to_string(); // also for -0
    }
    let text = format!("{rounded:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// SVG path data for a glyph outline (y up) in the scene's y-down space.
pub(crate) fn path_data(path: &Path) -> String {
    path_data_with(path, -1.0)
}

/// SVG path data, each y multiplied by `y_sign` (1 for a scene shape,
/// already y down).
fn path_data_with(path: &Path, y_sign: f32) -> String {
    let mut data = String::new();
    let point = |data: &mut String, x: f32, y: f32| {
        let _ = write!(data, "{} {}", number(x), number(y * y_sign));
    };
    for command in path.commands() {
        if !data.is_empty() {
            data.push(' ');
        }
        match command {
            PathCommand::MoveTo(to) => {
                data.push_str("M ");
                point(&mut data, to.x, to.y);
            }
            PathCommand::LineTo(to) => {
                data.push_str("L ");
                point(&mut data, to.x, to.y);
            }
            PathCommand::QuadTo { control, to } => {
                data.push_str("Q ");
                point(&mut data, control.x, control.y);
                data.push(' ');
                point(&mut data, to.x, to.y);
            }
            PathCommand::CurveTo {
                control1,
                control2,
                to,
            } => {
                data.push_str("C ");
                point(&mut data, control1.x, control1.y);
                data.push(' ');
                point(&mut data, control2.x, control2.y);
                data.push(' ');
                point(&mut data, to.x, to.y);
            }
            PathCommand::Close => data.push('Z'),
        }
    }
    data
}

/// Text with XML's special characters escaped.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            // Not allowed in XML, even escaped.
            '\t' | '\n' | '\r' => escaped.push(' '),
            control if control.is_control() || matches!(control, '\u{fffe}' | '\u{ffff}') => {}
            other => escaped.push(other),
        }
    }
    escaped
}

fn write_item(out: &mut String, item: &Item, indent: &str) {
    let _ = match item {
        Item::Colored { color, item } => {
            let Rgb(red, green, blue) = color;
            let _ = writeln!(out, "{indent}<g fill=\"#{red:02x}{green:02x}{blue:02x}\">");
            write_item(out, item, &format!("{indent}  "));
            writeln!(out, "{indent}</g>")
        }
        Item::Glyph { glyph, at } => writeln!(
            out,
            "{indent}<use href=\"#{ID_PREFIX}{}\" x=\"{}\" y=\"{}\"/>",
            glyph.name(),
            number(at.x),
            number(at.y)
        ),
        Item::Scaled { glyph, at, scale } => writeln!(
            out,
            "{indent}<use href=\"#{ID_PREFIX}{}\" transform=\"translate({} {}) scale({})\"/>",
            glyph.name(),
            number(at.x),
            number(at.y),
            number(*scale)
        ),
        Item::Line {
            from,
            to,
            thickness,
        } => writeln!(
            out,
            "{indent}<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"currentColor\" stroke-width=\"{}\"/>",
            number(from.x),
            number(from.y),
            number(to.x),
            number(to.y),
            number(*thickness)
        ),
        Item::Shape { path } => {
            writeln!(out, "{indent}<path d=\"{}\"/>", path_data_with(path, 1.0))
        }
        Item::Text {
            text,
            at,
            size,
            style,
            anchor,
        } => writeln!(
            out,
            "{indent}<text x=\"{}\" y=\"{}\" font-size=\"{}\" {} text-anchor=\"{}\">{}</text>",
            number(at.x),
            number(at.y),
            number(*size),
            match style {
                TextStyle::Digits => "font-family=\"sans-serif\"",
                TextStyle::Upright => "font-family=\"serif\"",
                TextStyle::Italic => "font-family=\"serif\" font-style=\"italic\"",
            },
            match anchor {
                TextAnchor::Start => "start",
                TextAnchor::Middle => "middle",
                TextAnchor::End => "end",
            },
            escape(text)
        ),
    };
}

/// One SVG document per page of the scene: a page in millimetres when the
/// scene has them, else (a continuous layout) in pixels, `staff_space_px`
/// a staff space.
pub(crate) fn write_svg(
    scene: &Scene,
    font: &SmuflFont,
    staff_space_px: f32,
) -> Result<Vec<String>, SmuflError> {
    scene
        .pages
        .iter()
        .map(|page| {
            let systems = scene.systems.get(page.systems.clone()).unwrap_or_default();
            let (width, height) = match scene.millimetres_per_space {
                Some(millimetres) => (
                    format!("{}mm", number(page.width * millimetres)),
                    format!("{}mm", number(page.height * millimetres)),
                ),
                None => (
                    number(page.width * staff_space_px),
                    number(page.height * staff_space_px),
                ),
            };
            write_page(page, systems, font, (&width, &height))
        })
        .collect()
}

/// An SVG document of a page and its `systems`, its `viewBox` in staff spaces, its
/// `width` and `height` as given (with their unit).
fn write_page(
    page: &Page,
    systems: &[SystemScene],
    font: &SmuflFont,
    (width, height): (&str, &str),
) -> Result<String, SmuflError> {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\" width=\"{width}\" height=\"{height}\" fill=\"currentColor\">",
        number(page.width),
        number(page.height),
    );
    write_glyphs(&mut out, systems, font)?;
    if !page.items.is_empty() {
        out.push_str("<g class=\"heading\">\n");
        for item in &page.items {
            write_item(&mut out, item, "  ");
        }
        out.push_str("</g>\n");
    }
    for system in systems {
        let _ = writeln!(
            out,
            "<g class=\"system\" transform=\"translate({} {})\">",
            number(system.origin.x),
            number(system.origin.y)
        );
        for item in &system.items {
            write_item(&mut out, item, "  ");
        }
        write_bars(&mut out, system);
        out.push_str("</g>\n");
    }
    out.push_str("</svg>\n");
    Ok(out)
}

/// The bars of a system, a group each.
fn write_bars(out: &mut String, system: &SystemScene) {
    for bar in &system.bars {
        let _ = writeln!(out, "  <g class=\"bar\" data-bar=\"{}\">", bar.index);
        for item in &bar.items {
            write_item(out, item, "    ");
        }
        out.push_str("  </g>\n");
    }
}

/// `<defs>` of the glyphs `systems` use, each once.
fn write_glyphs(
    out: &mut String,
    systems: &[SystemScene],
    font: &SmuflFont,
) -> Result<(), SmuflError> {
    let used: BTreeSet<Glyph> = systems
        .iter()
        .flat_map(|system| {
            system
                .items
                .iter()
                .chain(system.bars.iter().flat_map(|bar| &bar.items))
        })
        .filter_map(|item| match item.plain() {
            Item::Glyph { glyph, .. } | Item::Scaled { glyph, .. } => Some(*glyph),
            _ => None,
        })
        .collect();
    out.push_str("<defs>\n");
    for glyph in used {
        let _ = writeln!(
            out,
            "  <path id=\"{ID_PREFIX}{}\" d=\"{}\"/>",
            glyph.name(),
            path_data(&font.outline(glyph)?)
        );
    }
    out.push_str("</defs>\n");
    Ok(())
}

/// An SVG of one system with its glyphs, sized in millimetres: `area` (left,
/// top, right, bottom) of its space.
#[cfg(feature = "export")]
pub(crate) fn system_image(
    system: &SystemScene,
    font: &SmuflFont,
    area: [f32; 4],
    millimetres: f32,
) -> Result<String, SmuflError> {
    let [left, top, right, bottom] = area;
    let page = Page {
        width: right - left,
        height: bottom - top,
        ..Page::default()
    };
    let mut placed = system.clone();
    placed.origin = Point::new(-left, -top);
    write_page(
        &page,
        &[placed],
        font,
        (
            &format!("{}mm", number(page.width * millimetres)),
            &format!("{}mm", number(page.height * millimetres)),
        ),
    )
}

/// An SVG of nothing but the glyphs `systems` use.
pub(crate) fn glyphs_document(
    systems: &[SystemScene],
    font: &SmuflFont,
) -> Result<String, SmuflError> {
    let mut out =
        String::from("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"0\" height=\"0\">\n");
    write_glyphs(&mut out, systems, font)?;
    out.push_str("</svg>\n");
    Ok(out)
}

/// An SVG of one system, its glyphs left out: `area` (left, top, right,
/// bottom) of its space, `scale` pixels a staff space. Its staff lines are
/// in a group of class `staff-lines`.
pub(crate) fn system_document(
    system: &SystemScene,
    [left, top, right, bottom]: [f32; 4],
    scale: f32,
) -> String {
    let (width, height) = (right - left, bottom - top);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" width=\"{}\" height=\"{}\" fill=\"currentColor\">",
        number(left),
        number(top),
        number(width),
        number(height),
        number(width * scale),
        number(height * scale),
    );
    let level = |item: &&Item| matches!(item, Item::Line { from, to, .. } if from.y == to.y);
    out.push_str("  <g class=\"staff-lines\">\n");
    for item in system.items.iter().filter(level) {
        write_item(&mut out, item, "    ");
    }
    out.push_str("  </g>\n");
    for item in system.items.iter().filter(|item| !level(item)) {
        write_item(&mut out, item, "  ");
    }
    write_bars(&mut out, system);
    out.push_str("</svg>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smufl::Point;

    #[test]
    fn numbers() {
        assert_eq!(number(1.0), "1");
        assert_eq!(number(0.5), "0.5");
        assert_eq!(number(-0.0001), "0");
        assert_eq!(number(1.23456), "1.235");
        assert_eq!(number(-2.5), "-2.5");
        assert_eq!(number(10.100), "10.1");
    }

    #[test]
    fn path_data_flips_y() {
        let mut path = Path::default();
        path.push(PathCommand::MoveTo(Point::new(0.0, 1.0)));
        path.push(PathCommand::LineTo(Point::new(1.0, -1.0)));
        path.push(PathCommand::QuadTo {
            control: Point::new(2.0, 0.0),
            to: Point::new(3.0, 0.5),
        });
        path.push(PathCommand::CurveTo {
            control1: Point::new(0.0, 0.0),
            control2: Point::new(1.0, 1.0),
            to: Point::new(2.0, 2.0),
        });
        path.push(PathCommand::Close);
        assert_eq!(
            path_data(&path),
            "M 0 -1 L 1 1 Q 2 0 3 -0.5 C 0 0 1 -1 2 -2 Z"
        );
    }
}
