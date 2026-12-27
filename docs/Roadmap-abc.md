# ABC notation — Roadmap

Goal: read ABC files (folk and trad tunes, `.abc`) into the optimized model,
and write a melody-only ABC text from it. ABC is a notation format with no
tab model, so it never counts as a lossless roundtrip format.

Status (2026-12-27): planned, nothing written. MNX was looked at and left
out for now (draft spec, no tools reading it); see "Not planned".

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
- Entry points: `abc_to_loaded_score(text) -> Result<Vec<LoadedScore>,
  AbcError>` and `loaded_score_to_abc(score, options) -> (String,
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

- [ ] Fixtures in `guitarpro/tests/fixtures/abc/`: a handful of real tunes
      (reel, jig, waltz with a pickup bar, a tune in a mode, a tune with
      voltas), each with the expected bar count and note count.
- [ ] `AbcError` and the line/column carrying lexer.
- [ ] Headers, key signatures and modes, meter, default length, tempo.
- [ ] Notes, rests, lengths, broken rhythm, ties, bar lines.
- [ ] Pickup bar (anacrusis): first measure shorter than the meter.
- [ ] Repeats and voltas into `MeasureDef` navigation.
- [ ] Tuplets, grace notes, chords in brackets, decorations.
- [ ] Chord symbols (`"Am"`) and lyrics (`w:`).

### Phase 2 — Reader: voices, files, integration

- [ ] `V:` voices as tracks, `%%score` ignored.
- [ ] Several tunes per file; index argument.
- [ ] `read_score_bytes` detection, `score_tool convert` and `inspect`
      accept `.abc`.
- [ ] Web server: `.abc` scanned and indexed like the other formats
      (title, composer, key, meter, tempo); melody columns for note search.
- [ ] Renderer: an ABC score draws on the staff with no extra work (check
      with snapshot tests on two fixtures).

### Phase 3 — Writer

- [ ] Header and body writer, bar lines every measure, a line break every
      4 bars.
- [ ] Repeats, voltas, tuplets, ties, chord symbols, lyrics.
- [ ] `LossReport` entries for everything dropped.
- [ ] Roundtrip tests: ABC → model → ABC → model gives the same notes and
      durations on every fixture. GP5 → ABC checked on melody only (pitches
      and durations of the first voice).
- [ ] `score_tool convert --to abc`.

### Phase 4 — Web

- [ ] Export dialog: "ABC (melody only)" with the loss list shown.
- [ ] Licks and riffs: "Copy as ABC" on a saved lick.
- [ ] Optional: paste ABC text to open it (no file).

## Tests

- Unit tests next to each module (lexer cases, one per token kind).
- Fixture reads in `guitarpro/tests/abc.rs`.
- A malformed-input set: truncated file, unknown header, bad tuplet, key
  with a typo; none panics, each gives a warning or a typed error.
- `just coverage-check` above 85 % on the new module.

## Open decisions

1. **Ornaments**: `~` (Irish roll) has no model equivalent. Proposed: read
   as a turn-style ornament mark and write it back; or drop it with a
   warning.
2. **Several tunes in a file**: first tune only, or a library entry per
   tune in the web index. Proposed: one entry per tune, `X:` number in the
   title when there are several.
3. **Default `L:`** when missing: the ABC standard says 1/8 for meters of
   0.75 or more and 1/16 below. Proposed: follow the standard.
4. **Writer, several voices**: first voice only (proposed), or `V:` blocks
   per voice.
5. **Dialects**: abcjs and abc2midi accept extensions (`%%MIDI` program and
   channel). Proposed: read `%%MIDI program` only, to pick the instrument.

## Not planned

- **MNX** (W3C draft JSON format): the spec was still changing and almost no
  program reads or writes it. Reconsider when it is final and one major
  tool supports it; export would map cleanly from the model.
- ABC tab output (`%%abc-tab` style extensions of single renderers).
- Playing back ABC directly: it goes through the model and the existing MIDI
  export.
