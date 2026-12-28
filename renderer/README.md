# renderer

Score and tab renderer for the `guitarpro` optimized model, drawn with SMuFL music fonts. Plan and
status: [`docs/Roadmap-renderer.md`](../docs/Roadmap-renderer.md). The WebAssembly binding is
[`renderer_wasm`](../renderer_wasm).

Phase 8 (done): exports, with the `export` feature (`export` module): a PDF of the pages, or a Typst
or LaTeX document with an image per line of music. Pages now have a heading: title, artist, credits,
track names and tunings, bar numbers and page numbers, each with an option to leave it out. LilyPond
is written from the model by `guitarpro::convert::lilypond`. From the command line: `export-pdf`,
`export-typst`, `export-latex`, `export-lilypond`.

Phase 7 (done): the web viewer. `draw_score` lays a score out for a screen: a `ScoreDrawing` gives
each system's SVG when asked for, the glyphs they share, and where the systems, bars, beats and
notes are (`places`). The frontend draws with it instead of alphaTab when Settings › Score & tabs ›
Score drawn by says so.

Phase 6 (done): guitar notation. Bends and the whammy bar above the tab, slides, hammer-ons and
pull-offs ("H" and "P" can be off), harmonics, dead and ghost notes, grace notes on the tab, tremolo
picking, strums, tap, slap, pop and pick strokes; articulations, fermatas, fingerings; chord names
or diagrams, lyrics, tempo marks, sections, jumps and texts. Options: `RenderOptions::chords` and
`hammer_letters` (`--chords off|names|diagrams`, `--no-hammer-letters`).

Phase 5 (done): what goes over several notes: slurs, octave lines (the notes under them moved),
hairpins, dynamics, volta brackets, and lines for let ring, palm mute, vibrato and trills. Each is
cut at the system breaks and placed clear of what it covers. With a score and its tab, let ring,
palm mute and vibrato go above the tab, slurs on both.

Phase 4 (done): beams across a barline as the file marks them (one beam within a system, split
at a system break, running to its end and on from the next one's music start); nested tuplets from
`Beat::tuplet_marks`, the innermost nearest the notes, with their bracket and number ("3", "3:2" or
none) as the file says; three or four voices, a later voice with stems on the same side moved
right of the earlier one, and its rests further out.

Phase 3 (done): spacing and breaking. `RenderOptions::layout` is `Pages` (the default: the page of
`page`, else the file's, else A4; a staff space of `staff_space_mm`, else the file's scaling, else
1.75 mm) or `Continuous { width }` (lines wrapped to `width` staff spaces, or every bar on one line
without one). Systems take as many bars as fit and are justified: each beat column's duration space
is stretched by one factor, never below its content; the last line only when it is at least 30%
full. `bars_per_system: Some(n)` fixes the count instead. The score's `LayoutFile` system and page
breaks are followed (`LoadedScore::layout`). `tracks` draws several tracks in each system, sharing
their beat columns, barlines per track and a line joining every staff at the start. `render_svg`
gives one SVG per page (sized in millimetres), one in a continuous layout (sized in pixels).

Phase 2 (done): a track's standard staff and tab together, aligned on the same beats, joined by a
bracket and shared barlines. `RenderOptions::staves` picks them (as the file says by default, or
score, tab or both); the tab shows rhythm (`tab_rhythm`, stems `tab_stems` below, through or above
it) when asked or when the score is hidden; `tab_line_spacing` sets its line distance. Fret numbers
are SVG `<text>` in a sans-serif font; a tied-to note is hidden, or in parentheses at a line's start.

Phase 1 (done): one track's standard staff to SVG: `render_svg(&loaded_score, &font, &options)`.
All voices, beams, tuplets, grace notes, ties across bars and lines, key changes with cancelling
naturals, every barline style; spacing by duration. From the command line: `score_tool render-svg -i song.gp5 -o song.svg` (`--track-index`,
`--layout`, `--width`, `--page`, `--staff-space`, `--bars-per-line`, `--system-break`,
`--page-break`, `--layout-file`, `--write-layout`; `--staves`,
`--tab-rhythm`, `--tab-stems`, `--tab-spacing` for the tab).

Phase 0 (done): SMuFL font access.

- `Glyph`: every glyph of the SMuFL standard (2,940), by name and codepoint.
- `SmuflFont`: a font (read with `skrifa`) and its metadata: outlines, boxes, anchors, advance
  widths and engraving defaults, in staff spaces with y up.
- `SmuflFont::bravura()`: Bravura, embedded with the default `bravura` feature. Any other SMuFL
  font works through `SmuflFont::from_vec(font_bytes, metadata_json)`.

## Assets

| File                             | Source                                                                                                         |
| -------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `assets/Bravura.otf`             | [steinbergmedia/bravura](https://github.com/steinbergmedia/bravura) `redist/otf/Bravura.otf`, commit `37b1943` |
| `assets/bravura_metadata.json`   | same commit, `redist/Bravura.json` (font version 1.482), minified with `jq -c`                                 |
| `assets/Bravura-OFL.txt`         | same commit, `redist/OFL.txt`                                                                                  |
| `assets/glyphnames.json`         | [w3c/smufl](https://github.com/w3c/smufl) `gh-pages` branch, `metadata/glyphnames.json`, commit `60d1350`      |
| `assets/text/Liberation*.ttf`    | [Liberation fonts](https://github.com/liberationfonts/liberation-fonts), for the text of PDF files             |
| `assets/text/Liberation-OFL.txt` | their license                                                                                                  |

Bravura is © Steinberg Media Technologies GmbH, under the
[SIL Open Font License 1.1](assets/Bravura-OFL.txt). The Liberation fonts are under the
same license ([text](assets/text/Liberation-OFL.txt)), embedded only with the `export` feature. The
renderer's code is MIT.

`assets/` is left out of dprint, typos and the large-file pre-commit hook.

## Tests

SVG snapshots (`insta`) of small files in `test/` live in `tests/snapshots/`. After an intended
change, review them with `cargo insta review`, or accept them all with
`INSTA_UPDATE=always cargo test -p renderer --test snapshots`. `tests/render.rs` also renders every
Guitar Pro, MuseScore and MusicXML file in `test/`; `tests/notation.rs` checks beams, voices, ties,
grace notes, tuplets, key cancels, barlines and Guitar Pro clefs on chosen files; `tests/tab.rs`
the staves shown, fret numbers, tied notes and the tab's rhythm; `tests/layout.rs` breaking,
justification, pages, continuous layouts, layout-file breaks and several tracks; `tests/groups.rs`
beams across barlines, nested tuplets and three or four voices; `tests/heading.rs` and
`tests/export.rs` (feature `export`) the page heading, PDF, Typst and LaTeX.

## Updating

- **SMuFL glyph list**: replace `assets/glyphnames.json`, then `just renderer-glyphs` regenerates
  `src/smufl/glyphs.rs` (committed; a test fails when it is out of date).
- **Bravura**: replace the three Bravura files (minify the metadata with `jq -c`). The test
  `outline_matches_metadata_bbox` compares every drawn glyph with its metadata box; Bravura 1.48's
  `caesuraSingleStroke` is a known mismatch.

## WebAssembly

`just renderer-wasm` builds `renderer_wasm` for `wasm32-unknown-unknown` (the target is listed in
`rust-toolchain.toml`; build through `nix develop`). It exports `Font` with `renderSvg(fileBytes,
track, barsPerLine)` (one SVG, a fixed number of bars per line), the file read by content, and
`renderSvgWith(fileBytes, settings)`, an array of SVGs (one per page), with a `RenderSettings`:
tracks, bars, layout (`pages` or `continuous`), width, page size, staff space, scale, system and
page breaks (and a `.msorlayout` file's, `setLayoutFile`; `layoutFileBytes` saves them), staves,
tab rhythm, stems and line spacing. `Score` reads a file once and draws it as
a `Drawing` (`systemSvg`, `glyphsSvg`, `places`). The release module is about 4.8 MB: the embedded
font and metadata, and the score readers. `just renderer-web` builds the smaller one (3.8 MB, 1.5 MB
gzipped) committed in `web_server/frontend/src/renderer/pkg/`. It uses `guitarpro` without its default `zip-all-codecs` feature
(deflate only), as zstd is C code.
