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
