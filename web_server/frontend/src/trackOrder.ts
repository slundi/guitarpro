// The order a score's tracks are shown in (Part 13.2): view only, kept per
// file on the server as [{ index, name }]. Pure: finding the saved order's
// tracks again in the score, moving one, sorting tracks by it.

export interface OrderedTrack {
  index: number;
  name: string;
}

/** The order as track indexes, first shown first; `null`: the file's. */
export type TrackOrder = number[] | null;

/** The file's order for `count` tracks. */
export function fileOrder(count: number): number[] {
  return Array.from({ length: count }, (_, index) => index);
}

/** Whether `order` is just the file's. */
export function isFileOrder(order: readonly number[]): boolean {
  return order.every((index, position) => index === position);
}

/** The saved order over the score's tracks (named `names`): each entry's
 * track found by index and name, else by name (the file's tracks were
 * reordered), else by index (renamed); tracks it doesn't name follow in the
 * file's order. `null` when it's the file's order. */
export function resolveOrder(saved: readonly OrderedTrack[] | null, names: readonly string[]): TrackOrder {
  if (!saved || saved.length === 0) return null;
  const used = new Set<number>();
  const order: number[] = [];
  for (const entry of saved) {
    const name = entry.name.trim();
    let found = names[entry.index]?.trim() === name && !used.has(entry.index) ? entry.index : -1;
    if (found < 0 && name) found = names.findIndex((candidate, index) => !used.has(index) && candidate.trim() === name);
    if (found < 0 && entry.index < names.length && !used.has(entry.index)) found = entry.index;
    if (found < 0) continue;
    used.add(found);
    order.push(found);
  }
  for (let index = 0; index < names.length; index++) {
    if (!used.has(index)) order.push(index);
  }
  return isFileOrder(order) ? null : order;
}

/** `order` with the track at position `from` moved to position `to`. */
export function moveTrack(order: readonly number[], from: number, to: number): number[] {
  const moved = [...order];
  if (from < 0 || from >= moved.length) return moved;
  const [track] = moved.splice(from, 1);
  moved.splice(Math.max(0, Math.min(to, moved.length)), 0, track);
  return moved;
}

/** `tracks` sorted by `order` (the file's order without one). */
export function inOrder<T extends { index: number }>(tracks: readonly T[], order: TrackOrder): T[] {
  if (!order) return [...tracks].sort((left, right) => left.index - right.index);
  const position = new Map(order.map((index, at) => [index, at]));
  return [...tracks].sort((left, right) => (position.get(left.index) ?? left.index) - (position.get(right.index) ?? right.index));
}

/** What the server keeps for `order`. */
export function savedOrder(order: readonly number[], names: readonly string[]): OrderedTrack[] {
  return order.map((index) => ({ index, name: names[index]?.trim() ?? "" }));
}
