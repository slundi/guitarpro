// Tags (Part 14): the user's words on files, plain ("to learn") or in a
// namespace ("ambiance:calm"). What the catalog holds, the tag filter of
// Search and Favorites (picked in a menu or typed: `ambiance:calm`,
// `-band:proposal`, `tag:calm`), and grouping saved files by a namespace.
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. `tagsView.ts` renders them.

import { type Group, type GroupBy, fold } from "./grouping";
import { type FacetCount, matchRange } from "./search";

/** The namespaces' colors, as the server's (styles/tags.css). */
export const TAG_COLORS = ["blue", "green", "orange", "purple", "teal", "pink", "yellow", "red"] as const;
export type TagColor = (typeof TAG_COLORS)[number];

export interface TagNamespace {
  id: number;
  name: string;
  /** A file has one of its tags at most: a new one replaces the other. */
  one_value: boolean;
  color: TagColor;
  /** Files with several of its tags though it's one-value (tagged before). */
  several: number;
}

export interface Tag {
  id: number;
  /** `null` for a plain tag. */
  namespace: number | null;
  name: string;
  /** Files under the root with it. */
  files: number;
}

/** `GET /api/tags`: the namespaces by name, the plain tags then each
 * namespace's, by name. */
export interface TagCatalog {
  namespaces: TagNamespace[];
  tags: Tag[];
}

/** A tagged file no longer where it was (`GET /api/tags/missing`). */
export interface MissingTaggedFile {
  path: string;
  title: string;
  artist: string | null;
  tags: number[];
  can_find: boolean;
}

export const EMPTY_CATALOG: TagCatalog = { namespaces: [], tags: [] };

export function namespaceOf(catalog: TagCatalog, tag: Tag): TagNamespace | null {
  return catalog.namespaces.find((space) => space.id === tag.namespace) ?? null;
}

/** "ambiance:calm", "to learn": as typed to put it on a file. */
export function tagLabel(catalog: TagCatalog, tag: Tag): string {
  const space = namespaceOf(catalog, tag);
  return space ? `${space.name}:${tag.name}` : tag.name;
}

/** The tags `ids` of a file, in the catalog's order. */
export function tagsOf(catalog: TagCatalog, ids: readonly number[]): Tag[] {
  return catalog.tags.filter((tag) => ids.includes(tag.id));
}

/** A name as the server compares it: folded, spaces collapsed. */
function nameKey(text: string): string {
  return fold(text).split(/\s+/u).filter(Boolean).join(" ");
}

/** The tag written `text`, if there is one. */
export function findTag(catalog: TagCatalog, text: string): Tag | null {
  const colon = text.indexOf(":");
  const space = colon < 0 ? null : nameKey(text.slice(0, colon));
  const name = nameKey(text.slice(colon + 1));
  return catalog.tags.find((tag) => {
    const own = namespaceOf(catalog, tag);
    return (own ? nameKey(own.name) : null) === space && nameKey(tag.name) === name;
  }) ?? null;
}

export interface TagSection {
  /** `null` for the plain tags. */
  namespace: TagNamespace | null;
  tags: Tag[];
}

/** The tags under their namespaces, the plain ones first (when any). */
export function tagSections(catalog: TagCatalog): TagSection[] {
  const plain = catalog.tags.filter((tag) => namespaceOf(catalog, tag) === null);
  return [
    ...(plain.length > 0 ? [{ namespace: null, tags: plain }] : []),
    ...catalog.namespaces.map((namespace) => ({
      namespace,
      tags: catalog.tags.filter((tag) => tag.namespace === namespace.id),
    })),
  ];
}

/** The tags to suggest for `typed`: those starting with it (or whose own
 * name does) first, then those with it anywhere, the most used first;
 * those of `except` left out. */
export function tagSuggestions(catalog: TagCatalog, typed: string, except: readonly number[], limit = 20): FacetCount[] {
  const scored = catalog.tags.flatMap((tag) => {
    if (except.includes(tag.id)) return [];
    const label = tagLabel(catalog, tag);
    if (!typed.trim()) return [{ tag, label, score: 0 }];
    const range = matchRange(label, typed);
    if (!range) return [];
    const starts = range[0] === 0 || matchRange(tag.name, typed)?.[0] === 0;
    return [{ tag, label, score: starts ? 1 : 0 }];
  });
  scored.sort((left, right) =>
    right.score - left.score || right.tag.files - left.tag.files || left.label.localeCompare(right.label)
  );
  return scored.slice(0, limit).map(({ tag, label }) => ({ value: label, count: tag.files }));
}

// ── The filter ───────────────────────────────────────────────────────────────

/** The tags picked in a filter menu: files with them, files without. */
export interface TagFilter {
  include: number[];
  exclude: number[];
}

export const NO_TAG_FILTER: TagFilter = { include: [], exclude: [] };

export function isTagFilterSet(filter: TagFilter): boolean {
  return filter.include.length > 0 || filter.exclude.length > 0;
}

/** `filter` with the tag `id` wanted ("include"), unwanted ("exclude") or
 * neither. */
export function setTagFilter(filter: TagFilter, id: number, how: "include" | "exclude" | null): TagFilter {
  const others = (ids: number[]): number[] => ids.filter((other) => other !== id);
  return {
    include: how === "include" ? [...others(filter.include), id] : others(filter.include),
    exclude: how === "exclude" ? [...others(filter.exclude), id] : others(filter.exclude),
  };
}

/** `filter` without the tags the catalog no longer has. */
export function knownTagFilter(catalog: TagCatalog, filter: TagFilter): TagFilter {
  const known = (id: number): boolean => catalog.tags.some((tag) => tag.id === id);
  return { include: filter.include.filter(known), exclude: filter.exclude.filter(known) };
}

/** The filter menu's label: the one tag picked ("≠ calm" for without it),
 * or `name` and how many. */
export function tagFilterSummary(catalog: TagCatalog, filter: TagFilter, name: string): string {
  const picked = filter.include.length + filter.exclude.length;
  if (picked !== 1) return picked === 0 ? name : `${name} (${picked})`;
  const tag = catalog.tags.find((other) => other.id === (filter.include[0] ?? filter.exclude[0]));
  if (!tag) return name;
  return `${filter.include.length === 1 ? "" : "≠ "}${tagLabel(catalog, tag)}`;
}

/** A word of the search box read as tags: `ambiance:calm`, `-band:live`. */
export interface TagWord {
  /** The namespace's id; `null` for `tag:…` (a tag of any). */
  namespace: number | null;
  /** The tags it stands for (none: an unknown one, on no file). */
  ids: number[];
  without: boolean;
}

/** The word that finds a tag by its name in any namespace, or none. */
const ANY_TAG = "tag";

const TAG_WORD = /(^|\s)(-?)([^\s:"]+):(?:"([^"]*)"?|(\S*))/gu;

/** The tags `value` names among `tags`: exactly, else those starting with
 * it; all of them for "". */
function tagsNamed(tags: Tag[], value: string): number[] {
  const key = nameKey(value);
  if (!key) return tags.map((tag) => tag.id);
  const exact = tags.filter((tag) => nameKey(tag.name) === key);
  const found = exact.length > 0 ? exact : tags.filter((tag) => nameKey(tag.name).startsWith(key));
  return found.map((tag) => tag.id);
}

/** Typed text split into its tag words and the rest. Only a namespace there
 * is (or `tag`) makes one: "AC:DC" is plain text. `ambiance:` alone is any
 * tag of it; quotes hold spaces (`ambiance:"very calm"`). */
export function parseTagWords(text: string, catalog: TagCatalog): { text: string; words: TagWord[] } {
  if (catalog.tags.length === 0) return { text, words: [] };
  const words: TagWord[] = [];
  const rest = text.replace(TAG_WORD, (whole: string, before: string, minus: string, name: string, quoted?: string, bare?: string) => {
    const key = nameKey(name);
    const space = catalog.namespaces.find((other) => nameKey(other.name) === key);
    if (!space && key !== ANY_TAG) return whole;
    const tags = space ? catalog.tags.filter((tag) => tag.namespace === space.id) : catalog.tags;
    words.push({
      namespace: space?.id ?? null,
      ids: tagsNamed(tags, quoted ?? bare ?? ""),
      without: minus === "-",
    });
    return before;
  });
  return { text: words.length > 0 ? rest.replace(/\s+/gu, " ").trim() : text, words };
}

/** The files wanted: a tag of each list of `all`, none of `none`. */
export interface TagQuery {
  all: number[][];
  none: number[];
}

export const NO_TAG_QUERY: TagQuery = { all: [], none: [] };

/** An id no tag has: a clause that finds nothing. */
const NO_TAG = 0;

export function isTagQuerySet(query: TagQuery): boolean {
  return query.all.length > 0 || query.none.length > 0;
}

/** The picked and typed tags together: any of those of one namespace, and
 * every namespace, plain tag and `tag:` word. */
export function tagQuery(catalog: TagCatalog, filter: TagFilter, words: readonly TagWord[]): TagQuery {
  const bySpace = new Map<number, number[]>();
  const all: number[][] = [];
  const want = (space: number | null, ids: number[]): void => {
    if (space === null) all.push(ids.length > 0 ? ids : [NO_TAG]);
    else bySpace.set(space, [...(bySpace.get(space) ?? []), ...ids]);
  };
  for (const tag of tagsOf(catalog, filter.include)) want(tag.namespace, [tag.id]);
  for (const word of words) if (!word.without) want(word.namespace, word.ids);
  for (const ids of bySpace.values()) all.push(ids.length > 0 ? [...new Set(ids)] : [NO_TAG]);
  const none = [...filter.exclude, ...words.filter((word) => word.without).flatMap((word) => word.ids)];
  return { all, none: [...new Set(none)] };
}

/** Whether a file with the tags `ids` is one `query` wants. */
export function matchesTags(ids: readonly number[], query: TagQuery): boolean {
  return query.all.every((clause) => clause.some((id) => ids.includes(id))) &&
    !query.none.some((id) => ids.includes(id));
}

// ── Grouping by a namespace ──────────────────────────────────────────────────

/** The namespace a grouping is by; `null` for the others. */
export function groupNamespace(by: GroupBy): number | null {
  return by.startsWith("tag:") ? Number(by.slice(4)) : null;
}

/** `items` under each of their tags of the namespace (one with two values
 * is under both), by name; those without one last, under `noneLabel`. */
export function groupByNamespace<Item>(
  items: readonly Item[],
  catalog: TagCatalog,
  namespace: number,
  idsOf: (item: Item) => readonly number[],
  noneLabel: string,
): Group<Item>[] {
  const tags = catalog.tags.filter((tag) => tag.namespace === namespace);
  const groups = tags.map((tag): Group<Item> => ({
    key: String(tag.id),
    label: tag.name,
    items: items.filter((item) => idsOf(item).includes(tag.id)),
  }));
  const without = items.filter((item) => !idsOf(item).some((id) => tags.some((tag) => tag.id === id)));
  return [...groups, { key: "", label: noneLabel, items: [...without] }].filter((group) => group.items.length > 0);
}

// ── Several files ────────────────────────────────────────────────────────────

/** A tag on some of the files edited together, and on how many. */
export interface SharedTag {
  tag: Tag;
  count: number;
}

/** The tags of several files, in the catalog's order. */
export function sharedTags(catalog: TagCatalog, files: ReadonlyArray<readonly number[]>): SharedTag[] {
  return catalog.tags
    .map((tag) => ({ tag, count: files.filter((ids) => ids.includes(tag.id)).length }))
    .filter(({ count }) => count > 0);
}
