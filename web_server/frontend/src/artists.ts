// Pinned artists (Favorites › Artists): the list, the 📌 toggles, and what
// the artist view keeps of its search apart from Library › Search.
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. `main.ts` renders them.

import { matchesText } from "./favorites";
import type { GroupBy } from "./grouping";
import { NO_TAG_FILTER, type TagFilter } from "./tags";
import { type BandFilter, NO_BAND_FILTER } from "./bandFilter";
import { DEFAULT_MIN_BARS, DEFAULT_MIN_RUN, type PinnedArtist, type SearchPassage, type SearchSort, formatCount } from "./search";

/** Where the open artist is remembered (local storage): reopened on reload. */
export const PREF_OPEN_ARTIST = "favoritesArtist";

/** The pinned artists whose name has every typed word (all for ""). */
export function filterArtists(artists: PinnedArtist[], query: string): PinnedArtist[] {
  return artists.filter((artist) => matchesText(query, artist.name));
}

/** "42 files", "1 file"; "" when unknown (no library index). */
export function artistFilesLabel(files: number | null): string {
  if (files === null) return "";
  return `${formatCount(files)} file${files === 1 ? "" : "s"}`;
}

export interface PinLook {
  label: string;
  pressed: boolean;
}

/** A 📌 toggle's tooltip and state. */
export function pinLook(name: string, pinned: boolean): PinLook {
  return {
    label: pinned ? `Unpin ${name} (Favorites › Artists)` : `Pin ${name} to Favorites › Artists`,
    pressed: pinned,
  };
}

/** The pinned keys with `key` added or removed. */
export function withPinned(keys: ReadonlySet<string>, key: string, pinned: boolean): Set<string> {
  const next = new Set(keys);
  if (pinned) next.add(key);
  else next.delete(key);
  return next;
}

/** What the search controls hold, kept apart for Library › Search and the
 * artist view (the instrument filters and tunings are shared: they're the
 * user's instrument). */
export interface SearchControls {
  q: string;
  artist: string;
  artist_picked: boolean;
  album: string;
  album_picked: boolean;
  family: string;
  lyrics: string;
  genre: string;
  genre_picked: boolean;
  artist_type: string;
  country: string;
  favorite: boolean;
  tags: TagFilter;
  bands: BandFilter;
  notes: string;
  any_key: boolean;
  /** Longest run search, its shortest run, a passage from a score. */
  run: boolean;
  min_run: number;
  min_bars: number;
  passage: SearchPassage | null;
  /** The tempo sliders' values; null: at their ends (no bound). */
  tempo_min: number | null;
  tempo_max: number | null;
  group: GroupBy;
  sort: SearchSort;
}

/** Nothing typed or picked, results grouped by `group` (the artist view
 * starts by album). */
export function emptyControls(group: GroupBy): SearchControls {
  return {
    q: "",
    artist: "",
    artist_picked: false,
    album: "",
    album_picked: false,
    family: "",
    lyrics: "",
    genre: "",
    genre_picked: false,
    artist_type: "",
    country: "",
    favorite: false,
    tags: NO_TAG_FILTER,
    bands: NO_BAND_FILTER,
    notes: "",
    any_key: false,
    run: false,
    min_run: DEFAULT_MIN_RUN,
    min_bars: DEFAULT_MIN_BARS,
    passage: null,
    tempo_min: null,
    tempo_max: null,
    group,
    sort: "",
  };
}

/** The pinned artist `key`, if still pinned. */
export function findPinned(artists: PinnedArtist[], key: string | null): PinnedArtist | null {
  return key ? artists.find((artist) => artist.key === key) ?? null : null;
}
