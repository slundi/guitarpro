# Desktop app (Tauri) — Roadmap

Goal: a native app for Linux, macOS and Windows that wraps the web viewer
(`web_server` + its frontend) in a window, while `score_server` stays
available as it is (browser, Docker, NixOS module).

Status (2026-12-12): phase 2 done (option B, custom protocol) and checked
on Linux; macOS and Windows not checked yet. Phase 3 planned.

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
  folder under the suggested name, `(1)` added before the last extension
  when the file exists. Since phase 2 the app writes them itself (see
  below).
- **Files**: a score path on the command line opens it (`guitar-io
  song.gp5`), which also makes "Open with" work on Linux and Windows. No file
  associations yet (phase 3).
- **Icon**: a placeholder (`desktop/icons/app-icon.svg`, a pick with a note);
  `just desktop-icons` regenerates every size from it.
- **Licenses**: Tauri brings 5 MPL-2.0 crates, allowed one by one in
  `deny.toml` (`cssparser`, `cssparser-macros`, `selectors`, `dtoa-short`,
  `option-ext`).

## Phase 1 — Embedded localhost server (option A) ✅ (replaced by phase 2)

The app ran the axum router inside itself and the window loaded it like a
browser. The listener and the access token below are gone since phase 2.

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

## Phase 2 — Custom protocol, no TCP port (option B) ✅ (Linux)

A Tauri custom protocol (`gio://`) hands each request to the same axum
`Router`. No port is opened, so no token is needed, and the app can't clash
with a `score_server` on the same machine. `score_server` is unchanged.

- **Bridge** (`desktop/src/protocol.rs`):
  `register_asynchronous_uri_scheme_protocol("gio", …)` turns the webview's
  `http::Request<Vec<u8>>` into an axum request, runs `Router::oneshot` and
  sends the collected body back. The router is `web_server::frontend::app`:
  the API and the embedded frontend without CORS (every request is
  same-origin and nothing else can reach the scheme) and without
  compression (`Accept-Encoding` is removed: nothing to gain in memory, and
  the webview may not decode it). Uploads arrive whole in the `Vec<u8>`.
  Origins: `gio://localhost` on Linux/macOS, `http://gio.localhost` on
  Windows. The window opens at `<origin>/[?id=<preloaded score>]`. The TCP
  listener and `web_server::http::access_token` are removed.
- **Live progress** (`desktop/src/stream.rs`, `frontend/src/eventStream.ts`):
  custom-scheme responses arrive in one piece, so the SSE progress of index
  runs (`POST /api/index/rebuild`) and duplicate scans (`POST
  /api/duplicates`) would only show at the end. `postEventStream()` uses
  `fetch` + the body reader in a browser; under Tauri it calls the
  `stream_request` command, which sends the same request to the same router
  and forwards each chunk of the SSE body on a Tauri `Channel`, then an
  `end` event (status, and the body of a failure). A non-2xx answer (409
  while a run is going) becomes a `Response` again on the page, so the
  callers' error handling is the same in both transports. Aborting calls
  `cancel_stream`, which drops the body: the job sees its sends fail, as
  when a browser goes away. A page served from an app-registered scheme
  counts as local for Tauri, so app commands need no capability file
  (there is no app ACL manifest).
- **Downloads** (`desktop/src/download.rs`, `frontend/src/save.ts`):
  WebKitGTK starts no download for what a custom scheme serves — neither a
  `gio://` attachment nor a blob link made by a `gio://` page (phase 1 on
  `127.0.0.1` saved both). Every save of the page goes through
  `saveBlob(blob, name)`: a download link in a browser, the `save_download`
  command under Tauri (raw bytes as the body, the name percent-encoded in
  `X-File-Name`), which writes to the Downloads folder with `create_new`
  and `(n)` before the last extension (`My.Song (1).gp5`). The "Download
  as GP5/GPX" links fetch the file and call `saveBlob` under Tauri.
  `on_download` stays for anything the webview still downloads itself.
- **Drag & drop**: unchanged (`disable_drag_drop_handler`, the page's drop
  zone).

Checked on Linux (WebKitGTK 2.52, Xvfb), the page driven by a script:
`gio://localhost` is a secure context, alphaTab's worker and AudioWorklet
load, the SoundFont loads and playback runs to the end; a full index of
`test/` shows its progress live (messages at 0.1, 0.2, 0.37 s… of a 0.6 s
run), the duplicate scan too; the JSON export, "Download as GP5" twice
(`Chords.gp5`, `Chords (1).gp5`) and a non-ASCII name are saved.

Under Xvfb on an NVIDIA machine, WebKit crashes in NVIDIA's EGL Wayland
platform: point `__EGL_EXTERNAL_PLATFORM_CONFIG_DIRS` at a folder with only
the X11/GBM platform files of `/run/opengl-driver/share/egl/egl_external_platform.d/`.

Still to do:

- **Cross-OS check (~1 day)**: playback, uploads, exports, print, drag &
  drop, the Library and Search on macOS (WKWebView) and Windows (WebView2);
  the Windows build itself is checked (`cargo check --target
  x86_64-pc-windows-gnu`).
- Not checked on Linux: real drag & drop, audio output (no sound device
  under Xvfb; the player runs), cancelling a duplicate scan live (the Rust
  and JS tests cover it).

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
- **Download feedback**: a browser shows a download bar; the app saves
  silently. `save_download` answers the saved path: show it (toast with
  "Show in folder"). The name splitting of wry (`My (1).Song.gp5`) no
  longer applies since phase 2 names the files itself.
- **Print on macOS**: `window.print()` has a history of doing nothing in
  WKWebView; Tauri's `Webview::print()` may be needed there.
- **Real icon** to replace the placeholder.
- **Nix package** for the desktop app (`wrapGAppsHook3`, GStreamer plugins).
