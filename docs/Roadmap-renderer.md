# Score + tab renderer — Roadmap

Goal: draw the standard staff and tab from the `guitarpro` optimized model,
with a SMuFL music font, to SVG; usable from Rust and from the browser
(WASM). Later: PDF, Typst, LaTeX and LilyPond output.

Status (2026-12-19): phases 0, 1 and 2 done; phase 1 also covers beams,
tuplets, several voices, ties and grace notes on the standard staff. The
open decisions at the end must be settled before the phase that needs them.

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
9. **Glyphs in SVG**: outlines as `<path>`s, each glyph once in `<defs>`
   (id `smufl-<name>`), placed with `<use>`; `fill`/`stroke` are
   `currentColor`.
10. **Snapshot tests**: `insta` (`renderer/tests/snapshots/`; review with
    `cargo insta review`, or `INSTA_UPDATE=always`).
11. **WASM input**: the browser sends the file's bytes; the module reads
    them (`guitarpro::io::any::read_score_bytes`, format told by content).
    `guitarpro`'s zip codecs beyond deflate are behind its default
    `zip-all-codecs` feature, off in the WASM build (zstd is C code).
12. **Key changes**: naturals cancel the dropped accidentals before the new
    key (all of them when going to C or between sharps and flats).
13. **Beam groups**: the file's beam marks first (`Beat::beams`), then the
    Guitar Pro beam grouping of the time signature (`MeasureDef::gp_beams`,
    eighths per group), then the time signature alone.
14. **Ties** across bars and systems in phase 1; slurs come later.
15. **Clefs**: `Clef` has `Treble15ma/15mb` and `Bass15ma/15mb`. Which clef
    a Guitar Pro track shows: GP6–7 use the file's bar clefs and the
    track's transpose octave; GP3–5 (no clef in the file) give fretted
    MIDI programs 24–39 the tuning rule below; other formats give any
    `Stringed` instrument in a plain clef the tuning rule.
16. **Rhythm on tab**: a render option, `Auto` (default: stems, beams and
    flags under the tab only when the standard staff is hidden), `Always`
    or `Never`. Later a web setting too.
17. **Tied notes on tab**: not drawn, except at the start of a system,
    where the tied fret is shown in parentheses.
18. **Shown staves**: the file's `StaffDisplay` by default; a render
    option overrides it (score, tab or both). A track that is not fretted
    never gets a tab. The file's display includes Guitar Pro 3–5's
    "notation" and "tablature" track flags (`gp.track.{i}.settings_flags`);
    their "show rhythm" flag is not used.
19. **Fret numbers**: SVG `<text>` in a sans-serif font (as Guitar Pro,
    MuseScore and alphaTab), widths estimated (digits 0.556 em); the string
    lines are broken around them. Later PDF export needs a font for them.
20. **Tab line spacing**: a render option, 1.5 staff spaces by default
    (1 to 3).
21. **Tab stems** (when the tab shows rhythm): a render option, `Below`
    (default: under the bottom line, flat beams below), `Through` (from the
    lowest fret number down past the staff) or `Above`. Half notes have a
    shorter stem, whole notes none; rests are drawn on the tab; with
    several voices, the first voice's rhythm only.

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

Gaps in the model are noted here as they are found:

- Fixed 2026-12-19: the GP6–7 import lost the bar clefs. GPIF
  `<Clef>`/`<Ottavia>` are now read into the legacy `Measure::clef`
  (`BarClef`), carried to `MeasureData::clef` (first bar and each change)
  and written back. GP3–5 files have no clefs.
- Guitar tracks come with a plain treble clef at sounding pitch. The
  tuning rule (decision 15) shows them as written: lowest string below C3
  → treble 8vb, below C2 → bass 8vb (a violin-like tuning stays in
  treble). GP6–7 use the transpose octave instead (`-1` → 8vb).
- MusicXML after-graces are attached by the import to the next beat, so
  they are drawn before it.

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
6. **Tab**: a tied note is hidden (decision 17); at the start of a new
   system the tied fret is shown in parentheses.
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
1. **One staff, one voice** — done 2026-12-18: staff lines, clef, key and
   time signatures, noteheads, rests, accidentals, ledger lines, stems,
   flags, dots, barlines; fixed spacing; SVG out. Snapshot tests.
   - `render_svg(&LoadedScore, &SmuflFont, &RenderOptions)` (track, bars
     per line, first bar, bar count, px per staff space); `layout_scene`
     gives the `Scene` (staff spaces, y down).
   - `prepare`: clef/key/time in effect per bar and their changes, the
     lowest voice with beats, grace and empty beats skipped, whole-bar rest
     for a bar with one rest or nothing, measure-repeat signs, repeat
     open/close, right barline (track override first), final barline on
     the last bar. Accidentals: as the model says (parentheses for
     cautionary, brackets for editorial), else when the alteration differs
     from the key's or an earlier note on the same line in the bar; none on
     a note tied from the one before.
   - Layout: a fixed number of bars per line, each line as wide as its
     content; spacing by note value (whole 4.5 … 64th 1.3 staff spaces,
     +25% a dot) or the beat's own width; seconds across the stem;
     accidentals in columns; stems 3.5 (longer for 32nd+) reaching the
     middle line; flags by anchor; systems stacked by their item boxes.
   - Added 2026-12-19:
     - All voices, laid out in shared onset columns. Two or more voices:
       stems up for the first, down for the second; rests move out of the
       other voices' way by whole spaces; identical chords share heads; a
       lower voice within a second moves right by a head.
     - Spacing by duration (log scale: 64th 1.3 … whole 4.5), at least as
       wide as the column's content.
     - Beams (decision 13): slope from the end notes, at most one space,
       flat over a concave group; stems at least 2.75; secondary beams and
       hooks. Stem direction from the beam's notes together.
     - Tuplets: a group closes when its written sum fills the ratio; the
       number alone over a beamed group, else a bracket; above or below by
       stems.
     - Grace notes: 60% size before the beat (after it for GP6–7 grace
       beats that end a bar), slashed, beamed when several. GP3–5 grace
       effects become a note on the grace fret.
     - Ties (decision 14): matched by pitch on the next beat of the same
       voice; split at a system break; open ties (rest, missing voice, end
       of the range) drawn as a stub. Accidentals are decided bar-wide in
       time order across voices.
     - Key changes with cancelling naturals (decision 12), also at the
       start of a system.
     - Dotted, dashed, tick and short barlines.
     - The clef rule (decision 15) and the 15ma/15mb clefs.
   - Not yet: slurs, courtesy key/time/clef at a line end, beams across a
     barline, nested tuplets, cross-staff notes.
   - Entry points: `score_tool render-svg -i FILE [--track-index N]
     [--bars-per-line N] [--first-bar N] [--bar-count N] [--scale PX]`, and
     the WASM `Font.renderSvg(fileBytes, track, barsPerLine)`.
2. **Tab + score together** — done 2026-12-19: tab clef, fret numbers on
   strings, both staves of a track aligned on the same beats, bracket and
   shared barlines.
   - `RenderOptions`: `staves` (`FromFile`, `Score`, `Tab`, `Both`),
     `tab_rhythm`, `tab_stems`, `tab_line_spacing` (decisions 16–21).
   - Tab: one line per string (string 1 on top), the TAB clef sized to the
     staff (`4stringTabClef` up to 4 strings, else `6stringTabClef`), the
     time signature (no key, no clef changes). Under the standard staff at
     least 3 spaces below it and 1 space clear of its lowest item.
   - Each column's width is the wider of the score's and the tab's; a fret
     number is centred on the notehead's middle. Two voices on one string
     at the same time: the first voice's number.
   - Barlines go through both staves; repeat dots in each; dotted, dashed
     and short barlines on each staff, a tick on the top one. A bracket and
     a thin line join the staves at the system start.
   - Measure-repeat signs on both staves; a whole-bar rest on the tab when
     it shows rhythm.
   - Tied-to notes: hidden when the tie starts in the same system, else
     `(fret)` (decision 17).
   - Not yet: grace notes, dead notes, harmonics and other techniques on the
     tab (phase 6).
   - Entry points: `score_tool render-svg … [--staves file|score|tab|both]
     [--tab-rhythm auto|always|never] [--tab-stems below|through|above]
     [--tab-spacing SPACES]`; WASM `RenderSettings` (`setStaves`,
     `setTabRhythm`, `setTabStems`, `setTabLineSpacing`, `setTrack`,
     `setBarsPerLine`, `setBars`, `setScale`) with
     `Font.renderSvgWith(fileBytes, settings)`.
3. **Spacing and breaking**: spacing by duration across all shown tracks,
   system breaking (greedy first, optimal later), justification, page and
   continuous layouts, break hints.
4. **Beams, tuplets, several voices**: the basics are in phase 1; left:
   beams across a barline, nested tuplets, collisions between 3–4 voices.
5. **Spanners**: slurs across bars, systems and pages (ties are in
   phase 1), skyline collisions; hairpins;
   let ring, palm mute, vibrato and trill lines; volta brackets; ottava.
6. **Guitar notation**: bends (curves and arrows on tab), slides, hammer-on
   and pull-off, harmonics, dead notes, grace notes on tab, tremolo picking,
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
- The release module is about 4.5 MB with the file readers (2.2 MB before
  them), mostly Bravura (889 KB) and its metadata (533 KB). Later:
  `wasm-opt`, or a font cut down to the glyphs used.
- `zip` brings `bzip2`, `zstd` (C code) and `lzma-rust2` by default:
  `renderer` and `renderer_wasm` depend on `guitarpro` with
  `default-features = false` (deflate only). A plain shell's Nix cargo may
  predate the wasm target: build through `nix develop`.
- The font bytes are passed in by the caller (or `include_bytes!`), no file
  access in the library.

## Open decisions

1. ~~Font crate~~: settled, `skrifa` (decision 5).
2. **Music font choice**: Bravura is bundled (decision 6); should
   `ScoreDefaults::music_font` or a user setting pick another font (Leland,
   Petaluma), and where would its files come from?
3. ~~Glyphs in SVG~~: settled, paths in `<defs>` (decision 9).
4. **Continuous layout**: systems wrapped to the viewer width, no pages
   (proposed), or one single horizontal line, or both.
5. **Text** (lyrics, chord names, tempo, markers): SVG `<text>` first
   (proposed) or shaped outlines (`harfrust`) for exact widths and PDF.
   Tab fret numbers already use SVG `<text>` (decision 19).
6. ~~Rhythm on tab~~: settled, a render option, `Auto` by default
   (decision 16).
7. ~~Snapshot tests~~: settled, `insta` (decision 10).
8. ~~Tied notes on tab~~: settled, hidden, in parentheses at a system
   start (decision 17).
9. ~~WASM input~~: settled, file bytes (decision 11).
10. ~~Crate names~~: settled, `renderer` / `renderer_wasm` (decision 8).
11. **Page size default**: A4 or Letter when `PageLayout` is missing.
