# Web Server Roadmap

A browser-based score viewer and analysis tool built on **axum** (Rust backend) and
**alphaTab** (JavaScript score renderer). The server runs locally; the user opens
`http://localhost:<PORT>` in any browser. The `web_server` crate is a
self-contained binary (`score_server`) that serves static assets and a REST API;
the desktop app ([Roadmap-desktop.md](Roadmap-desktop.md)) wraps the same server.

Usage, flags and configuration: [`web_server/README.md`](../web_server/README.md).
Related roadmaps: [MuseScore](Roadmap-mscz.md),
[MusicBrainz](Roadmap-musicbrainz.md), [desktop](Roadmap-desktop.md).

Done parts are summarized below: what exists and where to find it. The open
items of each part are kept as they were planned.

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

alphaTab loads the raw score bytes directly in the browser (no server-side
conversion for rendering). The Rust backend computes what alphaTab does not
provide (repeat expansion, form clustering, fingering, track indicators), keeps
the library index and the user's data, and writes files when editing is allowed.

---

## Part 1 — Project Bootstrap ✅

axum + tokio server (`--port`, `--host`, `--no-open`, graceful Ctrl-C), Vite +
TypeScript frontend in `web_server/frontend/` built to `frontend/dist/`, SPA
fallback to `index.html`, `--features embed` (`rust-embed`) for a single binary.
`just frontend-dev` hot-reloads and proxies `/api/*` to axum.

## Part 2 — File Loading ✅

Session store of loaded files (raw bytes, parsed song, `LoadedScore`), expiring
after 1 hour idle. `POST /api/score/upload` (multipart, ≤ 16 MB), `POST
/api/score/open { path }` (restricted to `--root`), `GET /api/score/:id/raw` (what
alphaTab loads), `GET /api/score/:id/info` (metadata, tracks, markers). Accepts
`.gp3/.gp4/.gp5/.gpx/.gp` and `.mscz` (see [Roadmap-mscz.md](Roadmap-mscz.md)
Part 4).

## Part 3 — Score Rendering with alphaTab ✅

Track selector, Notation / Tab / both, zoom, Page / Horizontal layout, measure
numbers, click to place the cursor. Later additions:

- **Print** (⋯ › Print): alphaTab's `api.print()` popup at A4 width, every
  system, black on white whatever the theme; Ctrl+P flows the page itself
  (`print.css`)
- **Transpose** (score bar, −12…+12, view only, per tab): sound included,
  drums never; tab tracks keep their shapes (capo + N or tuned down) with a
  "Capo 2" / "Tune down 2" hint
- **Overlays › Chords** (Off / Names / Diagrams): chords detected per pitched
  track (`src/chords.ts`, the library's `analysis::chords` templates), arpeggios
  included, adaptive windows (bar → halves → beats → onsets); shown as alphaTab
  chords, the file's own chord symbols hidden meanwhile; sounding names

## Part 4 — Playback ✅

- **SoundFont** (`service/soundfont.rs`): `--soundfont` > config > first
  `.sf2`/`.sf3` in `guitar-io/soundfonts/` of the user data folder (`just
  soundfont` downloads one) > alphaTab's bundled Sonivox. `GET
  /api/soundfont/info`, `GET /api/soundfont` (Range, no gzip, so progress works).
  A Settings URL override is applied live; failures fall back with a toast
- **Transport**: play/pause, stop, bar : beat position (metric beats, written
  bars), elapsed/total time, a gliding playback cursor that scrolls the score
  (`src/transport.ts`)
- **Tempo and loop**: speed 20–200 % (`,` `.`), whole-bar loop selection (Set
  loop / Shift+L + two clicks, or drag), loop toggle `l`, count-in
  (`src/practice.ts`)
- **Metronome** (`m`), persisted like count-in

## Part 5 — Analysis Overlays ✅

All under `GET /api/score/:id/analysis/*`, drawn over alphaTab's output:

- 5.1 **Repeats** — brackets with × N, expandable sounding bar sequence (same
  JSON as `score_tool repeats --json`)
- 5.2 **Form sections** — A / B / A' … colour bands, legend strip
  (`?track=&threshold=`)
- 5.3 **Fingering** — finger numbers per tab note, colour-coded; Overlays ›
  Fingering Off / Beside / Colored
- 5.4 **Simile marks** — "%" glyph with the source range in a tooltip

## Part 6 — Navigation and Search ✅

Go to bar (`g`), section ‹ › (`[` `]`) and breadcrumb once form analysis is
loaded, marker search (`markers` in `/info`). "Go to bar" takes the bar's first
playback tick, so it is right after repeats.

## Part 7 — File Browser and Duplicate Detection ✅

`GET /api/files?path=` lists scores under `--root` (hidden entries skipped).
`POST /api/duplicates { dir, threshold, recursive }` streams grouped results via
SSE; fingerprints come from the index for unchanged files (10.3).

## Part 8 — Track Extraction and Export ✅

`POST /api/score/:id/extract { tracks, invert, format }`, `GET
/api/score/:id/download?format=gp5|gpx`, analysis JSON downloads, SVG export
of the whole score from alphaTab's render events.

### Open

- [ ] Alternative: `GET /api/score/:id/svg?measures=1-8&track=<name>` — server-side
      SVG generation via LilyPond or a headless renderer (future / optional)

## Part 9 — Polish and Infrastructure

Done ✅:

- 9.1 Toasts, spinners, structured errors `{ error, detail }`
- 9.2 Settings panel (`localStorage` + user settings in `library.db`); themes:
  UI dark/light, score white / light gray / warm paper / dark (`styles/theme.css`,
  `src/theme.ts`); UI language en / fr (`src/i18n.ts`, `src/locales/`);
  `score_server.toml`
- 9.3 Shortcut help (`?`); the list is in the
  [README](../web_server/README.md#keyboard-shortcuts)
- 9.4 `just build-web`, `--features embed`, `score_server song.gp5` opens a
  file on launch, Docker image (`web_server/Dockerfile`), NixOS module
  (`nix/module.nix`), Windows build (folders through `src/app_dirs.rs`:
  `%APPDATA%\guitar-io`, `%LOCALAPPDATA%\guitar-io`; checked with `cargo check
  --target x86_64-pc-windows-gnu`)

### Open

- [ ] Optional: `cargo-bundle` or `cargo-deb` packaging
- [ ] Windows paths in the frontend: it splits paths on `/` (breadcrumbs,
      file names in the duplicate scan, search, favorites and recent rows), so
      `C:\…` paths show whole; canonical paths also start with `\\?\`, which
      should be hidden

---

## Part 10 — Track Overview and Library Index

### 10.1 Track content indicators ✅

`TrackInfo` in `/info` (`service/track_info.rs`): `has_lyrics`, `has_chords`,
`filled_measures`, `fill_ratio`, `occupancy` ranges, `is_percussion`, `has_tab`,
`capo`, `tuning_name`; tuning always lowest string first. Sidebar icons (🎤 🎸 🎼
⚙ 🥁), a clickable occupancy strip, "Hide empty tracks" (`src/tracks.ts`).
Library prerequisites: GP7 tuning, capo, chord diagrams and per-track lyrics
read from GPIF; lyrics mapped to the optimized model (format version 4).

### 10.2 Lyrics from another track ✅

"🎤 from [track]" under each non-drum track copies the vocal track's syllables
onto it on the client-side alphaTab model (`src/lyrics.ts`): each goes to the
target beat at or before it in the same bar (rests included), colliding
syllables are joined, missing bars dropped; a toast counts them. The track's own
lyrics come back with "none"; remembered per file name.

- [ ] Future: apply the projection in exports by writing a `LyricProjection`
      into the `LoadedScore` before `download` / `extract` (8.1, 8.2)

### 10.3 Library index and search ✅

SQLite + FTS5 index (`store/index/`, `service/index/`) in the user cache folder
(`--index`, `--no-index`), schema version in `user_version` (rebuilt on
mismatch). **Never filled automatically**: Settings › Re-index / Rebuild from
scratch (`POST /api/index/rebuild`, SSE, 409 while running) and the duplicate
scan fill it; incremental by `(path, size, mtime)`, parsed with rayon.

`GET /api/search` combines: FTS text (`q`, prefix terms, bm25), artist / album
exact or `*_contains` (accent and case folded), tunings (several), instrument
family, lyrics, tempo range, "can I play it on mine" (`strings=N`,
`range_low/high`, `octave_shift`, all on one same track), favorites only,
grouping by artist / album / year (`group=`), one row per song with its versions
(`songs=true`, `song=<key>`), sort by title or versions found, notes (10.4).
`/api/search/facets`, `/api/search/suggest` (artist / album, one suggestion per
spelling key), `/api/search/paths` (15.4). Artist and album keys make every
spelling one name; since MusicBrainz phase 5 groups and years come from sure
matches.

Library page (`src/search.ts`, `src/grouping.ts`, `src/suggest.ts`): debounced
search box, filters with counts, suggestions, foldable sticky groups, ≡ Songs,
sort, track icons and a format tag (GP3 … GP7+, MSCZ) per row, index status in
Settings.

**Favorites and recents** live in their own user database (`library.db` in the
user data folder, migrated, available with `--no-index`; `store/userdata/`):
favorites by path + fingerprint (Find / Remove when missing), the last 50 recent
files. `/api/favorites*`, `/api/recents*`.

- [ ] Live updates with the `notify` crate instead of rescanning on demand

### 10.4 Search by notes ✅

Each pitched track's melody line (top note per beat, voice by voice) stored as
pitch-class and interval strings (`store/index/melody.rs`,
`service/index/melody.rs`). `notes=C E G` matches in any octave, `any_key=true`
by intervals; hits carry `note_matches: [{ track, bar }]`.

### 10.5 Licks and riffs ✅

★ Save… next to the loop label keeps the selected bars of one track as a lick or
riff (`licks` in `library.db`, `service/licks.rs`, `src/licks.ts`);
`/api/licks*` with Find / Move like favorites. Opening one shows its track and
loops its bars.

### 10.6 Playing-style indicators ✅

Per track shares of ♪ single notes, ≣ chords, ⌇ arpeggios and 👍 thumb bass
(`service/track_style.rs`), stored in the index (schema 3), sent in `/info`,
search results and `/api/files`; shown from a threshold set in Settings
(default 10 %).

---

## Part 11 — UI redesign ✅

Tab strip (`src/tabs.ts`, `src/shell.ts`): 📚 Library (Browse / Search / Recent /
Duplicates), ★ Favorites (Files, Licks & riffs, 🎤 pinned Artists), 🎛 Gear, then
one tab per open score; drop a file anywhere to open it. Each score tab keeps
its tracks, loop, cursor, scroll and view; tabs come back after a reload. Score
bar on top (overlays, instrument view, timeline, ⋯ menu), playback bar at the
bottom.

- **Pinned artists**: MusicBrainz identity when a sure match gives one, else the
  name's key; an artist view is Library › Search scoped to them
  (`pinned_artists`, `/api/artists*`)
- **Favorite tracks**: ★ per track stars the score; a fresh open shows only the
  first favorite track (`favorite_tracks`, `/api/favorites/tracks/*`)
- **Instrument panel** (bottom): strings or piano view following playback,
  🎮 game mode

---

## Part 12 — Gear and track setups ✅

Say how each track is played on the user's own gear. Model:

```
Gear ──< Preset ──< Part (bar, preset, overrides) >── Track setup ── (file, track)
```

No catalogue of real products: the user defines what they own from kind
templates. Text only for now.

- 12.1 **Gear inventory** (`store/userdata/gear.rs`, `service/gear.rs`,
  `src/gear.ts`, `src/gearPage.ts`): items by kind (guitars, bass, keys, synth,
  effect, amp, multi-effects…) with controls (dial, switch, selector) that keep
  stable ids; `/api/gear*`; 🎛 Gear tab with templates
- 12.2 **Presets** (`presets.rs`, `src/preset.ts`, `src/presetPage.ts`): an
  optional instrument + an ordered effect chain, storing only the values set;
  `/api/presets*`; gear a preset uses can't be removed
- 12.3 **Track setups** (`setups.rs`, `src/setups.ts`, `src/setupsView.ts`):
  named setups per track, one default, parts from a bar with value-only
  overrides; Tracks sidebar › Setups; Overlays › Setups writes the preset's
  name above each part's bar; printing adds the parts and presets in full;
  🎛 Gear › Track setups lists every score with setups (Find / Move / Forget);
  `/api/setups*`
- 12.4 **Import / export** (`service/transfer.rs`): `guitar-io-setups` JSON
  documents with the gear and presets they need; on import, identical gear and
  presets are reused, differing ones come with an "(imported …)" stamp; copy a
  setup between tracks of the library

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

---

## Part 13 — Track timeline ✅

Tracks × bars in the bottom panel (▤ Timeline, Shift+T; tabs Instrument |
Timeline when both are on): `src/timeline.ts`, `src/timelineView.ts`.

- 13.1 **Grid**: every track (hidden ones greyed), cells shaded by notes struck
  per quarter note (░ ▒ ▓ █), a header with sections, bar numbers, repeats and
  voltas, markers, tempo and time signatures, setup parts, loop and cursor.
  Click goes to a bar, drag loops bars
- 13.2 **Reorder tracks** (view only): drag the ≡ handle; applies to the
  timeline, sidebar, staves and print, not to the file. Kept per file in
  `library.db` (`/api/track-order*`), ↺ resets
- 13.3 **Layout switches** (one preference for every score): ↪ played order
  (repeats and jumps unrolled, a bar per pass), ↔ width = duration, ×N collapse
  runs of identical or empty bars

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

## Part 15 — Edit file metadata ✅

Fix title, artist, album… and save them **into the file**, one file or a batch,
optionally renaming it. Only with `--allow-edit` (403 otherwise). The first save
keeps the original as `<name>.bak`.

- 15.1 **Patchers** (`guitarpro/src/io/metadata_patch/`): only the metadata
  bytes are replaced, everything else copied unchanged (GP3/4/5 info block,
  GPIF `<Score>` inside the GP zip or the GPX container, MSCZ `<metaTag>`s and
  first-page texts that read exactly the old value). `compress_bcfz` gained
  LZ77, so edited GPX files are about half Guitar Pro's size. Fields per
  format: [README](../web_server/README.md#editing-metadata)
- 15.2 **Saving** (`service/metadata/`, `http/metadata.rs`): `POST
  /api/files/metadata/read`, `POST /api/files/metadata` (batch ≤ 2000, `dry_run`,
  `rename`, `musicbrainz_names`, `move_to_place`). Per file: stamp check (409 when
  changed on disk) → patch → re-parse check → `.bak` → atomic replace → rename.
  The index, user data, MusicBrainz match and open sessions follow the file
- 15.3 **Edit one file**: click the score title, ⋯ › Edit info…, `e`, or ✎ on
  list rows; rename pattern in Settings (default `{artist} - {title}`); "Use
  MusicBrainz names" for a sure match
- 15.4 **Batch edit**: ☑ Select on the lists (Select all takes every matching
  file through `/api/search/paths`), "(mixed)" fields, Review changes (dry run),
  a result per file

### Later

- Drop the `.bak` once the patchers have been tested by the community
- Edit the year (no field in GP files; MusicBrainz has it) and per-track
  names
- Not checked: opening a patched `.gpx` in Guitar Pro 6 itself (the `.bak`
  covers it)

---

## Part 16 — Organize the library ✅

Sort scores into one layout, default `{letter}/{artist}/{title}`, from a preview
modal; only with `--allow-edit`; no undo (the preview is the safety).

```
M/
  Metallica/
    One.gp5
    One - lyrics.pdf        ← companion
  _Orphan-tracks/
    Mew - Comforting Sounds.gp5
```

- Names from MusicBrainz first, then the file, then a guess (`Artist - Title`
  file name, else the parent folder), guessed ones marked
- An artist with one file goes to the orphan folder under its letter
- Companion files (PDFs, notes) follow their artist's scores (option); system
  files never move
- 16.1 **Plan** (`service/organize/`, `POST /api/organize/plan { path? }`):
  layout tokens `{letter} {artist} {album} {title} {year} {format}`, existing
  folders reused across case / accents / "The", taken names get `(2)`, long
  paths flagged
- 16.2 **Modal** (`organizePlan.ts`, `organizeDialog.ts`): opened from Browse
  folder rows, the breadcrumbs or Library › Organize library; layout settings,
  summary, grouped list or tree, "Fix in editor…"
- 16.3 **Apply** (`organize/apply.rs`, `/api/organize/{apply,status,cancel}`): one
  background run, stamp-checked moves (copy + remove across disks), `.bak` and
  companions follow, emptied folders removed, a result per file
- 16.4 **From the edit dialog**: "Move it to its place in the library" for one
  file or a batch (replaces Rename); an orphan sibling of the same artist moves
  too

### Open

5. Files of the scope still waiting for a MusicBrainz match: the modal
   says how many and offers to match them first (queued at priority
   "opened")

### Later

- Album folders by default once MusicBrainz names cover most files
- A threshold for orphans ("fewer than N files") if one file proves too
  strict
- Known limit: a file in the way counts as taken even when it moves away in
  the same plan (the new file gets `(2)`; the move checks names again)
