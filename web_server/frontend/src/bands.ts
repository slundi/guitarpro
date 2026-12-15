// The user's bands (Part 21): people, the bands they're in, and per band
// who plays which track of a score with which of the track's setups.
//
// Pure functions only — no DOM, no fetch — so they can be unit tested with
// vitest. `bandsView.ts` (a score's players) and `bandsPage.ts` (Favorites
// › Bands) render them.

import { trackOf } from "./setups";
import { type TagColor } from "./tags";

export interface Person {
  id: number;
  name: string;
  /** Shown instead of the name; "" for none. */
  nickname: string;
  /** The user: one person at most. */
  is_me: boolean;
}

export interface Member {
  person: number;
  /** The band's songs they play in. */
  songs: number;
}

export interface Band {
  id: number;
  name: string;
  color: TagColor;
  /** By shown name. */
  members: Member[];
  songs: number;
  gigs: number;
}

/** `GET /api/bands`: everybody by shown name, the bands by name. */
export interface BandCatalog {
  people: Person[];
  bands: Band[];
}

export interface Player {
  person: number;
  /** 0-based index, and the track's name when saved. */
  track: number;
  track_name: string;
  /** A track setup's id; `null` for the track's default. */
  setup: number | null;
}

/** Where a song stands in its band, in the order it goes through them. */
export const SONG_STATUSES = ["proposal", "testing", "approved", "rejected", "dropped"] as const;
export type SongStatus = (typeof SONG_STATUSES)[number];
/** ... or the file isn't the band's song. */
export type StatusChoice = SongStatus | "none";

/** A file a band plays (`GET /api/bands/songs`). */
export interface BandSong {
  /** What a gig's set list names it by. */
  id: number;
  band: number;
  path: string;
  title: string;
  artist: string | null;
  exists: boolean;
  can_find: boolean;
  status: SongStatus;
  /** As the band plays it (seconds): typed; the file's MusicBrainz song's. */
  length_s: number | null;
  mb_length_s: number | null;
  players: Player[];
}

/** A player as saved: the server names the track. */
export interface PlayerEdit {
  person: number;
  track: number;
  setup: number | null;
}

export const EMPTY_BANDS: BandCatalog = { people: [], bands: [] };

/** Limit shared with the server (service/names.rs). */
export const MAX_NAME = 60;

export function shownName(person: Person): string {
  return person.nickname || person.name;
}

export function personOf(catalog: BandCatalog, id: number): Person | null {
  return catalog.people.find((person) => person.id === id) ?? null;
}

/** The band's members, by shown name. */
export function membersOf(catalog: BandCatalog, band: Band): Person[] {
  return catalog.people.filter((person) => band.members.some((member) => member.person === person.id));
}

/** The band whose players a score shows: the one picked for it, else the
 * last one picked anywhere if it plays the song, else the first that does,
 * else the last picked, else the first. */
export function shownBand(
  catalog: BandCatalog,
  songs: readonly BandSong[],
  picked: number | null,
  last: number | null,
): Band | null {
  const byId = (id: number | null): Band | undefined => catalog.bands.find((band) => band.id === id);
  const plays = (band: Band | undefined): boolean => band !== undefined && songs.some((song) => song.band === band.id);
  const lastBand = byId(last);
  return byId(picked) ??
    (plays(lastBand) ? lastBand : undefined) ??
    catalog.bands.find(plays) ??
    lastBand ??
    catalog.bands[0] ??
    null;
}

/** The song's players with the score's track they're on now (`names`: the
 * score's track names); those on a track it no longer has are left out. */
export function lineUp(song: BandSong | undefined, names: readonly string[]): PlayerEdit[] {
  return (song?.players ?? []).flatMap((player) => {
    const track = trackOf(player, names);
    return track === null ? [] : [{ person: player.person, track, setup: player.setup }];
  });
}

/** Who plays track `index`, in the catalog's order. */
export function playersOfTrack(
  catalog: BandCatalog,
  players: readonly PlayerEdit[],
  index: number,
): Array<{ person: Person; setup: number | null }> {
  return catalog.people.flatMap((person) => {
    const player = players.find((other) => other.track === index && other.person === person.id);
    return player ? [{ person, setup: player.setup }] : [];
  });
}

/** `players` with `person` on track `index` with `setup`: added, or their
 * setup changed. */
export function withPlayer(players: readonly PlayerEdit[], person: number, index: number, setup: number | null): PlayerEdit[] {
  return [...withoutPlayer(players, person, index), { person, track: index, setup }];
}

export function withoutPlayer(players: readonly PlayerEdit[], person: number, index: number): PlayerEdit[] {
  return players.filter((player) => player.person !== person || player.track !== index);
}

/** How many of `files` files have each status in a band, `songs` being
 * those it plays; the statuses nothing has are left out. */
export function statusCounts(songs: readonly BandSong[], files = songs.length): Array<{ status: StatusChoice; count: number }> {
  const counts: Array<{ status: StatusChoice; count: number }> = SONG_STATUSES.map((status) => ({
    status,
    count: songs.filter((song) => song.status === status).length,
  }));
  counts.push({ status: "none", count: files - songs.length });
  return counts.filter(({ count }) => count > 0);
}

/** The status all of `files` files have in a band; `null` when they differ. */
export function sharedStatus(songs: readonly BandSong[], files: number): StatusChoice | null {
  const counts = statusCounts(songs, files);
  return counts.length === 1 ? counts[0].status : null;
}

/** A band's songs by status, each in the order they came. */
export function songsByStatus(songs: readonly BandSong[]): Array<{ status: SongStatus; songs: BandSong[] }> {
  return SONG_STATUSES
    .map((status) => ({ status, songs: songs.filter((song) => song.status === status) }))
    .filter((group) => group.songs.length > 0);
}

/** The bands that play a file, with its status in each (`songs`: the
 * file's). */
export function bandStatuses(catalog: BandCatalog, songs: readonly BandSong[]): Array<{ band: Band; status: SongStatus }> {
  return catalog.bands.flatMap((band) => {
    const song = songs.find((other) => other.band === band.id);
    return song ? [{ band, status: song.status }] : [];
  });
}

/** What deleting a person would take: the bands they're in, and the songs
 * they play in (a file two bands play counts twice). */
export function linksOf(catalog: BandCatalog, person: number): { bands: string[]; songs: number } {
  const bands: string[] = [];
  let songs = 0;
  for (const band of catalog.bands) {
    const member = band.members.find((other) => other.person === person);
    if (!member) continue;
    bands.push(band.name);
    songs += member.songs;
  }
  return { bands, songs };
}

/** A song's line-up for a list: each person with their tracks, in the
 * catalog's order. */
export function songPlayers(
  catalog: BandCatalog,
  song: BandSong,
  trackLabel: (track: number) => string,
): Array<{ name: string; tracks: string[] }> {
  return catalog.people.flatMap((person) => {
    const tracks = song.players
      .filter((player) => player.person === person.id)
      .map((player) => player.track_name || trackLabel(player.track));
    return tracks.length > 0 ? [{ name: shownName(person), tracks }] : [];
  });
}
