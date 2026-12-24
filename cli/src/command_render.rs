use std::path::Path;

use anyhow::Context;
use bpaf::Bpaf;

use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::model::optimized::LoadedScore;
use guitarpro::model::optimized::display::{DisplayHintKind, LayoutFile, layout_checksum};
use renderer::{
    ChordDisplay, LayoutMode, PageSize, RenderOptions, SmuflFont, StaffChoice,
    TAB_LINE_SPACING_RANGE, TabRhythm, TabStems, render_svg,
};

use crate::loader::load_song_and_score;

/// Draw tracks (standard staves and/or tabs) as SVG with the Bravura font:
/// one file per page, or one continuous drawing
#[derive(Bpaf, Debug)]
#[bpaf(command("render-svg"))]
pub struct RenderSvgArgs {
    /// Input score file (.gp3/.gp4/.gp5/.gp/.gpx/.mscz)
    #[bpaf(short, long, argument("PATH"))]
    pub input: String,

    /// Output .svg file (default: the input's name with .svg); pages are
    /// written as NAME-1.svg, NAME-2.svg…
    #[bpaf(short, long, argument("PATH"))]
    pub output: Option<String>,

    /// The tracks, by 0-based index, comma-separated (e.g. 0,2), or 'all'
    /// (default: the first)
    #[bpaf(long("track-index"), argument("INDICES"))]
    pub track_index: Option<String>,

    /// A fixed number of bars on each line (default: as many as fit)
    #[bpaf(long("bars-per-line"), argument("COUNT"))]
    pub bars_per_line: Option<u16>,

    /// The first bar drawn, from 1
    #[bpaf(long("first-bar"), argument("BAR"), fallback(1))]
    pub first_bar: u16,

    /// How many bars to draw (default: to the end)
    #[bpaf(long("bar-count"), argument("COUNT"))]
    pub bar_count: Option<u16>,

    /// Layout: pages (one SVG each) or continuous (one SVG, one line unless
    /// --width is given)
    #[bpaf(long, argument("LAYOUT"), fallback(LayoutMode::Pages))]
    pub layout: LayoutMode,

    /// Continuous layout: wrap the lines to this width, in pixels
    #[bpaf(long, argument("PX"))]
    pub width: Option<f32>,

    /// Page size: a4, letter or WIDTHxHEIGHT in mm (default: the file's,
    /// else a4)
    #[bpaf(long, argument("SIZE"))]
    pub page: Option<PageSize>,

    /// Staff space on pages, in mm (default: the file's, else 1.75)
    #[bpaf(long("staff-space"), argument("MM"))]
    pub staff_space: Option<f32>,

    /// Start a new line at these bars (from 1, comma-separated)
    #[bpaf(long("system-break"), argument("BARS"))]
    pub system_break: Option<String>,

    /// Start a new page at these bars (from 1, comma-separated)
    #[bpaf(long("page-break"), argument("BARS"))]
    pub page_break: Option<String>,

    /// Read system and page breaks from a .msorlayout file
    #[bpaf(long("layout-file"), argument("PATH"))]
    pub layout_file: Option<String>,

    /// Write the breaks used (layout file and options) to a .msorlayout
    /// file
    #[bpaf(long("write-layout"), argument("PATH"))]
    pub write_layout: Option<String>,

    /// Pixels per staff space (continuous layout)
    #[bpaf(long, argument("PX"), fallback(8.0))]
    pub scale: f32,

    /// Staves shown: file (as the file says), score, tab or both
    #[bpaf(long, argument("STAVES"), fallback(StaffChoice::FromFile))]
    pub staves: StaffChoice,

    /// Rhythm on the tab: auto (when the score is hidden), always or never
    #[bpaf(long("tab-rhythm"), argument("WHEN"), fallback(TabRhythm::Auto))]
    pub tab_rhythm: TabRhythm,

    /// Where the tab's stems go: below, through or above
    #[bpaf(long("tab-stems"), argument("WHERE"), fallback(TabStems::Below))]
    pub tab_stems: TabStems,

    /// Distance between the tab's lines, in staff spaces (1 to 3)
    #[bpaf(long("tab-spacing"), argument("SPACES"), fallback(1.5))]
    pub tab_spacing: f32,

    /// Chords over the beats: off, names, or diagrams (with their names)
    #[bpaf(long, argument("WHAT"), fallback(ChordDisplay::Names))]
    pub chords: ChordDisplay,

    /// Leave out the "H" and "P" of hammer-ons and pull-offs on the tab
    #[bpaf(long("no-hammer-letters"))]
    pub no_hammer_letters: bool,
}

pub fn run(args: &RenderSvgArgs) -> anyhow::Result<()> {
    let (song, _format, loaded) = load_song_and_score(&args.input)?;
    let mut loaded = match loaded {
        Some(loaded) => loaded,
        None => legacy_song_to_loaded_score(&song),
    };
    let song_bytes =
        std::fs::read(&args.input).with_context(|| format!("cannot read '{}'", args.input))?;
    let layout = layout_file(args, &song_bytes)?;
    if let (Some(path), Some(layout)) = (&args.write_layout, &layout) {
        std::fs::write(path, layout.to_bytes()?)
            .with_context(|| format!("cannot write '{path}'"))?;
        eprintln!("Written: {path}");
    }
    loaded.layout = layout;
    let font = SmuflFont::bravura()?;
    let options = options(args, &loaded)?;
    let documents = render_svg(&loaded, &font, &options)?;
    let output = args
        .output
        .clone()
        .unwrap_or_else(|| default_output(&args.input));
    let paged = matches!(options.layout, LayoutMode::Pages);
    for (index, svg) in documents.iter().enumerate() {
        let path = if paged {
            page_output(&output, index + 1)
        } else {
            output.clone()
        };
        std::fs::write(&path, svg).with_context(|| format!("cannot write '{path}'"))?;
        eprintln!("Written: {path}");
    }
    Ok(())
}

/// The breaks of `--layout-file` and of the break options together; `None`
/// when there are none.
fn layout_file(args: &RenderSvgArgs, song_bytes: &[u8]) -> anyhow::Result<Option<LayoutFile>> {
    let mut layout = match &args.layout_file {
        Some(path) => {
            let bytes = std::fs::read(path).with_context(|| format!("cannot read '{path}'"))?;
            let layout = LayoutFile::from_bytes(&bytes).with_context(|| format!("'{path}'"))?;
            if !layout.matches_song(song_bytes) {
                eprintln!("Warning: '{path}' was made for another version of this file");
            }
            Some(layout)
        }
        None => None,
    };
    let mut add = |list: &Option<String>, kind: DisplayHintKind, option: &str| {
        let bars = bar_list(list.as_deref(), option)?;
        if !bars.is_empty() {
            let layout = layout
                .get_or_insert_with(|| LayoutFile::new(layout_checksum(song_bytes), Vec::new()));
            for bar in bars {
                layout.add_break(bar, kind.clone());
            }
        }
        anyhow::Ok(())
    };
    add(
        &args.system_break,
        DisplayHintKind::SystemBreak,
        "--system-break",
    )?;
    add(&args.page_break, DisplayHintKind::PageBreak, "--page-break")?;
    Ok(layout)
}

/// Comma-separated bars counted from 1, as 0-based indices.
fn bar_list(list: Option<&str>, option: &str) -> anyhow::Result<Vec<u16>> {
    list.into_iter()
        .flat_map(|list| list.split(','))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| match part.parse::<u16>() {
            Ok(bar) if bar >= 1 => Ok(bar - 1),
            _ => anyhow::bail!("{option}: '{part}' is not a bar number (from 1)"),
        })
        .collect()
}

/// `--track-index`: comma-separated indices, or `all`.
fn track_list(list: Option<&str>, count: usize) -> anyhow::Result<Vec<usize>> {
    let Some(list) = list else {
        return Ok(vec![0]);
    };
    if list.trim().eq_ignore_ascii_case("all") {
        return Ok((0..count).collect());
    }
    list.split(',')
        .map(str::trim)
        .map(|part| {
            part.parse::<usize>()
                .with_context(|| format!("invalid track index '{part}': must be a number"))
        })
        .collect()
}

fn options(args: &RenderSvgArgs, loaded: &LoadedScore) -> anyhow::Result<RenderOptions> {
    if args.first_bar == 0 {
        anyhow::bail!("--first-bar counts from 1");
    }
    if args.bars_per_line == Some(0) {
        anyhow::bail!("--bars-per-line must be at least 1");
    }
    if !(args.scale.is_finite() && args.scale > 0.0) {
        anyhow::bail!("--scale must be a positive number");
    }
    if !TAB_LINE_SPACING_RANGE.contains(&args.tab_spacing) {
        anyhow::bail!("--tab-spacing must be from 1 to 3");
    }
    let positive = |value: Option<f32>, option: &str| match value {
        Some(number) if !(number.is_finite() && number > 0.0) => {
            anyhow::bail!("{option} must be a positive number")
        }
        _ => Ok(value),
    };
    let width = positive(args.width, "--width")?;
    let staff_space = positive(args.staff_space, "--staff-space")?;
    let layout = match (args.layout, width) {
        (LayoutMode::Continuous { .. }, Some(pixels)) => LayoutMode::Continuous {
            width: Some(pixels / args.scale),
        },
        (LayoutMode::Pages, Some(_)) => anyhow::bail!("--width is for --layout continuous"),
        (layout, None) => layout,
    };
    Ok(RenderOptions {
        tracks: track_list(args.track_index.as_deref(), loaded.score.tracks.len())?,
        bars_per_system: args.bars_per_line,
        layout,
        page: args.page,
        staff_space_mm: staff_space,
        first_bar: args.first_bar - 1,
        bar_count: args.bar_count,
        staff_space_px: args.scale,
        staves: args.staves,
        tab_rhythm: args.tab_rhythm,
        tab_stems: args.tab_stems,
        tab_line_spacing: args.tab_spacing,
        chords: args.chords,
        hammer_letters: !args.no_hammer_letters,
    })
}

/// `input` with the `.svg` extension.
fn default_output(input: &str) -> String {
    Path::new(input)
        .with_extension("svg")
        .to_string_lossy()
        .into_owned()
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
    use super::*;

    fn args(input: &str, output: Option<String>) -> RenderSvgArgs {
        RenderSvgArgs {
            input: input.to_string(),
            output,
            track_index: None,
            bars_per_line: None,
            first_bar: 1,
            bar_count: Some(4),
            layout: LayoutMode::Pages,
            width: None,
            page: None,
            staff_space: None,
            system_break: None,
            page_break: None,
            layout_file: None,
            write_layout: None,
            scale: 8.0,
            staves: StaffChoice::FromFile,
            tab_rhythm: TabRhythm::Auto,
            tab_stems: TabStems::Below,
            tab_spacing: 1.5,
            chords: ChordDisplay::Names,
            no_hammer_letters: false,
        }
    }

    fn loaded(path: &str) -> anyhow::Result<LoadedScore> {
        let (song, _, loaded) = load_song_and_score(path)?;
        Ok(loaded.unwrap_or_else(|| legacy_song_to_loaded_score(&song)))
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
        first.bar_count = None;
        first.system_break = Some("3, 5".to_string());
        first.page_break = Some("7".to_string());
        first.write_layout = Some(layout_path.to_string_lossy().into_owned());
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
        second.bar_count = None;
        second.layout_file = Some(layout_path.to_string_lossy().into_owned());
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
        let score = loaded("../test/keysig.gp5")?;
        let mut bad = args("x.gp5", None);
        bad.first_bar = 0;
        assert!(options(&bad, &score).is_err());
        let mut bad = args("x.gp5", None);
        bad.bars_per_line = Some(0);
        assert!(options(&bad, &score).is_err());
        let mut bad = args("x.gp5", None);
        bad.scale = -1.0;
        assert!(options(&bad, &score).is_err());
        let mut bad = args("x.gp5", None);
        bad.tab_spacing = 5.0;
        assert!(options(&bad, &score).is_err());
        let mut bad = args("x.gp5", None);
        bad.width = Some(800.0);
        assert!(options(&bad, &score).is_err(), "--width needs continuous");
        let mut bad = args("x.gp5", None);
        bad.staff_space = Some(0.0);
        assert!(options(&bad, &score).is_err());
        let mut wrapped = args("x.gp5", None);
        wrapped.layout = LayoutMode::Continuous { width: None };
        wrapped.width = Some(800.0);
        assert_eq!(
            options(&wrapped, &score)?.layout,
            LayoutMode::Continuous { width: Some(100.0) }
        );
        let good = options(&args("x.gp5", None), &score)?;
        assert_eq!(good.first_bar, 0);
        assert_eq!(good.tracks, vec![0]);
        assert_eq!(default_output("song.gp5"), "song.svg");
        assert_eq!(page_output("dir/song.svg", 2), "dir/song-2.svg");
        assert_eq!(page_output("song", 1), "song-1.svg");
        Ok(())
    }

    #[test]
    fn lists_of_tracks_and_bars() -> anyhow::Result<()> {
        assert_eq!(track_list(None, 3)?, vec![0]);
        assert_eq!(track_list(Some("all"), 3)?, vec![0, 1, 2]);
        assert_eq!(track_list(Some("2, 0"), 3)?, vec![2, 0]);
        assert!(track_list(Some("x"), 3).is_err());
        assert_eq!(bar_list(Some("1,4"), "--system-break")?, vec![0, 3]);
        assert_eq!(bar_list(None, "--system-break")?, Vec::<u16>::new());
        let error = bar_list(Some("0"), "--page-break").err();
        assert!(error.is_some_and(|error| error.to_string().contains("--page-break")));
        Ok(())
    }

    #[test]
    fn reports_a_missing_track() {
        let mut missing = args(
            "../test/keysig.gp5",
            Some("/nonexistent/out.svg".to_string()),
        );
        missing.track_index = Some("99".to_string());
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
        wanted.chords = ChordDisplay::Diagrams;
        run(&wanted)?;
        assert!(std::fs::read_to_string(&output)?.contains("fretboardFilledCircle"));
        wanted.chords = ChordDisplay::Off;
        run(&wanted)?;
        assert!(!std::fs::read_to_string(&output)?.contains(">C7<"));

        wanted.input = "../test/slur_hammer_slur.gp".to_string();
        run(&wanted)?;
        let with = std::fs::read_to_string(&output)?;
        wanted.no_hammer_letters = true;
        run(&wanted)?;
        let without = std::fs::read_to_string(&output)?;
        assert!(with.contains(">H<") && !without.contains(">H<"));
        Ok(())
    }
}
