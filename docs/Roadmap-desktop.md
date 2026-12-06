# Desktop app (Tauri) — Roadmap

Goal: a native app for Linux, macOS and Windows that wraps the web viewer
(`web_server` + its frontend) in a window, while `score_server` stays
available as it is (browser, Docker, NixOS module).

Status (2026-12-06): phase 1 done (option A). Phase 2 (option B) planned.

## Decisions

- **Tauri 2**, crate `desktop/` (binary `guitar-io`), a workspace member.
  The flake dev shell has WebKitGTK 4.1, GTK 3, libsoup 3, GStreamer and
  `cargo-tauri`, so `just lint` / `just test` cover it; the Ubuntu GitHub
  jobs install the same libraries with apt.
- **Name**: product `guitar-io`, identifier `org.codeberg.slundi.guitar-io`
  (don't change it once released: it names the app's data folder and the
  macOS bundle).
- **Shared with `score_server`**: the same `score_server.toml`, `index.db`,
  `library.db` (favorites, recents, licks), `musicbrainz.db` and SoundFonts
  folder. Both can run at the same time (SQLite).
- **Startup code shared**: `web_server::launch` (config, databases, state,
  preload) and `web_server::frontend` (API + frontend router, embedded with
  the `embed` feature) are used by both binaries.
- **Downloads** (exports, "Save as GP5/GPX") are saved in the OS Downloads
  folder under the suggested name, `(1)` added when the file exists — what
  wry proposes on all three OSes; the app only accepts and logs them.
- **Files**: a score path on the command line opens it (`guitar-io
  song.gp5`), which also makes "Open with" work on Linux and Windows. No file
  associations yet (phase 3).
- **Icon**: a placeholder (`desktop/icons/app-icon.svg`, a pick with a note);
  `just desktop-icons` regenerates every size from it.
- **Licenses**: Tauri brings 5 MPL-2.0 crates, allowed one by one in
  `deny.toml` (`cssparser`, `cssparser-macros`, `selectors`, `dtoa-short`,
  `option-ext`).

## Phase 1 — Embedded localhost server (option A) ✅

The app runs the axum router inside itself and the window loads it like a
browser.

- `server::start` builds the state, preloads the file, binds
  `127.0.0.1:0` (the OS picks a free port) and serves on Tauri's Tokio
  runtime.
- **Access token** (`web_server::http::access_token`): any local process
  could call `127.0.0.1:<port>`. The window opens at `/?token=<secret>` (244
  random bits); the middleware answers with a cookie
  `guitar-io-token-<port>` (`HttpOnly; SameSite=Strict`) and a `303` to the
  same URL without the token, then refuses (`403`) any request without the
  cookie. Same-origin `fetch`, alphaTab's worker, fonts and SoundFont all
  carry it.
- The window: `disable_drag_drop_handler()` (the page's own drop zone gets
  the files), `on_download` (above). The page is a remote URL for Tauri, so
  it gets no Tauri IPC: nothing to configure in capabilities.
- Recipes: `just desktop [file]`, `just desktop-bundle` (installers for the
  current OS), `just desktop-icons`.

Checked on Linux (WebKitGTK 2.52, Xvfb): the Library, a preloaded score
rendered by alphaTab, the SoundFont found. Not checked yet: macOS, Windows,
audio output, downloads of `blob:` URLs on macOS.

## Phase 2 — Custom protocol, no TCP port (option B)

Replace the localhost server by a Tauri custom protocol (`gio://`) that hands
each request to the same axum `Router`. No port is opened, so no token is
needed, and the app can't clash with a `score_server` on the same machine.
`score_server` is unchanged.

Estimated at 4–6 days in all, of which phase 1 already did ~1 (startup moved
into the lib). Steps:

1. **Spike (½ day, do first)**: bridge only, embedded frontend; open a score
   and press play on Linux (WebKitGTK), macOS (WKWebView) and Windows
   (WebView2). This answers the main risk: alphaTab's worker and
   AudioWorklet loaded from a custom scheme on WebKit.
2. **Protocol bridge (½ day)**:
   `register_asynchronous_uri_scheme_protocol("gio", …)` → convert the Tauri
   `http::Request<Vec<u8>>` to an axum `Request<Body>` (same `http` 1.x
   types), `Router::oneshot`, collect the body with `axum::body::to_bytes`,
   respond. Uploads (`Multipart`) arrive whole in the `Vec<u8>`: fine.
   Origins: `gio://localhost` on Linux/macOS, `http://gio.localhost` on
   Windows. All 34 frontend `fetch` calls use relative `/api/...` URLs, so
   nothing changes there. Drop the access token and the TCP listener.
3. **Live progress for the two streaming jobs (0–2 days)**: library rebuild
   (`POST /api/index/rebuild`) and the duplicate scan (`POST
   /api/duplicates`) stream progress as SSE, read with `fetch` + a body
   reader (`frontend/src/sse.ts`). Tauri custom protocol responses are
   buffered: the jobs still complete, but every progress message arrives at
   the end. Options:
   - accept it at first (no work; the progress bar stays empty);
   - **Tauri Channel (preferred, ~1.5 days)**: two desktop commands read the
     same event receiver the SSE handlers use and send each event to a
     `Channel`; a small transport switch next to `readSseStream` uses fetch
     in a browser and `invoke` + `Channel` under Tauri. The server code
     doesn't change, but the page then needs Tauri IPC (capability for the
     `gio` origin);
   - a polling endpoint (`GET /api/jobs/{id}`), the same in both transports
     but an API change in `web_server`.
4. **Downloads and drag & drop**: unchanged from phase 1 (`on_download`,
   `disable_drag_drop_handler`), checked again on the custom scheme.
5. **Cross-OS check (~1 day)**: playback, uploads, exports, print, the
   Library and Search on the three OSes.

## Phase 3 — Polish and distribution

- **Installers in CI**: a workflow building on the three OSes for tags
  (`tauri-action`), uploading `.msi`/NSIS, `.dmg`, `.deb`/`.rpm`/`.AppImage`.
  Today `cross_compile.yaml` excludes `desktop` (`cross`'s images have no
  WebKitGTK).
- **Signing**: macOS signing + notarization (unsigned apps need a right-click
  → Open), Windows Authenticode (SmartScreen warnings otherwise).
- **File associations**: register `.gp`, `.gp3`, `.gp4`, `.gp5`, `.gpx`,
  `.mscz`, `.musicxml` in the bundles; on macOS the files come through
  `RunEvent::Opened`, not argv. A second launch with a file should go to the
  running app (single-instance plugin) and open a tab there.
- **Startup errors**: a broken `score_server.toml` or an explicit database
  that can't open only logs and exits; on Windows release builds there is no
  console, so nothing shows. Show them in a dialog.
- **Log file**: no console on Windows release builds; write logs to the
  user's log folder.
- **Download feedback**: the page doesn't know a download finished; a
  browser shows a download bar. Show where the file was saved. Also: wry
  splits the suggested name at its first dot, so an existing `My.Song.gp5`
  becomes `My (1).Song.gp5`.
- **Print on macOS**: `window.print()` has a history of doing nothing in
  WKWebView; Tauri's `Webview::print()` may be needed there.
- **Real icon** to replace the placeholder.
- **Nix package** for the desktop app (`wrapGAppsHook3`, GStreamer plugins).
