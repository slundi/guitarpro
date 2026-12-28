# score_tool (CLI)

`score_tool` is the command-line interface for `guitarpro`. It inspects and
processes Guitar Pro (`.gp3`, `.gp4`, `.gp5`, `.gpx`, `.gp`) and MuseScore
(`.mscz`) files.

## Installation

From the root project directory:

```bash
cargo build -p cli
```

## Sub-commands

| Command                           | Purpose                                                          |
| --------------------------------- | ---------------------------------------------------------------- |
| `info`                            | Print metadata, tracks, and timeline                             |
| `convert`                         | Convert between formats (gp3/gp4/gp5/gpx/gp/musicxml/mscz/score) |
| `extract`                         | Extract selected tracks into a new score                         |
| `duplicates`                      | Find near-duplicate score files in a directory                   |
| `repeats`                         | Analyse repeat structures and simile marks                       |
| `form`                            | Detect musical form (verse/chorus/bridge/…)                      |
| `fingering`                       | Compute left-hand guitar fingering                               |
| `export-midi`                     | Export a Standard MIDI File as the score plays (lyrics optional) |
| `render-svg`                      | Draw tracks (score, tab or both) as SVG                          |
| `export-pdf`                      | The same as a PDF, ready to print                                |
| `export-typst` / `export-latex`   | A Typst or LaTeX document with an image per line of music        |
| `export-lilypond`                 | Notes, tabs, drums and lyrics for LilyPond (.ly)                 |
| `timeline`                        | Where each track plays over the song, or its moodbar (`--mood`)  |
| `mscz list / extract / thumbnail` | Inspect and unpack MSCZ archives                                 |

Run `score_tool <command> --help` for per-command options.

## Usage

```bash
# Basic inspection (any supported format)
cargo run -p cli -- info -i path/to/file.gp5
cargo run -p cli -- info -i path/to/file.mscz

# Convert MSCZ ↔ Guitar Pro / MusicXML
cargo run -p cli -- convert -i song.mscz -o song.musicxml
cargo run -p cli -- convert -i song.gp5  -o song.mscz

# Peek inside a MuseScore archive
cargo run -p cli -- mscz list -i song.mscz
cargo run -p cli -- mscz thumbnail -i song.mscz --out cover.png
cargo run -p cli -- mscz extract -i song.mscz -o ./unpacked

# MIDI as it plays: tracks 2 then 0, with the vocal lyrics, a tone down
cargo run -p cli -- export-midi -i song.gp5 -o song.mid --track-index 2,0 --lyrics --transpose=-2

# Sheet music: every track as a PDF, the first as a Typst document, all for LilyPond
cargo run -p cli -- export-pdf -i song.gp5 -o song.pdf --track-index all
cargo run -p cli -- export-typst -i song.gp5 -o song.typ
cargo run -p cli -- export-lilypond -i song.gp5 -o song.ly

# Timeline as played (repeats unrolled); --mood: energy and register
cargo run -p cli -- timeline song.gp5
cargo run -p cli -- timeline --mood --width 80 song.gp5
```

## Supported formats

Inputs are auto-detected by extension. Legacy Guitar Pro files (`.gp3` /
`.gp4` / `.gp5`) are additionally probed for the `FICHIER GUITAR PRO`
magic string so files with the wrong extension still parse. MSCZ files
are recognised either by extension or by the ZIP magic + `META-INF/container.xml`
manifest.

Per-format size caps: **16 MB** for legacy GP, **32 MB** for MSCZ.

## Planned Features

- [ ] Export to JSON/CSV for data analysis.
- [ ] Search for specific patterns (chords, sequences).
- [ ] Transposition and tuning adjustment.
