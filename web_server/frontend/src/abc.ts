// ABC text (Roadmap-abc phase 4): what the server writes of a score or a
// lick, the names of what it leaves out, and pasted tunes.

import { t, type PlainKey } from "./i18n";
import { trackFileName } from "./save";

/** One kind of thing the tune doesn't have. */
export interface AbcLoss {
  name: string;
  count: number;
}

/** `GET /api/score/{id}/abc` and `GET /api/licks/abc`. */
export interface AbcText {
  text: string;
  losses: AbcLoss[];
}

/** The server's loss names. */
const LOSS_KEYS: Record<string, PlainKey> = {
  "tab": "abc.loss.tab",
  "tuning": "abc.loss.tuning",
  "capo (notes written as they sound)": "abc.loss.capo",
  "percussion track": "abc.loss.percussion",
  "bend": "abc.loss.bend",
  "slide": "abc.loss.slide",
  "hammer-on or pull-off": "abc.loss.hammer",
  "harmonic": "abc.loss.harmonic",
  "vibrato": "abc.loss.vibrato",
  "let ring": "abc.loss.letRing",
  "palm mute": "abc.loss.palmMute",
  "playing technique": "abc.loss.technique",
  "ghost note": "abc.loss.ghost",
  "notehead (dead notes written as pitched)": "abc.loss.notehead",
  "beat effect": "abc.loss.beatEffect",
  "mixer change": "abc.loss.mixer",
  "extra voice (bars)": "abc.loss.voice",
  "measure repeat sign": "abc.loss.measureRepeat",
  "grace note after a beat": "abc.loss.graceAfter",
  "articulation": "abc.loss.articulation",
  "ornament": "abc.loss.ornament",
  "\"To Coda\" sign": "abc.loss.toCoda",
  "tuplet out of range": "abc.loss.tuplet",
};

/** "Bend × 3"; a name this page doesn't know stays as the server sent it. */
export function lossLabel(loss: AbcLoss): string {
  const key = LOSS_KEYS[loss.name];
  return `${key ? t(key) : loss.name} × ${loss.count}`;
}

/** The losses on one line; `""` without any. */
export function lossSummary(losses: readonly AbcLoss[]): string {
  return losses.map(lossLabel).join(", ");
}

/** The link to a score as ABC: one track, or all of them (`null`). */
export function abcUrl(scoreId: string, track: number | null): string {
  const query = track === null ? "" : `?track=${track}`;
  return `/api/score/${scoreId}/abc${query}`;
}

export function lickAbcUrl(lickId: number): string {
  return `/api/licks/abc?id=${lickId}`;
}

/** The file name of a pasted tune: its first title's. */
export function pastedFileName(text: string): string {
  const title = text.match(/^T:(.*)$/m)?.[1].split("%")[0].trim() ?? "";
  return trackFileName(title || "pasted", "", "abc");
}
