# Ideas

Ideas not planned yet. Each one says what it is for, how it could work
and what it would cost, so it can be moved to a roadmap later.

## Score moodbar

**Done** (energy and register over the song as played): `score_tool timeline
[--mood]`, the web viewer's versions rows and Timeline tab
(`guitarpro/src/analysis/mood.rs`). Left out: the major / minor tint, and
tuning the signal weights and colours on many real songs.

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

**Planned**: [`Roadmap-audio-sync.md`](Roadmap-audio-sync.md) (scope A, B, C,
D1, D2), which settles "Before deciding" below.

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

## Play along: accuracy and missed notes

Play a track along with the score and the app tells you how you did:
notes hit, missed, wrong, early or late. It works for the whole song or
for the loop, each pass of the loop being one take.

Two kinds of input feed the same matching and results:

- **MIDI** (piano, keyboard): the notes played are known exactly.
- **Audio** (guitar, bass, voice): a microphone or an audio interface;
  the notes played have to be heard in the sound, see
  [Audio input](#audio-input-guitar-bass-voice).

### Already there

- **The expected notes**: `buildHighway()` (`highway.ts`, game mode)
  gives every note of a track in playback order, with repeats unrolled,
  ties merged, start/end in score ms, pitch and written bar number. That
  is the reference list to compare against.
- **The clock**: `PlaybackClock` + `clockTime()` turn `performance.now()`
  into score time, speed included. Web MIDI events carry a
  `performance.now()` timestamp too, so a key press maps straight to a
  score time.
- **Loop range, speed, count-in, metronome** (`practice.ts`) and
  **mute / solo** (mixer): mute the track you play, slow down, loop a
  passage.
- **Piano instrument panel and game mode falling bars**: places to show
  the pressed keys and live hit / miss feedback.

### How it could work (MIDI)

1. **Input**: Web MIDI (`navigator.requestMIDIAccess()`), a device
   picker, note-on / note-off with their timestamps. Sustain pedal and
   other CCs ignored for scoring.
2. **Matching**: each key press is paired with the nearest unmatched
   expected note of the same pitch inside a time window (for example
   ±80 ms "good", ±160 ms "ok", in real ms so slow practice is not
   judged more loosely). Leftovers on the score side are **missed**,
   leftovers on the played side are **wrong / extra** notes.
3. **Latency**: the synth output is late (audio buffer), so players
   tend to play late by a fixed amount. Show the median offset and keep
   a calibration value (a setting, or "use the offset of the last
   take").
4. **Results**:
   - summary: accuracy %, hit / missed / wrong counts, mean timing and
     the early / late tendency;
   - per bar: a red→green strip on the score bar or the timeline, click
     to loop the worst bar;
   - per note: missed notes coloured on the score (alphaTab note
     styles); wrong notes cannot be drawn there, list them per bar;
   - loop: one line per pass (pass 1 72 %, pass 2 85 %…), works with
     the speed trainer.
5. **Live feedback** (optional): pressed keys on the piano panel in
   another colour, hit / miss flash on the game mode bars.

### Points to watch

| Point                       | Notes                                                                                                                                                                                                                                        |
| --------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Browser support             | Chrome / Edge: yes (permission prompt, secure context: `localhost` is fine, `http://<LAN IP>` is not). Firefox: yes since 108 but gated by a site-permission add-on prompt, to check on localhost. Safari: no.                               |
| Desktop app (Tauri)         | WebView2 (Windows) has Web MIDI; WebKitGTK (Linux) and WKWebView (macOS) do not. There, read MIDI in Rust with `midir` (MIT) and send events over a Tauri Channel with a timestamp. `midir` needs ALSA on Linux (Debian depends, Nix input). |
| Two hands                   | Piano tracks often have two staves. `HighwayNote` has no staff yet: add it to allow "right hand only" / "left hand only" takes.                                                                                                              |
| Chords and arpeggiated hits | Each note scored on its own; a chord counts as hit when all its notes are, with a small spread allowed.                                                                                                                                      |
| Grace notes, trills, dead   | Grace notes lenient (no timing penalty), trills / tremolo: only the written note expected, dead notes skipped.                                                                                                                               |
| Transpose                   | Check that `note.realValue` follows the view transpose; else add the offset.                                                                                                                                                                 |
| Seek during a take          | Either restart the take or score only the range actually played.                                                                                                                                                                             |
| Note length                 | Note-off vs written end (legato, held notes) is possible but noisy (pedal); a later option.                                                                                                                                                  |

### Audio input: guitar, bass, voice

The matching above only needs a list of **played events** (pitch, time,
confidence). MIDI gives them exactly; from audio they are estimated. So
the matcher and the results view are shared, only the event source
changes.

**Capture**: `getUserMedia` with `echoCancellation`, `noiseSuppression`
and `autoGainControl` off (they damage music), analysed in an
`AudioWorklet`. An audio interface (direct input) is best; a microphone
works for voice and acoustic guitar.

**Three levels, from easy to hard:**

| Level                                                   | How                                                                                                                                                                                                                                                                                                                       | Reliability                                                                         |
| ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| 1. One note at a time (voice, riffs, solos, bass lines) | Pitch tracking (YIN or McLeod) + onset detection (spectral flux). Rust `pitch-detection` (MIT/Apache) compiled to WASM, or a JS port.                                                                                                                                                                                     | Good.                                                                               |
| 2. Chords (strummed, arpeggios left ringing)            | Free transcription of chords is unreliable, but here the expected notes are known: at each expected onset, look for each expected pitch's harmonics in a spectrum (constant-Q) just after the attack and compare with the neighbouring semitones. A score-informed check: "was this note heard?", not "what was played?". | Good for "missing note", rough for "which wrong note": extra notes shown as unsure. |
| 3. Techniques                                           | Bends: pitch curve vs bend points. Slides, vibrato: pitch curve. Hammer-on / pull-off: no pick attack, use the pitch change. Harmonics: pitch an octave or more up. Palm mute, dead notes: onset only.                                                                                                                    | Medium; bends and slides are the useful ones.                                       |

**Voice**:

- one note at a time (level 1), judged in cents: within ±50 cents is
  the right note, the cents off are shown; the median pitch of each note
  ignores vibrato and scoops;
- octave-tolerant by default (singing a part an octave lower or higher);
- a live pitch line drawn over the expected notes helps more than a
  score at the end;
- **lyrics are not checked** (decided): the goal is to help the singer
  hit the right notes, the singer knows the words. Checking them would
  need speech recognition: Chrome's Web Speech API sends the audio to a
  server, offline models (Whisper, Vosk) are heavy and weak on singing.
  The lyrics stay shown as they are today.

**Points to watch (audio):**

| Point                    | Notes                                                                                                                                                                                                                                     |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Playback leaking in      | Guitar and bass use a line input (decided): no leak. Voice uses a microphone: the vocal track is muted during a take, and the other tracks can still leak from speakers and pull the pitch tracker; headphones recommended, not required. |
| Tuning                   | Tabs are often at concert pitch while the player is tuned down, or with a capo. Detect a global offset (semitones + cents) at the start, or check with a tuner first.                                                                     |
| Latency                  | Input latency (interface buffer + browser) adds to the output latency. One calibration: play on the clicks of a short test, keep the median offset.                                                                                       |
| Bass                     | Low E is 41 Hz: a reliable pitch needs 50–100 ms of signal, so timing is coarser; use the harmonics.                                                                                                                                      |
| Distortion               | Harmonics and intermodulation blur chords (level 2). A guitar plugged straight into the interface gives a clean signal; with a pedal or amp sim before the input, use its DI / clean out, else be more lenient.                           |
| Desktop app (Tauri)      | `getUserMedia` in WebKitGTK has to be allowed by the app (permission handler), to check. Else capture in Rust with `cpal` (Apache-2.0) and analyse there, sending only events over a Channel, not the sound.                              |
| Where the analysis lives | Rust compiled to WASM (preferred): runs in the browser `AudioWorklet` and natively in Tauri with the same code, fast enough for chords; adds a WASM build step to the frontend. JS is simpler to ship, slower for level 2.                |

**By-product**: a **tuner** uses the same pitch tracking and is a cheap
first step to test capture, latency and pitch accuracy on real
instruments.

### Cost

- Frontend only in the browser: `midiInput.ts` (Web MIDI wrapper),
  `accuracy.ts` (pure matching, vitest), a results view (bottom panel
  tab like the mixer, or a dialog after the take), a device setting.
  About the size of the mixer.
- Desktop on Linux / macOS: a `midir` command in Tauri. Small, plus
  packaging.
- History (optional): takes per file + track + bar range in user-data
  `library.db` (like licks), to see progress over days.
- Audio level 1 (one note at a time) + tuner + voice pitch line: medium,
  mostly the analysis and testing it on real recordings.
- Audio level 2 (chords): large; tuning the thresholds on real guitars
  (clean, distorted, acoustic) takes as long as the code.
- Audio level 3 (techniques): medium, on top of level 1.

### Order

1. MIDI: exact input, proves the matcher, the results view and the
   latency calibration.
2. Tuner, then audio level 1: voice and single-note lines.
3. Audio level 2, then level 3.

### Later

- **Wait mode**: playback stops at each note until the right keys are
  pressed (learning a passage before timing it).
- **Other MIDI instruments**: e-drums (GM percussion keys, per piece
  accuracy), MIDI guitar pickups (one channel per string: string and
  fret could be checked too).

### Decided (2026-12-18)

- **Input**: the user chooses the instrument they play (MIDI keyboard,
  guitar / bass on a **line input**, voice with a **microphone**),
  independent of the track.
- **Any track can be played**: piano, guitar, vocal line, whatever has
  pitched notes; the chosen input decides how notes are heard.
- **Allowed octave shift is a setting**, mainly for a singer's range and
  a keyboard smaller than the part (a 49- or 61-key keyboard).
- **Difficulty levels** (timing windows, octave and pitch tolerance), so
  that children can learn with it later; the easiest level can lean on
  the wait mode (see Later).
- **Voice setup**: warn, do not block. Recommend a microphone through an
  audio interface (its mic input with preamp: a microphone straight into
  a line input is too quiet) and headphones, so the backing does not
  reach the microphone.
- **Analysis**: **Rust compiled to WASM** is the preferred candidate, to
  be confirmed (a prototype of audio level 1 + 2 would settle it).
- **Packaging**: the WASM build has to work in the **Debian** package
  (cargo-deb, frontend embedded) and the **Nix** package
  (`nix/package.nix`).
- **Chords are in scope** (audio level 2).
- **Lyrics words are not checked**: voice is scored on pitch and timing
  only.

### Before deciding

- **Results UI**: to be designed (summary, per bar, per note, loop
  passes; panel tab, dialog after the take, or both; history kept or
  not).
- **Octave setting details**: a number of octaves allowed per note, or
  one shift for the whole take (a singer singing the whole part an
  octave lower); notes outside the keyboard folded into its range or
  skipped.
- **Levels**: how many, and what each one changes (timing windows,
  octave, cents for voice, wrong notes counted or not).
- **MIDI in the Linux / macOS desktop app** (`midir` in Tauri): to be
  decided.
- **WASM**: confirm after a prototype; the build step in the frontend
  (`wasm-pack` or `wasm-bindgen-cli`), the `wasm32-unknown-unknown`
  target and a pinned `wasm-bindgen` version in Nix and in the Debian
  build.
