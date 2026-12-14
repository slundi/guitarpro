// Track effort (Roadmap-web 19.3): the fretting-hand effort of guitar and
// bass tracks, as the index stores it (search rows) and `/info` computes
// it at open (sidebar, timeline). The server derives the level (easy …
// very hard) from the score; here: badges, tooltips, the filter's choices
// and the timeline's per-bar colors.
//
// Pure functions (no DOM) so they can be unit tested.

import { t } from "./i18n";

export type EffortLevel = "easy" | "medium" | "hard" | "very_hard";

export const EFFORT_LEVELS: readonly EffortLevel[] = ["easy", "medium", "hard", "very_hard"];

/** What makes a track hard. */
export interface EffortDrivers {
  widest_span_mm: number;
  widest_span_frets: number;
  shifts_per_minute: number;
  /** Jumps over strings to the next picked notes, and double stops with
   * strings between, per minute. */
  skips_per_minute: number;
  /** Of the fretted shapes, the share with a barre (0–1). */
  barre_share: number;
  peak_notes_per_second: number;
  impossible_shapes: number;
}

export interface TrackEffort {
  /** The effort its hardest tenth of bars reach. */
  score: number;
  /** `null`: played on too few bars for a level. */
  level: EffortLevel | null;
  /** The bars it's played on. */
  bars: number;
  /** 0-based; `null` without one. */
  hardest_bar: number | null;
  hardest: number;
  drivers: EffortDrivers;
}

/** A bar's effort, for the timeline. */
export interface BarEffort {
  /** 1-based. */
  bar: number;
  effort: number;
  level: EffortLevel;
}

export function isEffortLevel(value: unknown): value is EffortLevel {
  return typeof value === "string" && (EFFORT_LEVELS as readonly string[]).includes(value);
}

/** A level as stored or chosen; "" (any) for anything else. */
export function parseEffortLevel(value: unknown): EffortLevel | "" {
  return isEffortLevel(value) ? value : "";
}

const LEVEL_NAMES = {
  easy: "effort.easy",
  medium: "effort.medium",
  hard: "effort.hard",
  very_hard: "effort.veryHard",
} as const;

/** "Easy", "Very hard". */
export function effortLevelName(level: EffortLevel): string {
  return t(LEVEL_NAMES[level]);
}

/** The "effort up to" filter's choice: "Effort ≤ medium"; very hard is
 * any track with a level. */
export function effortFilterLabel(level: EffortLevel): string {
  return level === "very_hard" ? t("effort.filter.any") : t("effort.filter.upTo", { level: effortLevelName(level).toLowerCase() });
}

/** One decimal. */
export function formatEffortValue(value: number): string {
  return Number.isFinite(value) ? value.toFixed(1) : "0.0";
}

/** What drives a track's effort, a line each; the stretch only when a
 * shape spans frets (not one finger at a time), the out-of-reach shapes
 * only when there are some. */
export function effortDriverLines(drivers: EffortDrivers): string[] {
  const lines: string[] = [];
  if (drivers.widest_span_frets > 0) {
    lines.push(t("effort.driver.stretch", { frets: drivers.widest_span_frets, mm: Math.round(drivers.widest_span_mm) }));
  }
  lines.push(
    t("effort.driver.shifts", { value: Math.round(drivers.shifts_per_minute) }),
    t("effort.driver.skips", { value: Math.round(drivers.skips_per_minute) }),
    t("effort.driver.barres", { percent: Math.round(Math.min(1, Math.max(0, drivers.barre_share)) * 100) }),
    t("effort.driver.peak", { value: formatEffortValue(drivers.peak_notes_per_second) }),
  );
  if (drivers.impossible_shapes > 0) lines.push(t("effort.driver.impossible", { count: drivers.impossible_shapes }));
  return lines;
}

/** A track's effort as a tooltip: its level and score, its hardest bar,
 * what drives it; `name` heads it when given. */
export function effortTitle(effort: TrackEffort, name?: string): string {
  const score = formatEffortValue(effort.score);
  const head = effort.level
    ? t("effort.title.level", { level: effortLevelName(effort.level), score })
    : t("effort.title.unrated", { bars: effort.bars, score });
  const lines = [name ? `${name}: ${head}` : head];
  if (effort.hardest_bar !== null) {
    lines.push(t("effort.title.hardest", { bar: effort.hardest_bar + 1, value: formatEffortValue(effort.hardest) }));
  }
  lines.push(...effortDriverLines(effort.drivers));
  return lines.join("\n");
}

export interface EffortBadge {
  level: EffortLevel;
  text: string;
  title: string;
}

/** A track's badge; none without a level. */
export function effortBadge(effort: TrackEffort | null | undefined, name?: string): EffortBadge | null {
  if (!effort?.level) return null;
  return { level: effort.level, text: effortLevelName(effort.level), title: effortTitle(effort, name) };
}

/** A track as search rows and the sidebar list it. */
export interface EffortfulTrack {
  index: number;
  name: string;
  effort?: TrackEffort | null;
}

function trackName(track: EffortfulTrack): string {
  return track.name.trim() || t("setups.track", { number: track.index + 1 });
}

/** A search row's badges: one per track with a level, in track order. */
export function hitEffortBadges(tracks: EffortfulTrack[]): EffortBadge[] {
  return tracks.flatMap((track) => {
    const badge = effortBadge(track.effort, trackName(track));
    return badge ? [badge] : [];
  });
}

/** The CSS variable of a level's color (theme.css). */
export function effortColorVar(level: EffortLevel): string {
  return `--effort-${level.replace("_", "-")}`;
}

/** A track's bar efforts by bar (1-based). */
export function barEffortIndex(bars: BarEffort[] | null | undefined): Map<number, BarEffort> {
  return new Map((bars ?? []).map((bar) => [bar.bar, bar]));
}

/** A timeline cell's hover line: "effort 3.2 (hard)". */
export function barEffortLabel(bar: BarEffort): string {
  return t("effort.bar", { value: formatEffortValue(bar.effort), level: effortLevelName(bar.level).toLowerCase() });
}
