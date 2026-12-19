//! WebAssembly binding of the score and tab renderer.
//!
//! Load a SMuFL font (the embedded Bravura or one passed in), query its
//! glyphs, and draw a score file as SVG (`Font.renderSvg`). Each export is
//! a thin wrapper around a plain function, so the logic is tested natively.

use guitarpro::io::any::read_score_bytes;
use renderer::{Glyph, OptionParseError, RenderOptions, SmuflFont, TAB_LINE_SPACING_RANGE};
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
    /// by its content) as an SVG document: the staves the file gives,
    /// `barsPerLine` bars on each line, 8 px a staff space.
    #[wasm_bindgen(js_name = renderSvg)]
    pub fn render_svg(
        &self,
        file: &[u8],
        track: usize,
        bars_per_line: u16,
    ) -> Result<String, JsError> {
        let options = RenderOptions {
            track,
            bars_per_system: bars_per_line,
            ..RenderOptions::default()
        };
        render_file(&self.inner, file, &options).map_err(|message| JsError::new(&message))
    }

    /// Draws a score file as an SVG document with `settings`.
    #[wasm_bindgen(js_name = renderSvgWith)]
    pub fn render_svg_with(
        &self,
        file: &[u8],
        settings: &RenderSettings,
    ) -> Result<String, JsError> {
        render_file(&self.inner, file, &settings.options).map_err(|message| JsError::new(&message))
    }
}

/// What [`Font::render_svg_with`] draws: the track, the bars, the staves and
/// the tab's look. Starts as the defaults: the first track, four bars a
/// line, the staves the file gives, rhythm on the tab only without the
/// standard staff, stems below it, its lines 1.5 staff spaces apart.
#[wasm_bindgen]
#[derive(Default)]
pub struct RenderSettings {
    options: RenderOptions,
}

#[wasm_bindgen]
impl RenderSettings {
    #[wasm_bindgen(constructor)]
    pub fn new() -> RenderSettings {
        RenderSettings::default()
    }

    /// The track, by 0-based index.
    #[wasm_bindgen(js_name = setTrack)]
    pub fn set_track(&mut self, track: usize) {
        self.options.track = track;
    }

    #[wasm_bindgen(js_name = setBarsPerLine)]
    pub fn set_bars_per_line(&mut self, bars: u16) {
        self.options.bars_per_system = bars.max(1);
    }

    /// The first bar drawn (0-based), and how many (none: to the end).
    #[wasm_bindgen(js_name = setBars)]
    pub fn set_bars(&mut self, first: u16, count: Option<u16>) {
        self.options.first_bar = first;
        self.options.bar_count = count;
    }

    /// Pixels per staff space.
    #[wasm_bindgen(js_name = setScale)]
    pub fn set_scale(&mut self, pixels: f32) -> Result<(), JsError> {
        self.scale(pixels).map_err(|message| JsError::new(&message))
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

    /// The distance between the tab's lines, in staff spaces (1 to 3).
    #[wasm_bindgen(js_name = setTabLineSpacing)]
    pub fn set_tab_line_spacing(&mut self, spaces: f32) -> Result<(), JsError> {
        self.tab_line_spacing(spaces)
            .map_err(|message| JsError::new(&message))
    }
}

impl RenderSettings {
    fn scale(&mut self, pixels: f32) -> Result<(), String> {
        if !(pixels.is_finite() && pixels > 0.0) {
            return Err(format!("the scale must be a positive number, not {pixels}"));
        }
        self.options.staff_space_px = pixels;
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
}

fn js_error(error: OptionParseError) -> JsError {
    JsError::new(&error.to_string())
}

/// [`Font::render_svg`], with errors as text.
fn render_file(font: &SmuflFont, file: &[u8], options: &RenderOptions) -> Result<String, String> {
    let (loaded, _format) = read_score_bytes(file).map_err(|error| error.to_string())?;
    renderer::render_svg(&loaded, font, options).map_err(|error| error.to_string())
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

    #[test]
    fn renders_a_score_file() -> Result<(), String> {
        let font = load_bravura()?;
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../test/keysig.gp5");
        let file = std::fs::read(path).map_err(|error| error.to_string())?;
        let options = RenderOptions {
            bar_count: Some(2),
            ..RenderOptions::default()
        };
        let svg = render_file(&font.inner, &file, &options)?;
        assert!(svg.starts_with("<svg") && svg.contains("data-bar=\"1\""));

        assert!(render_file(&font.inner, b"not a score", &options).is_err());
        let no_track = RenderOptions {
            track: 9,
            ..RenderOptions::default()
        };
        let error = render_file(&font.inner, &file, &no_track)
            .err()
            .unwrap_or_default();
        assert!(error.contains("no track 9"), "{error}");
        Ok(())
    }

    #[test]
    fn settings_choose_staves_and_tab() -> Result<(), String> {
        let font = load_bravura()?;
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../test/keysig.gp5");
        let file = std::fs::read(path).map_err(|error| error.to_string())?;
        let mut settings = RenderSettings::new();
        settings.set_track(0);
        settings.set_bars_per_line(0);
        settings.set_bars(1, Some(2));
        settings.scale(10.0)?;
        settings.tab_line_spacing(2.0)?;
        assert!(settings.set_staves("tab").is_ok());
        assert!(settings.set_tab_rhythm("always").is_ok());
        assert!(settings.set_tab_stems("above").is_ok());
        assert_eq!(settings.options.bars_per_system, 1);
        assert_eq!(settings.options.tab_stems, renderer::TabStems::Above);
        let svg = render_file(&font.inner, &file, &settings.options)?;
        assert!(svg.contains("<text") && !svg.contains("smufl-gClef\""));

        assert!(settings.scale(0.0).is_err());
        assert!(settings.scale(f32::NAN).is_err());
        assert!(settings.tab_line_spacing(0.5).is_err());
        assert_eq!(settings.options.staff_space_px, 10.0);
        assert_eq!(settings.options.tab_line_spacing, 2.0);
        Ok(())
    }

    #[test]
    fn codepoints_and_version() {
        assert_eq!(glyph_codepoint("gClef"), Some(0xE050));
        assert_eq!(glyph_codepoint("noSuchGlyph"), None);
        assert_eq!(renderer_version(), env!("CARGO_PKG_VERSION"));
    }
}
