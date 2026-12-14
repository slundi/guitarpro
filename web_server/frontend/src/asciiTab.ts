// A track as ASCII tab: the selected bars copied (Roadmap-web 20.2), or the
// whole track exported (20.7). Pure functions over the fields of alphaTab's
// model they read (so the view's transposition and changed chords are kept),
// no DOM.
//
//   Demo — Artist · Rhythm Guitar · bars 2–3
//   Capo 2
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
// left out. Tied notes aren't written again. A bar with a repeat-bar sign
// (%) is written as the bar it repeats. Lines wrap between bars.
//
// The tuning has no line of its own: each string's name starts its line.
//
// A whole track also gets its opening tempo and time signature, its
// sections (each starts a new system), repeats, endings and changes above
// the bars, and its silent stretches shortened:
//
//   Demo — Artist · Rhythm Guitar
//   ♩=120 · 4/4
//
//   [Intro]
//            1.  x3 2. ♩=90
//     1      2      3       4–8: rest
//   e|:-----|-----:|-------|----------|

import type { BarRange } from "./practice";
import { type TimelineMasterBar, headerBars } from "./timeline";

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
const REPEATS_ONE_BAR = 1; // SimileMark.Simple
const REPEATS_TWO_BARS = [2, 3]; // SimileMark.FirstOfDouble, SecondOfDouble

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
  /** A repeat-bar sign (%, over one or two bars). */
  simileMark?: number;
  previousBar?: BarLike | null;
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
  /** No note at all, tied ones included. */
  silent: boolean;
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

/** The bar whose notes are played in `bar`: itself, or the one its
 * repeat-bar sign stands for. */
function playedBar(bar: BarLike): BarLike {
  let played = bar;
  for (;;) {
    const mark = played.simileMark ?? 0;
    const back = mark === REPEATS_ONE_BAR
      ? played.previousBar
      : REPEATS_TWO_BARS.includes(mark)
        ? played.previousBar?.previousBar
        : null;
    if (!back) return played;
    played = back;
  }
}

/** `bars` as columns of notes, every voice together. */
export function tabBars(bars: readonly BarLike[], lineCount: number): TabBar[] {
  return bars.map((bar) => {
    const { voices } = playedBar(bar);
    const columns = new Map<string, TabColumn>();
    for (const voice of voices) {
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
    return {
      number: bar.masterBar.index + 1,
      duration: bar.masterBar.calculateDuration(),
      columns: ordered,
      silent: voices.every((voice) => voice.beats.every((beat) => beat.notes.length === 0)),
    };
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

/** "Capo 2"; `null` without one. (The tuning is in front of the lines.) */
export function capoLine(capo: number, label: string): string | null {
  return capo > 0 ? `${label} ${capo}` : null;
}

/** "Song — Artist · Lead · bars 5–8"; blank parts left out, and the bars
 * for a whole track (`null`). */
export function tabTitle(title: string, artist: string, trackName: string, bars: BarRange | null): string {
  const song = [title.trim(), artist.trim()].filter((part) => part !== "").join(" — ");
  let where = "";
  if (bars) where = bars.firstBar === bars.lastBar ? `bar ${bars.firstBar + 1}` : `bars ${bars.firstBar + 1}–${bars.lastBar + 1}`;
  return [song, trackName.trim(), where].filter((part) => part !== "").join(" · ");
}

// ── The whole track's signs ──────────────────────────────────────────────────

/** What a whole track shows around one bar. */
export interface BarSigns {
  /** The section starting here. */
  section: string | null;
  /** Above the bar: its ending, a new time signature or tempo. */
  above: string;
  repeatStart: boolean;
  /** Times played, where a repeat sign closes the bar. */
  repeatEnd: number | null;
}

export interface SignsScore {
  tempo: number;
  masterBars: readonly TimelineMasterBar[];
}

/** "♩=120 · 4/4": how the score starts; `null` without a bar. */
export function openingLine(score: SignsScore): string | null {
  const first = score.masterBars[0];
  return first ? `♩=${openingTempo(score)} · ${first.timeSignatureNumerator}/${first.timeSignatureDenominator}` : null;
}

function openingTempo(score: SignsScore): number {
  return Math.round(score.masterBars[0]?.tempoAutomations[0]?.value ?? score.tempo);
}

/** Every bar's signs. The opening tempo and time signature are left to
 * {@link openingLine}; a bar whose tempo moves shows where from and to. */
export function barSigns(score: SignsScore): BarSigns[] {
  const header = headerBars({ tempo: score.tempo, tracks: [], masterBars: score.masterBars });
  let tempo = openingTempo(score);
  return header.map((bar, index): BarSigns => {
    const above: string[] = [];
    const previous = header[index - 1];
    const endingStarts = !previous || previous.repeatEnd !== null || previous.endings.join() !== bar.endings.join();
    if (bar.endings.length > 0 && endingStarts) above.push(bar.endings.map((ending) => `${ending}.`).join(""));
    if (bar.timeSignature !== null && index > 0) above.push(bar.timeSignature);
    const tempos = score.masterBars[index].tempoAutomations.map((change) => Math.round(change.value));
    if (tempos.some((value) => value !== tempo)) {
      const last = tempos[tempos.length - 1];
      above.push(tempos[0] === last ? `♩=${last}` : `♩=${tempos[0]}→${last}`);
      tempo = last;
    }
    return {
      section: bar.marker?.replace(/\s+/g, " ") ?? null,
      above: above.join(" "),
      repeatStart: bar.repeatStart,
      repeatEnd: bar.repeatEnd,
    };
  });
}

/** Bars drawn as one: several only for a silent stretch (inclusive). */
interface BarSpan {
  first: number;
  last: number;
}

/** `bars` one by one, but a stretch of silent ones with nothing shown in
 * between (section, repeat, change) together. */
function barSpans(bars: readonly TabBar[], signs: readonly BarSigns[]): BarSpan[] {
  const spans: BarSpan[] = [];
  bars.forEach((bar, index) => {
    const open = spans[spans.length - 1];
    const here = signs[index];
    const joins = open !== undefined && bar.silent && bars[index - 1].silent
      && signs[index - 1]?.repeatEnd == null
      && here !== undefined && here.section === null && here.above === "" && !here.repeatStart;
    if (joins) open.last = index;
    else spans.push({ first: index, last: index });
  });
  return spans;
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
  return lines;
}

/** A bar, or a silent stretch, ready to be put on a system. */
interface DrawnBar {
  section: string | null;
  /** Over the bar, as wide as it: its signs, then its number. */
  above: string;
  number: string;
  /** Each line's text, the closing "|" included. */
  lines: string[];
}

function drawBar(input: AsciiTabInput, span: BarSpan): DrawnBar {
  const bar = input.bars[span.first];
  const lineCount = input.names.length;
  const signs = input.track?.signs[span.first];
  const repeatEnd = input.track?.signs[span.last]?.repeatEnd ?? null;
  const times = repeatEnd !== null && repeatEnd > 2 ? `x${repeatEnd}` : "";
  const over = signs?.above ?? "";

  const silentRun = span.last > span.first;
  const number = silentRun ? `${bar.number}–${input.bars[span.last].number}: ${input.track?.rest ?? ""}` : String(bar.number);
  const cells = silentRun ? Array.from({ length: lineCount }, () => "-") : barCells(bar, lineCount);
  const opening = signs?.repeatStart ? ":" : "";
  const closing = repeatEnd !== null ? ":" : "";
  // Room for what's written above the bar.
  const room = Math.max(number.length + 1, [over, times].filter((part) => part !== "").join(" ").length);
  const lines = cells.map((text) => `${(opening + text).padEnd(room - closing.length, "-")}${closing}|`);
  const width = lines[0]?.length ?? room + 1;
  return {
    section: signs?.section ?? null,
    above: `${over.padEnd(width - 1 - times.length, " ")}${times} `,
    number: number.padEnd(width, " "),
    lines,
  };
}

export interface AsciiTabInput {
  /** The lines before the tab (title, capo…); blank ones left out. */
  header: readonly (string | null)[];
  /** The lines' names, top first (see {@link lineNames}). */
  names: readonly string[];
  bars: readonly TabBar[];
  /** Characters a line may take; a bar wider than that goes alone. */
  width: number;
  /** Each sign's meaning; `null` for no legend. */
  legend: Readonly<Record<TabSign, string>> | null;
  /** For a whole track: each bar's signs, and the word for a silent
   * stretch ("rest"), which is then shortened. */
  track?: { signs: readonly BarSigns[]; rest: string };
}

/** The whole text, ending with a newline. */
export function asciiTab(input: AsciiTabInput): string {
  const head = input.names.map((name) => `${name}|`);
  const indent = head.length > 0 ? head[0].length : 1;
  const out = input.header.filter((line): line is string => line !== null && line !== "");
  if (out.length > 0) out.push("");

  let system: DrawnBar[] = [];
  let used = indent;
  const flush = () => {
    if (system.length === 0) return;
    const { section } = system[0];
    if (section !== null) out.push(`[${section}]`);
    for (const row of [system.map((bar) => bar.above), system.map((bar) => bar.number)]) {
      const text = row.join("");
      if (text.trim() !== "") out.push(`${" ".repeat(indent)}${text}`.trimEnd());
    }
    out.push(...head.map((name, line) => name + system.map((bar) => bar.lines[line]).join("")), "");
    system = [];
    used = indent;
  };
  const spans = input.track
    ? barSpans(input.bars, input.track.signs)
    : input.bars.map((_, index): BarSpan => ({ first: index, last: index }));
  for (const span of spans) {
    const bar = drawBar(input, span);
    if (bar.section !== null || used + bar.number.length > input.width) flush();
    system.push(bar);
    used += bar.number.length;
  }
  flush();

  if (input.legend) {
    const signs = new Set(input.bars.flatMap((bar) => bar.columns.flatMap((column) => column.notes.flatMap((note) => note.signs))));
    const legend = input.legend;
    const parts = TAB_SIGNS.filter((sign) => signs.has(sign)).map((sign) => legend[sign]);
    if (parts.length > 0) out.push(parts.join(" · "));
  }
  while (out.length > 0 && out[out.length - 1] === "") out.pop();
  return `${out.join("\n")}\n`;
}
