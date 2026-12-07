# Web Server Roadmap

A browser-based score viewer and analysis tool built on **axum** (Rust backend) and
**alphaTab** (JavaScript score renderer). The server runs locally; the user opens
`http://localhost:<PORT>` in any browser. No Electron, no WebView wrapper — the
`web_server` crate is a self-contained binary that serves static assets and a REST API.

---

## Architecture Overview

```
┌────────────────────────────────────────────────────────┐
│  Browser                                               │
│  ┌──────────────────┐   ┌──────────────────────────┐  │
│  │  alphaTab render │   │  Analysis UI panels      │  │
│  │  (SVG/Canvas)    │   │  repeats / form / finger │  │
│  └────────┬─────────┘   └────────────┬─────────────┘  │
│           │  fetch / SSE             │                 │
└───────────┼──────────────────────────┼─────────────────┘
            │  HTTP (localhost)        │
┌───────────┼──────────────────────────┼─────────────────┐
│  axum     │                          │                  │
│  ┌────────▼──────────────────────────▼──────────────┐  │
│  │  REST API  /api/*                                 │  │
│  └───────────────────────┬───────────────────────────┘  │
│                          │                              │
│  ┌───────────────────────▼───────────────────────────┐  │
│  │  guitarpro crate  (parse + convert + analysis)    │  │
│  └───────────────────────────────────────────────────┘  │
│  ┌───────────────────────────────────────────────────┐  │
│  │  Static assets  (HTML / JS / CSS — embedded via   │  │
│  │  rust-embed or served from a dist/ folder)        │  │
│  └───────────────────────────────────────────────────┘  │
└──────────────────────────────────────────────────────────┘
```

alphaTab loads the raw GP file bytes directly in the browser (no server-side
conversion needed for rendering). The Rust backend is only called for analysis
results that alphaTab does not provide: repeat expansion, form clustering,
fingering suggestions, etc.

---

## Part 1 — Project Bootstrap ✅

### 1.1 axum server skeleton

- Add `axum`, `tokio` (full), `tower-http` (ServeDir / ServeFile, CORS,
  compression) to `web_server/Cargo.toml`
- `main.rs`: parse `--port` (default 3000) and `--open` flags with `argh`
- Bind `TcpListener`, start axum router
- If `--open` passed, call `open::that("http://localhost:{port}")` after bind
- Graceful shutdown on Ctrl-C (`tokio::signal`)

### 1.2 Static asset serving

- Create `web_server/frontend/` directory for HTML / JS / CSS sources
- Serve `frontend/dist/` via `tower_http::services::ServeDir` at `/`
- Fallback: serve `index.html` for all unmatched GET routes (SPA routing)
- Embed assets at compile time with `rust-embed` for single-binary deployment
  (feature-flagged so dev mode can use live files from disk)

### 1.3 Frontend toolchain

- `package.json` in `web_server/frontend/` with `vite` as bundler
- Install `@coderline/alphatab` via npm
- Minimal `index.html` + `main.ts` that instantiates `AlphaTabApi` on a
  `<div id="alphatab">` element
- `vite build` outputs to `frontend/dist/`; add a `just frontend-build` recipe
- Hot-reload in dev: `vite dev` proxies `/api/*` to axum

---

## Part 2 — File Loading ✅

> **Related:** `.mscz` (MuseScore) uploads / downloads are covered in
> [`Roadmap-mscz.md`](./Roadmap-mscz.md) Part 4. The endpoints listed
> below accept both Guitar Pro and MSCZ inputs — the extension whitelist
> in `state::SUPPORTED_EXTENSIONS` was widened to include `mscz`.

### 2.1 Score session store

- `AppState`: `Arc<Mutex<HashMap<Uuid, LoadedFile>>>` shared across handlers
- `LoadedFile`: raw bytes + parsed `Song` + derived `LoadedScore` + file name
- Sessions expire after 1 hour of inactivity (background `tokio::time` sweep)

### 2.2 Upload endpoint

- `POST /api/score/upload` — multipart form, accepts `.gp3/.gp4/.gp5/.gp/.gpx`
- Returns `{ id: uuid, name: string, track_count: u8, measure_count: u16 }`
- Validate extension and file size (≤ 16 MB, reuse CLI constant)
- Return structured JSON errors with HTTP 400 on parse failure

### 2.3 Local file open

- `POST /api/score/open` — JSON body `{ path: string }` for server-side file
  paths (useful when the server runs on the same machine)
- Restricted to paths under a configurable `--root` directory (default: `$HOME`)

### 2.4 Raw bytes endpoint

- `GET /api/score/:id/raw` — returns raw GP bytes with correct `Content-Type`
- alphaTab fetches this URL directly via `ScoreLoader.loadScoreAsync` using
  `settings.file` = `/api/score/:id/raw`

### 2.5 Score metadata endpoint

- `GET /api/score/:id/info` — title, artist, album, tempo, time signature,
  track list `[{ index, name, string_count, tuning }]`

---

## Part 3 — Score Rendering with alphaTab ✅

### 3.1 Renderer bootstrap

- Initialise `AlphaTabApi` with `{ file: "/api/score/{id}/raw" }` on page load
- Settings: `player.enablePlayer = false` initially (playback is Part 4)
- `api.scoreLoaded` event → populate track selector, update page title

### 3.2 Track selector

- Sidebar list of tracks with checkboxes; reflects `api.tracks`
- "All tracks" / "Current track only" toggle
- Clicking a track calls `api.renderTracks([track])`

### 3.3 Rendering mode toggle

- Toolbar buttons: **Notation**, **Tab**, **Notation + Tab**
- Maps to `api.settings.display.layoutMode` and `staveProfile`
- Persisted in `localStorage`

### 3.4 Zoom and layout

- Zoom slider → `api.settings.display.scale`
- Layout toggle: **Page** (vertical scroll) vs **Horizontal** (single line)
- Print view: hide toolbar, trigger `window.print()`
- Print (⋯ › Print) uses alphaTab's `api.print()`: a popup renders the shown
  tracks again at A4 width (portrait for Page, landscape for Horizontal), every
  system (no lazy loading), at 80 %, black on white whatever the score theme,
  then opens the print dialog (a blocked popup says so). The page's own print
  (Ctrl+P) flows over several sheets (print.css undoes the fixed-height,
  `overflow: hidden` layout) but keeps the screen layout's width
- Transpose (score bar: − Key ±N +, the value resets): view only, −12…+12
  semitones on every pitched track, sound included, drums never. Applied to
  the loaded alphaTab model (from the file's pitches, kept per staff): a
  stringed track keeps its tab shapes — capo + N, else no capo and the strings
  tuned down by the rest (alphaTab's own `transpositionPitches` would shift
  the frets, negative going down) — other staves move `transpositionPitch`;
  bar key signatures move around the circle of fifths. Re-rendered, MIDI made
  again (`loadMidiForScore`), instrument redrawn; a hint beside says how to
  play the shapes ("Capo 2", "Tune down 2") for the first shown tab track.
  Each tab keeps its own (`view.transpose`, restored after a reload; a fresh
  open is as written); print follows. Chord names and diagrams stay the
  shapes'
- Overlays › Chords (Off / Names / Diagrams, remembered): the chords each
  pitched track's notes make (`src/chords.ts`, the library's
  `analysis::chords` templates), struck together or as an arpeggio. Windows
  are adaptive — the whole bar when its halves don't name another chord,
  else halves, beats (dotted quarters in compound time), then single onsets;
  a chord equal to the one before is named once. A tie prefers the root in
  the bass, then the template order and the root's height above the bass
  (the same reading in every key); a power chord needs two notes struck
  together, a fifthless 7th all of them (a passing bass note under C5 isn't
  "Am7"). Put on the loaded model as alphaTab chords (names above the
  staff; diagrams of the shape played "in score" for tab tracks); the file's
  own chord symbols are hidden meanwhile and come back with Off. Names are
  the sounding chords (a transposition renames them), slash bass from the
  track's lowest note. A track without tab in Diagrams mode shows its names
  with a diagram's height of space (alphaTab's in-score setting is global)

### 3.5 Measure numbers and cursor

- Enable `api.settings.display.showMeasureNumbers`
- Highlight active measure on click: listen to `api.playedBeatChanged` /
  `api.beatMouseDown` → scroll to measure, update status bar

---

## Part 4 — Playback ✅

### 4.1 SoundFont loading

Good GM SoundFonts are too large to commit or embed (MuseScore's
`FluidR3Mono_GM.sf3` ≈ 24 MB, `MS Basic.sf3` ≈ 51 MB), so the server serves one
from disk and the frontend falls back to alphaTab's bundled `sonivox.sf3`
(~1 MB, copied to `dist/assets/soundfont/` by the alphaTab vite plugin).

- SoundFont resolution (`web_server/src/soundfont.rs`):
  `--soundfont <path>` > `soundfont = "<path>"` in `score_server.toml`
  (relative to the config file) > first `.sf2`/`.sf3` in
  `$XDG_DATA_HOME/guitar-io/soundfonts/` (default
  `~/.local/share/guitar-io/soundfonts/`, `MS Basic.sf3` preferred over
  `FluidR3Mono_GM.sf3`). An explicit path that is missing or has the wrong
  extension is a startup error.
- `just soundfont` downloads `FluidR3Mono_GM.sf3` (or
  `just soundfont "MS Basic.sf3"`) from MuseScore (MIT) into that directory
- `GET /api/soundfont/info` → `{ available, name, size_bytes, url }`
- `GET /api/soundfont` → file via `ServeFile` (Range, `Last-Modified`,
  `Cache-Control: public, max-age=86400`); sent with
  `Content-Encoding: identity` so `CompressionLayer` keeps `Content-Length`
  (needed for progress) and skips gzipping an already-compressed `.sf3`
- `settings.player.playerMode = EnabledAutomatic` (replaces deprecated
  `enablePlayer`); SoundFont priority in the browser: Settings URL override >
  server SoundFont > bundled Sonivox. A failed override/server font falls
  back to the bundled one with an error toast.
- Loading progress via `api.soundFontLoad` → toolbar pill (progress bar +
  percentage, then `♪ <name>`); Play stays disabled until
  `api.soundFontLoaded` (unless the score has its own backing track)
- Settings → _SoundFont URL override_ is now applied live (was stored but
  ignored); empty = automatic

### 4.2 Transport controls

- Play / Pause toggle → `api.playPause()` (button + `Space`); label follows
  `api.playerStateChanged`
- Stop → `api.stop()` (■ button + `Escape`), rewinds to the start
- Current position display (bar : beat) from `api.playedBeatChanged`
  while playing; on stop / click-to-seek (no `playedBeatChanged`) the beat is
  looked up from `playerPositionChanged.currentTick` via
  `api.tickCache.findBeat`. Beats are metric (quarters in 4/4, eighths in
  6/8); bar numbers are written bars, so repeats replay them. The section
  navigator follows playback.
- Elapsed / total time (`0:12 / 3:45`) from `api.playerPositionChanged`
- Playback cursor: a vertical bar glides along what is played over a tint of
  its bar (colors per score theme, `src/theme.ts`); the score scrolls in its
  container when the bar leaves the view (`scrollMode: OffScreen`)
- Play / Stop disabled until the score is loaded and the SoundFont is
  ready (or the score has a backing track)
- Pure logic in `frontend/src/transport.ts`, unit-tested with vitest
  (`just frontend-test`)

### 4.3 Tempo and loop

- Tempo multiplier slider (20 % – 200 %, 5 % steps) → `api.playbackSpeed`;
  shows the effective tempo (`♩ = 90` from `score.tempo` × speed);
  `,` / `.` step it, double-click resets to 100 %. Kept across score loads,
  not persisted.
- Loop selection: **Set loop** (or `Shift+L`) then click the first and
  last bar (either order; Esc cancels). The whole-bar range is computed with
  `tickCache.getMasterBarStart` + `MasterBar.calculateDuration()` (minus
  alphaTab's 50-tick margin) and set via `api.playbackRange`, which also
  highlights it; `api.isLooping` is enabled. Applied on `beatMouseUp`
  because alphaTab's own click handling clears the range on mouse-up.
  alphaTab's native drag selection works too. The toolbar shows the range
  (`Bars 5–8`, from `playbackRangeChanged`) with a ✕ to clear it.
  **Loop** (`l`) toggles `api.isLooping` (whole song when no range).
  The range is cleared when another score is opened.
- Count-in toggle → `api.countInVolume` (0 / 1), persisted in
  `localStorage`
- Pure logic in `frontend/src/practice.ts`, unit-tested with vitest

### 4.4 Metronome

- Metronome toggle → `api.metronomeVolume` (0 / 1), toolbar button next
  to Count-in + `m` shortcut; persisted in `localStorage`. Works in
  synthesizer and backing-track modes (both players share the synth's
  metronome channel).
- Count-in and metronome preferences go through `loadFlag` / `saveFlag`
  (`frontend/src/practice.ts`), which tolerate missing or throwing storage;
  unit-tested with vitest

---

## Part 5 — Analysis Overlays

All analysis is fetched from the axum backend (computed by the `guitarpro` crate)
and rendered as visual overlays on top of alphaTab output.

### 5.1 Repeat structure ✅

- `GET /api/score/:id/analysis/repeats` — returns the same JSON as
  `score_tool repeats --json`: written/sounding bar counts, repeat blocks
  `[{ open, close, total_plays, voltas }]`, play sequence
- Overlay: colour repeat-open bars with a left bracket, repeat-close bars
  with a right bracket; label with × N
- Expand button: show sounding bar sequence as a numbered list below the score

### 5.2 Form sections ✅

- `GET /api/score/:id/analysis/form?track=<name>&threshold=0.75` — returns
  section list `[{ start, end, label }]` (A / B / C / A' …)
- Overlay: colour-band each section across all tracks with a translucent fill
  and a label badge above the first measure
- Legend strip at the top of the score showing the full form sequence

### 5.3 Fingering annotations ✅

- `GET /api/score/:id/analysis/fingering?track=<name>` — returns per-measure
  finger assignments `[{ measure, string, fret, finger, role, position_shift }]`
- Overlay: render finger numbers (1–4) below each fret digit in the tab staff
  using alphaTab's `CustomScoreRenderer` hook or a transparent SVG layer aligned
  to measure bounding boxes
- Colour-code: index=blue, middle=green, ring=orange, pinky=red; barre = filled

### 5.4 Simile marks ✅

- Surface simile-mark measures from the repeats endpoint
- Overlay: show a "%" or "𝄎" glyph above the affected measure in the UI,
  with a tooltip showing the source measure range

---

## Part 6 — Navigation and Search

### 6.1 Jump to measure ✅

- Input field: enter a measure number → `api.tickPosition =
  api.score.masterBars[n].start`
- Keyboard shortcut `g` opens the jump dialog (like vim `G`)

### 6.2 Section navigation ✅

- Once form analysis is loaded, a dropdown/breadcrumb shows current section
  label (A, B, …)
- Prev / Next section buttons jump to the start of the previous/next section

### 6.3 Marker search ✅

- `GET /api/score/:id/info` includes `markers: [{ measure, title }]`
- Search box filters markers; clicking a result jumps to that measure

---

## Part 7 — File Browser and Duplicate Detection ✅

### 7.1 Local directory listing ✅

- `GET /api/files?path=<dir>` — lists `.gp*` files under `--root`, returns
  `{ current, entries: [{ name, path, size, modified, is_dir }] }`
- Simple tree-view sidebar in the UI; click a file to open it

### 7.2 Duplicate scan ✅

- `POST /api/duplicates` — JSON body `{ dir: string, threshold: f64,
  recursive: bool }`; runs `command_duplicates` logic server-side
- Streams results via SSE (`text/event-stream`) so large directories show
  progress incrementally
- UI: grouped result cards showing duplicate sets with similarity scores;
  click any file to load it

---

## Part 8 — Track Extraction and Export ✅

### 8.1 Track extraction ✅

- `POST /api/score/:id/extract` — JSON body `{ tracks: [usize], invert: bool,
  format: "gp5" | "gpx" }`
- Returns the extracted score as a binary download

### 8.2 Format conversion download ✅

- `GET /api/score/:id/download?format=gp5` — re-encodes the loaded score and
  streams it as a file download

### 8.3 Analysis JSON export ✅

- Download buttons in each analysis panel export the current JSON payload
  (repeats, form, fingering) as `.json`

### 8.4 SVG export ✅

- [x] alphaTab exposes `api.renderer` events with SVG strings per page/line
- [x] Capture them and offer a "Save as SVG" download (whole score, merged)
- [ ] Alternative: `GET /api/score/:id/svg?measures=1-8&track=<name>` — server-side
      SVG generation via LilyPond or a headless renderer (future / optional)

---

## Part 9 — Polish and Infrastructure

### 9.1 Error handling and feedback ✅

- Toast notification system (top-right corner) for API errors and successes
- Loading spinners during file parse and analysis fetch
- Structured error responses `{ error: string, detail: string }` from all
  endpoints

### 9.2 Settings panel ✅

- Configurable defaults: default rendering mode, zoom level, SoundFont path
- Themes: UI (dark, light) and score (white, light gray, warm paper, dark), dark
  by default; game mode stays dark and the score always prints black on white.
  UI colors are the variables of `styles/theme.css`, the score's are in
  `src/theme.ts`
- Persisted in `localStorage`
- Server-side: `--root`, `--port`, `--no-open`, `--soundfont` flags; optionally
  read from a `score_server.toml` config file

### 9.3 Keyboard shortcuts reference ✅

| Key       | Action                                      |
| --------- | ------------------------------------------- |
| `Space`   | Play / Pause                                |
| `Escape`  | Stop / dismiss dialog                       |
| `g`       | Jump to measure                             |
| `[` / `]` | Previous / Next section                     |
| `+` / `-` | Zoom in / out                               |
| `t`       | Cycle rendering mode (N+T / Notation / Tab) |
| `f`       | Toggle fingering overlay                    |
| `r`       | Toggle repeats overlay                      |
| `?`       | Show shortcut help modal                    |

### 9.4 Build and distribution ✅

- [x] `just build-web` recipe: `vite build` then `cargo build -p web_server --release`
- [x] `rust-embed` feature gate: `--features embed` bundles `frontend/dist/` into
      the binary; otherwise reads from disk (dev mode)
- [x] Single binary: `score_server song.gp5` opens the file directly on launch
- [ ] Optional: `cargo-bundle` or `cargo-deb` packaging
- [x] Windows build: default folders through
      [`src/app_dirs.rs`](../web_server/src/app_dirs.rs) (`etcetera`): XDG on
      Linux / macOS (unchanged), `%APPDATA%\guitar-io` (config, SoundFonts,
      favorites) and `%LOCALAPPDATA%\guitar-io` (index) on Windows; checked with
      `cargo check --target x86_64-pc-windows-gnu`
- [ ] Windows paths in the frontend: it splits paths on `/` (breadcrumbs,
      file names in the duplicate scan, search, favorites and recent rows), so
      `C:\…` paths show whole; canonical paths also start with `\\?\`, which
      should be hidden

---

## Part 10 — Track Overview and Library Index

Make it obvious what each track contains before you read it, carry lyrics over to
the track you actually play, and search a whole score collection by metadata.
10.1 is computed per score; 10.3 reuses it per file, so build them in order.

### 10.1 Track content indicators ✅

Goal: see at a glance which tracks have lyrics or chords, and how much of the
song a track actually plays (a lead track may hold just a few bars of solo).

**Core prerequisites** (`guitarpro` crate) — the GPIF (GP6 `.gpx` / GP7 `.gp`)
import was missing what the indicators need:

- [x] GP7 tuning: read from the staff `<Properties>` (tracks kept the default
      6-string tuning, so GP7 note pitches were wrong too)
- [x] Capo: `<Property name="CapoFret">` read into `Track.offset` and written
      back; carried to the optimized `InstrumentKind::Stringed.capo`
- [x] Chord diagrams: each track's `DiagramCollection` kept verbatim
      ([`model/gpif_chord.rs`](../guitarpro/src/model/gpif_chord.rs), unused items
      too) and beats' `<Chord>id</Chord>` read as legacy chords; GP3–5 chords get
      synthesized items on a GPIF export
- [x] Lyrics: GPIF per-track `<Lyrics>` and beat syllables read and written;
      the song-level `Lyrics` is a copy of the first lyric track (for GP3–5
      export). Both GPIF and GP3–5 lyrics map to the optimized model's
      `LyricLine`s ([`convert/gp_lyrics.rs`](../guitarpro/src/convert/gp_lyrics.rs)):
      `Beat.lyrics: Vec<LyricAnchor>` and `LyricLine.{number, raw_text, start}`,
      score format version 4 (format 3 and older JSON saves still load)

**Backend** — `TrackInfo` in `GET /api/score/:id/info`
([`api/score.rs`](../web_server/src/api/score.rs),
[`api/track_info.rs`](../web_server/src/api/track_info.rs)), computed from the
session's `LoadedScore`; no new endpoint.

- [x] `has_lyrics: Option<bool>` — a lyric line anchored to the track has text
      or a syllable; `null` for `.mscz` (MuseScore lyrics aren't imported yet)
- [x] `has_chords: Option<bool>` — a beat has a chord symbol or a GP chord
      diagram
- [x] `filled_measures: u16` and `fill_ratio: f32` — a measure is _filled_
      when the track sounds in it: a note that isn't a rest (a tied-over note
      counts) or a `%` measure repeat; rests and GP empty filler beats don't
- [x] `occupancy: Vec<[u16; 2]>` — filled measure ranges (inclusive, 1-based),
      e.g. `[[1, 32], [57, 64]]`
- [x] `is_percussion`, `has_tab` (stringed), `capo: u8`, `tuning_name`
      (Standard 6/7-string and 4/5-string bass, Drop D, Eb Standard, D Standard,
      Drop C, DADGAD, Open G/D/E; else `null`)
- [x] `tuning` now always lowest string first, as documented (GP3–5/GP7
      imports list it highest first)
- [x] Unit tests: rest / filler / tie-only / `%` measures, occupancy ranges,
      solo-only track, GP5 `track_choice` lyrics, GP7 per-track lyrics, chords,
      tunings, capo, MSCZ `null`

**Frontend** ([`src/tracks.ts`](../web_server/frontend/src/tracks.ts), vitest)

- [x] Icons beside each track name in the sidebar (3.2): 🎤 lyrics, 🎸 chords,
      🎼 tab, ⚙ capo / non-standard tuning, 🥁 drums, each with a tooltip
- [x] Thin occupancy strip under each track name, drawn from `occupancy`, with
      the percentage and bar ranges in the tooltip
- [x] Clicking the strip jumps to the measure under the pointer (reuses 6.1)
- [x] "Hide empty tracks" toggle (`filled_measures == 0`), remembered in
      `localStorage`

### 10.2 Lyrics from another track ✅

Goal: when lyrics live on a vocal track, display them on the guitar track too
(e.g. to practise the guitar part with the words in sync).

The optimized model already has the concept:
`LyricProjection { lyric_line_id, anchor_track, display_track }`
([`model/optimized/global.rs`](../guitarpro/src/model/optimized/global.rs)).
alphaTab, however, renders from its own parse of the raw bytes, so this works on
the **client-side alphaTab model** rather than round-tripping through the
server ([`src/lyrics.ts`](../web_server/frontend/src/lyrics.ts), pure and
vitest-tested; wired in `main.ts`).

- [x] Under each non-drum track in the sidebar, a "🎤 from [none ▾ / track …]"
      select, listing the other tracks with `has_lyrics` (10.1); shown only when
      there is one
- [x] On selection: syllables are read from the source's first staff, voice 1
      (where Guitar Pro keeps lyrics); each goes to the target beat (first staff,
      voice 1) in the same bar with the largest `playbackStart` ≤ the source
      beat's — **rests included**, so the words follow the vocal line even where
      the target doesn't play (one before every target beat goes to the first);
      then `api.render()`
- [x] Rhythm mismatch rules: syllables that land on the same target beat are
      joined (after a split word's hyphen they stay joined, `ex-` + `am` →
      `ex-am`, else separated with a space); source syllables in a bar where the
      target has no beat are dropped and counted. Every verse line is copied and
      merged on its own
- [x] An info toast when syllables were merged or dropped (or none found),
      "Lyrics from Vocals: 3 syllables merged, 1 dropped"; the same summary is the
      select's tooltip
- [x] The target's own lyrics are replaced while projected and kept, so
      "none" restores them exactly; a track used as a source gives its own
      lyrics even while it shows another's
- [x] Remembered per file name in `localStorage` (`lyricsFrom`); `/info` now
      returns the session's `file_name` so the choice survives a reload by `?id=`
- [x] Tab-only mode: alphaTab (1.8.4) registers the lyrics band on the tab
      staff as a _shared_ band; when a staff isn't drawn, its shared bands move to
      the next (or previous) drawn staff of the track. Lyrics therefore show in
      Tab, Notation and Notation + Tab modes, nothing to force
- [ ] Future: apply the projection in exports by writing a `LyricProjection`
      into the `LoadedScore` before `download` / `extract` (8.1, 8.2)

### 10.3 Library index and search ✅

Goal: search a score collection by title, artist, album, track name, tuning or
instrument without re-parsing every file each time.

Backend in [`src/library/`](../web_server/src/library/) (index, walk, records,
storage, runs, search) and [`api/library.rs`](../web_server/src/api/library.rs);
duplicate-scan fingerprints moved to
[`src/fingerprint.rs`](../web_server/src/fingerprint.rs).

**Storage**

- [x] `rusqlite` (bundled, FTS5) database at
      `$XDG_CACHE_HOME/guitar-io/index.db` (`xdg` crate, the app's existing
      `guitar-io` folder); `--index <path>` to override, `--no-index` to disable;
      `index = "path"` / `index = false` in `score_server.toml`. An explicit path
      that can't be opened is a startup error; the default one only turns search
      off with a warning. WAL mode, one connection per use, so searches run during
      an index run
- [x] Tables:
  - `files(id, path UNIQUE, size, mtime, title, artist, album, author, tempo,
    measure_count, format, indexed_at, error)` — `mtime` in nanoseconds
  - `tracks(file_id, idx, name, instrument, family, tuning_name, string_count,
    capo, is_percussion, has_tab, has_lyrics, has_chords, fill_ratio)` — the
    10.1 indicators (capo, is_percussion and has_tab added for the result
    icons). `instrument` is the General MIDI program name ("Distortion
    Guitar"; "Drums" for percussion); `family` a coarse group from the GM
    ranges (Guitar, Bass, Drums, Keys, Strings, Brass, Reed/Pipe, Synth,
    Vocals, Other)
  - `fingerprints(file_id, content_hash, note_hist BLOB, measure_count,
    title_norm, artist_norm)` — everything the duplicate scan compares
  - `files_fts` — FTS5 (`unicode61 remove_diacritics 2`) over title, artist,
    album, author and track names + instruments
  - `meta` — the last run's time
- [x] Schema version in `PRAGMA user_version`; on mismatch, rebuild

**Indexing**

- [x] Walk `--root` skipping hidden entries (like the 7.1 browser) and
      symlinked folders (the 7.2 cycle guard)
- [x] Incremental: skip files whose `(path, size, mtime)` is unchanged; remove
      rows for files under the root that no longer exist. Rows outside the current
      root are kept but never shown (switching `--root` keeps both indexes)
- [x] Parse failures are stored in `files.error`, never abort the run
- [x] Parse in parallel (`rayon`, inside `spawn_blocking`); write in one
      transaction per 32 files
- [x] **No automatic indexing**, whatever the root (it defaults to all of
      `$HOME`): only "Re-index" / `POST /api/index/rebuild` and the duplicate scan
      fill the index
- [x] `POST /api/index/rebuild` (body `{ full: bool }`) — progress streamed via
      SSE (`progress`, then `done { files, failed, indexed, removed }` or
      `error`), sharing the 7.2 SSE helper; **409** while a run is going
- [x] `GET /api/index/status` — `{ enabled, files, failed, last_run, running,
  progress }`

**Search**

- [x] `GET /api/search?q=&artist=&album=&tuning=&family=&has_lyrics=&limit=&offset=`
      — `q` goes to FTS5 (every word a quoted prefix term, all required, so
      operators and stray quotes are plain text), the other parameters are exact
      filters (`family` is the instrument filter); readable files under the root
      only; ranked by `bm25` with text, else by artist / album / title; returns
      `{ total, results: [{ path, title, artist, album, format, measure_count,
  tracks: [...], snippet }] }`, matches in `snippet` between STX and ETX
- [x] `GET /api/search/facets` — distinct tunings and instrument families
      with file counts (artists and albums: suggested, below)
- [x] Several tunings: `tuning=` takes names one per line (a track in any of
      them); the Tuning filter is a dropdown checklist, remembered in local
      storage (`searchTunings`; a remembered tuning the library no longer has
      stays listed, count 0, to be unchecked). Tempo: `tempo_min=` /
      `tempo_max=` (BPM, the file's starting tempo; an unknown tempo, 0, is
      left out once either is set); `facets.tempo` gives the library's
      `{ min, max }` for two sliders whose ends mean no bound (not remembered)
- [x] "Can I play it on mine": `strings=N` — a track on at most N
      neighbouring strings, counting those its notes use (a 7-string part never
      on its low B fits a 6-string; a 5-string bass part without it a
      4-string); a note's string is told by its pitch minus its fret against
      the tuning, as string numbers count from either end by format; a note
      on no string of the tuning counts all of them. `range_low=` /
      `range_high=` (MIDI, 60 = C4) — a track whose lowest and highest notes
      (grace notes too) fit, as written or, with `octave_shift=true`, moved by
      whole octaves. `family`, `tuning`, `strings` and the range hold for one
      same track (before, Guitar + Drop D could match a file whose Drop D
      track was the bass). Tracks gain `strings_used`, `pitch_low`,
      `pitch_high` (schema v4: a re-index is needed); the hit tooltip shows
      "6 of 7 strings · E2–E5". UI: a Strings select and a Range row (A0–C8
      choices, Octave shift), remembered in local storage (`searchInstrument`)
- [x] Artist / album by text: `artist_contains=` / `album_contains=` on
      `/api/search` find the text anywhere, case and accents ignored (a
      `fold()` SQL function: NFKD, no combining marks, lower case; each
      distinct value folded once); `artist=` / `album=` stay exact
- [x] `GET /api/search/suggest?field=artist|album&q=&artist=&artist_contains=&limit=`
      — up to 20 values with the text anywhere (starting with it first, then
      the most used); albums follow the artist. Indexes on `files(artist)` and
      `files(album)`, added in place (no re-index). On 100k files: ~60–90 ms
- [x] Every spelling of a name is one: `files.artist_key` (the MusicBrainz
      `artist_key`: folded, no "The", letters and digits only — "Iron Maiden",
      "iron maiden", "The Iron Maiden" meet) and `files.album_key` (folded,
      spaces collapsed; "Alive (Live)" stays its own), indexed, added in place
      and filled from the stored names (no re-index). A suggestion per key,
      named by its most used spelling (mixed case first on a tie) with the
      files of all of them; a picked `artist=` / `album=` filters by key;
      pinned artists stored as text read the key column (no scan of every
      name)
- [x] `files.year`: the song's year from its metadata only — the year field
      (MuseScore), else the first year 1900–now in the date (MusicXML) or the
      copyright ("© 1986 …"); NULL otherwise. Added in place to a version 3
      index (filled by the next "Rebuild from scratch")
- [x] `group=artist|album|year` on `/api/search`: sorted by group (artist
      A→Z, then album; years newest first; unknown last), relevance inside, so
      a group never splits across pages; `groups: [{ key, count }]` gives each
      group of the page its total. Hits carry `year`. ~130–170 ms on 100k files.
      Since MusicBrainz phase 5 ([Roadmap-musicbrainz.md](Roadmap-musicbrainz.md)):
      groups by the matched artist / album names and the song's first release
      year only (`files.year` no longer groups); ~210–290 ms on 100k files.
      Groups key on the names' keys (the matched artist's `name_key`, else
      `files.artist_key`; albums likewise), so spellings share a group; each
      hit carries its `group`, and `groups: [{ key, count, name }]` names a
      group by its most written artist (and album). Favorites group by the
      same keys in the page (`artistGroupKey` / `albumGroupKey`)
- [x] `songs=true` on `/api/search`: a row per song — the same artist (key,
      the matched artist's as grouping) and title (`files.song_key`: folded,
      without a leading track number; "(Live)" stays apart; added in place
      and filled from the stored titles), within its group when grouped (a
      song on two albums is a line under each). A song found in one file is
      that file's row (`rows: [{ kind: "file", … }]`); found in several, a
      song line (`kind: "song"`): its sure MusicBrainz song's title, year and
      length (the song most versions are matched to, the earliest on a tie),
      else the most written title and the files' earliest year; the most
      written artist; `versions` found of `total_versions`. Filters pick
      versions; `total` counts rows. `song=<key>` lists a song's versions
      (with the same filters and grouping). A file without an artist or a
      title is a song of its own
- [x] `/api/favorites` and `/api/licks` carry `album` from the index (by
      path; none without one); `year` from MusicBrainz since phase 5
- [x] Duplicate scan (7.2) reads fingerprints from the index for unchanged files
      instead of re-parsing them; new and changed files are parsed **and stored**
      (fully indexed); without an index it parses as before. 503 for search,
      facets and rebuild with `--no-index`

**Frontend** ([`src/search.ts`](../web_server/frontend/src/search.ts), vitest)

- [x] Search box at the top of the Files dialog's list (7.1), debounced
      (250 ms; Enter or a filter searches at once); results replace the directory
      listing, clearing everything brings it back; hidden when the server has no
      index, with a hint when nothing is indexed yet
- [x] Facet filters (tuning, instrument family, with / without lyrics), with
      counts
- [x] Group results by artist, artist › album or year (remembered): foldable
      headers with the group's total, held at the top while scrolling; "Show
      more" continues the last group (`src/grouping.ts`)
- [x] Artist and album: text fields with suggestions (`src/suggest.ts`):
      typed text filters anywhere, a picked suggestion exactly; ↑/↓, Enter,
      Escape; the match highlighted; album suggestions of the artist set
- [x] "≡ Songs" beside the grouping (remembered, `searchSongs`; works with
      any grouping): a song found in several files is one line — ▸ title,
      artist · year · length, "4 versions" (or "2 of 4 versions" when filters
      pick some); a click opens its versions under it (file rows), a second
      closes them
- [x] Sort select beside ≡ Songs (`sort=title|most_versions|fewest_versions`
      on `/api/search`, 400 otherwise; kept per place like the grouping,
      Library › Search's remembered as `searchSort`): best match / artist
      (default), title (the folded `song_key`: track number, case and accents
      left out; then artist, path), most or fewest versions (the files each
      song has in this search, so the filters count). A version sort turns
      ≡ Songs on, turning Songs off goes back to the default. Inside each
      group: a group still comes where its first row does. Recent stays in
      viewing order; Favorites › Files are listed by title (client side, the
      same track-number rule)
- [x] Result rows show title / artist · album, the matched snippet and the
      10.1 track icons (one of each, the tooltip naming the tracks; the row's
      tooltip lists every track); click opens via `POST /api/score/open`; "Show
      more" pages by 50
- [x] Each result row tags its file's format at the right edge — GP3, GP4,
      GP5, GP6 (`.gpx`), GP7+ (`.gp`: the extension doesn't tell 7 from 8),
      MSCZ — what details the file can carry; the tag's tooltip names the
      format and, when its tracks have no lyrics answer (MuseScore), says
      lyrics aren't read from it. Display only (`format` was already sent)
- [x] Index status ("1 234 files · 3 failed · last run …", live progress) with
      "Re-index" and "Rebuild from scratch" in Settings (9.2); after a 409 the
      status is polled until the other run ends

**Later**

- [ ] Live updates with the `notify` crate instead of rescanning on demand
- [x] Recent files and favourites — in their **own** database, not the index:
      `$XDG_DATA_HOME/guitar-io/library.db` (user data; the index is a cache that
      cleaners may delete and a schema change empties), migrated rather than
      rebuilt, available with `--no-index`; `--favorites <path>` /
      `favorites = "path"` ([`src/userdata/`](../web_server/src/userdata/),
      [`api/userdata.rs`](../web_server/src/api/userdata.rs))
  - Favorites by absolute path, with the content fingerprint taken when
    starred. ☆/★ on search results, file browser rows and the open score
    (sessions now remember the path a file was opened from; `/info` returns
    `path` and `favorite`; uploads can't be starred). A missing favorite is
    greyed with **Find** (indexed files with the same notes, then ≥ 85 %
    similar; pick one and the favorite follows) and **Remove**
  - Recent: files opened from disk (Files, search, CLI argument), newest
    first, 50 kept; a missing one is greyed with Remove; "Clear"
  - Files dialog: collapsible "★ Favorites" and "🕘 Recent" sections above
    the listing (open state remembered); search marks favorites and has a
    "★ only" filter (`favorite=true`)
  - `GET /api/favorites`, `POST /api/favorites/{add,remove,move}`,
    `GET /api/favorites/find?path=`, `GET /api/recents`,
    `POST /api/recents/{remove,clear}` — only entries under the current root
    are listed

### 10.4 Search by notes ✅

Goal: find the scores whose melody plays given notes in a row, e.g. `C E G`.

Stored form and matching in
[`store/index/melody.rs`](../web_server/src/store/index/melody.rs); the melody
line of a track in
[`service/index/melody.rs`](../web_server/src/service/index/melody.rs).

- [x] Each pitched track's **melody line**: the top note of each beat, voice by
      voice, in written order (repeats not unrolled). Rests, unpitched notes,
      GP empty beats, grace notes and a top note tied over from before are left
      out; drums have none
- [x] Stored in `tracks` (schema version 2, so the index is emptied once and needs
      a Re-index): `melody_pitches` (one letter per pitch class, `a` = C … `l` =
      B), `melody_intervals` (semitones up from the previous note, mod 12) and
      `melody_bars` (blob of `(u32 offset, u16 bar)` marks where the bar
      changes). Both texts end each voice with `|`, so a match never spans two
      voices; one character per note keeps a position the same note in both
- [x] `GET /api/search?notes=C E G` — consecutive notes in any octave, as
      SQL `instr` on `melody_pitches`; `&any_key=true` matches the interval
      pattern on `melody_intervals` instead (C E G also finds D F# A, Bb D F, …).
      Notes are A–G in either case with `#`/`♯`/`b`/`♭`; spaces, commas and dashes
      are ignored; a lowercase `b` right after a note is a flat (`Bb`), so `AB` is
      A then B. 2 to 32 notes, else 400 "Invalid notes". Combines with text and
      every filter
- [x] Each hit carries `note_matches: [{ track, bar }]` — the tracks playing the
      notes and the 1-based bar of their first match
- [x] Files dialog: a "Notes" field under the filters with an "Any key"
      checkbox; half-typed notes show what's missing instead of searching; result
      rows add "Notes: Lead (bar 12), Bass (bar 3)"

### 10.5 Licks and riffs ✅

Goal: keep bars of one track as a favorite **lick** or **riff**, and get back
to them in one click.

Storage in [`store/userdata/licks.rs`](../web_server/src/store/userdata/licks.rs)
(user library, migration 2), service in
[`service/licks.rs`](../web_server/src/service/licks.rs), page logic in
[`src/licks.ts`](../web_server/frontend/src/licks.ts) (vitest).

- [x] Picking reuses the 4.3 loop selection (Set loop + two clicks, or a drag):
      the track is the one of the beat the selection started on. **★ Save…**
      next to the loop label (scores opened from disk, with the user library)
      opens a small form: Lick / Riff and an optional name (default
      "Lead · bars 5–8"); Enter saves, Esc cancels
- [x] `licks(id, path, track, track_name, first_bar, last_bar, kind, name,
  title, artist, added_at, fingerprint…)` in `library.db` — bars 0-based,
      `kind` checked to `lick` / `riff`; the score's fingerprint is kept like a
      favorite's
- [x] `GET /api/licks` (under the root, newest first),
      `POST /api/licks/add { path, track, first_bar, last_bar, kind, name? }`
      (bars in either order; 400 for a track or bar the score hasn't, a name over
      120 characters), `POST /api/licks/remove { id }`,
      `GET /api/licks/find?id=` and `POST /api/licks/move { id, to }` — Find as
      for favorites; moving takes every lick of that file along
- [x] Files dialog: a collapsible "🎸 Licks & riffs" section beside Favorites
      and Recent (All / Licks / Riffs filter, open state remembered). Clicking one
      opens the score (or uses it if already open), shows only that track, sets
      the loop on its bars and scrolls there, without playing. A missing file is
      greyed with Find and Remove

### 10.6 Playing-style indicators ✅

Goal: see at a glance how each track is played — single notes, chords,
arpeggios, a fingerstyle thumb bass — in the Files dialog, search results and
the track list.

Analysis in [`service/track_style.rs`](../web_server/src/service/track_style.rs),
icons in [`src/tracks.ts`](../web_server/frontend/src/tracks.ts) (vitest).

- [x] Per track, shares (0–1) — the server reports them, the client decides
      what shows:
  - **♪ single notes** / **≣ chords** / **⌇ arpeggios**: of the played beats
    (a note starts on them; each voice counts on its own). A chord is 3+
    different pitches struck together; 2 notes (power chord, double stop) are
    neither. An arpeggio is a chord marked as rolled, or 3+ consecutive single
    notes of a voice in a bar, each on its own string (pitch without tab),
    each shorter than a quarter or let ring, together spelling a chord (major,
    minor, dim, aug, sus2/4, 7th chords) — those notes count as arpeggio, not
    single notes
  - **👍 thumb bass** (6+ string tracks that aren't a bass): of the played
    bars, those where notes on the 3 lowest strings start on the beat at least
    twice (alone or with one higher note) and the higher strings play between
    those beats or with a bass note. Bass strings are told by open pitch
    (pitch − fret) and positions by summed durations, so GP6–7 files (strings
    numbered from the bottom, `tick_offset` always 0 in the import) agree with
    GP3–5
- [x] Index schema 3: `tracks.single_ratio`, `chord_ratio`, `arpeggio_ratio`,
      `thumb_bass_ratio` (NULL for drums and silent tracks); search results'
      tracks carry `style`; `/info` tracks carry `style`
- [x] `GET /api/files`: score entries the index knows as they are now (same size
      and modification time) carry `tracks: [{ index, name, style }]`; failing
      to read the index only leaves them out
- [x] Icons: Files folder rows and search results (one per style, the tooltip
      naming the tracks with their share), the sidebar track list (per track).
      The 10.1 🎸 tooltip now says "Chord symbols"
- [x] Settings: "Show from N % of a track" (1–100, default 10), kept in
      `localStorage`

## Part 11 — UI redesign ✅

Goal: a top bar of ~35 controls split by what they're for.

Tab model in [`src/tabs.ts`](../web_server/frontend/src/tabs.ts) (vitest), shell DOM
in [`src/shell.ts`](../web_server/frontend/src/shell.ts), styles in
[`src/styles/shell.css`](../web_server/frontend/src/styles/shell.css).

- [x] **Tab strip**: 📚 Library, ★ Favorites, then one tab per open score (✕ or
      middle-click closes; the strip scrolls when full); "＋ Open file" (upload),
      ? and ⚙ at the right. A file dropped on any page opens in a new tab
- [x] **Library** (was the Files dialog): side menu Browse / Search / Recent /
      Duplicates; the folder shown is kept between visits
- [x] **Favorites**: ★ Files and 🎸 Licks & riffs, with a search field above
      both that stays on top while the list scrolls, and a grouping (artist,
      artist › album, year; folds kept while searching); a lick opens (or switches to)
      its score tab, shows its track and loops its bars
- [x] **Favorites › 🎤 Artists** (pinned artists): an artist is their
      MusicBrainz artist when a file's sure match says so, else the
      `artist_key` of the name the files write (`mb:<mbid>` / `text:<key>`). A
      name pins as the MusicBrainz artist it stands for: files with that key
      surely matched to an artist whose name or an alias has the key (the most
      matched); a text pin becomes that artist once one exists (on listing).
      Pinned from the list's box (library artist suggestions; typing filters
      the pins, Enter opens the only one left), 📌 on search rows (on hover) and
      artist group headers, and in the open score's MusicBrainz panel.
      `pinned_artists` in `library.db` (migration 3); `GET /api/artists` (with
      their file counts, `null` without an index), `POST /api/artists/pin
      { name, mbid? }`, `POST /api/artists/unpin { key }`; search hits and
      `/api/score/{id}/musicbrainz` carry `artist_ref { key, name, mbid }`.
      Opening an artist moves Library › Search (box, filters, results) into the
      artist view with `artist_ref=` (their sure matches, plus unmatched files
      naming them; a cover matched to someone else isn't theirs), grouped by
      album; the view keeps its own text, filters and grouping apart from
      Library › Search (tunings, strings and range are shared). The open artist
      comes back after a reload
- [x] **Favorite tracks**: a ☆/★ before each track's name in a score tab's
      Tracks sidebar (disk files, with the favorites database). Starring a track
      stars the score; unstarring the score forgets its tracks; unstarring the
      last track leaves the score ★. A fresh open (a new tab: Library, Search,
      Favorites, Recent, command line) shows only the first favorite track (in
      track order; found by name if the tracks were reordered, by index if
      renamed), like a lick; a tab that remembers its tracks (switched back to,
      restored after a reload) and a lick keep theirs. `favorite_tracks` in
      `library.db` (migration 4, moved with a relocated favorite); `POST
      /api/favorites/tracks/add { path, track, name }` / `…/remove { path,
      track }`; `/api/favorites` rows and `/api/score/{id}/info` carry them, and
      Favorites › Files rows name them ("★ Melody, Bass")
- [x] **Score tabs**: one alphaTab instance; switching loads the tab's session
      (reopened by path when the server dropped it after an hour idle; an expired
      upload's tab closes with a notice). Opening a file already open switches to
      its tab. Each tab keeps its tracks shown, loop range and looping, cursor and
      scroll, and view (notation/tab, layout, zoom, instrument view). Disk tabs
      and the active tab come back after a reload (`localStorage`); a `?id=`
      session (a file passed on the command line) joins the restored tab of the
      same file, else opens a new one
- [x] **Score bar**: ☆, title, notation, layout, zoom, Overlays ▾ (repeats,
      form, fingering; outlined while one is on), Instrument ▾ (view + 🎮 game
      mode), sections ‹ ›, Go to bar, ⋯ (download GP5 / GPX / SVG, extract,
      print); wraps on narrow screens
- [x] **Playback bar** at the bottom, shown while a score is loaded (on every
      tab): play / stop, position, speed, loop group with ★ Save, count-in,
      metronome, SoundFont status
- [x] Fixed on the way: a `playerStateChanged` handler reached the game-mode
      clock before it was declared, which stopped the page at startup (since the
      game mode commit); the Vite dev server served alphaTab's font as
      `index.html` (alphaTab is now kept out of dependency pre-bundling)

## Part 12 — Gear and track setups

Goal: say how each track is played on the user's own gear — which
instrument, pickup or synth program, which effects with which settings — with
several named setups per track, and changes during the song (clean verse,
overdriven chorus, lead solo).

Comes before the namespaced tags (Part 14) and a later band management
(bands, members, per-band song status, setlists per gig): a band member will
play a track with one of their setups, and the `instrument:` tag namespace
isn't needed once setups exist.

Decided with the user (2026-12-06):

- No catalogue of real products: the user defines the gear they own,
  starting from kind templates
- Two levels: **presets** (defined once) and **track setups** whose parts
  inherit a preset and override some of its values; an inherited value
  follows later edits of the preset
- A setup can change during the song, at a bar
- Text only in this first version (drawn knobs later)
- In the score: the setup change as text above its bar; the setups listed in
  the Tracks sidebar (left)
- A synth program is a note to read, not sent anywhere (MIDI: see Later)

### Model

```
Gear ──< Preset ──< Part (bar, preset, overrides) >── Track setup ── (file, track)
```

- **Gear**: one item the user owns — a name ("PRS Custom 24"), a kind, and
  kind-specific fields:
  - electric guitar / bass: strings, frets, pickups and selector positions
    ("1 neck HB" … "5 bridge HB", coil split as a switch)
  - acoustic guitar, violin…: strings, frets (none for a violin)
  - piano / keyboard / synth: keys or lowest–highest note, how programs are
    named (bank + number, or names)
  - effect / amp / multi-effects: its **controls**, each a dial (min, max,
    step, unit: 0–10, dB, a clock position), a switch (on/off) or a selector
    (named options); a multi-effects preset is a selector or a number
  - "Duplicate" makes a second similar item quickly
- **Preset**: a name ("Crunch rhythm"), one instrument, its pickup position or
  program, an ordered **effect chain** (each effect on/off with its control
  values), free notes
- **Track setup**: a name ("Studio", "Live – small amp") on one track of one
  file; one per track is the default. It holds **parts**: from bar N, a preset
  and the values it overrides (a pickup position, a program, an effect on/off,
  a control value, notes). Bar 1 always has a part
- **Override rule**: a part stores only what differs from its preset; "Reset"
  on a value goes back to the preset's. Showing a part resolves the preset
  first, then the overrides

### 12.1 Gear inventory ✅

Storage in [`store/userdata/gear.rs`](../web_server/src/store/userdata/gear.rs),
service in [`service/gear.rs`](../web_server/src/service/gear.rs), rules in
[`src/gear.ts`](../web_server/frontend/src/gear.ts) (vitest), page in
[`src/gearPage.ts`](../web_server/frontend/src/gearPage.ts).

Decided with the user: its own top tab; the full list of kinds; a guitar's
pickup selector, volume, tone and coil split are ordinary controls (one
mechanism for every item); names unique per kind.

- [x] `gear(id, kind, name, name_key, spec JSON, added_at)` in `library.db`
      (migration 6), `UNIQUE (kind, name_key)` — `name_key` folded (case and
      accents ignored). Kinds: electric / acoustic / classical guitar, bass,
      bowed strings, piano / keyboard, synth, effect, amp, multi-effects,
      other. `spec`: `strings` (stringed, 1–18), `frets` (fretted, 0–36),
      `lowest` / `highest` (keyboards and synths, MIDI 0–127, both or
      neither), `notes`, `controls` (at most 64, names unique): `dial { min,
      max, step, unit, default }` (at most 10 000 steps), `switch { default }`,
      `selector { options (2–64, unique), default }`. Fields the kind hasn't are
      dropped; defaults are filled in (a dial's min, a selector's first
      position); an unknown key in `spec` is refused
- [x] `GET /api/gear` (by kind, then name), `POST /api/gear/add { kind, name,
      spec }`, `/update { id, … }` (the kind may change), `/remove { id }`,
      `/duplicate { id, name }` — the client sends the copy's name in its
      language ("PRS (copy)"), the server adds " 2", " 3"… when taken. 400
      "Invalid gear" with the reason, 409 for a name taken, 503 without the
      user database
- [x] 🎛 Gear tab (after ★ Favorites, restored after a reload): the items by
      kind on the left (name, "6 strings · 22 frets · 4 controls"), the editor
      on the right. A new item picks a kind and a template (2 humbuckers 3-way,
      3 single coils 5-way, 2-pickup bass, 88 / 61 keys, synth bank + program,
      drive, delay, reverb, 2-channel amp, numbered presets…; control names in
      the UI's language). Every field and control editable (type, ↑ ↓ ✕, a
      selector's positions one per line), a one-line summary per control;
      problems shown as you type (the server's checks, in the UI's language;
      a name taken is caught before saving); Save, Cancel, Duplicate, Delete
      (confirmed); leaving unsaved changes asks first

### 12.2 Presets ✅

Storage in
[`store/userdata/presets.rs`](../web_server/src/store/userdata/presets.rs),
service in [`service/presets.rs`](../web_server/src/service/presets.rs), rules
in [`src/preset.ts`](../web_server/frontend/src/preset.ts) (vitest), page in
[`src/presetPage.ts`](../web_server/frontend/src/presetPage.ts).

Decided with the user: the instrument is optional (an effects-only "Crunch"
works with any guitar); a preset stores only the values the user set (the
others follow the gear's defaults, as setups will override presets); values
point at stable control ids; gear a preset uses can't be removed (open
question 4 for gear).

- [x] Gear controls get an `id` kept across edits (renaming or moving a
      control keeps a preset's value on it); new ones get the gear's
      `next_control_id`, so an id is never reused. Gear saved before ids
      existed gets them on its next read (kept unique ids stay)
- [x] `presets(id, name, name_key UNIQUE, spec JSON, added_at)` in
      `library.db` (migration 7). `spec`: `instrument` (optional, a gear item
      that can be played: not an effect, amp or multi-effects),
      `chain` (at most 32, in signal order: effects, amps, multi-effects,
      "other"; each item once, never the instrument too), each `{ gear_id,
      enabled, values: { control id: value } }` — a value fits its control (a
      dial's number in range and on a step, a switch's true/false, one of a
      selector's positions); the instrument is always on; `notes`
- [x] `GET /api/presets` (by name), `POST /api/presets/add { name, spec }`,
      `/update { id, … }`, `/remove { id }`, `/duplicate { id, name }`. 400
      "Invalid preset", 409 for a name taken. The gear endpoints answer 409
      when removing an item a preset uses, or changing its kind to one that
      can't hold its place (an effect may become an amp, not a guitar)
- [x] 🎛 Gear › Presets (side menu: My gear / Presets): presets by name on the
      left ("PRS → DS-1 → (Delay)", switched-off effects in brackets), the
      editor on the right — instrument (or none) with its values, the chain as
      cards (on/off, ↑ ↓ ✕, "Add to the chain…" with the gear not used yet),
      each control a field whose empty / "Default (…)" choice leaves it to the
      gear; a number off its range or step is outlined and blocks saving;
      values left behind by a gear edit are announced on their card and
      dropped on save. My gear's Delete and kind change say which presets
      block them (in the UI's language) before asking the server

### 12.3 Track setups in the score ✅

Storage in
[`store/userdata/setups.rs`](../web_server/src/store/userdata/setups.rs),
service in [`service/setups.rs`](../web_server/src/service/setups.rs), rules in
[`src/setups.ts`](../web_server/frontend/src/setups.ts) (vitest), sidebar,
dialogs, overlay and print in
[`src/setupsView.ts`](../web_server/frontend/src/setupsView.ts), overview in
[`src/setupFilesPage.ts`](../web_server/frontend/src/setupFilesPage.ts).

Decided with the user: a part overrides values only (control values, chain
effects on/off), stored like a preset's values; the score shows the preset's
name only, details in the sidebar; Overlays › Setups toggles it (remembered);
printing with it on puts the parts and the presets in full on top of the
first page; a preset used by setups can't be removed; the default setup
shows, another can be picked per tab; setups follow a moved file now; every
part names a preset.

- [x] `setup_files(path, title, artist, fingerprint…)` and
      `track_setups(id, path, track, track_name, name, name_key, is_default,
      parts JSON, added_at)`, `UNIQUE (path, track, name_key)` (migration 8).
      The first setup of a track is its default; removing the default makes
      the oldest left the default; the file row goes with its last setup.
      Parts: `[{ bar (0-based), preset_id, overrides: [{ gear_id, enabled?,
      values }] }]` — at least one, the first at bar 1, bars rising and in the
      score (checked against the file), presets there, overrides on gear of
      the part's preset (on/off only for chain effects), values that fit;
      overrides changing nothing dropped
- [x] `GET /api/setups?path=` (a score under the root), `GET
      /api/setups/files` (scores with setups: exists, can_find, setups with
      the presets they use), `POST /api/setups/add { path, track, name, parts
      }` (the track's name read from the file), `/update { id, name, parts }`,
      `/remove { id }`, `/default { id }`, `GET /api/setups/find?path=`, `POST
      /api/setups/move { from, to }` (409 when the target has setups),
      `/forget { path }`. Removing a preset setups use: 409 "Used by track
      setups: Title › Track › Setup"
- [x] Tracks sidebar › Setups, per shown track: its setups (★ default; pick
      one for this tab, remembered with the tab), ★ make default, rename, new,
      delete; the shown setup's parts ("Bar 17 · Crunch", the changes below),
      clicking one goes to its bar, the part at the cursor highlighted (during
      playback too); "＋ Part at bar N" (the loop's first bar, else the
      cursor's: an existing part there opens instead). The part dialog: bar,
      preset, and per gear item of the preset its on/off and values, each
      empty / "As the preset (…)" unless changed; a value off its range or step
      blocks saving; changes left behind by a preset edit are announced and
      dropped on save. Disk files only (an upload says so)
- [x] In the score (Overlays › Setups, on by default): each part's preset
      name above its bar on its track's staff — alphaTab beat text on the
      bar's first beat ("Crunch — let ring" when the file had text there),
      the file's own text put back when off; a setup's track found again by
      index + name (name if reordered, index if renamed)
- [x] Print with Overlays › Setups on: alphaTab's print window gets a block
      above the score — per printed track, its setup's parts (with their
      changes), then every preset used in full (instrument and chain with all
      values, switched-off effects marked, notes)
- [x] 🎛 Gear › Track setups: every score with setups (tracks and setups,
      Open); a moved one shows Find (same notes in the index) → Move, and
      Forget
- [x] Fixed on the way: the gear, preset and setup update endpoints read
      `{ id, …rest }` through `#[serde(flatten)]`, which can't read the maps
      keyed by control id: updating a preset's values (or a setup's
      overrides) failed with 422. Their fields are now spelled out

### 12.4 Import and export ✅

Service in [`service/transfer.rs`](../web_server/src/service/transfer.rs),
helpers in [`src/setups.ts`](../web_server/frontend/src/setups.ts) (vitest),
sidebar and dialog in
[`src/setupsView.ts`](../web_server/frontend/src/setupsView.ts).

Decided with the user: a setup is copied as it is, the parts whose bar the
target score hasn't left out; gear or a preset whose name exists with other
contents comes as "name (imported YYYY-MM-DD HH:MM:SS)".

- [x] `GET /api/setups/export?id=` → `{ format: "guitar-io-setups",
      version: 1, gear, presets, setups }`: the setup with the presets its
      parts use and the gear of those presets (ids only link them inside the
      document). The sidebar's ⤒ saves it as "Title - Track -
      Setup.guitar-io-setups.json"
- [x] `POST /api/setups/import { document, path, track, stamp }` — one
      transaction: gear matched by kind + name (or an earlier "… (imported …)"
      of it) and reused when its controls are the same (names, types, ranges,
      positions, defaults; any order), else added under the stamped name;
      presets the same way (same gear and values); control ids mapped by
      control name, values that don't fit left out; every setup of the
      document added to the target track (a name taken there stamped too),
      parts past the score's end or whose preset couldn't come left out. 400
      for another format or a newer version. `stamp` is the client's local
      time (the server has no time zone of the user)
- [x] `POST /api/setups/copy { id, path, track, stamp }`: export + import in
      the same library (gear and presets come out the same: reused)
- [x] Sidebar › Setups: ⤓ on every track (with "New setup" on a track
      without one) opens "Import a setup": copy one of the library's
      ("Title › Track › Setup") or pick a `.json` file; the new setup shows,
      a toast says what came ("2 gear items (1 reused) · 1 part left out")

### Open questions

Questions 1–8 were settled in 12.1–12.4 (values-only overrides stored like a
preset's values, an Overlays toggle, the Gear tab, removals refused while in
use, the preset's name in the score, copies as they are, stamped names on
import).

### Later

- Drawn knobs and switches instead of text
- Back up / restore all gear and presets (the same document format, without
  setups) from the 🎛 Gear tab
- MIDI: send a part's synth program to the keyboard (Web MIDI program change)
  when playback reaches its bar, or on demand
- Fit / Full of the instrument view and the search's strings / range filters
  following the user's gear (22 frets, a 61-key keyboard); "fits my gear"
- Band management: bands, members, per-band song status (proposal → testing
  → approved), setlists per gig (venue, length, songs in order, total time
  from MusicBrainz lengths); a member plays a track with one of their setups
- Part 14 — namespaced tags (per file and per track, a color per namespace,
  tagging from the score bar, list rows and several selected files; typed
  `namespace:value` search)

## Part 13 — Track timeline

Goal: see a whole score at once as tracks × bars — what plays where, how
busy, in which section — and reorder the tracks; later, merge tracks (a lead
and its solo track) from the same view.

Decided with the user (2026-12-06):

- A grid like Guitar Pro's (one row per track, one cell per bar), but a cell
  is shaded by **how busy** the bar is (notes in it; empty bars a faint dot)
- Three switches on the timeline: **played order** (repeats and jumps
  unrolled), **width = duration** (a bar as wide as it lasts), **collapse
  runs** (identical or empty bars as one "×8" block)
- In the **bottom panel**, a tab beside the instrument view (Instrument |
  Timeline), resizable
- Reordering is **view only** for now (the file isn't changed); merging comes
  later and will need writing a file

### Layout

```
          │ Intro   │ Verse A          │ Chorus B    │ Solo        │   ← form sections
          │ 𝄆1  2   3│ 4   5   6   7   8│ 9  10  11 12│13 14 15 16 │   ← bars, repeats, markers
          │ ♩=120       4/4      ▸Crunch            ⏵                 ← tempo, time sig., setups, cursor
──────────┼──────────────────────────────────────────────────────
≡ Lead    │ ·   ·   · │ ░▒  ▒▓  ▒▒  ░▒ ▒▓│ ▓█ ▓█ ▓▓ ██ │ ·  ·  ·  · │
≡ Solo    │ ·   ·   · │ ·   ·   ·   ·  · │ ·  ·  ·  · │ ▓█ ██ ██ ▓█│
≡ Bass    │ ░░  ░░  ░░│ ░▒  ░▒  ░▒  ░▒ ░▒│ ▒▒ ▒▒ ▒▒ ▒▒│ ▒▒ ▒▒ ▒▒ ▒▒│
```

### 13.1 The grid in the bottom panel ✅

Rules in [`src/timeline.ts`](../web_server/frontend/src/timeline.ts)
(vitest), panel in
[`src/timelineView.ts`](../web_server/frontend/src/timelineView.ts), styles in
[`src/styles/timeline.css`](../web_server/frontend/src/styles/timeline.css).

Decided with the user: every track has a row (the hidden ones greyed); a
fixed scale of notes struck per quarter note; a "▤ Timeline" score bar
toggle and Shift+T; with the instrument view on too, one panel with tabs.

- [x] "▤ Timeline" in the score bar (and Shift+T) opens the bottom panel on
      the timeline; with the instrument view on too, tabs (Instrument |
      Timeline) pick which shows (the other keeps its state; game mode
      needs the instrument); the panel closes when both are off. Open/closed
      and the tab are part of the score tab's view (restored with it); the
      panel's height drags from its top edge (remembered)
- [x] Rows: every track (a hidden one greyed, in italics); a cell per bar
      shaded by the notes struck per quarter note — counted in the page from
      the loaded model: distinct note starts of all staves and voices (a
      chord once, tied and grace notes not), ░ up to 1, ▒ up to 2, ▓ up to 4,
      █ more; an empty bar a faint dot. Drawn on canvases (names fixed on the
      left, the header on top); long scores get narrower cells
- [x] Header: the form sections (analysis colors and names), bar numbers,
      repeat signs and volta lines, markers, tempo and time-signature
      changes, the shown setups' parts (12.3) — items that would overlap
      give way; the loop range and the playback cursor as overlays
- [x] Click a cell or the header: go to that bar; drag across: loop those
      bars; hover: "Lead · Bar 13 · 14 notes struck"; the cursor follows
      playback and the grid scrolls to keep it in view
- [x] Fixed on the way: "Go to bar" (and the section ‹ ›, a setup part's
      bar) put the cursor at the bar's written tick, wrong after a repeat
      (bar 6 of a score repeating bars 1–4 landed on bar 2); it now takes the
      bar's first playback tick from alphaTab's tick cache

### 13.2 Reorder tracks (view only) ✅

Storage in
[`store/userdata/track_orders.rs`](../web_server/src/store/userdata/track_orders.rs),
service in [`service/track_order.rs`](../web_server/src/service/track_order.rs),
rules in [`src/trackOrder.ts`](../web_server/frontend/src/trackOrder.ts)
(vitest).

Decided with the user: the order is kept per file in the user database, so
the score opens in it everywhere (tabs, browsers, the desktop app).

- [x] Drag a timeline row by its ≡ handle (a line shows where it goes), or
      ↑ ↓ on the focused handle; the order applies to the timeline, the
      Tracks sidebar and the score's staves (alphaTab renders the tracks in
      the order given — and so the printout); the file isn't changed (playback,
      downloads and extracts keep the file's order)
- [x] `track_orders(path, tracks JSON [{ index, name }], updated_at)` in
      `library.db` (migration 9); `GET /api/track-order?path=` (`{ tracks |
      null }`), `POST /api/track-order { path, tracks }` (each index of the
      file once: 400 otherwise), `POST /api/track-order/reset { path }`. The
      page finds each saved track again by index and name (name if the file's
      tracks moved, index if renamed), tracks it doesn't name follow in the
      file's order; it follows the file by path only
- [x] "↺" in the timeline's corner (shown while the order isn't the file's)
      goes back to the file's order

### 13.3 Layout switches ✅

Rules in [`src/timeline.ts`](../web_server/frontend/src/timeline.ts)
(vitest), panel in
[`src/timelineView.ts`](../web_server/frontend/src/timelineView.ts).

Decided with the user: runs compare every track; a run is the same notes
with nothing the header shows in between; in played order a click goes to
that pass and a drag loops by playback ticks; the switches are one
preference for every score.

- [x] Three toggles beside the legend in the timeline's corner (↪ ↔ ×N),
      kept in the browser (`timelineLayout`) for every score
- [x] **Played order**: the bars as alphaTab plays them (its tick cache —
      the sequence playback follows, so cursor, clicks and loops agree), a
      written bar once per pass ("Bar 3 · pass 2" on hover); a jump is an
      accent line in the header, sections split there, and the time
      signature shows again where a jump changes it. A click goes to that
      exact pass; a drag loops from the start of the first pass to the end
      of the last, and the loop label names every written bar it covers
      (bar 2 → 1 → 2: "Bars 1–2" — for loops set elsewhere too). The cursor
      follows the playback tick, so it sits on the right pass
- [x] **Width = duration**: each bar as wide as it lasts in seconds (the tick
      cache's tempo changes, else the written tempo), a typical bar at the
      usual cell width; narrowed together for very long scores
- [x] **Collapse runs**: consecutive bars playing the same in every track
      (pitch, string and fret, start, length, ties) — or empty in every
      track — shrink to one "×N" block with dashed edges; a run breaks at a
      marker, a section or setup part, a repeat sign, another volta, a tempo
      or time signature change, and at a jump. Clicking a block opens it
      (until the switches change or another score loads); in played order
      it applies to the played sequence

### Open questions

1. ~~Where the view-only order is kept~~ — settled in 13.2: per file, in
   the user database
2. ~~Rows~~ — settled in 13.1: every track, hidden ones greyed
3. ~~"How busy" compared with what~~ — settled in 13.1: a fixed scale of
   notes per quarter note
4. ~~Collapse runs: identical in every track, or only in the tracks
   shown?~~ — settled in 13.3: every track
5. ~~A keyboard shortcut~~ — settled in 13.1: Shift+T

### Later

- **Merge tracks** (lead + solo): select two rows, a preview row shows the
  merge — green where only one plays, red where both play in the same bar
  (pick per bar or per section which wins, or keep both as two voices), a
  warning when the notes don't fit one instrument (strings, range). The
  result is a new track, so it needs writing a file (a download, or the
  server's copy of the score)
- Reordering written into the file (export with the new order)
- Per-bar playing style in the cells (♪ ≣ ⌇: the style analysis per bar),
  and each bar's pitch range as a line inside its cell

---

## Part 15 — Edit file metadata

Goal: fix a file's title, artist, album… from the app and save it into the
file, one file at a time (the opened score, a result row) or many at once
(typos across an artist or album), optionally renaming the files to match.

Decided with the user (2026-12-07):

- **Written into the file, metadata only**: the bytes that hold the metadata
  are replaced and everything else is copied unchanged — never a full
  parse → write, which would lose what the model doesn't carry (GP7 layout,
  sounds and assets, MuseScore styles…)
- **Off unless the server runs with `--allow-edit`** (config `allow_edit`);
  without it no ✎ shows and the API answers 403
- **A `.bak` next to the file** (`song.gp5.bak`), made by the first save
  only: later saves keep it, so it always holds the file as it was before
  guitar-io ever changed it (may be dropped once the community has tested
  the feature)
- **Fields**: title, subtitle, artist, album, music by, words by, copyright,
  tab by, instructions, notice — each format shows only those it can store
- **Rename** (optional, a checkbox): the name comes from a pattern set in
  Settings, default `{artist} - {title}` (tokens `{artist}` `{title}`
  `{album}`); the file stays in its folder; a name already taken gets
  `(2)`, `(3)`…
- **MuseScore page texts**: the title, subtitle, composer and lyricist
  printed on the first page are separate texts; a save changes one only
  when it reads exactly the old value (formatted or reworded texts are left
  alone)
- **"Use MusicBrainz names"**: for files with a sure match (Roadmap-musicbrainz
  phase 5), fill artist, album and title from MusicBrainz — in the single
  modal and as a batch action

### Fields per format

| Field        | GP3 / GP4            | GP5       | GPX / GP (GPIF `<Score>`) | MSCZ (`<metaTag>`)    |
| ------------ | -------------------- | --------- | ------------------------- | --------------------- |
| Title        | ✓                    | ✓         | `Title`                   | `workTitle` + page    |
| Subtitle     | ✓                    | ✓         | `SubTitle`                | `subtitle` + page     |
| Artist       | ✓                    | ✓         | `Artist`                  | `artist` (custom tag) |
| Album        | ✓                    | ✓         | `Album`                   | `album` (custom tag)  |
| Music by     | ✓ (one field, below) | ✓         | `Music`                   | `composer` + page     |
| Words by     | ✓ (one field, below) | ✓         | `Words`                   | `lyricist` + page     |
| Copyright    | ✓                    | ✓         | `Copyright`               | `copyright`           |
| Tab by       | ✓                    | ✓         | `Tabber`                  | —                     |
| Instructions | ✓                    | ✓         | `Instructions`            | —                     |
| Notice       | ✓ (lines)            | ✓ (lines) | `Notices`                 | —                     |

GP3/GP4 have a single "Words & music" field: the modal shows one field for
them. GP3/4/5 strings are Windows-1252: a character the encoding lacks is refused
with a clear message ("GP5 can't store ‘ő’") instead of being mangled.

### 15.1 Metadata patchers (guitarpro crate) ✅

In [`io/metadata_patch/`](../guitarpro/src/io/metadata_patch/mod.rs):
`patch_metadata(format, bytes, changes) → bytes` and
`read_metadata(format, bytes)` (the current values, for 15.2's GET),
`PatchFormat::supported_fields()`, `MetadataError` (unsupported field,
character the format can't store, too long, malformed). Tests in
[`src/tests/metadata_patch.rs`](../guitarpro/src/tests/metadata_patch.rs).

- [x] **GP3/4/5** (`legacy.rs`): the info block is walked after the version
      string (and clipboard header); only changed fields are re-encoded,
      untouched ones keep their raw bytes. The file's own version string
      decides the layout (a GP4 named `.gp5` has no separate words field)
- [x] **GP (GP7+)** (`gpif.rs`, `archive.rs`): only `Content/score.gpif` is
      rewritten, with the zip entry's own compression, date and attributes;
      every other entry is copied raw (still compressed), order kept. In the
      XML only the changed `<Score>` children are replaced (CDATA, `]]>`
      split); a missing one is added after the last metadata element.
      `<WordsAndMusic>` follows a music or words change when it held exactly
      the old value
- [x] **GPX (GP6)**: every file of the BCFS container is kept
      (`read_gpx_files` / `write_gpx_files`), `score.gpif` patched as above.
      `compress_bcfz` now writes LZ77 back-references (hash chains, 15-bit
      offsets/lengths): edited files of `test/` are about **half** Guitar
      Pro's size (1.13 MB → 0.59 MB for 73 files), and the GPX export gets
      smaller too. `pack_bcfs_files` packs several files and refuses a name
      over 127 bytes or a file over ~3.9 MB (one entry's block table; the
      old `pack_bcfs` silently overflowed it) — `pack_bcfs` now returns
      `GpResult`
- [x] **MSCZ** (`mscx.rs`): the main score (manifest rootfile) gets its
      `<metaTag>`s set, a missing one added after the last tag with the
      same indentation; the parts' `.mscx` (MuseScore 4 keeps each in its
      own file) only get the tags they have. A `<Text>` styled title,
      subtitle, composer or lyricist (any case) whose `<text>` reads exactly
      the old value takes the new one; formatted texts and lyrics are left
      alone. The old title is `workTitle`, else `movementTitle` (what the
      app shows). Other entries copied raw
- [x] Tests on every `test/` GP3/4/5, GP, GPX file and the MSCZ samples: the
      new values read back (patcher and real parser), everything the model
      carries is unchanged (song written again = original song with the new
      metadata), bytes outside the info block / `<Score>` / patched entry
      identical, other entries copied raw; no-op patch = same bytes;
      refusals; synthetic GPIF (insertions, WordsAndMusic) and MSCZ (page
      texts, parts, movement title); BCFZ round trips

Not checked: opening a patched `.gpx` in Guitar Pro 6 itself (the
compressed stream follows the reader's format, which reads GP6's files) —
the `.bak` covers it.

### 15.2 Saving (web server) ✅

`web_server/src/service/metadata/` (`MetadataService`, `rename.rs`,
`write.rs`), `http/metadata.rs`, `store/userdata/edits.rs`.

- [x] `--allow-edit` / `allow_edit = true` (off by default); the desktop
      app turns it on unless its config says `allow_edit = false`; Nix
      `settings.allow_edit` adds the library root to `ReadWritePaths`
      (`ProtectHome` stays `read-only` for a root under /home, which
      `ReadWritePaths` can open). `GET /api/capabilities` → `{ allow_edit }`
- [x] `POST /api/files/metadata/read { paths }` (a POST, not the planned
      repeatable `GET ?path=`: a batch can hold up to 2000 paths) → per file
      `{ path, metadata: { format, fields, values, stamp } }` or
      `{ path, error: { kind, detail } }`; reading works without
      `--allow-edit`
- [x] `POST /api/files/metadata { paths, set: { field: value }, rename,
      stamps: { path: stamp } }` → `{ files: [{ path, status: saved |
      unchanged | failed, new_path?, skipped?, metadata?, error?, warnings? }] }`.
      403 when editing is off; 400 for nothing to save, a line break in a
      single-line field, a value over 2000 characters, an unknown field.
      Failure kinds: `not_found`, `outside_root`, `not_a_score`, `conflict`,
      `cannot_store`, `malformed`, `check_failed`, `io`. A field the format
      lacks is skipped for that file (`skipped`), not an error.
      Per file: resolve under the root → stamp check (`size:mtime_ns` read
      with the values; a file changed since is refused: `conflict`, and a
      **409** when the request holds that one file) → patch → check (the
      edited bytes parse with the same notes: duplicate scan content hash)
      → first `.bak` (`create_new`) → hidden temp file in the folder,
      synced, permissions copied, renamed over the original → rename if
      asked (the `.bak` follows; a failed rename is a warning, the save
      stands). Saves run one at a time.
- [x] After a save (failures are warnings): the index row is refreshed in
      place, keeping its id on rename (a file that wasn't indexed stays out:
      the index is never filled behind the user's back); favorites',
      recents' and setups' stored title/artist/fingerprint updated, and on
      rename every path in the user database (favorites, favorite tracks,
      recents, licks, setups, track setups, track orders) moves; the
      MusicBrainz match and queued job move with the file; when artist,
      album or title changed an automatic match is forgotten and the file
      queued again (priority "opened"), a match chosen by hand is kept; the
      open sessions of the file reload it (new title, new path)
- [x] Rename: `rename_pattern` in the user settings (`POST /api/settings`,
      checked: tokens `{artist}` `{title}` `{album}` only, no `/` `\`,
      at least one token); names sanitised (`/ \ : * ? " < > |` → `_`,
      control characters, leading/trailing dots and spaces, 200 bytes,
      Windows reserved names); an empty value takes the separators beside
      it (`{artist} - {title}` without artist → `title`); a taken name gets
      `(2)`, `(3)`…
- [x] Uploaded scores (no file on disk) can't be edited (paths only)
- Note for service installs: an edited file is a new file, owned by the
  service's (dynamic) user

### 15.3 Edit one file ✅

Frontend: `metadataEdit.ts` (pure model: mixed values, changes, save
request, summaries), `metadataDialog.ts` (the modal), `selection.ts` +
`selectionView.ts` (15.4). Editing UI shows only under `html.can-edit`
(set from `/api/capabilities`).

- [x] One modal, opened from: a click on the **score title** (when editing
      is on; the cover still opens the MusicBrainz panel), the ⋯ menu
      "Edit info…", the shortcut `e`, and ✎ on the rows of Search,
      Favorites, Recent and Browse. The format's fields (a multi-line
      notice/instructions as a textarea), "Rename the file: {pattern}" with
      the new name previewed (a debounced dry run), Save → toast; errors in
      the modal; a 409 offers "Read it again"
- [x] "Use MusicBrainz names" button when the file has a sure match
      (`ReadItem.musicbrainz: { artist, album, title }`, read from the
      MusicBrainz db when there is one)
- [x] After a save: selections, favorites and the open tab follow a
      rename; the open score reloads in place (view state kept); the
      library lists refresh
- [x] Rename pattern in Settings (shown only when editing is on); a pattern
      the server refuses keeps Settings open with its message

Server additions: `POST /api/files/metadata` takes `dry_run` (nothing
written, no lock; `new_path` and `metadata` tell what would happen; two
files of one batch never get the same new name) and `musicbrainz_names`.

### 15.4 Batch edit ✅

- [x] "☑ Select" toggle on each of the four lists and a bar
      "N selected · Select all · Clear · Edit info… · Done"; a song line
      (≡ Songs) checks or unchecks all its versions; leaving Select forgets
      the selection
- [x] Search "Select all" and ✎ on a search group header take **every
      matching file**, not only the rows loaded:
      `GET /api/search/paths?<search params>[&group=…&group_key=…]` →
      `{ paths, total }` (at most 2000, the save limit; more → a toast says
      only the first 2000 are taken). `group_key=` (empty) is the group of
      files without a name. ✎ also on Favorites group headers
- [x] The modal shows "(mixed)" for fields that differ (↺ puts "keep each"
      back), and a hint for a field some selected formats lack ("not stored
      in N files"); only fields touched are written; "Review changes…" (dry
      run) lists per file the values and the new name, then "Save N files"
      and a result per file (saved / unchanged / failed, skipped fields,
      warnings). No live progress: one request, at most 2000 files
- [x] "Use MusicBrainz names" checkbox for the selection (artist, album and
      title fields disabled): each file takes its own sure match; a file
      without one keeps its names, gets the warning "No sure MusicBrainz
      match" and still gets the other fields

### Settled questions (2026-12-07)

1. A match chosen by hand (Review panel) is kept after an edit; an
   automatic one is redone.
2. Desktop app: `allow_edit` on by default (`allow_edit = false` turns it
   off).
3. A file changed on disk since it was shown is refused (stamp of size +
   mtime; 409), never overwritten.

### Later

- Drop the `.bak` once the patchers have been tested by the community
- Edit the year (no field in GP files; MusicBrainz has it) and per-track
  names

---

## Part 16 — Organize the library

Goal: sort scores downloaded from many tab packs into one folder layout,
`<letter>/<artist>/<title>`, from a dedicated modal: choose what to
organize, see where every file goes, then move them.

Decided with the user (2026-12-07):

- **Names come from MusicBrainz first** (sure match), then the file's own
  info, then a guess: `Artist - Title` read from the file name, else the
  parent folder as the artist (`Metallica/One.gp5`); guessed names are
  marked in the preview
- **Scope**: the whole library or one folder (a button on folder rows in
  Browse, and on the current folder); files always go to the layout under
  the library root
- **Orphans**: an artist with exactly one file in the library gets no
  folder of its own; the file goes to an orphan folder under its letter,
  its name starting with the artist: `M/_Orphan-tracks/Mew - Comforting
  Sounds.gp5`. The folder name is set in Settings (default
  `_Orphan-tracks`)
- **Companion files** (a lyrics PDF, the user's notes about effects…), an
  option: when on, the other files next to an artist's scores move to that
  artist's folder whatever their name. In a folder whose scores go to
  different places, a file named like a score follows it and the others
  stay (listed); an orphan's companions get the artist in front
  (`Mew - lyrics.pdf`)
- **`{letter}`** skips a leading The, Les, La, Le, L', Die, Der, Das, El,
  Los
- **The edit dialog** (Part 15) also offers "Move to its place in the
  layout", for one file or a batch
- **No undo, no history**: the preview is the safety; the modal says the
  moves can't be undone
- Like Part 15, only with `--allow-edit`

```
M/
  Metallica/
    One.gp5
    One - lyrics.pdf        ← companion
    Fade to Black.gp5
  _Orphan-tracks/
    Mansun - Wide Open Space.gp5
    Mew - Comforting Sounds.gp5
```

### 16.1 Layout and plan (server) ✅

`web_server/src/service/organize/` (`layout.rs`: pattern, `{letter}`,
placement; `names.rs`: MusicBrainz → file → guesses; `mod.rs`: the plan),
`http/organize.rs`. The rename pattern's parser (`metadata/rename.rs`) is
shared: same cleaning, same "an empty value takes its separators".

- [x] Settings (`POST /api/settings`, checked): `layout_pattern` (default
      `{letter}/{artist}/{title}`; tokens `{letter}` `{artist}` `{album}`
      `{title}` `{year}` `{format}`; `/` between folders, at most 6; the
      file name needs `{title}`; a folder of plain text is kept, `Tabs/…`),
      `orphan_folder` (default `_Orphan-tracks`; no `/ \ : * ? " < > |`,
      no leading/trailing dot), `move_companions` (default on)
- [x] `{letter}`: first letter after a leading article, accents folded,
      upper case (`Édith Piaf` → `E`, `L'Arc~en~Ciel` → `A`, `Кино` →
      `К`); digits and symbols → `#`
- [x] `{year}` from a sure MusicBrainz match only; a missing album or year
      → `_Unknown album`, `_Unknown year`; a score without a title keeps
      its file name; **no artist → "can't place"** (when the layout uses
      `{artist}` or `{letter}`): it stays, rather than filling an
      `_Unknown artist` folder
- [x] Names made safe like the rename (`AC/DC` → `AC_DC`); an existing
      folder whose name differs only in case or accents is reused, and for
      the artist folder one that differs as artist names do (`Beatles` for
      "The Beatles"); among new folders the first spelling planned wins; a
      taken file name gets `(2)`; new paths over 250 characters are
      flagged (`long_path`, Windows)
- [x] `POST /api/organize/plan { path? }` (a folder; the library without)
      → `{ scope, layout, orphan_folder, move_companions, items, left_behind,
      counts, library_counted }`; an item: `{ path, new_path?, status: move
      | clash | cannot_place, names: { artist, album, title, year }, sources:
      { artist?, title? } (musicbrainz | file | file_name | folder), orphan,
      outside_scope?, long_path?, companions?: [{ path, new_path }], stamp
      }`. Scores already in place are counted, not listed. 403 when editing
      is off. A score's own names come from its index row when the file is
      as indexed, else from the file (not added to the index). Artists'
      files are counted over the library: the scope's names + the index's
      other rows (MusicBrainz names first, no guessing);
      `library_counted: false` without the index
- [x] File-name guess: a leading track number dropped, `_` as spaces when
      the name has none, `Artist - Title` split at the first `-` (when the
      artist is known, only a name starting with it is split). Folder guess:
      not the library root, a one-character folder (`M`, `#`), the orphan
      folder nor one starting with `_`
- [x] Companions: `.bak` of a score, hidden and system files
      (`.DS_Store`, `Thumbs.db`, `desktop.ini`) never count; a companion
      named like a score follows it renamed like it (`One.pdf` →
      `One (2).pdf`)
- [x] An orphan outside the scope whose artist gains a file here leaves the
      orphan folder too (`outside_scope: true`). Not done the other way: an
      artist folder down to one file goes back to orphans only when that
      folder is organized
- Known limit: a file in the way counts as taken even when it moves away
  in the same plan (the new file gets `(2)`); 16.3 checks every name
  again when moving (a planned `(2)` stays `(2)` when it is free then)

### 16.2 Organizer modal ✅

`organizePlan.ts` (pure: groups, choice, tree, settings diff; tested),
`organizeDialog.ts` (the modal, `#organize-dialog`). The plan answer gained
`root` (new paths are shown under it). Decided with the user: grouped list
with a tree toggle; the layout settings live in the modal only (not in
Settings); opened from three places; Move shown but disabled until 16.3.

- [x] Opened from 🗂 on each Browse folder row (that folder), "🗂 Organize…"
      next to the breadcrumbs (the folder shown) and "Organize library" in
      the Library side nav (the whole library); all only when editing is on
      (`edit-only`)
- [x] Top of the modal: Folders (layout), Orphan folder, "Move the other
      files…" — saved to the user settings when changed (typing waits
      600 ms), then the plan is made again; a refused value shows the
      server's message. Unticked files stay unticked across new plans
- [x] Summary: to move, already in place, guessed, can't place, companion
      files, left behind; a note when the index is off (artists counted in
      the folder only)
- [x] List: groups Will move, Name taken there, Guessed names, Can't place
      (each with a group checkbox, tri-state), then Left behind (no
      checkbox). A row: old path (under the folder organized) → new path
      (under the root), companions under it, tags (orphan, outside this
      folder, path too long, "artist "X" from the file name/the folder").
      200 rows per group, then "Show more". Guessed and Can't place have
      "Fix in editor…" (Edit info opens on top; after a save the plan is
      made again)
- [x] Tree: the folders the ticked moves make, folders first; letters and
      artists open (all of it under 300 files), deeper folders built when
      opened; companions shown under their score, following its checkbox
- [x] Footer: "Moving can't be undone.", "+ N companion files", Close, and
      "Move N files" (disabled until 16.3)

### 16.3 Applying ✅

`service/organize/apply.rs` (the moves, the job, the cleanup), `Run` in
`organize/mod.rs`; the dialog's progress and result views. Decided with
the user: a folder left with only system files is kept (listed); the
modal can be closed during a run (it keeps going, a toast tells the
result, reopening shows the progress); a name taken at move time gets the
next free one (said in the result); the edit-dialog move is 16.4.

- [x] `POST /api/organize/apply { path?, moves: [{ path, new_path, stamp,
      companions? }] }` (body up to 64 MiB, at most 50 000 scores) starts
      the run and answers its status; `GET /api/organize/status` → `{
      running, done, total, moved, not_moved, current?, result? }`; `POST
      /api/organize/cancel` stops it after the file it is moving. 403 when
      editing is off, 400 with no file or too many, 409 while a run goes on.
      One run per server
- [x] Per score, one at a time and between Part 15's saves (the same lock):
      under the root and a score → stamp as planned (else skipped:
      `changed`) → new path checked (absolute, under the root, no `..`,
      not hidden, same extension: else `invalid`) → folder made (and
      checked under the root once made) → moved under the planned name or
      the next free one (`(n)` counted again from the plain name; never
      over a file) → `.bak` follows → companions follow (one named like the
      score keeps matching a new `(n)` name) → what the server knows
      follows (`MetadataService::follow_move`: index row, favorites,
      recents, licks, setups, MusicBrainz match, open sessions)
- [x] A move is a rename; across disks a copy to a hidden temporary file,
      synced, size checked, renamed into place, then the original removed
      (or the copy, when the original can't be)
- [x] Then the folders the run moved files out of are removed when empty,
      and their parents that become empty: up to the folder organized
      (kept), up to the root for those outside it; a folder left with only
      `.DS_Store`/`Thumbs.db`/`desktop.ini` is kept and listed
- [x] Result: moved (with `renamed`, companions, warnings), not moved
      (`changed | missing | invalid | io` with a detail), removed folders,
      kept folders, cancelled
- [x] Dialog: Move (enabled with ticked files) → progress bar, "N of M",
      the file being moved, Cancel, Close; the run is watched by the page
      whether the dialog is open or not (and picked up after a reload).
      Result view: counts, then lists (not moved, free names, warnings,
      kept folders; 200 rows each), Plan again, Close. The page follows the
      moved files: tabs, stars, checked files, Browse leaves a removed
      folder, lists refresh

### 16.4 Move from the edit dialog ✅

`move_to_place` on `POST /api/files/metadata`; `organize::place_files`
places the files through the organizer's own placement (`place_all`, now
shared with the plan). Decided with the user: placed as the organizer does
(MusicBrainz names first, then the info being saved); Move replaces Rename;
its artist's file waiting in the orphan folder moves too; same-name
companions follow; a folder left empty is removed.

- [x] Edit info: "Move it to its place in the library: {layout}" under
      "Rename the file"; ticking it unticks and disables Rename. One file:
      the preview shows where it goes (the folders that change: `→
      M/Mew/Comforting Sounds.gp5`), what moves with it (`+ a.pdf → …`,
      `also moves: Mew - Snow.gp5 → …`), and why it can't be placed; "It
      is in its place already" when so. A batch: the same lines per file in
      the review and the result
- [x] Server: the save reads and patches each file in memory first, then
      places the batch together with the names each file will hold (two
      files of one artist in a batch aren't orphans), then writes and moves
      each one (folder made and checked under the root, `.bak` follows),
      its same-name companions and its artist's orphans (`also_moved`,
      stamp checked, their companions too); what the server knows follows
      for all of them; emptied folders are removed up to the root
      (`removed_folders`). 400 for `rename` with `move_to_place`; no artist
      → it stays, with a warning
- [x] Placement (organizer too): an artist whose folder in the layout
      already holds another score isn't an orphan, even when those files
      aren't in the index (or the index is off)
- [x] Page: the orphans that moved follow (tabs, stars, checked files);
      Browse leaves a removed folder

### Open points (my proposals, to confirm)

1. ~~Companions in a mixed folder~~ — decided: same name follows, the
   others stay (listed)
2. ~~Orphans' companions~~ — decided: the artist in front
3. ~~System files~~ — decided: never moved; a folder holding only them is
   kept (listed in the result)
4. ~~The orphan sibling~~ — decided: a move from the edit dialog that
   ends an orphan moves the first file out of the orphan folder too, shown
   in the preview
5. Files of the scope still waiting for a MusicBrainz match: the modal
   says how many and offers to match them first (queued at priority
   "opened")

### Later

- Album folders by default once MusicBrainz names cover most files
- A threshold for orphans ("fewer than N files") if one file proves too
  strict
