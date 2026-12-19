# renderer

Score and tab renderer for the `guitarpro` optimized model, drawn with SMuFL music fonts. Plan and
status: [`docs/Roadmap-renderer.md`](../docs/Roadmap-renderer.md). The WebAssembly binding is
[`renderer_wasm`](../renderer_wasm).

Phase 2 (done): a track's standard staff and tab together, aligned on the same beats, joined by a
bracket and shared barlines. `RenderOptions::staves` picks them (as the file says by default, or
score, tab or both); the tab shows rhythm (`tab_rhythm`, stems `tab_stems` below, through or above
it) when asked or when the score is hidden; `tab_line_spacing` sets its line distance. Fret numbers
are SVG `<text>` in a sans-serif font; a tied-to note is hidden, or in parentheses at a line's start.

Phase 1 (done): one track's standard staff to SVG: `render_svg(&loaded_score, &font, &options)`.
All voices, beams, tuplets, grace notes, ties across bars and lines, key changes with cancelling
naturals, every barline style; spacing by duration and a fixed number of bars per line. No slurs
yet. From the command line: `score_tool render-svg -i song.gp5 -o song.svg` (`--staves`,
`--tab-rhythm`, `--tab-stems`, `--tab-spacing` for the tab).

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

## Tests

SVG snapshots (`insta`) of small files in `test/` live in `tests/snapshots/`. After an intended
change, review them with `cargo insta review`, or accept them all with
`INSTA_UPDATE=always cargo test -p renderer --test snapshots`. `tests/render.rs` also renders every
Guitar Pro, MuseScore and MusicXML file in `test/`; `tests/notation.rs` checks beams, voices, ties,
grace notes, tuplets, key cancels, barlines and Guitar Pro clefs on chosen files; `tests/tab.rs`
the staves shown, fret numbers, tied notes and the tab's rhythm.

## Updating

- **SMuFL glyph list**: replace `assets/glyphnames.json`, then `just renderer-glyphs` regenerates
  `src/smufl/glyphs.rs` (committed; a test fails when it is out of date).
- **Bravura**: replace the three Bravura files (minify the metadata with `jq -c`). The test
  `outline_matches_metadata_bbox` compares every drawn glyph with its metadata box; Bravura 1.48's
  `caesuraSingleStroke` is a known mismatch.

## WebAssembly

`just renderer-wasm` builds `renderer_wasm` for `wasm32-unknown-unknown` (the target is listed in
`rust-toolchain.toml`; build through `nix develop`). It exports `Font` with `renderSvg(fileBytes,
track, barsPerLine)`, the file read by content, and `renderSvgWith(fileBytes, settings)` with a
`RenderSettings` (track, bars, scale, staves, tab rhythm, stems and line spacing). The release module is about 4.5 MB: the embedded
font and metadata, and the score readers. It uses `guitarpro` without its default `zip-all-codecs`
feature (deflate only), as zstd is C code.
