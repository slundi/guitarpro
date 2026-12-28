# score_server — guitar-io web viewer

A score viewer, player and library manager that runs in the browser. The
`score_server` binary serves a REST API (axum) and the frontend (TypeScript +
[alphaTab](https://alphatab.net)); scores are read with the workspace's
`guitarpro` crate. It runs locally and opens `http://localhost:3000`. The
desktop app (`desktop/`) runs the same server in a window.

Reads `.gp3`, `.gp4`, `.gp5`, `.gpx` (Guitar Pro 6), `.gp` (Guitar Pro 7+) and
`.mscz` (MuseScore).

## Features

- **Score view**: notation and/or tab, page or horizontal layout, zoom, track
  selector with content icons (lyrics, chords, tab, capo/tuning, drums, playing
  style) and an occupancy strip, transpose (view only), print, SVG export
- **Playback**: SoundFont player, speed, loop over bars, count-in, metronome,
  an instrument view (strings or piano) and a game mode
- **Mixer**: volume, pan, mute and solo per track while playing, a master
  volume; kept per tab and usable in the MIDI export
- **Overlays**: repeats, form sections (A / B / A'), fingering, detected chords
  (names or diagrams), detected scales (per track and passage, with the other
  scales that fit and their notes on the instrument view), simile marks, lyrics
  shown on another track
- **Track timeline**: tracks × bars, busy shading, played order, track reorder
  (view only)
- **Library**: folder browser, full-text search with filters (tuning,
  instrument, tempo, strings used, note range, notes played `C E G`, tags),
  grouping by artist / album / year / tag namespace, one row per song with its
  versions, recently added files (kept up to date with `--watch`), duplicate scan
- **Your data**: favorites (files, tracks, pinned artists), recent files, saved
  licks and riffs, gear, presets and per-track setups
- **Bands**: people (with nicknames) and their bands; per band, who plays which
  track of a score with which of its setups, and where each song stands
  (proposal, testing, approved, rejected, dropped), on one file or several;
  Search and Favorites find them by band, status and player (a menu, or typed:
  `band:Foxes status:approved`, `player:me`, `-status:dropped`); gigs with
  their set lists (songs in order, breaks, totals against the slot) to print
- **Tags**: plain (`to learn`) or in a colored namespace (`ambiance:calm`), on one
  file or several; typed in the search box too (`ambiance:calm -ambiance:dark`)
- **MusicBrainz**: covers, artist, album, year and song length for matched files
- **Editing** (opt-in): write title, artist, album… into the files, rename them,
  organize the library into `<letter>/<artist>/<title>` folders
- Export a track selection or the whole score as GP5 / GPX / MIDI, or a track as
  ASCII tab (.txt or copied); the tracks shown as PDF or LilyPond
- UI in English and French, dark and light themes
- Score drawn by alphaTab, or by our own renderer (beta, Settings › Score & tabs)

## Quick start

Needs Rust (see `rust-toolchain.toml`), Node.js and pnpm.

```sh
just serve                  # build the frontend, then run the server
just serve path/to/song.gp5 # open a file on launch
```

Without `just`:

```sh
pnpm --dir web_server/frontend install
pnpm --dir web_server/frontend build
cargo run -p web_server -- --root ~/Music/tabs
```

For better playback than alphaTab's small bundled SoundFont, download one
(MuseScore's, MIT) into the user data folder; the server picks it up:

```sh
just soundfont                  # FluidR3Mono_GM.sf3, ~24 MB
just soundfont "MS Basic.sf3"   # ~51 MB
```

The search starts empty: index the library from **Settings › Re-index**
(nothing is indexed automatically, since `--root` defaults to all of `$HOME`).
With `--watch` (or `watch = true`) the server catches up at startup, then
indexes the files added, changed or removed under the root as it happens: open
pages list the new ones in **Library › Recently added** and say so in a toast.
A file is dated when the index first sees it; on the first run, by its
modification time, and a moved file keeps its date.

### Audio folders

`--audio-root <DIR>` (repeatable, or `audio_roots = ["…"]`) names the folders
of recordings to play along the scores. Their
mp3, flac, ogg, opus, m4a and wav files are indexed by tags and length, and are
only ever read. It needs the library index, and is filled on demand
(`--watch` keeps it up to date):

| Request                               | Does                                             |
| ------------------------------------- | ------------------------------------------------ |
| `POST /api/audio/index {"full"}`      | Index new and changed files, progress as SSE     |
| `GET /api/audio/index`                | Folders, file counts, progress                   |
| `GET /api/audio/search?q=&limit=`     | Files with every word in their tags or file name |
| `GET /api/audio/candidates?path=`     | Files that may be a score, the likeliest first   |
| `GET`/`PUT`/`DELETE /api/audio/links` | A score's linked recordings                      |
| `GET /api/audio/file/{id}`            | The file, with `Range`                           |

With audio folders, the transport bar has a **Synth / Recording** switch and
a picker of recordings (likely ones, a search, indexing). The last one picked
is the score's default and plays when the score is opened again, until Synth
is chosen. Links are kept in the user database and follow moved files. The
recording plays as it is: it isn't transposed. The transport bar's count-in
and metronome give clicks of the app's own, on the recording's beats.

**⇆ Sync** lines the recording up with the score: mark where bar 1 is (or any
bar), nudge it, set its tempo, or mark a second bar to fit the tempo between
the two. Before anything is marked, the file's start is the first bar. The
alignment is kept with the link (`PUT /api/audio/links/sync`).

Its **Tap editor** shows the recording's waveform with a marker per bar: tap
**B** on each downbeat as it plays (or every few bars), drag a marker to fix
it, remove one to have it worked out from the others, undo, zoom, loop a bar.
The keys are in Settings › Keyboard.

A variable bitrate mp3 is sent wrapped in MP4 so that seeking
lands where it should; the file itself is never written.

### Single binary

```sh
just build-web   # → target/release/score_server, frontend embedded
```

Without `--features embed` the server reads `web_server/frontend/dist/` from
disk (development).

## Command line

```
score_server [OPTIONS] [FILE]
```

| Flag                   | Default                           | Meaning                                                      |
| ---------------------- | --------------------------------- | ------------------------------------------------------------ |
| `-p, --port <PORT>`    | `3000`                            | Port to listen on                                            |
| `--host <IP>`          | `127.0.0.1`                       | Address to bind (`0.0.0.0` exposes it to the network)        |
| `--no-open`            |                                   | Don't open the browser                                       |
| `--root <DIR>`         | `$HOME`                           | Folder scores may be opened, listed and indexed from         |
| `--audio-root <DIR>`   |                                   | Folder of audio files (repeatable)                           |
| `--soundfont <PATH>`   | first `.sf2`/`.sf3` found         | Playback SoundFont                                           |
| `-c, --config <PATH>`  | see below                         | `score_server.toml` to read                                  |
| `--index <PATH>`       | `<cache>/guitar-io/index.db`      | Library index database                                       |
| `--no-index`           |                                   | No index: no search; the duplicate scan parses every file    |
| `--favorites <PATH>`   | `<data>/guitar-io/library.db`     | User data: favorites, recents, tags, setups, bands, settings |
| `--musicbrainz <PATH>` | `<data>/guitar-io/musicbrainz.db` | MusicBrainz metadata database                                |
| `--no-musicbrainz`     |                                   | No MusicBrainz (no network requests)                         |
| `--allow-edit`         |                                   | Let the page write metadata and merged tracks, move files    |
| `--watch`              |                                   | Index changes under the root as they happen                  |
| `--no-watch`           |                                   | Don't watch, whatever the config says                        |
| `FILE`                 |                                   | Score to open on launch                                      |

Logging follows `RUST_LOG` (default: the server's info lines, warnings from
libraries).

## Configuration file

`score_server.toml` holds the same settings; command-line flags win. It is
looked up in the current folder, then in `guitar-io/` of the user config folder
(`~/.config`, `%APPDATA%` on Windows). Relative paths are read from the
config file's folder.

```toml
host = "127.0.0.1"
port = 3000
open = true # open the browser on start
root = "/srv/music/tabs"
audio_roots = ["/srv/music/audio"]
soundfont = "soundfonts/MS Basic.sf3"
index = "/var/cache/guitar-io/index.db" # or false to disable
favorites = "library.db"
musicbrainz = "musicbrainz.db" # or false to disable
cover_cache_mb = 1024 # covers folder cap, oldest dropped past it
allow_edit = false
watch = false # index changes under the root as they happen (needs the index)
```

## Where data is kept

| What                           | Linux / macOS                          | Windows                           |
| ------------------------------ | -------------------------------------- | --------------------------------- |
| Config (`score_server.toml`)   | `~/.config/guitar-io/`                 | `%APPDATA%\guitar-io\`            |
| SoundFonts                     | `~/.local/share/guitar-io/soundfonts/` | `%APPDATA%\guitar-io\soundfonts\` |
| User data (`library.db`)       | `~/.local/share/guitar-io/`            | `%APPDATA%\guitar-io\`            |
| MusicBrainz (`musicbrainz.db`) | `~/.local/share/guitar-io/`            | `%APPDATA%\guitar-io\`            |
| Index (`index.db`), covers     | `~/.cache/guitar-io/`                  | `%LOCALAPPDATA%\guitar-io\`       |

The `XDG_*` variables are honoured. The index is a cache: deleting it only
means re-indexing. `library.db` and `musicbrainz.db` are user data: they are
migrated between versions, never emptied.

## Network use

The server talks to the network only for MusicBrainz:

- opening or starring a score, and the unmatched files a search page shows,
  are queued for a lookup on `musicbrainz.org` (one request every 1.1 s);
  **Settings › Look up the whole library** queues every indexed file
- covers come from the Cover Art Archive
- **Settings › Import the MusicBrainz dump** streams the public JSON dumps
  (about 27 GB, not stored on disk) to match a large library without the API

Use `--no-musicbrainz` (or `musicbrainz = false`) to stay offline.

## Editing metadata

Off unless the server runs with `--allow-edit` (the desktop app turns it on;
`allow_edit = false` turns it off). Then:

- **Edit info** (click the score title, ⋯ › Edit info…, `e`, or ✎ on a list
  row) writes the fields into the file. Only the metadata bytes change; the
  rest of the file is copied as it is. Several files at once with ☑ Select
- The first save keeps the original as `<name>.bak` next to the file
- A file changed on disk since it was shown is refused, never overwritten
- **Rename** follows a pattern set in Settings (default `{artist} - {title}`)
- **Organize** (Library › Organize library, or 🗂 on a folder) previews and
  moves files into a layout (default `{letter}/{artist}/{title}`; an artist with
  a single file goes to `_Orphan-tracks/` under its letter). Moves can't be
  undone

| Field        | GP3 / GP4            | GP5 | GPX / GP | MSCZ |
| ------------ | -------------------- | --- | -------- | ---- |
| Title        | ✓                    | ✓   | ✓        | ✓    |
| Subtitle     | ✓                    | ✓   | ✓        | ✓    |
| Artist       | ✓                    | ✓   | ✓        | ✓    |
| Album        | ✓                    | ✓   | ✓        | ✓    |
| Music by     | ✓ (one shared field) | ✓   | ✓        | ✓    |
| Words by     | ✓ (one shared field) | ✓   | ✓        | ✓    |
| Copyright    | ✓                    | ✓   | ✓        | ✓    |
| Tab by       | ✓                    | ✓   | ✓        | —    |
| Instructions | ✓                    | ✓   | ✓        | —    |
| Notice       | ✓                    | ✓   | ✓        | —    |

GP3/4/5 store text in Windows-1252: a character outside it is refused with a
message rather than mangled.

### Merging tracks

Timeline › ⊕ joins two tracks (a lead and its solo, say) into a new track
appended to the file; both originals stay and are muted in the tab's mixer.

- A preview row under the grid: green where only one track plays, red where
  both do. The first track (A) wins a clash; click a cell to cycle A → B →
  both (as voices, when the format has room), Shift+click for its section
- Notes of a track in another tuning are re-fretted by pitch onto A's
  strings; notes out of reach are marked orange and dropped
- Unlike metadata edits, the whole file is re-encoded in its own format:
  layout, styles and assets of `.gp` and `.mscz` files are lost (the page
  asks first). Voices per bar: 1 in GP3/4, 2 in GP5, 4 in GPX/GP/MSCZ
- `.bak` and the refusal of a file changed on disk work as for metadata

## Keyboard shortcuts

The default keys. **Settings › Keyboard** (or `?`) changes them: up to two keys per action, Ctrl
and Alt combinations allowed; a key another action had moves to the new one. The mixer rows pick
1–9, the numpad or F1–F9 with a modifier. `Esc` is fixed. Saved in the browser and in the
settings file (Export / Import).

| Key       | Action                                               |
| --------- | ---------------------------------------------------- |
| `Space`   | Play / Pause                                         |
| `Esc`     | Stop / close a dialog / leave game mode (fixed)      |
| `g`       | Go to bar                                            |
| `e`       | Edit the score's info (with `--allow-edit`)          |
| `[` / `]` | Previous / next section                              |
| `+` / `-` | Zoom in / out (also `=` / `_`)                       |
| `t`       | Cycle rendering mode (N+T / Notation / Tab)          |
| `f`       | Toggle fingering overlay                             |
| `r`       | Toggle repeats overlay                               |
| `i`       | Cycle instrument view (Off / Auto / Strings / Piano) |
| `Shift+G` | Toggle game mode                                     |
| `Shift+T` | Toggle the track timeline                            |
| `Shift+M` | Toggle the mixer                                     |
| `1`–`9`   | Mixer open: solo the nth track (`Shift`: mute)       |
| `,` / `.` | Speed −5 % / +5 %                                    |
| `l`       | Toggle looping                                       |
| `Shift+L` | Set a loop (click the first and last bar)            |
| `m`       | Toggle metronome                                     |
| `?`       | Settings › Keyboard                                  |

## Deployment

### Docker

```sh
docker compose up --build   # from the repository root
```

Serves `http://localhost:3000` with `./scores` mounted read-only at
`/data/scores` (`SCORES_DIR` and `SCORE_SERVER_PORT` override them). The image
is built by [`Dockerfile`](Dockerfile) (frontend, then the embedded binary, on
distroless).

### NixOS

```nix
{
  imports = [ guitar-io.nixosModules.default ];
  services.guitar-io = {
    enable = true;
    settings.root = "/srv/music/tabs";
    # settings.allow_edit = true;   # makes root writable for the service
  };
}
```

Options in [`nix/module.nix`](../nix/module.nix).

### Debian / Ubuntu

```sh
cargo install cargo-deb   # once
just deb                  # → target/debian/guitar-io-server_<version>-1_<arch>.deb
sudo apt install ./target/debian/guitar-io-server_*.deb
```

Build it on Debian or Ubuntu (`just deb` refuses on NixOS, where the binary
links against `/nix/store`). The package `guitar-io-server` installs next to
the desktop app's `guitar-io`:

| File                                                         | What                               |
| ------------------------------------------------------------ | ---------------------------------- |
| `/usr/bin/score_server`                                      | the server, frontend embedded      |
| `/usr/lib/systemd/user/guitar-io-server.service`             | user unit, not enabled             |
| `/usr/share/applications/guitar-io-server.desktop`           | menu entry **guitar-io (browser)** |
| `/usr/share/doc/guitar-io-server/examples/score_server.toml` | commented config                   |

To keep it running in your session:

```sh
systemctl --user enable --now guitar-io-server   # http://localhost:3000
```

It runs as you, with `--no-open`, so the scores under `$HOME`, the config in
`~/.config/guitar-io/` and the databases are the ones the desktop app and a
`score_server` started by hand use. The menu entry runs `score_server`, which
opens the browser; when a guitar-io server already listens on the port (the
unit, or an earlier click), it opens the browser on that one instead (with
the score, if one was passed and is under that server's root) and exits. With
`--no-open`, a taken port is still an error.

### Exposing it

The server has no login. Keep the default `127.0.0.1` unless the network is
trusted, or put it behind a reverse proxy with authentication; with
`--allow-edit`, anyone who reaches it can rename and move files under `--root`.

## Development

```sh
just frontend-dev    # Vite with hot reload, proxies /api/* to the server on :3000
cargo run -p web_server -- --no-open
just frontend-test   # vitest
cargo test -p web_server
just lint            # clippy, warnings as errors
```

Layout:

| Path              | Contents                                                                                     |
| ----------------- | -------------------------------------------------------------------------------------------- |
| `src/main.rs`     | flags, startup                                                                               |
| `src/config.rs`   | `score_server.toml`                                                                          |
| `src/http/`       | axum handlers, one module per area                                                           |
| `src/service/`    | the logic: sessions, analysis, index runs, MusicBrainz, metadata, organizer, gear and setups |
| `src/store/`      | SQLite: `index/` (cache), `userdata/` (`library.db`), `musicbrainz/`                         |
| `src/app_dirs.rs` | default folders per OS                                                                       |
| `frontend/src/`   | TypeScript page; pure logic in its own modules with vitest tests                             |
| `tests/`          | HTTP integration tests                                                                       |

The plan and the decisions behind each feature are in
[`docs/Roadmap-web.md`](../docs/Roadmap-web.md).
