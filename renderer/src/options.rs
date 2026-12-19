//! What to draw and how big, and what can go wrong.

use std::str::FromStr;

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

/// What [`render_svg`](crate::render_svg) draws.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderOptions {
    /// The track, by 0-based index in the score.
    pub track: usize,
    /// Bars on each line (no real line breaking yet).
    pub bars_per_system: u16,
    /// The first bar drawn, 0-based.
    pub first_bar: u16,
    /// How many bars to draw from `first_bar`; `None` = to the end.
    pub bar_count: Option<u16>,
    /// Pixels per staff space, for the SVG's `width` and `height` (its
    /// `viewBox` is in staff spaces).
    pub staff_space_px: f32,
    pub staves: StaffChoice,
    pub tab_rhythm: TabRhythm,
    pub tab_stems: TabStems,
    /// Distance between the tab's lines, in staff spaces.
    pub tab_line_spacing: f32,
}

/// The default distance between the tab's lines.
pub const DEFAULT_TAB_LINE_SPACING: f32 = 1.5;
/// The range `tab_line_spacing` is kept in.
pub const TAB_LINE_SPACING_RANGE: std::ops::RangeInclusive<f32> = 1.0..=3.0;

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            track: 0,
            bars_per_system: 4,
            first_bar: 0,
            bar_count: None,
            staff_space_px: 8.0,
            staves: StaffChoice::default(),
            tab_rhythm: TabRhythm::default(),
            tab_stems: TabStems::default(),
            tab_line_spacing: DEFAULT_TAB_LINE_SPACING,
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let error = "sideways".parse::<TabStems>();
        assert_eq!(
            error.map_err(|error| error.to_string()),
            Err("'sideways' is not one of: below, through, above".to_string())
        );
    }
}
