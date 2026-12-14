// Grouping lists by artist, artist › album or year: the library search
// (sorted and keyed by the server, `/api/search?group=`) and the Favorites
// page (sorted and keyed here, by the same rules). Every spelling of a name
// is one group ("Iron Maiden", "iron maiden"), named by the most written.
//
// Pure functions only — no DOM — so they can be unit tested with vitest.
// `shell.ts` builds the group headers.

/** `tag:<id>`: by the files' tags of that namespace (`tags.ts`). */
export type GroupBy = "none" | "artist" | "album" | "year" | `tag:${number}`;

export const PREF_SEARCH_GROUP = "searchGroup";
export const PREF_FAVORITES_GROUP = "favoritesGroup";
/** The search's "Songs" toggle (a row per song). */
export const PREF_SEARCH_SONGS = "searchSongs";
/** The library search's order. */
export const PREF_SEARCH_SORT = "searchSort";

export function parseGroupBy(value: string | null): GroupBy {
  if (value === "artist" || value === "album" || value === "year") return value;
  return value !== null && /^tag:\d+$/.test(value) ? value as GroupBy : "none";
}

/** What an item is grouped by: its sure MusicBrainz match's artist and
 * album names when it has them, else its own; the year is MusicBrainz's
 * only. `group`: its key from the server (search results). */
export interface Groupable {
  artist: string | null;
  album?: string | null;
  mb_artist?: string | null;
  mb_album?: string | null;
  year?: number | null;
  group?: string;
}

/** The names an item groups under. */
function groupArtist(item: Groupable): string | null {
  return item.mb_artist ?? item.artist;
}

function groupAlbum(item: Groupable): string | null | undefined {
  return item.mb_album ?? item.album;
}

// ── Keys (as the server's `artist_group_key` / `album_group_key`) ────────────

/** Lower case without accents or ligatures ("Beyoncé" → "beyonce"). */
export function fold(text: string): string {
  return text.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase();
}

/** "&" read as "and", then letters and digits only. */
function compact(text: string): string {
  return text.replace(/&/g, " and ").replace(/[^\p{L}\p{N}]/gu, "");
}

/** The key an artist groups under: folded, without a leading "the " or a
 * trailing ", the", letters and digits only ("The Iron Maiden" →
 * "ironmaiden"); the folded name when that leaves nothing ("!!!"); `null`
 * for no name. */
export function artistGroupKey(name: string | null | undefined): string | null {
  const trimmed = name?.trim() ?? "";
  if (!trimmed) return null;
  const folded = fold(trimmed).trim();
  const withoutArticle = folded.startsWith("the ") ? folded.slice(4) : folded.endsWith(", the") ? folded.slice(0, -5) : folded;
  const key = compact(withoutArticle) || compact(folded);
  return key || fold(trimmed);
}

/** The key an album groups under: folded, spaces collapsed; `null` for no
 * title. */
export function albumGroupKey(title: string | null | undefined): string | null {
  const key = fold(title ?? "").split(/\s+/u).filter(Boolean).join(" ");
  return key || null;
}

export interface Group<Item> {
  key: string;
  label: string;
  items: Item[];
}

/** An item's group, as the server keys it (`""` for none; an album's key
 * is "artist␟album", U+001F between): the server's own key when it gave
 * one. */
export function groupKey(item: Groupable, by: GroupBy): string {
  if (item.group !== undefined) return item.group;
  const artist = artistGroupKey(groupArtist(item)) ?? "";
  if (by === "artist") return artist;
  if (by === "album") return `${artist}\u001f${albumGroupKey(groupAlbum(item)) ?? ""}`;
  if (by === "year") return item.year ? String(item.year) : "";
  return "";
}

/** A group's heading from its names: "Metallica — Master of Puppets",
 * "Unknown year"… */
function headingOf(artist: string | null | undefined, album: string | null | undefined, year: number | string | null | undefined, by: GroupBy): string {
  const artistName = artist?.trim() || "Unknown artist";
  if (by === "artist") return artistName;
  if (by === "album") return `${artistName} — ${album?.trim() || "Unknown album"}`;
  if (by === "year") return year ? String(year) : "Unknown year";
  // A tag's name; the files without one are named by the caller.
  if (by.startsWith("tag:")) return artist?.trim() ?? "";
  return "";
}

/** A group's heading from one of its items. */
export function groupLabel(item: Groupable, by: GroupBy): string {
  return headingOf(groupArtist(item), groupAlbum(item), item.year, by);
}

/** A group's heading from the name the server gives it (an album's
 * "artist␟album"). */
export function namedLabel(name: string, by: GroupBy): string {
  const [artist, album] = by === "album" ? name.split("\u001f") : [name, ""];
  return headingOf(artist, album, name, by);
}

/** The most written of `names` (mixed case before all lower or upper case
 * on a tie, then A→Z), as the server picks a group's name. */
export function mostWritten(names: Array<string | null | undefined>): string | null {
  const counts = new Map<string, number>();
  for (const name of names) {
    if (name?.trim()) counts.set(name, (counts.get(name) ?? 0) + 1);
  }
  const flat = (name: string): number => Number(name === name.toLowerCase() || name === name.toUpperCase());
  const ranked = [...counts].sort(([left, leftCount], [right, rightCount]) =>
    rightCount - leftCount || flat(left) - flat(right) || (left < right ? -1 : left > right ? 1 : 0)
  );
  return ranked[0]?.[0] ?? null;
}

/** Runs of items with the same group, in their order (search results
 * come sorted by group); `names`: the server's name for each key. */
export function chunkGroups<Item extends Groupable>(items: Item[], by: GroupBy, names?: ReadonlyMap<string, string>): Group<Item>[] {
  const groups: Group<Item>[] = [];
  for (const item of items) {
    const key = groupKey(item, by);
    const last = groups[groups.length - 1];
    if (last && last.key === key) last.items.push(item);
    else {
      const name = names?.get(key);
      groups.push({ key, label: name !== undefined ? namedLabel(name, by) : groupLabel(item, by), items: [item] });
    }
  }
  return groups;
}

/** Keys order A→Z, the empty ones last. */
function compareKeys(left: string, right: string): number {
  if (!left || !right) return Number(!left) - Number(!right);
  return left < right ? -1 : left > right ? 1 : 0;
}

/** The order of the groups: artist (then album) by key, years newest
 * first; the unknown ones last. */
function compareGroups(left: Groupable, right: Groupable, by: GroupBy): number {
  if (by === "year") {
    if (!left.year || !right.year) return Number(!left.year) - Number(!right.year);
    return right.year - left.year;
  }
  const artists = compareKeys(artistGroupKey(groupArtist(left)) ?? "", artistGroupKey(groupArtist(right)) ?? "");
  if (artists !== 0 || by === "artist") return artists;
  return compareKeys(albumGroupKey(groupAlbum(left)) ?? "", albumGroupKey(groupAlbum(right)) ?? "");
}

/** The items in groups, sorted; inside a group they keep their order. A
 * group is named by its most written artist (and album). */
export function groupItems<Item extends Groupable>(items: Item[], by: GroupBy): Group<Item>[] {
  if (by === "none") return [{ key: "", label: "", items: [...items] }];
  // Array.prototype.sort is stable: equal groups keep their order.
  const sorted = [...items].sort((left, right) => compareGroups(left, right, by));
  return chunkGroups(sorted, by).map((group) => ({
    ...group,
    label: by === "year"
      ? group.label
      : headingOf(mostWritten(group.items.map(groupArtist)), mostWritten(group.items.map(groupAlbum)), null, by),
  }));
}
