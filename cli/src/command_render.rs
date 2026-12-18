use std::path::Path;

use anyhow::Context;
use bpaf::Bpaf;

use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use renderer::{RenderOptions, SmuflFont, render_svg};

use crate::loader::load_song_and_score;

/// Draw a track's standard staff as SVG with the Bravura font (renderer
/// phase 1: first voice only, no beams, ties or tab yet)
#[derive(Bpaf, Debug)]
#[bpaf(command("render-svg"))]
pub struct RenderSvgArgs {
    /// Input score file (.gp3/.gp4/.gp5/.gp/.gpx/.mscz)
    #[bpaf(short, long, argument("PATH"))]
    pub input: String,

    /// Output .svg file (default: the input's name with .svg)
    #[bpaf(short, long, argument("PATH"))]
    pub output: Option<String>,

    /// The track, by 0-based index
    #[bpaf(long("track-index"), argument("INDEX"), fallback(0))]
    pub track_index: usize,

    /// Bars on each line
    #[bpaf(long("bars-per-line"), argument("COUNT"), fallback(4))]
    pub bars_per_line: u16,

    /// The first bar drawn, from 1
    #[bpaf(long("first-bar"), argument("BAR"), fallback(1))]
    pub first_bar: u16,

    /// How many bars to draw (default: to the end)
    #[bpaf(long("bar-count"), argument("COUNT"))]
    pub bar_count: Option<u16>,

    /// Pixels per staff space
    #[bpaf(long, argument("PX"), fallback(8.0))]
    pub scale: f32,
}

pub fn run(args: &RenderSvgArgs) -> anyhow::Result<()> {
    let (song, _format, loaded) = load_song_and_score(&args.input)?;
    let loaded = match loaded {
        Some(loaded) => loaded,
        None => legacy_song_to_loaded_score(&song),
    };
    let font = SmuflFont::bravura()?;
    let options = options(args)?;
    let svg = render_svg(&loaded, &font, &options)?;
    let output = args
        .output
        .clone()
        .unwrap_or_else(|| default_output(&args.input));
    std::fs::write(&output, svg).with_context(|| format!("cannot write '{output}'"))?;
    eprintln!("Written: {output}");
    Ok(())
}

fn options(args: &RenderSvgArgs) -> anyhow::Result<RenderOptions> {
    if args.first_bar == 0 {
        anyhow::bail!("--first-bar counts from 1");
    }
    if args.bars_per_line == 0 {
        anyhow::bail!("--bars-per-line must be at least 1");
    }
    if !(args.scale.is_finite() && args.scale > 0.0) {
        anyhow::bail!("--scale must be a positive number");
    }
    Ok(RenderOptions {
        track: args.track_index,
        bars_per_system: args.bars_per_line,
        first_bar: args.first_bar - 1,
        bar_count: args.bar_count,
        staff_space_px: args.scale,
    })
}

/// `input` with the `.svg` extension.
fn default_output(input: &str) -> String {
    Path::new(input)
        .with_extension("svg")
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(input: &str, output: Option<String>) -> RenderSvgArgs {
        RenderSvgArgs {
            input: input.to_string(),
            output,
            track_index: 0,
            bars_per_line: 4,
            first_bar: 1,
            bar_count: Some(4),
            scale: 8.0,
        }
    }

    #[test]
    fn renders_a_file() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let output = dir.path().join("keysig.svg");
        let output_text = output.to_string_lossy().into_owned();
        run(&args("../test/keysig.gp5", Some(output_text)))?;
        let svg = std::fs::read_to_string(&output)?;
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("smufl-gClef8vb"));
        Ok(())
    }

    #[test]
    fn checks_its_options() {
        let mut bad = args("x.gp5", None);
        bad.first_bar = 0;
        assert!(options(&bad).is_err());
        let mut bad = args("x.gp5", None);
        bad.bars_per_line = 0;
        assert!(options(&bad).is_err());
        let mut bad = args("x.gp5", None);
        bad.scale = -1.0;
        assert!(options(&bad).is_err());
        let good = options(&args("x.gp5", None)).ok();
        assert_eq!(good.map(|options| options.first_bar), Some(0));
        assert_eq!(default_output("song.gp5"), "song.svg");
    }

    #[test]
    fn reports_a_missing_track() {
        let mut missing = args(
            "../test/keysig.gp5",
            Some("/nonexistent/out.svg".to_string()),
        );
        missing.track_index = 99;
        assert!(run(&missing).is_err());
    }
}
