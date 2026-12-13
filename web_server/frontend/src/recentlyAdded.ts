// Library › Recently added: the last files the index found, newest first
// (`/api/search?sort=added`), under a header per day they were added.
//
// No DOM — vitest runs it on Node.

/** How many files the list shows. */
export const RECENTLY_ADDED_LIMIT = 100;

/** The query of the list: every indexed file, newest first. */
export function recentlyAddedQuery(limit = RECENTLY_ADDED_LIMIT): string {
  return new URLSearchParams({ sort: "added", limit: String(limit) }).toString();
}

export interface DayLabels {
  today: string;
  yesterday: string;
  /** A file without a date (indexed before dates were kept, then lost). */
  undated: string;
  /** Another day, from its local midnight. */
  day(date: Date): string;
}

export interface DayGroup<Item> {
  /** `YYYY-MM-DD` (local), "" for the undated. */
  key: string;
  label: string;
  items: Item[];
}

function pad(value: number): string {
  return String(value).padStart(2, "0");
}

/** The local day of `date` as `YYYY-MM-DD`. */
export function dayKey(date: Date): string {
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

/** `items` (newest first) under their day, in their order; `now` tells
 * today and yesterday. */
export function groupByDay<Item extends { added_at?: number | null }>(
  items: readonly Item[],
  now: Date,
  labels: DayLabels,
): Array<DayGroup<Item>> {
  const today = dayKey(now);
  const yesterday = dayKey(new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1));
  const groups: Array<DayGroup<Item>> = [];
  for (const item of items) {
    const date = typeof item.added_at === "number" ? new Date(item.added_at * 1000) : null;
    const key = date ? dayKey(date) : "";
    let group = groups[groups.length - 1];
    if (!group || group.key !== key) {
      const label = !date
        ? labels.undated
        : key === today
        ? labels.today
        : key === yesterday
        ? labels.yesterday
        : labels.day(new Date(date.getFullYear(), date.getMonth(), date.getDate()));
      group = { key, label, items: [] };
      groups.push(group);
    }
    group.items.push(item);
  }
  return groups;
}

/** The new scores a toast tells of: added to those of the toast still
 * shown (one toast for batches close together). */
export function mergedNewCount(shown: number | null, added: number): number {
  return (shown ?? 0) + added;
}
