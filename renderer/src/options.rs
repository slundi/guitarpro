//! What to draw and how big, and what can go wrong.

use std::str::FromStr;

use guitarpro::analysis::scale_track::ScaleId;

use crate::scene::Rgb;
use crate::smufl::SmuflError;

/// Which staves a track shows.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum StaffChoice {
    /// As the file says (its staves, and Guitar Pro 3–5's notation and tab
    /// flags).
    #[default]
    FromFile,
    /// The standard staff only.
    Score,
    /// The tab only (the standard staff when the track has no strings).
    Tab,
    /// Both (the standard staff only when the track has no strings).
    Both,
}

/// When the tab shows rhythm: stems, beams, flags and rests.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum TabRhythm {
    /// Only when the standard staff is hidden.
    #[default]
    Auto,
    Always,
    Never,
}

/// Where the tab's stems go when it shows rhythm.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum TabStems {
    /// Under the bottom line, beams below them.
    #[default]
    Below,
    /// From the lowest fret number down, past the bottom line.
    Through,
    /// Over the top line, beams above them.
    Above,
}

/// What is shown of the chords over the beats.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ChordDisplay {
    Off,
    /// Their names.
    #[default]
    Names,
    /// Their names, and their diagrams when the file has them.
    Diagrams,
}

/// How the systems are arranged.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum LayoutMode {
    /// Pages of a fixed size ([`RenderOptions::page`]), for print: one SVG
    /// each.
    #[default]
    Pages,
    /// No pages: systems wrapped to `width` staff spaces (margins
    /// included), or every bar on one system when `width` is `None`.
    Continuous { width: Option<f32> },
}

/// A page's size and margins, in millimetres.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PageSize {
    pub width_mm: f32,
    pub height_mm: f32,
    pub margin_top: f32,
    pub margin_bottom: f32,
    pub margin_left: f32,
    pub margin_right: f32,
}

/// Guitar Pro's default margins (top 15 mm, the others 10 mm).
const MARGINS: (f32, f32, f32, f32) = (15.0, 10.0, 10.0, 10.0);

impl PageSize {
    /// A page of `width_mm` × `height_mm` with Guitar Pro's default
    /// margins.
    pub const fn new(width_mm: f32, height_mm: f32) -> Self {
        PageSize {
            width_mm,
            height_mm,
            margin_top: MARGINS.0,
            margin_bottom: MARGINS.1,
            margin_left: MARGINS.2,
            margin_right: MARGINS.3,
        }
    }

    /// 210 × 297 mm, the default when the file gives no page.
    pub const A4: PageSize = PageSize::new(210.0, 297.0);
    /// 8.5 × 11 in.
    pub const LETTER: PageSize = PageSize::new(215.9, 279.4);

    /// The width between the margins.
    pub fn content_width(&self) -> f32 {
        self.width_mm - self.margin_left - self.margin_right
    }

    /// The height between the margins.
    pub fn content_height(&self) -> f32 {
        self.height_mm - self.margin_top - self.margin_bottom
    }
}

impl PageSize {
    /// A file's page, whose values are in tenths of a staff space (as
    /// MusicXML gives them), through the file's scaling; `None` without a
    /// usable scaling or when no room is left between the margins.
    pub fn from_file(
        page: &guitarpro::model::optimized::display::PageLayout,
        scaling: &guitarpro::model::optimized::display::Scaling,
    ) -> Option<Self> {
        let factor = scaling.millimeters / scaling.tenths;
        if !(factor.is_finite() && factor > 0.0) {
            return None;
        }
        let size = PageSize {
            width_mm: page.width_mm * factor,
            height_mm: page.height_mm * factor,
            margin_top: page.margin_top * factor,
            margin_bottom: page.margin_bottom * factor,
            margin_left: page.margin_left * factor,
            margin_right: page.margin_right * factor,
        };
        size.has_room().then_some(size)
    }

    /// Whether some room is left between the margins.
    pub fn has_room(&self) -> bool {
        let (width, height) = (self.content_width(), self.content_height());
        width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0
    }
}

/// The staff space when neither the options nor the file give one: a 7 mm
/// staff.
pub const DEFAULT_STAFF_SPACE_MM: f32 = 1.75;

/// Which chords are shown, as [`RenderOptions::chords`] says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChordSource {
    /// The file's own chord symbols.
    #[default]
    File,
    /// Those the notes make, instead of the file's. Every one has its
    /// diagram on a track drawn with its tab.
    Detected,
    /// The caller's, instead of the file's.
    Given(Vec<ChordMark>),
}

/// A chord the caller puts over a beat.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct ChordMark {
    /// The track's 0-based index.
    pub track: usize,
    /// The bar's 0-based index.
    pub bar: u16,
    /// Where its beat starts in the bar, at 960 ticks a quarter note.
    pub onset: u32,
    pub name: String,
    /// The diagram's frets from the highest string, -1 for one not
    /// played; `None`: no diagram.
    #[serde(default)]
    pub frets: Option<Vec<i8>>,
    /// The diagram's top fret.
    #[serde(default)]
    pub first_fret: u8,
}

/// The colors of the four fretting fingers, from the index to the pinky.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FingerColors(pub [Rgb; 4]);

impl Default for FingerColors {
    /// Blue, green, orange and red, as the web page's.
    fn default() -> Self {
        FingerColors([
            Rgb(0x34, 0x98, 0xdb),
            Rgb(0x2e, 0xcc, 0x71),
            Rgb(0xe6, 0x7e, 0x22),
            Rgb(0xe7, 0x4c, 0x3c),
        ])
    }
}

/// `#rrggbb`.
impl FromStr for Rgb {
    type Err = OptionParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let color = || {
            let hex = value.trim().strip_prefix('#')?;
            if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return None;
            }
            let [_, red, green, blue] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
            Some(Rgb(red, green, blue))
        };
        color().ok_or_else(|| OptionParseError {
            value: value.to_string(),
            expected: "a #rrggbb color",
        })
    }
}

/// Four `#rrggbb` separated by commas.
impl FromStr for FingerColors {
    type Err = OptionParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let colors: Option<Vec<Rgb>> = value.split(',').map(|text| text.parse().ok()).collect();
        colors
            .and_then(|colors| <[Rgb; 4]>::try_from(colors).ok())
            .map(FingerColors)
            .ok_or_else(|| OptionParseError {
                value: value.to_string(),
                expected: "four #rrggbb colors separated by commas",
            })
    }
}

/// Whose fingers color the notes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FingerSource {
    /// The file's, and the fingering analysis for the notes it gives none.
    #[default]
    FileThenAnalysis,
    /// The caller's; other notes keep what the file says, uncolored.
    Given(Vec<FingerMark>),
}

/// The finger the caller gives a note.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct FingerMark {
    /// The track's 0-based index.
    pub track: usize,
    /// The bar's 0-based index.
    pub bar: u16,
    /// Where its beat starts in the bar, at 960 ticks a quarter note.
    pub onset: u32,
    /// 1 = the lowest string.
    pub string: u8,
    pub fret: u8,
    /// 1 index … 4 pinky.
    pub finger: u8,
}

/// Fretted notes' heads and fret numbers in their finger's color, the
/// finger's number beside the head.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FingerColoring {
    pub colors: FingerColors,
    pub source: FingerSource,
}

/// Where the neck diagrams of the scales go, on tracks with strings.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ScaleDiagrams {
    #[default]
    Off,
    /// Each different scale once, before the music.
    Once,
    /// Over the staff where each starts, with its name.
    Changes,
}

impl FromStr for ScaleDiagrams {
    type Err = OptionParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_name(
            value,
            &[
                ("off", ScaleDiagrams::Off),
                ("once", ScaleDiagrams::Once),
                ("changes", ScaleDiagrams::Changes),
            ],
            "off, once, changes",
        )
    }
}

/// The default color of the notes outside their scale.
pub const DEFAULT_OUTSIDE_COLOR: Rgb = Rgb(0x9b, 0x59, 0xb6);

/// Whose scales are shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ScaleSource {
    /// Those the notes make, passage by passage.
    #[default]
    Detected,
    /// This one, for every track and bar.
    Forced(ScaleId),
    /// The caller's.
    Given(Vec<ScaleMark>),
}

/// A scale the caller gives bars of a track.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct ScaleMark {
    /// The track's 0-based index.
    pub track: usize,
    /// The first and last bar, 0-based, both included.
    pub first: u16,
    pub last: u16,
    pub name: String,
    /// The root's pitch class (0 = C), in the file's key.
    pub root: u8,
    /// Semitones above the root.
    pub intervals: Vec<u8>,
}

/// The scales of the shown tracks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScaleDisplay {
    /// Each one's name over the bar it starts at.
    pub names: bool,
    pub diagrams: ScaleDiagrams,
    /// The color of the notes outside their scale; `None`: not marked.
    pub outside: Option<Rgb>,
    pub source: ScaleSource,
}

impl Default for ScaleDisplay {
    /// Their names, detected.
    fn default() -> Self {
        ScaleDisplay {
            names: true,
            diagrams: ScaleDiagrams::Off,
            outside: None,
            source: ScaleSource::Detected,
        }
    }
}

/// What [`render_svg`](crate::render_svg) draws.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderOptions {
    /// The tracks, by 0-based index in the score, from the top of each
    /// system (empty: the first track).
    pub tracks: Vec<usize>,
    /// A fixed number of bars on each system; `None` breaks systems by
    /// their width (pages, or a continuous layout with a width).
    pub bars_per_system: Option<u16>,
    pub layout: LayoutMode,
    /// The page size for [`LayoutMode::Pages`]; `None`: the file's, else
    /// [`PageSize::A4`].
    pub page: Option<PageSize>,
    /// Millimetres per staff space on pages; `None`: the file's scaling,
    /// else [`DEFAULT_STAFF_SPACE_MM`].
    pub staff_space_mm: Option<f32>,
    /// The first bar drawn, 0-based.
    pub first_bar: u16,
    /// How many bars to draw from `first_bar`; `None` = to the end.
    pub bar_count: Option<u16>,
    /// Pixels per staff space, for a continuous SVG's `width` and `height`
    /// (its `viewBox` is in staff spaces; pages are sized in millimetres).
    pub staff_space_px: f32,
    pub staves: StaffChoice,
    pub tab_rhythm: TabRhythm,
    pub tab_stems: TabStems,
    /// Distance between the tab's lines, in staff spaces.
    pub tab_line_spacing: f32,
    pub chords: ChordDisplay,
    pub chord_source: ChordSource,
    /// Draw bars that repeat the ones before as measure-repeat signs
    /// (`%`, and two or four bars under one). The score stays as it is; its
    /// own signs are drawn either way.
    pub detect_repeats: bool,
    /// The scales played; `None`: not shown.
    pub scales: Option<ScaleDisplay>,
    /// Notes colored by finger; `None`: not.
    pub fingering: Option<FingerColoring>,
    /// "H" and "P" over the tab's hammer-ons and pull-offs.
    pub hammer_letters: bool,
    /// On pages only: the title, artist and credits on the first one.
    pub title: bool,
    /// On pages only: the tracks' names and tunings.
    pub track_names: bool,
    /// On pages only: its first bar's number over each system.
    pub bar_numbers: bool,
    /// On pages only: their numbers, when there are several.
    pub page_numbers: bool,
}

/// The default distance between the tab's lines.
pub const DEFAULT_TAB_LINE_SPACING: f32 = 1.5;
/// The range `tab_line_spacing` is kept in.
pub const TAB_LINE_SPACING_RANGE: std::ops::RangeInclusive<f32> = 1.0..=3.0;

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            tracks: vec![0],
            bars_per_system: None,
            layout: LayoutMode::default(),
            page: None,
            staff_space_mm: None,
            first_bar: 0,
            bar_count: None,
            staff_space_px: 8.0,
            staves: StaffChoice::default(),
            tab_rhythm: TabRhythm::default(),
            tab_stems: TabStems::default(),
            tab_line_spacing: DEFAULT_TAB_LINE_SPACING,
            chords: ChordDisplay::default(),
            chord_source: ChordSource::File,
            detect_repeats: false,
            scales: None,
            fingering: None,
            hammer_letters: true,
            title: true,
            track_names: true,
            bar_numbers: true,
            page_numbers: true,
        }
    }
}

/// What can go wrong when rendering.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("there is no track {index}: the score has {count}")]
    NoTrack { index: usize, count: usize },
    #[error("there is no bar {first}: the score has {count}")]
    NoBar { first: u16, count: usize },
    #[error("the page leaves no room for music ({width} × {height} mm between its margins)")]
    PageTooSmall { width: f32, height: f32 },
    #[error("the file can't be made: {0}")]
    Export(String),
    #[error(transparent)]
    Font(#[from] SmuflError),
}

/// An option value that isn't one of the names it takes.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("'{value}' is not one of: {expected}")]
pub struct OptionParseError {
    pub value: String,
    pub expected: &'static str,
}

fn parse_name<T: Copy>(
    value: &str,
    names: &[(&str, T)],
    expected: &'static str,
) -> Result<T, OptionParseError> {
    let wanted = value.trim().to_ascii_lowercase();
    names
        .iter()
        .find(|(name, _)| *name == wanted)
        .map(|(_, choice)| *choice)
        .ok_or_else(|| OptionParseError {
            value: value.to_string(),
            expected,
        })
}

impl FromStr for StaffChoice {
    type Err = OptionParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_name(
            value,
            &[
                ("file", StaffChoice::FromFile),
                ("score", StaffChoice::Score),
                ("tab", StaffChoice::Tab),
                ("both", StaffChoice::Both),
            ],
            "file, score, tab, both",
        )
    }
}

impl FromStr for TabRhythm {
    type Err = OptionParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_name(
            value,
            &[
                ("auto", TabRhythm::Auto),
                ("always", TabRhythm::Always),
                ("never", TabRhythm::Never),
            ],
            "auto, always, never",
        )
    }
}

impl FromStr for TabStems {
    type Err = OptionParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_name(
            value,
            &[
                ("below", TabStems::Below),
                ("through", TabStems::Through),
                ("above", TabStems::Above),
            ],
            "below, through, above",
        )
    }
}

impl FromStr for ChordDisplay {
    type Err = OptionParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_name(
            value,
            &[
                ("off", ChordDisplay::Off),
                ("names", ChordDisplay::Names),
                ("diagrams", ChordDisplay::Diagrams),
            ],
            "off, names, diagrams",
        )
    }
}

impl FromStr for LayoutMode {
    type Err = OptionParseError;

    /// `pages` or `continuous` (without a width).
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_name(
            value,
            &[
                ("pages", LayoutMode::Pages),
                ("continuous", LayoutMode::Continuous { width: None }),
            ],
            "pages, continuous",
        )
    }
}

impl FromStr for PageSize {
    type Err = OptionParseError;

    /// `a4`, `letter`, or `WIDTHxHEIGHT` in millimetres (`210x297`).
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        const EXPECTED: &str = "a4, letter, WIDTHxHEIGHT (mm)";
        let wanted = value.trim().to_ascii_lowercase();
        match wanted.as_str() {
            "a4" => return Ok(PageSize::A4),
            "letter" => return Ok(PageSize::LETTER),
            _ => {}
        }
        let error = || OptionParseError {
            value: value.to_string(),
            expected: EXPECTED,
        };
        let (width, height) = wanted.split_once('x').ok_or_else(error)?;
        let parse = |text: &str| {
            text.trim()
                .parse::<f32>()
                .ok()
                .filter(|millimetres| millimetres.is_finite() && *millimetres > 0.0)
        };
        match (parse(width), parse(height)) {
            (Some(width), Some(height)) => Ok(PageSize::new(width, height)),
            _ => Err(error()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_and_pages_parse() {
        assert_eq!("Pages".parse(), Ok(LayoutMode::Pages));
        assert_eq!(
            "continuous".parse(),
            Ok(LayoutMode::Continuous { width: None })
        );
        assert!("scroll".parse::<LayoutMode>().is_err());
        assert_eq!(LayoutMode::default(), LayoutMode::Pages);
        assert_eq!("A4".parse(), Ok(PageSize::A4));
        assert_eq!("letter".parse(), Ok(PageSize::LETTER));
        assert_eq!("100x200".parse(), Ok(PageSize::new(100.0, 200.0)));
        for bad in ["100", "0x200", "ax200", "100x-1"] {
            assert!(bad.parse::<PageSize>().is_err(), "{bad}");
        }
        assert_eq!(PageSize::A4.content_width(), 190.0);
        assert_eq!(PageSize::A4.content_height(), 272.0);
        // Tenths: 40 tenths are 7 mm here.
        let file = guitarpro::model::optimized::display::PageLayout {
            width_mm: 1200.0,
            height_mm: 1600.0,
            margin_top: 80.0,
            margin_bottom: 80.0,
            margin_left: 40.0,
            margin_right: 40.0,
        };
        let scaling = guitarpro::model::optimized::display::Scaling {
            millimeters: 7.0,
            tenths: 40.0,
        };
        let page = PageSize::from_file(&file, &scaling);
        assert_eq!(
            page.map(|page| (page.width_mm, page.content_width(), page.margin_top)),
            Some((210.0, 196.0, 14.0))
        );
        let no_scaling = guitarpro::model::optimized::display::Scaling {
            millimeters: 7.0,
            tenths: 0.0,
        };
        assert_eq!(PageSize::from_file(&file, &no_scaling), None);
        let no_size = guitarpro::model::optimized::display::PageLayout {
            width_mm: 0.0,
            height_mm: 0.0,
            ..file
        };
        assert_eq!(PageSize::from_file(&no_size, &scaling), None);
    }

    #[test]
    fn names_parse() {
        assert_eq!("Both".parse(), Ok(StaffChoice::Both));
        assert_eq!(" tab ".parse(), Ok(StaffChoice::Tab));
        assert_eq!("file".parse(), Ok(StaffChoice::FromFile));
        assert_eq!("score".parse(), Ok(StaffChoice::Score));
        assert_eq!("always".parse(), Ok(TabRhythm::Always));
        assert_eq!("never".parse(), Ok(TabRhythm::Never));
        assert_eq!("auto".parse(), Ok(TabRhythm::Auto));
        assert_eq!("through".parse(), Ok(TabStems::Through));
        assert_eq!("above".parse(), Ok(TabStems::Above));
        assert_eq!("below".parse(), Ok(TabStems::Below));
        assert_eq!("off".parse(), Ok(ChordDisplay::Off));
        assert_eq!("names".parse(), Ok(ChordDisplay::default()));
        assert_eq!("Diagrams".parse(), Ok(ChordDisplay::Diagrams));
        let error = "sideways".parse::<TabStems>();
        assert_eq!(
            error.map_err(|error| error.to_string()),
            Err("'sideways' is not one of: below, through, above".to_string())
        );
    }
}
