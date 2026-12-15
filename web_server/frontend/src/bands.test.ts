import { describe, expect, it } from "vitest";
import {
  type BandCatalog,
  type BandSong,
  type PlayerEdit,
  type SongStatus,
  EMPTY_BANDS,
  bandStatuses,
  lineUp,
  linksOf,
  membersOf,
  playersOfTrack,
  sharedStatus,
  shownBand,
  shownName,
  songPlayers,
  songsByStatus,
  statusCounts,
  withPlayer,
  withoutPlayer,
} from "./bands";

const LEA = { id: 2, name: "Léa", nickname: "", is_me: false };
const MAX = { id: 1, name: "Maxime Dupont", nickname: "Max", is_me: true };
const CATALOG: BandCatalog = {
  people: [LEA, MAX],
  bands: [
    { id: 10, name: "Duo", color: "blue", members: [{ person: 2, songs: 1 }], songs: 1, gigs: 0 },
    { id: 11, name: "Foxes", color: "green", members: [{ person: 2, songs: 0 }, { person: 1, songs: 3 }], songs: 4, gigs: 0 },
  ],
};

function song(band: number, players: Array<[number, number, string, number | null]> = [], status: SongStatus = "proposal"): BandSong {
  return {
    id: band,
    band,
    length_s: null,
    mb_length_s: null,
    path: "/m/a.gp5",
    title: "A",
    artist: null,
    exists: true,
    can_find: true,
    status,
    players: players.map(([person, track, track_name, setup]) => ({ person, track, track_name, setup })),
  };
}

describe("people and bands", () => {
  it("shows the nickname when there is one", () => {
    expect([shownName(MAX), shownName(LEA)]).toEqual(["Max", "Léa"]);
    expect(membersOf(CATALOG, CATALOG.bands[1]).map(shownName)).toEqual(["Léa", "Max"]);
  });

  it("tells what hangs on a person", () => {
    expect(linksOf(CATALOG, 1)).toEqual({ bands: ["Foxes"], songs: 3 });
    expect(linksOf(CATALOG, 2)).toEqual({ bands: ["Duo", "Foxes"], songs: 1 });
    expect(linksOf(CATALOG, 9)).toEqual({ bands: [], songs: 0 });
  });
});

describe("where songs stand in a band", () => {
  const testing = song(10, [], "testing");
  const dropped = { ...song(10, [], "dropped"), path: "/m/b.gp5" };
  const other = { ...song(10, [], "testing"), path: "/m/c.gp5" };

  it("is counted by status, the files it doesn't play last", () => {
    expect(statusCounts([dropped, testing, other], 5)).toEqual([
      { status: "testing", count: 2 },
      { status: "dropped", count: 1 },
      { status: "none", count: 2 },
    ]);
    expect(statusCounts([testing])).toEqual([{ status: "testing", count: 1 }]);
    expect(statusCounts([])).toEqual([]);
  });

  it("is told of several files when it's the same", () => {
    expect(sharedStatus([testing, other], 2)).toBe("testing");
    expect(sharedStatus([testing, other], 3)).toBeNull();
    expect(sharedStatus([testing, dropped], 2)).toBeNull();
    expect(sharedStatus([], 3)).toBe("none");
  });

  it("groups its songs, in the order of the statuses", () => {
    expect(songsByStatus([dropped, testing, other])).toEqual([
      { status: "testing", songs: [testing, other] },
      { status: "dropped", songs: [dropped] },
    ]);
  });

  it("is told per band that plays a file", () => {
    expect(bandStatuses(CATALOG, [song(11, [], "approved"), testing]).map(({ band, status }) => [band.name, status])).toEqual([
      ["Duo", "testing"],
      ["Foxes", "approved"],
    ]);
    expect(bandStatuses(CATALOG, [song(99)])).toEqual([]);
  });
});

describe("the band a score shows", () => {
  const shown = (songs: BandSong[], picked: number | null, last: number | null): string | undefined =>
    shownBand(CATALOG, songs, picked, last)?.name;

  it("is the one picked, whether it plays the song or not", () => {
    expect(shown([song(11)], 10, 11)).toBe("Duo");
  });

  it("else one that plays it, the last used first", () => {
    expect(shown([song(10), song(11)], null, 11)).toBe("Foxes");
    expect(shown([song(11)], null, 10)).toBe("Foxes");
  });

  it("else the last used, or the first", () => {
    expect(shown([], null, 11)).toBe("Foxes");
    expect(shown([], null, 99)).toBe("Duo");
    expect(shownBand(EMPTY_BANDS, [], null, null)).toBeNull();
  });
});

describe("a line-up", () => {
  const NAMES = ["Bass", "Lead"];

  it("finds its tracks again by name", () => {
    const played = song(11, [[1, 0, "Lead", 5], [2, 0, "Bass", null], [2, 7, "Gone", null]]);
    expect(lineUp(played, NAMES)).toEqual([
      { person: 1, track: 1, setup: 5 },
      { person: 2, track: 0, setup: null },
    ]);
    expect(lineUp(undefined, NAMES)).toEqual([]);
  });

  it("has several people on a track, and a person on several", () => {
    let players: PlayerEdit[] = [];
    players = withPlayer(players, 1, 0, null);
    players = withPlayer(players, 2, 0, null);
    players = withPlayer(players, 1, 1, null);
    players = withPlayer(players, 1, 0, 5);
    expect(playersOfTrack(CATALOG, players, 0).map(({ person, setup }) => [person.id, setup])).toEqual([[2, null], [1, 5]]);
    expect(playersOfTrack(CATALOG, withoutPlayer(players, 1, 0), 1)).toHaveLength(1);
    expect(withoutPlayer(players, 1, 0)).toHaveLength(2);
  });

  it("reads as each person's tracks", () => {
    const played = song(11, [[1, 0, "Bass", null], [1, 1, "", null], [2, 1, "Lead", null]]);
    expect(songPlayers(CATALOG, played, (track) => `Track ${track + 1}`)).toEqual([
      { name: "Léa", tracks: ["Lead"] },
      { name: "Max", tracks: ["Bass", "Track 2"] },
    ]);
  });
});
