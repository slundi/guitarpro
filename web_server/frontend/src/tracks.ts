// Track content indicators (Roadmap-web Part 10.1): icons beside each track
// name and a strip showing which measures the track plays.
//
// Pure functions only — no DOM, no alphaTab runtime — so they can be unit
// tested with vitest. `main.ts` renders them in the sidebar.

/** A track as `GET /api/score/:id/info` describes it. */
export interface TrackInfo {
  index: number;
  name: string;
  string_count: number;
  /** MIDI pitches, lowest string first. */
  tuning: number[];
  tuning_name: string | null;
  capo: number;
  is_percussion: boolean;
  has_tab: boolean;
  /** `null` when the file format's lyrics aren't read. */
  has_lyrics: boolean | null;
  /** `null` when the file format's chords aren't read. */
  has_chords: boolean | null;
  filled_measures: number;
  fill_ratio: number;
  /** Filled measures as inclusive 1-based ranges. */
  occupancy: [number, number][];
}

export type TrackIconKind = "lyrics" | "chords" | "tab" | "setup" | "drums";

export interface TrackIcon {
  kind: TrackIconKind;
  glyph: string;
  /** Tooltip. */
  title: string;
}

/** "78 %" for 0.78. */
export function formatPercent(ratio: number): string {
  const clamped = Number.isFinite(ratio) ? Math.min(1, Math.max(0, ratio)) : 0;
  return `${Math.round(clamped * 100)} %`;
}

/** Capo and tuning worth pointing out: a capo, or a tuning other than
 * standard (named or not). Empty when there's nothing to say. */
export function setupSummary(info: TrackInfo): string {
  if (!info.has_tab) return "";
  const parts: string[] = [];
  if (info.tuning_name !== "Standard") parts.push(info.tuning_name ?? "Custom tuning");
  if (info.capo > 0) parts.push(`Capo ${info.capo}`);
  return parts.join(" · ");
}

/** The icons shown beside a track's name, in display order. An indicator
 * the server can't tell (`null`) shows no icon. */
export function trackIcons(info: TrackInfo): TrackIcon[] {
  const icons: TrackIcon[] = [];
  if (info.has_lyrics === true) icons.push({ kind: "lyrics", glyph: "🎤", title: "Lyrics" });
  if (info.has_chords === true) icons.push({ kind: "chords", glyph: "🎸", title: "Chords" });
  if (info.has_tab) {
    const tuning = info.tuning_name ?? "Custom tuning";
    icons.push({
      kind: "tab",
      glyph: "🎼",
      title: `Tab · ${info.string_count} strings · ${tuning}`,
    });
  }
  const setup = setupSummary(info);
  if (setup) icons.push({ kind: "setup", glyph: "⚙", title: setup });
  if (info.is_percussion) icons.push({ kind: "drums", glyph: "🥁", title: "Drums" });
  return icons;
}

/** A filled run of measures, placed on the strip in percent of its width. */
export interface StripSegment {
  first: number;
  last: number;
  left: number;
  width: number;
}

/** The strip's filled segments for a song of `measureCount` measures.
 * Ranges past the song are clipped; none for a song without measures. */
export function occupancySegments(
  occupancy: [number, number][],
  measureCount: number,
): StripSegment[] {
  if (!(measureCount > 0)) return [];
  const segments: StripSegment[] = [];
  for (const [rawFirst, rawLast] of occupancy) {
    const first = Math.max(1, rawFirst);
    const last = Math.min(measureCount, rawLast);
    if (last < first) continue;
    segments.push({
      first,
      last,
      left: ((first - 1) / measureCount) * 100,
      width: ((last - first + 1) / measureCount) * 100,
    });
  }
  return segments;
}

/** The 1-based measure under a point `fraction` (0–1) along the strip. */
export function measureAtFraction(fraction: number, measureCount: number): number {
  if (!(measureCount > 0)) return 1;
  const clamped = Number.isFinite(fraction) ? Math.min(1, Math.max(0, fraction)) : 0;
  return Math.min(measureCount, Math.floor(clamped * measureCount) + 1);
}

/** "1–32, 57–64" (single measures as "7"). */
export function formatRanges(occupancy: [number, number][]): string {
  return occupancy
    .map(([first, last]) => (first === last ? `${first}` : `${first}–${last}`))
    .join(", ");
}

/** The strip's tooltip. */
export function stripTitle(info: TrackInfo, measureCount: number): string {
  if (info.filled_measures === 0) return "Plays no measure";
  const head = `Plays ${formatPercent(info.fill_ratio)} of the song`;
  const count = measureCount > 0 ? ` (${info.filled_measures}/${measureCount} bars)` : "";
  return `${head}${count}: bars ${formatRanges(info.occupancy)}`;
}

/** A track that plays nothing (for "Hide empty tracks"). */
export function isEmptyTrack(info: TrackInfo): boolean {
  return info.filled_measures === 0;
}

/** The info of the track at `index`, if the server sent it. */
export function infoForTrack(infos: TrackInfo[], index: number): TrackInfo | undefined {
  return infos.find((info) => info.index === index);
}
