// Search and Favorites by the bands' songs (Part 21.6): a band, a status,
// a player, ticked in the Bands menu or typed (`band:Foxes`,
// `status:approved`, `-player:Max`). What's asked holds for one same
// band's song of the file; `-band:` means the band doesn't play it.
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. The menu is `bandFilterMenu.ts`.

import { type BandCatalog, type BandSong, type SongStatus, SONG_STATUSES, shownName } from "./bands";
import { fold } from "./grouping";
import { type Tag, type TagCatalog } from "./tags";

/** Ids ticked (☑) and unwanted (≠) in a menu. */
export interface Picked<Id> {
  include: Id[];
  exclude: Id[];
}

export interface BandFilter {
  bands: Picked<number>;
  statuses: Picked<SongStatus>;
  players: Picked<number>;
}

export type BandFilterKind = keyof BandFilter;

export const NO_BAND_FILTER: BandFilter = {
  bands: { include: [], exclude: [] },
  statuses: { include: [], exclude: [] },
  players: { include: [], exclude: [] },
};

export function isBandFilterSet(filter: BandFilter): boolean {
  return Object.values(filter).some((picked: Picked<unknown>) => picked.include.length > 0 || picked.exclude.length > 0);
}

/** `filter` with `id` of `kind` wanted ("include"), unwanted ("exclude")
 * or neither. */
export function setBandFilter<Kind extends BandFilterKind>(
  filter: BandFilter,
  kind: Kind,
  id: BandFilter[Kind]["include"][number],
  how: "include" | "exclude" | null,
): BandFilter {
  const picked = filter[kind] as Picked<typeof id>;
  const others = (ids: Array<typeof id>): Array<typeof id> => ids.filter((other) => other !== id);
  const changed: Picked<typeof id> = {
    include: how === "include" ? [...others(picked.include), id] : others(picked.include),
    exclude: how === "exclude" ? [...others(picked.exclude), id] : others(picked.exclude),
  };
  return { ...filter, [kind]: changed };
}

/** `filter` without the bands and people the catalog no longer has. */
export function knownBandFilter(catalog: BandCatalog, filter: BandFilter): BandFilter {
  const known = (ids: readonly number[]) => (picked: Picked<number>): Picked<number> => ({
    include: picked.include.filter((id) => ids.includes(id)),
    exclude: picked.exclude.filter((id) => ids.includes(id)),
  });
  return {
    bands: known(catalog.bands.map((band) => band.id))(filter.bands),
    statuses: filter.statuses,
    players: known(catalog.people.map((person) => person.id))(filter.players),
  };
}

// ── Typed words ──────────────────────────────────────────────────────────────

/** The words read: the kinds' names and the statuses' (English, plus the UI
 * language's), and those that mean the user as a player. */
export interface BandVocabulary {
  band: string[];
  player: string[];
  status: string[];
  me: string[];
  statuses: Record<SongStatus, string[]>;
}

export const ENGLISH_WORDS: BandVocabulary = {
  band: ["band"],
  player: ["player"],
  status: ["status"],
  me: ["me"],
  statuses: { proposal: ["proposal"], testing: ["testing"], approved: ["approved"], rejected: ["rejected"], dropped: ["dropped"] },
};

/** The English words with those of another language. */
export function withWords(local: { band: string; player: string; status: string; me: string; statuses: Record<SongStatus, string> }): BandVocabulary {
  const both = (english: string[], other: string): string[] => [...new Set([...english, other])];
  return {
    band: both(ENGLISH_WORDS.band, local.band),
    player: both(ENGLISH_WORDS.player, local.player),
    status: both(ENGLISH_WORDS.status, local.status),
    me: both(ENGLISH_WORDS.me, local.me),
    statuses: Object.fromEntries(SONG_STATUSES.map((status) => [status, both(ENGLISH_WORDS.statuses[status], local.statuses[status])])) as Record<SongStatus, string[]>,
  };
}

/** A word of the search box read as bands: `band:Foxes`, `-status:dropped`. */
export type BandWord =
  | { kind: "bands" | "players"; ids: number[]; without: boolean }
  | { kind: "statuses"; ids: SongStatus[]; without: boolean };

/** A name as the server compares it: folded, spaces collapsed. */
function nameKey(text: string): string {
  return fold(text).split(/\s+/u).filter(Boolean).join(" ");
}

const BAND_WORD = /(^|\s)(-?)([^\s:"]+):(?:"([^"]*)"?|(\S*))/gu;

/** The items `value` names: exactly, else those with a name or a word of
 * one starting with it ("foxes" for "The Foxes", "essai" for "à l'essai");
 * all of them for "". */
function named<Id>(items: ReadonlyArray<{ id: Id; names: string[] }>, value: string): Id[] {
  const key = nameKey(value);
  if (!key) return items.map((item) => item.id);
  const exact = items.filter((item) => item.names.some((name) => nameKey(name) === key));
  if (exact.length > 0) return exact.map((item) => item.id);
  const starts = (name: string): boolean =>
    [nameKey(name), ...nameKey(name).split(/[^\p{L}\p{N}]+/u)].some((part) => part !== "" && part.startsWith(key));
  return items.filter((item) => item.names.some(starts)).map((item) => item.id);
}

function statusesNamed(words: BandVocabulary, value: string): SongStatus[] {
  return named(SONG_STATUSES.map((status) => ({ id: status, names: words.statuses[status] })), value);
}

/** The status a tag's name is, exactly; `null` for none. */
export function statusNamed(words: BandVocabulary, name: string): SongStatus | null {
  const key = nameKey(name);
  return SONG_STATUSES.find((status) => words.statuses[status].some((other) => nameKey(other) === key)) ?? null;
}

/** Typed text split into its band words and the rest. Read only once there
 * is a band: before, `band:` is whatever it was (a tag's namespace). */
export function parseBandWords(text: string, catalog: BandCatalog, words: BandVocabulary): { text: string; words: BandWord[] } {
  if (catalog.bands.length === 0) return { text, words: [] };
  const found: BandWord[] = [];
  const is = (list: string[], key: string): boolean => list.some((word) => nameKey(word) === key);
  const bands = catalog.bands.map((band) => ({ id: band.id, names: [band.name] }));
  const people = catalog.people.map((person) => ({
    id: person.id,
    names: [shownName(person), person.name, person.nickname, ...(person.is_me ? words.me : [])].filter(Boolean),
  }));
  const rest = text.replace(BAND_WORD, (whole: string, before: string, minus: string, name: string, quoted?: string, bare?: string) => {
    const key = nameKey(name);
    const value = quoted ?? bare ?? "";
    const without = minus === "-";
    if (is(words.band, key)) found.push({ kind: "bands", ids: named(bands, value), without });
    else if (is(words.player, key)) found.push({ kind: "players", ids: named(people, value), without });
    else if (is(words.status, key)) found.push({ kind: "statuses", ids: statusesNamed(words, value), without });
    else return whole;
    return before;
  });
  return { text: found.length > 0 ? rest.replace(/\s+/gu, " ").trim() : text, words: found };
}

// ── The query ────────────────────────────────────────────────────────────────

/** What's asked of the bands' songs, as the server takes it (empty lists:
 * any; `song`: the first four on one same song of the file). */
export interface BandQuery {
  song: boolean;
  bands: number[];
  statuses: SongStatus[];
  players: number[];
  without_players: number[];
  without_bands: number[];
}

export const NO_BAND_QUERY: BandQuery = { song: false, bands: [], statuses: [], players: [], without_players: [], without_bands: [] };

/** An id no band has: a song asked for that none is. */
const NO_BAND = 0;
/** An id nobody has. */
const NOBODY = 0;

export function isBandQuerySet(query: BandQuery): boolean {
  return query.song || query.without_bands.length > 0;
}

/** The menu's picks and the typed words together: several of one kind are
 * any of them. */
export function bandQuery(filter: BandFilter, words: readonly BandWord[]): BandQuery {
  const unique = <Id>(ids: Id[]): Id[] => [...new Set(ids)];
  const wanted = {
    bands: { asked: filter.bands.include.length > 0, ids: [...filter.bands.include] as number[], out: [...filter.bands.exclude] as number[] },
    players: { asked: filter.players.include.length > 0, ids: [...filter.players.include] as number[], out: [...filter.players.exclude] as number[] },
  };
  const statuses = { asked: filter.statuses.include.length > 0, ids: [...filter.statuses.include], out: [...filter.statuses.exclude] };
  for (const word of words) {
    if (word.kind === "statuses") {
      if (word.without) statuses.out.push(...word.ids);
      else {
        statuses.asked = true;
        statuses.ids.push(...word.ids);
      }
    } else if (word.without) {
      wanted[word.kind].out.push(...word.ids);
    } else {
      wanted[word.kind].asked = true;
      wanted[word.kind].ids.push(...word.ids);
    }
  }
  const kept = (statuses.asked ? SONG_STATUSES.filter((status) => statuses.ids.includes(status)) : [...SONG_STATUSES])
    .filter((status) => !statuses.out.includes(status));
  const song = wanted.bands.asked || wanted.players.asked || statuses.asked || statuses.out.length > 0 || wanted.players.out.length > 0;
  const bands = wanted.bands.asked ? unique(wanted.bands.ids) : [];
  return {
    song,
    // No status left: no song can be.
    bands: kept.length === 0 ? [NO_BAND] : wanted.bands.asked && bands.length === 0 ? [NO_BAND] : bands,
    statuses: kept.length === SONG_STATUSES.length ? [] : kept,
    players: wanted.players.asked ? (wanted.players.ids.length > 0 ? unique(wanted.players.ids) : [NOBODY]) : [],
    without_players: unique(wanted.players.out),
    without_bands: unique(wanted.bands.out),
  };
}

/** Whether a file, the bands' songs `songs` of it, is one `query` wants. */
export function matchesBands(songs: readonly BandSong[], query: BandQuery): boolean {
  if (songs.some((song) => query.without_bands.includes(song.band))) return false;
  if (!query.song) return true;
  return songs.some((song) =>
    (query.bands.length === 0 || query.bands.includes(song.band)) &&
    (query.statuses.length === 0 || query.statuses.includes(song.status)) &&
    (query.players.length === 0 || song.players.some((player) => query.players.includes(player.person))) &&
    !song.players.some((player) => query.without_players.includes(player.person))
  );
}

/** The search's parameters for `query` (none when it's not set). */
export function bandParams(query: BandQuery, params: URLSearchParams): void {
  if (query.song) {
    params.set("band_song", "true");
    const lists = [["bands", query.bands], ["statuses", query.statuses], ["players", query.players], ["without_players", query.without_players]] as const;
    for (const [name, ids] of lists) if (ids.length > 0) params.set(name, ids.join(","));
  }
  if (query.without_bands.length > 0) params.set("without_bands", query.without_bands.join(","));
}

/** How many of the bands' songs each band, status and person is in (a
 * file a band plays once). */
export function bandFilterCounts(songs: readonly BandSong[]): { bands: Map<number, number>; statuses: Map<SongStatus, number>; players: Map<number, number> } {
  const add = <Id>(counts: Map<Id, number>, id: Id): void => {
    counts.set(id, (counts.get(id) ?? 0) + 1);
  };
  const counts = { bands: new Map<number, number>(), statuses: new Map<SongStatus, number>(), players: new Map<number, number>() };
  for (const song of songs) {
    add(counts.bands, song.band);
    add(counts.statuses, song.status);
    for (const person of new Set(song.players.map((player) => player.person))) add(counts.players, person);
  }
  return counts;
}

// ── The `band:` tags (14.2) into statuses ────────────────────────────────────

export interface BandTags {
  /** The namespace's name, as the user wrote it. */
  namespace: string;
  /** Its tags named like a status, and the others (left alone). */
  convertible: Array<{ tag: Tag; status: SongStatus }>;
  others: Tag[];
}

/** The tags of a `band` namespace, those that can become statuses first;
 * `null` when there's none of the kind. */
export function bandTags(catalog: TagCatalog, words: BandVocabulary): BandTags | null {
  const space = catalog.namespaces.find((namespace) => words.band.some((word) => nameKey(word) === nameKey(namespace.name)));
  if (!space) return null;
  const tags = catalog.tags.filter((tag) => tag.namespace === space.id);
  const convertible = tags.flatMap((tag) => {
    const status = statusNamed(words, tag.name);
    return status ? [{ tag, status }] : [];
  });
  if (convertible.length === 0) return null;
  return { namespace: space.name, convertible, others: tags.filter((tag) => statusNamed(words, tag.name) === null) };
}
