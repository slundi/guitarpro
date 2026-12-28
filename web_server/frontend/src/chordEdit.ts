// Chord symbols written into the score file itself (Roadmap-web 22.6): a
// track's removed (22.6a), the detected ones saved in their place (22.6b),
// chords set or removed by hand on beats (22.6c), waiting in the tab until
// "Save chords (n)". The request and outcome of `/api/score/{id}/chords`,
// the names the editor takes (the server reads them the same way), the
// pending hand edits, what the confirmation says. Pure.

import { extensionOf } from "./lyricsEdit";

/** What follows the root in a name ("" for major); the server's list. */
export const CHORD_EDIT_SUFFIXES: readonly string[] = [
  "",
  "m",
  "5",
  "7",
  "maj7",
  "m7",
  "m(maj7)",
  "6",
  "m6",
  "sus2",
  "sus4",
  "7sus2",
  "7sus4",
  "dim",
  "dim7",
  "m7b5",
  "aug",
  "aug(maj7)",
  "add9",
  "madd9",
  "9",
  "maj9",
  "m9",
  "11",
  "13",
];

const SHARP_NAMES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const FLAT_NAMES = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];
const NATURALS: Record<string, number> = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 };

/** A note name read: its pitch class, and whether it's flat. */
function parseNote(text: string): { pitch: number; flat: boolean } | null {
  const natural = NATURALS[text.charAt(0).toUpperCase()];
  if (natural === undefined) return null;
  switch (text.slice(1)) {
    case "":
      return { pitch: natural, flat: false };
    case "#":
      return { pitch: (natural + 1) % 12, flat: false };
    case "b":
      return { pitch: (natural + 11) % 12, flat: true };
    default:
      return null;
  }
}

/** A chord name read, written back the way the file will have it. */
export interface ParsedChord {
  root: number;
  suffix: string;
  bass: number | null;
  /** "Dm/A". */
  name: string;
}

/** Reads "root suffix [/bass]" as the server does: a root A–G with `#` or
 * `b`, one of `CHORD_EDIT_SUFFIXES`, a bass after `/`; `null` otherwise. */
export function parseChordName(text: string): ParsedChord | null {
  const trimmed = text.trim();
  // eslint-disable-next-line no-control-regex
  if (!trimmed || /[^\x00-\x7f]/.test(trimmed)) return null;
  const slash = trimmed.indexOf("/");
  const head = slash === -1 ? trimmed : trimmed.slice(0, slash);
  const bassText = slash === -1 ? null : trimmed.slice(slash + 1);
  const rootLength = head.length > 1 && (head[1] === "#" || head[1] === "b") ? 2 : 1;
  const root = parseNote(head.slice(0, rootLength));
  const suffix = head.slice(rootLength);
  if (!root || !CHORD_EDIT_SUFFIXES.includes(suffix)) return null;
  const bassNote = bassText === null ? null : parseNote(bassText);
  if (bassText !== null && !bassNote) return null;
  const flats = root.flat || (bassNote?.flat ?? false);
  const names = flats ? FLAT_NAMES : SHARP_NAMES;
  const bass = bassNote && bassNote.pitch !== root.pitch ? bassNote.pitch : null;
  return { root: root.pitch, suffix, bass, name: `${names[root.pitch]}${suffix}${bass === null ? "" : `/${names[bass]}`}` };
}

/** Frets from the highest string (−1 not played) and the diagram's top
 * fret (1: the nut), as alphaTab draws them. */
export interface NewDiagram {
  frets: number[];
  first_fret: number;
}

export interface NewChord {
  name: string;
  diagram?: NewDiagram;
}

/** A beat of a track: bar and voice (0-based), start in the bar (ticks). */
export interface ChordBeat {
  track: number;
  bar: number;
  voice: number;
  onset: number;
}

/** A beat's chord set, or removed (`null`). */
export interface ChordChange extends ChordBeat {
  chord: NewChord | null;
}

export interface ChordsRequest {
  /** Tracks whose chords all go first. */
  clear: number[];
  changes: ChordChange[];
}

/** What a chords edit does to one track. */
export interface TrackChords {
  track: number;
  name: string;
  set: number;
  diagrams: number;
  replaced: number;
  removed: number;
}

export interface ChordsEdited {
  tracks: TrackChords[];
}

/** Whether a file of this name may get chords written into it: not a
 * MuseScore file (our writer writes no chord symbols), nor an ABC one. */
export function canWriteChords(fileName: string | null): boolean {
  const ext = extensionOf(fileName);
  return ext !== "" && ext !== "mscz" && ext !== "abc";
}

export function beatKey(beat: ChordBeat): string {
  return `${beat.track}:${beat.bar}:${beat.voice}:${beat.onset}`;
}

/** Hand edits waiting in a tab, one per beat. */
export class PendingChords {
  private readonly byBeat = new Map<string, ChordChange>();

  get count(): number {
    return this.byBeat.size;
  }

  /** Set or remove `change`'s beat's chord; `chord: null` on a beat with
   * no chord in the file (`hadChord` false) just drops the waiting edit. */
  put(change: ChordChange, hadChord: boolean): void {
    const key = beatKey(change);
    if (change.chord === null && !hadChord) this.byBeat.delete(key);
    else this.byBeat.set(key, change);
  }

  /** Forget the waiting edit of a beat (back to the file's chord). */
  revert(beat: ChordBeat): void {
    this.byBeat.delete(beatKey(beat));
  }

  get(beat: ChordBeat): ChordChange | undefined {
    return this.byBeat.get(beatKey(beat));
  }

  changes(): ChordChange[] {
    return [...this.byBeat.values()].sort((left, right) =>
      left.track - right.track || left.bar - right.bar || left.voice - right.voice || left.onset - right.onset
    );
  }

  /** Forget the waiting edits of `track`, or all. */
  clear(track?: number): void {
    if (track === undefined) {
      this.byBeat.clear();
      return;
    }
    for (const [key, change] of this.byBeat) if (change.track === track) this.byBeat.delete(key);
  }
}

/** What the confirmation says about one track. */
export type ChordNotePart =
  | { kind: "set"; count: number; diagrams: number }
  | { kind: "replaced"; count: number }
  | { kind: "removed"; count: number };

export function chordNoteParts(track: TrackChords): ChordNotePart[] {
  const parts: ChordNotePart[] = [];
  if (track.set > 0) parts.push({ kind: "set", count: track.set, diagrams: track.diagrams });
  if (track.replaced > 0) parts.push({ kind: "replaced", count: track.replaced });
  if (track.removed > 0) parts.push({ kind: "removed", count: track.removed });
  return parts;
}
