# Score / tab editor — Roadmap

Goal: enter and change notes on the standard staff and on tab, in the web
viewer, mostly from the keyboard, with fewer keystrokes and fewer modes than
existing software.

Status (2026-12-18): idea, nothing started. The open decisions below must be
settled before phase 2.

## What alphaTab gives (1.9)

alphaTab draws and plays scores; as far as known it has **no editing API and
no editing UI**. The editor is ours, alphaTab is the view.

- **Hit-testing**: `renderer.boundsLookup` gives the box of every bar, beat
  and note (already used in `main.ts` for loops and selections), so a cursor
  can be drawn as an overlay, like the loop selection.
- **Redraw after a change**: change `api.score` (beats, notes, durations),
  then `score.finish(settings)` and `api.renderScore(score, tracks)`. The
  MIDI is rebuilt with it, so the edit is heard at once.
- **alphaTex**: alphaTab's text notation is close to what is wanted here
  (`:8` sets the duration, `5.3` = fret 5 on string 3, `\ro` / `\rc 2` for
  repeats), useful as a model and for tests.

Missing:

- **Partial redraw**: every change redraws the whole score. While editing,
  draw only the edited track, and maybe only the bars around the cursor
  (`display.startBar` / `display.barCount`).
- **Saving**: alphaTab can only export GP7, from its own (lossy) model. See
  decision 1.

## Open decisions

1. **Where the edits live**
   - **A. alphaTab model + its GP7 exporter**: simplest, but alphaTab's
     import drops data our Rust model keeps; re-saving an existing file would
     lose it. Only fit for new scores.
   - **B. Mixed (proposed)**: each edit changes the alphaTab score (seen and
     heard at once) and is also recorded as an operation. On Save, the
     operations go to the server, which applies them to the Rust model
     through the 22.0 file edit pipeline (check → dialog → `.bak` → save),
     like 22.6 chords with its pending hand edits. Cost: each operation is
     written twice (TypeScript preview, Rust apply) and both must agree.
     The operation list also gives undo/redo for free.
   - **C. alphaTex buffer**: the editor holds alphaTex text, rendered with
     `api.tex()`, parsed in Rust on save. Good for new scores typed from
     scratch, poor for editing rich existing files.
2. **Digit conflict**: digits are wanted for rhythm, frets and octaves.
   Proposed: the duration stays set until changed; digits mean **duration on
   the standard staff, fret on tab**; **Alt+digit is always duration**.
   Other choices: numpad for durations, or a `:` prefix (`:8`, alphaTex
   style).
3. **Duration numbering**: index (1 whole, 2 half, 3 quarter, 4 8th,
   5 16th, 6 32nd, 7 64th — one key each, proposed) or denominator (1, 2, 4,
   8, 16, 32, 64 — needs two keys for 16/32/64).
4. **Flat key**: `b` is also the note B (after A, is `b` "A♭" or a new B?).
   Proposed: `#` sharp, `-` flat (or ↑/↓ = one semitone), `b` is only the
   note B.
5. **Octave**: an octave digit after the letter conflicts with duration
   digits. Proposed: the octave closest to the previous note (LilyPond
   relative mode), `'` / `,` (or Ctrl+↑/↓) for one octave up / down. An
   absolute octave digit only in a separate "pitch" mode, if at all.
6. **Bar overflow**: when a note does not fit in the bar — split it with a
   tie into the next bar, push the following beats to the next bars, or
   allow an incomplete/overfull bar and mark it.
7. **4-bar repeat (`%4`)**: see the format table below; on save to a format
   without it, warn (rewrite loss) or write the bars out in full.

## Keymap (proposed)

All keys go to Settings › Keyboard in a new **Editor** group (rebindable
like the rest), active only while edit mode is on.

| Action                       | Key                                                       |
| ---------------------------- | --------------------------------------------------------- |
| Duration                     | 1–7 on standard staff, Alt+1–7 everywhere (decision 2, 3) |
| Fret (tab)                   | digits; 2nd digit allowed while the fret stays ≤ max fret |
| Commit fret                  | Space, →, ↑/↓, or a first digit that can't start 2 digits |
| Note (standard staff)        | A–G                                                       |
| Sharp / flat                 | `#` / `-` (decision 4)                                    |
| Octave up / down             | `'` / `,` (decision 5)                                    |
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
| alphaTab draws  | yes                         | yes                    | to check      |

## Phase 0 — Spike

- Check alphaTab 1.9 for any editing helpers; check `SimileMark` values
  (4 bars?) and alphaTex pitch notes.
- Change one beat in `api.score`, redraw, measure the time on a large file
  (all tracks vs. one track vs. a bar window).
- Settle the open decisions.

## Phase 1 — Edit mode and cursor

- Edit mode toggle (per score tab), cursor overlay from `boundsLookup`,
  ←/→/↑/↓ and Ctrl+←/→ moves, click to place the cursor.
- Editor group in Settings › Keyboard.
- Show only the edited track while editing (or the bar window, from
  phase 0).

## Phase 2 — Tab entry

- Frets, durations, rests, dots, ties, chords by string, delete / insert.
- Bar overflow rule (decision 6).
- Operation list + undo/redo; play the note when entered.

## Phase 3 — Save

- Send the operations to the server, apply them in Rust, through the 22.0
  pipeline (rewrite loss shown, `.bak`, 409 stamp). Shared test cases so the
  TypeScript preview and the Rust apply give the same result.
- Leaving edit mode or closing the tab with unsaved edits asks first.

## Phase 4 — Standard staff entry

- Letters, accidentals, relative octave, string picked by the fingering
  code; Alt+↑/↓ to change string.
- Works on staves without tab (piano, voice).

## Phase 5 — Structure

- Repeats with count, bar repeats (1 / 2 / 4, with the format warnings),
  triplets, voices 1–4.
- Later: voltas, time / key signature and tempo changes, insert / remove
  bars.

## Phase 6 — New score

- Empty score: title, instrument, tuning, time signature, tempo, number of
  bars; saved as a new file in the library (format chosen, GP7 or GP5).
