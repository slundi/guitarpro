// Library search (Roadmap-web Part 10.3): the search box and filters of the
// Files dialog, and the index controls in Settings.
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. `main.ts` renders them.

import { pitchName } from "./instrument";
import {
  DEFAULT_STYLE_THRESHOLD_PCT,
  type PlayingStyle,
  type TrackIcon,
  type TrackIconKind,
  type TrackInfo,
  fileStyleIcons,
  trackIcons,
} from "./tracks";
import type { GroupBy } from "./grouping";
import { baseName } from "./paths";
import { type BandQuery, NO_BAND_QUERY, bandParams, isBandQuerySet } from "./bandFilter";
import { type EffortLevel, type TrackEffort, parseEffortLevel } from "./effort";

/** A track as the index keeps it (`GET /api/search`). */
export interface IndexedTrack {
  index: number;
  name: string;
  /** General MIDI program name ("Distortion Guitar"; "Drums"). */
  instrument: string;
  /** Guitar, Bass, Drums, Keys, Strings, Brass, Reed/Pipe, Synth, Vocals, Other. */
  family: string;
  tuning_name: string | null;
  string_count: number;
  capo: number;
  is_percussion: boolean;
  has_tab: boolean;
  has_lyrics: boolean | null;
  has_chords: boolean | null;
  fill_ratio: number;
  /** Neighbouring strings its notes are on (6 for a 7-string part never on
   * its low string); `null` without tab or notes. */
  strings_used?: number | null;
  /** Its lowest and highest notes (MIDI); `null` for drums and silent tracks. */
  pitch_low?: number | null;
  pitch_high?: number | null;
  /** How it's played; `null` for drums and silent tracks. */
  style?: PlayingStyle | null;
  /** The fretting-hand effort (19.3); `null` but for guitar and bass
   * tracks with a note. */
  effort?: TrackEffort | null;
}

export interface SearchHit {
  path: string;
  title: string;
  artist: string | null;
  album: string | null;
  /** The song's first release year, from its sure MusicBrainz match. */
  year?: number | null;
  /** The matched song's length. */
  length_ms?: number | null;
  /** The matched artist's name and album's title (the groups' names). */
  mb_artist?: string | null;
  mb_album?: string | null;
  /** Who the artist is, to pin; null without an artist. */
  artist_ref?: ArtistRef | null;
  format: string;
  measure_count: number | null;
  /** When the index first saw the file (seconds since the Unix epoch). */
  added_at?: number | null;
  tracks: IndexedTrack[];
  /** Matched text, matches between MATCH_START and MATCH_END; null without text. */
  snippet: string | null;
  /** One of the user's favorites. */
  favorite: boolean;
  /** Tracks playing the searched notes; empty without a note search. */
  note_matches: NoteMatch[];
  /** The album whose cover the row shows (MusicBrainz), when known. */
  cover?: string;
  /** With a grouping: its group's key (every spelling of a name meets). */
  group?: string;
  /** A song's version only: its moodbar, (energy, register) pairs. */
  mood?: number[];
}

/** An artist as the server tells them apart: their MusicBrainz artist when
 * known, else the name the files write. */
export interface ArtistRef {
  /** `mb:<mbid>` or `text:<name key>`: what pins them. */
  key: string;
  name: string;
  mbid: string | null;
}

/** A pinned artist (Favorites › Artists). */
export interface PinnedArtist extends ArtistRef {
  /** Milliseconds since the Unix epoch. */
  added_at: number;
  /** Their files under the root; null without the library index. */
  files: number | null;
}

/** Where a track first plays the searched notes, or its longest run
 * shared with a passage. */
export interface NoteMatch {
  /** Track index. */
  track: number;
  /** 1-based bar numbers of the first and last notes. */
  bar: number;
  last_bar: number;
  /** A run search: the notes of the run, and of the passage's line it's
   * from (by exact bars: the bars of the run, and selected). */
  run?: number;
  of?: number;
}

/** A passage sent from a score's selection (Roadmap-web 20.5): its melody
 * or its exact bars, and where it's from. */
export interface SearchPassage {
  /** Searched by its melody, or by its bars (missing: a melody, as saved
   * before the bars). */
  kind?: "melody" | "bars";
  /** The melody: one line per voice, pitch letters (`a` = C … `l` = B),
   * `|` between. The bars: each one's shape and base pitch, as the server
   * wrote them. */
  passage: string;
  /** Notes in the melody; bars with notes. */
  notes: number;
  /** The file (`null`: an uploaded one), the track, the 1-based bars. */
  path: string | null;
  track: number;
  first: number;
  last: number;
  /** "Song · Lead · bars 5–8". */
  label: string;
  /** The track's instrument family. */
  family: string;
}

/** Bounds of the shortest shared run (as the server's). */
export const MIN_RUN_NOTES = 3;
export const MAX_RUN_NOTES = 32;
export const DEFAULT_MIN_RUN = 6;
/** Bounds of the shortest run of exact bars (as the server's). */
export const MIN_RUN_BARS = 1;
export const MAX_RUN_BARS = 16;
export const DEFAULT_MIN_BARS = 1;

/** The shortest run of bars asked for, in its bounds (a bad value: the
 * default). */
export function clampMinBars(value: number): number {
  if (!Number.isFinite(value)) return DEFAULT_MIN_BARS;
  return Math.min(MAX_RUN_BARS, Math.max(MIN_RUN_BARS, Math.round(value)));
}

/** Whether a passage is searched by its exact bars. */
export function isBarsPassage(passage: SearchPassage | null): boolean {
  return passage?.kind === "bars";
}

/** Typed notes searched for their longest run can be many more. */
export const MAX_RUN_PATTERN_NOTES = 256;

/** The shortest run asked for, in its bounds (a bad value: the default). */
export function clampMinRun(value: number): number {
  if (!Number.isFinite(value)) return DEFAULT_MIN_RUN;
  return Math.min(MAX_RUN_NOTES, Math.max(MIN_RUN_NOTES, Math.round(value)));
}

export interface SearchResults {
  /** Files, or with `songs=true` rows. */
  total: number;
  /** The page's files; empty with `songs=true`. */
  results: SearchHit[];
  /** With `songs=true`: the page's rows. */
  rows?: SearchRow[];
  /** With a grouping: each group of the page and its matches in all. */
  groups?: GroupCount[];
  /** By exact bars: the files whose bars the index hasn't yet (not
   * searched until the next index run). */
  bars_pending?: number;
  /** With the effort filter or sort: the files still rated by an older
   * effort model (until the next index run). */
  effort_pending?: number;
}

/** A song found in several files (versions, tab writers). */
export interface SongRow {
  /** Which song: `song=` lists its versions. */
  key: string;
  /** Its MusicBrainz song's title, else the most written one. */
  title: string;
  artist: string | null;
  year: number | null;
  length_ms: number | null;
  /** The versions the search found, of all its versions. */
  versions: number;
  total_versions: number;
  group?: string;
  cover?: string;
}

/** A row of a search by song: a file (a song found once) or a song line. */
export type SearchRow = ({ kind: "file" } & SearchHit) | ({ kind: "song" } & SongRow);

/** The rows of a page: by song as given, else each file a row. */
export function pageRows(data: SearchResults): SearchRow[] {
  return data.rows ?? data.results.map((hit): SearchRow => ({ kind: "file", ...hit }));
}

/** "Artist · 1991 · 5:31", leaving out what's missing. */
export function songSubtitle(song: SongRow): string {
  return [song.artist, song.year ? String(song.year) : "", formatLength(song.length_ms)]
    .filter((part): part is string => !!part && part.trim() !== "")
    .join(" · ");
}

export interface GroupCount {
  /** As `groupKey` (grouping.ts): the hits' `group`. */
  key: string;
  count: number;
  /** The name most of its matches write (an album's "artist␟album"). */
  name: string;
}

export interface FacetCount {
  value: string;
  count: number;
}

/** The small filter lists; artists and albums are suggested as typed. */
export interface Facets {
  tunings: FacetCount[];
  families: FacetCount[];
  /** From the files' sure MusicBrainz matches (empty without any). */
  genres?: FacetCount[];
  artist_types?: FacetCount[];
  /** ISO 3166-1 codes. */
  countries?: FacetCount[];
  /** The slowest and fastest known starting tempo (BPM). */
  tempo?: { min: number; max: number } | null;
}

export interface IndexStatus {
  enabled: boolean;
  files: number;
  failed: number;
  /** Seconds since the Unix epoch. */
  last_run: number | null;
  running: boolean;
  progress: { current: number; total: number } | null;
  /** The server's watcher keeps the index up to date (`--watch`). */
  watching?: boolean;
  /** Files still rated by an older effort model: the next run reads them. */
  effort_pending?: number;
}

/** The search box and filters; "" means unset. */
export interface SearchState {
  q: string;
  /** Typed text, found anywhere in the artist… */
  artist: string;
  /** …or exactly this artist when picked from the suggestions. */
  artist_exact: boolean;
  album: string;
  album_exact: boolean;
  /** A pinned artist's key: their files (the artist view of Favorites ›
   * Artists); "" for none. */
  artist_ref: string;
  /** Tracks in any of these tunings (none: any). */
  tunings: string[];
  /** The starting tempo's bounds (BPM); null: open. */
  tempo_min: number | null;
  tempo_max: number | null;
  family: string;
  /** "Can I play it on mine": a track (the same one as the family and
   * tunings) on at most this many strings, fitting this range (MIDI),
   * as written or moved by whole octaves; null: open. */
  max_strings: number | null;
  range_low: number | null;
  range_high: number | null;
  octave_shift: boolean;
  /** A guitar or bass track (the same one) at most this hard; "": any. */
  max_effort: EffortLevel | "";
  has_lyrics: "" | "true" | "false";
  /** Of the file's sure MusicBrainz match: a genre (the song's, else the
   * album's, else the artist's), typed text anywhere in one or exactly
   * one picked from the suggestions; the artist's type and country code. */
  genre: string;
  genre_exact: boolean;
  artist_type: string;
  country: string;
  /** Only favorites ("★ only"). */
  favorite: boolean;
  /** Tag ids: a file with one of each list, and none of `without_tags`. */
  tags: number[][];
  without_tags: number[];
  /** What's asked of the bands' songs (band, status, player). */
  bands: BandQuery;
  /** Consecutive notes of a melody ("C E G"). */
  notes: string;
  /** The notes in any key (their interval pattern). */
  any_key: boolean;
  /** The tracks sharing the longest run with the notes (at least
   * `min_run` of them), not only those playing them all. */
  run: boolean;
  min_run: number;
  /** The fewest bars in a row an exact-bars hit shares. */
  min_bars: number;
  /** A passage from a score: its runs are searched, `notes` aside. */
  passage: SearchPassage | null;
  /** Results sorted and headed by group; not a filter. */
  group: GroupBy;
  /** A row per song, the versions of one found in several files behind
   * its line; not a filter. */
  songs: boolean;
  /** The order inside the groups; not a filter. */
  sort: SearchSort;
}

/** "": relevance with free text, else artist, album, title. The version
 * sorts count the versions the search finds, with `songs` only. Easiest:
 * by the easiest track the instrument filters accept (songs by their
 * easiest version). Added: the files the index saw last first. */
export type SearchSort = "" | "title" | "most_versions" | "fewest_versions" | "easiest" | "added" | "match";

const SORTS: readonly SearchSort[] = ["title", "most_versions", "fewest_versions", "easiest", "added", "match"];

/** A search by the longest shared run: a passage, or typed notes with
 * "Longest run". */
export function isRunSearch(state: Pick<SearchState, "passage" | "run" | "notes">): boolean {
  return state.passage !== null || (state.run && state.notes.trim() !== "");
}

export function parseSearchSort(value: string | null): SearchSort {
  return SORTS.find((sort) => sort === value) ?? "";
}

/** A sort by the versions of a song (it needs a row per song). */
export function isVersionSort(sort: SearchSort): boolean {
  return sort === "most_versions" || sort === "fewest_versions";
}

export const EMPTY_SEARCH: SearchState = {
  q: "",
  artist: "",
  artist_exact: false,
  album: "",
  album_exact: false,
  artist_ref: "",
  tunings: [],
  tempo_min: null,
  tempo_max: null,
  family: "",
  max_strings: null,
  range_low: null,
  range_high: null,
  octave_shift: false,
  max_effort: "",
  has_lyrics: "",
  genre: "",
  genre_exact: false,
  artist_type: "",
  country: "",
  favorite: false,
  tags: [],
  without_tags: [],
  bands: NO_BAND_QUERY,
  notes: "",
  any_key: false,
  run: false,
  min_run: DEFAULT_MIN_RUN,
  min_bars: DEFAULT_MIN_BARS,
  passage: null,
  group: "none",
  songs: false,
  sort: "",
};

/** Bounds of a note search (as the server's). */
export const MIN_PATTERN_NOTES = 2;
export const MAX_PATTERN_NOTES = 32;

const STEP_SEMITONES: Record<string, number> = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 };

/** Typed notes as pitch classes (0 = C … 11 = B), or why they can't be
 * read — the server's rules: letters A–G in either case, each followed by
 * any `#`/`♯` or `b`/`♭`; spaces, commas and dashes ignored; a lowercase
 * `b` right after a note is a flat (`Bb`), so `AB` is A then B. */
export function parseNotes(text: string, max = MAX_PATTERN_NOTES): { notes: number[] } | { error: string } {
  const notes: number[] = [];
  let afterNote = false;
  for (const symbol of text) {
    let alteration = 0;
    if (symbol === "#" || symbol === "♯") alteration = 1;
    else if (symbol === "♭" || (symbol === "b" && afterNote)) alteration = -1;
    if (alteration !== 0) {
      if (!afterNote || notes.length === 0) return { error: "An accidental must follow a note" };
      notes[notes.length - 1] += alteration;
      continue;
    }
    if (/\s/.test(symbol) || symbol === "," || symbol === "-") {
      afterNote = false;
      continue;
    }
    const semitones = STEP_SEMITONES[symbol.toUpperCase()];
    if (semitones === undefined) return { error: `“${symbol}” isn't a note (A to G, with # or b)` };
    notes.push(semitones);
    afterNote = true;
  }
  if (notes.length < MIN_PATTERN_NOTES) return { error: `At least ${MIN_PATTERN_NOTES} notes` };
  if (notes.length > max) return { error: `At most ${max} notes` };
  return { notes: notes.map((note) => ((note % 12) + 12) % 12) };
}

/** Why the typed notes can't be searched; `null` when they can or none
 * are typed. */
export function notesProblem(text: string, run = false): string | null {
  if (text.trim() === "") return null;
  const parsed = parseNotes(text, run ? MAX_RUN_PATTERN_NOTES : MAX_PATTERN_NOTES);
  return "error" in parsed ? parsed.error : null;
}

export const PAGE_SIZE = 50;
export const SEARCH_DEBOUNCE_MS = 250;
export const SUGGEST_DEBOUNCE_MS = 150;
export const SUGGEST_LIMIT = 20;
export const MATCH_START = "\u0002";
export const MATCH_END = "\u0003";

const FILTER_KEYS = ["family", "has_lyrics", "artist_type", "country"] as const;
const TEXT_FILTERS = ["artist", "album", "genre"] as const;

/** A text filter's parameters: exact when picked, else text anywhere. */
function setTextFilter(params: URLSearchParams, state: SearchState, key: (typeof TEXT_FILTERS)[number]): void {
  const value = state[key].trim();
  if (!value) return;
  if (state[`${key}_exact`]) params.set(key, state[key]);
  else params.set(`${key}_contains`, value);
}

/** Whether anything is typed or picked (else the directory listing shows). */
export function isSearchActive(state: SearchState): boolean {
  return (
    state.q.trim() !== "" ||
    state.artist_ref !== "" ||
    state.notes.trim() !== "" ||
    state.passage !== null ||
    state.favorite ||
    state.tags.length > 0 ||
    state.without_tags.length > 0 ||
    isBandQuerySet(state.bands) ||
    TEXT_FILTERS.some((key) => state[key].trim() !== "") ||
    FILTER_KEYS.some((key) => state[key] !== "") ||
    state.tunings.length > 0 ||
    state.tempo_min !== null ||
    state.tempo_max !== null ||
    state.max_strings !== null ||
    state.range_low !== null ||
    state.range_high !== null ||
    state.max_effort !== ""
  );
}

/** Where the instrument filters (strings, range, octave shift, effort)
 * are remembered (local storage): the user's own instrument and level. */
export const PREF_SEARCH_INSTRUMENT = "searchInstrument";

/** The strings choices: at most this many. */
export const STRING_CHOICES = [4, 5, 6, 7, 8] as const;

/** The range choices (MIDI): A0 to C8, a full piano. */
export const RANGE_LOWEST = 21;
export const RANGE_HIGHEST = 108;

export interface InstrumentFilter {
  max_strings: number | null;
  range_low: number | null;
  range_high: number | null;
  octave_shift: boolean;
  max_effort: EffortLevel | "";
}

export const NO_INSTRUMENT_FILTER: InstrumentFilter = {
  max_strings: null,
  range_low: null,
  range_high: null,
  octave_shift: false,
  max_effort: "",
};

/** A whole number from `low` to `high`, else null. */
function within(value: unknown, low: number, high: number): number | null {
  return typeof value === "number" && Number.isInteger(value) && value >= low && value <= high ? value : null;
}

/** The remembered instrument filters (JSON); none when unreadable. A range
 * upside down loses its high bound. */
export function parseSavedInstrument(text: string | null): InstrumentFilter {
  try {
    const value: unknown = JSON.parse(text ?? "null");
    if (typeof value !== "object" || value === null) return { ...NO_INSTRUMENT_FILTER };
    const saved = value as Record<string, unknown>;
    const low = within(saved.range_low, RANGE_LOWEST, RANGE_HIGHEST);
    const high = within(saved.range_high, RANGE_LOWEST, RANGE_HIGHEST);
    return {
      max_strings: within(saved.max_strings, 1, 12),
      range_low: low,
      range_high: low !== null && high !== null && high < low ? null : high,
      octave_shift: saved.octave_shift === true,
      max_effort: parseEffortLevel(saved.max_effort),
    };
  } catch {
    return { ...NO_INSTRUMENT_FILTER };
  }
}

/** A range bound's choice: "E2", "C4 (middle C)". */
export function rangeChoiceLabel(midi: number): string {
  return midi === 60 ? `${pitchName(midi)} (middle C)` : pitchName(midi);
}

/** "Range: C3–C7 (49 keys)", "Range: from E2", "Range: up to C6", "Range: any". */
export function rangeLabel(low: number | null, high: number | null): string {
  if (low !== null && high !== null) {
    return `Range: ${pitchName(low)}–${pitchName(high)} (${high - low + 1} keys)`;
  }
  if (low !== null) return `Range: from ${pitchName(low)}`;
  if (high !== null) return `Range: up to ${pitchName(high)}`;
  return "Range: any";
}

/** Where the checked tunings are remembered (local storage). */
export const PREF_SEARCH_TUNINGS = "searchTunings";

/** The remembered tunings (a JSON list of names); none when unreadable. */
export function parseSavedTunings(text: string | null): string[] {
  try {
    const value: unknown = JSON.parse(text ?? "[]");
    return Array.isArray(value) ? value.filter((name): name is string => typeof name === "string" && name !== "") : [];
  } catch {
    return [];
  }
}

/** The tuning dropdown's label: "Tuning", "Drop D", "Tunings (3)". */
export function tuningSummary(tunings: string[]): string {
  if (tunings.length === 0) return "Tuning";
  if (tunings.length === 1) return tunings[0];
  return `Tunings (${tunings.length})`;
}

/** The tempo sliders' ends: the library's range in whole BPM. */
export function tempoBounds(range: { min: number; max: number }): { min: number; max: number } {
  const min = Math.floor(range.min);
  return { min, max: Math.max(min, Math.ceil(range.max)) };
}

/** The tempo filter of the sliders: a thumb at its end is no bound. */
export function tempoFilter(
  low: number,
  high: number,
  bounds: { min: number; max: number },
): { tempo_min: number | null; tempo_max: number | null } {
  const [slowest, fastest] = low <= high ? [low, high] : [high, low];
  return {
    tempo_min: slowest > bounds.min ? slowest : null,
    tempo_max: fastest < bounds.max ? fastest : null,
  };
}

/** "Tempo: any", "Tempo: 80–140 BPM", "Tempo: from 80 BPM", "Tempo: up to 140 BPM". */
export function tempoLabel(min: number | null, max: number | null): string {
  if (min !== null && max !== null) return `Tempo: ${min}–${max} BPM`;
  if (min !== null) return `Tempo: from ${min} BPM`;
  if (max !== null) return `Tempo: up to ${max} BPM`;
  return "Tempo: any";
}

/** `/api/search`'s query string for a page of results. */
export function searchQueryString(state: SearchState, offset = 0, limit = PAGE_SIZE): string {
  const params = new URLSearchParams();
  const q = state.q.trim();
  if (q) params.set("q", q);
  if (state.artist_ref) params.set("artist_ref", state.artist_ref);
  for (const key of TEXT_FILTERS) setTextFilter(params, state, key);
  for (const key of FILTER_KEYS) {
    if (state[key] !== "") params.set(key, state[key]);
  }
  // Several tunings, one per line (a name has no line break).
  if (state.tunings.length > 0) params.set("tuning", state.tunings.join("\n"));
  if (state.tempo_min !== null) params.set("tempo_min", String(state.tempo_min));
  if (state.tempo_max !== null) params.set("tempo_max", String(state.tempo_max));
  if (state.max_strings !== null) params.set("strings", String(state.max_strings));
  if (state.range_low !== null) params.set("range_low", String(state.range_low));
  if (state.range_high !== null) params.set("range_high", String(state.range_high));
  if (state.octave_shift && (state.range_low !== null || state.range_high !== null)) {
    params.set("octave_shift", "true");
  }
  if (state.max_effort !== "") params.set("effort", state.max_effort);
  if (state.favorite) params.set("favorite", "true");
  if (state.tags.length > 0) params.set("tags", state.tags.map((ids) => ids.join(",")).join("\n"));
  if (state.without_tags.length > 0) params.set("without_tags", state.without_tags.join(","));
  bandParams(state.bands, params);
  const notes = state.notes.trim();
  if (state.passage) {
    // A passage's runs: the typed notes aside.
    const passage = state.passage;
    params.set(isBarsPassage(passage) ? "bars" : "passage", passage.passage);
    if (passage.path !== null) {
      params.set("passage_path", passage.path);
      params.set("passage_track", String(passage.track));
      params.set("passage_first", String(passage.first));
      params.set("passage_last", String(passage.last));
    }
  } else if (notes) {
    params.set("notes", notes);
    if (state.run) params.set("run", "true");
  }
  if (state.passage || notes) {
    if (state.any_key) params.set("any_key", "true");
    if (isBarsPassage(state.passage)) {
      const minBars = clampMinBars(state.min_bars);
      if (minBars !== DEFAULT_MIN_BARS) params.set("min_bars", String(minBars));
    } else {
      const minRun = clampMinRun(state.min_run);
      if (isRunSearch(state) && minRun !== DEFAULT_MIN_RUN) params.set("min_run", String(minRun));
    }
  }
  if (state.group !== "none") params.set("group", state.group);
  if (state.songs) params.set("songs", "true");
  // The version sorts need a row per song.
  if (
    state.sort === "title" || state.sort === "easiest" || state.sort === "added" ||
    (state.sort === "match" && isRunSearch(state)) ||
    (state.songs && isVersionSort(state.sort))
  ) {
    params.set("sort", state.sort);
  }
  params.set("limit", String(limit));
  if (offset > 0) params.set("offset", String(offset));
  return params.toString();
}

/** The most versions a song line lists when opened. */
export const SONG_VERSIONS_LIMIT = 200;

/** `/api/search`'s query string for the versions of the song `key` that
 * the search `state` finds (its grouping kept: the key is within it). */
export function songVersionsQueryString(state: SearchState, key: string): string {
  const params = new URLSearchParams(searchQueryString({ ...state, songs: false }, 0, SONG_VERSIONS_LIMIT));
  params.set("song", key);
  return params.toString();
}

/** `/api/search/suggest`'s query string: artists, or albums of the artist
 * set in `state`. */
export function suggestQueryString(field: "artist" | "album", text: string, state: SearchState): string {
  const params = new URLSearchParams({ field });
  const typed = text.trim();
  if (typed) params.set("q", typed);
  if (field === "album") {
    setTextFilter(params, state, "artist");
    if (state.artist_ref) params.set("artist_ref", state.artist_ref);
  }
  params.set("limit", String(SUGGEST_LIMIT));
  return params.toString();
}

/** The genres to suggest for `typed`, from the facets' list (every genre
 * under the root, with its files): those starting with it first, then
 * those containing it, case and accents ignored, the most used first;
 * nothing typed, the most used. At most `limit`. */
export function genreSuggestions(genres: FacetCount[], typed: string, limit = SUGGEST_LIMIT): FacetCount[] {
  const scored = genres.flatMap((genre) => {
    if (!typed.trim()) return [{ genre, score: 1 }];
    const range = matchRange(genre.value, typed);
    return range ? [{ genre, score: range[0] === 0 ? 2 : 1 }] : [];
  });
  scored.sort((left, right) =>
    right.score - left.score ||
    right.genre.count - left.genre.count ||
    left.genre.value.localeCompare(right.genre.value)
  );
  return scored.slice(0, limit).map(({ genre }) => genre);
}

/** The highlighted suggestion after a step (±1), wrapping; -1 is none. */
export function moveActive(current: number, count: number, step: 1 | -1): number {
  if (count === 0) return -1;
  if (current < 0) return step === 1 ? 0 : count - 1;
  return (current + step + count) % count;
}

/** One character as the server folds it: lower case, no accents. */
function foldChar(character: string): string {
  return character.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase();
}

/** Where `typed` is in `value`, case and accents ignored, as [start, end)
 * in `value`; `null` when it isn't, or nothing is typed. */
export function matchRange(value: string, typed: string): [number, number] | null {
  const needle = [...typed.trim()].map(foldChar).join("");
  if (!needle) return null;
  // The folded value, and where each folded character came from.
  let folded = "";
  const origins: number[] = [];
  let offset = 0;
  for (const character of value) {
    const piece = foldChar(character);
    folded += piece;
    for (let index = 0; index < piece.length; index++) origins.push(offset);
    offset += character.length;
  }
  const found = folded.indexOf(needle);
  if (found < 0) return null;
  const last = found + needle.length - 1;
  const end = origins[last] + ([...value.slice(origins[last])][0]?.length ?? 1);
  return [origins[found], end];
}

/** A result's heading: its title, else its file name. */
/** A file format's tag and name: `.gpx` is GP6, `.gp` GP7 or later (the
 * extension doesn't tell 7 from 8). */
const FORMATS: Record<string, { tag: string; name: string }> = {
  gp3: { tag: "GP3", name: "Guitar Pro 3" },
  gp4: { tag: "GP4", name: "Guitar Pro 4" },
  gp5: { tag: "GP5", name: "Guitar Pro 5" },
  gpx: { tag: "GP6", name: "Guitar Pro 6" },
  gp: { tag: "GP7+", name: "Guitar Pro 7 or later" },
  mscz: { tag: "MSCZ", name: "MuseScore" },
  abc: { tag: "ABC", name: "ABC notation" },
};

/** The tag a result shows for its format ("GP5", "GP7+", "MSCZ"…) and
 * the format's name; an unknown one by its extension. */
export function formatInfo(format: string): { tag: string; name: string } {
  const extension = format.trim().toLowerCase();
  return FORMATS[extension] ?? { tag: extension.toUpperCase(), name: extension.toUpperCase() };
}

/** Whether the file's format leaves its lyrics unread (the index can't
 * tell "no lyrics" there): a track without a lyrics answer. */
export function lyricsUnread(hit: Pick<SearchHit, "tracks">): boolean {
  return hit.tracks.some((track) => track.has_lyrics === null);
}

export function hitTitle(hit: SearchHit): string {
  return hit.title.trim() || baseName(hit.path);
}

/** "Artist · Album · 1991 · 3:55", leaving out what's missing (the year
 * and length come from a MusicBrainz match). */
export function hitSubtitle(hit: SearchHit): string {
  return [hit.artist, hit.album, hit.year ? String(hit.year) : "", formatLength(hit.length_ms)]
    .filter((part): part is string => !!part && part.trim() !== "")
    .join(" · ");
}

/** MusicBrainz's codes for areas that aren't a country. */
const AREA_CODES: Record<string, string> = { XW: "Worldwide", XE: "Europe" };

/** A country's name in the browser's language ("GB" → "United Kingdom"),
 * the code itself when unknown. */
export function countryName(code: string, locale?: string): string {
  if (AREA_CODES[code]) return AREA_CODES[code];
  try {
    return new Intl.DisplayNames(locale ? [locale] : undefined, { type: "region" }).of(code) ?? code;
  } catch {
    return code;
  }
}

/** The 10.1 indicator inputs of an indexed track. */
function asTrackInfo(track: IndexedTrack): TrackInfo {
  return {
    index: track.index,
    name: track.name,
    string_count: track.string_count,
    tuning: [],
    tuning_name: track.tuning_name,
    capo: track.capo,
    is_percussion: track.is_percussion,
    has_tab: track.has_tab,
    has_lyrics: track.has_lyrics,
    has_chords: track.has_chords,
    filled_measures: 0,
    fill_ratio: track.fill_ratio,
    occupancy: [],
  };
}

type ContentKind = Exclude<TrackIconKind, "single" | "chord" | "arpeggio" | "thumb">;

const ICON_LABELS: Record<ContentKind, string> = {
  lyrics: "Lyrics",
  chords: "Chord symbols",
  tab: "Tab",
  setup: "Capo / tuning",
  drums: "Drums",
};

/** A file's icons: each 10.1 icon some track has, once, its tooltip naming
 * the tracks ("Lyrics: Vocals, Choir"); then the playing styles some track
 * reaches `thresholdPct` in, with each track's share. */
export function hitIcons(tracks: IndexedTrack[], thresholdPct = DEFAULT_STYLE_THRESHOLD_PCT): TrackIcon[] {
  const byKind = new Map<TrackIconKind, { glyph: string; names: string[] }>();
  for (const track of tracks) {
    for (const icon of trackIcons(asTrackInfo(track))) {
      const entry = byKind.get(icon.kind) ?? { glyph: icon.glyph, names: [] };
      entry.names.push(track.name || `Track ${track.index + 1}`);
      byKind.set(icon.kind, entry);
    }
  }
  const order: ContentKind[] = ["lyrics", "chords", "tab", "setup", "drums"];
  const content = order.flatMap((kind) => {
    const entry = byKind.get(kind);
    return entry ? [{ kind, glyph: entry.glyph, title: `${ICON_LABELS[kind]}: ${entry.names.join(", ")}` }] : [];
  });
  return [...content, ...fileStyleIcons(tracks, thresholdPct)];
}

/** One line per track: "Lead – Distortion Guitar – Drop D · Capo 2 – 6 of
 * 7 strings · E2–E5". */
export function hitTooltip(hit: SearchHit): string {
  const lines = hit.tracks.map((track) => {
    const parts = [track.name || `Track ${track.index + 1}`, track.instrument];
    const setup: string[] = [];
    if (track.has_tab && track.tuning_name) setup.push(track.tuning_name);
    if (track.has_tab && !track.tuning_name) setup.push("Custom tuning");
    if (track.capo > 0) setup.push(`Capo ${track.capo}`);
    if (setup.length > 0) parts.push(setup.join(" · "));
    const needs: string[] = [];
    const used = track.strings_used;
    if (used != null && used < track.string_count) needs.push(`${used} of ${track.string_count} strings`);
    if (track.pitch_low != null && track.pitch_high != null) {
      needs.push(`${pitchName(track.pitch_low)}–${pitchName(track.pitch_high)}`);
    }
    if (needs.length > 0) parts.push(needs.join(" · "));
    return parts.join(" – ");
  });
  return [hit.path, ...lines].join("\n");
}

/** A hit's note match with its track's name (`Track 2` without one). */
export interface NamedNoteMatch extends NoteMatch {
  name: string;
}

/** The hit's note matches, each with its track's name. */
export function namedNoteMatches(hit: SearchHit): NamedNoteMatch[] {
  return (hit.note_matches ?? []).map((found) => {
    const track = hit.tracks.find((candidate) => candidate.index === found.track);
    return { ...found, name: track?.name.trim() || `Track ${found.track + 1}` };
  });
}

/** "Notes: Lead (bar 12), Bass (bar 3)"; `null` without a note match. */
export function hitNoteLine(hit: SearchHit): string | null {
  const matches = namedNoteMatches(hit);
  if (matches.length === 0) return null;
  return `Notes: ${matches.map((found) => `${found.name} (bar ${found.bar})`).join(", ")}`;
}

export interface SnippetSegment {
  text: string;
  match: boolean;
}

/** A snippet split into plain and matched runs, for safe highlighting. */
export function snippetSegments(snippet: string): SnippetSegment[] {
  const segments: SnippetSegment[] = [];
  let match = false;
  let current = "";
  const flush = () => {
    if (current) segments.push({ text: current, match });
    current = "";
  };
  for (const char of snippet) {
    if (char === MATCH_START || char === MATCH_END) {
      flush();
      match = char === MATCH_START;
    } else {
      current += char;
    }
  }
  flush();
  return segments;
}

/** "1 234" (narrow no-break space between thousands). */
/** "3:55"; "" without a length. */
export function formatLength(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || ms <= 0) return "";
  const seconds = Math.round(ms / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

export function formatCount(count: number): string {
  return Math.round(count)
    .toString()
    .replace(/\B(?=(\d{3})+(?!\d))/g, " ");
}

function plural(count: number, word: string): string {
  return `${formatCount(count)} ${word}${count === 1 ? "" : "s"}`;
}

/** "2026-11-29 14:02" in local time. */
export function formatTimestamp(seconds: number): string {
  const date = new Date(seconds * 1000);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(
    date.getMinutes(),
  )}`;
}

/** The status line in Settings. */
export function formatIndexStatus(status: IndexStatus): string {
  if (!status.enabled) return "Disabled on this server (--no-index)";
  if (status.running) {
    return status.progress
      ? `Indexing ${formatCount(status.progress.current)}/${formatCount(status.progress.total)}…`
      : "Indexing…";
  }
  if (status.last_run === null) return "Not indexed yet";
  const parts = [plural(status.files, "file")];
  if (status.failed > 0) parts.push(`${formatCount(status.failed)} failed`);
  parts.push(`last run ${formatTimestamp(status.last_run)}`);
  return parts.join(" · ");
}

/** "123 results" / "No match". */
export function formatResultCount(total: number): string {
  return total === 0 ? "No match" : plural(total, "result");
}

/** Facet options: "Metallica (12)". */
export function facetLabel(facet: FacetCount): string {
  return `${facet.value} (${formatCount(facet.count)})`;
}

/** What an index run's SSE stream reports. */
export type IndexEvent =
  | { type: "progress"; file: string; current: number; total: number }
  | { type: "done"; files: number; failed: number; indexed: number; removed: number; added?: number }
  | { type: "error"; message: string };

/** The summary toast of a finished run. */
export function runSummary(event: Extract<IndexEvent, { type: "done" }>): string {
  const parts = [`${plural(event.files, "file")} indexed`];
  if (event.failed > 0) parts.push(`${formatCount(event.failed)} failed`);
  if ((event.added ?? 0) > 0) parts.push(`${formatCount(event.added ?? 0)} new`);
  if (event.removed > 0) parts.push(`${formatCount(event.removed)} removed`);
  return parts.join(" · ");
}

/** A function that runs `action` once calls stop for `delayMs`. */
export function debounce<Args extends unknown[]>(
  action: (...args: Args) => void,
  delayMs: number,
): { call: (...args: Args) => void; cancel: () => void } {
  let timer: ReturnType<typeof setTimeout> | null = null;
  const cancel = () => {
    if (timer !== null) clearTimeout(timer);
    timer = null;
  };
  return {
    call: (...args: Args) => {
      cancel();
      timer = setTimeout(() => {
        timer = null;
        action(...args);
      }, delayMs);
    },
    cancel,
  };
}

/** Requests of which only the latest matters (each keystroke's search):
 * starting one aborts the one before, so the server stops it too. */
export interface LatestRequest {
  /** The signal of a new request; the one before is aborted. */
  next: () => AbortSignal;
  /** Abort the request in flight, if any. */
  cancel: () => void;
}

export function latestRequest(): LatestRequest {
  let controller: AbortController | null = null;
  const cancel = () => {
    controller?.abort();
    controller = null;
  };
  return {
    next: () => {
      cancel();
      controller = new AbortController();
      return controller.signal;
    },
    cancel,
  };
}
