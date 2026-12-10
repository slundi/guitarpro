// Chord alternatives (Roadmap-web 19.2): click a chord above the staff,
// pick another way to play it. This module is the data side: what to ask
// `POST /api/chords/alternatives`, which notes each beat gets once an
// alternative is picked, the picks kept per tab, and the diagram of an
// alternative. The view-only rewrite of alphaTab's model is in
// chordRewrite.ts, the popover in chordPopover.ts.
//
// A chord is the struck notes of one or more beats of a track: one beat
// for a block chord (or the file's own chord symbol), several for an
// arpeggio or the same chord strummed again. Strings count from the lowest
// (alphaTab's numbering), frets from the capo, as the tab shows them.
//
// Pure functions only — no DOM, no alphaTab — so they can be unit tested.

import { chordTones, identifyChord, QUARTER_TICKS } from "./chords";

export interface TabNote {
  /** 1 = the lowest string. */
  string: number;
  /** From the capo; 0 = open. */
  fret: number;
}

export interface AlternativeNote extends TabNote {
  /** 1 = index … 4 = pinky; 0 = open (or no fingering in reach). */
  finger: number;
}

export interface AlternativeBarre {
  finger: number;
  fret: number;
  low_string: number;
  high_string: number;
}

/** One way to play the chord, as the server ranks it. */
export interface Alternative {
  /** Same notes: each written note where it moves, in the order asked;
   * other voicings: by string. */
  notes: AlternativeNote[];
  barres: AlternativeBarre[];
  shape: number;
  moves: number;
  total: number;
  impossible: boolean;
  /** The index finger's fret; `null`: open strings only. */
  position: number | null;
  written: boolean;
}

export interface Alternatives {
  same_notes: Alternative[];
  voicings: Alternative[];
}

export type AlternativeKind = "same" | "voicing";

export interface ChordSpec {
  root: number;
  tones: number[];
  bass: number | null;
  block: boolean;
}

export interface Neighbour {
  notes: TabNote[];
  /** Between its onset and the chord's. */
  seconds: number;
}

export interface AlternativesRequest {
  /** Open-string MIDI pitches, the lowest string first. */
  tuning: number[];
  capo: number;
  notes: TabNote[];
  chord: ChordSpec;
  before: Neighbour | null;
  after: Neighbour | null;
}

/** The written (struck) notes of each beat of a chord, in time order. */
export type ChordBeats = TabNote[][];

export function sameNote(left: TabNote, right: TabNote): boolean {
  return left.string === right.string && left.fret === right.fret;
}

function noteKey(note: TabNote): string {
  return `${note.string}:${note.fret}`;
}

/** Whether every beat strikes the same strings and frets: a block chord,
 * struck once or strummed again. An arpeggio's beats strike others. */
export function isBlock(beats: ChordBeats): boolean {
  const sets = beats
    .filter((notes) => notes.length > 0)
    .map((notes) => [...new Set(notes.map(noteKey))].sort().join(","));
  return sets.length > 0 && sets.every((set) => set === sets[0]);
}

/** Each written note once, in time order (what the request lists). */
export function distinctNotes(beats: ChordBeats): TabNote[] {
  const found: TabNote[] = [];
  for (const note of beats.flat()) {
    if (!found.some((other) => sameNote(other, note))) found.push({ string: note.string, fret: note.fret });
  }
  return found;
}

/** alphaTab lists a staff's tuning from the highest string: the request's
 * comes from the lowest. */
export function tuningFromLowest(staffTuning: number[]): number[] {
  return [...staffTuning].reverse();
}

function pitchClass(pitch: number): number {
  return ((pitch % 12) + 12) % 12;
}

/** The chord for the other voicings: named from its pitches as the
 * overlay names it; unnamed, its own pitch classes over its lowest. */
export function chordSpecOf(pitches: number[], struck: boolean, block: boolean): ChordSpec {
  const named = pitches.length > 0 ? identifyChord(pitches, false, struck, block) : null;
  if (named) return { root: named.root, tones: chordTones(named), bass: named.bass, block };
  const root = pitches.length > 0 ? pitchClass(Math.min(...pitches)) : 0;
  return { root, tones: [...new Set(pitches.map(pitchClass))], bass: null, block };
}

/** What to ask the server about the chord `beats` make on a staff tuned
 * `staffTuning` (alphaTab's order) with a capo at `capo`. */
export function alternativesRequest(
  staffTuning: number[],
  capo: number,
  beats: ChordBeats,
  before: Neighbour | null,
  after: Neighbour | null,
): AlternativesRequest {
  const tuning = tuningFromLowest(staffTuning);
  const notes = distinctNotes(beats);
  const pitches = notes.map((note) => (tuning[note.string - 1] ?? 0) + capo + note.fret);
  const struck = beats.some((notes) => notes.length >= 2);
  return {
    tuning,
    capo,
    notes,
    chord: chordSpecOf(pitches, struck, isBlock(beats)),
    before,
    after,
  };
}

/** `ticks` (960 a quarter) in seconds at `bpm`. */
export function secondsBetween(ticks: number, bpm: number): number {
  return ((ticks / QUARTER_TICKS) * 60) / Math.max(1, bpm);
}

/** Each beat's notes once `alternative` is played: with the same notes,
 * each written note where the alternative moves it (`asked`: the notes as
 * the request listed them); another voicing, its notes on every beat. */
export function rewrittenBeats(
  beats: ChordBeats,
  asked: TabNote[],
  alternative: Alternative,
  kind: AlternativeKind,
): AlternativeNote[][] {
  if (kind === "voicing") return beats.map(() => alternative.notes.map((note) => ({ ...note })));
  return beats.map((notes) =>
    notes.map((note) => {
      const index = asked.findIndex((other) => sameNote(other, note));
      const moved = index >= 0 ? alternative.notes[index] : undefined;
      return moved ? { ...moved } : { string: note.string, fret: note.fret, finger: 0 };
    })
  );
}

// ── Picks (kept in the tab's view) ───────────────────────────────────────────

/** Where a beat is in alphaTab's model (indexes). */
export interface BeatAddress {
  track: number;
  staff: number;
  bar: number;
  voice: number;
  beat: number;
}

export interface BeatRewrite {
  at: BeatAddress;
  /** The struck notes it gets, in its notes' order. */
  notes: AlternativeNote[];
}

/** One alternative picked: the beats of one chord. */
export interface ChordPick {
  beats: BeatRewrite[];
}

export function addressKey(at: BeatAddress): string {
  return `${at.track}/${at.staff}/${at.bar}/${at.voice}/${at.beat}`;
}

/** The picks without any touching `addresses`. */
export function withoutBeats(picks: ChordPick[], addresses: BeatAddress[]): ChordPick[] {
  const keys = new Set(addresses.map(addressKey));
  return picks.filter((pick) => !pick.beats.some((rewrite) => keys.has(addressKey(rewrite.at))));
}

/** `pick` instead of whatever was picked on its beats. */
export function withPick(picks: ChordPick[], pick: ChordPick): ChordPick[] {
  return [...withoutBeats(picks, pick.beats.map((rewrite) => rewrite.at)), pick];
}

function sameNotes(left: AlternativeNote[], right: AlternativeNote[]): boolean {
  return left.length === right.length && left.every((note, index) => sameNote(note, right[index]));
}

/** Whether `rewrites` is what is picked on its beats now. */
export function isPicked(picks: ChordPick[], rewrites: BeatRewrite[]): boolean {
  const current = new Map<string, AlternativeNote[]>();
  for (const pick of picks) for (const rewrite of pick.beats) current.set(addressKey(rewrite.at), rewrite.notes);
  return rewrites.length > 0 && rewrites.every((rewrite) => {
    const notes = current.get(addressKey(rewrite.at));
    return notes !== undefined && sameNotes(notes, rewrite.notes);
  });
}

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null;
const isIndex = (value: unknown): value is number => typeof value === "number" && Number.isInteger(value) && value >= 0;

function readAddress(raw: unknown): BeatAddress | null {
  if (!isRecord(raw)) return null;
  const { track, staff, bar, voice, beat } = raw;
  if (!isIndex(track) || !isIndex(staff) || !isIndex(bar) || !isIndex(voice) || !isIndex(beat)) return null;
  return { track, staff, bar, voice, beat };
}

function readNote(raw: unknown): AlternativeNote | null {
  if (!isRecord(raw)) return null;
  const { string, fret, finger } = raw;
  if (!isIndex(string) || string < 1 || !isIndex(fret) || !isIndex(finger) || finger > 4) return null;
  return { string, fret, finger };
}

/** Picks as saved; anything malformed dropped (an older or edited save). */
export function readChordPicks(raw: unknown): ChordPick[] {
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((pick): ChordPick[] => {
    if (!isRecord(pick) || !Array.isArray(pick.beats)) return [];
    const beats = pick.beats.flatMap((rewrite): BeatRewrite[] => {
      if (!isRecord(rewrite) || !Array.isArray(rewrite.notes)) return [];
      const at = readAddress(rewrite.at);
      const notes = rewrite.notes.map(readNote);
      if (!at || notes.some((note) => note === null)) return [];
      return [{ at, notes: notes as AlternativeNote[] }];
    });
    return beats.length > 0 ? [{ beats }] : [];
  });
}

// ── Diagram ──────────────────────────────────────────────────────────────────

export interface ChordDiagramModel {
  strings: number;
  /** The top row's fret (1: at the nut). */
  firstFret: number;
  rows: number;
  /** Fretted notes (an arpeggio may have two on a string). */
  dots: AlternativeNote[];
  open: number[];
  muted: number[];
  barres: AlternativeBarre[];
}

/** Where an alternative's notes and barres go on a diagram of
 * `stringCount` strings: five frets from the nut, or from its lowest fret
 * when it is higher up. */
export function diagramOf(notes: AlternativeNote[], barres: AlternativeBarre[], stringCount: number): ChordDiagramModel {
  const dots = notes.filter((note) => note.fret > 0);
  const frets = dots.map((note) => note.fret);
  const highest = frets.length > 0 ? Math.max(...frets) : 0;
  const lowest = frets.length > 0 ? Math.min(...frets) : 1;
  const firstFret = highest > 5 ? lowest : 1;
  const played = new Set(notes.map((note) => note.string));
  const open = [...new Set(notes.filter((note) => note.fret === 0).map((note) => note.string))].filter(
    (string) => !dots.some((dot) => dot.string === string),
  );
  const muted: number[] = [];
  for (let string = 1; string <= stringCount; string++) if (!played.has(string)) muted.push(string);
  return {
    strings: stringCount,
    firstFret,
    rows: Math.max(4, highest - firstFret + 1),
    dots,
    open,
    muted,
    barres,
  };
}

/** An effort as shown: one decimal. */
export function formatEffort(value: number): string {
  return value.toFixed(1);
}

// ── Finding the chord clicked ────────────────────────────────────────────────

/** A chord drawn on the score, where its staff and its beat are. */
export interface ChordSpot<T> {
  item: T;
  /** Its staff's lines, top and bottom (alphaTab's bar bounds). */
  top: number;
  bottom: number;
  /** Its beat's x. */
  x: number;
}

/** The chord drawn at (`x`, `y`): chord names and diagrams sit above
 * their staff, so the staff nearest below the click (or under it) wins,
 * then the beat nearest along it, within `reach` px. */
export function chordAtPoint<T>(spots: ChordSpot<T>[], x: number, y: number, reach = 150): T | null {
  let best: { item: T; vertical: number; horizontal: number } | null = null;
  for (const spot of spots) {
    if (y > spot.bottom) continue;
    const horizontal = Math.abs(spot.x - x);
    if (horizontal > reach) continue;
    const vertical = Math.max(0, spot.top - y);
    if (!best || vertical < best.vertical || (vertical === best.vertical && horizontal < best.horizontal)) {
      best = { item: spot.item, vertical, horizontal };
    }
  }
  return best?.item ?? null;
}
