# --- Variables ---
frontend_dir := "web_server/frontend"

# --- Development ---

# Build the project in debug mode
build:
    cargo build

# Run the project
run *args:
    cargo run -- {{args}}

# Build the frontend (requires pnpm and Node.js)
frontend-build:
    pnpm --dir {{frontend_dir}} install
    pnpm --dir {{frontend_dir}} build

# Build frontend (if needed) then run the score_server. Pass a file path to preload it.
serve *args: frontend-build
    cargo run -p web_server -- {{args}}

# Run the frontend unit tests (vitest)
frontend-test:
    pnpm --dir {{frontend_dir}} install
    pnpm --dir {{frontend_dir}} test

# Start the frontend dev server with hot-reload (proxies /api/* to axum on :3000)
frontend-dev:
    pnpm --dir {{frontend_dir}} install
    pnpm --dir {{frontend_dir}} dev

# Download a MuseScore General MIDI SoundFont (MIT) for web playback into
# $XDG_DATA_HOME/guitar-io/soundfonts/, where score_server picks it up.
# Usage: just soundfont                  → FluidR3Mono_GM.sf3 (~24 MB)
#        just soundfont "MS Basic.sf3"   → MS Basic (~51 MB, MuseScore 4 default)
soundfont name="FluidR3Mono_GM.sf3":
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{name}}" in
        "FluidR3Mono_GM.sf3"|"MS Basic.sf3") ;;
        *) echo "unknown SoundFont '{{name}}' (expected FluidR3Mono_GM.sf3 or 'MS Basic.sf3')" >&2; exit 1 ;;
    esac
    dir="${XDG_DATA_HOME:-$HOME/.local/share}/guitar-io/soundfonts"
    mkdir -p "$dir"
    target="$dir/{{name}}"
    if [ -f "$target" ]; then echo "already present: $target"; exit 0; fi
    url="https://github.com/musescore/MuseScore/raw/refs/heads/main/share/sound/{{replace(name, ' ', '%20')}}"
    # Download to a .part file so a partial download is never served.
    curl --fail --location --progress-bar --output "$target.part" "$url"
    mv "$target.part" "$target"
    echo "saved: $target"

# Build everything for release: frontend then backend with embedded assets
build-web: frontend-build
    cargo build -p web_server --release --features embed

# Debug build variant (skips --release for faster incremental compiles)
build-web-dev: frontend-build
    cargo build -p web_server --features embed

# target/debian/guitar-io-server_<version>-1_<arch>.deb holds the binary
# (frontend embedded), a systemd user unit, a menu entry and an example
# config. Refused on NixOS, where the binary would link against /nix/store.
# Build the Debian/Ubuntu package of score_server (needs cargo-deb)
deb: frontend-build
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -e /etc/NIXOS ]; then
        echo "build the .deb on Debian/Ubuntu: here score_server links against /nix/store" >&2
        exit 1
    fi
    cargo deb -p web_server

# --- Desktop app (Tauri, desktop/) ---

# Run the desktop app (debug). Pass a score path to open it on launch.
# The frontend is read from web_server/frontend/dist/: run `just frontend-build` after frontend changes.
desktop *args:
    cargo run -p desktop -- {{args}}

# Build the installers for this OS into target/release/bundle/
# (Linux: .deb, .rpm, .AppImage; macOS: .app, .dmg; Windows: .msi, NSIS .exe)
desktop-bundle: frontend-build
    cd desktop && cargo tauri build

# Regenerate every app icon size from desktop/icons/app-icon.svg
desktop-icons:
    cd desktop && cargo tauri icon icons/app-icon.svg -o icons
    rm -rf desktop/icons/android desktop/icons/ios desktop/icons/Square*Logo.png desktop/icons/StoreLogo.png

# Watch for changes and run (requires cargo-watch)
watch:
    cargo watch -x run

# --- FFI (C ABI) ---

# Build the C shared/static library and regenerate ffi/include/guitarpro.h
ffi-build:
    cargo build -p guitarpro-ffi --release

# Build and run the C demo against the debug cdylib
# Usage: just ffi-demo test/Chords.gp5 [mscz]
ffi-demo *args:
    cargo build -p guitarpro-ffi
    cc -Wall -Wextra -I ffi/include ffi/c/demo.c \
       -L target/debug -lguitarpro_ffi \
       -Wl,-rpath,{{justfile_directory()}}/target/debug \
       -o target/debug/gpio-demo
    ./target/debug/gpio-demo {{args}}

# --- Renderer (SMuFL score + tab) ---

# Regenerate renderer/src/smufl/glyphs.rs from renderer/assets/glyphnames.json
renderer-glyphs:
    cargo run -p renderer --example gen_glyphs

# Build the renderer's WebAssembly module (target/wasm32-unknown-unknown/release/renderer_wasm.wasm)
renderer-wasm:
    cargo build -p renderer_wasm --target wasm32-unknown-unknown --release

# The renderer for the web frontend: the WebAssembly module and its glue code,
# built for size, into web_server/frontend/src/renderer/pkg/ (committed).
# Run it after a change to guitarpro/, renderer/ or renderer_wasm/, then
# `just frontend-build`.
renderer-web:
    #!/usr/bin/env bash
    set -euo pipefail
    export CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=true
    export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_PANIC=abort
    # Paths of this machine stay out of the committed module.
    export RUSTFLAGS="--remap-path-prefix=$PWD=. --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"
    target="${CARGO_TARGET_DIR:-target}/renderer-web"
    cargo build -p renderer_wasm --target wasm32-unknown-unknown --release --target-dir "$target"
    out="{{frontend_dir}}/src/renderer/pkg"
    wasm-bindgen --target web --out-dir "$out" "$target/wasm32-unknown-unknown/release/renderer_wasm.wasm"
    # What LLVM already uses for wasm32-unknown-unknown.
    wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
        --enable-mutable-globals --enable-multivalue --enable-reference-types \
        "$out/renderer_wasm_bg.wasm" -o "$out/renderer_wasm_bg.wasm"

# --- Quality Control ---

# Run all tests
test:
    cargo nextest run

# Search speed per keystroke on a synthetic 179k-file library (target 150 ms).
# SEARCH_BENCH_DIR keeps the databases between runs; SEARCH_BENCH_INDEX (+
# SEARCH_BENCH_MUSICBRAINZ) measures real ones: see web_server/benches/search.rs
bench-search:
    cargo bench -p web_server --bench search

# Run a full health check (Vulnerabilities, Unmaintained crates, Licenses, Unused Deps)
health-check:
    cargo deny check
    cargo machete

# Report direct dependencies with a newer release available (informational, never fails)
outdated:
    cargo outdated --root-deps-only --exit-code 0

# Run clippy with strict warnings
lint:
    cargo clippy --all-targets --all-features -- -D warnings

# Format all code
fmt:
    cargo fmt --all

# Run all pre-commit hooks manually on all files
check:
    prek run --all-files

# Force update hooks
update-hooks:
    prek autoupdate

# Run gitleaks to scan for secrets
scan-secrets:
    gitleaks detect --verbose --redact

# Check that overall line coverage meets the 80% threshold
# BASE is accepted for interface compatibility with CI (e.g.: just coverage-check master)
coverage-check BASE="master":
    cargo llvm-cov --lcov --output-path lcov.info
    cargo llvm-cov report --fail-under-lines 80

# --- Cleanup ---

# Clean build artifacts
clean:
    cargo clean

# --- CI ---

# Run the complete CI pipeline (use this when already inside `nix develop`)
ci-all: fmt lint test renderer-wasm health-check scan-secrets

# Run the complete CI pipeline via Nix devshell — no docker/podman needed
# Equivalent to what Woodpecker and Forgejo Actions run in containers
ci-local:
    nix develop --command just fmt
    nix develop --command just lint
    nix develop --command just test
    nix develop --command just renderer-wasm
    nix develop --command just health-check
    nix develop --command just scan-secrets
    @echo "All CI checks passed!"

# Run a quick subset (format + lint + test) — fast feedback loop
ci: fmt lint test
    @echo "Quick checks passed!"

# --- Changelog ---

# Generate or update CHANGELOG.md from conventional commits
changelog:
    git cliff -o CHANGELOG.md
    @echo "CHANGELOG.md updated — commit it before tagging"

# Preview changelog entries for commits not yet in a release
changelog-unreleased:
    git cliff --unreleased

# --- Release ---

# Create and push an annotated release tag, triggering the release workflow
# Usage: just tag v1.2.3
tag VERSION:
    git tag -a {{VERSION}} -m "Release {{VERSION}}"
    git push origin {{VERSION}}
    @echo "Pushed tag {{VERSION}} — release workflow will start on Codeberg"

# Build a release binary for the current platform
build-release:
    cargo build --release

# Build a release binary for a specific cross-compilation target
# Requires `cross` in your PATH (included in flake.nix devShell)
# Usage: just build-release-cross aarch64-unknown-linux-gnu
build-release-cross TARGET:
    cross build --release --target {{TARGET}}
