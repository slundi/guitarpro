//! Regenerates `src/smufl/glyphs.rs` from `assets/glyphnames.json`.
//!
//! Run with `just renderer-glyphs` after updating `glyphnames.json`.

#[path = "../tools/glyph_codegen.rs"]
mod glyph_codegen;

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let input = crate_dir.join(glyph_codegen::GLYPHNAMES_PATH);
    let output = crate_dir.join(glyph_codegen::OUTPUT_PATH);
    let result = std::fs::read_to_string(&input)
        .map_err(|error| format!("cannot read {}: {error}", input.display()))
        .and_then(|json| glyph_codegen::generate(&json))
        .and_then(|source| {
            std::fs::write(&output, source)
                .map_err(|error| format!("cannot write {}: {error}", output.display()))
        });
    match result {
        Ok(()) => {
            println!("wrote {}", output.display());
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
