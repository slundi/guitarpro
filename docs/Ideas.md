# Ideas

Ideas not planned yet. Each one says what it is for, how it could work
and what it would cost, so it can be moved to a roadmap later.

## Score moodbar

A thin coloured strip showing a song's shape over time: where it is calm
or intense, dark or bright. It is like the audio moodbar of Amarok or
Clementine, but computed from the score: there is no audio to analyse.

### Where it helps

- **The versions of one song** (rows under an opened song line in
  Search): that is where the files have the same name and you have to
  choose. The strip shows which version is complete and which stops
  after the first verse, which one has the solo, and which one has long
  empty parts (one instrument transcribed only).
- Not on every search row: rows already carry the cover, the track icons
  and the format tag, and a flat list is picked by name, not by shape.

A cheaper first step answers most of "is this version complete?": show
each version's bar count and length (`measure_count`, tempo).

### Energy: brightness of each slice

The share of tracks playing goes with energy (the build into a chorus),
but on its own it is fooled: a ballad with a string section has many
tracks, a distorted solo over bass and drums has three, and many tabs
transcribe only the guitar. Mix several signals per slice instead:

| Signal                                   | Why                                  |
| ---------------------------------------- | ------------------------------------ |
| Share of tracks playing                  | Builds and breakdowns                |
| Notes per second                         | Riffs and fast parts vs held chords  |
| Drum hits per second, crash, open hi-hat | Drums often carry the energy best    |
| Dynamics (pp…ff, accents)                | Direct, when written (often default) |
| Distorted programs (GM 30/31), palm mute | Heavy vs clean                       |
| Tempo                                    | Tempo changes inside the song        |

**Normalise within the song**: the strip shows where the song is more
intense than its own average, not how it compares to other songs. That
shows the structure (intro, verse, chorus, solo, outro) and stays right
even when the absolute values are off.

### Ambiance: hue of each slice

The register of the notes (weighted mean pitch of the slice) gives a
dark/bright scale:

- low (bass, low riffs): dark, heavy: deep blue / violet;
- mid: neutral: green;
- high (lead lines, high strings, bells): bright, light: yellow / orange.

Register does not tell happy from sad: a high melody can be sad, a low
riff joyful. In the usual mood model (energy × valence), energy is
estimated well from a score; valence only roughly, from major/minor,
tempo and register.

Major or minor can be estimated per file from its pitch histogram with
key profiles (Krumhansl–Schmuckler). The index already stores a 128-note
histogram per file (`fingerprints.note_hist`), so this needs no
re-index. It is per file, so it would only tint the whole strip (warmer
for major, cooler for minor), not change along it.

It is a light/dark cue, not an emotion detector: name it that way in the
UI.

### Cost

- Index: a new small per-file value, e.g. 48 slices × 2 bytes (energy,
  register), computed at index time. Schema bump and re-index.
- `tracks.melody_bars` is not enough: it holds the top note of each beat
  of pitched tracks only (no drums, no dynamics, no chord sizes).
- Display: cheap (a canvas or a row of spans per version row).

### Before deciding

Prototype the per-slice calculation on the files in `test/` and look at
real strips: check the structure is readable and the colours mean
something.

## Audio sync: play a recording along the score

Link a score to an audio file of the same song in the user's music
library, and play the recording with the cursor following the score
(bars light up as the band plays them).

### Already there

- **GP8 backing tracks play**: `gpx.rs` reads the embedded MP3 under
  `Content/Assets/`, `gpif_import.rs` parses `SyncPoint` automations
  (bar, repeat occurrence, tempo, frame offset), `scores.rs` serves the
  audio, and the frontend lets alphaTab play it with the cursor
  following; transport and mixer already have a backing-track mode. So
  sync-point-driven playback works; only sync points for audio that is
  not embedded in the score are missing.
- **MusicBrainz matching** (all 6 phases): `file_match` holds artist,
  album and song MBIDs per score, with sure matches and a review /
  correction UI.
- **Library tooling**: index, `--watch` watcher, data that follows moved
  files, user-data `library.db`.
- **Repeat expansion / played order** and the **Rust MIDI export**: both
  needed by an automatic aligner.

### What is new, by size

| Piece                                       | Size              | Notes                                                                                                                                                                                                                                                       |
| ------------------------------------------- | ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Audio library index                      | Medium            | Scan mp3/flac/ogg/m4a, read tags (`lofty`, MIT/Apache). Files tagged with Picard carry MusicBrainz recording/artist IDs, so matching is often exact; else the artist+title keys or the MB crawler. A new table plus a watcher hook, about the size of 10.3. |
| B. Score ↔ audio linking                    | Small–medium      | Candidates from matching song/recording MBIDs, else artist+title. One song often has several recordings (studio, live, remaster): the user needs a picker. A `(score, audio, sync map)` row in `library.db` follows moved files the way tags do.            |
| C. Playback of a linked file                | Small             | Give alphaTab the audio as a backing track with sync points, or use its external-media mode with an `<audio>` element so large FLACs stream. Serve the file with HTTP Range.                                                                                |
| D1. Manual sync: offset + tempo factor      | Small             | One sync point. Good enough for studio takes recorded to a click; drifts on human-tempo or live recordings.                                                                                                                                                 |
| D2. Tap / marker sync editor                | Medium            | Tap the bar downbeats while it plays, then fix them by dragging markers on a waveform. Needs peak data for the waveform, so decoding in Rust (`symphonia`, MPL-2.0: needs a `deny.toml` exception). The main UI work.                                       |
| D3. Automatic alignment                     | Large / uncertain | Decode the audio, compute chroma features, build matching features from the score's notes, run banded DTW (dynamic time warping) to line the two up.                                                                                                        |
| E. Write a GP8 file with audio + SyncPoints | Medium            | The GPIF writer emits neither SyncPoints nor `Content/Assets` yet. Optional.                                                                                                                                                                                |

### Why automatic alignment (D3) is the hard part

- **Tabs often do not match the recording**: missing intro, repeats
  played differently, a solo the tab leaves out, a different ending.
  Plain DTW assumes the same structure, so it needs subsequence or
  partial alignment.
- **Tuning and key**: tabs are often written at concert pitch when the
  band tuned down a half-step, so every alignment has to try all 12
  pitch shifts.
- **Guitar timbre**: distorted guitars give muddy chroma features, and
  drum-only parts give nothing to align on.
- **Cost**: DTW memory grows with both lengths; long songs need a banded
  or multi-scale version.
- **Precision**: about 50–100 ms, fine for following bars, too loose for
  "the note lights up exactly on the pick attack".
- **Effort**: tuning it on real tabs from the library would take as long
  as building it.

### Recommendation

Build **A + B + C + D1 + D2** as one Part: roughly an MB phase plus a
mixer-sized UI, and it is reliable. Keep **D3** as a later optional step
that _suggests_ sync points the D2 editor then lets the user fix, so bad
automatic results stay harmless. E is a nice extra once D2 exists.

### Before deciding

- Which audio formats to index.
- Where sync maps live (user-data `library.db` vs the index).
- Whether a sync map links to an audio file or to a recording MBID (one
  map reused by every copy of that recording).
