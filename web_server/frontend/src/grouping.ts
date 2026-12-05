// Grouping lists by artist, artist › album or year: the library search
// (sorted by the server, `/api/search?group=`) and the Favorites page
// (sorted here).
//
// Pure functions only — no DOM — so they can be unit tested with vitest.
// `shell.ts` builds the group headers.

export type GroupBy = "none" | "artist" | "album" | "year";

export const PREF_SEARCH_GROUP = "searchGroup";
export const PREF_FAVORITES_GROUP = "favoritesGroup";

export function parseGroupBy(value: string | null): GroupBy {
  return value === "artist" || value === "album" || value === "year" ? value : "none";
}

/** What an item is grouped by: its sure MusicBrainz match's artist and
 * album names when it has them, else its own; the year is MusicBrainz's
 * only. */
export interface Groupable {
  artist: string | null;
  album?: string | null;
  mb_artist?: string | null;
  mb_album?: string | null;
  year?: number | null;
}

/** The names an item groups under. */
function groupArtist(item: Groupable): string | null {
  return item.mb_artist ?? item.artist;
}

function groupAlbum(item: Groupable): string | null | undefined {
  return item.mb_album ?? item.album;
}

export interface Group<Item> {
  key: string;
  label: string;
  items: Item[];
}

/** An item's group, as the server keys it (`""` for none; an album's key
 * is "artist␟album", U+001F between). */
export function groupKey(item: Groupable, by: GroupBy): string {
  const artist = groupArtist(item) ?? "";
  if (by === "artist") return artist;
  if (by === "album") return `${artist}\u001f${groupAlbum(item) ?? ""}`;
  if (by === "year") return item.year ? String(item.year) : "";
  return "";
}

/** A group's heading: "Metallica — Master of Puppets", "Unknown year"… */
export function groupLabel(item: Groupable, by: GroupBy): string {
  const artist = groupArtist(item)?.trim() || "Unknown artist";
  if (by === "artist") return artist;
  if (by === "album") return `${artist} — ${groupAlbum(item)?.trim() || "Unknown album"}`;
  if (by === "year") return item.year ? String(item.year) : "Unknown year";
  return "";
}

/** Runs of items with the same group, in their order (search results
 * come sorted by group). */
export function chunkGroups<Item extends Groupable>(items: Item[], by: GroupBy): Group<Item>[] {
  const groups: Group<Item>[] = [];
  for (const item of items) {
    const key = groupKey(item, by);
    const last = groups[groups.length - 1];
    if (last && last.key === key) last.items.push(item);
    else groups.push({ key, label: groupLabel(item, by), items: [item] });
  }
  return groups;
}

const byName = (left: string, right: string): number =>
  left.localeCompare(right, undefined, { sensitivity: "base", numeric: true });

/** A text field's order: A→Z, the empty ones last. */
function compareText(left: string | null | undefined, right: string | null | undefined): number {
  const first = left?.trim() ?? "";
  const second = right?.trim() ?? "";
  if (!first || !second) return Number(!first) - Number(!second);
  return byName(first, second);
}

/** The order of the groups: artist (then album) A→Z, years newest first;
 * the unknown ones last. */
function compareGroups(left: Groupable, right: Groupable, by: GroupBy): number {
  if (by === "year") {
    if (!left.year || !right.year) return Number(!left.year) - Number(!right.year);
    return right.year - left.year;
  }
  const artists = compareText(groupArtist(left), groupArtist(right));
  if (artists !== 0 || by === "artist") return artists;
  return compareText(groupAlbum(left), groupAlbum(right));
}

/** The items in groups, sorted; inside a group they keep their order. */
export function groupItems<Item extends Groupable>(items: Item[], by: GroupBy): Group<Item>[] {
  if (by === "none") return [{ key: "", label: "", items: [...items] }];
  // Array.prototype.sort is stable: equal groups keep their order.
  const sorted = [...items].sort((left, right) => compareGroups(left, right, by));
  return chunkGroups(sorted, by);
}
