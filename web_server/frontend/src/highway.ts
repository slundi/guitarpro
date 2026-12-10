// Game mode data: every note of one track on a timeline in milliseconds, so
// notes can slide toward the fretboard / keyboard ahead of being played.
//
// Pure functions only — no DOM, no alphaTab runtime — so they can be unit
// tested with vitest. `game.ts` draws the result on a canvas.

import { beatOnset } from "./analysis";
import { QUARTER_TICKS } from "./transport";
import type { NoteLike } from "./instrument";

// ── Preferences ──────────────────────────────────────────────────────────────

/** What a note's color tells: nothing, its string, its pitch, its finger. */
export type NoteColoring = "off" | "string" | "pitch" | "finger";

export const PREF_GAME_COLORS = "gameNoteColors";
export const PREF_GAME_LOOKAHEAD = "gameLookahead";
export const DEFAULT_NOTE_COLORING: NoteColoring = "string";

/** Seconds of music shown ahead of the playback position. */
export const DEFAULT_LOOKAHEAD_S = 3;
export const MIN_LOOKAHEAD_S = 1;
export const MAX_LOOKAHEAD_S = 8;
export const LOOKAHEAD_STEP_S = 0.5;

const NOTE_COLORINGS: readonly NoteColoring[] = ["off", "string", "pitch", "finger"];

export function parseNoteColoring(raw: string | null | undefined): NoteColoring {
  return NOTE_COLORINGS.find((coloring) => coloring === raw) ?? DEFAULT_NOTE_COLORING;
}

export function parseLookahead(raw: string | null | undefined): number {
  const value = raw === null || raw === undefined || raw === "" ? NaN : Number(raw);
  if (!Number.isFinite(value)) return DEFAULT_LOOKAHEAD_S;
  return Math.min(MAX_LOOKAHEAD_S, Math.max(MIN_LOOKAHEAD_S, value));
}

/** "3 s", "2.5 s". */
export function formatLookahead(seconds: number): string {
  return `${seconds} s`;
}

// ── alphaTab shapes ──────────────────────────────────────────────────────────

export interface HighwayNoteLike extends NoteLike {
  isTieDestination: boolean;
}

export interface HighwayBeatLike {
  id: number;
  /** Ticks the beat plays for. */
  playbackDuration: number;
  /** Where it's written in its bar: ticks from the bar start, 960 per
   * quarter, grace beats taking none. */
  displayStart: number;
  /** 0 = not a grace beat. */
  graceType: number;
  notes: HighwayNoteLike[];
  chord: { name: string } | null;
  voice: { bar: { index: number; staff: { capo: number; track: { index: number } } } };
}

export interface BeatLookupLike {
  highlightedBeats: { beat: HighwayBeatLike; playbackStart: number }[];
  nextBeat: BeatLookupLike | null;
}

export interface MasterBarLookupLike {
  /** Playback tick the bar starts at (repeats unrolled). */
  start: number;
  tempoChanges: { tick: number; tempo: number }[];
  masterBar: { index: number };
  firstBeat: BeatLookupLike | null;
}

/** The parts of alphaTab's `MidiTickLookup` game mode reads. */
export interface HighwayCacheLike {
  masterBars: MasterBarLookupLike[];
}

// ── Tempo ────────────────────────────────────────────────────────────────────

/** From `tick` on, the music plays at `bpm`; `ms` is the time at `tick`. */
export interface TempoPoint {
  tick: number;
  ms: number;
  bpm: number;
}

const DEFAULT_BPM = 120;

/** Milliseconds `ticks` last at `bpm` (divided last: exact for whole ms). */
function ticksToMs(ticks: number, bpm: number): number {
  return (ticks * 60000) / ((bpm > 0 ? bpm : DEFAULT_BPM) * QUARTER_TICKS);
}

/** Tempo changes of the playback, in order, with the time each starts at. */
export function tempoMap(masterBars: MasterBarLookupLike[]): TempoPoint[] {
  const changes = masterBars
    .flatMap((bar) => bar.tempoChanges)
    .filter((change) => change.tempo > 0)
    .sort((left, right) => left.tick - right.tick);
  if (changes.length === 0) return [{ tick: 0, ms: 0, bpm: DEFAULT_BPM }];
  // Before the first change, assume it already held.
  const points: TempoPoint[] = [{ tick: 0, ms: 0, bpm: changes[0].tempo }];
  for (const change of changes) {
    const previous = points[points.length - 1];
    if (change.tempo === previous.bpm) continue;
    if (change.tick === previous.tick) {
      previous.bpm = change.tempo;
      continue;
    }
    const ms = previous.ms + ticksToMs(change.tick - previous.tick, previous.bpm);
    points.push({ tick: change.tick, ms, bpm: change.tempo });
  }
  return points;
}

/** Index of the last point at or before `value` (by `key`), 0 if none. */
function lastAtOrBefore<T>(items: T[], value: number, key: (item: T) => number): number {
  let low = 0;
  let high = items.length - 1;
  let found = 0;
  while (low <= high) {
    const middle = (low + high) >> 1;
    if (key(items[middle]) <= value) {
      found = middle;
      low = middle + 1;
    } else {
      high = middle - 1;
    }
  }
  return found;
}

export function tickToMs(map: TempoPoint[], tick: number): number {
  const point = map[lastAtOrBefore(map, tick, (item) => item.tick)];
  return point.ms + ticksToMs(tick - point.tick, point.bpm);
}

// ── Timeline ─────────────────────────────────────────────────────────────────

/** One note on the timeline. Times are milliseconds of the score at 100 %. */
export interface HighwayNote {
  start: number;
  end: number;
  /** 1 = lowest string; 0 for a non-stringed track. */
  string: number;
  /** Neck position from the nut, capo included. */
  fret: number;
  /** As written in the tab: from the capo (what fingering is keyed by). */
  tabFret: number;
  pitch: number;
  dead: boolean;
  /** 1-based bar number of the written bar. */
  bar: number;
  /** Where its beat is written in the bar (`Beat.displayStart`), what
   * fingering is keyed by with the bar, string and tab fret; `null` for a
   * grace note, which gets no finger. */
  onset: number | null;
}

export interface HighwayBar {
  ms: number;
  /** 1-based written bar number (repeats replay numbers). */
  number: number;
}

export interface HighwayChord {
  ms: number;
  name: string;
}

export interface Highway {
  /** By start time. */
  notes: HighwayNote[];
  bars: HighwayBar[];
  chords: HighwayChord[];
  tempo: TempoPoint[];
  /** Longest note, to find the notes still ringing at a time. */
  longestMs: number;
}

export const EMPTY_HIGHWAY: Highway = { notes: [], bars: [], chords: [], tempo: [{ tick: 0, ms: 0, bpm: DEFAULT_BPM }], longestMs: 0 };

/** Every note of `trackIndex` in playback order, repeats unrolled; a tied
 * note lengthens the note it continues. */
export function buildHighway(cache: HighwayCacheLike | null, trackIndex: number): Highway {
  if (!cache) return EMPTY_HIGHWAY;
  const tempo = tempoMap(cache.masterBars);
  const notes: HighwayNote[] = [];
  const bars: HighwayBar[] = [];
  const chords: HighwayChord[] = [];
  const seenBeats = new Set<string>();
  /** `string:pitch` → the last note there, for ties. */
  const lastByKey = new Map<string, HighwayNote>();

  for (const masterBar of cache.masterBars) {
    bars.push({ ms: tickToMs(tempo, masterBar.start), number: masterBar.masterBar.index + 1 });
    // alphaTab splits beats into slices; a beat shows up in every slice it
    // spans, under the same playback start.
    const beats: { beat: HighwayBeatLike; playbackStart: number }[] = [];
    for (let lookup = masterBar.firstBeat; lookup; lookup = lookup.nextBeat) {
      for (const item of lookup.highlightedBeats) {
        if (item.beat.voice.bar.staff.track.index !== trackIndex) continue;
        const key = `${item.beat.id}@${item.playbackStart}`;
        if (seenBeats.has(key)) continue;
        seenBeats.add(key);
        beats.push(item);
      }
    }
    beats.sort((left, right) => left.playbackStart - right.playbackStart);

    for (const { beat, playbackStart } of beats) {
      const start = tickToMs(tempo, playbackStart);
      const end = tickToMs(tempo, playbackStart + beat.playbackDuration);
      if (beat.chord?.name && !chords.some((chord) => chord.ms === start)) chords.push({ ms: start, name: beat.chord.name });
      const capo = beat.voice.bar.staff.capo;
      for (const note of beat.notes) {
        if (note.isPercussion) continue;
        const stringed = note.isStringed;
        const string = stringed ? note.string : 0;
        const key = `${string}:${note.realValue}`;
        const tied = lastByKey.get(key);
        if (note.isTieDestination && tied && tied.end >= start - 1) {
          tied.end = Math.max(tied.end, end);
          continue;
        }
        const entry: HighwayNote = {
          start,
          end,
          string,
          fret: stringed ? capo + note.fret : 0,
          tabFret: stringed ? note.fret : 0,
          pitch: note.realValue,
          dead: note.isDead,
          bar: beat.voice.bar.index + 1,
          onset: beatOnset(beat),
        };
        notes.push(entry);
        lastByKey.set(key, entry);
      }
    }
  }

  notes.sort((left, right) => left.start - right.start || left.pitch - right.pitch);
  const longestMs = notes.reduce((longest, note) => Math.max(longest, note.end - note.start), 0);
  return { notes, bars, chords, tempo, longestMs };
}

/** Notes overlapping [from, to]: ringing at `from` or starting before `to`. */
export function notesBetween(highway: Highway, from: number, to: number): HighwayNote[] {
  const { notes } = highway;
  if (notes.length === 0) return [];
  // Notes starting before `from - longestMs` have all ended by `from`.
  let index = lastAtOrBefore(notes, from - highway.longestMs, (note) => note.start);
  const found: HighwayNote[] = [];
  for (; index < notes.length && notes[index].start <= to; index++) {
    const note = notes[index];
    if (note.end > from || note.start >= from) found.push(note);
  }
  return found;
}

/** Notes sounding at `ms`. */
export function soundingAt(highway: Highway, ms: number): HighwayNote[] {
  return notesBetween(highway, ms, ms).filter((note) => note.start <= ms && note.end > ms);
}

/** Items (bars, chords) with `ms` in [from, to]. */
export function markersBetween<T extends { ms: number }>(items: T[], from: number, to: number): T[] {
  if (items.length === 0) return [];
  const found: T[] = [];
  for (let index = lastAtOrBefore(items, from, (item) => item.ms); index < items.length; index++) {
    const item = items[index];
    if (item.ms > to) break;
    if (item.ms >= from) found.push(item);
  }
  return found;
}

// ── Smooth playback clock ────────────────────────────────────────────────────

/** The player reports its position a few times per second; between reports
 * the clock runs on, so notes slide smoothly. */
export interface PlaybackClock {
  /** Score time of the last report. */
  ms: number;
  /** `performance.now()` of the last report. */
  at: number;
  playing: boolean;
  /** Score ms per real ms (the playback speed). */
  rate: number;
}

/** Never run further than this past the last report (a stalled player). */
export const MAX_EXTRAPOLATION_MS = 500;

export function clockTime(clock: PlaybackClock, now: number): number {
  if (!clock.playing) return clock.ms;
  const elapsed = Math.min(MAX_EXTRAPOLATION_MS, Math.max(0, now - clock.at));
  return clock.ms + elapsed * clock.rate;
}

// ── Colors ───────────────────────────────────────────────────────────────────

export const SINGLE_NOTE_COLOR = "#e8c46a";
export const NEUTRAL_NOTE_COLOR = "#9ca3af";
export const DEAD_NOTE_COLOR = "#6b7280";
/** By string, lowest first; repeats past the eighth. */
export const STRING_COLORS = ["#c084fc", "#60a5fa", "#2dd4bf", "#a3e635", "#fbbf24", "#fb7185", "#f97316", "#94a3b8"];

/** A hue per pitch class around the color wheel, C red. */
export function pitchColor(pitch: number): string {
  const pitchClass = ((pitch % 12) + 12) % 12;
  return `hsl(${pitchClass * 30}, 78%, 62%)`;
}

/** The color of a note; `fingerColorOf` gives the finger color, if known. */
export function noteColor(
  note: Pick<HighwayNote, "string" | "pitch" | "dead">,
  coloring: NoteColoring,
  fingerColorOf: () => string | undefined = () => undefined,
): string {
  if (note.dead) return DEAD_NOTE_COLOR;
  switch (coloring) {
    case "off":
      return SINGLE_NOTE_COLOR;
    case "string":
      return note.string > 0 ? STRING_COLORS[(note.string - 1) % STRING_COLORS.length] : SINGLE_NOTE_COLOR;
    case "pitch":
      return pitchColor(note.pitch);
    case "finger":
      return fingerColorOf() ?? NEUTRAL_NOTE_COLOR;
  }
}

// ── Perspective ──────────────────────────────────────────────────────────────

/** How far away the far end of the highway looks: it is drawn at
 * 1 / (1 + FAR_DEPTH) of the near size. */
export const FAR_DEPTH = 3;

export interface Vanishing {
  x: number;
  y: number;
}

/** Depth of a time on the highway: 0 = now (at the neck), 1 = the far end. */
export function depthOf(ms: number, nowMs: number, lookaheadMs: number): number {
  return lookaheadMs > 0 ? (ms - nowMs) / lookaheadMs : 0;
}

export function depthScale(depth: number): number {
  return 1 / (1 + FAR_DEPTH * Math.max(0, depth));
}

/** Screen position of the neck-plane point (`x`, `y`) seen `depth` away. */
export function project(vanishing: Vanishing, x: number, y: number, depth: number): { x: number; y: number; scale: number } {
  const scale = depthScale(depth);
  return { x: vanishing.x + (x - vanishing.x) * scale, y: vanishing.y + (y - vanishing.y) * scale, scale };
}
