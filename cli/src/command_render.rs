use std::path::Path;

use bpaf::Bpaf;

use guitarpro::model::optimized::LoadedScore;
use renderer::{LayoutMode, RenderOptions, SmuflFont, render_svg};

use crate::drawing::{DrawArgs, default_output, draw_args, load, positive, write};

/// Draw tracks (standard staves and/or tabs) as SVG with the Bravura font:
/// one file per page, or one continuous drawing
#[derive(Bpaf, Debug)]
#[bpaf(command("render-svg"))]
pub struct RenderSvgArgs {
    /// Output .svg file (default: the input's name with .svg); pages are
    /// written as NAME-1.svg, NAME-2.svg…
    #[bpaf(short, long, argument("PATH"))]
    pub output: Option<String>,

    /// Layout: pages (one SVG each) or continuous (one SVG, one line unless
    /// --width is given)
    #[bpaf(long, argument("LAYOUT"), fallback(LayoutMode::Pages))]
    pub layout: LayoutMode,

    /// Continuous layout: wrap the lines to this width, in pixels
    #[bpaf(long, argument("PX"))]
    pub width: Option<f32>,

    /// Pixels per staff space (continuous layout)
    #[bpaf(long, argument("PX"), fallback(8.0))]
    pub scale: f32,

    #[bpaf(external(draw_args))]
    pub draw: DrawArgs,
}

pub fn run(args: &RenderSvgArgs) -> anyhow::Result<()> {
    let loaded = load(&args.draw)?;
    let options = options(args, &loaded)?;
    let documents = render_svg(&loaded, &SmuflFont::bravura()?, &options)?;
    let output = args
        .output
        .clone()
        .unwrap_or_else(|| default_output(&args.draw.input, "svg"));
    let paged = matches!(options.layout, LayoutMode::Pages);
    for (index, svg) in documents.iter().enumerate() {
        let path = if paged {
            page_output(&output, index + 1)
        } else {
            output.clone()
        };
        write(&path, svg.as_bytes())?;
    }
    Ok(())
}

fn options(args: &RenderSvgArgs, loaded: &LoadedScore) -> anyhow::Result<RenderOptions> {
    if !(args.scale.is_finite() && args.scale > 0.0) {
        anyhow::bail!("--scale must be a positive number");
    }
    let width = positive(args.width, "--width")?;
    let layout = match (args.layout, width) {
        (LayoutMode::Continuous { .. }, Some(pixels)) => LayoutMode::Continuous {
            width: Some(pixels / args.scale),
        },
        (LayoutMode::Pages, Some(_)) => anyhow::bail!("--width is for --layout continuous"),
        (layout, None) => layout,
    };
    Ok(RenderOptions {
        layout,
        staff_space_px: args.scale,
        ..crate::drawing::options(&args.draw, loaded)?
    })
}

/// A page's file: `output` with `-<page>` before its extension.
fn page_output(output: &str, page: usize) -> String {
    let path = Path::new(output);
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = path.extension().map_or_else(
        || "svg".to_string(),
        |ext| ext.to_string_lossy().into_owned(),
    );
    path.with_file_name(format!("{stem}-{page}.{extension}"))
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use guitarpro::model::optimized::display::LayoutFile;
    use renderer::ChordDisplay;

    use super::*;

    fn args(input: &str, output: Option<String>) -> RenderSvgArgs {
        RenderSvgArgs {
            output,
            layout: LayoutMode::Pages,
            width: None,
            scale: 8.0,
            draw: crate::drawing::tests::args(input),
        }
    }

    #[test]
    fn renders_pages() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let output = dir.path().join("keysig.svg");
        let output_text = output.to_string_lossy().into_owned();
        run(&args("../test/keysig.gp5", Some(output_text)))?;
        let svg = std::fs::read_to_string(dir.path().join("keysig-1.svg"))?;
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("width=\"210mm\""));
        assert!(svg.contains("smufl-gClef8vb"));
        Ok(())
    }

    #[test]
    fn renders_continuous_with_breaks_and_layout_files() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let output = dir.path().join("out.svg");
        let layout_path = dir.path().join("out.msorlayout");
        let mut first = args(
            "../test/keysig.gp5",
            Some(output.to_string_lossy().into_owned()),
        );
        first.layout = LayoutMode::Continuous { width: None };
        // Wide enough that only the breaks start lines.
        first.width = Some(100_000.0);
        first.draw.bar_count = None;
        first.draw.system_break = Some("3, 5".to_string());
        first.draw.page_break = Some("7".to_string());
        first.draw.write_layout = Some(layout_path.to_string_lossy().into_owned());
        run(&first)?;
        let svg = std::fs::read_to_string(&output)?;
        // Breaks before bars 3, 5 and 7: four lines.
        assert_eq!(svg.matches("class=\"system\"").count(), 4);

        let layout = LayoutFile::from_bytes(&std::fs::read(&layout_path)?)?;
        assert_eq!(layout.hints.len(), 3);
        let mut second = args(
            "../test/keysig.gp5",
            Some(output.to_string_lossy().into_owned()),
        );
        second.layout = LayoutMode::Continuous { width: None };
        second.width = Some(100_000.0);
        second.draw.bar_count = None;
        second.draw.layout_file = Some(layout_path.to_string_lossy().into_owned());
        run(&second)?;
        assert_eq!(
            std::fs::read_to_string(&output)?
                .matches("class=\"system\"")
                .count(),
            4
        );
        Ok(())
    }

    #[test]
    fn checks_its_options() -> anyhow::Result<()> {
        let score = load(&crate::drawing::tests::args("../test/keysig.gp5"))?;
        let mut bad = args("x.gp5", None);
        bad.scale = -1.0;
        assert!(options(&bad, &score).is_err());
        let mut bad = args("x.gp5", None);
        bad.width = Some(800.0);
        assert!(options(&bad, &score).is_err(), "--width needs continuous");
        let mut wrapped = args("x.gp5", None);
        wrapped.layout = LayoutMode::Continuous { width: None };
        wrapped.width = Some(800.0);
        assert_eq!(
            options(&wrapped, &score)?.layout,
            LayoutMode::Continuous { width: Some(100.0) }
        );
        assert_eq!(page_output("dir/song.svg", 2), "dir/song-2.svg");
        assert_eq!(page_output("song", 1), "song-1.svg");
        Ok(())
    }

    #[test]
    fn reports_a_missing_track() {
        let mut missing = args(
            "../test/keysig.gp5",
            Some("/nonexistent/out.svg".to_string()),
        );
        missing.draw.track_index = Some("99".to_string());
        assert!(run(&missing).is_err());
    }

    #[test]
    fn chords_and_hammer_letters_are_options() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let output = dir.path().join("out.svg");
        let mut wanted = args(
            "../test/Chords.gp5",
            Some(output.to_string_lossy().into_owned()),
        );
        wanted.layout = LayoutMode::Continuous { width: None };
        run(&wanted)?;
        let names = std::fs::read_to_string(&output)?;
        assert!(names.contains(">C7<") && !names.contains("fretboardFilledCircle"));
        wanted.draw.chords = ChordDisplay::Diagrams;
        run(&wanted)?;
        assert!(std::fs::read_to_string(&output)?.contains("fretboardFilledCircle"));
        wanted.draw.chords = ChordDisplay::Off;
        run(&wanted)?;
        assert!(!std::fs::read_to_string(&output)?.contains(">C7<"));

        wanted.draw.input = "../test/slur_hammer_slur.gp".to_string();
        run(&wanted)?;
        let with = std::fs::read_to_string(&output)?;
        wanted.draw.no_hammer_letters = true;
        run(&wanted)?;
        let without = std::fs::read_to_string(&output)?;
        assert!(with.contains(">H<") && !without.contains(">H<"));
        Ok(())
    }
}
