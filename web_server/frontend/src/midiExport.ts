// MIDI export (Part 18): the server writes the Standard MIDI File (the Rust
// writer in the `guitarpro` crate) from `POST /api/score/:id/extract` with
// `format: "mid"`. This module builds the request and names the file.
//
// Pure functions only — no DOM, no alphaTab — so they can be unit tested
// with vitest. `main.ts` runs the dialog and the download.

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
}

export interface MidiMix {
  track: number;
  volume: number;
  pan: number;
}

/** The request for `picked` (in the file's order), with the lyrics when
 * asked and some picked track sings, the tab's transposition, and the
 * mixer's levels of the picked tracks. */
export function midiRequest(
  picked: readonly number[],
  lyrics: boolean,
  transpose: number,
  singing: ReadonlySet<number>,
  mix: readonly MidiMix[] = [],
): MidiRequest {
  return {
    tracks: [...picked],
    format: "mid",
    lyrics: lyrics && picked.some((index) => singing.has(index)),
    transpose: Math.max(-12, Math.min(12, Math.trunc(transpose))),
    mix: mix.filter((entry) => picked.includes(entry.track)),
  };
}

/** The tracks with lyrics, as `/info` tells (`has_lyrics`). */
export function singingTracks(infos: readonly { index: number; has_lyrics: boolean | null }[]): Set<number> {
  return new Set(infos.filter((info) => info.has_lyrics === true).map((info) => info.index));
}

/** Characters no file name may hold (Windows' set, which covers the rest). */
const FORBIDDEN = /[\\/:*?"<>|\u0000-\u001f]/g;

function cleanName(text: string): string {
  return text.replace(FORBIDDEN, " ").replace(/\s+/g, " ").trim().replace(/^\.+|\.+$/g, "").trim();
}

/** `{title}.mid`, or `{title} - {track}.mid` for one track; "score" when
 * the title is empty. */
export function midiFileName(title: string, trackNames: readonly string[]): string {
  const stem = cleanName(title) || "score";
  const track = trackNames.length === 1 ? cleanName(trackNames[0]) : "";
  return track ? `${stem} - ${track}.mid` : `${stem}.mid`;
}
