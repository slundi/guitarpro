// A file's tracks moved or were removed by an edit written into it
// (Roadmap-web 22.1): what the page keeps by track index follows. A tab's
// shown tracks, setups, mix, chord alternatives and removed bass notes move
// to each track's new index; those of a removed track are dropped. Pure.

import type { BassRemoval } from "./bassRemoval";
import type { ChordPick } from "./chordAlternatives";
import type { ScoreTab, ViewState } from "./tabs";

/** For each track before the edit, its index after; `null`: removed. */
export type TrackRemap = ReadonlyArray<number | null>;

/** The remap of a reorder: `order[new] = old`. */
export function orderRemap(order: readonly number[]): TrackRemap {
  const remap: Array<number | null> = Array.from({ length: order.length }, () => null);
  order.forEach((old, position) => {
    if (old >= 0 && old < remap.length) remap[old] = position;
  });
  return remap;
}

/** Where track `index` went; `null`: removed, or not a track the remap knows. */
export function remapIndex(remap: TrackRemap, index: number): number | null {
  return remap[index] ?? null;
}

/** The shown tracks (`null`: all) after the edit; none left shown: all. */
export function remapShown(tracks: readonly number[] | null, remap: TrackRemap): number[] | null {
  if (!tracks) return null;
  const shown = tracks.flatMap((index) => {
    const moved = remapIndex(remap, index);
    return moved === null ? [] : [moved];
  });
  return shown.length > 0 ? shown : null;
}

/** A record by track index with its keys moved; removed tracks' left out. */
export function remapRecord<T>(record: Readonly<Record<string, T>>, remap: TrackRemap): Record<string, T> {
  const moved: Record<string, T> = {};
  for (const [key, value] of Object.entries(record)) {
    const index = Number(key);
    const to = Number.isInteger(index) ? remapIndex(remap, index) : null;
    if (to !== null) moved[String(to)] = value;
  }
  return moved;
}

/** The picks moved; a pick touching a removed track goes (its chord is
 * no longer whole). */
export function remapChordPicks(picks: readonly ChordPick[], remap: TrackRemap): ChordPick[] {
  return picks.flatMap((pick) => {
    const beats = pick.beats.map((rewrite) => ({ ...rewrite, at: { ...rewrite.at, track: remapIndex(remap, rewrite.at.track) } }));
    if (beats.some((rewrite) => rewrite.at.track === null)) return [];
    return [{ beats: beats.map((rewrite) => ({ ...rewrite, at: { ...rewrite.at, track: rewrite.at.track as number } })) }];
  });
}

export function remapBass(removals: readonly BassRemoval[], remap: TrackRemap): BassRemoval[] {
  return removals.flatMap((removal) => {
    const track = remapIndex(remap, removal.track);
    return track === null ? [] : [{ ...removal, track }];
  });
}

/** Lyrics shown from another track (target → source): both move; a pair
 * with a removed track goes. */
export function remapLyricSources(sources: ReadonlyMap<number, number>, remap: TrackRemap): Map<number, number> {
  const moved = new Map<number, number>();
  for (const [target, source] of sources) {
    const to = remapIndex(remap, target);
    const from = remapIndex(remap, source);
    if (to !== null && from !== null) moved.set(to, from);
  }
  return moved;
}

function remapView(view: ViewState, remap: TrackRemap): ViewState {
  return { ...view, chords: remapChordPicks(view.chords, remap), bass: remapBass(view.bass, remap) };
}

/** What of a tab changes with its file's tracks. */
export function remapTab(
  tab: Pick<ScoreTab, "tracks" | "setups" | "mix" | "view">,
  remap: TrackRemap,
): Pick<ScoreTab, "tracks" | "setups" | "mix" | "view"> {
  const setups = tab.setups ? remapRecord(tab.setups, remap) : null;
  return {
    tracks: remapShown(tab.tracks, remap),
    setups: setups && Object.keys(setups).length > 0 ? setups : null,
    mix: remapRecord(tab.mix, remap),
    view: tab.view ? remapView(tab.view, remap) : null,
  };
}

/** The remap of removing tracks `removed` from `count`: the others close up. */
export function removalRemap(count: number, removed: readonly number[]): TrackRemap {
  const gone = new Set(removed);
  let kept = 0;
  return Array.from({ length: count }, (_, index) => (gone.has(index) ? null : kept++));
}
