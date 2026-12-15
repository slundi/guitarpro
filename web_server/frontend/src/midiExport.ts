// MIDI export (Part 18): the server writes the Standard MIDI File (the Rust
// writer in the `guitarpro` crate) from `POST /api/score/:id/extract` with
// `format: "mid"`. This module builds the request and names the file.
//
// Pure functions only — no DOM, no alphaTab — so they can be unit tested
// with vitest. `main.ts` runs the dialog and the download.

import type { LyricsFrom } from "./lyrics";
import { trackFileName } from "./save";

/** What the dialog sends to `/extract`. */
export interface MidiRequest {
  /** Score track indexes, in the file's order. */
  tracks: number[];
  format: "mid";
  lyrics: boolean;
  /** The tab's transposition, in semitones (−12 to 12). */
  transpose: number;
  /** The mixer's volume and pan (0–127) of the tracks it changed. */
  mix: MidiMix[];
  /** Lyrics sung on other tracks than theirs, as shown (with `lyrics`). */
  lyrics_from: LyricsFrom[];
}

export interface MidiMix {
  track: number;
  volume: number;
  pan: number;
}

/** The request for `picked` (in the file's order), with the lyrics when
 * asked and some picked track sings (its own or, with `lyricsFrom`, as
 * shown), the tab's transposition, and the mixer's levels of the picked
 * tracks. */
export function midiRequest(
  picked: readonly number[],
  lyrics: boolean,
  transpose: number,
  singing: ReadonlySet<number>,
  mix: readonly MidiMix[] = [],
  lyricsFrom: readonly LyricsFrom[] = [],
): MidiRequest {
  const sung = singingTracks([], singing, lyricsFrom);
  const withLyrics = lyrics && picked.some((index) => sung.has(index));
  return {
    tracks: [...picked],
    format: "mid",
    lyrics: withLyrics,
    transpose: Math.max(-12, Math.min(12, Math.trunc(transpose))),
    mix: mix.filter((entry) => picked.includes(entry.track)),
    lyrics_from: withLyrics ? lyricsFrom.filter((pair) => picked.includes(pair.target)) : [],
  };
}

/** The tracks with lyrics, as `/info` tells (`has_lyrics`), plus `also`
 * and the targets of `lyricsFrom` whose source sings. */
export function singingTracks(
  infos: readonly { index: number; has_lyrics: boolean | null }[],
  also: ReadonlySet<number> = new Set(),
  lyricsFrom: readonly LyricsFrom[] = [],
): Set<number> {
  const own = new Set(infos.filter((info) => info.has_lyrics === true).map((info) => info.index));
  for (const index of also) own.add(index);
  const sung = new Set(own);
  for (const pair of lyricsFrom) {
    if (own.has(pair.source)) sung.add(pair.target);
  }
  return sung;
}

/** `{title}.mid`, or `{title} - {track}.mid` for one track; "score" when
 * the title is empty. */
export function midiFileName(title: string, trackNames: readonly string[]): string {
  return trackFileName(title, trackNames.length === 1 ? trackNames[0] : "", "mid");
}
