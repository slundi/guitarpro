# renderer

Score and tab renderer for the `guitarpro` optimized model, drawn with SMuFL music fonts. Plan and
status: [`docs/Roadmap-renderer.md`](../docs/Roadmap-renderer.md). The WebAssembly binding is
[`renderer_wasm`](../renderer_wasm).

Phase 0 (done): SMuFL font access.

- `Glyph`: every glyph of the SMuFL standard (2,940), by name and codepoint.
- `SmuflFont`: a font (read with `skrifa`) and its metadata: outlines, boxes, anchors, advance
  widths and engraving defaults, in staff spaces with y up.
- `SmuflFont::bravura()`: Bravura, embedded with the default `bravura` feature. Any other SMuFL
  font works through `SmuflFont::from_vec(font_bytes, metadata_json)`.

## Assets

| File                           | Source                                                                                                         |
| ------------------------------ | -------------------------------------------------------------------------------------------------------------- |
| `assets/Bravura.otf`           | [steinbergmedia/bravura](https://github.com/steinbergmedia/bravura) `redist/otf/Bravura.otf`, commit `37b1943` |
| `assets/bravura_metadata.json` | same commit, `redist/Bravura.json` (font version 1.482), minified with `jq -c`                                 |
| `assets/Bravura-OFL.txt`       | same commit, `redist/OFL.txt`                                                                                  |
| `assets/glyphnames.json`       | [w3c/smufl](https://github.com/w3c/smufl) `gh-pages` branch, `metadata/glyphnames.json`, commit `60d1350`      |

Bravura is © Steinberg Media Technologies GmbH, under the
[SIL Open Font License 1.1](assets/Bravura-OFL.txt). The renderer's code is MIT.

`assets/` is left out of dprint, typos and the large-file pre-commit hook.

## Updating

- **SMuFL glyph list**: replace `assets/glyphnames.json`, then `just renderer-glyphs` regenerates
  `src/smufl/glyphs.rs` (committed; a test fails when it is out of date).
- **Bravura**: replace the three Bravura files (minify the metadata with `jq -c`). The test
  `outline_matches_metadata_bbox` compares every drawn glyph with its metadata box; Bravura 1.48's
  `caesuraSingleStroke` is a known mismatch.

## WebAssembly

`just renderer-wasm` builds `renderer_wasm` for `wasm32-unknown-unknown` (the target is listed in
`rust-toolchain.toml`). The release module is about 2.5 MB, mostly the embedded font and metadata.
