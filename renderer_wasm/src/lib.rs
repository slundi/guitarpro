//! WebAssembly binding of the score and tab renderer.
//!
//! Load a SMuFL font (the embedded Bravura or one passed in), query its
//! glyphs, and draw a score file as SVG (`Font.renderSvg`). Each export is
//! a thin wrapper around a plain function, so the logic is tested natively.

use guitarpro::io::any::read_score_bytes;
use renderer::{Glyph, RenderOptions, SmuflFont};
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
    /// by its content) as an SVG document: its standard staff, first voice,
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
    fn codepoints_and_version() {
        assert_eq!(glyph_codepoint("gClef"), Some(0xE050));
        assert_eq!(glyph_codepoint("noSuchGlyph"), None);
        assert_eq!(renderer_version(), env!("CARGO_PKG_VERSION"));
    }
}
