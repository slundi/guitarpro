//! The committed `src/smufl/glyphs.rs` matches `assets/glyphnames.json`.

#[path = "../tools/glyph_codegen.rs"]
mod glyph_codegen;

use std::path::Path;

#[test]
fn generated_glyphs_match_glyphnames_json() -> Result<(), String> {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |relative: &str| {
        std::fs::read_to_string(crate_dir.join(relative))
            .map_err(|error| format!("cannot read {relative}: {error}"))
    };
    let expected = glyph_codegen::generate(&read(glyph_codegen::GLYPHNAMES_PATH)?)?;
    let committed = read(glyph_codegen::OUTPUT_PATH)?;
    assert!(
        committed == expected,
        "{} is out of date: run `just renderer-glyphs`",
        glyph_codegen::OUTPUT_PATH
    );
    Ok(())
}
