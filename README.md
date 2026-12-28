# Guitar Pro Tools

A comprehensive suite of tools for parsing, manipulating, and visualizing Guitar Pro files in Rust.

## Project Structure

This workspace is divided into several crates:

- **[lib](guitarpro/README.md)** (`guitarpro`): The core library to read and write **Guitar Pro** files (GP3, GP4, GP5, GPX, GP7) and **MuseScore** files (MSCZ). It provides a unified data model for musical scores.
- **[cli](cli/README.md)** (`score_tool`): A command-line interface to inspect files, view metadata, and generate ASCII tablatures.
- **web_server**: (Experimental) A web server to search and browse music scores through an API.
- **desktop** (`guitar-io`): (Experimental) The web viewer in a native window (Tauri 2) for Linux, macOS and Windows, sharing `score_server`'s config and databases.
- **[ffi](ffi/README.md)** (`guitarpro-ffi`): A C ABI over the core library, so C, C++, Swift, Kotlin or Python `ctypes` can parse and convert scores. Ships `libguitarpro_ffi.{so,a}` and a generated `guitarpro.h`.

## Supported formats

| Format                          | Read | Write | Notes                                                                            |
| ------------------------------- | ---- | ----- | -------------------------------------------------------------------------------- |
| `.gp3` / `.gp4` / `.gp5`        | ✅   | ✅    | High-fidelity legacy binary                                                      |
| `.gpx` (GP6)                    | ✅   | ✅    | BCFZ/BCFS container                                                              |
| `.gp` (GP7+)                    | ✅   | ✅    | ZIP container with GPIF XML                                                      |
| `.mscz` (MuseScore 4.x)         | ✅   | ✅    | ZIP container with MSCX XML — see [`docs/Roadmap-mscz.md`](docs/Roadmap-mscz.md) |
| MusicXML (`.xml` / `.musicxml`) | ✅   | ✅    | Score-partwise and timewise                                                      |

## Features

- **Multi-format support**: GP3/GP4/GP5, GP6 (`.gpx`), GP7+ (`.gp`), MuseScore (`.mscz`), MusicXML.
- **Rich Data Model**: Exhaustive representation of tracks, measures, beats, notes, and musical effects.
- **ASCII Visualization**: Generate text-based tablatures directly from the CLI.
- **Extensible Architecture**: Module-based design with traits for easy extension.

## Usage

To get started with the CLI, run:

```bash
cargo run -p cli -- --input path/to/song.gp5 --tab
```

Inspect a MuseScore file:

```bash
cargo run -p cli -- info -i path/to/song.mscz
cargo run -p cli -- mscz list -i path/to/song.mscz
```

### Desktop app

```bash
just desktop path/to/song.gp5   # run it (debug), optionally opening a score
just desktop-bundle             # installers for this OS in target/release/bundle/
```

On Linux it needs WebKitGTK 4.1 (in the `nix develop` shell; on Debian/Ubuntu
`libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev`). See
[`docs/Roadmap-desktop.md`](docs/Roadmap-desktop.md).

### Web viewer on NixOS

The flake exports the web server as a package (`nix run .#score-server`)
and a NixOS module running it as a hardened systemd service:

```nix
{
  inputs.guitar-io.url = "git+https://gitlab.com/slundi/guitar-io";

  outputs = { nixpkgs, guitar-io, ... }: {
    nixosConfigurations.myhost = nixpkgs.lib.nixosSystem {
      modules = [
        guitar-io.nixosModules.default
        {
          services.guitar-io = {
            enable = true;
            openFirewall = true;
            supplementaryGroups = [ "music" ]; # a group that can read the scores
            settings = {
              host = "0.0.0.0";
              root = "/srv/music/scores";
            };
          };
        }
      ];
    };
  };
}
```

`settings` becomes the `score_server.toml` (same keys as the CLI flags);
favorites and MusicBrainz metadata live in `/var/lib/guitar-io`, the search index in
`/var/cache/guitar-io`, and SoundFonts dropped in
`/var/lib/guitar-io/soundfonts/` are picked up. All options are in
[nix/module.nix](nix/module.nix); its evaluation tests run with
`nix flake check`.

## Roadmap

### Library

- [x] Refactor core into `model`, `io`, and `audio` modules.
- [x] Comprehensive trait-based API for `Song` operations.
- [x] High-fidelity GP5 parsing.
- [x] Initial support for GP6/7 (.gp/.gpx) formats.
- [x] MuseScore (.mscz) read / write / conversion — see [`docs/Roadmap-mscz.md`](docs/Roadmap-mscz.md).
- [ ] Full RSE (Realistic Sound Engine) data parsing.
- [ ] Export to MIDI/Audio.
- [ ] ABC notation import / melody export — see [`docs/Roadmap-abc.md`](docs/Roadmap-abc.md).

### CLI

- [x] Basic metadata inspection.
- [x] ASCII Tablature generation.
- [x] Batch conversion (`score_tool convert`).
- [x] MSCZ archive tooling (`score_tool mscz list / extract / thumbnail`).
- [ ] Advanced search and filtering.

## Documentation

- [Web-server roadmap](docs/Roadmap-web.md)
- [Desktop app roadmap](docs/Roadmap-desktop.md)
- [MSCZ (MuseScore) roadmap](docs/Roadmap-mscz.md)
- [ABC notation roadmap](docs/Roadmap-abc.md)

## License

This project is licensed under the MIT License.
