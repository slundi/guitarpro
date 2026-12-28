# Audio sync — Roadmap

Goal: link a score to an audio file of the same song in the user's music
folders, and play the recording with the cursor following the score.

Status (2026-12-28): planned, nothing implemented. Idea and costs:
[`Ideas.md`](Ideas.md#audio-sync-play-a-recording-along-the-score).

## Decisions

- **Scope**: audio index, score ↔ audio linking, playback, offset + tempo
  sync, then a tap editor with a waveform. Automatic alignment
  (chroma + DTW) is not in this roadmap.
- **A sync map belongs to (score file, audio file)**, stored in the user-data
  `library.db` (it is made by hand), and follows moved files the way tags do.
  Another copy of the same recording needs its own map.
- **Audio formats**: mp3, flac, ogg, opus, m4a, wav. No video containers.
- **Audio files are never written**: no tag edits, no rename, no sidecar file.
- **GP8 files with an embedded backing track keep playing as today.**

## What was checked (2026-12-28)

### The library (`~/Musique`, `~/Downloads/Musiques`)

1271 audio files: 1172 mp3, 81 flac, 18 ogg.

| Tag                      | Files |
| ------------------------ | ----- |
| artist                   | 996   |
| title                    | 981   |
| MusicBrainz artist ID    | 403   |
| BPM                      | 89    |
| ISRC                     | 49    |
| MusicBrainz recording ID | 18    |

So matching relies on **artist + title**, with the file name as a fallback.
The recording ID is only a bonus.

### alphaTab 1.9.0

- `PlayerMode.EnabledExternalMedia`: we own an `<audio>` element and give
  alphaTab a handler (`seekTo`, `play`, `pause`, `playbackRate`,
  `masterVolume`, duration), then call `output.updatePosition(ms)`. The file
  streams with `Range`; nothing is loaded whole.
- `score.applyFlatSyncPoints([{ barIndex, barOccurence, barPosition,
  millisecondOffset }])` then `api.updateSyncPoints()` changes the sync
  without reloading the score.
- **Between two sync points alphaTab interpolates linearly in score time and
  ignores tempo changes in between.** A sparse map therefore drifts around a
  tempo change. We give alphaTab a dense list (every played bar and every
  tempo change) computed from the few stored anchors.
- After the last point it stretches to the end of the audio, so the list must
  end with a point at the end of the score.

## Sync model

Stored: a few **anchors** and, for a single anchor, a tempo factor.

```text
anchor = (bar_index, bar_occurrence, bar_position 0..1, audio_ms)
```

- One anchor: offset + tempo factor (factor 1.0 = the score's tempo).
- Two or more: between anchors, score time (tempo changes included) is
  scaled to fit; before the first and after the last, the nearest segment's
  factor applies.
- Anchors increase in both score time and audio time.
- `audio_ms` may be negative for the first anchor: the recording lacks the
  start of the tab.

A pure TypeScript function (`audioSync.ts`, vitest) expands anchors into flat
sync points from the played order and tempo map.

**Limit**: the map follows the score's played order. A recording with more
material (an extra solo) makes the cursor crawl across it; a repeat played
fewer times than written cannot be skipped.

## Phases

### 0. Spike (throwaway, decides the rest)

On `demo` scores and copies of a few real files, in Firefox and Chromium:

- switching synth → external media → synth on an open score (the player is
  destroyed and recreated: SoundFont reload, mixer, loop, speed);
- an audio intro before bar 1, and a negative first anchor;
- seek accuracy in VBR mp3 (browsers estimate the position; if the error is
  over ~100 ms, serve a seek-exact alternative or warn);
- loop range, speed (pitch kept), count-in and metronome in this mode;
- whether `decodeAudioData` and `<audio>` agree on time zero for mp3
  (encoder delay).

### 1. Audio index

- `--audio-root <dir>` (repeatable), separate from the score `--root`.
- Scan with `lofty` (tags, duration; check its license with `cargo deny`) into
  a table of the rebuildable index database: path, size, mtime, duration,
  artist, title, album, recording and artist MBIDs, normalized artist/title
  keys. Unchanged size + mtime are skipped.
- Started by hand like the score index; `--watch` keeps it up to date.
- API: `POST /api/audio/index`, progress, `GET /api/audio/search?q=`.
- Tests build tiny tagged files in a temp dir; never the real music folders.

### 2. Link and play

- `GET /api/audio/candidates?path=<score>`: recording MBID, then song match,
  then artist + title keys, then file name. Shows duration next to the score's
  length so studio, live and remaster can be told apart.
- `library.db` migration: `audio_links (score_path, audio_path, is_default,
  tempo_factor, anchors, bar_count, size, duration_ms, …)`. A score may have
  several recordings, one of them the default.
- Follow moves: the score side in `follow_file`; the audio side by size +
  duration (+ artist/title) when the path is gone. A missing file is shown
  with Remove / Find, as favorites do.
- `GET /api/audio/file/{id}` with `Range`, streamed from disk. Only indexed ids
  whose resolved path is still under an audio root.
- UI: a **Synth / Recording** source switch in the transport bar, with a picker
  (candidates + free search). The mixer shows the backing-track notice.

### 3. Offset and tempo sync

- `audioSync.ts` expansion, `applyFlatSyncPoints`.
- Controls: **Set bar 1 here** (while the audio plays), offset nudge ±10 /
  ±100 ms, tempo factor, or a second point ("this bar is here") which computes
  the factor. Saved per link.
- Own click on beats follows the recording, to check the sync by ear.
- Warn when the score's bar count differs from the saved one.

### 4. Tap editor

- Bottom-panel tab: waveform, one marker per played bar.
- Tap a key on each downbeat while it plays (every bar or every N bars); drag
  markers to fix; delete one to let it interpolate; undo; zoom; loop a bar.
- Waveform peaks from `decodeAudioData` in the browser: no new Rust
  dependency (`symphonia` is MPL-2.0 and would need a `deny.toml` exception).
  A 5 minute song takes about 100 MB while decoding.
- New shortcuts go in Settings › Keyboard.

### Later

- Write a GP8 file with the audio and its `SyncPoint`s.
- Automatic alignment that only _suggests_ anchors for the editor.
- Recording and synth heard together.

Each phase ends with tests, `just coverage-check` above 85 %, `cargo fmt`,
`cargo clippy -- -D warnings`, `cargo deny`, the frontend tests, en + fr
strings and a check in a real browser.

## To decide

Proposed answers, to confirm before phase 1:

| Question                              | Proposed                                                                                      |
| ------------------------------------- | --------------------------------------------------------------------------------------------- |
| How are audio folders configured?     | `--audio-root` and a Nix module option. A list in Settings is friendlier for the desktop app. |
| Transposed view while on recording?   | Allow it, with a notice that the recording is not transposed.                                 |
| Recording chosen on reopening a score | The default link, but start on Synth until Recording is picked once for that score.           |

The desktop app serves requests through the same router in memory
(`gio://`), so a large FLAC range is buffered per request: check it in phase 2.
