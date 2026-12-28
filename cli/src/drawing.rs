//! What the drawing commands (`render-svg`, `export-pdf`, `export-typst`,
//! `export-latex`) share: the score, the tracks and bars, and how they look.

use std::path::Path;

use anyhow::Context;
use bpaf::Bpaf;

use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::model::optimized::LoadedScore;
use guitarpro::model::optimized::display::{DisplayHintKind, LayoutFile, layout_checksum};
use renderer::{
    ChordDisplay, ChordSource, DEFAULT_OUTSIDE_COLOR, FingerColoring, FingerColors, FingerSource,
    PageSize, RenderOptions, Rgb, ScaleDiagrams, ScaleDisplay, ScaleId, ScaleSource, StaffChoice,
    TAB_LINE_SPACING_RANGE, TabRhythm, TabStems,
};

use crate::loader::load_song_and_score;

#[derive(Bpaf, Debug, Clone)]
pub struct DrawArgs {
    /// Input score file (.gp3/.gp4/.gp5/.gp/.gpx/.mscz)
    #[bpaf(short, long, argument("PATH"))]
    pub input: String,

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

    /// Show the chords the notes make, instead of the file's ones
    #[bpaf(long("detect-chords"))]
    pub detect_chords: bool,

    /// Draw bars that repeat the ones before as measure-repeat signs
    #[bpaf(long("detect-repeats"))]
    pub detect_repeats: bool,

    /// Color the notes by fretting finger (the file's, else worked out),
    /// the finger's number beside each head
    #[bpaf(long)]
    pub fingering: bool,

    /// The colors of the index, middle, ring and pinky, as #rrggbb
    /// separated by commas (implies --fingering)
    #[bpaf(long("finger-colors"), argument("COLORS"), optional)]
    pub finger_colors: Option<FingerColors>,

    /// Show the name of the scale the notes make, where it changes
    #[bpaf(long)]
    pub scales: bool,

    /// Neck diagrams of the scales: off, once (before the music) or
    /// changes (where each starts)
    #[bpaf(
        long("scale-diagrams"),
        argument("WHERE"),
        fallback(ScaleDiagrams::Off)
    )]
    pub scale_diagrams: ScaleDiagrams,

    /// Color the notes outside their scale
    #[bpaf(long("mark-outside"))]
    pub mark_outside: bool,

    /// The color of the notes outside their scale, as #rrggbb (implies
    /// --mark-outside)
    #[bpaf(long("outside-color"), argument("COLOR"), optional)]
    pub outside_color: Option<Rgb>,

    /// Use this scale everywhere instead of the detected ones, e.g.
    /// "A minor pentatonic" (alone: shows its name)
    #[bpaf(long("scale-name"), argument("SCALE"), optional)]
    pub scale_name: Option<ScaleId>,

    /// Leave out the "H" and "P" of hammer-ons and pull-offs on the tab
    #[bpaf(long("no-hammer-letters"))]
    pub no_hammer_letters: bool,

    /// Pages: leave out the title, the artist and the credits
    #[bpaf(long("no-title"))]
    pub no_title: bool,

    /// Pages: leave out the tracks' names and tunings
    #[bpaf(long("no-track-names"))]
    pub no_track_names: bool,

    /// Pages: leave out the bar numbers
    #[bpaf(long("no-bar-numbers"))]
    pub no_bar_numbers: bool,

    /// Pages: leave out the page numbers
    #[bpaf(long("no-page-numbers"))]
    pub no_page_numbers: bool,
}

/// The score of `args`, with the breaks of its layout file and options.
pub fn load(args: &DrawArgs) -> anyhow::Result<LoadedScore> {
    let (song, _format, loaded) = load_song_and_score(&args.input)?;
    let mut loaded = match loaded {
        Some(loaded) => loaded,
        None => legacy_song_to_loaded_score(&song),
    };
    let song_bytes =
        std::fs::read(&args.input).with_context(|| format!("cannot read '{}'", args.input))?;
    let layout = layout_file(args, &song_bytes)?;
    if let (Some(path), Some(layout)) = (&args.write_layout, &layout) {
        write(path, &layout.to_bytes()?)?;
    }
    loaded.layout = layout;
    Ok(loaded)
}

/// Writes a file, and says so.
pub fn write(path: &str, content: &[u8]) -> anyhow::Result<()> {
    std::fs::write(path, content).with_context(|| format!("cannot write '{path}'"))?;
    eprintln!("Written: {path}");
    Ok(())
}

/// `input` with another extension.
pub fn default_output(input: &str, extension: &str) -> String {
    Path::new(input)
        .with_extension(extension)
        .to_string_lossy()
        .into_owned()
}

/// `value` of `option`, if it is a positive number.
pub fn positive(value: Option<f32>, option: &str) -> anyhow::Result<Option<f32>> {
    match value {
        Some(number) if !(number.is_finite() && number > 0.0) => {
            anyhow::bail!("{option} must be a positive number")
        }
        _ => Ok(value),
    }
}

/// What to draw, on pages.
pub fn options(args: &DrawArgs, loaded: &LoadedScore) -> anyhow::Result<RenderOptions> {
    if args.first_bar == 0 {
        anyhow::bail!("--first-bar counts from 1");
    }
    if args.bars_per_line == Some(0) {
        anyhow::bail!("--bars-per-line must be at least 1");
    }
    if !TAB_LINE_SPACING_RANGE.contains(&args.tab_spacing) {
        anyhow::bail!("--tab-spacing must be from 1 to 3");
    }
    Ok(RenderOptions {
        tracks: track_list(args.track_index.as_deref(), loaded.score.tracks.len())?,
        bars_per_system: args.bars_per_line,
        page: args.page,
        staff_space_mm: positive(args.staff_space, "--staff-space")?,
        first_bar: args.first_bar - 1,
        bar_count: args.bar_count,
        staves: args.staves,
        tab_rhythm: args.tab_rhythm,
        tab_stems: args.tab_stems,
        tab_line_spacing: args.tab_spacing,
        chords: args.chords,
        chord_source: if args.detect_chords {
            ChordSource::Detected
        } else {
            ChordSource::File
        },
        detect_repeats: args.detect_repeats,
        fingering: (args.fingering || args.finger_colors.is_some()).then(|| FingerColoring {
            colors: args.finger_colors.unwrap_or_default(),
            source: FingerSource::FileThenAnalysis,
        }),
        scales: scale_display(args),
        hammer_letters: !args.no_hammer_letters,
        title: !args.no_title,
        track_names: !args.no_track_names,
        bar_numbers: !args.no_bar_numbers,
        page_numbers: !args.no_page_numbers,
        ..RenderOptions::default()
    })
}

/// What the scale options ask for; `None` when there is none.
fn scale_display(args: &DrawArgs) -> Option<ScaleDisplay> {
    let outside = args
        .outside_color
        .or_else(|| args.mark_outside.then_some(DEFAULT_OUTSIDE_COLOR));
    let diagrams = args.scale_diagrams;
    let shown = args.scales || outside.is_some() || diagrams != ScaleDiagrams::Off;
    (shown || args.scale_name.is_some()).then(|| ScaleDisplay {
        names: args.scales || !shown,
        diagrams,
        outside,
        source: args
            .scale_name
            .map_or(ScaleSource::Detected, ScaleSource::Forced),
    })
}

/// The breaks of `--layout-file` and of the break options together; `None`
/// when there are none.
fn layout_file(args: &DrawArgs, song_bytes: &[u8]) -> anyhow::Result<Option<LayoutFile>> {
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
pub fn track_list(list: Option<&str>, count: usize) -> anyhow::Result<Vec<usize>> {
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

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The first four bars of the first track of `input`.
    pub fn args(input: &str) -> DrawArgs {
        DrawArgs {
            input: input.to_string(),
            track_index: None,
            bars_per_line: None,
            first_bar: 1,
            bar_count: Some(4),
            page: None,
            staff_space: None,
            system_break: None,
            page_break: None,
            layout_file: None,
            write_layout: None,
            staves: StaffChoice::FromFile,
            tab_rhythm: TabRhythm::Auto,
            tab_stems: TabStems::Below,
            tab_spacing: 1.5,
            chords: ChordDisplay::Names,
            detect_chords: false,
            detect_repeats: false,
            fingering: false,
            finger_colors: None,
            scales: false,
            scale_diagrams: ScaleDiagrams::Off,
            mark_outside: false,
            outside_color: None,
            scale_name: None,
            no_hammer_letters: false,
            no_title: false,
            no_track_names: false,
            no_bar_numbers: false,
            no_page_numbers: false,
        }
    }

    #[test]
    fn checks_its_options() -> anyhow::Result<()> {
        let good = args("../test/keysig.gp5");
        let score = load(&good)?;
        let bad = |change: &dyn Fn(&mut DrawArgs)| {
            let mut args = good.clone();
            change(&mut args);
            options(&args, &score).is_err()
        };
        assert!(bad(&|args| args.first_bar = 0));
        assert!(bad(&|args| args.bars_per_line = Some(0)));
        assert!(bad(&|args| args.tab_spacing = 5.0));
        assert!(bad(&|args| args.staff_space = Some(0.0)));
        let good = options(&good, &score)?;
        assert_eq!(good.first_bar, 0);
        assert_eq!(good.tracks, vec![0]);
        assert_eq!(default_output("song.gp5", "svg"), "song.svg");
        Ok(())
    }

    #[test]
    fn scale_options() {
        let mut args = args("../test/keysig.gp5");
        assert_eq!(scale_display(&args), None);
        args.scale_name = "a minor pentatonic".parse().ok();
        let forced = scale_display(&args);
        assert!(forced.is_some_and(|shown| shown.names && shown.outside.is_none()));
        args.scale_name = None;
        args.mark_outside = true;
        assert_eq!(
            scale_display(&args),
            Some(ScaleDisplay {
                names: false,
                outside: Some(DEFAULT_OUTSIDE_COLOR),
                ..ScaleDisplay::default()
            })
        );
        args.outside_color = Some(Rgb(1, 2, 3));
        args.scales = true;
        let both = scale_display(&args);
        assert!(both.is_some_and(|shown| shown.names && shown.outside == Some(Rgb(1, 2, 3))));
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
}
