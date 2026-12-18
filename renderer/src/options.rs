//! What to draw and how big, and what can go wrong.

use crate::smufl::SmuflError;

/// What [`render_svg`](crate::render_svg) draws.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderOptions {
    /// The track, by 0-based index in the score.
    pub track: usize,
    /// Bars on each line (phase 1 has no real line breaking yet).
    pub bars_per_system: u16,
    /// The first bar drawn, 0-based.
    pub first_bar: u16,
    /// How many bars to draw from `first_bar`; `None` = to the end.
    pub bar_count: Option<u16>,
    /// Pixels per staff space, for the SVG's `width` and `height` (its
    /// `viewBox` is in staff spaces).
    pub staff_space_px: f32,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            track: 0,
            bars_per_system: 4,
            first_bar: 0,
            bar_count: None,
            staff_space_px: 8.0,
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
