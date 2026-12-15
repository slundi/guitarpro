// The bands' gigs (Part 21.7): the set list in order — the band's songs and
// breaks — its totals against the target, and the printed list.
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. `gigsPage.ts` renders them.

import { type BandSong, type SongStatus, SONG_STATUSES } from "./bands";
import { fold } from "./grouping";

export type GigEntry =
  | { kind: "song"; song: number }
  | { kind: "break"; length_s: number; label: string };

/** `GET /api/gigs`. */
export interface Gig {
  id: number;
  band: number;
  venue: string;
  /** `YYYY-MM-DD`, and `HH:MM` or "". */
  date: string;
  time: string;
  /** The slot, breaks included, in seconds. */
  target_s: number | null;
  entries: GigEntry[];
}

/** A song's length as the band plays it: typed, else MusicBrainz's. */
export function songLength(song: BandSong | undefined): number | null {
  return song?.length_s ?? song?.mb_length_s ?? null;
}

// ── Lengths ──────────────────────────────────────────────────────────────────

const pad = (value: number): string => String(value).padStart(2, "0");

/** "5:40", "1:24:30" (seconds rounded). */
export function formatLength(seconds: number): string {
  const whole = Math.max(0, Math.round(seconds));
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor((whole % 3600) / 60);
  const rest = whole % 60;
  return hours > 0 ? `${hours}:${pad(minutes)}:${pad(rest)}` : `${minutes}:${pad(rest)}`;
}

/** A target or a break as typed back: minutes under an hour ("45"), else
 * hours and minutes ("1:30"); seconds rounded up. */
export function formatHours(seconds: number): string {
  const minutes = Math.ceil(Math.max(0, seconds) / 60);
  return minutes < 60 ? String(minutes) : `${Math.floor(minutes / 60)}:${pad(minutes % 60)}`;
}

/** A gig-scale time: "29 min", "1 h 30", "2 h" (seconds rounded up). */
export function formatSpan(seconds: number): string {
  const minutes = Math.ceil(Math.max(0, seconds) / 60);
  if (minutes < 60) return `${minutes} min`;
  const rest = minutes % 60;
  return rest === 0 ? `${minutes / 60} h` : `${Math.floor(minutes / 60)} h ${pad(rest)}`;
}

/** A song's length as typed: "5:40", "1:02:03", or whole minutes ("5");
 * `null` for nothing typed, `undefined` when it can't be read. */
export function parseLength(text: string): number | null | undefined {
  const typed = text.trim();
  if (typed === "") return null;
  if (!/^\d+(:\d{1,2}){0,2}$/u.test(typed)) return undefined;
  const parts = typed.split(":").map(Number);
  if (parts.slice(1).some((part) => part >= 60)) return undefined;
  const seconds = parts.length === 1 ? parts[0] * 60 : parts.reduce((total, part) => total * 60 + part, 0);
  return seconds > 0 ? seconds : undefined;
}

/** A target or a break as typed: minutes ("90") or hours and minutes
 * ("1:30"); `null` for nothing typed, `undefined` when it can't be read. */
export function parseHours(text: string): number | null | undefined {
  const typed = text.trim();
  if (typed === "") return null;
  const match = /^(\d+)(?::(\d{1,2}))?$/u.exec(typed);
  if (!match) return undefined;
  const [hours, minutes] = match[2] === undefined ? [0, Number(match[1])] : [Number(match[1]), Number(match[2])];
  if (match[2] !== undefined && minutes >= 60) return undefined;
  const seconds = (hours * 60 + minutes) * 60;
  return seconds > 0 ? seconds : undefined;
}

// ── Totals ───────────────────────────────────────────────────────────────────

export interface Totals {
  /** Known seconds, and how many songs have no length. */
  seconds: number;
  unknown: number;
  songs: number;
}

export interface GigTotals {
  /** The songs between breaks. */
  sets: Totals[];
  /** Everything, breaks included; the songs alone. */
  total: Totals;
  music: Totals;
}

/** The set list's totals; a song gone from `songs` counts as unknown. */
export function gigTotals(entries: readonly GigEntry[], songs: ReadonlyMap<number, BandSong>): GigTotals {
  const empty = (): Totals => ({ seconds: 0, unknown: 0, songs: 0 });
  const sets: Totals[] = [empty()];
  const total = empty();
  const music = empty();
  for (const entry of entries) {
    if (entry.kind === "break") {
      total.seconds += entry.length_s;
      sets.push(empty());
      continue;
    }
    const length = songLength(songs.get(entry.song));
    for (const sum of [sets[sets.length - 1], total, music]) {
      sum.songs += 1;
      if (length === null) sum.unknown += 1;
      else sum.seconds += length;
    }
  }
  return { sets: sets.filter((set) => set.songs > 0), total, music };
}

/** `entries` with the one at `from` put at `to`. */
export function moveEntry<Entry>(entries: readonly Entry[], from: number, to: number): Entry[] {
  const moved = [...entries];
  if (from < 0 || from >= moved.length) return moved;
  const [entry] = moved.splice(from, 1);
  moved.splice(Math.max(0, Math.min(to, moved.length)), 0, entry);
  return moved;
}

// ── The list of gigs ─────────────────────────────────────────────────────────

/** A day as `YYYY-MM-DD`, in local time. */
export function isoDay(day: Date): string {
  return `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
}

/** The gigs from `today` on, soonest first, and the others, latest first. */
export function splitGigs(gigs: readonly Gig[], today: string): { upcoming: Gig[]; past: Gig[] } {
  const key = (gig: Gig): string => `${gig.date} ${gig.time}`;
  const sorted = [...gigs].sort((left, right) => key(left).localeCompare(key(right)) || left.id - right.id);
  return {
    upcoming: sorted.filter((gig) => gig.date >= today),
    past: sorted.filter((gig) => gig.date < today).reverse(),
  };
}

/** The band's songs to pick from: approved first, then in the statuses'
 * order, each by title. */
export function songChoices(songs: readonly BandSong[], band: number): BandSong[] {
  const rank = (status: SongStatus): number => {
    const order: readonly SongStatus[] = ["approved", ...SONG_STATUSES.filter((other) => other !== "approved")];
    return order.indexOf(status);
  };
  return songs
    .filter((song) => song.band === band)
    .sort((left, right) => rank(left.status) - rank(right.status) || fold(left.title).localeCompare(fold(right.title)));
}

// ── Printing ─────────────────────────────────────────────────────────────────

export interface PrintTexts {
  /** The page's title, and its second line (date, time). */
  title: string;
  when: string;
  /** "Break", a break with no name. */
  breakLabel: string;
  /** "Set 1"… */
  set(number: number): string;
  total: string;
  target: string;
  unknown(count: number): string;
}

function escape(text: string): string {
  return text.replace(/[&<>"']/gu, (char) => `&#${char.charCodeAt(0)};`);
}

/** A total, with "+ 2 ?" for the songs without a length. */
function totalText(sum: Totals, texts: PrintTexts): string {
  return sum.unknown > 0 ? `${formatSpan(sum.seconds)} ${texts.unknown(sum.unknown)}` : formatSpan(sum.seconds);
}

/** The set list as a page to print: big type, a line per song, the breaks
 * between the sets with each set's total, the whole against the target. */
export function printPage(gig: Gig, songs: ReadonlyMap<number, BandSong>, texts: PrintTexts): string {
  const totals = gigTotals(gig.entries, songs);
  const rows: string[] = [];
  let number = 0;
  let set = 0;
  // A total under each set, when there are several.
  const setLine = (): void => {
    const sum = totals.sets[set];
    if (sum && totals.sets.length > 1) rows.push(`<li class="set">${escape(texts.set(set + 1))} · ${escape(totalText(sum, texts))}</li>`);
    set += 1;
  };
  gig.entries.forEach((entry, index) => {
    if (entry.kind === "break") {
      if (number > 0 && gig.entries[index - 1]?.kind === "song") setLine();
      const label = entry.label || texts.breakLabel;
      rows.push(`<li class="break">${escape(label)} · ${formatSpan(entry.length_s)}</li>`);
      return;
    }
    number += 1;
    const song = songs.get(entry.song);
    const length = songLength(song);
    const title = song ? escape(song.title) + (song.artist ? ` <small>${escape(song.artist)}</small>` : "") : "?";
    rows.push(`<li class="song"><span class="n">${number}</span><span class="t">${title}</span><span class="l">${length === null ? "?" : formatLength(length)}</span></li>`);
  });
  if (gig.entries[gig.entries.length - 1]?.kind === "song") setLine();
  const target = gig.target_s === null ? "" : ` · ${escape(texts.target)} ${formatSpan(gig.target_s)}`;
  return `<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>${escape(texts.title)}</title>
<style>
  body { font-family: system-ui, sans-serif; color: #000; background: #fff; margin: 1.2cm; }
  h1 { font-size: 22pt; margin: 0; }
  .when { font-size: 13pt; margin: 2pt 0 14pt; color: #333; }
  ol { list-style: none; padding: 0; margin: 0; }
  .song { display: flex; align-items: baseline; gap: 10pt; font-size: 20pt; padding: 3pt 0; border-bottom: 0.5pt solid #ccc; break-inside: avoid; }
  .n { width: 1.6em; text-align: right; color: #555; font-variant-numeric: tabular-nums; }
  .t { flex: 1; }
  .t small { font-size: 12pt; color: #555; }
  .l { font-size: 13pt; color: #333; font-variant-numeric: tabular-nums; }
  .break { margin: 10pt 0; padding: 4pt; font-size: 14pt; text-align: center; border: 1pt dashed #777; }
  .set { font-size: 11pt; color: #444; text-align: right; padding: 2pt 0 6pt; }
  .total { margin-top: 12pt; font-size: 13pt; }
</style></head>
<body>
<h1>${escape(texts.title)}</h1>
<p class="when">${escape(texts.when)}</p>
<ol>${rows.join("")}</ol>
<p class="total">${escape(texts.total)} ${escape(totalText(totals.total, texts))}${target}</p>
</body></html>`;
}
