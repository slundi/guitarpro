import { describe, expect, it } from "vitest";
import { type BandSong, type SongStatus } from "./bands";
import {
  type Gig,
  type GigEntry,
  type PrintTexts,
  formatHours,
  formatLength,
  formatSpan,
  gigTotals,
  isoDay,
  moveEntry,
  parseHours,
  parseLength,
  printPage,
  songChoices,
  songLength,
  splitGigs,
} from "./gigs";

function song(id: number, title: string, length_s: number | null, mb_length_s: number | null = null, status: SongStatus = "approved", band = 1): BandSong {
  return { id, band, path: `/m/${id}.gp5`, title, artist: null, exists: true, can_find: true, status, length_s, mb_length_s, players: [] };
}

const SONGS = new Map([
  [1, song(1, "Highway Star", 368)],
  [2, song(2, "Paranoid", null, 170)],
  [3, song(3, "Smoke <on> the Water", null)],
]);
const play = (id: number): GigEntry => ({ kind: "song", song: id });
const pause = (minutes: number, label = ""): GigEntry => ({ kind: "break", length_s: minutes * 60, label });

describe("lengths", () => {
  it("are typed, else MusicBrainz's", () => {
    expect([songLength(SONGS.get(1)), songLength(SONGS.get(2)), songLength(SONGS.get(3)), songLength(undefined)]).toEqual([368, 170, null, null]);
  });

  it("are written and read back", () => {
    expect([formatLength(340), formatLength(59.6), formatLength(5070)]).toEqual(["5:40", "1:00", "1:24:30"]);
    expect([formatHours(5400), formatHours(2700), formatHours(61)]).toEqual(["1:30", "45", "2"]);
    expect([formatSpan(5400), formatSpan(7200), formatSpan(3660), formatSpan(1738), formatSpan(0)]).toEqual(["1 h 30", "2 h", "1 h 01", "29 min", "0 min"]);
    for (const seconds of [60, 2700, 5400, 3660]) expect(parseHours(formatHours(seconds))).toBe(seconds);
    expect([parseLength("5:40"), parseLength(" 5 "), parseLength("1:02:03"), parseLength("")]).toEqual([340, 300, 3723, null]);
    for (const bad of ["5:60", "abc", "0", "5:4:3:2", "-3"]) expect(parseLength(bad)).toBeUndefined();
    expect([parseHours("90"), parseHours("1:30"), parseHours("")]).toEqual([5400, 5400, null]);
    for (const bad of ["1:60", "1h", "0", "0:00"]) expect(parseHours(bad)).toBeUndefined();
  });
});

describe("a set list", () => {
  it("adds up per set, the breaks in the total only", () => {
    const totals = gigTotals([play(1), play(3), pause(15), play(2), play(99), pause(10)], SONGS);
    expect(totals.sets).toEqual([
      { seconds: 368, unknown: 1, songs: 2 },
      { seconds: 170, unknown: 1, songs: 2 },
    ]);
    expect(totals.music).toEqual({ seconds: 538, unknown: 2, songs: 4 });
    expect(totals.total).toEqual({ seconds: 538 + 25 * 60, unknown: 2, songs: 4 });
    expect(gigTotals([], SONGS).sets).toEqual([]);
  });

  it("is reordered", () => {
    expect(moveEntry(["a", "b", "c"], 0, 2)).toEqual(["b", "c", "a"]);
    expect(moveEntry(["a", "b", "c"], 2, 0)).toEqual(["c", "a", "b"]);
    expect(moveEntry(["a", "b"], 5, 0)).toEqual(["a", "b"]);
    expect(moveEntry(["a", "b"], 0, 9)).toEqual(["b", "a"]);
  });

  it("is picked from the band's songs, approved first", () => {
    const songs = [song(1, "b", null, null, "testing"), song(2, "Zed", null), song(3, "Alpha", null), song(4, "a", null, null, "dropped"), song(5, "x", null, null, "approved", 2)];
    expect(songChoices(songs, 1).map((one) => one.id)).toEqual([3, 2, 1, 4]);
  });
});

describe("the gigs", () => {
  const gig = (id: number, date: string, time = ""): Gig => ({ id, band: 1, venue: "", date, time, target_s: null, entries: [] });

  it("are split around today, the next first and the last first", () => {
    const { upcoming, past } = splitGigs([gig(1, "2027-07-03"), gig(2, "2027-06-20", "21:00"), gig(3, "2027-06-20", "18:00"), gig(4, "2026-01-01"), gig(5, "2026-12-31")], "2027-06-20");
    expect(upcoming.map((one) => one.id)).toEqual([3, 2, 1]);
    expect(past.map((one) => one.id)).toEqual([5, 4]);
    expect(isoDay(new Date(2027, 0, 5))).toBe("2027-01-05");
  });
});

describe("the printed list", () => {
  const texts: PrintTexts = {
    title: "The Foxes — Le Bar",
    when: "Sat 20 June 2027 · 21:00",
    breakLabel: "Break",
    set: (number) => `Set ${number}`,
    total: "Total",
    target: "target",
    unknown: (count) => `+ ${count} ?`,
  };
  const gig: Gig = { id: 1, band: 1, venue: "Le Bar", date: "2027-06-20", time: "21:00", target_s: 5400, entries: [pause(5, "Soundcheck"), play(1), play(3), pause(15), play(2)] };

  it("numbers the songs and totals each set", () => {
    const page = printPage(gig, SONGS, texts);
    expect(page).toContain("<title>The Foxes — Le Bar</title>");
    expect(page).toContain('<span class="n">3</span><span class="t">Paranoid</span><span class="l">2:50</span>');
    expect(page).toContain("Smoke &#60;on&#62; the Water");
    expect(page).toContain('<span class="l">?</span>');
    expect(page.match(/class="set"/gu)?.length).toBe(2);
    expect(page).toContain("Set 1 · 7 min + 1 ?");
    expect(page).toContain('<li class="break">Break · 15 min</li>');
    expect(page).toContain('<li class="break">Soundcheck · 5 min</li>');
    expect(page).toContain("Total 29 min + 1 ? · target 1 h 30");
  });

  it("totals no set alone", () => {
    const page = printPage({ ...gig, target_s: null, entries: [play(1), pause(15)] }, SONGS, texts);
    expect(page).not.toContain('class="set"');
    expect(page).not.toContain("target");
  });
});
