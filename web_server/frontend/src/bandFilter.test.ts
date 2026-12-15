import { describe, expect, it } from "vitest";
import {
  ENGLISH_WORDS,
  NO_BAND_FILTER,
  NO_BAND_QUERY,
  bandFilterCounts,
  bandParams,
  bandQuery,
  bandTags,
  isBandFilterSet,
  isBandQuerySet,
  knownBandFilter,
  matchesBands,
  parseBandWords,
  setBandFilter,
  statusNamed,
  withWords,
} from "./bandFilter";
import { type BandCatalog, type BandSong, type SongStatus, EMPTY_BANDS } from "./bands";
import { type TagCatalog } from "./tags";

const CATALOG: BandCatalog = {
  people: [
    { id: 2, name: "Léa", nickname: "", is_me: false },
    { id: 1, name: "Maxime Dupont", nickname: "Max", is_me: true },
  ],
  bands: [
    { id: 10, name: "Duo", color: "blue", members: [], songs: 1, gigs: 0 },
    { id: 11, name: "The Foxes", color: "green", members: [], songs: 2, gigs: 0 },
  ],
};

const FRENCH = withWords({
  band: "groupe",
  player: "musicien",
  status: "statut",
  me: "moi",
  statuses: { proposal: "Proposition", testing: "À l'essai", approved: "Validé", rejected: "Refusé", dropped: "Abandonné" },
});

function song(band: number, status: SongStatus, players: number[] = []): BandSong {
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
    players: players.map((person, track) => ({ person, track, track_name: "", setup: null })),
  };
}

const read = (text: string, words = ENGLISH_WORDS) => {
  const parsed = parseBandWords(text, CATALOG, words);
  return { text: parsed.text, query: bandQuery(NO_BAND_FILTER, parsed.words) };
};

describe("typed band words", () => {
  it("are read only once there's a band", () => {
    expect(parseBandWords("band:Duo", EMPTY_BANDS, ENGLISH_WORDS)).toEqual({ text: "band:Duo", words: [] });
  });

  it("leave the rest of the text, and other words with a colon", () => {
    expect(read("highway band:foxes AC:DC").text).toBe("highway AC:DC");
    expect(read("AC:DC").query).toEqual(NO_BAND_QUERY);
  });

  it("name a band exactly, else by its start, quotes holding spaces", () => {
    expect(read("band:duo").query.bands).toEqual([10]);
    expect(read("band:the").query.bands).toEqual([11]);
    expect(read('band:"the foxes"').query.bands).toEqual([11]);
    expect(read("band:").query).toMatchObject({ song: true, bands: [10, 11] });
  });

  it("find nothing for an unknown name", () => {
    expect(read("band:nope").query).toMatchObject({ song: true, bands: [0] });
    expect(read("player:nobody").query.players).toEqual([0]);
    expect(read("status:someday").query.bands).toEqual([0]);
  });

  it("name a player by nickname, name, or me", () => {
    expect(read("player:max").query.players).toEqual([1]);
    expect(read("player:maxime").query.players).toEqual([1]);
    expect(read("player:me").query.players).toEqual([1]);
    expect(read("musicien:moi", FRENCH).query.players).toEqual([1]);
  });

  it("read statuses in English and in the UI language", () => {
    expect(read("status:approved").query.statuses).toEqual(["approved"]);
    expect(read("statut:validé", FRENCH).query.statuses).toEqual(["approved"]);
    expect(read("statut:valide status:testing", FRENCH).query.statuses).toEqual(["testing", "approved"]);
    expect(read("statut:essai", FRENCH).query.statuses).toEqual(["testing"]);
    expect(read("groupe:duo", FRENCH).query.bands).toEqual([10]);
    expect(read("statut:approved").query).toEqual(NO_BAND_QUERY);
  });

  it("leave a status out, or a band, or a player", () => {
    expect(read("-status:dropped").query).toMatchObject({ song: true, statuses: ["proposal", "testing", "approved", "rejected"] });
    expect(read("status:dropped -status:dropped").query.bands).toEqual([0]);
    expect(read("-band:duo").query).toEqual({ ...NO_BAND_QUERY, without_bands: [10] });
    expect(read("-player:").query).toMatchObject({ song: true, without_players: [2, 1] });
  });
});

describe("the menu's picks", () => {
  it("are set, cleared and told", () => {
    let filter = setBandFilter(NO_BAND_FILTER, "bands", 10, "include");
    filter = setBandFilter(filter, "statuses", "dropped", "exclude");
    filter = setBandFilter(filter, "players", 1, "include");
    expect(isBandFilterSet(filter)).toBe(true);
    expect(bandQuery(filter, [])).toMatchObject({ song: true, bands: [10], players: [1] });
    expect(bandQuery(filter, parseBandWords("band:foxes", CATALOG, ENGLISH_WORDS).words).bands).toEqual([10, 11]);
    filter = setBandFilter(filter, "bands", 10, "exclude");
    expect(filter.bands).toEqual({ include: [], exclude: [10] });
    filter = setBandFilter(setBandFilter(filter, "bands", 10, null), "players", 1, null);
    expect(isBandFilterSet(setBandFilter(filter, "statuses", "dropped", null))).toBe(false);
  });

  it("forget the bands and people gone", () => {
    const filter = setBandFilter(setBandFilter(NO_BAND_FILTER, "bands", 99, "include"), "players", 2, "exclude");
    expect(knownBandFilter(CATALOG, filter)).toEqual(setBandFilter(NO_BAND_FILTER, "players", 2, "exclude"));
  });
});

describe("a file's songs", () => {
  // Foxes approved it, Max plays; Duo dropped it, Léa plays.
  const songs = [song(11, "approved", [1]), song(10, "dropped", [2])];
  const matches = (text: string): boolean => matchesBands(songs, read(text).query);

  it("hold what's asked on one same song", () => {
    expect(matches("band:foxes status:approved")).toBe(true);
    expect(matches("band:duo status:approved")).toBe(false);
    expect(matches("status:dropped player:léa")).toBe(true);
    expect(matches("status:dropped player:max")).toBe(false);
    expect(matches("band:foxes -status:approved")).toBe(false);
    expect(matches("-status:dropped")).toBe(true);
  });

  it("leave a file a band left out plays", () => {
    expect(matches("-band:duo")).toBe(false);
    expect(matches("-band:duo band:foxes")).toBe(false);
    expect(matchesBands([], read("-band:duo").query)).toBe(true);
    expect(matchesBands([], read("band:").query)).toBe(false);
    expect(matchesBands([], NO_BAND_QUERY)).toBe(true);
  });
});

describe("the search's parameters", () => {
  it("are those set", () => {
    const params = new URLSearchParams();
    bandParams(read("band:duo -status:dropped -player:max -band:foxes").query, params);
    expect(Object.fromEntries(params)).toEqual({
      band_song: "true",
      bands: "10",
      statuses: "proposal,testing,approved,rejected",
      without_players: "1",
      without_bands: "11",
    });
    const none = new URLSearchParams();
    bandParams(NO_BAND_QUERY, none);
    expect(none.toString()).toBe("");
    expect(isBandQuerySet(NO_BAND_QUERY)).toBe(false);
    expect(isBandQuerySet(read("-band:duo").query)).toBe(true);
  });

  it("come with counts for the menu", () => {
    const counts = bandFilterCounts([song(11, "approved", [1, 1]), song(10, "approved", [2])]);
    expect([counts.bands.get(10), counts.statuses.get("approved"), counts.players.get(1)]).toEqual([1, 2, 1]);
  });
});

describe("band: tags", () => {
  const tags: TagCatalog = {
    namespaces: [
      { id: 1, name: "Band", one_value: false, color: "blue", several: 0 },
      { id: 2, name: "mood", one_value: false, color: "green", several: 0 },
    ],
    tags: [
      { id: 5, namespace: 1, name: "validé", files: 2 },
      { id: 6, namespace: 1, name: "live", files: 1 },
      { id: 7, namespace: 2, name: "testing", files: 1 },
      { id: 8, namespace: 1, name: "Testing", files: 1 },
    ],
  };

  it("named like a status can become one", () => {
    expect(statusNamed(FRENCH, "  Validé ")).toBe("approved");
    expect(statusNamed(FRENCH, "valid")).toBeNull();
    const found = bandTags(tags, FRENCH);
    expect(found?.namespace).toBe("Band");
    expect(found?.convertible.map(({ tag, status }) => [tag.id, status])).toEqual([[5, "approved"], [8, "testing"]]);
    expect(found?.others.map((tag) => tag.name)).toEqual(["live"]);
    expect(bandTags(tags, ENGLISH_WORDS)?.convertible.map(({ tag }) => tag.id)).toEqual([8]);
  });

  it("are nothing to convert without a band namespace or a status name", () => {
    expect(bandTags({ ...tags, namespaces: [tags.namespaces[1]] }, ENGLISH_WORDS)).toBeNull();
    expect(bandTags({ ...tags, tags: [tags.tags[1]] }, ENGLISH_WORDS)).toBeNull();
  });
});
