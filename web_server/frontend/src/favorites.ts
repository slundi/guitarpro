// Favorites and recent files: the ★ toggles, and the "Favorites" and
// "Recent" sections of the Files dialog.
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. `main.ts` renders them.

/** A favorite as `GET /api/favorites` lists it. */
export interface FavoriteView {
  path: string;
  title: string;
  artist: string | null;
  /** From the library index, when the file is in it. */
  album?: string | null;
  /** From the file's sure MusicBrainz match: the song's first release
   * year and length, the artist's and album's names (the groups'). */
  year?: number | null;
  length_ms?: number | null;
  mb_artist?: string | null;
  mb_album?: string | null;
  /** The album whose cover the row shows (MusicBrainz), when known. */
  cover?: string;
  /** Milliseconds since the Unix epoch. */
  added_at: number;
  /** The file is still there. */
  exists: boolean;
  /** "Find" can look for it (it has a fingerprint, the server an index). */
  can_find: boolean;
  /** Its tracks starred in the score tab, in track order (a fresh open
   * shows the first). */
  tracks?: FavoriteTrack[];
}

/** A track starred in a favorite score's track list. */
export interface FavoriteTrack {
  /** 0-based track index. */
  index: number;
  /** Its name when starred. */
  name: string;
}

/** A recent file as `GET /api/recents` lists it. */
export interface RecentView {
  path: string;
  title: string;
  artist: string | null;
  /** Milliseconds since the Unix epoch. */
  opened_at: number;
  exists: boolean;
}

/** Where a moved favorite may be now (`GET /api/favorites/find`). */
export interface FindCandidate {
  path: string;
  title: string;
  artist: string | null;
  /** 1 for the same notes. */
  similarity: number;
}

export const PREF_FAVORITES_OPEN = "favoritesOpen";
export const PREF_RECENTS_OPEN = "recentsOpen";

export function fileName(path: string): string {
  return path.split("/").pop() || path;
}

function folder(path: string): string {
  return path.split("/").slice(0, -1).join("/") || "/";
}

/** A row's heading: the title, else the file name. */
export function savedTitle(item: { title: string; path: string }): string {
  return item.title.trim() || fileName(item.path);
}

/** A row's second line: the artist, the favorite tracks and the folder. */
export function savedSubtitle(item: { artist: string | null; path: string; tracks?: FavoriteTrack[] }): string {
  return [item.artist?.trim(), favoriteTracksLabel(item.tracks ?? []), folder(item.path)]
    .filter((part): part is string => !!part)
    .join(" · ");
}

/** "★ Lead", "★ Rhythm, Bass" ("Track 3" for an unnamed one); "" for none. */
export function favoriteTracksLabel(tracks: FavoriteTrack[]): string {
  if (tracks.length === 0) return "";
  return `★ ${tracks.map((track) => track.name.trim() || `Track ${track.index + 1}`).join(", ")}`;
}

/** The track a fresh open shows: the first favorite (in track order) the
 * score still has — at its index when the name there matches, else where a
 * track has its name (the tracks were reordered), else at its index (it was
 * renamed). `null` without one. */
export function favoriteTrackToShow(favorites: FavoriteTrack[], trackNames: string[]): number | null {
  const sorted = [...favorites].sort((left, right) => left.index - right.index);
  for (const favorite of sorted) {
    const name = favorite.name.trim();
    const atIndex = trackNames[favorite.index];
    if (atIndex !== undefined && (name === "" || atIndex.trim() === name)) return favorite.index;
    const moved = name === "" ? -1 : trackNames.findIndex((trackName) => trackName.trim() === name);
    if (moved >= 0) return moved;
    if (atIndex !== undefined) return favorite.index;
  }
  return null;
}

/** The favorite tracks with track `index` (named `name`) starred or not, in
 * track order. */
export function withFavoriteTrack(tracks: FavoriteTrack[], index: number, name: string, starred: boolean): FavoriteTrack[] {
  const others = tracks.filter((track) => track.index !== index);
  const next = starred ? [...others, { index, name: name.trim() }] : others;
  return next.sort((left, right) => left.index - right.index);
}

/** "92 %"; "100 % · same notes" for an exact match. */
export function formatSimilarity(similarity: number): string {
  const percent = Math.round(Math.min(1, Math.max(0, similarity)) * 100);
  return similarity >= 1 ? `${percent} % · same notes` : `${percent} %`;
}

/** A Find candidate's label. */
export function candidateLabel(candidate: FindCandidate): string {
  return `${savedTitle(candidate)} — ${formatSimilarity(candidate.similarity)}`;
}

export interface StarLook {
  glyph: string;
  /** Tooltip and accessible label. */
  label: string;
  pressed: boolean;
}

/** How a ☆/★ toggle looks for a file. */
export function starLook(favorite: boolean): StarLook {
  return favorite
    ? { glyph: "★", label: "Remove from favorites", pressed: true }
    : { glyph: "☆", label: "Add to favorites", pressed: false };
}

/** The toolbar star of the open score: an upload has no path to remember. */
export function scoreStar(path: string | null, favorite: boolean): StarLook & { disabled: boolean } {
  if (path === null) {
    return {
      glyph: "☆",
      label: "Only files opened from Files can be starred (an upload has no path)",
      pressed: false,
      disabled: true,
    };
  }
  return { ...starLook(favorite), disabled: false };
}

/** Why "Find" can't be used on a favorite, or `null` when it can. */
export function findBlocker(favorite: FavoriteView): string | null {
  if (favorite.exists) return "The file is where it was";
  if (!favorite.can_find) return "Needs the library index and a fingerprint (the file was unreadable when starred)";
  return null;
}

/** A section heading's count: "(3)", "(1 of 3)" when filtered, "" for none. */
export function sectionCount(shown: number, total = shown): string {
  if (total === 0) return "";
  return shown === total ? `(${total})` : `(${shown} of ${total})`;
}

/** Lower case without accents, so "telephone" finds "Téléphone". */
function plainText(text: string): string {
  return text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();
}

/** Whether `text` has every word of `query`, in any order. */
export function matchesText(query: string, text: string): boolean {
  const plain = plainText(text);
  return plainText(query).split(/\s+/).every((word) => plain.includes(word));
}

/** The saved files whose title, artist or path match `query` (all for ""). */
export function searchSaved<Item extends { title: string; artist: string | null; path: string }>(
  items: Item[],
  query: string,
): Item[] {
  return items.filter((item) => matchesText(query, [item.title, item.artist ?? "", item.path].join(" ")));
}

/** The set with `path` added or removed. */
export function withFavorite(paths: ReadonlySet<string>, path: string, favorite: boolean): Set<string> {
  const next = new Set(paths);
  if (favorite) next.add(path);
  else next.delete(path);
  return next;
}

const TITLE_COLLATOR = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });

/** A title without its leading track number ("01 - One" → "One"), as the
 * search sorts and groups songs: 1–3 digits, then " - ", "- ", ". " or ") ". */
export function titleWithoutNumber(title: string): string {
  const trimmed = title.trim();
  const found = /^(\d{1,3})( - |- |\. |\) )(.*)$/s.exec(trimmed);
  const rest = found?.[3]?.trim() ?? "";
  return rest.length > 0 ? rest : trimmed;
}

/** `items` by title (track number, case and accents left out), then
 * artist, then path. */
export function sortByTitle<Item extends { title: string; artist: string | null; path: string }>(items: readonly Item[]): Item[] {
  return [...items].sort((left, right) =>
    TITLE_COLLATOR.compare(titleWithoutNumber(left.title), titleWithoutNumber(right.title)) ||
    TITLE_COLLATOR.compare(left.artist ?? "", right.artist ?? "") ||
    (left.path < right.path ? -1 : left.path > right.path ? 1 : 0)
  );
}
