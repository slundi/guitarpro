// Copy the selected bars of a track as ASCII tab (Roadmap-web 20.2): pure
// functions over the fields of alphaTab's model they read (so the view's
// transposition and changed chords are kept), no DOM.
//
//   Demo — Artist · Rhythm Guitar · bars 2–3
//   Tuning: E A D G B E · Capo 2
//
//     2               3
//   e|----------------|-------7h9-----|
//   B|-5-------5------|-5-------------|
//   …
//
//   h hammer-on · p pull-off · ~ vibrato
//
// Spacing follows the durations: a 16th gets one column, an 8th two, a
// quarter four… and always room for what's written. Voices share the
// lines; a note on a string another voice already uses at that moment is
// left out. Tied notes aren't written again. Lines wrap between bars.

import type { BarRange } from "./practice";

export const PREF_ASCII_TAB_WIDTH = "asciiTabWidth";
export const DEFAULT_ASCII_TAB_WIDTH = 80;
export const MIN_ASCII_TAB_WIDTH = 40;
export const MAX_ASCII_TAB_WIDTH = 200;

/** A stored or typed width, whole and within bounds; the default for
 * anything unreadable. */
export function clampAsciiTabWidth(raw: string | number | null | undefined): number {
  const value = typeof raw === "number" ? raw : raw == null || raw === "" ? NaN : Number(raw);
  if (!Number.isFinite(value)) return DEFAULT_ASCII_TAB_WIDTH;
  return Math.min(MAX_ASCII_TAB_WIDTH, Math.max(MIN_ASCII_TAB_WIDTH, Math.round(value)));
}

// ── alphaTab's model, the fields read ────────────────────────────────────────

/** alphaTab's enum values used here (alphaTab.model.*). */
const SLIDE_IN_FROM_BELOW = 1; // SlideInType.IntoFromBelow
const SLIDE_IN_FROM_ABOVE = 2; // SlideInType.IntoFromAbove
const SLIDE_OUT_SHIFT = 1; // SlideOutType.Shift
const SLIDE_OUT_LEGATO = 2; // SlideOutType.Legato
const SLIDE_OUT_UP = 3; // SlideOutType.OutUp
const SLIDE_OUT_DOWN = 4; // SlideOutType.OutDown
const SLIDE_OUT_PICK_DOWN = 5; // SlideOutType.PickSlideDown
const SLIDE_OUT_PICK_UP = 6; // SlideOutType.PickSlideUp
const NO_HARMONIC = 0; // HarmonicType.None
const NO_VIBRATO = 0; // VibratoType.None
const NO_GRACE = 0; // GraceType.None

export interface NoteLike {
  /** 1 = the lowest string. */
  string: number;
  fret: number;
  isDead: boolean;
  isGhost: boolean;
  isTieDestination: boolean;
  harmonicType: number;
  vibrato: number;
  isHammerPullOrigin: boolean;
  hammerPullDestination: { fret: number } | null;
  slideInType: number;
  slideOutType: number;
  slideTarget: { fret: number } | null;
  /** Bend heights in quarter tones. */
  bendPoints: readonly { value: number }[] | null;
}

export interface BeatLike {
  /** Ticks from the bar's start, 960 a quarter. */
  displayStart: number;
  graceType: number;
  notes: readonly NoteLike[];
}

export interface BarLike {
  voices: readonly { beats: readonly BeatLike[] }[];
  masterBar: { index: number; calculateDuration(): number };
}

// ── What is written ──────────────────────────────────────────────────────────

/** The signs a note may carry, for the legend. */
export type TabSign = "h" | "p" | "slideUp" | "slideDown" | "b" | "r" | "~" | "x" | "ghost" | "harmonic";
export const TAB_SIGNS: readonly TabSign[] = ["h", "p", "slideUp", "slideDown", "b", "r", "~", "x", "ghost", "harmonic"];

export interface TabNote {
  /** 0 = the top line (the highest string). */
  line: number;
  text: string;
  signs: TabSign[];
}

export interface TabColumn {
  /** Ticks from the bar's start. */
  start: number;
  /** A grace note: written just before its main note, taking no time. */
  grace: boolean;
  notes: TabNote[];
}

export interface TabBar {
  /** 1-based. */
  number: number;
  /** Ticks. */
  duration: number;
  columns: TabColumn[];
}

/** How `note` is written on a staff of `lineCount` strings; `null` for a
 * tied note (not written again) or one off the staff. */
export function tabNote(note: NoteLike, lineCount: number): TabNote | null {
  if (note.isTieDestination) return null;
  const line = lineCount - note.string;
  if (line < 0 || line >= lineCount) return null;
  const signs: TabSign[] = [];
  let text: string;
  if (note.isDead) {
    text = "x";
    signs.push("x");
  } else if (note.harmonicType !== NO_HARMONIC) {
    text = `<${note.fret}>`;
    signs.push("harmonic");
  } else if (note.isGhost) {
    text = `(${note.fret})`;
    signs.push("ghost");
  } else {
    text = String(note.fret);
  }
  if (note.slideInType === SLIDE_IN_FROM_BELOW) {
    text = `/${text}`;
    signs.push("slideUp");
  } else if (note.slideInType === SLIDE_IN_FROM_ABOVE) {
    text = `\\${text}`;
    signs.push("slideDown");
  }
  const bend = note.bendPoints && note.bendPoints.length > 0 ? note.bendPoints : null;
  if (bend && !note.isDead) {
    const top = Math.max(...bend.map((point) => point.value));
    const end = bend[bend.length - 1].value;
    if (top > 0) {
      text += `b${note.fret + Math.round(top / 2)}`;
      signs.push("b");
      if (end < top) {
        text += `r${note.fret + Math.round(end / 2)}`;
        signs.push("r");
      }
    }
  }
  if (note.isHammerPullOrigin) {
    const down = note.hammerPullDestination !== null && note.hammerPullDestination.fret < note.fret;
    text += down ? "p" : "h";
    signs.push(down ? "p" : "h");
  }
  const slideDown = (target: { fret: number } | null) => target !== null && target.fret < note.fret;
  switch (note.slideOutType) {
    case SLIDE_OUT_SHIFT:
    case SLIDE_OUT_LEGATO:
      text += slideDown(note.slideTarget) ? "\\" : "/";
      signs.push(slideDown(note.slideTarget) ? "slideDown" : "slideUp");
      break;
    case SLIDE_OUT_UP:
    case SLIDE_OUT_PICK_UP:
      text += "/";
      signs.push("slideUp");
      break;
    case SLIDE_OUT_DOWN:
    case SLIDE_OUT_PICK_DOWN:
      text += "\\";
      signs.push("slideDown");
      break;
  }
  if (note.vibrato !== NO_VIBRATO) {
    text += "~";
    signs.push("~");
  }
  return { line, text, signs };
}

/** `bars` as columns of notes, every voice together. */
export function tabBars(bars: readonly BarLike[], lineCount: number): TabBar[] {
  return bars.map((bar) => {
    const columns = new Map<string, TabColumn>();
    for (const voice of bar.voices) {
      // Grace notes in a row before one onset keep their order.
      const graceOrder = new Map<number, number>();
      for (const beat of voice.beats) {
        const grace = beat.graceType !== NO_GRACE;
        let key = `${beat.displayStart}`;
        if (grace) {
          const order = graceOrder.get(beat.displayStart) ?? 0;
          graceOrder.set(beat.displayStart, order + 1);
          key = `${beat.displayStart}g${order}`;
        }
        let column = columns.get(key);
        if (!column) {
          column = { start: beat.displayStart, grace, notes: [] };
          columns.set(key, column);
        }
        for (const note of beat.notes) {
          const written = tabNote(note, lineCount);
          if (written && !column.notes.some((other) => other.line === written.line)) column.notes.push(written);
        }
      }
    }
    const ordered = [...columns.entries()]
      .sort(([keyA, a], [keyB, b]) => a.start - b.start || Number(b.grace) - Number(a.grace) || keyA.localeCompare(keyB))
      .map(([, column]) => column);
    for (const column of ordered) column.notes.sort((a, b) => a.line - b.line);
    return { number: bar.masterBar.index + 1, duration: bar.masterBar.calculateDuration(), columns: ordered };
  });
}

// ── Names ────────────────────────────────────────────────────────────────────

const NAMES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

function pitchClass(pitch: number): string {
  return NAMES[((pitch % 12) + 12) % 12];
}

/** The lines' names, top (highest string) first, from `tuning` (MIDI
 * pitches, top first): the top one in small letters when it shares its
 * name with another ("e" over "E"). All padded to one width. */
export function lineNames(tuning: readonly number[]): string[] {
  const names = tuning.map(pitchClass);
  if (names.length > 1 && names.slice(1).includes(names[0])) names[0] = names[0].toLowerCase();
  const width = Math.max(0, ...names.map((name) => name.length));
  return names.map((name) => name.padEnd(width, " "));
}

/** "Tuning: E A D G B E · Capo 2": lowest string first. */
export function tuningLine(tuning: readonly number[], capo: number, labels: { tuning: string; capo: string }): string {
  const low = [...tuning].reverse().map(pitchClass).join(" ");
  return capo > 0 ? `${labels.tuning}: ${low} · ${labels.capo} ${capo}` : `${labels.tuning}: ${low}`;
}

/** "Song — Artist · Lead · bars 5–8"; blank parts left out. */
export function tabTitle(title: string, artist: string, trackName: string, bars: BarRange): string {
  const song = [title.trim(), artist.trim()].filter((part) => part !== "").join(" — ");
  const where = bars.firstBar === bars.lastBar ? `bar ${bars.firstBar + 1}` : `bars ${bars.firstBar + 1}–${bars.lastBar + 1}`;
  return [song, trackName.trim(), where].filter((part) => part !== "").join(" · ");
}

// ── Layout ───────────────────────────────────────────────────────────────────

/** Ticks of one column: a 16th. */
const TICKS_PER_COLUMN = 240;

/** One bar's text on each line (without its closing "|"). */
function barCells(bar: TabBar, lineCount: number): string[] {
  const lines: string[] = Array.from({ length: lineCount }, () => "-");
  const timed = bar.columns.filter((column) => !column.grace);
  for (const column of bar.columns) {
    const longest = Math.max(0, ...column.notes.map((note) => note.text.length));
    let width: number;
    if (column.grace) {
      width = longest + 1;
    } else {
      const next = timed.find((other) => other.start > column.start);
      const gap = (next ? next.start : Math.max(bar.duration, column.start)) - column.start;
      width = Math.max(1, Math.round(gap / TICKS_PER_COLUMN), longest + 1);
    }
    for (let line = 0; line < lineCount; line++) {
      const note = column.notes.find((candidate) => candidate.line === line);
      lines[line] += (note ? note.text : "").padEnd(width, "-");
    }
  }
  if (bar.columns.length === 0) {
    const empty = Math.max(1, Math.round(bar.duration / TICKS_PER_COLUMN));
    for (let line = 0; line < lineCount; line++) lines[line] += "-".repeat(empty);
  }
  // Room for the bar's number above it.
  const room = String(bar.number).length + 1;
  return lines.map((text) => text.padEnd(Math.max(room, text.length), "-"));
}

export interface AsciiTabInput {
  title: string | null;
  tuning: string | null;
  /** The lines' names, top first (see {@link lineNames}). */
  names: readonly string[];
  bars: readonly TabBar[];
  /** Characters a line may take; a bar wider than that goes alone. */
  width: number;
  /** Each sign's meaning; `null` for no legend. */
  legend: Readonly<Record<TabSign, string>> | null;
}

/** The whole text, ending with a newline. */
export function asciiTab(input: AsciiTabInput): string {
  const lineCount = input.names.length;
  const head = input.names.map((name) => `${name}|`);
  const indent = head.length > 0 ? head[0].length : 1;
  const out: string[] = [];
  if (input.title) out.push(input.title);
  if (input.tuning) out.push(input.tuning);
  if (out.length > 0) out.push("");

  let rows = [...head];
  let numbers = " ".repeat(indent);
  const flush = () => {
    if (numbers.trim() === "") return;
    out.push(numbers.trimEnd(), ...rows, "");
    rows = [...head];
    numbers = " ".repeat(indent);
  };
  for (const bar of input.bars) {
    const cells = barCells(bar, lineCount);
    const barWidth = (cells[0]?.length ?? 0) + 1;
    if (numbers.trim() !== "" && rows[0].length + barWidth > input.width) flush();
    numbers += String(bar.number).padEnd(barWidth, " ");
    rows = rows.map((row, line) => `${row}${cells[line]}|`);
  }
  flush();

  if (input.legend) {
    const used = new Set(input.bars.flatMap((bar) => bar.columns.flatMap((column) => column.notes.flatMap((note) => note.signs))));
    const legend = input.legend;
    const parts = TAB_SIGNS.filter((sign) => used.has(sign)).map((sign) => legend[sign]);
    if (parts.length > 0) out.push(parts.join(" · "));
  }
  while (out.length > 0 && out[out.length - 1] === "") out.pop();
  return `${out.join("\n")}\n`;
}
