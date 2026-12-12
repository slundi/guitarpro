// Chord detection for the Chords overlay: the chords a track plays, struck
// together or as an arpeggio, bar by bar. Naming follows the library's
// `analysis::chords` (the same templates, scored by notes left over then
// notes missing, bigger chords first), with three additions for reading a
// whole part rather than one beat: a tie prefers the root in the bass, and
// only notes struck together may make a power chord ("5": a bass line
// alternating C and G isn't "C5") or a 7th chord without its fifth.
//
// Windows are adaptive: the whole bar when its halves don't name another
// chord, else its halves, else each beat (dotted quarters in 6/8, 9/8,
// 12/8), else each onset struck as a block; equal consecutive chords are
// named once.
//
// Pure functions only — no DOM, no alphaTab — so they can be unit tested
// with vitest. `main.ts` feeds them the loaded score and puts the chords on
// its beats.

/** Ticks of a quarter note (alphaTab's MIDI resolution). */
export const QUARTER_TICKS = 960;

interface Template {
  /** What follows the root in the name ("" for major). */
  suffix: string;
  /** Semitones above the root, the root (0) included. */
  intervals: number[];
}

/** Most notes first, so an extended chord wins a tie over its triad; the
 * power chord last (it's in almost every chord). */
const TEMPLATES: Template[] = [
  { suffix: "9", intervals: [0, 2, 4, 7, 10] },
  { suffix: "maj9", intervals: [0, 2, 4, 7, 11] },
  { suffix: "m9", intervals: [0, 2, 3, 7, 10] },
  { suffix: "maj7", intervals: [0, 4, 7, 11] },
  { suffix: "7", intervals: [0, 4, 7, 10] },
  { suffix: "m7", intervals: [0, 3, 7, 10] },
  { suffix: "m(maj7)", intervals: [0, 3, 7, 11] },
  { suffix: "dim7", intervals: [0, 3, 6, 9] },
  { suffix: "m7b5", intervals: [0, 3, 6, 10] },
  { suffix: "aug(maj7)", intervals: [0, 4, 8, 11] },
  { suffix: "7sus4", intervals: [0, 5, 7, 10] },
  { suffix: "add9", intervals: [0, 2, 4, 7] },
  { suffix: "madd9", intervals: [0, 2, 3, 7] },
  { suffix: "", intervals: [0, 4, 7] },
  { suffix: "m", intervals: [0, 3, 7] },
  { suffix: "dim", intervals: [0, 3, 6] },
  { suffix: "aug", intervals: [0, 4, 8] },
  { suffix: "sus2", intervals: [0, 2, 7] },
  { suffix: "sus4", intervals: [0, 5, 7] },
  { suffix: "5", intervals: [0, 7] },
];

const SHARP_NAMES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const FLAT_NAMES = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];

function pitchClass(pitch: number): number {
  return ((pitch % 12) + 12) % 12;
}

/** A pitch class's name, sharps or flats (as the key signature has). */
export function pitchClassName(pitchClass: number, flats: boolean): string {
  return (flats ? FLAT_NAMES : SHARP_NAMES)[((pitchClass % 12) + 12) % 12];
}

export interface ChordName {
  root: number;
  suffix: string;
  /** The lowest note's pitch class when it isn't the root (G/B). */
  bass: number | null;
  /** "F5", "Am", "Dm/A". */
  name: string;
}

/** The chord `pitches` (MIDI) make, or `null` when they make none cleanly:
 * every note belongs to the chord and none of it is missing. `struck`: some
 * of the notes are struck together — then a root and fifth alone may be a
 * power chord ("5"). `block`: all of them are — then a 7th (or bigger)
 * chord may lack its fifth (ranked after every complete chord; a passing
 * bass note under a power chord isn't a fifthless 7th). */
export function identifyChord(pitches: number[], flats: boolean, struck: boolean, block = struck): ChordName | null {
  if (pitches.length === 0) return null;
  const present = new Set(pitches.map(pitchClass));
  if (present.size < 2) return null;
  const bass = pitchClass(Math.min(...pitches));
  let best: { key: number[]; root: number; template: Template } | null = null;
  for (const root of present) {
    for (const [order, template] of TEMPLATES.entries()) {
      if (template.suffix === "5" && !struck) continue;
      const expected = template.intervals.map((interval) => (root + interval) % 12);
      const both = expected.filter((pitch) => present.has(pitch)).length;
      const extra = present.size - both;
      const missing = expected.filter((pitch) => !present.has(pitch));
      const fifthLeftOut =
        block && template.intervals.length >= 4 && missing.length === 1 && missing[0] === (root + 7) % 12;
      const missingCount = fifthLeftOut ? 0 : missing.length;
      // Ties (Csus2 = Gsus4, dim7's four roots) go the same way in every
      // key: the root in the bass, then the template's order, then the
      // root's height above the bass — never the root's own pitch class.
      const key = [
        extra,
        missingCount,
        fifthLeftOut ? 1 : 0,
        -template.intervals.length,
        root === bass ? 0 : 1,
        order,
        (root - bass + 12) % 12,
      ];
      if (!best || compareKeys(key, best.key) < 0) best = { key, root, template };
    }
  }
  if (!best || best.key[0] > 0 || best.key[1] > 0) return null;
  const root = best.root;
  const slash = bass !== root ? bass : null;
  const name = `${pitchClassName(root, flats)}${best.template.suffix}${slash === null ? "" : `/${pitchClassName(slash, flats)}`}`;
  return { root, suffix: best.template.suffix, bass: slash, name };
}

/** Every pitch class of `chord`, its root first (its template's). */
export function chordTones(chord: ChordName): number[] {
  const template = TEMPLATES.find((candidate) => candidate.suffix === chord.suffix);
  return (template?.intervals ?? [0]).map((interval) => (chord.root + interval) % 12);
}

function compareKeys(left: number[], right: number[]): number {
  for (let index = 0; index < left.length; index++) {
    if (left[index] !== right[index]) return left[index] - right[index];
  }
  return 0;
}

/** A note struck in a bar. */
export interface ChordNote {
  /** Sounding MIDI pitch. */
  pitch: number;
  /** Ticks from the bar's start. */
  onset: number;
  /** 1 = the lowest string (alphaTab's numbering); null without tab. */
  string: number | null;
  fret: number | null;
}

export interface ChordBar {
  /** The bar's length in ticks. */
  length: number;
  /** One beat of its time signature, in ticks (see `beatTicks`). */
  beat: number;
  notes: ChordNote[];
  /** Name with flats (the key signature has flats). */
  flats: boolean;
}

export interface DetectedChord {
  /** Ticks from the bar's start: where the chord's first note is. */
  onset: number;
  chord: ChordName;
  /** The notes making it (for a diagram). */
  notes: ChordNote[];
}

/** Ticks of one beat: a dotted quarter in 6/8, 9/8 and 12/8, else one
 * denominator note. */
export function beatTicks(numerator: number, denominator: number, quarter = QUARTER_TICKS): number {
  const unit = (quarter * 4) / Math.max(1, denominator);
  return denominator === 8 && numerator % 3 === 0 && numerator > 3 ? unit * 3 : Math.max(1, unit);
}

/** The chord the notes of `[start, end)` make, struck together or one
 * after the other. */
function chordIn(bar: ChordBar, start: number, end: number): DetectedChord | null {
  const notes = bar.notes.filter((note) => note.onset >= start && note.onset < end);
  if (notes.length < 2) return null;
  // A power chord needs two notes struck at once somewhere in the window.
  const onsets = new Map<number, number>();
  for (const note of notes) onsets.set(note.onset, (onsets.get(note.onset) ?? 0) + 1);
  const struck = [...onsets.values()].some((count) => count >= 2);
  const block = onsets.size === 1;
  const chord = identifyChord(notes.map((note) => note.pitch), bar.flats, struck, block);
  if (!chord) return null;
  return { onset: Math.min(...notes.map((note) => note.onset)), chord, notes };
}

/** The chords of beats `[first, last)` of `bar`: one for them all when they
 * make one that its halves don't contradict (C then G isn't one "Cmaj9"),
 * else those of each half, down to each beat, then each onset. */
function chordsOfBeats(bar: ChordBar, first: number, last: number): DetectedChord[] {
  const start = first * bar.beat;
  const end = Math.min(bar.length, last * bar.beat);
  const whole = chordIn(bar, start, end);
  if (last - first > 1) {
    const middle = first + Math.floor((last - first) / 2);
    const halves = [...chordsOfBeats(bar, first, middle), ...chordsOfBeats(bar, middle, last)];
    if (whole && halves.every((part) => part.chord.name === whole.chord.name)) return [whole];
    return halves;
  }
  if (whole) return [whole];
  // One beat that isn't one chord: the blocks struck in it.
  const onsets = [...new Set(bar.notes.filter((note) => note.onset >= start && note.onset < end).map((note) => note.onset))];
  return onsets
    .sort((left, right) => left - right)
    .flatMap((onset) => {
      const block = chordIn(bar, onset, onset + 1);
      return block ? [block] : [];
    });
}

/** The chords of one bar, in order (equal neighbours not merged). */
export function detectBar(bar: ChordBar): DetectedChord[] {
  const beats = Math.max(1, Math.round(bar.length / Math.max(1, bar.beat)));
  return chordsOfBeats(bar, 0, beats);
}

/** The chords of a track's bars, each named once: a chord equal to the one
 * before is left out, until a bar without any chord. */
export function detectTrack(bars: ChordBar[]): DetectedChord[][] {
  let previous: string | null = null;
  return bars.map((bar) => {
    const found = detectBar(bar);
    if (found.length === 0) previous = null;
    return found.filter((detected) => {
      const repeated = detected.chord.name === previous;
      previous = detected.chord.name;
      return !repeated;
    });
  });
}

export interface ChordDiagram {
  /** Frets from the highest string to the lowest (alphaTab's order): −1
   * not played, 0 open. */
  strings: number[];
  /** The diagram's top fret (1: at the nut). */
  firstFret: number;
}

/** The shape `notes` are played with on `stringCount` strings: each string
 * at the first fret it's played at. `null` without tab. */
export function chordDiagram(notes: ChordNote[], stringCount: number): ChordDiagram | null {
  if (stringCount <= 0) return null;
  const strings = new Array<number>(stringCount).fill(-1);
  let played = false;
  for (const note of [...notes].sort((left, right) => left.onset - right.onset)) {
    if (note.string === null || note.fret === null || note.string < 1 || note.string > stringCount) continue;
    const index = stringCount - note.string;
    if (strings[index] === -1) {
      strings[index] = note.fret;
      played = true;
    }
  }
  if (!played) return null;
  const fretted = strings.filter((fret) => fret > 0);
  const highest = fretted.length > 0 ? Math.max(...fretted) : 0;
  // Five frets show; a shape higher up starts at its lowest fret.
  const firstFret = highest > 5 ? Math.min(...fretted) : 1;
  return { strings, firstFret };
}

/** Overlays › Chords: the file's own chord symbols (off) or the detected
 * ones, each shown as its `ChordRules` say (on). */
export type ChordsMode = "off" | "on";

/** The remembered mode; "off" for anything else. The former Names and
 * Diagrams modes are "on" now. */
export function parseChordsMode(value: string | null): ChordsMode {
  return value === "on" || value === "names" || value === "diagrams" ? "on" : "off";
}

// ── Display rules (Settings › Score & tabs › Chords) ─────────────────────────
// Each chord type is in one group; a group has one display, and an exception
// (a root and a type) has its own. Rules match the name shown: the sounding
// chord, so a transposed Am shape shown as Bm follows Bm's rule.

/** Hidden, its name, its name plus a diagram for a slash chord only (Dm/A:
 * the name doesn't say how it's played), or its name and a diagram. */
export type ChordDisplay = "off" | "name" | "slash" | "diagram";

export const CHORD_DISPLAYS: readonly ChordDisplay[] = ["off", "name", "slash", "diagram"];

export type ChordGroup = "major" | "minor" | "power" | "sus" | "add" | "seventh" | "ninth" | "dim" | "aug";

/** Every group with its chord types, in the settings' order. A type with a
 * 7th goes with the chord it sounds like (m7b5 dim, 7sus4 sus); m(maj7)
 * with the 7th chords. A slash chord is in its type's group (Dm/A: minor). */
export const CHORD_GROUPS: ReadonlyArray<{ group: ChordGroup; suffixes: readonly string[] }> = [
  { group: "major", suffixes: [""] },
  { group: "minor", suffixes: ["m"] },
  { group: "power", suffixes: ["5"] },
  { group: "sus", suffixes: ["sus2", "sus4", "7sus4"] },
  { group: "add", suffixes: ["add9", "madd9"] },
  { group: "seventh", suffixes: ["7", "maj7", "m7", "m(maj7)"] },
  { group: "ninth", suffixes: ["9", "maj9", "m9"] },
  { group: "dim", suffixes: ["dim", "dim7", "m7b5"] },
  { group: "aug", suffixes: ["aug", "aug(maj7)"] },
];

/** Every chord type, by group. */
export const CHORD_SUFFIXES: readonly string[] = CHORD_GROUPS.flatMap(({ suffixes }) => suffixes);

/** The group of chord type `suffix`; an unknown one is major's. */
export function chordGroup(suffix: string): ChordGroup {
  return CHORD_GROUPS.find(({ suffixes }) => suffixes.includes(suffix))?.group ?? "major";
}

/** The chords everyone knows show their name (a slash chord its diagram
 * too); the others their diagram. */
export const DEFAULT_GROUP_DISPLAYS: Readonly<Record<ChordGroup, ChordDisplay>> = {
  major: "slash",
  minor: "slash",
  power: "slash",
  sus: "diagram",
  add: "diagram",
  seventh: "diagram",
  ninth: "diagram",
  dim: "diagram",
  aug: "diagram",
};

/** One chord shown otherwise than its group: its root's pitch class (A# and
 * Bb are one) and its type. */
export interface ChordException {
  root: number;
  suffix: string;
  display: ChordDisplay;
}

export interface ChordRules {
  groups: Record<ChordGroup, ChordDisplay>;
  /** One per root and type, in the order added. */
  exceptions: ChordException[];
}

export function defaultChordRules(): ChordRules {
  return { groups: { ...DEFAULT_GROUP_DISPLAYS }, exceptions: [] };
}

function isChordDisplay(value: unknown): value is ChordDisplay {
  return typeof value === "string" && (CHORD_DISPLAYS as readonly string[]).includes(value);
}

/** `exceptions` with one per root and type: the last one given wins, kept
 * at the place of the first. */
export function uniqueExceptions(exceptions: readonly ChordException[]): ChordException[] {
  // Setting a key already there keeps its place.
  const byChord = new Map<string, ChordException>();
  for (const exception of exceptions) byChord.set(`${exception.root}/${exception.suffix}`, { ...exception });
  return [...byChord.values()];
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Rules read from a stored or imported value, and what of it wasn't used. */
export interface ChordRulesRead {
  rules: ChordRules;
  /** Missing or no longer valid, so at its default: "groups.sus",
   * "exceptions" (the whole list). */
  defaulted: string[];
  /** Not known, or an exception that isn't one any more: "groups.huge",
   * "exceptions[2]", "colors". */
  ignored: string[];
}

/** The rules in `value` (the stored JSON, parsed); each group missing or
 * with a display that no longer exists at its default, each exception
 * that isn't valid left out. */
export function chordRulesFrom(value: unknown): ChordRulesRead {
  const rules = defaultChordRules();
  const defaulted: string[] = [];
  const ignored: string[] = [];
  if (!isRecord(value)) return { rules, defaulted: ["groups", "exceptions"], ignored };
  for (const key of Object.keys(value)) if (key !== "groups" && key !== "exceptions") ignored.push(key);

  const groups = value.groups;
  if (isRecord(groups)) {
    for (const { group } of CHORD_GROUPS) {
      const display = groups[group];
      if (isChordDisplay(display)) rules.groups[group] = display;
      else defaulted.push(`groups.${group}`);
    }
    for (const key of Object.keys(groups)) {
      if (!CHORD_GROUPS.some(({ group }) => group === key)) ignored.push(`groups.${key}`);
    }
  } else {
    defaulted.push("groups");
  }

  const exceptions = value.exceptions;
  if (Array.isArray(exceptions)) {
    const valid = exceptions.flatMap((entry, index): ChordException[] => {
      const { root, suffix, display } = isRecord(entry) ? entry : {};
      const ok =
        typeof root === "number" && Number.isInteger(root) && root >= 0 && root <= 11 &&
        typeof suffix === "string" && CHORD_SUFFIXES.includes(suffix) && isChordDisplay(display);
      if (!ok) {
        ignored.push(`exceptions[${index}]`);
        return [];
      }
      return [{ root, suffix, display }];
    });
    rules.exceptions = uniqueExceptions(valid);
  } else {
    defaulted.push("exceptions");
  }
  return { rules, defaulted, ignored };
}

/** The remembered rules (JSON); defaults for anything missing or unknown. */
export function parseChordRules(json: string | null): ChordRules {
  if (json === null) return defaultChordRules();
  try {
    return chordRulesFrom(JSON.parse(json)).rules;
  } catch {
    return defaultChordRules();
  }
}

export function serializeChordRules(rules: ChordRules): string {
  return JSON.stringify({ groups: rules.groups, exceptions: uniqueExceptions(rules.exceptions) });
}

/** How `chord` shows: its exception's display, else its group's. */
export function chordDisplayOf(chord: Pick<ChordName, "root" | "suffix">, rules: ChordRules): ChordDisplay {
  const exception = rules.exceptions.find((entry) => entry.root === chord.root && entry.suffix === chord.suffix);
  return exception?.display ?? rules.groups[chordGroup(chord.suffix)];
}

/** Whether `chord` shown as `display` has a diagram (where it can have one:
 * a track shown as tab). */
export function showsDiagram(chord: Pick<ChordName, "bass">, display: ChordDisplay): boolean {
  return display === "diagram" || (display === "slash" && chord.bass !== null);
}

/** Whether any chord can get a diagram under `rules`. */
export function rulesShowDiagrams(rules: ChordRules): boolean {
  return [...Object.values(rules.groups), ...rules.exceptions.map((entry) => entry.display)].some(
    (display) => display === "slash" || display === "diagram",
  );
}

/** A root's name for picking one: "C", "C#/Db", … */
export function rootLabel(root: number): string {
  const sharp = pitchClassName(root, false);
  const flat = pitchClassName(root, true);
  return sharp === flat ? sharp : `${sharp}/${flat}`;
}
