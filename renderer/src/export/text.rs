//! The fonts of the text: Liberation, metric-compatible with Times and
//! Arial, and the machine's for the letters it doesn't have.

use std::sync::{Arc, OnceLock};

use skrifa::{FontRef, MetadataProvider};
use svg2pdf::usvg::{Options, Tree, fontdb::Database};

use crate::options::RenderError;

const FONTS: [&[u8]; 3] = [
    include_bytes!("../../assets/text/LiberationSerif-Regular.ttf"),
    include_bytes!("../../assets/text/LiberationSerif-Italic.ttf"),
    include_bytes!("../../assets/text/LiberationSans-Regular.ttf"),
];

fn bundled() -> Database {
    let mut fonts = Database::new();
    for font in FONTS {
        fonts.load_font_data(font.to_vec());
    }
    set_families(&mut fonts);
    fonts
}

fn set_families(fonts: &mut Database) {
    fonts.set_serif_family("Liberation Serif");
    fonts.set_sans_serif_family("Liberation Sans");
}

/// The bundled fonts, with the machine's when `svg` has letters they don't:
/// finding those takes a while.
fn fonts_for(svg: &str) -> Arc<Database> {
    static BUNDLED: OnceLock<Arc<Database>> = OnceLock::new();
    static WITH_SYSTEM: OnceLock<Arc<Database>> = OnceLock::new();
    if covered(svg) {
        return Arc::clone(BUNDLED.get_or_init(|| Arc::new(bundled())));
    }
    Arc::clone(WITH_SYSTEM.get_or_init(|| {
        let mut fonts = bundled();
        fonts.load_system_fonts();
        set_families(&mut fonts);
        Arc::new(fonts)
    }))
}

/// Whether every bundled font has every letter of `text`.
fn covered(text: &str) -> bool {
    if text.is_ascii() {
        return true;
    }
    FONTS.iter().all(|font| {
        FontRef::new(font).is_ok_and(|font| {
            let letters = font.charmap();
            text.chars()
                .filter(|letter| !letter.is_ascii())
                .all(|letter| letters.map(letter).is_some())
        })
    })
}

/// `svg` parsed, its text laid out in these fonts.
pub(super) fn parse(svg: &str) -> Result<Tree, RenderError> {
    let options = Options {
        fontdb: fonts_for(svg),
        font_family: "Liberation Serif".to_string(),
        ..Options::default()
    };
    Tree::from_str(svg, &options).map_err(|error| RenderError::Export(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_letters() {
        assert!(covered("Frère Jacques – Überschrift, © Dvořák"));
        assert!(!covered("さくら"));
    }
}
