# Score + tab renderer — Roadmap

Goal: draw the standard staff and tab from the `guitarpro` optimized model,
with a SMuFL music font, to SVG; usable from Rust and from the browser
(WASM). Later: PDF, Typst, LaTeX and LilyPond output.

Status (2026-12-24): phases 0 to 7 done; phase 1 also covers beams,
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
22. **Continuous layout** (open decision 4): both. `Continuous { width:
    Some(w) }` wraps and justifies systems to the viewer's width, no pages;
    `width: None` puts every bar on one system.
23. **Page size** (open decision 11): A4 when neither the options nor the
    file give one; margins as Guitar Pro's (top 15 mm, others 10 mm).
    Pages are the default layout.
24. **Staff size**: a render option (mm per staff space), else the file's
    scaling, else 1.75 mm (a 7 mm staff).
25. **Several tracks** in a system from phase 3: `RenderOptions::tracks`
    (the first track when empty). Their beat columns are shared (every
    voice of every track, by onset); barlines run through each track's own
    staves (score + tab), a thin line joins every staff at the system's
    start, each score + tab pair keeps its bracket.
26. **Break hints** come only from `LayoutFile` (`SystemBreak`,
    `PageBreak`, before the hint's bar; a track's own hint counts when the
    track is shown). Each format's breaks (GP5 line breaks, MusicXML
    `<print new-system/new-page>`, GP6–7 `ScoreSystemsLayout`) will be
    turned into layout-file hints at import, so the renderer stays
    format-free. A one-line continuous layout has no breaks.
27. **`.msorlayout`**: `LayoutFile` as Postcard, magic `MSOL`, version 1,
    a checksum of the song file's bytes (XXH3-64, low 32 bits; 0 = any).
    The CLI reads (`--layout-file`) and writes (`--write-layout`) it and
    has `--system-break` / `--page-break`; WASM has the same.
28. **Output**: one SVG per page, sized in millimetres (the CLI writes
    `name-1.svg`, `name-2.svg`…); a continuous layout is one SVG sized in
    pixels.
29. **Justification**: every system but the last fills the line; the last
    only when its natural width is at least 30% of it. A fixed
    `bars_per_system` (an option, `None` by default = by width) is
    justified too.
30. **Vertical placement**: systems top-aligned with a fixed gap on pages
    (no vertical justification yet).
31. **Beams across a barline** come from the file's beam marks only
    (MusicXML; Guitar Pro and MuseScore imports have none): one beam
    through the barline within a system; split by a system break like a
    tie, running to the system's end and on from the next one's music
    start, each piece sloped on its own.
32. **Nested tuplets**: `Beat::tuplet_marks` (`TupletMark { level, kind:
    Start | Stop, actual, normal, bracket, number }`, like `Beat::beams`);
    `Duration::tuplet` stays the combined ratio (timing). The MusicXML
    import fills them (an unprinted inner ratio is the combined one
    divided by the tuplets around it) and the export writes them back.
    The renderer draws one bracket per tuplet, the innermost nearest the
    notes; with no marks it infers tuplets from the ratios as before.
    `SCORE_FORMAT_VERSION` 5.
33. **Tuplet display**: as the marks say: a bracket or not (else: unless
    the tuplet is beamed alone), the number as "3", "3:2" or none (a
    bracket with no number runs unbroken).
34. **Three or four voices**: stems up for the first and third voices of
    a bar, down for the others. Two voices with stems on one side in a
    column: the later one moves right of the earlier one's heads and stem,
    unless both have the same heads (shared). The stems-down voices then
    move right of a stems-up voice they clash with. A later voice's rest
    (or whole-bar rest) goes further out than an earlier one's on its
    side.
35. **Imports for spanners**: the MusicXML and GP6–7 imports fill the
    model's slurs, hairpins and octave shifts (MusicXML: dynamics and
    wavy lines too), and the exports write them back.
36. **Dynamics** are drawn where the level changes; hairpins share their
    height and stop short of them.
37. **Score and tab**: let ring, palm mute and vibrato lines once, above
    the tab; slurs on both staves; trills, octave lines, dynamics,
    hairpins and volta brackets with the score. With one staff shown,
    everything goes on it.
38. **Words** ("let ring", "P.M.", "cresc.", volta numbers): SVG `<text>`,
    serif italic (volta numbers upright), widths estimated.
39. **Bends** are drawn above the tab only; the staff keeps the fretted
    note. With the staff alone, they go above it.
40. **Hammer-ons and pull-offs**: a slur on both staves and an "H" or "P"
    on the tab, told by the frets. The letters are a render option
    (`hammer_letters`, on by default).
41. **Chords**: a render option (`ChordDisplay`): off, names (default), or
    names with their diagrams. `chord_source` picks whose: the file's
    (default), those the notes make (`guitarpro::analysis::chord_track`, the
    web overlay's reading; CLI `--detect-chords`, also in
    `export-lilypond`), or the caller's. Detected ones all have a diagram
    with `diagrams` on a track drawn with its tab (no per-group rules).
    **Measure repeats**: the score's own (MuseScore, MusicXML) and Guitar
    Pro 6–7's simile marks
    are always drawn; `detect_repeats` (off by default, CLI `--detect-repeats`,
    web Overlays › Repeat signs)
    adds those found in bars that repeat
    (`analysis::repeats`), without changing the score. A sign of two or four
    bars goes once, on their middle barline with its number, and its bars
    stay on one system (unless a break asked for parts them).
42. **Lyrics** go under the standard staff, below the dynamics, a row per
    verse; under the tab when it is alone. Projections are honoured.
43. **Harmonics**: the fret in angle brackets and "N.H.", "A.H.", "T.H.",
    "P.H." or "S.H." above the tab; diamond heads on the staff.
44. **GP6–7 techniques**: bend curves, whammy bar, tremolo picking, tap,
    slap, pop, arpeggios and fingerings are read into the model and
    written back.
45. **Web display**: Settings › Score & tabs › Score drawn by, alphaTab
    (default) or guitar-io (beta). Ours takes alphaTab's place in the
    score area; alphaTab still loads and plays the score, prints it and
    exports images.
46. **Positions**: alphaTab's own lookup is filled from our drawing, so
    the cursor, clicks, loops, jumps and overlays don't know who drew.
    Notes and beats have no `data-*` ids: their boxes are given as data
    (`Drawing.places`); bars keep `data-bar`.
47. **View-only changes** (transposition, lyrics from
    another track, removed bass…) aren't in our drawing, which shows the
    saved file: a notice lists them, with a button back to alphaTab. Chords are the
    exception: the page hands the renderer those on alphaTab's model
    (detected, edited by hand), and draws the file's with diagrams when
    alphaTab has them in the score. Finger colors
    are passed the same way.
48. **Module**: built by hand (`just renderer-web`) and committed with the
    frontend, fetched only when the setting is on.
49. **PDF fonts**: Liberation Serif (regular, italic) and Sans (SIL OFL) are
    embedded with the `export` feature, for the texts the SVG only asks for
    as "serif" and "sans-serif". The machine's fonts serve only for letters
    they lack. The web module doesn't have them.
50. **Page heading**: title, artist, credits, track name and tuning, bar
    number at each line, page numbers: on pages (SVG and PDF), each with an
    option to leave it out. Continuous layouts (the web view) have none.
51. **Where**: PDF, Typst, LaTeX and LilyPond from the CLI; PDF and LilyPond
    also in the web page's ⋯ menu (and the desktop app), made by the
    server.
52. **Typst and LaTeX**: a document ready to compile, and one image per line
    of music (SVG for Typst, PDF for LaTeX) in a folder beside it.
53. **LilyPond** is written from the model, not from the drawing: staff,
    `TabStaff`, `DrumStaff`, chord names, lyrics. What can't be written is
    counted in a `LossReport` and listed at the top of the file.
54. **Shared analysis**: the clef rule, tunings, texts over the bars and
    credits moved from the renderer to `guitarpro::analysis`, so the
    drawing and LilyPond agree.

55. **Finger colors** (`RenderOptions::fingering`, off by default): the note
    head, tab fret number and finger number (left of the head) of fretted
    notes in the finger's color. CLI `--fingering`, `--finger-colors` (four
    `#rrggbb`, index to pinky): the file's finger, else the analysis's
    (thumb and 0 written in the file stay uncolored). Web: the page's
    "Colored" fingering; colors set in Settings. Defaults blue, green,
    orange, red. LilyPond has no colors.
56. **Scales** (`RenderOptions::scales`, off by default): each shown track's
    scale named where it changes, neck diagrams to the twelfth fret (off,
    once before the music, or above each change; tracks with strings only)
    and notes outside the scale colored (purple by default; it wins over
    the finger color). Detected as the web overlay does
    (`analysis::scale_track` mirrors `scales.ts`: change both together), or
    one forced scale. CLI `--scales`, `--scale-diagrams`, `--mark-outside`,
    `--outside-color`, `--scale-name`. Web: Overlays › Scales gives our
    renderer the page's passages; diagrams and coloring set in Settings.
    Under a transposition the names are the sounding ones and the diagrams
    the file's shapes. LilyPond has the names only (CLI `--scales`,
    `--scale-name`).

## Crates

- `renderer/` (library)
  - `smufl` — font loading, glyph outlines, SMuFL metadata
    (`engravingDefaults`, `glyphBBoxes`, `glyphsWithAnchors`), a `Glyph`
    enum generated from `glyphnames.json`.
  - `prepare` — model → render input: state at every bar (clef, key, time),
    spanners (see below), shown tracks and staves.
  - `layout` — horizontal spacing, system and page breaking, vertical
    placement, stems, beams, accidentals, spanner segments.
  - `heading` — the texts of a page's heading.
  - `svg` — laid-out elements → SVG string.
  - `export` (feature `export`) — PDF, Typst and LaTeX.
- `renderer_wasm/` — `wasm-bindgen` wrapper: score in, SVG out, plus the
  note/beat/bar boxes for hit-testing.
- `cli` — `render-svg`, `export-pdf`, `export-typst`, `export-latex` and
  `export-lilypond`.

All layout is in **staff spaces** (`f32`); millimetres (pages) or pixels
(continuous) only at output.

## What the renderer reads from the model

- `MeasureDef` (shared): time and key signatures, tempo, barlines, endings,
  markers, navigation.
- `Track::staves` → `StaffDef { clef, display }`; `MeasureData::clef` for
  clef changes; `MeasureData::voices` → `Beat` → `Note`. `Note` holds both
  pitch and `(string, fret)`, so the score and the tab come from the same
  notes.
- `ScoreDefaults`: `page_layout` and `scaling` (phase 3), later
  `music_font`, `lyric_font`.
- `LayoutFile` hints (`LoadedScore::layout`): `SystemBreak`, `PageBreak`
  (phase 3), later `StaffSpacing`, `HideStaff`.
- `Beat::beams` (level-1 marks, across barlines too) and
  `Beat::tuplet_marks` (phase 4).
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
- Fixed 2026-12-24: slurs, hairpins and octave shifts were in the model
  but the MusicXML and GP6–7 imports left them empty. GPIF `<Legato>`,
  `<Hairpin>` and `<Ottavia>` (on beats) and MusicXML `<slur>`,
  `<wedge>`, `<octave-shift>`, `<dynamics>` and `<wavy-line>` are now read
  and written back. A GP octave mark stays a beat flag, as in GP5.
- The tremolo-bar vibrato of GP6–7 (`VibratoWTremBar`) loses its strength,
  and a wide note vibrato is read as a plain one.
- Fixed 2026-12-24: the GP6–7 import lost what decision 44 lists, and
  MusicXML lyrics were not tied to their beats, `<glissando>`/`<slide>`
  were read only next to a `<technical>`, and joined notes were marked on
  both ends.
- GP6–7 imports number the strings from the lowest, the others from the
  highest. `prepare` finds out which from the notes' pitches; tabs of
  GP6–7 files were upside down before phase 6.
- Not imported: MusicXML `<harmony>`, `<words>` and `<metronome>`; GP6–7
  left-hand tapping. Tremolos between two notes (MusicXML) are drawn as
  one on each. MusicXML files with several `<bend>` or `<fingering>` on a
  note (`musicxml4/bends.xml`, `32a-Notations.xml`) don't load.
- MusicXML after-graces are attached by the import to the next beat, so
  they are drawn before it.
- Fixed 2026-12-22: the MusicXML import lost the page size (a flattened
  optional struct that quick-xml left empty); `<page-width>` and
  `<page-height>` now reach `PageLayout`. Its values are tenths (as the
  `Scaling` doc says), despite the `_mm` field names: the renderer
  converts them with the file's scaling, and ignores a page it can't
  convert.
- Not used yet: the GP3–5 page setup (`gp.page.*` misc), GP5
  `MeasureData::gp_line_break`, MusicXML `<print new-system/new-page>`
  (dropped by the import), GP6–7 `ScoreSystemsLayout` (not imported).
  Later, as layout-file hints and a file page (decision 26).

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
3. **Spacing and breaking** — done 2026-12-22: spacing by duration across
   all shown tracks, greedy system breaking, justification, page and
   continuous layouts, layout-file break hints (decisions 22–30).
   - `RenderOptions`: `tracks`, `bars_per_system: Option<u16>`, `layout`
     (`Pages` / `Continuous { width }`), `page` (`PageSize`: `A4`,
     `LETTER`, any size, Guitar Pro margins), `staff_space_mm`.
     `render_svg` returns one SVG per page; `Scene` has `pages` (each a
     range of its flat `systems`) and `millimetres_per_space`.
   - Breaking: each bar is measured twice (opening a system, with the
     clef, key and time before it and tied tab notes in parentheses; and
     inside one); a system takes bars while they fit the line, and a hint
     starts a new one. Optimal breaking later.
   - Justification by springs: each beat column has a fixed part (content
     left of the beat), a duration space (stretched) and a minimum (its
     content right of the beat); a bar with no beats is one column of the
     narrowest bar width. One stretch factor per system, found by
     bisection; the system is then laid out again with it. A system wider
     than the line (one huge bar) is left as is.
   - Several tracks: a bar's prefix (clef changes, key, time) takes the
     widest of each sign across tracks; every track's beats go in the
     shared onset columns; a track without notes in a bar shows its
     whole-bar rest or repeat sign across the shared width. Tracks are
     stacked at least 6 spaces apart (bottom line to top line) and 1.5
     clear of the items above; systems with several tracks at least 8.
   - Pages: systems from the top margin, a new page when the next one
     would pass the bottom margin, or at a page break.
   - Entry points: `score_tool render-svg … [--track-index 0,2|all]
     [--layout pages|continuous] [--width PX] [--page a4|letter|WxH]
     [--staff-space MM] [--bars-per-line N] [--system-break 5,9]
     [--page-break 17] [--layout-file F] [--write-layout F]` (bars from 1;
     pages as `name-1.svg`…); WASM `RenderSettings` `setTracks`,
     `setLayout`, `setWidth`, `setPageSize`, `setStaffSpaceMm`,
     `setSystemBreaks`, `setPageBreaks` (bars from 0), `setLayoutFile`,
     `layoutFileBytes`; `renderSvgWith` returns an array of SVGs.
   - Not yet: optimal (total-fit) breaking, vertical justification,
     squeezing a system narrower than its natural width, track names and
     page headers (text: open decision 5), a format's own breaks (decision
     26).
4. **Beams, tuplets, several voices** — done 2026-12-22 (decisions
   31–34; the basics are in phase 1).
   - Beams across a barline: a voice's first beat continuing (or ending)
     a beam none began in its bar, or its last beat beginning (or
     continuing) one none ended, goes on in the next or previous bar
     when that bar's voice of the same id agrees; else each bar keeps its
     own (a lone eighth gets its flag). Both bars' notes decide the stem
     direction. The bars leave their pieces' stems; once every system is
     laid out they are joined in score order and drawn.
   - Nested tuplets: grouped from the marks (start to stop of the same
     level, nested by the order they open; one left open ends with the
     bar); each widens its beats' extents so the one holding it goes
     further out. On the tab's rhythm too.
   - Voices: see decision 34. Crossing voices (a third voice below the
     second) make a wide column, as in the file `multivoices.gp`.
   - Fixture: `test/beams-across-barlines.xml` (handmade: no test file
     had a beam across a barline).
   - Not yet: beams across barlines on the tab's rhythm (each bar keeps
     its part), a tuplet across a barline, a tuplet number clear of a
     beam across a barline, MusicXML tuplet placement (above/below) and
     `show-type`, cross-staff beams.
5. **Spanners** — done 2026-12-24 (decisions 35–38): slurs, octave lines,
   hairpins, dynamics, volta brackets, let ring, palm mute, vibrato and
   trill lines, across bars, systems and pages.
   - `guitarpro`: `model::optimized::spans` pairs starts and ends
     (`slur_spans`, `hairpin_spans`, `octave_spans`).
   - `prepare/spanners.rs`: what each covers in the drawn bars. Notes under
     an octave line are written that much lower (or higher) before their
     accidentals are decided. Lines are runs of marked beats in a voice; a
     rest ends one.
   - `layout/spanners.rs`: once every system is laid out, each spanner is
     cut at the system breaks, then placed clear of a skyline per staff.
     From the staff outward: slurs, trills (vibrato, P.M., let ring on the
     tab), octave lines, volta brackets; below, slurs, 8vb, then dynamics
     and hairpins. Marks closer than 1.5 spaces share their height.
   - Slurs: the voice's side with several voices, else above unless every
     stem is up; above the numbers on the tab. Raised over what they
     cover. One never ended is a stub.
   - Repeats: a tie or slur from one volta ending into another is a stub
     on each side, and a note tied into a later ending gets an incoming
     one.
   - Two neighbouring beats' dynamics widen their columns; nothing else
     here changes the spacing.
   - After a system break: "8va" again, "(let ring)" in parentheses, no
     second "tr" or volta number; a hairpin goes on opening.
   - Not yet: slurs from or to grace notes (drawn from their beat), a tie
     or slur back over a repeat barline, `placement` and `bezier` hints,
     niente hairpins.
6. **Guitar notation** — done 2026-12-24 (decisions 39–44): bends and
   whammy bar, slides, hammer-ons and pull-offs, harmonics, dead and ghost
   notes, grace notes on the tab, tremolo picking, strums and arpeggios,
   tap, slap, pop, pick strokes, rasgueado, fade-in, articulations,
   fermatas, fingerings, chord names and diagrams, lyrics, tempo marks,
   sections, jumps and beat texts.
   - `prepare/guitar.rs`: what each beat and note is played with, the
     links between notes, chord names and diagrams. `prepare/texts.rs`:
     tempos, sections, jumps and verses.
   - `layout/strokes.rs`: arrows, bend curves, waves.
     `layout/spanners/guitar.rs` and `texts.rs` place everything on the
     skyline of phase 5.
   - Bends, slides, rolls and grace notes take room in their column;
     chords, dynamics, harmonics and syllables push neighbouring columns
     apart when they would touch.
   - Barres go over the strings pressed at their fret, whatever the file
     says.
7. **Web** (done): the WASM binding in the frontend, instead of alphaTab's
   drawing behind a setting: playback cursor and scrolling, click to seek,
   bar selection and loops, jumps, repeats, form and fingering overlays,
   score themes, SVG download.
   - `drawing.rs`: `draw_score` → `ScoreDrawing`, laid out once, its
     systems' SVGs written when asked for, the glyphs in one shared SVG,
     and `places` (systems, staves, bars, beat columns, notes, in pixels).
     WASM: `Score` (read once) and `Drawing`.
   - `web_server/frontend/src/renderer/`: `scoreRenderer.ts` (an alphaTab
     `IScoreRenderer`), `bounds.ts` and `places.ts` (alphaTab's lookup
     from our places, beats by tick), `engine.ts` (the switch),
     `module.ts` (the lazy module), `pkg/` (generated).
   - Notes alphaTab has and our drawing hasn't are counted: the page says
     so. `guitarpro` used to
     misread six files of `test/` (GP3 chords, GP 5.00 tempo changes, GP6
     keyboards and drums): fixed, and a frontend test checks that every note
     alphaTab has in these files is drawn.
   - Not drawn yet, alphaTab does: bar numbers, title and credits, track
     names, tuning, the chord diagrams' list on top, paler later voices.
     Print, image export and chord editing are alphaTab's.
8. **Exports** — done 2026-12-27 (decisions 49–54): PDF (`svg2pdf`), Typst,
   LaTeX and LilyPond.
   - Entry points: `renderer::export` (feature `export`);
     `guitarpro::convert::lilypond::score_to_lilypond(&score, &tracks)`;
     `score_tool export-pdf | export-typst | export-latex |
     export-lilypond`; `GET /api/score/:id/download?format=pdf|ly
     [&tracks=2,0]` (the web page sends the tracks shown, in their order).
   - LilyPond: `\version "2.24.0"`, tried on 2.26 only. Repeats are drawn
     as the file has them (`Score.repeatCommands`), so LilyPond's own MIDI
     doesn't replay them. Bends, whammy bar and vibrato are words; bar
     repeats are written out; slides into or out of a note and chord
     diagrams are left out; drums outside General MIDI are snares.
   - The files hold the saved score: the web page's transposition and other
     view-only changes aren't in them.
   - Not done: drums drawn as drums by our renderer (still pitched notes,
     so in PDF, Typst and LaTeX too); MusicXML input in the CLI.
   - Audit: `svg2pdf` brings `rustybuzz` and `ttf-parser`, both flagged
     unmaintained (no vulnerability). No release of it avoids them yet, so
     `deny.toml` ignores the two notices.


- Snapshot SVGs for small handmade scores, one feature each.
- Render every file in `test/` (every track, on A4 pages): no panic, no
  NaN, every system of several bars inside the margins, every page's
  systems above its bottom.
- Spanner unit tests: tie across a bar, a system, a page; open tie; slur
  `EndStart`; tie into a volta.
- `tests/groups.rs`: beams across a barline and a system break, nested
  tuplets and their display, three and four voices.
- `tests/spanners.rs`: every phase 5 mark, across bars and system breaks.
- `tests/guitar.rs`: every phase 6 mark, its options, and the same tab from
  GP5, GP6 and GP7 files.
- `tests/heading.rs` and `tests/export.rs`: the page heading and its
  options, PDF, Typst and LaTeX.
- `guitarpro/src/tests/lilypond.rs`: each mark, and every test file written
  and checked for structure. LilyPond itself isn't run by the tests; on
  2026-12-27 version 2.26 engraved the 244 Guitar Pro and MuseScore files and
  154 of the 155 MusicXML ones (the last needs a Chinese/Japanese font it
  couldn't embed).
- Visual checks with the headless Firefox harness (SVG → screenshot).
- Benchmark: time to render the largest test files, page and continuous.

## WASM notes

- `wasm32-unknown-unknown` is now listed in `rust-toolchain.toml`, so the
  Nix dev shell has it (re-enter `nix develop` once). `just renderer-wasm`
  builds the module; it runs in `ci-all`, `ci-local`, Woodpecker and the
  GitHub/Forgejo workflow.
- `guitarpro` passes `cargo check --target wasm32-unknown-unknown`
  (2026-12-18).
- The plain release module is about 4.8 MB with the file readers (2.2 MB
  before them), of which Bravura is 889 KB and its metadata 533 KB. The web
  one (`just renderer-web`: optimised for size, then `wasm-opt -Oz`) is
  3.8 MB, 1.5 MB gzipped. Later: a font cut down to the glyphs used.
- `just renderer-web` needs `wasm-bindgen` at the crate's exact version:
  `nix/wasm-bindgen-cli.nix` pins it, change both together. Run it after a
  change to `guitarpro/`, `renderer/` or `renderer_wasm/`, then
  `just frontend-build`; nothing checks that the committed module is fresh.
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
4. ~~Continuous layout~~: settled, both: wrapped to a width, or one line
   (decision 22).
5. ~~Text~~: settled, SVG `<text>` with estimated widths (decisions 19 and
   38). The PDF embeds its fonts
   (decision 49).
6. ~~Rhythm on tab~~: settled, a render option, `Auto` by default
   (decision 16).
7. ~~Snapshot tests~~: settled, `insta` (decision 10).
8. ~~Tied notes on tab~~: settled, hidden, in parentheses at a system
   start (decision 17).
9. ~~WASM input~~: settled, file bytes (decision 11).
10. ~~Crate names~~: settled, `renderer` / `renderer_wasm` (decision 8).
11. ~~Page size default~~: settled, A4 (decision 23).
