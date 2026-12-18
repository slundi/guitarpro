# Score + tab renderer — Roadmap

Goal: draw the standard staff and tab from the `guitarpro` optimized model,
with a SMuFL music font, to SVG; usable from Rust and from the browser
(WASM). Later: PDF, Typst, LaTeX and LilyPond output.

Status (2026-12-18): phase 0 done. The open decisions at the
end must be settled before the phase that needs them.

## Decisions taken

1. **Input**: the optimized model (`LoadedScore`), plus the user's
   `LayoutFile` hints when present. No model of its own.
2. **Workspace members**: a renderer library and a WASM binding, both in
   this workspace.
3. **Score and tab together** from the start (`StaffDisplay::NotationTab`),
   not one after the other.
4. **Two layouts**: pages (fixed paper size, for print and PDF) and
   continuous (no pages, for the web view).
5. **Font crate**: `skrifa` (0.50, its `Font` + `ScalerFont` API).
6. **Font files**: Bravura (font, metadata, OFL) vendored in
   `renderer/assets/`, embedded behind the default `bravura` feature; any
   other SMuFL font can be passed at runtime (font bytes + metadata JSON).
7. **`Glyph` enum**: generated from a vendored `glyphnames.json` by
   `just renderer-glyphs` into `renderer/src/smufl/glyphs.rs`, committed; a
   test fails when it is out of date. No `build.rs`.
8. **Crate names**: `renderer` and `renderer_wasm`.

## Crates

- `renderer/` (library)
  - `smufl` — font loading, glyph outlines, SMuFL metadata
    (`engravingDefaults`, `glyphBBoxes`, `glyphsWithAnchors`), a `Glyph`
    enum generated from `glyphnames.json`.
  - `prepare` — model → render input: state at every bar (clef, key, time),
    spanners (see below), shown tracks and staves.
  - `layout` — horizontal spacing, system and page breaking, vertical
    placement, stems, beams, accidentals, spanner segments.
  - `svg` — laid-out elements → SVG string.
- `renderer_wasm/` — `wasm-bindgen` wrapper: score in, SVG out, plus the
  note/beat/bar boxes for hit-testing.
- `cli` — a `render-svg` subcommand, to test without the browser.

All layout is in **staff spaces** (`f32`); millimetres or pixels only at
output, from `ScoreDefaults::scaling`.

## What the renderer reads from the model

- `MeasureDef` (shared): time and key signatures, tempo, barlines, endings,
  markers, navigation.
- `Track::staves` → `StaffDef { clef, display }`; `MeasureData::clef` for
  clef changes; `MeasureData::voices` → `Beat` → `Note`. `Note` holds both
  pitch and `(string, fret)`, so the score and the tab come from the same
  notes.
- `ScoreDefaults`: `page_layout`, `scaling`, `music_font`, `lyric_font`.
- `LayoutFile` hints: `SystemBreak`, `PageBreak`, `StaffSpacing`,
  `HideStaff`. `MeasureData::gp_line_break` (GP5 line breaks).
- Effects are point events on beats (`BeatEvent`, `EffectEvent`), state by
  backward scan; `prepare` turns them into ranges once.

Gaps in the model are noted here as they are found (e.g. stem direction or
beam overrides, if any file format gives them).

## Linked notes (spanners) — the hard part

Ties, slurs, hairpins, let ring, palm mute, vibrato lines, ottava, tuplet
brackets, beams across a barline, lyric extenders and volta brackets all
start on one note or beat and end on another, maybe bars, systems or pages
later. They are handled the same way:

1. **Prepare**: one forward pass per track, staff and voice builds
   `Spanner { kind, start: NoteRef, end: NoteRef }` with
   `NoteRef { track, measure, voice, beat, note }`.
   - Ties: `TieType::Start` / `Continue` / `End`, matched by pitch on the
     standard staff and by string on tab.
   - Slurs: `Slur { slur_id, kind }`, `EndStart` ends one and starts the
     next on the same beat.
   - A start with no end (file cut, or a tie into a second ending) becomes
     an **open** spanner: a short stub after the note.
2. **Layout**: spanners do not change horizontal spacing, so they are placed
   after spacing and breaking, once every `NoteRef` has a position.
3. **Split per system** into segments: `Single`, `Begin` (to the right edge
   of its system), `Middle` (a whole system), `End` (from after the clef and
   key at the start of the next system). Page breaks are system breaks, so
   nothing extra.
4. **Shape**: slurs and ties are filled shapes between two cubic Béziers,
   thin at the ends and thick in the middle (`slurEndpointThickness`,
   `slurMidpointThickness`, `tieMidpointThickness`). Direction from the
   stem direction and voice.
5. **Collisions**: a skyline (highest point per x) of the notes under the
   spanner; the control points are raised to clear it. A simple version
   first.
6. **Tab**: a tied note is hidden or put in parentheses (open decision 8);
   at the start of a new system the tied fret is shown in parentheses.
7. **Repeats**: a tie or slur into a volta ending, or back over a repeat
   barline, is drawn as an open spanner on each side.

## Phases

0. **Setup** — done 2026-12-18: the two crates, the bundled font, the
   `Glyph` enum and metadata loading. WASM build in CI (see "WASM notes").
   Tests: glyph lookup by name, bounding boxes, anchors.
   - `SmuflFont`: outlines as `Path` (staff spaces, y up; em = 4 staff
     spaces), boxes, anchors, advance widths (metadata, else the font),
     `EngravingDefaults` (Bravura's values for missing keys).
   - Every drawn Bravura glyph's box matches its `glyphBBoxes` within 0.02
     staff spaces, except `caesuraSingleStroke` (a Bravura 1.48 mismatch).
   - `renderer_wasm` exports `Font` (`bravura()`, `fromBytes`, `name`,
     `hasGlyph`, `glyphBBox`), `glyphCodepoint`, `rendererVersion`.
   - `renderer` does not depend on `guitarpro` yet (phase 1 adds it).
1. **One staff, one voice**: staff lines, clef, key and time signatures,
   noteheads, rests, accidentals, ledger lines, stems, flags, dots,
   barlines; fixed spacing; SVG out. Snapshot tests.
2. **Tab + score together**: tab clef, fret numbers on strings, both staves
   of a track aligned on the same beats, bracket and shared barlines.
3. **Spacing and breaking**: spacing by duration across all shown tracks,
   system breaking (greedy first, optimal later), justification, page and
   continuous layouts, break hints.
4. **Beams, tuplets, several voices**: grouping by time signature, beam
   slope, tuplet brackets, stem directions and note shifts for 2–4 voices.
5. **Spanners**: ties and slurs across bars, systems and pages; hairpins;
   let ring, palm mute, vibrato and trill lines; volta brackets; ottava.
6. **Guitar notation**: bends (curves and arrows on tab), slides, hammer-on
   and pull-off, harmonics, dead notes, grace notes, tremolo picking,
   strums, chord names and diagrams, lyrics.
7. **Web**: the WASM binding in the frontend, `data-*` ids on notes, beats
   and bars, hit-testing boxes; shown next to alphaTab behind a setting
   until it can replace it (playback cursor, loops, overlays).
8. **Exports**: PDF (`svg2pdf` + `usvg`), Typst and LaTeX (include the SVG
   or PDF), LilyPond (from the model, in `guitarpro::convert`, with
   `TabStaff`).

## Testing

- Snapshot SVGs for small handmade scores, one feature each.
- Render every file in `test/`: no panic, no NaN, everything inside the
  page.
- Spanner unit tests: tie across a bar, a system, a page; open tie; slur
  `EndStart`; tie into a volta.
- Visual checks with the headless Firefox harness (SVG → screenshot).
- Benchmark: time to render the largest test files, page and continuous.

## WASM notes

- `wasm32-unknown-unknown` is now listed in `rust-toolchain.toml`, so the
  Nix dev shell has it (re-enter `nix develop` once). `just renderer-wasm`
  builds the module; it runs in `ci-all`, `ci-local`, Woodpecker and the
  GitHub/Forgejo workflow.
- `guitarpro` passes `cargo check --target wasm32-unknown-unknown`
  (2026-12-18).
- The release module is about 2.2–2.5 MB, mostly Bravura (889 KB) and its
  metadata (533 KB). Later: `wasm-opt`, or a font cut down to the glyphs
  used.
- `zip` brings `bzip2`, `zstd` (C code) and `lzma-rust2`; a full WASM build
  may need a feature in `guitarpro` to drop them, depending on decision 9.
- The font bytes are passed in by the caller (or `include_bytes!`), no file
  access in the library.

## Open decisions

1. ~~Font crate~~: settled, `skrifa` (decision 5).
2. **Music font choice**: Bravura is bundled (decision 6); should
   `ScoreDefaults::music_font` or a user setting pick another font (Leland,
   Petaluma), and where would its files come from?
3. **Glyphs in SVG**: outlines as paths, each glyph once in `<defs>` and
   placed with `<use>` (proposed: self-contained, PDF-safe), or `<text>`
   with `@font-face` (smaller, needs the font loaded).
4. **Continuous layout**: systems wrapped to the viewer width, no pages
   (proposed), or one single horizontal line, or both.
5. **Text** (lyrics, chord names, tempo, markers): SVG `<text>` first
   (proposed) or shaped outlines (`harfrust`) for exact widths and PDF.
6. **Rhythm on tab**: stems under the tab only when the standard staff is
   hidden (proposed), always, or never.
7. **Snapshot tests**: the `insta` crate or plain golden files.
8. **Tied notes on tab**: hidden (proposed) or in parentheses.
9. **WASM input**: the browser sends file bytes and WASM parses them (needs
   the `guitarpro` readers in WASM), or the server sends a serialized
   `LoadedScore` (smaller WASM, one more format to keep stable).
10. ~~Crate names~~: settled, `renderer` / `renderer_wasm` (decision 8).
11. **Page size default**: A4 or Letter when `PageLayout` is missing.
