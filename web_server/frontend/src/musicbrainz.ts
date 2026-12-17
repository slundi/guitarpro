// MusicBrainz metadata (docs/Roadmap-musicbrainz.md): what the server's
// database holds, shown in Settings.
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. `main.ts` renders them.

import { baseName } from "./paths";
import { type ArtistRef, countryName, type FacetCount, facetLabel, formatCount, formatLength, formatTimestamp } from "./search";

/** `GET /api/musicbrainz/status`. */
export interface MusicBrainzStatus {
  /** `false` with `--no-musicbrainz` (or no database): the counts are 0. */
  enabled: boolean;
  artists: number;
  albums: number;
  songs: number;
  /** Score files under the root with a match… */
  files_matched: number;
  /** …of which automatic and below the confidence shown as fact. */
  unsure: number;
  /** Files waiting for the crawler. */
  queued: number;
  /** The dump imported last. */
  dump: { folder: string; imported_at: number | null } | null;
  crawler: CrawlerStatus;
  import: ImportStatus;
}

/** A dump import (phase 4). */
export interface ImportStatus {
  running: boolean;
  /** The dump being (or last) imported. */
  folder: string | null;
  /** "artist", "release-group", "release", then "matching". */
  pass: string | null;
  /** 1 to 3, 4 for matching. */
  step: number;
  received: number;
  size: number | null;
  decoded: number;
  decoded_size: number | null;
  lines: number;
  kept: number;
  outcome: string | null;
  error: string | null;
  /** The newest dump on data.metabrainz.org, when known. */
  latest: string | null;
}

function gigabytes(bytes: number): string {
  return (bytes / 1e9).toFixed(1);
}

/** The import's line: what it does now, or how it ended; "" when none ran. */
export function formatImport(status: MusicBrainzStatus): string {
  const job = status.import;
  if (!status.enabled) return "";
  if (job.running) {
    if (job.pass === "matching") return "Importing: matching the library…";
    if (!job.pass) return "Importing: asking for the newest dump…";
    const parts = [`Importing ${job.pass} (${job.step}/3)`];
    if (job.size) parts.push(`${gigabytes(job.received)} of ${gigabytes(job.size)} GB received`);
    if (job.decoded_size) parts.push(`${Math.floor((job.decoded / job.decoded_size) * 100)} % decoded`);
    parts.push(`${formatCount(job.lines)} lines`, `${formatCount(job.kept)} kept`);
    return parts.join(" · ");
  }
  if (job.error) return `Last import failed: ${job.error}`;
  return job.outcome ? `Last import: ${job.outcome}` : "";
}

/** "A newer dump is out" when the newest isn't the one imported. */
export function newerDump(status: MusicBrainzStatus): string | null {
  const latest = status.import.latest;
  if (!status.enabled || !latest || status.import.running) return null;
  return latest !== status.dump?.folder ? latest : null;
}

/** What the crawler does. */
export interface CrawlerStatus {
  busy: boolean;
  /** The file it works on. */
  current: string | null;
  /** Files done since the server started. */
  done: number;
  last_error: string | null;
  /** Files of the whole-library run still queued (0: not running). */
  library_queued: number;
  /** Requests sent to MusicBrainz since the server started. */
  requests: number;
}

/** Whether the crawler has work (Settings refreshes the line meanwhile). */
export function crawlerActive(status: MusicBrainzStatus): boolean {
  return status.enabled && (status.crawler.busy || status.queued > 0 || status.import.running);
}

/** The crawler's line: "Looking up Queen - Innuendo.gp5 · 1 234 queued · 56 done · 120 requests". */
export function formatCrawler(status: MusicBrainzStatus): string {
  if (!status.enabled) return "";
  const { crawler } = status;
  const parts: string[] = [];
  if (crawler.busy && crawler.current) parts.push(`Looking up ${baseName(crawler.current)}`);
  else parts.push(status.queued > 0 ? "Waiting" : "Idle");
  if (status.queued > 0) {
    const library = crawler.library_queued > 0 ? ` (${formatCount(crawler.library_queued)} of the library)` : "";
    parts.push(`${formatCount(status.queued)} queued${library}`);
  }
  if (crawler.done > 0) parts.push(`${formatCount(crawler.done)} done`);
  if (crawler.requests > 0) parts.push(counted(crawler.requests, "request"));
  const line = parts.join(" · ");
  return crawler.last_error ? `${line} — last error: ${crawler.last_error}` : line;
}

function counted(count: number, word: string): string {
  return `${formatCount(count)} ${word}${count === 1 ? "" : "s"}`;
}

/** The Settings line: "12 artists · 30 albums · 120 songs · 80 files matched (5 unsure) · …". */
export function formatMusicBrainzStatus(status: MusicBrainzStatus): string {
  if (!status.enabled) return "Disabled on this server (--no-musicbrainz)";
  const empty = status.artists + status.albums + status.songs + status.files_matched + status.queued === 0;
  if (empty && !status.dump) return "Nothing looked up yet";
  const parts = [
    counted(status.artists, "artist"),
    counted(status.albums, "album"),
    counted(status.songs, "song"),
    `${counted(status.files_matched, "file")} matched` + (status.unsure > 0 ? ` (${formatCount(status.unsure)} unsure)` : ""),
  ];
  if (status.queued > 0) parts.push(`${formatCount(status.queued)} queued`);
  if (status.dump) {
    const when = status.dump.imported_at === null ? "" : `, imported ${formatTimestamp(status.dump.imported_at / 1000)}`;
    parts.push(`dump ${status.dump.folder}${when}`);
  } else {
    parts.push("no dump imported");
  }
  return parts.join(" · ");
}

// ── What the open score is (phase 3) ─────────────────────────────────────────

export type LookupState = "off" | "none" | "queued" | "looking" | "matched" | "nomatch";

export interface MbLink {
  type: string;
  url: string;
}

/** `GET /api/score/{id}/musicbrainz`. */
export interface FileDetails {
  state: LookupState;
  confidence: number | null;
  unsure: boolean;
  chosen_by_hand: boolean;
  artist: {
    mbid: string;
    name: string;
    type: string | null;
    country: string | null;
    area: string | null;
    genres: string[];
    links: MbLink[];
  } | null;
  album: {
    mbid: string;
    title: string;
    type: string | null;
    year: number | null;
    genres: string[];
    links: MbLink[];
  } | null;
  song: {
    mbid: string;
    title: string;
    year: number | null;
    length_ms: number | null;
    /** `null`: not fetched. */
    genres: string[] | null;
  } | null;
  /** The score's file and metadata, to correct its match (none for an
   * upload). */
  file?: FileRef | null;
  /** Who the score's artist is, to pin: the MusicBrainz artist shown, else
   * the one the file names. */
  artist_ref?: ArtistRef | null;
}

/** A file whose match is corrected: where it is, what its metadata says. */
export interface FileRef {
  path: string;
  artist?: string | null;
  title?: string | null;
  album?: string | null;
}

/** An album's cover, served (and fetched on first ask) by the server. */
export function coverUrl(albumMbid: string): string {
  return `/api/musicbrainz/cover/${encodeURIComponent(albumMbid)}`;
}

/** The flag emoji of an ISO 3166-1 code ("GB" → 🇬🇧); "" for codes that
 * aren't one country (MusicBrainz's XW worldwide, XE Europe…). */
export function countryFlag(code: string | null): string {
  if (!code || !/^[A-Z]{2}$/.test(code) || code.startsWith("X")) return "";
  return String.fromCodePoint(...[...code].map((letter) => 0x1f1e6 + letter.charCodeAt(0) - 65));
}

/** A filter's option: what's sent, and what's shown. */
export interface FacetOption {
  value: string;
  label: string;
}

/** The country filter's options, by name: "🇬🇧 United Kingdom (12)". */
export function countryOptions(countries: FacetCount[], locale?: string): FacetOption[] {
  return countries
    .map((facet) => {
      const name = countryName(facet.value, locale);
      const flag = countryFlag(facet.value);
      return { value: facet.value, name, label: facetLabel({ value: flag ? `${flag} ${name}` : name, count: facet.count }) };
    })
    .sort((left, right) => left.name.localeCompare(right.name, locale))
    .map(({ value, label }) => ({ value, label }));
}

/** Link types worth showing, in this order, with their label. */
const LINK_LABELS: Array<[string, string]> = [
  ["official homepage", "Homepage"],
  ["wikidata", "Wikidata"],
  ["wikipedia", "Wikipedia"],
  ["discogs", "Discogs"],
  ["allmusic", "AllMusic"],
  ["bandcamp", "Bandcamp"],
  ["songkick", "Songkick"],
  ["last.fm", "Last.fm"],
  ["setlistfm", "setlist.fm"],
  ["lyrics", "Lyrics"],
  ["youtube", "YouTube"],
  ["soundcloud", "SoundCloud"],
];
const MAX_LINKS = 8;

/** The links to show: known kinds first, in a fixed order, one per kind. */
export function shownLinks(links: MbLink[]): Array<{ label: string; url: string }> {
  const shown: Array<{ label: string; url: string }> = [];
  for (const [type, label] of LINK_LABELS) {
    const link = links.find((candidate) => candidate.type.toLowerCase() === type && /^https?:\/\//.test(candidate.url));
    if (link) shown.push({ label, url: link.url });
  }
  return shown.slice(0, MAX_LINKS);
}

export { formatLength };

export interface DetailsSection {
  heading: "Artist" | "Album" | "Song";
  title: string;
  facts: string[];
  genres: string[];
  /** Where the genres come from when not its own ("album", "artist"). */
  genresFrom: string | null;
  links: Array<{ label: string; url: string }>;
}

export interface DetailsView {
  /** The album's cover, or none. */
  cover: string | null;
  /** A line instead of the sections (looking up, not found…), or null. */
  notice: string | null;
  unsure: boolean;
  sections: DetailsSection[];
  /** "Not this?" can be offered (a file from disk, looked up). */
  correctable: boolean;
}

/** Whether the match of the score can be corrected from its popover. */
function canCorrect(details: FileDetails): boolean {
  return !!details.file && ["matched", "nomatch", "none"].includes(details.state);
}

const NOTICES: Record<Exclude<LookupState, "matched">, string | null> = {
  off: null,
  none: "Not found on MusicBrainz",
  queued: "Waiting to be looked up on MusicBrainz…",
  looking: "Looking up on MusicBrainz…",
  nomatch: "Not on MusicBrainz (said by hand)",
};

/** What the score bar's popover shows. */
export function detailsView(details: FileDetails): DetailsView {
  if (details.state !== "matched") {
    return { cover: null, notice: NOTICES[details.state], unsure: false, sections: [], correctable: canCorrect(details) };
  }
  const { artist, album, song } = details;
  const sections: DetailsSection[] = [];
  if (artist) {
    const flag = countryFlag(artist.country);
    const place = artist.area ?? artist.country ?? "";
    sections.push({
      heading: "Artist",
      title: artist.name,
      facts: [artist.type ?? "", [flag, place].filter(Boolean).join(" ")].filter(Boolean),
      genres: artist.genres.slice(0, 6),
      genresFrom: null,
      links: shownLinks(artist.links),
    });
  }
  if (album) {
    sections.push({
      heading: "Album",
      title: album.title,
      facts: [album.type ?? "", album.year ? String(album.year) : ""].filter(Boolean),
      genres: album.genres.slice(0, 6),
      genresFrom: null,
      links: shownLinks(album.links),
    });
  }
  if (song) {
    const own = song.genres ?? [];
    const [genres, genresFrom] = own.length > 0
      ? [own, null]
      : album && album.genres.length > 0
        ? [album.genres, "album"]
        : [artist?.genres ?? [], artist && artist.genres.length > 0 ? "artist" : null];
    sections.push({
      heading: "Song",
      title: song.title,
      facts: [song.year ? `First released ${song.year}` : "", formatLength(song.length_ms)].filter(Boolean),
      genres: genres.slice(0, 6),
      genresFrom,
      links: [],
    });
  }
  return {
    cover: album ? coverUrl(album.mbid) : null,
    notice: null,
    unsure: details.unsure,
    correctable: canCorrect(details),
    sections,
  };
}

/** Whether the popover should ask again soon (the lookup isn't over). */
export function lookupPending(details: FileDetails): boolean {
  return details.state === "queued" || details.state === "looking";
}
