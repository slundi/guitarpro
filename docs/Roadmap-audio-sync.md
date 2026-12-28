# Audio sync — Roadmap

Goal: link a score to an audio file of the same song in the user's music
folders, and play the recording with the cursor following the score.

Status (2026-12-28): phases 0 (spike), 1 (audio index), 2 (link and play),
3 (offset and tempo sync) and 4 (tap editor) done. Idea
and costs: [`Ideas.md`](Ideas.md#audio-sync-play-a-recording-along-the-score).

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
- Between two sync points alphaTab interpolates linearly in score **time**,
  which already includes tempo changes: a sparse map does not drift.
- With a single point it plays at the score's tempo afterwards. A tempo
  factor needs a second point, so always give it one at the end of the score.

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

A pure TypeScript function (`audioSync.ts`, vitest) turns anchors into flat
sync points (the anchors, plus the end of the score).

**Limit**: the map follows the score's played order. A recording with more
material (an extra solo) makes the cursor crawl across it; a repeat played
fewer times than written cannot be skipped.

## Phases

### 0. Spike ✅

Firefox (headless) and Chromium (Electron 45, headless), alphaTab 1.9.0,
muted. Real files copied to `/tmp`, plus generated headerless VBR noise. Seek
error = what is really heard after a seek (found by cross-correlation with an
ffmpeg decode) minus the time asked for.

| File                                     | Firefox      | Chromium    |
| ---------------------------------------- | ------------ | ----------- |
| mp3 CBR                                  | ≤ 26 ms      | ≤ 57 ms     |
| mp3 VBR with Xing header                 | up to 1.8 s  | up to 1.1 s |
| mp3 VBR without header (real files)      | up to 4.8 s  | up to 8.1 s |
| mp3 VBR without header (worst case)      | up to 11.3 s | up to 6.1 s |
| **same VBR frames in MP4, no re-encode** | ≤ 48 ms      | ≤ 52 ms     |
| flac                                     | 0 ms         | 0 ms        |
| ogg                                      | 0 ms         | ≤ 21 ms     |

- **VBR mp3 cannot be served as is**, Xing header or not. 78 of the 1172
  library mp3 are VBR (the index counts every frame).
- Loading the whole file as a Blob changes nothing.
- A headerless VBR file also reports a wrong duration (up to 350 s too long on
  a 238 s song): use the server's duration.
- `decodeAudioData` and ffmpeg agree on time zero for every file (0 ms), so
  waveform markers and playback share a time base. (One 4-channel ogg needed a
  second window: its downmix differs from ffmpeg's.)

alphaTab, driven by a fake media handler (positions fed by hand):

| Check                                 | Result                                                        |
| ------------------------------------- | ------------------------------------------------------------- |
| Synth → external media → synth        | works, ~100 ms each way, no SoundFont reload                  |
| Kept across the switch                | speed, loop flag, master / metronome / count-in volumes       |
| Lost across the switch                | playback range; from the code, track mute / solo / volume too |
| Intro before bar 1 (first anchor > 0) | correct; negative ticks during the intro                      |
| Negative first anchor                 | correct                                                       |
| Second pass of a repeat               | correct (`barOccurence`)                                      |
| Loop range                            | correct: seeks back to the start of the range                 |
| Speed                                 | `playbackRate` set; `<audio>` keeps the pitch by default      |
| Past the end of the score             | stops and rewinds                                             |
| Metronome                             | **silent**: the backing-track synthesizer drops the clicks    |
| Count-in                              | **freezes the tab** on the first position update              |

**Existing bug**: the count-in freeze also happens in alphaTab's backing-track
mode, which the app uses for GP8 files with embedded audio, and nothing in the
app turns count-in off for them. The metronome toggle does nothing there
either. Reproduced with alphaTab alone, not in the app.

Not checked: Safari, WebKitGTK (Linux desktop app), a real `<audio>` element
driving alphaTab's external media mode end to end, our own MP4 wrapper (ffmpeg's
was measured).

### 1. Audio index ✅

- `--audio-root <dir>` (repeatable), separate from the score `--root`.
- Scan with `lofty` (tags, duration; check its license with `cargo deny`) into
  a table of the rebuildable index database: path, size, mtime, duration,
  artist, title, album, recording and artist MBIDs, normalized artist/title
  keys. Unchanged size + mtime are skipped.
- Flag VBR mp3 (frame bitrates differ).
- Started by hand like the score index; `--watch` keeps it up to date.
- API: `POST /api/audio/index`, progress, `GET /api/audio/search?q=`.
- Tests build tiny tagged files in a temp dir; never the real music folders.

On the real folders: 1271 files, none unreadable, first run 7.5 s, next one
25 ms. 987 have an artist, 983 a title, 37 a recording ID and 37 an artist ID
(366 more carry an empty artist ID tag).

As built: the duration and the VBR flag of an mp3 come from counting its
frames (`service/audio/mp3.rs`, to be reused by the MP4 wrapper). A missing
audio folder is only warned about and keeps its indexed files (unplugged
drive). `lofty` needs a `deny.toml` ignore for `paste` (unmaintained).

### 2. Link and play ✅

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
- VBR mp3 is served wrapped in MP4: a header built in memory (with the encoder
  delay as an edit list) in front of the untouched frames. No re-encoding,
  nothing written to disk, `Range` still works.
- On the recording: count-in off in alphaTab, playback range and mixer
  reapplied after each source switch.
- UI: a **Synth / Recording** source switch in the transport bar, with a picker
  (candidates + free search). The mixer shows the backing-track notice.

Done as above, with these additions:

- The recording gets two sync points of its own, the score's start and end:
  without them alphaTab's cursor ignores the playback speed.
- Checked in Firefox and Chromium with a chirp (its pitch tells the true
  position): seeks in a wrapped VBR mp3 land within 3 ms, the same file
  unwrapped is off by up to 1.3 s.
- Known limit: after a seek in a wrapped VBR mp3 about 0.15–0.2 s is silent
  (the decoder has no bit reservoir yet). ffmpeg's MP4 of the same file does
  the same. A loop's first note can be clipped.
- Not checked: the desktop app (media over `gio://`, a large FLAC range
  buffered in memory), and a GP8 with embedded audio (count-in and metronome
  are off for it too).

### 3. Offset and tempo sync ✅

- `audioSync.ts` expansion, `applyFlatSyncPoints`.
- Controls: **Set bar 1 here** (while the audio plays), offset nudge ±10 /
  ±100 ms, tempo factor, or a second point ("this bar is here") which computes
  the factor. Saved per link.
- Our own metronome click and count-in (Web Audio), since alphaTab's are
  silent or broken here; the click follows the recording, to check the sync by
  ear.
- Warn when the score's bar count differs from the saved one.

Done as above, with these additions:

- A **⇆ Sync** panel that stays open while the recording plays, with a slider
  over the audio file: once bar 1 is set later in the file, Stop goes there, so
  the slider is how to reach what comes before.
- "This bar is here" takes a bar number (and a pass, for repeats). One point
  moves the score; two or more also set its tempo.
- The map is saved with the link (`PUT /api/audio/links/sync`) as it changes.
- The cursor waits at bar 1 during an intro.
- Checked in Firefox (muted): count-in and clicks fall on the beat at 100 % and
  50 %, as scheduled. What the two outputs' latencies add on a real device
  was not measured.

### 4. Tap editor ✅

- Bottom-panel tab: waveform, one marker per played bar.
- Tap a key on each downbeat while it plays (every bar or every N bars); drag
  markers to fix; delete one to let it interpolate; undo; zoom; loop a bar.
- Waveform peaks from `decodeAudioData` in the browser: no new Rust
  dependency (`symphonia` is MPL-2.0 and would need a `deny.toml` exception).
  A 5 minute song takes about 100 MB while decoding.
- New shortcuts go in Settings › Keyboard.

Done as above, with these choices:

- Opened from the **⇆ Sync** panel, a tab of the bottom panel while a
  recording plays.
- A tap places the **next bar**: bar 1 at first, then every N **played** bars
  further (a repeat's bars count), or the marker clicked. A tap drops the later
  points it overtakes, and is refused before an earlier one.
- Keys: B tap, Ctrl+Z undo, Delete / Backspace remove, O loop the bar; they
  work while the editor shows.
- The waveform is decoded at 8 kHz, so a long song takes tens of megabytes.
- Pausing in a repeat's second pass no longer sends the recording back to the
  first (it still does with the synthesizer).
- Checked in Firefox: taps within about 40 ms of the sound they followed
  (scripted, no human reaction time).

### Later

- Write a GP8 file with the audio and its `SyncPoint`s.
- Automatic alignment that only _suggests_ anchors for the editor.
- Recording and synth heard together.

Each phase ends with tests, `just coverage-check` above 85 %, `cargo fmt`,
`cargo clippy -- -D warnings`, `cargo deny`, the frontend tests, en + fr
strings and a check in a real browser.

## To decide

Phase 2 went with the proposed answers:

| Question                              | Proposed                                                                            |
| ------------------------------------- | ----------------------------------------------------------------------------------- |
| Transposed view while on recording?   | Allow it, with a notice that the recording is not transposed.                       |
| Recording chosen on reopening a score | The default link, but start on Synth until Recording is picked once for that score. |

The desktop app serves requests through the same router in memory
(`gio://`), so a large FLAC range is buffered per request: check it in phase 2.
