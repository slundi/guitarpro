# ABC notation — Roadmap

Goal: read ABC files (folk and trad tunes, `.abc`) into the optimized model,
and write a melody-only ABC text from it. ABC is a notation format with no
tab model, so it never counts as a lossless roundtrip format.

Status (2026-12-28): phases 1–4 done (`convert::abc`); phase 5 to do. MNX was
looked at and left out for now (draft spec, no tools reading it); see "Not
planned".

## Why

- ABC is the main text format for folk tunes; large public collections exist
  (thesession.org and others). Importing them gives the library, note search
  and licks melodies that Guitar Pro files do not have.
- The grammar is small and the optimized model already holds everything a
  tune needs: notes, ties, tuplets, repeats and voltas, chord symbols,
  lyrics.
- Export is a cheap way to share a lick or riff as plain text.

## Scope

**Import (read)**

- Headers: `X:` (tune index), `T:` (title, extra `T:` as subtitle), `C:`
  (composer), `M:` (meter, `C` and `C|`), `L:` (default length), `Q:`
  (tempo), `K:` (key, modes, explicit accidentals, `clef=`), `V:` (voices),
  `%%` directives ignored.
- Body: notes with accidentals and octave marks (`C,` `c'`), lengths and
  rests (`z`, `x`), broken rhythm (`>` `<`), ties, slurs, tuplets
  (`(3abc`), grace notes, chords in brackets `[CEG]`, decorations
  (`.` staccato, `~` roll, `T` trill, `H` fermata, `!f!`-style dynamics),
  bar lines, repeats `|: :|`, voltas `|1 |2`, inline `[K:]` `[M:]` `[L:]`
  changes, line continuation `\`, `"Am"` chord symbols, `w:` and `W:` lyrics.
- A file with several tunes (`X:` blocks) gives one `LoadedScore` per tune;
  the reader takes the first by default, with an index argument for the
  others.
- Voices `V:` become tracks; no `V:` gives one track.
- Encoding: UTF-8, and `%%`-less Latin-1 files read lossily with a warning.

**Export (write)**

- One staff per track, one voice per staff (the first voice of each bar).
- Written: meter, tempo, key, notes, ties, tuplets, repeats and voltas,
  chord symbols (the model's, not detected ones), lyrics.
- Not written, and listed in the `LossReport`: tab, bends, slides,
  hammer-ons and pulls, tunings, capo, extra voices, effects, mixer.

## Design

- Module `guitarpro/src/convert/abc/` next to `musicxml/` and `lilypond/`:
  `mod.rs` (entry points), `lexer.rs`, `header.rs`, `body.rs`,
  `writer.rs`. Hand-written parser, no parser-combinator crate; the grammar
  is line-based.
- Entry points: `abc_to_loaded_score(text) -> Result<Vec<AbcTune>,
  AbcError>`, where `AbcTune { score, warnings }`, and
  `loaded_score_to_abc(score, options) -> (String,
  LossReport)`.
- `AbcError` with `thiserror`, carrying the line and column; never `unwrap`
  or `expect`.
- Reader is forgiving: a bad token gives a warning and is skipped, the tune
  is still read. Strict mode (CLI flag) turns warnings into errors.
- Pitch: standard guitar written an octave above sounding is not applied;
  ABC pitches are concert pitch, `clef=treble-8` only changes the clef.
- Tab: none read, none written. A guitar track from ABC gets
  `StaffDisplay::Notation`; a tab can be added later by the renderer's
  fingering pass.
- Detected format: `.abc` extension, or a first line starting with `X:`
  (`io::any::read_score_bytes`).

## Phases

Each phase starts with its tests (fixtures first), then the code.

### Phase 1 — Reader: one voice

- [x] Fixtures in `guitarpro/tests/fixtures/abc/`: a handful of real tunes
      (reel, jig, waltz with a pickup bar, a tune in a mode, a tune with
      voltas), each with the expected bar count and note count.
- [x] `AbcError` and the line/column carrying lexer.
- [x] Headers, key signatures and modes, meter, default length, tempo.
- [x] Notes, rests, lengths, broken rhythm, ties, bar lines.
- [x] Pickup bar (anacrusis): first measure shorter than the meter.
- [x] Repeats and voltas into `MeasureDef` navigation.
- [x] Tuplets, grace notes, chords in brackets, decorations.
- [x] Chord symbols (`"Am"`) and lyrics (`w:`).

### Phase 2 — Reader: voices, files, integration

- [x] `V:` voices as tracks, `%%score` ignored.
- [x] Several tunes per file; index argument.
- [x] `read_score_bytes` detection, `score_tool convert` and `info`
      accept `.abc`.
- [x] Web server: `.abc` scanned and indexed like the other formats
      (title, composer, key, meter, tempo); melody columns for note search.
- [x] Renderer: an ABC score draws on the staff with no extra work (check
      with snapshot tests on two fixtures).

Notes on phase 2:

- The web indexes and opens a file's **first tune only** (decided); one entry
  per tune is phase 5. `score_tool` reads others with `--tune N`; `--strict`
  turns warnings into errors.
- The browser gets a GPX copy marked notation-only (`abc::to_legacy_song`):
  no tab, and the file is never written (no edit, lyrics or chord saves).
  Guitar Pro holds one grace note per note, so the default viewer and GP
  exports keep the last one of a group.

### Phase 3 — Writer

- [x] Header and body writer, bar lines every measure, a line break every
      4 bars.
- [x] Repeats, voltas, tuplets, ties, chord symbols, lyrics.
- [x] `LossReport` entries for everything dropped.
- [x] Roundtrip tests: ABC → model → ABC → model gives the same notes and
      durations on every fixture. GP5 → ABC checked on melody only (pitches
      and durations of the first voice).
- [x] `score_tool convert --to abc`.

Notes on phase 3:

- `score_tool convert --to abc` writes every pitched track as a `V:` voice
  (decided); `--track N` picks one. Drum tracks are never written.
- Notes are written as they sound (with the capo). Grace notes, decorations,
  dynamics, markers and jumps are written too.
- Tuplets above 9 (Guitar Pro's 13 in the time of 8) are written in full,
  `(13:8:13`, which this reader takes; other ABC programs may not.

### Phase 4 — Web

- [x] Export dialog: "ABC (melody only)" with the loss list shown.
- [x] Licks and riffs: "Copy as ABC" on a saved lick.
- [x] Optional: paste ABC text to open it (no file).

Notes on phase 4:

- ⋯ › Export ABC… shows the text and the loss list for all pitched tracks or
  one, then downloads or copies it (`GET /api/score/{id}/abc[?track=]`). View
  transposition and changed chords are not included.
- "Copy ABC" on a lick or riff writes its bars of its track
  (`GET /api/licks/abc?id=`, `AbcOptions::bars`). Repeat signs and volta
  numbers inside those bars are kept as written.
- "Paste ABC" beside "Open file" uploads the text as a `.abc` file.

### Phase 5 — Web: a library entry per tune

- [ ] Index every tune of a file (the `X:` number in the title when there
      are several).
- [ ] Open, favorite, tag and search results point at a tune, not just a
      file (session, user data and index keys).

## Tests

- Unit tests next to each module (lexer cases, one per token kind).
- Fixture reads in `guitarpro/tests/abc.rs`.
- A malformed-input set: truncated file, unknown header, bad tuplet, key
  with a typo; none panics, each gives a warning or a typed error.
- `just coverage-check` above 85 % on the new module.

## Open decisions

1. **Ornaments** (decided): `~` (Irish roll) has no model equivalent; it is
   read as `Ornament::Turn`, to be written back as `~`.
2. **Several tunes in a file** (decided): first tune in the web for now, a
   library entry per tune later (phase 5).
3. **Default `L:`** (decided, the standard): 1/8 for meters of
   0.75 or more and 1/16 below.
4. **Writer, several voices** (decided): the first voice of each bar (the
   first with notes); the others are in the loss report.
5. **Dialects** (decided): abcjs and abc2midi accept extensions (`%%MIDI`
   program and channel). Only `%%MIDI program` is read, to pick the
   instrument.

## Not planned

- **MNX** (W3C draft JSON format): the spec was still changing and almost no
  program reads or writes it. Reconsider when it is final and one major
  tool supports it; export would map cleanly from the model.
- ABC tab output (`%%abc-tab` style extensions of single renderers).
- Playing back ABC directly: it goes through the model and the existing MIDI
  export.
