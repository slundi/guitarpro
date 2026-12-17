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
- **Mixer** ✅ (`src/mixer.ts`, `src/mixerView.ts`): a third bottom-panel
  tab beside Instrument and Timeline (toolbar 🎚️ Mixer, Shift+M)
  - **User's choices:**
    - placement: the bottom panel, one strip per track in the view's
      order (13.2): M, S, volume, pan, ↺;
    - pan applies when the slider is let go;
    - kept per tab, like the transposition (view only);
    - extras: a master volume, strips starting at the file's mix with ↺
      back to it, the mix in the MIDI export (18.3), and 1–9 solo /
      Shift+1–9 mute while the mixer shows.
  - **Levels:** MIDI's 0–127 (CC7 volume, CC10 pan, 64 the center),
    shown as a percentage and as L/C/R. A track starts at alphaTab's
    `playbackInfo` level ×8, as alphaTab's MIDI generator writes it.
  - **Live:** volume, mute and solo go straight to the synthesizer
    (`changeTrackVolume`/`Mute`/`Solo`). The volume is sent as a factor
    of the MIDI's channel volume. alphaTab has no live pan, so the pan is
    written into `playbackInfo.balance` and the MIDI is made again 300 ms
    after the slider is let go (arrow keys step it). Playback then goes
    on from the same tick, playing again if it was, without a count-in.
    A volume raised from 0 in the file also makes the MIDI again (no
    factor of 0 is heard).
  - **Defaults I picked:**
    - every strip's mute, solo and volume is sent again after each MIDI
      load, so a transposition or a chord rewrite keeps the mix; all 16
      channels are unmuted and un-soloed first (volumes are left alone: the
      metronome has a channel there), because alphaTab keeps channel states
      from the last score;
    - a mute wins over a solo, as in alphaTab's synthesizer;
    - hidden tracks are listed in italics: they still play;
    - tracks sharing a channel in alphaTab change together, and their
      names say so (dotted underline and tooltip);
    - a score with a recorded audio track (GP8) shows a notice and
      disabled strips; only the master volume applies;
    - the master volume is 0–100 %, one browser preference for every
      score (`masterVolume`), double-click for 100 %; double-click on a
      track's volume gives the file's, on its pan the center.
  - **Checked:** a headless Firefox run on `Demo v5.gp5` covering solo,
    mute (keys too), the volume factor, a pan rebuilt while playing (the
    player resumes), the MIDI dialog request and file, and the mix kept
    over a reload.

## Part 5 — Analysis Overlays ✅

All under `GET /api/score/:id/analysis/*`, drawn over alphaTab's output:

- 5.1 **Repeats** — brackets with × N, expandable sounding bar sequence (same
  JSON as `score_tool repeats --json`)
- 5.2 **Form sections** — A / B / A' … colour bands, legend strip
  (`?track=&threshold=`)
- 5.3 **Fingering** — finger numbers per tab note, colour-coded; Overlays ›
  Fingering Off / Beside / Colored
- 5.4 **Simile marks** — "%" glyph with the source range in a tooltip
- 5.5 **Scales** — Overlays › Scales, client-side (`src/scales.ts`): the scale
  of each shown track, passage by passage (14 scales: major, 3 minors, 2
  pentatonics, blues, 5 modes, whole tone, diminished). Passages cut where the
  notes leave the scale (a change lasts 2 bars or more), named by fit, notes
  used and tonic (long, bass, strong-beat and last notes). Name above the bar
  where it starts (on one line with the Setups labels), list in the sidebar
  (click: go there), click a name for the other scales with their fit, the
  notes dotted on the instrument view; names follow the transposition

## Part 6 — Navigation and Search ✅

Go to bar (`g`), section ‹ › (`[` `]`) and breadcrumb once form analysis is
loaded, marker search (`markers` in `/info`). "Go to bar" takes the bar's first
playback tick, so it is right after repeats.

## Part 7 — File Browser and Duplicate Detection ✅

`GET /api/files?path=` lists scores under `--root` (hidden entries skipped).
`POST /api/duplicates { dir, threshold, recursive }` streams grouped results via
SSE; fingerprints come from the index for unchanged files (10.3). The UI no
longer uses it (CLI and tests only): see 7.1.

### 7.1 Notation duplicates, library-wide ✅

Copies of a score often differ only in what isn't notation: a GP3 saved as
GP5 or GPX, another tab writer or advertising notice, tracks renamed or
reordered, another mixer or layout. The index stores a **notation hash**
(`guitarpro::analysis::notation`, xxHash3, `NOTATION_HASH_VERSION`):

- **Per track** (`tracks.notation_hash`, `notation_written`): tuning, capo,
  transpose, then every bar's voices: durations, tuplets, rests, notes (string
  from the lowest, fret or pitch, not for tied notes), ties, techniques,
  graces, harmonics (kind and fret), bends, dynamics, chord names, and the
  lyrics lines anchored to the track. A track with nothing written doesn't count.
- **Timeline** (`notation.timeline_hash`): time and key signatures per bar,
  tempo (bar tempos, tempo events, GP mix-table tempos), markers, repeats,
  endings, fermatas.
- **Score** (`notation.score_hash`): the timeline and the written tracks'
  hashes, sorted, so track order doesn't matter.
- Ignored: titles, credits, notices, beat texts, track names and colors,
  mixer, RSE, layout, file format.

The `notation` table also keeps a bytes hash, a mixer hash, the tab writer and
the notice text (≤ 400 characters), to show how copies differ. A file indexed
without a current notation hash is re-read by the next incremental Re-index
(no schema bump); the panel counts those not hashed yet.

`GET /api/duplicates/library?q=&threshold=&offset=&limit=` groups files **by
song** (the MusicBrainz recording when sure, else artist + title, joined when
files share a notation). In a song, files with the same score hash form a
**cluster**; clusters relate: **contains** (same timeline, all of the other's
tracks), **shares N of M** tracks (naming those that differ), or **similar**
notes (no track shared, note histograms ≥ threshold; off at 1). Songs with a
cluster of ≥ 2 files or a relation are listed; the song's other notations are
counted. Show only: nothing is deleted or suggested to keep. The groups are
cached in the service by root, threshold and an index signature (file and
MusicBrainz match counts, latest writes), so pages and text filters reuse them
(~2 s to group 100k files once, then ~50 ms a page).

Library › ⧉ Duplicates shows them: text filter, similar-notes slider, songs →
notations (A, B…) → files (open on click, format, size, folder, "same bytes",
"track order differs", "mixer differs", tab writer and notice), relations,
"Show more" paging, and a Re-index button while files aren't hashed.

Writer fixes found on the way (a GP3 saved again keeps its notation): a GP3
mix table holding only a tempo was dropped as "just wah"; a GP3/4 tempo
change kept the song tempo for later bars; GPIF export lost mix-table tempos
and wrote GP3 rest notes. Still differing: GP5 tremolo picking isn't written
to GPX.

## Part 8 — Track Extraction and Export ✅

`POST /api/score/:id/extract { tracks, invert, format }`, `GET
/api/score/:id/download?format=gp5|gpx`, analysis JSON downloads, SVG export
of the whole score from alphaTab's render events.

### Open

- [ ] Alternative: `GET /api/score/:id/svg?measures=1-8&track=<name>` — server-side
      SVG generation via LilyPond or a headless renderer (future / optional)

## Part 9 — Polish and Infrastructure ✅

Done ✅:

- 9.1 Toasts, spinners, structured errors `{ error, detail }`
- 9.2 Settings panel (`localStorage` + user settings in `library.db`); themes:
  UI dark/light, score white / light gray / warm paper / dark (`styles/theme.css`,
  `src/theme.ts`); UI language en / fr (`src/i18n.ts`, `src/locales/`);
  `score_server.toml`
- 9.3 Shortcuts in **Settings › Keyboard** (`?` opens it), redefinable: up to
  two keys per action (Ctrl / Alt allowed, browser keys refused), a key taken
  from another action unbinds it there, mixer solo / mute as a key row + modifier,
  Esc fixed; tooltips show the current key (`src/keymap.ts`, `src/keymapView.ts`).
  Defaults in the [README](../web_server/README.md#keyboard-shortcuts)
- 9.4 `just build-web`, `--features embed`, `score_server song.gp5` opens a
  file on launch, Docker image (`web_server/Dockerfile`), NixOS module
  (`nix/module.nix`), Windows build (folders through `src/app_dirs.rs`:
  `%APPDATA%\guitar-io`, `%LOCALAPPDATA%\guitar-io`; checked with `cargo check
  --target x86_64-pc-windows-gnu`)
- 9.5 **Hide percussion tracks on open** (Settings, off by default,
  `hidePercussionOnOpen` in `localStorage`): a fresh open leaves the 🥁
  tracks unchecked in the sidebar, still listed and still heard
  (`tracksShownOnOpen` in `src/tracks.ts`). A saved tab state and the
  favorite-track rule win; a score with only percussion tracks shows them
- 9.6 **Debian package** (`just deb`, cargo-deb; `[package.metadata.deb]` in
  `web_server/Cargo.toml`, files in `web_server/packaging/`): `guitar-io-server`
  with `/usr/bin/score_server` (frontend embedded), a systemd **user** unit
  (not enabled), a menu entry and a commented example config. cargo-bundle
  dropped: the desktop app already gets its .deb / .rpm / .AppImage / .app /
  .msi from the Tauri bundler. A second `score_server` on a taken port opens
  the browser on the guitar-io server already there (`GET /api/server`,
  `src/running.rs`), with the score passed through `/api/score/open`, and
  exits; with `--no-open` a taken port is still an error. Built on Debian /
  Ubuntu only (refused on NixOS)
- 9.7 **Windows paths in the frontend** (`src/paths.ts`): file names, folders
  and breadcrumbs split `C:\…`, `\\server\share\…` and canonical `\\?\…`
  paths; `\\?\` is hidden wherever a path is shown (rows, tooltips, folder
  lines, the organizer and edit dialogs) but kept in what is sent back, so
  the server resolves it unchanged. Breadcrumbs start at the drive (`C:`) or
  the share, with `\` between them. A POSIX path (starting with `/`) is split
  on `/` only: `\` is a valid character in its names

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

- [x] **In exports**: "🎤 Lyrics as shown" in ⋯ (Download as GP5 / GPX),
      Extract and Export MIDI, shown while a choice is active, checked by
      default

      User's choices:
      - **GPX**: the target gets the source's syllables, the source keeps its
        own
      - **GP5** holds one lyric track: the target takes it only when its
        source isn't written (the guitar extracted alone), else the source
        keeps it (notice). The target's syllables on rests move to its next
        note (GP5 puts none on rests; counted in the notice)
      - **MIDI**: lyric events on the target only (no doubles in karaoke);
        "Lyrics" is possible when only the target is picked
      - **GP3–5 lyrics on beats everywhere**: their text is placed on the
        notes as Guitar Pro does, in the optimized model, so a GP5's lyrics
        now sing in MIDI exports too

      Done as:
      - `guitarpro::edit::lyrics`: the projection of `src/lyrics.ts` on a
        `Song` (same rules and tests), `to_track_lyrics`,
        `song_lyrics_from_track` (a track's syllables as GP3–5 text),
        `clear_track_lyrics`
      - `convert/gp_lyrics.rs`: `split_gp_syllables` / `join_gp_syllables` /
        `place_gp_line`, Guitar Pro's placement, checked against the
        syllables GP6–7 placed in 16 000 GPX files (96 % of their lines
        agree; most others hold no syllables): spaces separate (two leave a
        beat empty), cut after each run of hyphens, a word's leading hyphens
        go to the beat before, `+` joins, a line ending in a hyphen leaves a
        beat; rests and fillers take none, tied notes take one. Song-level
        lines are anchored on their track's beats in the optimized model, and
        not written back to GP3–5 beats (the text holds them)
      - `service/lyrics_export.rs`; `/extract` takes `lyrics_from: [{target,
        source}]`, `/download` `lyrics_from=2:0,3:0`; the reply's
        `X-Lyrics-Notice` (JSON: copied, merged, dropped, moved, kept_source,
        unsupported) → a toast for what the format couldn't keep
      - the MuseScore writer writes no lyrics (notice "unsupported"); alphaTab
        places a GP5's text by its own rule (it skips double spaces), so the
        view can differ from an export on such texts

### 10.3 Library index and search ✅

SQLite + FTS5 index (`store/index/`, `service/index/`) in the user cache folder
(`--index`, `--no-index`), schema version in `user_version` (rebuilt on
mismatch). **Never filled automatically** (unless `--watch`, below):
Settings › Re-index / Rebuild from scratch (`POST /api/index/rebuild`, SSE,
409 while running) and the duplicate scan fill it; incremental by
`(path, size, mtime)`, parsed with rayon.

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

**Recently added and the watcher**: `files.added_at` (added to schema 5 in
place, existing rows dated by their mtime) is set once, when a path first enters
the index, and kept on Re-index and Rebuild. The first run under a root dates
the files by their modification time; a file gone and the same content (hash)
found elsewhere keeps its date (a move), so only the rest count as `added` in a
run's summary. `sort=added` (Search's "Sort: newest added"); Library › Recently
added lists the last 100 under a header per day.

- [x] Live updates with the `notify` crate (`service/index/watch.rs`), opt-in:
      `--watch` / `--no-watch`, `watch = true` (CLI wins, off by default). At
      startup an incremental run catches up, then the changed paths are
      indexed (`run::index_changes`: files and folders, there or gone) once
      nothing changed for 2 s (at most 30 s), each batch waiting for the run
      slot. Reads are ignored; a lost track of events (overflow) runs the whole
      root. Open pages follow `POST /api/library/events` (SSE, keep-alive,
      ended on Ctrl+C so the server doesn't wait for them; through the desktop
      app's stream channel): the Recently added list and Settings' status
      refresh, and a toast says "N new scores" (batches close together merge)
      with Show. Settings' status says "watching for changes".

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
- 13.4 **Merge tracks** (lead + solo, needs `--allow-edit`): ⊕ picks two
  tracks, a preview row shows green where one plays, red where both do.
  A wins clashes; click cycles A → B → both (as voices: 1/2/4 per bar in
  GP3–4 / GP5 / GPX–GP–MSCZ), Shift+click a section. B is re-fretted by pitch
  onto A's tuning, notes out of reach dropped (orange). The new track is
  appended to the file (full re-encode, `.bak`, warning for GP7/MSCZ loss),
  shown after A, originals muted. `guitarpro::edit::merge_tracks`,
  `/api/score/{id}/merge[/preview]`

### Later

- Reordering written into the file (export with the new order)
- Per-bar playing style in the cells (♪ ≣ ⌇: the style analysis per bar),
  and each bar's pitch range as a line inside its cell

---

## Part 14 — Tags ✅

The user's own words on files: plain (`to learn`) or in a namespace
(`ambiance:calm`, `band:proposal`). Kept in `library.db` (migration 10),
never written into the files.

- 14.1 **Tagging**: 🏷 in the score bar and on the rows of Browse, Search,
  Favorites and Recent opens a small editor with suggestions; a new word
  creates the tag. ☑ Select › 🏷 Tags… does several files at once (a dashed
  chip is on some of them only: ＋ puts it on all). `src/tags.ts` (pure),
  `src/tagsView.ts`
- 14.2 **Filter**: a Tags menu in Search and Favorites (☑ with, ≠ without) and
  typed words in their boxes: `ambiance:calm`, `-band:proposal`,
  `ambiance:"very calm"`, `ambiance:` (any of them), `tag:calm` (by its name,
  in any namespace), `-tag:` (untagged). Tags of one namespace are
  alternatives, everything else must match. Only namespaces that exist are
  read this way (`AC:DC` stays text)
- 14.3 **Group by a namespace** in Search and Favorites: a file with two values
  is under both (and counts twice in the total), those without one last
- 14.4 **Favorites › Tags**: the tags with their files, to list, add, rename
  (onto another: merged) or delete; per namespace its name, its color (8, for
  dark and light) and "One value per file" (a new tag replaces the other; files
  that had several keep them until tagged again)
- 14.5 **Moved files**: tags follow renames and moves made in the app. At the
  end of an index run, those of a file gone go to the only indexed file with
  the same notes; with none or several (a `.gp` next to its `.gpx`) it's
  listed under Favorites › Tags with Find / Forget

API: `/api/tags*` (`src/http/tags.rs`), and `tags=`, `without_tags=`,
`group=tag:<id>` in `/api/search`.

### Later

- Tags per track (who plays it is Part 21)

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

---

## Part 17 — Search speed at 170k files

Typing in Library › Search shows results about 8 s later. Measured on a real
index (179k files, 673k tracks; MusicBrainz: 30k artists, 703k albums, 119k
matches):

- Filters and a full-text-only query: 1–100 ms; not the problem
- A word found in a MusicBrainz name (`names_have_word`) takes the slow
  path: each word scans all 703k album titles and 30k artists through
  `fold_words()` (the whole MusicBrainz tables, not only matched names),
  joins the matched files back by path, and the full text query is
  materialized and LEFT JOINed to every file, all twice (count, then page)
- Stale searches are never cancelled: each debounced keystroke runs to the
  end and the next one waits behind it
- ≡ Songs: about 0.7 s for its `count(DISTINCT …)` over the MusicBrainz
  joins; grouping: 0.3–0.6 s for the group counts

- 17.1 ✅ **Measure**: every search statement is timed
  (`store/index/timing.rs`): debug lines per step (name words, count,
  page, songs count, song page, completion: matches / snippets / tracks /
  artists, groups, suggest, facets, connect) inside a `search{q=…}` span,
  a warning from 100 ms, the request's total at debug
  (`RUST_LOG=web_server=info,web_server::store::index::timing=debug`).
  `just bench-search` (`web_server/benches/search.rs`) types searches one
  character at a time (plain, ≡ Songs, grouped by artist, artist
  suggestions) on a synthetic library (179k files, 665k tracks;
  MusicBrainz 30k artists, 703k albums, 118k matches; built in ~18 s,
  kept with `SEARCH_BENCH_DIR`) or on real databases
  (`SEARCH_BENCH_INDEX`, read-only). Baseline, every keystroke over the
  150 ms target:

  | median per keystroke | plain | ≡ Songs | grouped | suggest |
  | -------------------- | ----- | ------- | ------- | ------- |
  | synthetic            | 2.5 s | 2.5 s   | 3.6 s   | 0.64 s  |
  | real (179k files)    | 1.9 s | 2.0 s   | 2.7 s   | 0.37 s  |

  Worst on the real index: "master of p" 6.8 s plain, 9.9 s grouped. A
  word in a MusicBrainz name puts count, page and groups on the slow path
  (0.5–3 s each), and the page's snippets then cost another 0.8 s (a
  second full text query filtered by rowid); a word in no name still
  scans every name (0.5–0.8 s in "name words"). Artist suggestions
  (0.15–0.4 s) are also over the target
- 17.2 ✅ **All text in one index**: `files_text`
  (`store/index/text.rs`) holds the file's own text (title, artist,
  album, author, tracks, file name) and its sure match's names (artist
  name, artist + alias keys, album title, song title). One `MATCH` finds
  both, so `names_have_word`, `word_clause` and the name scans are gone.
  - A word matches as a quoted prefix in every column but the keys, or as
    a whole artist key in `mb_keys`.
  - bm25 weights (1 for own text, 0.01 for names) rank the file's own
    text first.
  - Snippets come from the own-text columns only (the one with the most
    matched words). ≡ Songs gets them in one pass over the matches.
  - `prefix = '1 2'` speeds up the first keystrokes, for 14 % more file.
  - The file name stem goes in only when the title is blank.
  - `schema::prepare` builds the table **in place** from `files_fts`
    plus the attached MusicBrainz database, then drops `files_fts`. The
    real 179k-file index took 5.7 s, with no re-parse.
  - Names stay current through:
    - index runs, which write a file's own text and names;
    - a user correction or clear, a crawler match, and a metadata edit,
      which update the names of their paths;
    - a dump import's local matching, and a background check at startup,
      which update every changed row.
  - The index's connections attach MusicBrainz (`set_musicbrainz` at
    wiring).

  | median per keystroke | plain | ≡ Songs | grouped | suggest |
  | -------------------- | ----- | ------- | ------- | ------- |
  | synthetic            | 46 ms | 87 ms   | 59 ms   | 0.64 s  |
  | real (179k files)    | 11 ms | 17 ms   | 16 ms   | 0.37 s  |

  "master of p" on the real index went from 6.8 s to 17 ms. Still over
  150 ms:
  - one or two letter words in ≡ Songs (up to 1.1 s real, 1.6 s
    synthetic) and grouped (up to 0.57 s real, 0.84 s synthetic). The
    song or group page ranks every matching file: that is 17.4;
  - plain "t" (155 ms);
  - artist suggestions (not touched).
- 17.3 ✅ **Cancel stale searches**
  - **Client:** `latestRequest()` (`search.ts`) aborts the previous
    request when a new one starts, or when the search is cleared. It
    covers the search list (Library, an artist's view) and the artist and
    album suggestions, including Favorites › Artists. The sequence check
    still drops late answers.
  - **Server:** `cancellable` (`service/index/mod.rs`) runs search, paths,
    suggest and facets. A drop guard raises a flag when axum drops the
    request's future, which happens when the client aborts or disconnects.
  - **Why not `get_interrupt_handle`:** a progress handler checks the flag
    every 10k SQLite steps. An interrupt only stops the statement running
    at that moment, and a search runs several in a row, so an interrupt
    between two of them would be lost. This needs rusqlite's `hooks`
    feature, which adds no crate.
  - **Log:** the request's total says done, cancelled or failed.
  - **Checked on the real index:** a ≡ Songs "t" that takes 1.7 s in full
    stopped about 1 ms after its client gave up at 300 ms. Nothing ran
    after the stopped statement.
- [ ] 17.4 If ≡ Songs or grouping are still slow after 17.2: a stored
      group artist key on `files` (the sure match's name key, else
      `artist_key`), updated with the matches like 17.2, so songs and
      groups count without the MusicBrainz joins
- [ ] 17.5 Artist suggestions (0.4–0.7 s per keystroke): not part of the
      text index

---

## Part 18 — MIDI export

- 18.1 ✅ **⋯ › Export MIDI…** in the browser (`src/midiExport.ts`): a
  dialog lists every track in the view's order (13.2), the shown ones
  checked, All / None → one `.mid`, format 1: a conductor track (song name,
  tempo map, time signatures, a marker where each played pass of a section
  starts), then one named track per picked track (programs and channels as
  played, drums on channel 10), all ending together. As heard: repeats and
  jumps unrolled, the tab's transposition applied, the written tempo (not
  the practice speed), no metronome or count-in. Named `{title}.mid`, or
  `{title} - {track}.mid` for one track. alphaTab's `MidiFileGenerator`
  runs over the whole score with `AlphaSynthMidiFileHandler` in SMF1 mode
  (no alphaTab-only events; per-note bends become pitch wheel, so a bend
  bends the whole channel); the file is laid out by `writeMidiFile`, each
  event writing its own bytes (replaced by 18.2's server export)
- 18.2 ✅ **MIDI writer in Rust**, with optional lyrics
  (`guitarpro/src/audio/midi_export/`: `score_to_midi(score, options)`,
  options = tracks in order, `lyrics`, `transpose`)
  - **Same file layout as 18.1:**
    - a conductor track first: title, copyright, tempo map, time
      signatures, and a marker on each played pass of a section;
    - then one named track per picked track, all ending together;
    - 960 ticks a quarter.
  - **Play order:** from `Arrangement`, at most `MAX_PLAYED_BARS` (10,000)
    bars, else refused. Ties are joined; tuplets are timed as written.
    A `%` measure repeat, or a GP simile mark on an empty bar, plays the
    bar it repeats.
  - **Tempo:** each bar starts at the tempo in effect where it's written,
    so a D.C. plays the opening tempo again. Changes inside a bar come
    from tempo events and GP mix tables.
  - **Channels:** each track keeps its score channel when it's free,
    else takes the first free one; drums go on channel 10. The setup at
    tick 0 is program, bank, CC7 and CC10. GP3–5 volume and balance are
    on a 0–16 scale and are multiplied by 8, as alphaTab does.
  - **Notes (user's choice: "core + bends"):**
    - velocity: the note's own, else the dynamic in effect, else forte;
      ghost −16, accent +16, heavy accent +32;
    - dead notes sound 31 ms, palm mutes 83 ms (alphaTab's fixed
      times); staccato is halved;
    - let ring holds until a rest or a note on the same string, at most
      a bar;
    - GP3–5 grace effects, GP6–7 grace beats and MusicXML/MSCZ grace
      notes play before the beat, or on it when marked so;
    - bends and the whammy bar drive the pitch wheel, with a range of
      ±12 semitones set by RPN only on tracks that bend; it re-centers
      on the next unbent note;
    - the capo is added and the transposition applied (not to drums).
  - **Not rendered:** vibrato, trills, tremolo picking, slides, harmonics,
    swing, and mix-table volume or pan changes.
  - **Lyrics (user's choices):**
    - FF 05 lyric events on the track that sings them, at each
      syllable's onset, on every pass;
    - line n is sung on repeat pass n. The choice is made per bar: a bar
      without line n sings the first line it has;
    - each syllable ends with "-" when the word goes on, else its
      elision sign or a space.
  - **Overfull bars** (from misread files) drop their beats past the
    bar's end.
  - **CLI:** `score_tool export-midi -i in.gp5 [-o out.mid]
    [--track-index 2,0] [--tracks name,…] [--lyrics]
    [--transpose=-3]`.
  - **Server:**
    - `GET /api/score/:id/download?format=mid[&lyrics=true]`: all tracks;
    - `POST /api/score/:id/extract {tracks, invert, format: "mid",
      lyrics, transpose}`: tracks in the order given; transpose must be
      within ±12 (400 otherwise).
  - **⋯ › Export MIDI…** now calls `/extract`. It has a **Lyrics**
    checkbox, enabled when a picked track sings (🎤 in the list), and
    sends the tab's transposition. View-only chord rewrites (19.2) aren't
    exported.
  - **Checked:**
    - a strict SMF reader in the tests (every note ends, all tracks end
      together) on every GP test file;
    - fixture tests: repeats, tempo, capo, bends, palm mute, dead notes,
      graces, lyrics and verses;
    - a headless Firefox run of the dialog: 8 lyric events with the box
      checked, none without it.
- 18.3 ✅ **The mixer's levels in the export** (user's choice, see the Mixer
  in Part 4)
  - `MidiExportOptions.mix`: by score track, a `ChannelMix {volume, pan}`
    (0–127) written as CC7/CC10 instead of the file's. A value over 127
    is refused (`MixOutOfRange`), and so is a track that doesn't exist.
    A track that isn't picked is ignored.
  - `POST /extract` takes `mix: [{track, volume, pan}]`; 400 when out of
    range.
  - **⋯ › Export MIDI…** gets a **Mixer's volume and pan** checkbox,
    shown when the tab's mixer changed something and checked by default.
    It sends the levels of the picked tracks the mixer changed. When the
    mixer mutes or solos tracks, the tracks heard start checked instead
    of the shown ones, since hidden tracks play too.
  - The CLI has no mix option.

### Later

- MIDI export from a list selection (batch, one .zip)

---

## Part 19 — Hand effort: chord alternatives and track evaluation

One effort model in the library serves both features: how hard a shape is
for the fretting hand, and how hard it is to move between shapes in the time
the music gives.

- [x] 19.0 **Fingering fixes first** (found with the fingering overlay):
      chord events grouped by onset from the beat cursor, not
      `tick_offset` (always 0 in GP6/7, so one chord per bar); strings
      counted from the lowest, as alphaTab does; the overlay matched on
      (measure, onset, string, fret)
      - `Voice::beat_starts`: the later of `tick_offset` and the end of the
      beat before; a GP6/7 grace beat (`Beat::is_grace_beat`) takes no
      time, as alphaTab's `Beat.displayStart`. Onsets at 960 per quarter
      (`fingering::voice_onsets`)
      - `InstrumentKind::string_order()`: the tuning is stored in string
      order, so a tuning going down means GP3–5's numbering from the top.
      The fingering gives notes on one fret their fingers from the lowest
      string up, and anchors a barre on its lowest string, in any format
      - the report: `onset` on each assignment, strings from the lowest,
      sorted; a track without tab (drums) stays listed, empty. Grace notes
      get no finger. The Beside overlay, the Colored style, game mode and
      `score_tool fingering --annotate` all match on the onset
      - GP3–5 reader fixes found on the way: the second voice started
      where the first ended, and tuplets lasted ×3/2 instead of ×2/3
      (`Duration::convert_time`)
      - checked: the same piece as GP5 and GP7/GPX gives the same report;
      on 244 GP test files every assignment hits one alphaTab note, but
      for 3 files our reader reads other notes than alphaTab (below)

      Found, not fixed: `Demo v5.gp5` "Solo Guitar" reads notes from bar 39
      where alphaTab has whole rests (bar 38 has quarter triplets);
      `Chords.gp3` and `the-beatles-let_it_be.gp3` read other frets and
      durations than alphaTab (GP3 reader misparse)
- [x] 19.1 **Effort model** (`guitarpro/src/analysis/effort.rs`), for
      fretted tracks with tab (guitar, bass, ukulele…):
      - shape cost: fret span (wider low on the neck), fingers needed with a
      barre, stretch between adjacent fingers, high positions, muted
      strings inside the shape; impossible shapes flagged
      - move cost: position shift distance, fingers lifted and placed,
      divided by the time available (tempo × durations)
      - per beat, per bar, per track; unit tests on known shapes (open C <
      F barre < wide jazz voicings) and runs

      Chosen: the model does its **own fingering search** (19.0's overlay
      fingering stays as is); a track's score is the **90th percentile** of
      its bar efforts, the hardest bar apart.
      - `Neck`: fret positions in mm from the scale length, guessed from the
      tuning: guitar 648, 7–8 strings 686, bass 864, ukulele/mandolin 380
      - `shape_fingerings(shape, neck)`: every playable assignment (a
      higher fret takes a higher finger; one finger flat on one fret is a
      barre, not over an open string or a lower fret, two barres never on
      one fret), cheapest first. Cost: 0.5 a finger, a barre 1 + 0.2 per
      string past two (+0.75 not the index), 3 × squared stretch past rest
      (index–middle 45 mm, middle–ring 36, ring–pinky 30), crowding past
      two fingers on a fret, cramped high frets, 0.04 a fret above 12, 0.3
      a muted string inside a 3+ note chord. Past 140 mm of span, or with
      no assignment: impossible (+8, still counted)
      - `move_cost(from, to, seconds, neck)`: 0.5 to shift at all + 0.5 per
      36 mm travelled, 0.5 per finger placed, 0.1 per finger lifted, ×
      0.5 s ÷ the time between the onsets (at least 0.05 s)
      - `sequence_effort` / `track_effort(score, track)`: best path over
      the shapes (open-string beats leave the hand free), beat = shape +
      move in, bar = mean (peak kept), drivers for 19.3: widest span,
      shifts per minute, barre share, peak notes per second, impossible
      shapes. Tempo per bar from the timeline (mid-bar tempo events
      ignored); dead (x), tapped, grace notes left out
      - references: open E, Am, C, G, D 1.57; B7 2.47; Bm barre 3.77; F
      barre 3.97; frets 1–5 spread 4.48. All GP test files take ~0.1 s
      together
- [x] 19.2 **Chord alternatives**: click a chord above the staff (the
      detected ones of Overlays › Chords, or the file's own) → a popover
      with two lists, each with diagrams, sorted by effort (the shape, plus
      the moves from the chords before and after as they are written), the
      written one marked:
      - **Same notes**: the written pitches on other strings / frets; the
      sound doesn't change, arpeggios keep their order
      - **Other voicings**: the same chord (root, quality, slash bass) with
      other notes or octaves; for block chords only, since it would change
      an arpeggio's melody

      Fret limit 24 and the track's tuning and capo, on the shapes shown
      (transposed view included). Stateless `POST /api/chords/alternatives
      { tuning, capo, notes, chord, before, after }` on the 19.1 model.
      Picking one rewrites those beats **view-only** on alphaTab's model,
      per tab like transpose (kept in the tab state, ↺ Written restores);
      the fingering and chord overlays follow

      Done as:
      - library `analysis/alternatives.rs` (`chord_alternatives`): same
      notes = every placement of the written pitches on distinct strings
      within reach; voicings = per lowest fretted fret, a 5-fret window,
      chord tones only, the written pitch classes and the root present, the
      bass (slash or root) lowest, as many notes as written or one more
      (fewer thinned it), never the written pitches again; cost = cheapest
      fingering's shape + the moves from / to the neighbours past their own
      cheapest shape (open-string neighbours leave the hand free). Voicings
      keep the cheapest per hand position (else eight variants of one
      place), impossible ones dropped; 8 per list, the written one always
      in "same notes". Open C ≈ 1.4 ms
      - endpoint answers each alternative's notes (same notes: in the order
      asked) with fingers, barres, shape / moves / total, position,
      impossible, written; a bad request is 400 "Invalid chord"
      - client: a chord is the beats of the detected chord (or the beat of
      the file's own); **block** = every onset strikes the same strings and
      frets (a bar strummed again counts), one voice only; neighbours = the
      notes struck just before / after on the staff, as written, timed at
      the bar's tempo. The click is on the chord's name text; alphaTab's bar
      bounds cover the staff lines only, so the staff nearest below wins
      - `chordRewrite.ts` edits the loaded model in place (strings, frets,
      lookups, extremes; a whole chord held by ties is held as the new
      notes, partly held notes follow one by one) and restores it exactly;
      alphaTab's `finish()` isn't run again (it would link twice). Picks
      in `ViewState.chords` by beat address; "↺ Written chords (n)" in the
      score bar resets all
      - checked live in headless Firefox on Demo v5 (C5 arpeggio, Bb/F
      voicing, reload, Escape)
- [x] 19.3 **Track effort in the index** (next schema version: one full
      re-index, started from Settings as always): per tab track a level
      (easy … very hard) with its score, its hardest bar and what drives it
      (widest stretch, shifts per minute, share of barres, peak notes per
      second). Shown as a badge per track in the sidebar and the search rows;
      ≡ Songs gets an "easiest first" version sort and a filter "effort up
      to", both on the same track as the instrument filters. The timeline
      gets a per-bar effort shading switch (computed at open, not stored)
      Done as:
      - calibrated on 3,000 random library files and 373 of songs known
      easy and hard: thresholds (where medium / hard / very hard start)
      guitar 2.5 / 4 / 6, bass 1.25 / 2 / 3 (a bass scores about half);
      guitar ≈ 42 % easy, 37 % medium, 15 % hard, 5 % very hard. Known:
      Smoke on the Water 3.5, Seven Nation Army 3.9–4.8, Cliffs of Dover
      4.4, Scarified 5.4–8.2, Eruption ≈ 10; Teen Town (bass) 3.5. The
      effort costs about what parsing does (≈ 6.5 ms a file)
      - only **Guitar and Bass** family tab tracks get an effort (GP tabs of
      keys, strings, vocals score up to 300+ on impossible shapes); a track
      played on **fewer than 8 bars** keeps its score but gets no level (a
      few grace notes far apart made 100–500)
      - schema v5: the score, bars played, hardest bar and its effort, and
      the drivers are stored; the **level is derived** in code
      (`store/index/effort.rs`), so thresholds retune without a re-index.
      Families compare through a position (0–1 easy … 3+ very hard, linear
      inside a level), the same in SQL
      - `effort=easy|medium|hard|very_hard` is in the same-track `EXISTS` as
      family, tunings, strings and range; `sort=easiest` joins each file's
      easiest accepted track (none last), songs come by their easiest
      version and a song's versions list easiest first. It isn't a version
      sort: it doesn't turn ≡ Songs on. The filter is remembered with the
      strings and range (the player's level)
      - `/info` computes the effort at open, with each bar's effort and
      level; the timeline's ✋ switch colors guitar and bass bars by it
      (other tracks keep their busy shading), hover tells the bar's effort
      - checked live in headless Firefox on `test/` (re-index, filter,
      sort, badges, sidebar, timeline). Seen there: Demo v5's Solo Guitar
      bar 41 reads as 242 beats in a 4/4 bar, so its "busiest bar" says
      142 notes per second (an overflowing bar, left to the model)
- [x] 19.4 **String skips** in the effort: jumping over strings with the
      picking hand risks hitting the strings between

      User's choices: skips count **between picked notes** (one note or a
      double stop; three or more are strummed) **and inside a double stop**
      (strings between its two notes); a jump costs **per string, by the
      time** it has, like a hand move; **the same for every style** (no
      fingerstyle exception); **everywhere** the model is used (track
      score, timeline shading, Other positions, chord alternatives); the
      index catches up by **backfill on Re-index** with a new driver
      (string skips per minute), the "not rated yet" note **in Search and in
      Settings › Library**; thresholds **retuned to keep the level shares**;
      a skip **weighs half on a bass** (plucked with two fingers)

      Done as:
      - `skip_cost(from, to, seconds, neck)`: the strings between the
      nearest two of the notes picked before and after; (0.25 + 0.25 a
      string) × 0.5 s ÷ the time (at least 0.05 s), × ½ on a bass neck. A
      double stop's inner strings cost 0.3 each in its shape (open strings
      too, so an open double stop isn't free any more). A strum ends the
      chain, held (tied) notes keep it. Dead (x) notes move the pick (x on
      the A between the low E and the D: no skip), a jump into them is free
      (muted). Tapped notes are left out as before. `EFFORT_VERSION` = 2
      - Other positions: the skip between consecutive events and from / to
      the notes before and after the passage join the path cost, so the
      same notes on other strings can win by skipping less. Chord
      alternatives get the double-stop part only (through the shape cost)
      - index: `tracks.effort_skips`, `notation.effort_version`, added to
      version 5 in place. Stale when the version differs **and** the file
      has a track with an effort, so a Re-index reads only files with a
      guitar or bass track (on the library, 169,728 of 174,995: 438 s). A
      `CASE` keeps SQLite from looking up every file's tracks first
      (status 370 → 135 ms)
      - the pending counts (this one and the exact-bars one of 20.5) count
      only files **under the root**: a file opened from elsewhere is never
      read again by a run, so it stayed pending forever (1,139 here)
      - calibration on 3,000 random files and 373 known songs: guitar median
      2.75 → 2.87, bass 1.46 → 1.48. Thresholds guitar 2.6 / 4.1 / 6 (were
      2.5 / 4 / 6), bass 1.25 / 2.05 / 3.1 (were 1.25 / 2 / 3) keep the
      shares (guitar 41 / 38 / 16 / 5 %). Known: Cliffs of Dover 4.4 → 4.8,
      Scarified 7.2 → 8.4, Wonderwall 2.5 → 2.8, Paranoid bass 2.2 → 2.8;
      Smoke on the Water, Eruption, Iron Man, Trooper unchanged. Biggest
      gains: classical and fingerstyle pieces (Sakura 0.9 → 4.0, Asturias,
      a Paganini caprice)
      - checked live in headless Firefox on `test/`: "232 files not rated
      yet…" under the results with "Effort ≤ medium", the same in Settings
      › Library, both gone after one Re-index; tooltips list the skips

### Later

- Write chosen alternatives into exports (like the lyrics projection) or the
  file (`--allow-edit`, a note patcher)
- Fret limit and string count from the user's gear (Part 12 › Later)

---

## Part 20 — Selection actions

What to do with the selected bars. The selection is the loop selection (4.3:
Set loop + two clicks, or a drag); its track is the one the selection started
on, as for licks (10.5). Everything here is **view-only** for now, per tab like
transpose and chord alternatives (kept in the tab state, ↺ restores). Writing
changes into the file comes later.

- [x] 20.0 **Selection menu**: a "⋯" button in `#loop-range` next to ★ Save…,
      and the same menu on a right-click inside the selection (the browser's
      menu elsewhere). ★ Save as lick / riff moves into it. Items greyed out with
      the reason when they don't apply (no tab, drums, no chords…)

      Done as:
      - `src/selectionMenu.ts` (pure, tested): `selectionActions(state)` lists
        the items, each with the reason it's blocked (`PlainKey`) or `null`;
        `barInSelection`, `placeAbove` / `placeAtPointer`, and
        `renderSelectionMenu` (heading, items, the reason written under a
        greyed-out item: a disabled button's tooltip doesn't always show). A
        new item = an id, a label key, a block rule and a case in main.ts's
        `pickSelectionAction`
      - heading: "Lead · bars 5–8", or "Bars 5–8" while the track isn't known
      - a right-click on a beat of a selected bar (any shown track) opens the
        menu at the pointer, **for the track clicked** (it becomes the
        selection's track). Elsewhere, during Set loop, or without a
        selection: the browser's menu. alphaTab ignores non-left buttons, so
        the right-click doesn't change the selection
      - the panel is `position: fixed`, placed from JS: the playback bar
        scrolls sideways (`overflow-x: auto`), which clips an absolute panel.
        From ⋯ it opens above the button, from a right-click with its corner
        on the pointer (moved left / up near the edges). Escape and a click
        elsewhere close it like the other menus
      - Save's reasons: user-data database not opened; score still rendering
        (or bars not known); an uploaded file; several tracks shown and none
        picked. `transport.saveLick*` messages replaced by `selection.*`
      - checked live in headless Firefox on Demo v5: loop bars 2–3, ⋯ and
        right-click placement, right-click outside not cancelled, Escape, an
        outside click, Save → the lick dialog for "Rhythm Guitar · bars 2–3"
- [x] 20.1 **Export the selection as SVG / PNG**, plus **Copy as PNG** to the
      clipboard
      - render only those bars of the shown tracks in a hidden alphaTab
      instance on the **loaded model** (`display.startBar` / `barCount`), so
      transpose, chord rewrites and the other view-only changes show
      - PNG: an SVG drawn as an image doesn't load web fonts, so the music font
      must be inlined in the SVG (data URI) first, or the canvas engine used
      - options: scale 1× / 2× / 3×, the score theme or a transparent background
      - the clipboard needs a secure context: fine on localhost and in the
      Tauri app, check over plain HTTP on a LAN

      User's choices: **one dialog** (selection menu › 🖼 Export image…),
      layout **follows the view** (page layout wraps at the score view's width,
      horizontal stays one line), the **shown tracks**, a **title line** as
      the extra.

      Done as:
      - dialog: Format PNG / SVG, Scale 1× / 2× / 3× (PNG only), Colors score
        theme / black on white, Transparent background, Title line ("Song —
        Artist · bars 5–8"); Download and Copy PNG. Options kept in
        localStorage `selectionImage` (`parseImageOptions`: each bad field its
        default). File "Song - bars 5-8.png"
      - `src/imageRender.ts`: a second `AlphaTabApi` in a hidden fixed `<div>`
        at the score view's width, settings copied as alphaTab's print does
        (`model.JsonConverter`), lazy loading and the player off, the title
        block, tuning and chord diagram list left out, the chosen colors.
        `renderTracks(api.tracks)` on the same score; its pieces (`.at-surface
        > div` + their `left` / `top`) become one SVG
      - crop: each system from its start to its last barline (a system's
        `realBounds` spans the layout's width even when its bars stop short),
        padding 10. The "♪ alphaTab.net" attribution must stay (alphaTab's
        terms): it's drawn as outlines above a system's top staff, ending at
        one of its barlines, so it's always inside the crop; checked in page
        (one and two systems) and horizontal layouts
      - the music font: alphaTab's `@font-face` + `.at-surface.at .at` rule
        from the page, made standalone (`standaloneFontCss`: Bravura woff2 as
        a data URL, fetched once, rule for any `.at`): ~450 KB per SVG. PNG =
        that SVG drawn on a canvas at the scale (refused past 16384 px a side)
      - Copy PNG: `navigator.clipboard.write` with a `ClipboardItem` holding
        the PNG's promise, asked within the click (user activation); greyed
        out with "needs HTTPS or localhost" outside a secure context
      - pure parts tested (`imageExport.test.ts`); checked live in headless
        Firefox on Demo v5: PNG 2× theme, SVG black on white opened alone
        (glyphs drawn from the embedded font), transparent 1×, two systems,
        horizontal, Copy PNG from a real click, ~1 s each

      Found, not fixed: ⋯ › Download as SVG (8.4) has no music font inside, so
      opened alone its glyphs are boxes, and in the dark score theme it's light
      gray on white. `standaloneFontCss` could fix it.
- [x] 20.2 **Copy as ASCII tab** (new: no text tab renderer exists yet): from
      alphaTab's model on the client, so view-only changes and transposition
      are kept. Line per string (tuning names), bar lines, fret numbers aligned
      by onset; h p / \ b ~ x for the techniques that have a usual sign; wraps
      at a width (80 by default)

      User's choices: the **selection's track** only; spacing **by duration**;
      **copied straight away** (toast), the width in Settings › Score & tabs;
      extras: **title line, tuning and capo line, bar numbers, legend**.
      Changed with 20.7: no tuning line any more, as each line starts with
      its string's name; only "Capo 2" when there's a capo.

      Done as:
      - `src/asciiTab.ts` (pure, tested): `tabNote` / `tabBars` read the
        fields of alphaTab's model (structural types: `NoteLike`, `BeatLike`,
        `BarLike`), `lineNames`, `capoLine`, `tabTitle`, `asciiTab`
      - spacing: one column a 16th (240 ticks) to the next onset of any voice,
        and always the text + 1; each bar starts with a dash, at least as wide
        as its number. Voices share the lines (a string another voice uses at
        that onset: the first note wins); tied notes not written again; grace
        notes just before their note, taking no time; an empty bar drawn by its
        length. Lines wrap between bars at the width; a wider bar goes alone
      - signs: `x` dead, `(5)` ghost, `<12>` harmonic, `/5` `\5` slide in,
        `5/` `5\` slide out (by the target fret), `7b9` bend (quarter tones ÷ 2)
        and `r7` release, `5h` / `7p` (by the destination fret), `~` vibrato.
        Palm mute, let ring and the rest have no usual sign: left out
      - names: ASCII letters, sharps as `#`; the top line in small letters when
        another line shares its name (e … E). The capo is from the
        staff, so the view's transposition shows as "Capo 2" with the same frets
      - greyed out with a reason for a track without tab (drums, keys, voice:
        no stringed, non-percussion staff) or no track picked
      - copy: `navigator.clipboard.writeText` in a secure context, else a
        hidden text area + `execCommand("copy")` (plain HTTP on a LAN)
      - setting `asciiTabWidth` 40–200 (default 80) in Settings › Score & tabs
        and in the settings file (`score.asciiTabWidth`)
      - checked live in headless Firefox: Demo v5 (C5 power chords on the right
        strings, transposed +2 → "Capo 2", width 60 wraps into 3 systems, h and
        ghost notes in the legend, a real click copies), `Effects.gp5` (every
        sign above)
- [x] 20.3 **Other positions for a passage**: the selected notes played
      elsewhere on the neck with the **same pitches** (the sound doesn't
      change), on the 19.1 effort model
      - options: the best path over the whole passage, and one per hand
      position the passage fits in (open, V, VII, XII…), each with its effort,
      the best one highlighted. The cost includes the move in from the note
      before the selection and out to the note after, as written
      - each option shows its fingers (like the fingering overlay, Beside);
      hovering previews it on the instrument panel
      - stateless endpoint on `sequence_effort` / `shape_fingerings` (like
      `/api/chords/alternatives`); applying reuses `chordRewrite.ts`'s
      in-place rewrite (same notes, other strings / frets)

      User's choices: **a list with a small tab** per option (name, effort,
      shifts, fingers under the frets), hover = instrument panel, click =
      play it so (view only); order **up the neck** (best path, as written,
      open, then positions by fret), the cheapest highlighted; a position
      fits with **4 frets + 1 of stretch** either side (index on N: frets
      N−1 to N+4), open strings anywhere, the open position frets 1–4;
      **linked notes stay on one string** (hammer-on, pull-off, legato and
      shift slides; a bend is one note and moves freely).

      Done as:
      - `guitarpro/src/analysis/positions.rs`: `passage_positions` on
        `PassageRequest { tuning, capo, events, links, before, after }` (at
        most 256 events). Each event's placements (same pitches, distinct
        strings, in reach; `alternatives.rs`'s `place_notes`), up to 4
        fingerings each; a path search per option: shapes + `move_cost`
        between them + the moves in and out (19.2's `Context`, split into
        `move_in` / `move_out`). Open strings leave the hand where it was (as
        `sequence_effort` has it): an open-string event keeps one path per
        hand that reaches it, else a passage alternating open and fretted
        notes lost the look-ahead and shifted on every note. The best path
        keeps the 16 cheapest placements of each event (and the written
        one)
      - names: an option is named by where the index finger mostly is.
        Duplicates (same notes) are dropped, and so is a position the best
        path or the written row already names, unless cheaper than it
      - fingers: a fingering with a finger lower on the neck than its number
        allows (pinky on fret 1: index behind the nut, or the capo) is left
        out. The effort model clamps such a position to 0, which made the
        open position look free
      - links: two linked notes in consecutive events may move to any string
        they share; across another voice's event in between, both keep their
        written string. Ties need nothing: a held note follows its note
        (`chordRewrite.ts`)
      - `POST /api/passage/positions` (stateless, 400 "Invalid passage")
      - client `src/passagePositions.ts` (pure parts tested): beats grouped by
        onset (two voices struck together are one event; a grace note 60
        ticks before its beat per grace note), seconds bar by bar at each
        bar's tempo, links from `hammerPullDestination` / `slideTarget`
        (`ChordRewriter.writtenNotes`, the file's notes even after a pick),
        `optionRewrites` back onto the beats, `miniTab` (fingers as
        subscripts: `7₃`), roman numerals
      - dialog top right (the instrument panel stays in view); hover draws
        the whole option with finger labels on the panel when it shows that
        track's strings (Fit widened to the whole neck while needed), the
        playing notes back on leave; a click picks it through the 19.2 chord
        picks (`withPick`; "As written" = `withoutBeats`), so "↺ Written
        chords" undoes it too and the fingering overlay shows its fingers
      - checked live in headless Firefox on Demo v5: rhythm guitar bars 1–4
        (5 rows, ~160 ms, preview with fingers 4 3 1 0 1), solo guitar bars
        18–19 (H, slide and P found as 3 links and kept on one string in every
        row; picking Position XX rewrote the model to A-string frets 18 20 22,
        "↺ Written chords (1)", row marked shown; Escape closes; no console
        errors)

      Seen, not changed: the effort model likes open strings and higher frets
      (narrower frets), so the best path can look odd to a player: C5 power
      chords became A-string 3 + open G + B-string 1. Its weights are 19.1's.
- [x] 20.4 **Remove bass**: four modes, picked in a submenu
      - **(a) lowest note of each chord**: for a guitarist playing alongside a
      bass player
      - **(b) a bass that isn't the root**: Dm/A → Dm, using the chord overlay's
      detection; chords in root position are left alone
      - **(c) the low strings**: every note on the lowest string, or the two
      lowest, single notes included (alternating bass in fingerpicking)
      - **(d) a piano's left hand**: the lower staff of a grand-staff track
      - removed notes go from the beat on alphaTab's model; a beat left
      empty becomes a rest. Playback, the instrument panel and the overlays
      follow; "↺ Bass back" restores

      User's choices: (c) **the lowest 1 or 2 strings whatever the
      instrument** (two items: lowest string, two lowest strings); (d) a
      piano on **one staff splits at middle C**; (a) a chord is **2+ notes
      struck at one onset** (all voices), single notes stay; **the
      selection's track** only.

      Done as:
      - `src/bassRemoval.ts`: `bassToRemove` (pure, tested) picks the notes
        of each mode; `BassRemover` takes them off alphaTab's model and puts
        everything back exactly (`restoreAll`): the beats' notes (through
        `chordRewrite.ts`'s `setNotes`), the links of kept notes to removed
        ones (tie, hammer-on / pull-off, slur, slide), and the slap, pop,
        tap, vibrato, pick stroke and brush of a beat left without notes
        (a rest has nothing to mark)
      - (b) uses the chord overlay's naming (`identifyChord`) on the same
        chords as (a): the notes of the bass's pitch class below the lowest
        root go, only when what's left is the same chord in root position
        (G/B: B2 goes, B3 stays). Arpeggiated slash chords are left alone
      - (a), (b): struck notes only; grace notes aren't part of a chord.
        (c), (d): every note, held and grace ones too. A removed note takes
        the notes tied on from it along, past the selection too (one sound)
      - (d): a keyboard track is a grand staff, or GM program 0–7 / 16–23,
        never one showing tab. Guitar Pro gives pianos strings too, so a
        tuning tells nothing; the low-string items are greyed out on keys
      - the menu: a "Remove bass (view only)" group of 5 items, each greyed
        out with its reason (a reason shared by items in a row written once);
        a mode already used on exactly these bars is greyed out ("Already
        removed"); nothing to remove → info toast, not kept
      - kept per tab (`ViewState.bass`, saved with the tabs, put back at each
        load): removals first, on the notes as written, then the chord picks
        (19.2, 20.3) on top. A pick on a beat whose notes a removal (or
        "↺ Bass back") changes no longer fits it and is dropped. "↺ Bass back
        (n)" in the score bar puts every removal back
      - the Other positions dialog now sits under the menus (z-index 140 <
        150): it covered the selection menu opened from the bottom bar
      - tests: `bassRemoval.test.ts` (each mode), `bassRemoval.alphatab.test.ts`
        on Demo v5, Effects.gp5, Chords.gp5, clefs.gp and an AlphaTex grand
        staff (right notes, no dangling link, rests, exact restore)
      - checked live in headless Firefox: Demo v5 rhythm guitar bars 1–2
        lowest (6 notes, single notes kept, "Already removed" after, kept on
        reload, Bass back), bass two lowest strings (rests drawn, slap/pop
        marks gone), clefs.gp piano left hand (low-string items greyed out),
        an Other-positions pick then lowest on the same bars (pick dropped);
        no console errors
- [x] 20.5 **Find this passage in other scores**, two ways:
      - **Melody** (no re-index): the selected bars' top note per beat, voice
      by voice, sent to the 10.4 note search (`notes=`, `any_key` toggle).
      At least **one full bar or 6 notes** (2–3 notes match thousands);
      hits ranked by how long the match is
      - **Exact bars** (schema bump, one re-index): a hash per bar per
      pitched track, the per-track notation hash (7.1) cut by bar:
      durations, tuplets, rests, pitches, ties. Consecutive bar hashes match
      a selection of several bars
      - results show track + bar and **open at that bar** (scroll + loop, like
      licks)

      **Melody** (first commit):

      User's choices: **Melody now, bars next**; results in **Library ›
      Search** (hits open at their bars, looped); the **longest run anywhere**
      in the selection (not only from its start); **all pitched tracks** with
      a "same family only" toggle; **both** a passage chip (from a score,
      every voice) and a "Longest run" toggle for typed notes (more notes
      allowed); shortest run **6 notes, settable 3–32** (a selection with
      fewer notes needs all of them); the **selected bars themselves aren't a
      hit**, the same file at other bars is; a **"Longest match" sort**,
      picked when the run search starts, each hit "Lead · bar 12 · 14 of 20
      notes".

      Done as:
      - `GET /api/score/{id}/passage/melody?track&first&last` (1-based bars):
        the 10.4 melody of those bars only (`bars_melody`), voice by voice,
        as `aeh|cf` letters + note count + instrument family
      - `store/index/passage.rs`: `RunSearch` (lines, any key, shortest run,
        source bars) → `run_hits`. Seeds are the distinct k-grams of the
        lines (k = shortest run; intervals in any key, so k − 1), found with
        one Aho-Corasick pass over every track's `melody_pitches` (or
        `melody_intervals`); each seed grows left and right while the letters
        agree, never across a `|`. Best run per track; a run on the source
        file + track overlapping the selected bars is skipped (the next best
        one on that track can still count). Bars from `melody_bars`
      - real index (179k files, 542k tracks with a melody, 169 MB of
        letters): scan ~0.65 s in the written key, ~0.9 s in any key. The
        last search's hits are kept (`RunCache`, keyed by the search, the
        family and the files' count / last indexed / id sum), so pages,
        other filters and sorts take 40–90 ms
      - `/api/search`: `passage=aeh|cf` + `passage_path/track/first/last`
        (the bars to skip), or `notes=` + `run=true` (up to 256 notes);
        `min_run`, `any_key`, `family` as usual; `sort=match` joins each
        file's longest run (an inner join: a left join on `json_each`
        scanned the list again per file, 4.4 s for 3,400 hits).
        `note_matches` gain `last_bar`, `run`, `of`. 10.4 exact matches gain
        `last_bar` too (their last note's bar)
      - Search panel: a passage chip ("Passage: title · track · bars 1–2 (16
        notes)", family toggle, ✕), the "Longest run" checkbox (checked and
        greyed out under a chip), the shortest-run number shown during a run
        search; typing notes clears the chip. The "Longest match" sort shows
        only then, is picked when it starts and dropped when it ends (unless
        changed by hand). Each hit's tracks are buttons: open the file in a
        tab showing that track, bars looped (the 10.5 lick path)
      - selection menu "Find this passage": greyed out without an index,
        while rendering, with no track or no melody; fewer than 2 notes in
        every voice → info toast
      - fixed on the way (also hit licks opened from another file): the loop
        was set before the new score was drawn, alphaTab threw
        (`bounds is undefined`) and looping stayed off. Loop and tab restore
        now wait for `postRenderFinished` (`renderInProgress`)
      - tests: passage.rs (seeds, growing, voices, any key, bars), search.rs
        (longest first, the source bars skipped, other filters and sorts,
        typed run in another key), library.rs query parsing, analysis.rs
        route, `search.test.ts`, `selectionMenu.test.ts`
      - checked live in headless Firefox on test/: Demo v5 rhythm guitar
        bars 1–2 → 6 files, own file at bars 3–4 (16 of 16), family toggle,
        shortest run 10, a hit opened in a new tab looped on its bars; typed
        notes exact (no match) vs Longest run; no console errors

      **Exact bars** (second commit):

      User's choices: stored as **a blob per track + a table of each track's
      distinct bar shapes**; a bar is the same with the **same pitches and
      rhythm, any string or fret**; **techniques ignored**; **written key and
      any key** (the same toggle); the **longest run of bars**, at least N
      (default 1, settable); **all voices** of the bar together; **two menu
      items** ("Find this melody…", "Find these bars…"); **backfill on
      Re-index**, no schema bump.

      Done as:
      - `guitarpro/src/analysis/bars.rs`: `track_bars` → a `BarShape` per
        bar up to the last with a note: `shape` (u32 xxh3) of every note
        struck or held over (onset and length from the note values, dots
        and tuplets, at 960 per quarter, never the format's ticks; pitch
        relative to `base`; tied in or not), `base` = the lowest first
        note's MIDI pitch; 0 = an empty bar. Grace and filler beats take no
        time; `%`/`%%`/`%%%%` copy the bar they repeat. `BAR_HASH_VERSION`
        (bump when the input changes: the next run reads again)
      - index: `tracks.bars` (5 bytes a bar, NULL for drums and no notes),
        `bar_index (shape, file_id, idx)` WITHOUT ROWID + an index on
        `file_id` (the cascade), `notation.bars_version`; all added to
        schema 5 in place. A readable file whose `bars_version` isn't the
        current one is stale (`IndexedFile::stale`, was `stale_notation`):
        the next run reads it again, unchanged or not
      - `store/index/bars.rs`: `BarSearch` (empty bars at both ends
        dropped, at most 256 bars, shortest 1–16) → `bar_hits`: the tracks
        holding every shape of some `shortest` selected bars starting on a
        bar with notes (one `bar_index` lookup per distinct shape,
        intersected), then their blobs compared. A run starts on a bar with
        notes where the bar with notes before doesn't match too, grows while
        bars match (empty matches empty, every bar moved by the same
        interval; 0 in the written key) and never ends on an empty bar. Best
        run per track, the source bars skipped as for the melody
      - `PassageSearch::{Melody, Bars}` behind `SearchParams.run`: the same
        cache, filter, "Longest match" sort and `note_matches` (`run` / `of`
        in bars). `/api/search?bars=<shape8hex base2hex>.…&min_bars=` (+
        `passage_*` source); `bars` wins over `passage` and `notes`. The
        answer has `bars_pending` (readable files without current bars)
      - real index (175k files under the root, 539k tracks with bars, 9.3M
        distinct (shape, track) rows, 2.9M distinct shapes): the backfill
        Re-index took 415 s (12 cores); the index grew from 1.10 to 1.64 GB
        (`tracks` blobs ~190 MB, `bar_index` 149 MB + its `file_id` index
        153 MB). Smoke on the Water riff bars: ~80 ms, 5 files; the most
        common shape (in 138k tracks): ~1 s first, 120 ms cached
      - `GET /api/score/{id}/passage/bars?track&first&last`: `{bars,
        with_notes, family}`
      - selection menu: "🔎 Find this melody…" (was "Find this passage…")
        and "🔎 Find these bars…" (greyed out without the index, while
        rendering, without a track, on drums); no notes in the bars → info
        toast
      - Search: the chip "Bars: title · track · bars 1–2 (2 with notes)", a
        "≥ N bars" input in place of "≥ N notes", hits "Bars: Rhythm Guitar
        · bars 3–4 · 2 of 2 bars", and on the chip "N files not hashed yet:
        Re-index to search them too" while some are
      - tests: bars.rs (same notes on other strings / in another voice,
        rhythm, pitch and ties differ, another key = same shape + moved
        base, grace and filler beats, `%` repeats, trailing empty bars),
        store/index/bars.rs (blob, text, bounds, runs, keys, empty bars,
        candidates), store (blob + distinct shapes written, replaced,
        removed; stale + pending), schema (added in place), search (longest
        first, source skipped, any key, family), record (Demo v5; the same
        bars in Chords gp4/gp5, arpeggio and barre gp/gpx), library.rs and
        analysis.rs routes, `search.test.ts`, `selectionMenu.test.ts`
      - checked live in headless Firefox on test/ (an index from before):
        251 files pending, one incremental Re-index → 0; Demo v5 rhythm
        guitar bars 1–2 → bars 3–4 (2 of 2), ≥ 2 bars, any key, the hit
        opened looped on bars 3–4; 12 files made stale → "12 files not
        hashed yet" on the chip; no console errors
- [x] 20.6 **Practice this**: loop the selection starting slower and
      speed up every few passes up to a target (default: 70 % → 100 %, +5 %
      every 2 passes); the current speed and pass shown next to the loop
      label; stops raising at the target. There's no listening, so "pass"
      means a loop played through, not a clean one

      User's choices: a **small dialog** with the 4 numbers and Start, the
      last values used **remembered**; at the target it **keeps looping at
      the target** until stopped ("target reached"); **stop or pause ends
      it** and puts back the speed from before; the count-in **as set, at
      the start only** (passes follow each other without a gap).

      Done as:
      - `src/practiceRamp.ts` (pure, tested): settings kept in range (speeds
        20–200 %, step 1–50 %, every 1–20 passes, a bad value takes its
        default), the speed after N passes (never past the target; a start
        above the target slows down), the pass on which the target comes
      - a pass is counted on alphaTab's `playerFinished`, which fires at each
        end of the loop while looping (then playback goes on from the
        range's start): no timer, follows any speed and repeats inside the
        loop
      - Start: the loop on, the start speed set, played from the range's
        start; already playing → it jumps there (no count-in), else
        playback starts (count-in by alphaTab when it's on)
      - next to the loop label, "🏋 75% · pass 3", then "🏋 100% · target
        reached · pass 9"; a click on it ends the run; its tooltip gives the
        plan and the speed it goes back to
      - ends the run and puts the speed back: stop / pause (toast "Practice
        ended after N passes: speed back to 100%"), the loop turned off, the
        loop range changed or cleared, another score or tab. The speed slider
        or the speed keys moved by hand end it too, keeping the speed set
      - the menu item is greyed out until playback can start (sound font
        loading, no backing track); any track (all shown tracks play)
      - checked live in headless Firefox on Demo v5 bar 1 (100 → 150 %, +25
        every pass): 100, 125, 150 % then "target reached" at each loop end,
        stop put back 100 % with the toast, values remembered, slider by hand
        kept 90 %, loop cleared put back 90 %; no console errors
- [x] 20.7 **Export a whole track as ASCII tab**: ⋯ › Export ASCII tab…, on
      20.2's renderer

      User's choices: a **small dialog** (one track; Download as .txt or
      Copy); **no tuning line**, the capo only when there is one, here and in
      20.2; extras **section names, repeats and endings, tempo and time
      signature, silent bars shortened**, for the export only (the
      selection's copy stays compact).

      Done as:
      - dialog: the tracks in the view's order, the first shown one with tab
        picked; drums, keys (`isKeyboardTrack`: Guitar Pro gives pianos
        strings too) and voice greyed out. File `{title} - {track}.txt`
        (`trackFileName` in `src/save.ts`, shared with the MIDI export)
      - header: title · track, capo, then "♩=165 · 4/4"
      - `barSigns` (over the timeline's `headerBars`): changes only, in a row
        above the bar numbers ("1." "2.3." where an ending starts, "3/4",
        "♩=96", "♩=96→80" when it moves within the bar); `|:` and `:|` on
        every line, "x3" over the end when played more than twice
      - each section starts a new system under "[Intro]"
      - two or more silent bars in a row: one short bar, "3–8: rest"; cut
        where a section, repeat, ending or change is shown. A held (tied)
        note isn't silence; a single silent bar keeps its length
      - bars are written once, in the file's order. Jumps (D.C., D.S., Coda,
        Fine) aren't written
      - a bar with a repeat-bar sign (%) is written as the bar it repeats, as
        alphaTab plays it; 20.2's copy drew it empty before
      - same width setting as 20.2
      - checked: every Guitar Pro test file (255 tracks, lines of a system all
        the same length), and the dialog in headless Firefox on Demo v5
        (download, copy, Esc, selection copy; no console errors)

### To decide

- 20.5 melody: a selection whose top voice is a few long notes (Demo v5
  melody bars 5–8: 2 notes) needs all of them, so it matches
  most tracks that have those two notes in a row. Raise the floor for such
  selections, or leave it?
- 20.2: the CLI could get the same renderer later (Rust), for batch / terminal

### Later

- Write 20.3 positions and 20.4 removed notes into the file (`--allow-edit`)
- 20.1 / 20.2 for a whole track, or from a list selection (batch)

---

## Part 21 — Band management

Who plays which track, in which band, with which setup; how far each song is;
and what to play at a gig. Kept in `library.db`, never written into the files.

```
Person ──< Member >── Band ──< Band song (file, status)
                                  └──< Player (track, person, setup?)
                      Band ──< Gig ──< Entry (band song | break)
Person ──< Gear, Preset (optional owner)
```

User's choices: **bands and people**, not track tags (a `player:Max` tag can't
say for which band when two bands play the same song); several people may share
a track, and a person may be in several bands; **each player picks one of the
track's setups** (12.3), the track's default without one; gear and presets have
an **optional owner** (none = the user's).

- [x] 21.1 **People and bands** (★ Favorites › Bands): a person has a name and
      an optional nickname (shown instead of it; the shown names are unique),
      one of them is "me"; a band has a name, a color (the tags' palette) and
      members, and lists its songs with who plays what. Deleting a person asks
      first when they're in a band, and takes them out of every line-up;
      deleting a band takes its songs and line-ups, not the people
- [x] 21.2 **Players of a track**: Tracks sidebar › Players: pick the band (the
      last one is remembered), then who plays each shown track and with which
      of its setups. Their names are under each track of the list. Adding a
      player adds the file to the band's songs (＋ adds it without players).
      The track is found again by name when reordered (`trackOf`, as for
      setups)

      Done as:
      - `library.db` migration 11: `people`, `bands`, `band_members`,
        `band_files`, `band_songs`, `song_players`; triggers clean up what
        hangs on a deleted row (a setup deleted: back to the default)
      - `store/userdata/bands.rs`, `service/bands.rs`, `/api/bands*`;
        `src/bands.ts` (pure), `src/bandsView.ts`, `src/bandsPage.ts`
      - moved files: `service/moved_files.rs`, the tags' way (14.5) made
        common. **Track setups follow too** now. A file that has setups or a
        line-up of its own isn't overwritten: the moved one waits for Find
- [x] 21.3 **Song status** per band: proposal → testing → approved, or
      rejected; dropped (no longer played, as when people change). Set from
      the score bar (👥) and the band's song list; several files at once with
      ☑ Select › 👥 Bands…

      Done as:
      - migration 12: `band_songs.status`; a new song is a proposal. A file
        given a status becomes the band's song; "Not its song" takes it out
        (asking first when it has players)
      - `POST /api/bands/status { band, paths, status }`, at most 2000 files.
        A song whose file is gone can still get one
      - 👥 shows the status when one band plays the score, else how many do;
        hidden until there's a band. The band's songs are listed by status
      - `src/bandStatus.ts`; its panel and the tag editor's are
        `src/popover.ts`
- [ ] 21.4 **My parts**: a band and a person → their songs with track, setup
      and status. Opening one shows only their tracks, with their setup
- [ ] 21.5 **Gear owner**: an optional person on gear and presets, a filter by
      person in 🎛 Gear. Names become unique per kind **and owner** (the `gear`
      and `presets` tables are rebuilt). Setups exports (12.4) carry the
      owner's name
- [x] 21.6 **Filters**: band, player and status in Search and Favorites, as
      menus and typed words

      Done as:
      - what's asked holds for **one same band's song** of the file
        (`band:Duo status:approved` isn't another band's approval); several
        of one kind are any of them; `-band:X` = X doesn't play the file,
        `-status:` / `-player:` stay on the song
      - words in English and the UI language (`groupe:`, `musicien:`,
        `statut:validé`); a name by its start or a word's (`band:foxes`),
        `player:me`; read only once there's a band, before the tags
      - a Bands menu (☑ / ≠ per band, status, person) beside Tags; Search
        sends `band_song`, `bands`, `statuses`, `players`,
        `without_players`, `without_bands`; Favorites filters on the client
      - `band:` tags: Favorites › Bands offers to make the ones named like a
        status statuses of a band picked (`POST /api/bands/convert-tags`),
        taken off the files then deleted; others stay tags
      - `src/bandFilter.ts` (pure), `src/bandFilterMenu.ts`
- [x] 21.7 **Gigs**: band, venue, date, target length; the songs in order
      (drag), breaks, total time against the target; print the list. A song's
      length is typed, else MusicBrainz's when the file is matched

      Done as:
      - **Favorites › Gigs**, a panel of its own: every band's gigs, the next
        first, the past folded; a gig opens its editor beside the list
        (band, venue, date, time, target), each change saved at once
      - the set list: the band's songs (approved first, the others marked;
        a song can come twice) and breaks (15 min, a name); drag or ↑ ↓;
        another band takes the songs out; a song out of the band leaves its
        gigs, a band deleted takes its gigs (asked first)
      - a length **per band song** (m:ss), typed in the gig or the band's
        song list; else its sure MusicBrainz match's (the placeholder), else
        "?"; totals say "+ 2 ?"
      - the **target counts everything**, breaks too (± minutes); the music
        alone beside it, and each set (between breaks) its total; gig-scale
        times as "29 min", "1 h 30"
      - **Print**: the set list only, big type, in a window of its own
      - user-data migration 13 (`band_songs.length_s`, `gigs`,
        `gig_entries`); `GET /api/gigs`, `POST /api/gigs/save`,
        `/api/gigs/remove`, `/api/bands/length`; `src/gigs.ts` (pure),
        `src/gigsPage.ts`

### Decided

- **A band's song is one file** (its score), not an artist + title: two
  versions of a song are two songs of the band
- It lives in **★ Favorites › Bands**, not in a tab of its own
- **Typed `band:`** (21.6) means a band, `player:` a person; an existing
  `band:` tag namespace (14.2) is offered for conversion into song statuses
- **Statuses** are fixed: proposal, testing, approved, rejected, dropped
- **Deleting** a person linked to anything, or a band, asks first
- 21.7: a song's length is typed, else MusicBrainz's, else "?" in the total

### Later

- Export a band (people, line-ups, setups, gigs) to share with its members
- Length computed from the score; transpose or capo per band

---

## Part 22 — Edit tracks in the file

Lyrics, chords, track order and track removal written **into the score
file**, as the merge (13.4) does: `--allow-edit`, the whole file encoded
again in its own format, its first version kept as `<name>.bak`, refused when
the file changed on disk since it was opened, a warning for GP7 (`.gp`) and
MuseScore files, which lose what the writers don't keep (layout, assets,
styles).

User's choices:

- **Remove a track**: in place (22.2), and a copy without it, which exists:
  ⋯ › Extract › _Invert selection_ (8.2) downloads every track but the ones
  ticked, without `--allow-edit`
- **Lyrics**: save the projection of 10.2 (🎤 from [track]) into the file, and
  remove lyrics; no typed lyrics
- **Chords**: save the detected chords (Overlays › Chords), place or edit one
  by hand, remove a track's chords
- **What hangs on a removed track** (licks, setups, players, ★ track stars):
  listed in the confirmation, deleted by the save; the other tracks' rows are
  renumbered
- **Reorder** (22.4): written from the view order of 13.2 only (timeline and
  sidebar), no dialog of its own
- **Track menu** (22.2): ⋯ on each sidebar track and right-click; tracks to
  remove ticked in a dialog; a GP3–5 removed track's tempo changes move to
  a kept track; after a merge, the toast offers to remove the originals
- **Lyrics in GP3–5** (22.5): the file keeps one lyric track, so saving a
  projection moves the lyrics to the target and the source loses them; the
  confirmation says so (with the syllables moved off rests) and offers
  _Download a GPX copy instead_, which keeps both and leaves the file alone
- **Remove lyrics** (22.5): a small dialog, _All n lines_ (default) or one
  line shown with its first words; a track with one line goes straight to
  the confirmation
- **Chords** (22.6): the detected chords replace the track's own; their
  diagrams as the overlay draws them (the chord display rules), names only
  on non-tab tracks; hand edits wait in the tab and are saved together
  (_Save n chord changes_); a beat's _Chord…_ from a right-click on it

### Order

The order doesn't matter except for these dependencies:

```
22.0 file edit pipeline ──┬── 22.1 track remap ──┬── 22.2 remove tracks
   (merge moved onto it)  │                      └── 22.4 reorder in the file
                          ├── 22.5 lyrics
                          └── 22.6 chords (a remove → b detected → c by hand)
```

22.5 and 22.6 change no track index: they need 22.0 only. 22.6b and 22.6c
share the chord builder of 22.6a.

### Steps

- [x] 22.0 **File edit pipeline**: what `service/merge.rs::save` does, made
      common (`service/file_edit.rs`): `--allow-edit`, a file on disk, the
      edit lock, the on-disk check (409), the change on a clone of the
      session's song, `encode_as` the file's format, **read back** with a
      check given by the edit, `.bak`, replace, `follow_move` (index row,
      favorites, sessions). The merge is moved onto it unchanged (its tests
      stay green). Each edit has a preview with `lossy` and what it will
      change; the client shares one confirmation dialog (loss warning, what's
      lost) and reloads the tab after the save, as the merge does
      - read-back check for every edit: the **notation hash** (per track,
      Notation duplicates) of each track the edit didn't touch is the same
      after, so a writer bug can't silently change other tracks
- [x] 22.1 **Track remap**: an edit that moves or drops tracks returns
      `old index → Some(new) | None`; one user-data transaction applies it to
      `licks`, `favorite_tracks`, `track_setups`, `song_players` (names
      updated too) and `track_orders` (cleared: the file has the order now);
      rows of a dropped track are deleted and counted in the reply. The
      preview lists them first (`n licks, setup "Live", Max plays it in
      Foxes`). The client remaps its own per-file state: `lyricsFrom`
      (`src/lyrics.ts`, source and target), the tab's hidden tracks,
      per-track overlays, mixer and chord rewrites, else drops them
      - `Edited::moving(outcome, song, remap)` (`file_edit.rs`): the
      notation check compares each moved track with its old self; the check
      tells `removed_data` (what hangs on removed tracks), the save
      `dropped` (rows deleted); edits without a remap (the merge) leave the
      user's data and the view order alone
      - `store/userdata/track_remap.rs`: `remap_tracks` (through negative
      indexes, so `(path, track)` keys never meet), `track_user_data`; rows
      of an index the remap doesn't know are left alone
      - client: `src/trackRemap.ts` (pure: shown tracks, setups, mix, chord
      picks, bass removals, lyrics sources), `remapLyricChoices`
      (`lyrics.ts`), `reloadWithTracksMoved` in `main.ts`; the per-track
      overlays (chords, scales, fingering) are computed again at load, they
      keep nothing by index
- [x] 22.2 **Remove tracks** (needs 22.0, 22.1): Tracks sidebar › a
      track's menu › _Remove from file…_, several at once (☑); never all of
      them. `guitarpro::edit::tracks::remove_tracks(song, &[indexes])`:
      track numbers renumbered, GP3–5 song-level lyrics follow their track
      (`track_choice` renumbered; dropped with it, said in the preview),
      GPIF per-track lyrics and diagrams go with their track.
      `/api/score/{id}/tracks/remove[/preview]`. Tests per format (GP3, GP4,
      GP5, GPX, GP, MSCZ): remove the bass, read back, the others' notation
      hashes unchanged
      - track menu (`src/trackMenu.ts`): ⋯ at the end of each sidebar track
      row (on hover or focus) and right-click on the row open one menu; a
      track with nothing to offer (editing off, an upload, the last track)
      shows no ⋯ and keeps the browser's menu. 22.5 and 22.6 add to it
      - `#remove-tracks-dialog` (`src/removeTracksView.ts`): every track in
      the order shown, ticked as asked; _Remove n tracks…_ off with none or
      all ticked; then the shared confirmation: names, lyrics that go,
      tempo changes moved or lost, user data on the tracks (22.1)
      - GP3–5 tempo changes on a removed track's beats (mix tables) move to
      the first kept track's beat starting there in the bar, else the one
      playing then; a beat with a tempo of its own keeps it; with no kept
      beat in the bar the change is lost and the preview says so (the
      timeline then changes too)
      - `POST /api/score/{id}/tracks/remove/check` and `…/tracks/remove` with
      `{ tracks, accept }` → `{ tracks, removed_names, names,
      lyrics_dropped, tempos_moved, tempo_tracks, tempos_lost }`
      - after a merge, its toast's _Remove the originals…_ opens the dialog
      with both originals ticked
      - tested per format (GP3, GP4, GP5, GPX, GP, MSCZ) and in headless
      Firefox (menu, dialog rules, removal, merge then remove)
- [x] 22.3 **A copy without a track**: exists, ⋯ › Extract › _Invert
      selection_ (8.2)
- [x] 22.4 **Reorder in the file** (needs 22.0, 22.1): when the view order
      of 13.2 differs from the file's, the timeline and sidebar offer
      _Write this order into the file_; the view order is then cleared.
      `guitarpro::edit::tracks::reorder_tracks(song, &permutation)`: GP3–5
      `track_choice` follows, channels stay with their track.
      `/api/score/{id}/tracks/order[/preview]`
      - only from the view order, no dialog of its own (user's choice)
      - `POST /api/score/{id}/tracks/order/check` and `…/tracks/order` with
      `{ order: [file indexes, new order], accept }` → `{ order, names }`;
      the file's own order is refused (400); the read back must name the
      tracks in the new order
      - `service/track_edit.rs`, `http/track_edit.rs`; 💾 in the timeline's
      corner (beside ↺) and `#track-order-bar` under the sidebar's Tracks,
      both only when editing is on; the confirmation lists the new order
      - tested per format (GP3, GP4, GP5, GPX, GP, MSCZ): each track reads
      back where it went with its notation, the changes a plain rewrite
      makes anyway are the only ones shown; in headless Firefox on
      `fret-diagram_2instruments.gpx` and `all-percussion.gpx` (a hidden
      track stays hidden at its new index)
      - known, not from this step: our GP5 rewrite of `Demo v5.gp5` and our
      GPX export of `all-percussion.gpx` don't load in alphaTab (see 13.4)
- [x] 22.5 **Lyrics** (needs 22.0):
      - _Save into the file_: 💾 beside 🎤 from [track] when a projection is
      shown, and the track's menu › _Save the shown lyrics into the
      file…_; the target gets the source's syllables, as shown; its 🎤
      choice is then forgotten (the lyrics are its own)
      - _Remove lyrics…_ in a track's menu (`#remove-lyrics-dialog`): all
      lines or one (user's choice above)
      - GPX / GP: the source keeps its own. GP4–5: one lyric track per file
      (user's choice above); `song_lyrics_from_track` makes the file's text,
      syllables on rests join the next note. GP3 (no lyrics in the format)
      and MuseScore (our writer writes none) are refused, and the client
      offers neither there
      - `guitarpro::edit::lyrics::remove_lyrics(song, track, line)`: the
      track's lines and syllables, and the song-level text when it's sung on
      that track (`track_choice` cleared with the last line)
      - `track_lyric_bars` now places a track's lines known by their text
      only (GP6 files keep no syllable on the beats): 10.2's GPX exports of
      such files copied nothing before
      - `POST /api/score/{id}/lyrics/project[/check]` `{ target, source,
      accept }` → `{ target, source, target_name, source_name, replaced,
      copied, merged, dropped, source_loses, moved }`;
      `POST /api/score/{id}/lyrics/clear[/check]` `{ track, line?, accept }`
      → `{ track, name, line }`; the read back must have the target's
      lyrics (and not the source's in GP4–5), or not the removed ones
      - `service/lyrics_edit.rs`, `http/lyrics_edit.rs`;
      `src/lyricsEdit.ts` (pure), `src/lyricsEditView.ts`; the shared
      confirmation gained an optional third button (`confirmFileEditChoice`)
      - tested per format (GP4, GP5, GPX, GP; GP3 and MSCZ refused) and in
      headless Firefox (GP5 confirmation and GPX alternative, GPX save and
      removal, one line of five removed from a GP7 file)
- [x] 22.6 **Chords** (needs 22.0; a before b and c):
      - a. _Remove chords from file…_ in a track's menu (the track has
      chords of its own): every chord symbol of the track goes, and its
      GPIF diagram items with them (`prune_diagrams`)
      - b. _Save detected chords into the file…_ in a track's menu, with
      Overlays › Chords on and no transposition: the chords the overlay
      shows on the track's first staff **replace** its own, with the
      diagrams the overlay draws (the chord display rules) — user's choices
      - c. **By hand**: right-click a beat › _Chord…_ (inside the loop
      selection: the selection menu's _Chord… (this beat)_): a name field
      (checked as typed; suggestions: the detected chord, the file's), its
      diagram from the notes struck there (tab tracks), _Remove the chord_,
      _Undo this change_. Edits wait in the tab, drawn at once;
      `#chord-edits-bar` under the sidebar's Tracks: _Save n chord changes_
      (one confirmation, one rewrite) and _Discard_ — user's choices. Not
      while transposed (shown names sound); waiting edits go when the tracks
      move (22.1)
      - `guitarpro::edit::chords`: `ChordSpec::parse` (root, one of 25 kinds,
      `/bass`) and `name`, `build_chord` (Guitar Pro type, extension, add,
      fifth; the diagram turned to the track's string order: from the
      highest in GP3–5, from the lowest in GP6–7), `set_chord`,
      `clear_chords`, `chord_at`, `chord_beats`, `prune_diagrams`; a beat
      is found by bar, voice and its start in the bar (alphaTab's
      `playbackStart`), not by index
      - `POST /api/score/{id}/chords[/check]` `{ clear: [tracks], changes:
      [{ track, bar, voice, onset, chord: { name, diagram?: { frets (from
      the highest string), first_fret } } | null }], accept }` → `{ tracks:
      [{ track, name, set, diagrams, replaced, removed }] }`; the read back
      must have each touched track's chord names in order
      - MuseScore files refused: our MSCZ writer writes `<Harmony>` from the
      optimized model's chord symbols only, which a Guitar Pro chord never
      becomes (`gp_chord`)
      - `service/chord_edit.rs`, `http/chord_edit.rs`; `src/chordEdit.ts`
      (pure: names, pending edits), `src/chordEditView.ts`; the track menu
      shows a beat's menu too (`openItems`)
      - tested: names, kinds and diagrams in the library, read back in GP3,
      GP4, GP5, GPX and GP; the service per format (GP3, GP4, GP5, GPX, GP;
      MSCZ refused); headless Firefox on `Chords.gp5` and
      `fret-diagram.gpx` (hand edits drawn then saved, the diagrams read
      back the same way round, detected saved, chords removed)
      - known: alphaTab's GP4/GP5 reader ignores Guitar Pro's "show
      diagram" flag, so a chord saved with its name only shows an empty
      grid in alphaTab's diagram list there (Guitar Pro and GPX don't)

### Later

- Chord alternatives (19.2) written into the file, a note patcher
- Lyrics typed or pasted for a track
