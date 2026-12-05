// Licks and riffs: bars of one track saved from the loop selection, listed
// in the Files dialog and opened with those bars looped.
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. `main.ts` renders them.

import { fileName, matchesText } from "./favorites";

export type LickKind = "lick" | "riff";
export type LickFilter = "all" | LickKind;

/** A saved lick or riff (`GET /api/licks`). */
export interface LickView {
  id: number;
  path: string;
  kind: LickKind;
  /** "" when the user gave none. */
  name: string;
  track: number;
  track_name: string;
  /** 0-based measure indexes. */
  first_bar: number;
  last_bar: number;
  /** The score's. */
  title: string;
  artist: string | null;
  /** The score's, from the library index when the file is in it. */
  album?: string | null;
  /** From the score's sure MusicBrainz match (year, length, the groups'
   * names). */
  year?: number | null;
  length_ms?: number | null;
  mb_artist?: string | null;
  mb_album?: string | null;
  /** The album whose cover the row shows (MusicBrainz), when known. */
  cover?: string;
  added_at: number;
  exists: boolean;
  can_find: boolean;
}

/** `POST /api/licks/add`'s body. */
export interface NewLick {
  path: string;
  track: number;
  first_bar: number;
  last_bar: number;
  kind: LickKind;
  name?: string;
}

export const PREF_LICKS_OPEN = "licksOpen";
/** As the server's. */
export const MAX_LICK_NAME_CHARS = 120;

const KIND_LABELS: Record<LickKind, string> = { lick: "Lick", riff: "Riff" };

export function kindLabel(kind: LickKind): string {
  return KIND_LABELS[kind];
}

/** "bar 5" / "bars 5–8" (0-based in, 1-based out). */
export function barsLabel(firstBar: number, lastBar: number): string {
  const first = Math.min(firstBar, lastBar) + 1;
  const last = Math.max(firstBar, lastBar) + 1;
  return first === last ? `bar ${first}` : `bars ${first}–${last}`;
}

/** A track's name, else "Track 3". */
export function trackLabel(name: string, index: number): string {
  return name.trim() || `Track ${index + 1}`;
}

/** The name a lick gets without one: "Lead · bars 5–8". */
export function defaultLickName(trackName: string, track: number, firstBar: number, lastBar: number): string {
  return `${trackLabel(trackName, track)} · ${barsLabel(firstBar, lastBar)}`;
}

/** A row's heading: its name, else the default one. */
export function lickTitle(lick: LickView): string {
  return lick.name.trim() || defaultLickName(lick.track_name, lick.track, lick.first_bar, lick.last_bar);
}

/** "Riff · Song — Artist · Lead, bars 5–8" (the place only when named). */
export function lickSubtitle(lick: LickView): string {
  const song = [lick.title.trim() || fileName(lick.path), lick.artist?.trim()].filter((part) => !!part).join(" — ");
  const parts = [kindLabel(lick.kind), song];
  if (lick.name.trim()) {
    parts.push(`${trackLabel(lick.track_name, lick.track)}, ${barsLabel(lick.first_bar, lick.last_bar)}`);
  }
  return parts.join(" · ");
}

export function filterLicks(licks: LickView[], filter: LickFilter): LickView[] {
  return filter === "all" ? licks : licks.filter((lick) => lick.kind === filter);
}

/** The licks and riffs matching `query` in what their row says, or by path. */
export function searchLicks(licks: LickView[], query: string): LickView[] {
  return licks.filter((lick) => matchesText(query, [lickTitle(lick), lickSubtitle(lick), lick.path].join(" ")));
}

/** What the empty list says. */
export function licksEmptyText(filter: LickFilter): string {
  if (filter === "lick") return "No licks yet";
  if (filter === "riff") return "No riffs yet";
  return "Loop some bars (Set loop), then ★ Save… to keep a lick or riff here";
}

/** Why Find can't run for a lick; `null` when it can. */
export function lickFindBlocker(lick: LickView): string | null {
  if (lick.exists) return "The file is where it was";
  if (!lick.can_find) return "Needs the library index and a fingerprint (the file was unreadable when saved)";
  return null;
}

/** The request saving `bars` of `track` in the score at `path`; a blank
 * name is left out (the server shows the default one). */
export function newLick(
  path: string,
  track: number,
  bars: { firstBar: number; lastBar: number },
  kind: LickKind,
  name: string,
): NewLick {
  const request: NewLick = {
    path,
    track,
    first_bar: Math.min(bars.firstBar, bars.lastBar),
    last_bar: Math.max(bars.firstBar, bars.lastBar),
    kind,
  };
  const trimmed = name.trim();
  if (trimmed) request.name = trimmed;
  return request;
}

/** Whether the rendered tracks are exactly the lick's one (then its loop
 * can be applied). */
export function showsOnlyTrack(renderedTracks: number[], track: number): boolean {
  return renderedTracks.length === 1 && renderedTracks[0] === track;
}
