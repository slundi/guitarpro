//! A continuous drawing for a screen: one SVG per system, written when
//! asked for, and where everything is, in pixels from the drawing's top
//! left corner (for cursors, clicks and overlays).

use serde::Serialize;

use crate::scene::{Scene, StaffKind, StaffPlace, SystemScene};
use crate::smufl::{SmuflError, SmuflFont};
use crate::svg;

/// A box in pixels, y down.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Where a system and what it holds are.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SystemPlaces {
    /// All it draws: its SVG's box.
    pub area: Area,
    /// Its staves, from the top.
    pub staves: Vec<StaffArea>,
    pub bars: Vec<BarPlace>,
}

#[derive(Copy, Clone, Debug, PartialEq, Serialize)]
pub struct StaffArea {
    /// Its track's index in the score.
    pub track: usize,
    pub tab: bool,
    /// From its top line to its bottom line.
    pub area: Area,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BarPlace {
    /// Its 0-based index in the score.
    pub index: u16,
    /// From its left edge to its right barline, over every staff's lines.
    pub area: Area,
    /// Ticks from its start (960 a quarter note), and the x of the notes
    /// there.
    pub columns: Vec<(u32, f32)>,
    pub notes: Vec<NoteArea>,
    /// The tracks that show it as a measure-repeat sign, without its notes.
    pub repeats: Vec<usize>,
}

#[derive(Copy, Clone, Debug, PartialEq, Serialize)]
pub struct NoteArea {
    pub track: usize,
    pub tab: bool,
    pub voice: u8,
    /// When its beat starts: ticks from the bar's start.
    pub tick: u32,
    /// Its string (1 = the highest) and fret.
    pub string: Option<u8>,
    pub fret: Option<u8>,
    pub midi: i32,
    pub area: Area,
}

/// Space around what a system draws, for its SVG, in staff spaces.
pub(crate) const EDGE: f32 = 0.25;

/// A laid-out score to show piece by piece.
#[derive(Debug)]
pub struct ScoreDrawing {
    scene: Scene,
    /// Pixels per staff space.
    scale: f32,
}

impl ScoreDrawing {
    /// `scene` (a continuous layout) at `scale` pixels per staff space.
    pub(crate) fn new(scene: Scene, scale: f32) -> Self {
        ScoreDrawing { scene, scale }
    }

    pub fn width(&self) -> f32 {
        self.scene.pages.first().map_or(0.0, |page| page.width) * self.scale
    }

    pub fn height(&self) -> f32 {
        self.scene.pages.first().map_or(0.0, |page| page.height) * self.scale
    }

    pub fn system_count(&self) -> usize {
        self.scene.systems.len()
    }

    /// The glyphs every system's SVG uses: an SVG to put in the document
    /// once, drawing nothing.
    pub fn glyphs_svg(&self, font: &SmuflFont) -> Result<String, SmuflError> {
        svg::glyphs_document(&self.scene.systems, font)
    }

    /// The SVG of a system, without its glyphs; empty when there is none
    /// at `index`.
    pub fn system_svg(&self, index: usize, font: &SmuflFont) -> String {
        self.scene
            .systems
            .get(index)
            .map(|system| svg::system_document(system, self.system_box(system, font), self.scale))
            .unwrap_or_default()
    }

    /// Where every system, bar and note is.
    pub fn places(&self, font: &SmuflFont) -> Vec<SystemPlaces> {
        self.scene
            .systems
            .iter()
            .map(|system| self.system_places(system, font))
            .collect()
    }

    /// What a system covers in its own space: left, top, right, bottom.
    fn system_box(&self, system: &SystemScene, font: &SmuflFont) -> [f32; 4] {
        let (top, bottom) = system.vertical_extent(font);
        [-EDGE, top - EDGE, system.width + EDGE, bottom + EDGE]
    }

    fn system_places(&self, system: &SystemScene, font: &SmuflFont) -> SystemPlaces {
        let area = |[left, top, right, bottom]: [f32; 4]| Area {
            x: self.pixels(system.origin.x + left),
            y: self.pixels(system.origin.y + top),
            w: self.pixels(right - left),
            h: self.pixels(bottom - top),
        };
        let first_line = system.staves.first().map_or(0.0, |staff| staff.top);
        let last_line = system.staves.last().map_or(0.0, StaffPlace::bottom);
        SystemPlaces {
            area: area(self.system_box(system, font)),
            staves: system
                .staves
                .iter()
                .map(|staff| StaffArea {
                    track: staff.track,
                    tab: staff.kind == StaffKind::Tab,
                    area: area([0.0, staff.top, system.width, staff.bottom()]),
                })
                .collect(),
            bars: system
                .bars
                .iter()
                .map(|bar| BarPlace {
                    index: bar.index,
                    area: area([bar.left, first_line, bar.right, last_line]),
                    repeats: bar.repeats.clone(),
                    columns: bar
                        .columns
                        .iter()
                        .map(|(tick, x)| (*tick, self.pixels(system.origin.x + x)))
                        .collect(),
                    notes: bar
                        .notes
                        .iter()
                        .map(|note| NoteArea {
                            track: note.track,
                            tab: note.staff == StaffKind::Tab,
                            voice: note.voice,
                            tick: note.tick,
                            string: note.string,
                            fret: note.fret,
                            midi: note.midi,
                            area: area([note.left, note.top, note.right, note.bottom]),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    /// Staff spaces in pixels, to a hundredth.
    fn pixels(&self, spaces: f32) -> f32 {
        (spaces * self.scale * 100.0).round() / 100.0
    }
}
