// Correcting a score's MusicBrainz match by hand (docs/Roadmap-musicbrainz.md,
// phase 6): the "Not this?" picker and the Review page of unsure matches.
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. `main.ts` renders them.

import type { FileRef } from "./musicbrainz";
import { shownFolder } from "./paths";
import { formatCount, formatLength } from "./search";

export interface AlbumBrief {
  mbid: string;
  title: string;
  type: string | null;
  year: number | null;
}

export interface ArtistBrief {
  mbid: string;
  name: string;
  type: string | null;
  country: string | null;
  area: string | null;
  /** Its albums known on the server. */
  albums: number;
}

/** A song offered for a file (`GET /api/musicbrainz/candidates`). */
export interface SongCandidate {
  mbid: string;
  title: string;
  artist_mbid: string;
  artist: string;
  year: number | null;
  length_ms: number | null;
  /** The album it would be matched on. */
  album: AlbumBrief | null;
  /** The albums it's on, when MusicBrainz's search told. */
  albums: AlbumBrief[];
  /** 0–100, as the crawler would rate it for the file. */
  confidence: number;
  /** The file's match now. */
  current: boolean;
  /** Found by asking MusicBrainz. */
  searched: boolean;
}

export interface Candidates {
  songs: SongCandidate[];
  artists: ArtistBrief[];
  current_artist: string | null;
  /** Other files a choice also applies to. */
  same_files: number;
  searched: boolean;
}

/** A choice made by hand (`POST /api/musicbrainz/choose`). */
export type Choice =
  | { kind: "song"; song: string; album?: string | null }
  | { kind: "artist"; artist: string }
  | { kind: "none" }
  | { kind: "confirm" };

/** An unsure match to review (`GET /api/musicbrainz/unsure`). */
export interface UnsureRow {
  file: FileRef;
  file_title: string;
  confidence: number;
  artist: string | null;
  album: string | null;
  song: string | null;
  year: number | null;
  cover?: string;
}

export interface UnsurePage {
  total: number;
  rows: UnsureRow[];
}

export const REVIEW_PAGE_SIZE = 50;

/** `/api/musicbrainz/candidates`' query: the file, what to look for when
 * it isn't the file's artist and title, and whether to ask MusicBrainz. */
export function candidatesQuery(file: FileRef, search: { artist: string; title: string } | null, remote: boolean): string {
  const params = new URLSearchParams({ path: file.path });
  for (const key of ["artist", "title", "album"] as const) {
    const value = file[key]?.trim();
    if (value) params.set(key, value);
  }
  if (search) {
    const artist = search.artist.trim();
    const title = search.title.trim();
    if (artist !== (file.artist ?? "").trim() || title !== (file.title ?? "").trim()) {
      if (artist) params.set("search_artist", artist);
      if (title) params.set("search_title", title);
    }
  }
  if (remote) params.set("remote", "true");
  return params.toString();
}

/** "Innuendo (1991)", "Innuendo". */
export function albumLabel(album: AlbumBrief): string {
  const kind = album.type && album.type !== "Album" ? ` · ${album.type}` : "";
  return `${album.title}${album.year ? ` (${album.year})` : ""}${kind}`;
}

/** A song's line: "Queen · Innuendo (1991) · 6:32". */
export function songFacts(song: SongCandidate): string {
  return [song.artist, song.album ? albumLabel(song.album) : "", song.year && !song.album?.year ? String(song.year) : "", formatLength(song.length_ms)]
    .filter((part) => !!part)
    .join(" · ");
}

/** "90 %". */
export function confidenceLabel(confidence: number): string {
  return `${Math.round(Math.min(100, Math.max(0, confidence)))} %`;
}

/** The albums a chosen song can be put on: its own (the search's) first,
 * then the artist's others; each once. */
export function albumChoices(song: SongCandidate, artistAlbums: AlbumBrief[]): AlbumBrief[] {
  const seen = new Set<string>();
  const choices: AlbumBrief[] = [];
  for (const album of [...(song.album ? [song.album] : []), ...song.albums, ...artistAlbums]) {
    if (seen.has(album.mbid)) continue;
    seen.add(album.mbid);
    choices.push(album);
  }
  return choices;
}

/** Who a choice is written for. */
export function scopeLabel(sameFiles: number): string {
  if (sameFiles <= 0) return "Applies to this file.";
  const others = sameFiles === 1 ? "1 other file" : `${formatCount(sameFiles)} other files`;
  return `Applies to this file and ${others} with the same artist and title.`;
}

/** "Person · 🇬🇧 United Kingdom · 12 albums". */
export function artistFacts(artist: ArtistBrief, flag: (code: string | null) => string): string {
  const place = [flag(artist.country), artist.area ?? artist.country ?? ""].filter(Boolean).join(" ");
  const albums = artist.albums === 1 ? "1 album" : `${formatCount(artist.albums)} albums`;
  return [artist.type ?? "", place, artist.albums > 0 ? albums : ""].filter(Boolean).join(" · ");
}

/** What an unsure row was matched to: "All God's People — Queen · Innuendo (1991)". */
export function unsureMatchLine(row: UnsureRow): string {
  const what = [row.song, row.artist].filter((part) => !!part).join(" — ");
  const album = row.album ? `${row.album}${row.year ? ` (${row.year})` : ""}` : row.year ? String(row.year) : "";
  return [what || "Unknown", album].filter((part) => !!part).join(" · ");
}

/** The file's own line: "Queen · /music/queen". */
export function unsureFileLine(row: UnsureRow): string {
  const folder = shownFolder(row.file.path);
  return [row.file.artist?.trim(), folder].filter((part) => !!part).join(" · ");
}

/** "12 unsure matches to review", "" for none. */
export function reviewCountLabel(total: number): string {
  if (total <= 0) return "";
  return total === 1 ? "1 unsure match to review" : `${formatCount(total)} unsure matches to review`;
}
