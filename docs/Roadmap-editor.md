# Score / tab editor — Roadmap

Goal: enter and change notes on the standard staff and on tab, in the web
viewer, mostly from the keyboard, with fewer keystrokes and fewer modes than
existing software.

Status (2026-12-28): phases 0 to 5 done, decisions settled. Next: phase 6.

## What alphaTab gives (1.9)

alphaTab draws and plays scores; as far as known it has **no editing API and
no editing UI**. The editor is ours, alphaTab is the view.

- **Hit-testing**: `renderer.boundsLookup` gives the box of every bar, beat
  and note (already used in `main.ts` for loops and selections), so a cursor
  can be drawn as an overlay, like the loop selection.
- **Redraw after a change**: change `api.score` (beats, notes, durations),
  then `score.finish(settings)` and `api.renderScore(score, tracks, hints)`.
  With the same score object, `scoreLoaded` does not fire and the MIDI is
  **not** rebuilt: call `api.loadMidiForScore()` for the edit to be heard.
- **alphaTex**: alphaTab's text notation is close to what is wanted here
  (`:8` sets the duration, `5.3` = fret 5 on string 3, `\ro` / `\rc 2` for
  repeats), useful as a model and for tests.

Missing:

- **Cheap redraw**: the hint `firstChangedMasterBar` only redraws from the
  edited system to the end, but with workers the whole score is still sent to
  the worker at each change (see the Phase 0 results).
- **Saving**: alphaTab can only export GP7, from its own (lossy) model. See
  decision 1.

## Decisions (2026-12-28)

1. **Where the edits live**: mixed. Each edit changes the alphaTab score (seen
   and heard at once) and is recorded as an operation. On Save, the operations
   go to the server, which applies them to the Rust model through the 22.0 file
   edit pipeline (check → dialog → `.bak` → save), like 22.6 chords with its
   pending hand edits. Each operation is written twice (TypeScript preview,
   Rust apply) and both must agree. The operation list also gives undo/redo.
   alphaTab's GP7 exporter is not used: its model drops data ours keeps.
2. **Digits**: duration on the standard staff, fret on tab; the duration stays
   set until changed. **Alt+digit is always duration**.
3. **Duration numbering**: index — 1 whole, 2 half, 3 quarter, 4 8th, 5 16th,
   6 32nd, 7 64th.
4. **Accidentals**: `#` sharp, `-` flat; `b` is only the note B.
5. **Octave**: the one closest to the previous note (LilyPond relative mode);
   `'` / `,` (or Ctrl+↑/↓) one octave up / down.
6. **Bar overflow**: the note is kept and the bar is marked overfull until
   fixed. No other bar changes. (Incomplete bars: marked the same way.)
7. **4-bar repeat (`%4`)**: kept in the Rust model
   (`MeasureRepeatKind::Fourth`), which the `renderer` crate already reads.
   On output it depends on the format: kept where it exists (see the table
   below), bars written out where it does not. alphaTab cannot show it, so
   what the edit view draws is still to choose (phase 5).
8. **Rendering while editing**: keep alphaTab's workers, as the viewer does
   today. Look again if large files feel slow (numbers in phase 0).

## Keymap

All keys go to Settings › Keyboard in a new **Editor** group (rebindable
like the rest), active only while edit mode is on.

| Action                       | Key                                                       |
| ---------------------------- | --------------------------------------------------------- |
| Duration                     | 1–7 on standard staff, Alt+1–7 everywhere                 |
| Fret (tab)                   | digits; 2nd digit allowed while the fret stays ≤ max fret |
| Commit fret                  | Space, →, ↑/↓, or a first digit that can't start 2 digits |
| Note (standard staff)        | A–G                                                       |
| Sharp / flat                 | `#` / `-`                                                 |
| Octave up / down             | `'` / `,`                                                 |
| Other string, same pitch     | Alt+↑/↓                                                   |
| Add note to the beat (chord) | Shift+letter; on tab ↑/↓ to another string + fret         |
| Rest                         | `r` (`0` is the open string)                              |
| Dot                          | `.`                                                       |
| Tie                          | `~`                                                       |
| Triplet                      | `t`                                                       |
| Voice                        | Ctrl+1–4                                                  |
| Repeat start / end           | `\|:` / `:\|`, `:\|3` = played 3 times                    |
| Bar repeat 1 / 2 / 4 bars    | `%` / `%2` / `%4` (read as one sequence)                  |
| Move                         | ←/→ beat, ↑/↓ string (tab), Ctrl+←/→ bar                  |
| Delete / insert              | Delete, Backspace, Insert (beat before)                   |
| Undo / redo                  | Ctrl+Z / Ctrl+Shift+Z                                     |
| Save into the file           | Ctrl+S                                                    |

Notes:

- **Two-digit frets**: no timeout (Guitar Pro's guess). Digits add up until
  a commit key; with a 24-fret neck, a first digit of 3 or more commits at
  once.
- **Letters on tab**: the string/fret is picked with the 19.x fingering and
  chord-alternatives code; Alt+↑/↓ moves it to another string.
- **Solfège**: the setting exists, but do/ré/mi needs two letters; keep A–G
  for typing, show solfège names in the display only.
- **Play while typing**: each entered note or chord sounds once.

## Bar repeats per format

| Format          | 1 bar (`%`)                 | 2 bars (`%2`)          | 4 bars (`%4`) |
| --------------- | --------------------------- | ---------------------- | ------------- |
| GP3 / GP4 / GP5 | no                          | no                     | no            |
| GPX / GP7       | yes (`Simple`)              | yes (`FirstOfDouble`…) | no            |
| MSCZ / MusicXML | yes                         | yes                    | yes           |
| Rust model      | `MeasureRepeatKind::Single` | `Double`               | `Fourth`      |
| alphaTab draws  | yes                         | yes                    | no            |

Our MuseScore writer writes no measure repeat: a save to MSCZ writes the bars
out, like GP3–5.

## Phase 0 — Spike

- Check alphaTab 1.9 for any editing helpers; check `SimileMark` values
  (4 bars?) and alphaTex pitch notes. **Done**
- Change one beat in `api.score`, redraw, measure the time on a large file
  (all tracks vs. one track vs. a bar window). **Done**
- Settle the open decisions. **Done**

### Results (2026-12-28, alphaTab 1.9.0)

**Editing helpers**: only model methods (`Voice.addBeat` / `insertBeat`,
`Beat.addNote` / `removeNote`, `Bar.addVoice`, `Score.addMasterBar`,
`Track.addStaff`…). No beat removal, no undo, no editor UI.

- A second `score.finish()` on a loaded score leaves its JSON unchanged
  (tried: hammer-on, slide, let ring, palm mute, tie, vibrato, tuplet), so
  calling it after each edit is fine. Still to test on real edits: removing
  the target of a tie, slide or hammer-on.
- `SimileMark`: `None`, `Simple`, `FirstOfDouble`, `SecondOfDouble`. No
  4-bar mark.
- alphaTex takes pitch notes with an octave (`C4`, `D#4`, `Bb3`,
  `(C4 E4 G4)`) on a staff without tab; `Note.octave` is one more than the
  written octave.

**Redraw time** after one note change, until the visible bars are painted
(ms, median of 7, headless Firefox, 1200 px page layout, synthetic score:
8th notes everywhere, score + tab; the desktop app's WebKit not measured):

| Tracks × bars | What is redrawn                 | Workers (app today) | No workers |
| ------------- | ------------------------------- | ------------------- | ---------- |
| 1 × 64        | all, full                       | 29                  | 26         |
| 4 × 128       | all, full                       | 183                 | 117        |
| 4 × 128       | one track, full                 | 102                 | 38         |
| 4 × 128       | one track, partial (middle bar) | 84                  | 22         |
| 4 × 128       | one track, 8-bar window         | 71                  | 10         |
| 8 × 256       | all, full                       | 633                 | 431        |
| 8 × 256       | one track, full                 | 263                 | 75         |
| 8 × 256       | one track, partial (middle bar) | 289                 | 53         |
| 8 × 256       | one track, 8-bar window         | 214                 | 20         |

- With workers, the floor on large scores is sending the whole score to the
  worker (8 × 256: about 50 ms on the main thread, more in the worker), so
  partial redraw and the bar window gain little.
- `score.finish()`: 4 ms (4 × 128), 15 ms (8 × 256). MIDI generation: 10 ms
  and 50 ms, to add when the MIDI is rebuilt.
- Partial redraw gave the same beat positions as a full redraw (one track,
  64 bars). It falls back to a full redraw if the shortest note value of the
  drawn tracks changes, and needs lazy loading (on by default).
- Not measured: `loadMidiForScore()` in the running player (does it stop
  playback?).

**For phase 1**: draw only the edited track, with `firstChangedMasterBar` +
`reuseViewport`. No bar window: it loses the surrounding score. Rebuild the
MIDI after a short pause in typing, not at each key.

## Phase 1 — Edit mode and cursor

**Done** (`src/editorView.ts`, `editCursor.ts`, `editGeometry.ts`).

- Edit mode toggle (✏ Edit in the score bar, Shift+E, Esc leaves), per score
  tab, not kept over a reload. Shown where the file may be edited
  (`--allow-edit`).
- Cursor overlay from `boundsLookup` on the standard staff and the tab; ↑/↓
  go string by string (line by line) and cross from one to the other. ←/→
  beat by beat, Ctrl+←/→ by bar, click to place it.
- Keyboard moves take the playback position along, unless it's playing.
- Editor group in Settings › Keyboard: its keys work in edit mode only, where
  they come before a viewer key on the same press.
- Only the edited track is shown; ticking another one switches to it. The
  tracks shown before come back on leaving.
- Edit mode always draws with alphaTab (our renderer draws the saved file).

## Phase 2 — Tab entry

**Done** (`src/editOps.ts`, `editEntry.ts`).

- Frets, durations (the current one shown beside ✏ Edit), rests, dots, ties,
  chords string by string. Each entry sounds once.
- A typed fret keeps the beat's duration; a duration key changes the beat and
  what new beats get.
- → on the last beat of an incomplete bar adds a rest there.
- Delete: the note on the string, or the beat when it's a rest. Backspace: the
  beat before. Insert: a beat before. A voice's last beat is left empty.
- Digits are fixed keys, matched by their place (AZERTY needs no Shift); the
  others are rebindable.
- Overfull and incomplete bars of the edited track are framed in red.
- Operation list with undo/redo, one per score tab, plain data addressed by
  (track, staff, bar, voice, beat, string). Replayed when the tab's score is
  loaded again; dropped if the file's tracks or bars changed.
- Transposing, Remove bass and chord alternatives are refused in edit mode, and
  edit mode is refused while one of them is on.
- Analyses, exports and our renderer still read the saved file.

## Phase 3 — Save

**Done** (`guitarpro/src/edit/notes.rs`, `POST /api/score/{id}/notes[/check]`,
`src/noteSave.ts`).

- "Save notes (n)" / "Discard" above the tracks, and Ctrl+S in edit mode
  (rebindable). The operations are applied to the song in Rust and saved
  through the 22.0 pipeline: check, confirmation (what else the rewrite
  changes, the edited track included), `.bak`, 409 if the file changed on
  disk. A save is refused when an edited bar doesn't read back as edited.
- After a save the score is loaded again; its undo history starts over.
- Discard undoes every edit; redo still has them.
- E, Esc or ✏ Edit with unsaved edits asks: Save / Discard / Keep for later /
  Cancel. Game mode and showing several tracks leave silently, edits kept.
  Closing the tab asks Save / Discard / Cancel; leaving the page, the browser's
  own prompt.
- Removing, reordering and merging tracks are refused while note edits wait.
- Grace notes can't be edited, nor notes or beats removed or beats inserted
  right after one (GP3–5 keep them on the note, GP6–7 as beats).
- A file with a track of several staves (a piano) can't be written, by this or
  any other file edit: the song model keeps one staff per track.
- `test/note_edits.json` holds cases run by both `cargo test` and `pnpm test`.

## Phase 4 — Standard staff entry

**Done** (`src/editPitch.ts`, `src/editorView.ts`).

- A–G enters a note, Shift+letter adds one to the chord (Shift+E is a note
  while editing; leave with Esc or ✏ Edit). The cursor stays on the beat.
- Octave: the closest on the staff to the note before (in a chord, to the note
  just entered). Accidental: the key signature's, or an earlier one of the bar
  on the same line.
- `#` / `-` a semitone, `'` / `,` (or Ctrl+↑/↓) an octave, Alt+↑/↓ the
  same pitch on another string. On a standard staff these keys win over the
  digits (AZERTY's `-` and `'`); durations there are then Alt+digit.
- String: picked in the browser, not by the server's fingering code — of the
  free strings, the fret closest to the frets just before.
- Staves without a tab work when their track has strings. A staff without any
  (and percussion) takes no letters.
- Spelling follows the key signature as alphaTab draws it: a B flat typed in C
  major shows as A sharp. The song model keeps no spelling.
- New operation `moveNote` (a note to another string), in both applies.

## Phase 5 — Structure

- Repeats with count, bar repeats (1 / 2 / 4; written out on save where the
  format lacks them, and say so in the dialog), triplets, voices 1–4.
  - Done. Triplet (`t`): a beat splits into three of half its value, or its
    triplet becomes one beat again. `%4` copies the four bars before (no
    sign). A repeated bar takes no notes until its sign is removed (`%`).
    Voices: GP3/4 one, GP5 two, others four.
  - The MuseScore reader now reads tuplets (it ignored them).
- Later: voltas, time / key signature and tempo changes, insert / remove
  bars.

## Later

- Several staves per track in the song model, its GP6–7 reader and writers:
  until then such files are refused on save, and the server's analyses see the
  first staff only (and, after a two-staff track, the wrong bars).

## Phase 6 — New score

- Empty score: title, instrument, tuning, time signature, tempo, number of
  bars; saved as a new file in the library (format chosen, GP7 or GP5).
