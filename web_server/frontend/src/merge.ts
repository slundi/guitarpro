// Merging two tracks into a new one (lead + solo/intro), Roadmap-web Part
// 13 › Merge tracks. The server's preview tells, bar by bar, which of the
// two tracks plays; where both do (a clash) the first track wins unless the
// user picks the second or both (as voices, where the format holds them).
// The new track is written into the file, appended, and shown right after
// the first track (view order); the two originals are muted in the tab.
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. `mergeView.ts` draws the bar and the preview row.

/** Which track a bar of the merged track takes. */
export type Take = "first" | "second" | "both";

/** One bar of the server's preview. */
export interface PreviewBar {
  first: boolean;
  second: boolean;
  /** Both fit as voices of one bar in the file's format. */
  both_fit: boolean;
  /** The second track's notes no string of the first's instrument plays. */
  out_of_range: number;
}

export interface MergePreview {
  bars: PreviewBar[];
  /** The second track's notes move to the first track's strings. */
  refret: boolean;
  voice_limit: number;
  /** The file's extension: written again in that format. */
  format: string;
  /** Writing it again loses layout, assets or styles (GP7, MuseScore). */
  lossy: boolean;
  /** The default name of the new track. */
  name: string;
}

/** What the merge makes (told by the check and by the save). */
export interface MergeDone {
  track: number;
  name: string;
  dropped_notes: number;
  untied_notes: number;
  shared_channel: boolean;
}

/** What the server answers once saved. */
export interface MergeSaved extends MergeDone {
  backup: boolean;
  warnings?: string[];
}

/** By bar (0-based): the takes chosen (the defaults left out). */
export type Choices = ReadonlyMap<number, Take>;

export function isClash(bar: PreviewBar): boolean {
  return bar.first && bar.second;
}

/** The take without a choice: the second track only where the first is
 * silent. */
export function defaultTake(bar: PreviewBar): Take {
  return bar.second && !bar.first ? "second" : "first";
}

export function takeOf(preview: MergePreview, choices: Choices, index: number): Take {
  const bar = preview.bars[index];
  if (!bar) return "first";
  return choices.get(index) ?? defaultTake(bar);
}

/** The take after `current` on a click: first → second → both (where
 * they fit) → first. */
export function nextTake(bar: PreviewBar, current: Take): Take {
  if (current === "first") return "second";
  if (current === "second" && bar.both_fit) return "both";
  return "first";
}

/** `choices` with `take` on the clashing bars among `bars` (`both` only
 * where it fits); a take back to its default is dropped. */
export function withTake(preview: MergePreview, choices: Choices, bars: readonly number[], take: Take): Map<number, Take> {
  const next = new Map(choices);
  for (const index of bars) {
    const bar = preview.bars[index];
    if (!bar || !isClash(bar) || (take === "both" && !bar.both_fit)) continue;
    if (take === defaultTake(bar)) next.delete(index);
    else next.set(index, take);
  }
  return next;
}

/** The bars of the section holding `bar` (0-based, inclusive): the form
 * analysis' section (`spans`), else from the marker at or before it to the
 * next one (`markers`, by bar), else the run of clashes around it. */
export function sectionOf(
  preview: MergePreview,
  bar: number,
  spans: ReadonlyArray<{ first: number; last: number }>,
  markers: ReadonlyArray<string | null>,
): { first: number; last: number } {
  const span = spans.find((candidate) => bar >= candidate.first && bar <= candidate.last);
  if (span) return { first: span.first, last: span.last };
  if (markers.some(Boolean)) {
    let first = bar;
    while (first > 0 && !markers[first]) first--;
    let last = bar;
    while (last + 1 < preview.bars.length && !markers[last + 1]) last++;
    return { first, last };
  }
  const clash = (index: number): boolean => Boolean(preview.bars[index] && isClash(preview.bars[index]));
  let first = bar;
  while (first > 0 && clash(first - 1)) first--;
  let last = bar;
  while (last + 1 < preview.bars.length && clash(last + 1)) last++;
  return { first, last };
}

/** How a bar of the preview row looks. */
export interface PreviewCell {
  /** `empty`: neither plays; `one`: one of them; `clash`: both. */
  kind: "empty" | "one" | "clash";
  take: Take;
  /** The bar takes notes of the second track that no string plays. */
  outOfRange: boolean;
}

export function previewCell(preview: MergePreview, choices: Choices, index: number): PreviewCell {
  const bar = preview.bars[index];
  if (!bar) return { kind: "empty", take: "first", outOfRange: false };
  const take = takeOf(preview, choices, index);
  const kind = isClash(bar) ? "clash" : bar.first || bar.second ? "one" : "empty";
  const outOfRange = take !== "first" && bar.second && bar.out_of_range > 0;
  return { kind, take, outOfRange };
}

/** "A", "B", "A+B": what a clashing bar takes. */
export function takeLetters(take: Take): string {
  return take === "first" ? "A" : take === "second" ? "B" : "A+B";
}

/** The choices the server is sent (the bars that don't take their default). */
export function requestTakes(preview: MergePreview, choices: Choices): Array<{ bar: number; take: Take }> {
  return [...choices.entries()]
    .filter(([index, take]) => preview.bars[index] !== undefined && take !== defaultTake(preview.bars[index]))
    .sort(([left], [right]) => left - right)
    .map(([bar, take]) => ({ bar, take }));
}

export interface MergeSummary {
  /** Bars only the first track plays. */
  firstOnly: number;
  secondOnly: number;
  /** Bars both play, and how they're taken. */
  clashes: number;
  clashFirst: number;
  clashSecond: number;
  clashBoth: number;
  /** Notes of the second track left out (no string plays them), in the
   * bars that take it. */
  outOfRange: number;
}

export function mergeSummary(preview: MergePreview, choices: Choices): MergeSummary {
  const summary: MergeSummary = {
    firstOnly: 0,
    secondOnly: 0,
    clashes: 0,
    clashFirst: 0,
    clashSecond: 0,
    clashBoth: 0,
    outOfRange: 0,
  };
  preview.bars.forEach((bar, index) => {
    const take = takeOf(preview, choices, index);
    if (take !== "first" && bar.second) summary.outOfRange += bar.out_of_range;
    if (!isClash(bar)) {
      if (bar.first) summary.firstOnly++;
      else if (bar.second) summary.secondOnly++;
      return;
    }
    summary.clashes++;
    if (take === "first") summary.clashFirst++;
    else if (take === "second") summary.clashSecond++;
    else summary.clashBoth++;
  });
  return summary;
}

/** `order` (track indexes, as shown) with the new track `merged` right
 * after `first` (or last, without `first`). */
export function orderWithMerged(order: readonly number[], first: number, merged: number): number[] {
  const rest = order.filter((index) => index !== merged);
  const at = rest.indexOf(first);
  if (at < 0) return [...rest, merged];
  return [...rest.slice(0, at + 1), merged, ...rest.slice(at + 1)];
}

/** The tracks the pickers offer first: the first two pitched tracks in
 * view order (`drums`: the drum tracks). */
export function initialPair(order: readonly number[], drums: ReadonlySet<number>): { first: number; second: number } | null {
  const pitched = order.filter((index) => !drums.has(index));
  if (pitched.length < 2) return null;
  return { first: pitched[0], second: pitched[1] };
}
