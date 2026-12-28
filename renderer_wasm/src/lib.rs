//! WebAssembly binding of the score and tab renderer.
//!
//! Load a SMuFL font (the embedded Bravura or one passed in), query its
//! glyphs, and draw a score file as SVG (`Font.renderSvg`). Each export is
//! a thin wrapper around a plain function, so the logic is tested natively.

use guitarpro::io::any::read_score_bytes;
use guitarpro::model::optimized::LoadedScore;
use guitarpro::model::optimized::display::{DisplayHintKind, LayoutFile};
use renderer::{
    Glyph, LayoutMode, OptionParseError, RenderOptions, ScoreDrawing, SmuflFont,
    TAB_LINE_SPACING_RANGE,
};
use wasm_bindgen::prelude::*;

/// A SMuFL music font.
#[wasm_bindgen]
pub struct Font {
    inner: SmuflFont,
}

#[wasm_bindgen]
impl Font {
    /// Bravura, embedded in the module.
    pub fn bravura() -> Result<Font, JsError> {
        load_bravura().map_err(|message| JsError::new(&message))
    }

    /// A font from its OTF/TTF bytes and its SMuFL metadata JSON.
    #[wasm_bindgen(js_name = fromBytes)]
    pub fn from_bytes(font: Vec<u8>, metadata_json: &str) -> Result<Font, JsError> {
        load_font(font, metadata_json).map_err(|message| JsError::new(&message))
    }

    /// The font's name, from its metadata.
    #[wasm_bindgen(getter)]
    pub fn name(&self) -> String {
        self.inner.name().to_string()
    }

    /// Whether the font draws the glyph with this SMuFL name.
    #[wasm_bindgen(js_name = hasGlyph)]
    pub fn has_glyph(&self, name: &str) -> bool {
        Glyph::from_name(name).is_some_and(|glyph| self.inner.has_glyph(glyph))
    }

    /// The glyph's box in staff spaces, y up: `[swX, swY, neX, neY]`.
    #[wasm_bindgen(js_name = glyphBBox)]
    pub fn glyph_bbox(&self, name: &str) -> Option<Vec<f32>> {
        bbox_of(&self.inner, name).map(Vec::from)
    }

    /// Draws a track of a score file (.gp3/.gp4/.gp5/.gpx/.gp/.mscz, told
    /// by its content) as one SVG document: the staves the file gives,
    /// `barsPerLine` bars on each line, 8 px a staff space.
    #[wasm_bindgen(js_name = renderSvg)]
    pub fn render_svg(
        &self,
        file: &[u8],
        track: usize,
        bars_per_line: u16,
    ) -> Result<String, JsError> {
        let settings = RenderSettings {
            options: RenderOptions {
                tracks: vec![track],
                bars_per_system: Some(bars_per_line.max(1)),
                layout: LayoutMode::Continuous { width: None },
                ..RenderOptions::default()
            },
            ..RenderSettings::default()
        };
        render_file(&self.inner, file, &settings)
            .map(|documents| documents.concat())
            .map_err(|message| JsError::new(&message))
    }

    /// Draws a score file with `settings`: an array of SVG documents, one
    /// per page (one in a continuous layout).
    #[wasm_bindgen(js_name = renderSvgWith)]
    pub fn render_svg_with(
        &self,
        file: &[u8],
        settings: &RenderSettings,
    ) -> Result<Vec<String>, JsError> {
        render_file(&self.inner, file, settings).map_err(|message| JsError::new(&message))
    }
}

/// A score file read once, to draw again and again (other tracks, sizes…).
#[wasm_bindgen]
pub struct Score {
    loaded: LoadedScore,
}

#[wasm_bindgen]
impl Score {
    /// A .gp3/.gp4/.gp5/.gpx/.gp/.mscz file, told by its content.
    #[wasm_bindgen(constructor)]
    pub fn new(file: &[u8]) -> Result<Score, JsError> {
        read_score(file).map_err(|message| JsError::new(&message))
    }

    #[wasm_bindgen(getter, js_name = trackCount)]
    pub fn track_count(&self) -> usize {
        self.loaded.score.tracks.len()
    }

    /// Lays the score out for a screen with `settings` (a continuous
    /// layout, whatever they say), to show system by system.
    pub fn draw(&mut self, font: &Font, settings: &RenderSettings) -> Result<Drawing, JsError> {
        draw_score(&mut self.loaded, &font.inner, settings)
            .map_err(|message| JsError::new(&message))
    }
}

/// A laid-out score: its systems' SVGs, written when asked for, and where
/// everything is. In pixels.
#[wasm_bindgen]
pub struct Drawing {
    inner: ScoreDrawing,
}

#[wasm_bindgen]
impl Drawing {
    #[wasm_bindgen(getter)]
    pub fn width(&self) -> f32 {
        self.inner.width()
    }

    #[wasm_bindgen(getter)]
    pub fn height(&self) -> f32 {
        self.inner.height()
    }

    /// The glyphs the systems use: an SVG for the document to hold once.
    #[wasm_bindgen(js_name = glyphsSvg)]
    pub fn glyphs_svg(&self, font: &Font) -> Result<String, JsError> {
        self.inner
            .glyphs_svg(&font.inner)
            .map_err(|error| JsError::new(&error.to_string()))
    }

    /// A system's SVG, by index; empty when there is no such system.
    #[wasm_bindgen(js_name = systemSvg)]
    pub fn system_svg(&self, index: usize, font: &Font) -> String {
        self.inner.system_svg(index, &font.inner)
    }

    /// Where the systems, bars and notes are, as JSON: an array of
    /// `SystemPlaces`.
    pub fn places(&self, font: &Font) -> Result<String, JsError> {
        places_json(&self.inner, &font.inner).map_err(|message| JsError::new(&message))
    }
}

/// What [`Font::render_svg_with`] draws: the tracks, the bars, the layout,
/// the staves and the tab's look, and the system and page breaks. Starts as
/// the defaults: the first track, A4 pages (or the file's), lines broken
/// by width, the staves the file gives, rhythm on the tab only without the
/// standard staff, stems below it, its lines 1.5 staff spaces apart.
#[wasm_bindgen]
#[derive(Default)]
pub struct RenderSettings {
    options: RenderOptions,
    /// The continuous layout's width, in pixels.
    width_px: Option<f32>,
    /// A layout file's hints, then the breaks set here.
    layout: Option<LayoutFile>,
    system_breaks: Vec<u16>,
    page_breaks: Vec<u16>,
}

#[wasm_bindgen]
impl RenderSettings {
    #[wasm_bindgen(constructor)]
    pub fn new() -> RenderSettings {
        RenderSettings::default()
    }

    /// One track, by 0-based index.
    #[wasm_bindgen(js_name = setTrack)]
    pub fn set_track(&mut self, track: usize) {
        self.options.tracks = vec![track];
    }

    /// The tracks, by 0-based index, from the top of each system.
    #[wasm_bindgen(js_name = setTracks)]
    pub fn set_tracks(&mut self, tracks: Vec<u32>) {
        self.options.tracks = tracks.into_iter().map(|track| track as usize).collect();
    }

    /// A fixed number of bars on each line (at least 1); none: as many as
    /// fit (or every bar on one line in a continuous layout without a
    /// width).
    #[wasm_bindgen(js_name = setBarsPerLine)]
    pub fn set_bars_per_line(&mut self, bars: Option<u16>) {
        self.options.bars_per_system = bars.map(|bars| bars.max(1));
    }

    /// The first bar drawn (0-based), and how many (none: to the end).
    #[wasm_bindgen(js_name = setBars)]
    pub fn set_bars(&mut self, first: u16, count: Option<u16>) {
        self.options.first_bar = first;
        self.options.bar_count = count;
    }

    /// Pixels per staff space (continuous layout).
    #[wasm_bindgen(js_name = setScale)]
    pub fn set_scale(&mut self, pixels: f32) -> Result<(), JsError> {
        self.scale(pixels).map_err(|message| JsError::new(&message))
    }

    /// `pages` or `continuous`.
    #[wasm_bindgen(js_name = setLayout)]
    pub fn set_layout(&mut self, layout: &str) -> Result<(), JsError> {
        self.options.layout = layout.parse().map_err(js_error)?;
        Ok(())
    }

    /// The continuous layout's width in pixels, its lines wrapped to it;
    /// none: every bar on one line.
    #[wasm_bindgen(js_name = setWidth)]
    pub fn set_width(&mut self, pixels: Option<f32>) -> Result<(), JsError> {
        self.width(pixels).map_err(|message| JsError::new(&message))
    }

    /// `a4`, `letter` or `WIDTHxHEIGHT` in millimetres; none: the file's,
    /// else A4.
    #[wasm_bindgen(js_name = setPageSize)]
    pub fn set_page_size(&mut self, size: Option<String>) -> Result<(), JsError> {
        self.options.page = size
            .map(|size| size.parse())
            .transpose()
            .map_err(js_error)?;
        Ok(())
    }

    /// Millimetres per staff space on pages; none: the file's, else 1.75.
    #[wasm_bindgen(js_name = setStaffSpaceMm)]
    pub fn set_staff_space_mm(&mut self, millimetres: Option<f32>) -> Result<(), JsError> {
        self.staff_space_mm(millimetres)
            .map_err(|message| JsError::new(&message))
    }

    /// New lines at these bars (0-based), with the layout file's.
    #[wasm_bindgen(js_name = setSystemBreaks)]
    pub fn set_system_breaks(&mut self, bars: Vec<u16>) {
        self.system_breaks = bars;
    }

    /// New pages at these bars (0-based), with the layout file's.
    #[wasm_bindgen(js_name = setPageBreaks)]
    pub fn set_page_breaks(&mut self, bars: Vec<u16>) {
        self.page_breaks = bars;
    }

    /// A `.msorlayout` file's bytes (its system and page breaks); none to
    /// forget it.
    #[wasm_bindgen(js_name = setLayoutFile)]
    pub fn set_layout_file(&mut self, bytes: Option<Vec<u8>>) -> Result<(), JsError> {
        self.layout_file(bytes.as_deref())
            .map_err(|message| JsError::new(&message))
    }

    /// A `.msorlayout` file of the layout file's hints and the breaks set
    /// here.
    #[wasm_bindgen(js_name = layoutFileBytes)]
    pub fn layout_file_bytes(&self) -> Result<Vec<u8>, JsError> {
        self.layout_bytes()
            .map_err(|message| JsError::new(&message))
    }

    /// `file`, `score`, `tab` or `both`.
    #[wasm_bindgen(js_name = setStaves)]
    pub fn set_staves(&mut self, staves: &str) -> Result<(), JsError> {
        self.options.staves = staves.parse().map_err(js_error)?;
        Ok(())
    }

    /// `auto`, `always` or `never`.
    #[wasm_bindgen(js_name = setTabRhythm)]
    pub fn set_tab_rhythm(&mut self, when: &str) -> Result<(), JsError> {
        self.options.tab_rhythm = when.parse().map_err(js_error)?;
        Ok(())
    }

    /// `below`, `through` or `above`.
    #[wasm_bindgen(js_name = setTabStems)]
    pub fn set_tab_stems(&mut self, place: &str) -> Result<(), JsError> {
        self.options.tab_stems = place.parse().map_err(js_error)?;
        Ok(())
    }

    /// Draws bars that repeat the ones before as measure-repeat signs
    /// (the file's own signs are drawn either way).
    #[wasm_bindgen(js_name = setDetectRepeats)]
    pub fn set_detect_repeats(&mut self, detect: bool) {
        self.options.detect_repeats = detect;
    }

    /// `off`, `names` or `diagrams` (with their names).
    #[wasm_bindgen(js_name = setChords)]
    pub fn set_chords(&mut self, what: &str) -> Result<(), JsError> {
        self.options.chords = what.parse().map_err(js_error)?;
        Ok(())
    }

    /// Chords to show instead of the file's, as JSON: an array of
    /// `{track, bar, onset, name, frets?, first_fret?}` (`renderer::ChordMark`).
    /// What is shown of them is [`Self::set_chords`]'s.
    #[wasm_bindgen(js_name = setChordMarks)]
    pub fn set_chord_marks(&mut self, json: &str) -> Result<(), JsError> {
        self.chord_marks(json)
            .map_err(|message| JsError::new(&message))
    }

    /// Colors notes by finger: `colors` is four `#rrggbb` separated by
    /// commas (index to pinky); `marks`, the page's fingers as JSON
    /// (`renderer::FingerMark`), without which they are the file's and
    /// the analysis's.
    #[wasm_bindgen(js_name = setFingering)]
    pub fn set_fingering(&mut self, colors: &str, marks: Option<String>) -> Result<(), JsError> {
        self.fingering(colors, marks.as_deref())
            .map_err(|message| JsError::new(&message))
    }

    /// Shows the scales' names; `diagrams` is "off", "once" or "changes",
    /// `outside` the `#rrggbb` of the notes outside them; `marks`, the
    /// page's scales as JSON (`renderer::ScaleMark`), without which they
    /// are detected.
    #[wasm_bindgen(js_name = setScales)]
    pub fn set_scales(
        &mut self,
        diagrams: &str,
        outside: Option<String>,
        marks: Option<String>,
    ) -> Result<(), JsError> {
        self.scales(diagrams, outside.as_deref(), marks.as_deref())
            .map_err(|message| JsError::new(&message))
    }

    /// Whether the tab's hammer-ons and pull-offs have an "H" or "P".
    #[wasm_bindgen(js_name = setHammerLetters)]
    pub fn set_hammer_letters(&mut self, shown: bool) {
        self.options.hammer_letters = shown;
    }

    /// The distance between the tab's lines, in staff spaces (1 to 3).
    #[wasm_bindgen(js_name = setTabLineSpacing)]
    pub fn set_tab_line_spacing(&mut self, spaces: f32) -> Result<(), JsError> {
        self.tab_line_spacing(spaces)
            .map_err(|message| JsError::new(&message))
    }
}

fn positive(value: Option<f32>, what: &str) -> Result<Option<f32>, String> {
    match value {
        Some(number) if !(number.is_finite() && number > 0.0) => Err(format!(
            "the {what} must be a positive number, not {number}"
        )),
        _ => Ok(value),
    }
}

impl RenderSettings {
    fn scale(&mut self, pixels: f32) -> Result<(), String> {
        positive(Some(pixels), "scale")?;
        self.options.staff_space_px = pixels;
        Ok(())
    }

    fn width(&mut self, pixels: Option<f32>) -> Result<(), String> {
        self.width_px = positive(pixels, "width")?;
        Ok(())
    }

    fn staff_space_mm(&mut self, millimetres: Option<f32>) -> Result<(), String> {
        self.options.staff_space_mm = positive(millimetres, "staff space")?;
        Ok(())
    }

    fn tab_line_spacing(&mut self, spaces: f32) -> Result<(), String> {
        if !TAB_LINE_SPACING_RANGE.contains(&spaces) {
            return Err(format!(
                "the tab line spacing must be from 1 to 3, not {spaces}"
            ));
        }
        self.options.tab_line_spacing = spaces;
        Ok(())
    }

    fn layout_file(&mut self, bytes: Option<&[u8]>) -> Result<(), String> {
        self.layout = bytes
            .map(LayoutFile::from_bytes)
            .transpose()
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    fn layout_bytes(&self) -> Result<Vec<u8>, String> {
        self.hints()
            .unwrap_or_else(|| LayoutFile::new(0, Vec::new()))
            .to_bytes()
            .map_err(|error| error.to_string())
    }

    fn fingering(&mut self, colors: &str, marks: Option<&str>) -> Result<(), String> {
        let colors = colors
            .parse()
            .map_err(|error: renderer::OptionParseError| error.to_string())?;
        let source = match marks {
            Some(json) => renderer::FingerSource::Given(
                serde_json::from_str(json).map_err(|error| error.to_string())?,
            ),
            None => renderer::FingerSource::FileThenAnalysis,
        };
        self.options.fingering = Some(renderer::FingerColoring { colors, source });
        Ok(())
    }

    fn scales(
        &mut self,
        diagrams: &str,
        outside: Option<&str>,
        marks: Option<&str>,
    ) -> Result<(), String> {
        let message = |error: OptionParseError| error.to_string();
        let source = match marks {
            Some(json) => renderer::ScaleSource::Given(
                serde_json::from_str(json).map_err(|error| error.to_string())?,
            ),
            None => renderer::ScaleSource::Detected,
        };
        self.options.scales = Some(renderer::ScaleDisplay {
            names: true,
            diagrams: diagrams.parse().map_err(message)?,
            outside: outside.map(str::parse).transpose().map_err(message)?,
            source,
        });
        Ok(())
    }

    fn chord_marks(&mut self, json: &str) -> Result<(), String> {
        let marks = serde_json::from_str(json).map_err(|error| error.to_string())?;
        self.options.chord_source = renderer::ChordSource::Given(marks);
        Ok(())
    }

    /// The options to render with: the continuous width in staff spaces.
    fn options(&self) -> RenderOptions {
        let mut options = self.options.clone();
        if let LayoutMode::Continuous { .. } = options.layout {
            options.layout = LayoutMode::Continuous {
                width: self.width_px.map(|pixels| pixels / options.staff_space_px),
            };
        }
        options
    }

    /// The layout file's hints and the breaks set here; `None` without any.
    fn hints(&self) -> Option<LayoutFile> {
        if self.layout.is_none() && self.system_breaks.is_empty() && self.page_breaks.is_empty() {
            return None;
        }
        let mut layout = self
            .layout
            .clone()
            .unwrap_or_else(|| LayoutFile::new(0, Vec::new()));
        for bar in &self.system_breaks {
            layout.add_break(*bar, DisplayHintKind::SystemBreak);
        }
        for bar in &self.page_breaks {
            layout.add_break(*bar, DisplayHintKind::PageBreak);
        }
        Some(layout)
    }
}

fn js_error(error: OptionParseError) -> JsError {
    JsError::new(&error.to_string())
}

fn read_score(file: &[u8]) -> Result<Score, String> {
    read_score_bytes(file)
        .map(|(loaded, _format)| Score { loaded })
        .map_err(|error| error.to_string())
}

fn draw_score(
    loaded: &mut LoadedScore,
    font: &SmuflFont,
    settings: &RenderSettings,
) -> Result<Drawing, String> {
    if let Some(layout) = settings.hints() {
        loaded.layout = Some(layout);
    }
    let mut options = settings.options();
    options.layout = LayoutMode::Continuous {
        width: settings
            .width_px
            .map(|pixels| pixels / options.staff_space_px),
    };
    renderer::draw_score(loaded, font, &options)
        .map(|inner| Drawing { inner })
        .map_err(|error| error.to_string())
}

fn places_json(drawing: &ScoreDrawing, font: &SmuflFont) -> Result<String, String> {
    serde_json::to_string(&drawing.places(font)).map_err(|error| error.to_string())
}

/// Reads a score file and draws it with `settings`, errors as text.
fn render_file(
    font: &SmuflFont,
    file: &[u8],
    settings: &RenderSettings,
) -> Result<Vec<String>, String> {
    let (mut loaded, _format) = read_score_bytes(file).map_err(|error| error.to_string())?;
    if let Some(layout) = settings.hints() {
        loaded.layout = Some(layout);
    }
    renderer::render_svg(&loaded, font, &settings.options()).map_err(|error| error.to_string())
}

/// The codepoint of the glyph with this SMuFL name.
#[wasm_bindgen(js_name = glyphCodepoint)]
pub fn glyph_codepoint(name: &str) -> Option<u32> {
    Glyph::from_name(name).map(Glyph::codepoint)
}

/// The renderer's version.
#[wasm_bindgen(js_name = rendererVersion)]
pub fn renderer_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn load_bravura() -> Result<Font, String> {
    SmuflFont::bravura()
        .map(|inner| Font { inner })
        .map_err(|error| error.to_string())
}

fn load_font(font: Vec<u8>, metadata_json: &str) -> Result<Font, String> {
    SmuflFont::from_vec(font, metadata_json)
        .map(|inner| Font { inner })
        .map_err(|error| error.to_string())
}

fn bbox_of(font: &SmuflFont, name: &str) -> Option<[f32; 4]> {
    let bbox = font.bbox(Glyph::from_name(name)?)?;
    Some([
        bbox.south_west.x,
        bbox.south_west.y,
        bbox.north_east.x,
        bbox.north_east.y,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bravura_glyphs() -> Result<(), String> {
        let font = load_bravura()?;
        assert_eq!(font.name(), "Bravura");
        assert!(font.has_glyph("noteheadBlack"));
        assert!(!font.has_glyph("noSuchGlyph"));

        let bbox = bbox_of(&font.inner, "noteheadBlack").unwrap_or_default();
        assert!(bbox[2] > bbox[0] && bbox[3] > bbox[1], "{bbox:?}");
        assert_eq!(font.glyph_bbox("noSuchGlyph"), None);
        assert_eq!(font.glyph_bbox("noteheadBlack"), Some(Vec::from(bbox)));
        Ok(())
    }

    #[test]
    fn font_from_bytes() -> Result<(), String> {
        let font = load_font(
            renderer::smufl::BRAVURA_OTF.to_vec(),
            renderer::smufl::BRAVURA_METADATA,
        )?;
        assert!(font.has_glyph("gClef"));
        assert!(load_font(b"not a font".to_vec(), "{}").is_err());
        Ok(())
    }

    fn keysig() -> Result<Vec<u8>, String> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../test/keysig.gp5");
        std::fs::read(path).map_err(|error| error.to_string())
    }

    #[test]
    fn renders_a_score_file() -> Result<(), String> {
        let font = load_bravura()?;
        let file = keysig()?;
        let mut settings = RenderSettings::new();
        settings.set_bars(0, Some(2));
        let pages = render_file(&font.inner, &file, &settings)?;
        assert_eq!(pages.len(), 1);
        assert!(pages[0].starts_with("<svg") && pages[0].contains("data-bar=\"1\""));
        assert!(pages[0].contains("width=\"210mm\""));

        assert!(render_file(&font.inner, b"not a score", &settings).is_err());
        settings.set_track(9);
        let error = render_file(&font.inner, &file, &settings)
            .err()
            .unwrap_or_default();
        assert!(error.contains("no track 9"), "{error}");
        Ok(())
    }

    #[test]
    fn a_score_is_read_once_and_drawn_in_pieces() -> Result<(), String> {
        let font = load_bravura()?;
        let mut score = read_score(&keysig()?)?;
        assert_eq!(score.track_count(), 1);
        let mut settings = RenderSettings::new();
        settings.width(Some(600.0))?;
        let drawing = draw_score(&mut score.loaded, &font.inner, &settings)?;
        assert!(drawing.width() <= 601.0 && drawing.height() > 100.0);
        let places = places_json(&drawing.inner, &font.inner)?;
        assert!(places.starts_with("[{\"area\":{\"x\":"), "{places}");
        let svg = drawing.system_svg(0, &font);
        assert!(svg.starts_with("<svg") && !svg.contains("<defs>"));
        assert_eq!(drawing.system_svg(999, &font), "");
        // On one line, from the same score.
        settings.width(None)?;
        let wide = draw_score(&mut score.loaded, &font.inner, &settings)?;
        assert_eq!(wide.inner.system_count(), 1);
        assert!(wide.width() > drawing.width());
        assert!(read_score(b"not a score").is_err());
        Ok(())
    }

    #[test]
    fn settings_choose_staves_and_tab() -> Result<(), String> {
        let font = load_bravura()?;
        let file = keysig()?;
        let mut settings = RenderSettings::new();
        settings.set_tracks(vec![0]);
        settings.set_bars_per_line(Some(0));
        settings.set_bars(1, Some(2));
        settings.scale(10.0)?;
        settings.tab_line_spacing(2.0)?;
        assert!(settings.set_staves("tab").is_ok());
        assert!(settings.set_tab_rhythm("always").is_ok());
        assert!(settings.set_tab_stems("above").is_ok());
        assert!(settings.set_chords("diagrams").is_ok());
        settings.set_hammer_letters(false);
        assert_eq!(settings.options.chords, renderer::ChordDisplay::Diagrams);
        settings.chord_marks(r#"[{"track":0,"bar":0,"onset":0,"name":"Am"}]"#)?;
        assert!(matches!(
            &settings.options.chord_source,
            renderer::ChordSource::Given(marks) if marks.len() == 1
        ));
        assert!(settings.chord_marks("{}").is_err());
        assert!(!settings.options.hammer_letters);
        assert!(settings.set_layout("continuous").is_ok());
        assert_eq!(settings.options.bars_per_system, Some(1));
        assert_eq!(settings.options.tab_stems, renderer::TabStems::Above);
        let svg = render_file(&font.inner, &file, &settings)?.concat();
        assert!(svg.contains("<text") && !svg.contains("smufl-gClef\""));

        assert!(settings.scale(0.0).is_err());
        assert!(settings.scale(f32::NAN).is_err());
        assert!(settings.tab_line_spacing(0.5).is_err());
        assert_eq!(settings.options.staff_space_px, 10.0);
        assert_eq!(settings.options.tab_line_spacing, 2.0);
        Ok(())
    }

    #[test]
    fn settings_choose_the_layout() -> Result<(), String> {
        let mut settings = RenderSettings::new();
        settings.scale(10.0)?;
        settings.width(Some(800.0))?;
        // Pages ignore the width; a continuous layout gets it in spaces.
        assert_eq!(settings.options().layout, LayoutMode::Pages);
        assert!(settings.set_layout("continuous").is_ok());
        assert_eq!(
            settings.options().layout,
            LayoutMode::Continuous { width: Some(80.0) }
        );
        settings.width(None)?;
        assert_eq!(
            settings.options().layout,
            LayoutMode::Continuous { width: None }
        );
        assert!(settings.width(Some(-1.0)).is_err());
        assert!(settings.set_page_size(Some("letter".to_string())).is_ok());
        assert_eq!(settings.options.page, Some(renderer::PageSize::LETTER));
        assert!(settings.set_page_size(None).is_ok());
        assert_eq!(settings.options.page, None);
        settings.staff_space_mm(Some(2.0))?;
        assert_eq!(settings.options.staff_space_mm, Some(2.0));
        assert!(settings.staff_space_mm(Some(0.0)).is_err());
        settings.set_bars_per_line(None);
        assert_eq!(settings.options.bars_per_system, None);
        Ok(())
    }

    #[test]
    fn settings_carry_breaks() -> Result<(), String> {
        let font = load_bravura()?;
        let file = keysig()?;
        let mut settings = RenderSettings::new();
        assert_eq!(settings.hints(), None);
        settings.set_system_breaks(vec![2]);
        settings.set_page_breaks(vec![4]);
        let bytes = settings.layout_bytes()?;
        let layout = LayoutFile::from_bytes(&bytes).map_err(|error| error.to_string())?;
        assert_eq!(layout.hints.len(), 2);

        // A page break on pages: bars 0–3, then from bar 4.
        settings.set_system_breaks(Vec::new());
        settings.set_page_breaks(Vec::new());
        settings.layout_file(Some(&bytes))?;
        let pages = render_file(&font.inner, &file, &settings)?;
        assert_eq!(pages.len(), 2);
        assert!(!pages[0].contains("data-bar=\"4\""));
        assert!(pages[1].contains("data-bar=\"4\""));
        assert!(settings.layout_file(Some(b"junk")).is_err());
        settings.layout_file(None)?;
        assert_eq!(settings.hints(), None);
        Ok(())
    }

    #[test]
    fn settings_choose_the_scales() -> Result<(), String> {
        let mut settings = RenderSettings::new();
        settings.scales("once", Some("#010203"), None)?;
        let shown = settings.options.scales.clone().unwrap_or_default();
        assert_eq!(shown.diagrams, renderer::ScaleDiagrams::Once);
        assert_eq!(shown.outside, Some(renderer::Rgb(1, 2, 3)));
        assert_eq!(shown.source, renderer::ScaleSource::Detected);
        let marks =
            r#"[{"track":0,"first":0,"last":3,"name":"A","root":9,"intervals":[0,3,5,7,10]}]"#;
        settings.scales("off", None, Some(marks))?;
        assert!(matches!(
            settings.options.scales.map(|shown| shown.source),
            Some(renderer::ScaleSource::Given(marks)) if marks.len() == 1
        ));
        let mut settings = RenderSettings::new();
        assert!(settings.scales("twice", None, None).is_err());
        assert!(settings.scales("off", Some("red"), None).is_err());
        assert!(settings.scales("off", None, Some("{}")).is_err());
        Ok(())
    }

    #[test]
    fn codepoints_and_version() {
        assert_eq!(glyph_codepoint("gClef"), Some(0xE050));
        assert_eq!(glyph_codepoint("noSuchGlyph"), None);
        assert_eq!(renderer_version(), env!("CARGO_PKG_VERSION"));
    }
}
