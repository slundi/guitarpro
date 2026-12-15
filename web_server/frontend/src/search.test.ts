import { afterEach, describe, expect, it, vi } from "vitest";

import {
  EMPTY_SEARCH,
  type IndexStatus,
  type IndexedTrack,
  MATCH_END,
  MATCH_START,
  type SearchHit,
  debounce,
  facetLabel,
  latestRequest,
  countryName,
  formatCount,
  formatLength,
  formatInfo,
  genreSuggestions,
  lyricsUnread,
  parseSavedTunings,
  parseSearchSort,
  NO_INSTRUMENT_FILTER,
  parseSavedInstrument,
  rangeChoiceLabel,
  rangeLabel,
  tempoBounds,
  tempoFilter,
  tempoLabel,
  tuningSummary,
  formatIndexStatus,
  formatResultCount,
  formatTimestamp,
  hitIcons,
  hitNoteLine,
  namedNoteMatches,
  isRunSearch,
  clampMinBars,
  clampMinRun,
  isBarsPassage,
  type SearchPassage,
  hitSubtitle,
  hitTitle,
  hitTooltip,
  isSearchActive,
  isVersionSort,
  matchRange,
  moveActive,
  notesProblem,
  parseNotes,
  runSummary,
  searchQueryString,
  pageRows,
  songSubtitle,
  songVersionsQueryString,
  snippetSegments,
  suggestQueryString,
} from "./search";

function track(overrides: Partial<IndexedTrack> = {}): IndexedTrack {
  return {
    index: 0,
    name: "Lead",
    instrument: "Distortion Guitar",
    family: "Guitar",
    tuning_name: "Standard",
    string_count: 6,
    capo: 0,
    is_percussion: false,
    has_tab: true,
    has_lyrics: false,
    has_chords: false,
    fill_ratio: 1,
    ...overrides,
  };
}

function hit(overrides: Partial<SearchHit> = {}): SearchHit {
  return {
    path: "/music/metallica/one.gp5",
    title: "One",
    artist: "Metallica",
    album: "…And Justice for All",
    format: "gp5",
    measure_count: 120,
    tracks: [track()],
    snippet: null,
    favorite: false,
    note_matches: [],
    ...overrides,
  };
}

function status(overrides: Partial<IndexStatus> = {}): IndexStatus {
  return {
    enabled: true,
    files: 1234,
    failed: 0,
    last_run: null,
    running: false,
    progress: null,
    ...overrides,
  };
}

describe("isSearchActive / searchQueryString", () => {
  it("is inactive when empty or blank", () => {
    expect(isSearchActive(EMPTY_SEARCH)).toBe(false);
    expect(isSearchActive({ ...EMPTY_SEARCH, q: "   " })).toBe(false);
  });

  it("is active with text or any filter", () => {
    expect(isSearchActive({ ...EMPTY_SEARCH, q: "metal" })).toBe(true);
    expect(isSearchActive({ ...EMPTY_SEARCH, family: "Bass" })).toBe(true);
    expect(isSearchActive({ ...EMPTY_SEARCH, has_lyrics: "false" })).toBe(true);
    expect(isSearchActive({ ...EMPTY_SEARCH, favorite: true })).toBe(true);
  });

  it("asks for tags as a line per clause", () => {
    const tagged = { ...EMPTY_SEARCH, tags: [[1, 2], [7]], without_tags: [3, 4] };
    const params = new URLSearchParams(searchQueryString(tagged));
    expect([params.get("tags"), params.get("without_tags")]).toEqual(["1,2\n7", "3,4"]);
    expect(isSearchActive({ ...EMPTY_SEARCH, tags: [[1]] })).toBe(true);
    expect(isSearchActive({ ...EMPTY_SEARCH, without_tags: [1] })).toBe(true);
    const banded = { ...EMPTY_SEARCH, bands: { ...EMPTY_SEARCH.bands, without_bands: [4] } };
    expect(isSearchActive(banded)).toBe(true);
    expect(new URLSearchParams(searchQueryString(banded)).get("without_bands")).toBe("4");
    expect(searchQueryString({ ...EMPTY_SEARCH, group: "tag:3" })).toBe("group=tag%3A3&limit=50");
  });

  it("asks for favorites only when ticked", () => {
    expect(searchQueryString({ ...EMPTY_SEARCH, favorite: true })).toBe("favorite=true&limit=50");
  });

  it("sends only what's set, trimmed, with the page", () => {
    const state = { ...EMPTY_SEARCH, q: "  master of ", artist: "Metallica", artist_exact: true, has_lyrics: "true" as const };
    expect(searchQueryString(state)).toBe("q=master+of&artist=Metallica&has_lyrics=true&limit=50");
    expect(searchQueryString(EMPTY_SEARCH, 100, 20)).toBe("limit=20&offset=100");
  });

  it("encodes special characters", () => {
    expect(searchQueryString({ ...EMPTY_SEARCH, album: "Rock & Roll", album_exact: true })).toBe("album=Rock+%26+Roll&limit=50");
  });

  it("asks for a row per song, and for one song's versions", () => {
    const state = { ...EMPTY_SEARCH, q: "aces", group: "artist" as const, songs: true };
    expect(searchQueryString(state)).toBe("q=aces&group=artist&songs=true&limit=50");
    expect(isSearchActive({ ...EMPTY_SEARCH, songs: true })).toBe(false);
    // The versions: the same search and grouping, by file, of that song.
    expect(songVersionsQueryString(state, "ironmaiden\u001facesHigh")).toBe(
      "q=aces&group=artist&limit=200&song=ironmaiden%1FacesHigh",
    );
  });

  it("reads a page's rows: by song as given, else a row per file", () => {
    const hit = { title: "One", path: "/a.gp5" } as SearchHit;
    expect(pageRows({ total: 1, results: [hit] })).toEqual([{ kind: "file", ...hit }]);
    const song = { kind: "song" as const, key: "k", title: "T", artist: "A", year: 1991, length_ms: 331_000, versions: 2, total_versions: 4 };
    expect(pageRows({ total: 1, results: [], rows: [song] })).toEqual([song]);
    expect(songSubtitle(song)).toBe("A · 1991 · 5:31");
    expect(songSubtitle({ ...song, artist: null, year: null, length_ms: null })).toBe("");
  });

  it("asks for a grouping, which alone searches nothing", () => {
    expect(searchQueryString({ ...EMPTY_SEARCH, q: "one", group: "year" })).toBe("q=one&group=year&limit=50");
    expect(searchQueryString({ ...EMPTY_SEARCH, q: "one", group: "none" })).toBe("q=one&limit=50");
    expect(isSearchActive({ ...EMPTY_SEARCH, group: "album" })).toBe(false);
  });

  it("asks for a sort: title always, by versions only with Songs on", () => {
    expect(searchQueryString({ ...EMPTY_SEARCH, q: "one", sort: "title" })).toBe("q=one&sort=title&limit=50");
    expect(searchQueryString({ ...EMPTY_SEARCH, q: "one", sort: "most_versions" })).toBe("q=one&limit=50");
    expect(searchQueryString({ ...EMPTY_SEARCH, q: "one", songs: true, sort: "fewest_versions" }))
      .toBe("q=one&songs=true&sort=fewest_versions&limit=50");
    expect(searchQueryString({ ...EMPTY_SEARCH, q: "one", sort: "" })).toBe("q=one&limit=50");
    expect(isSearchActive({ ...EMPTY_SEARCH, sort: "title" })).toBe(false);
  });

  it("reads a saved sort, an unknown one as the default", () => {
    expect(parseSearchSort("title")).toBe("title");
    expect(parseSearchSort("most_versions")).toBe("most_versions");
    expect(parseSearchSort("fewest_versions")).toBe("fewest_versions");
    expect(parseSearchSort("easiest")).toBe("easiest");
    expect(parseSearchSort("random")).toBe("");
    expect(parseSearchSort(null)).toBe("");
    expect(isVersionSort("most_versions")).toBe(true);
    expect(isVersionSort("fewest_versions")).toBe(true);
    expect(isVersionSort("title")).toBe(false);
    expect(isVersionSort("")).toBe(false);
    expect(isVersionSort("easiest")).toBe(false);
  });

  it("asks for the easiest first with or without Songs", () => {
    expect(searchQueryString({ ...EMPTY_SEARCH, q: "one", sort: "easiest" })).toBe("q=one&sort=easiest&limit=50");
    expect(searchQueryString({ ...EMPTY_SEARCH, q: "one", songs: true, sort: "easiest" }))
      .toBe("q=one&songs=true&sort=easiest&limit=50");
    // A song's versions: the easiest first too.
    expect(songVersionsQueryString({ ...EMPTY_SEARCH, songs: true, sort: "easiest" }, "k"))
      .toBe("sort=easiest&limit=200&song=k");
  });

  it("asks for the newest added first with or without Songs", () => {
    expect(parseSearchSort("added")).toBe("added");
    expect(isVersionSort("added")).toBe(false);
    expect(searchQueryString({ ...EMPTY_SEARCH, q: "one", sort: "added" })).toBe("q=one&sort=added&limit=50");
    expect(searchQueryString({ ...EMPTY_SEARCH, q: "one", songs: true, sort: "added" }))
      .toBe("q=one&songs=true&sort=added&limit=50");
    // The sort alone isn't a search (Library › Recently added lists them).
    expect(isSearchActive({ ...EMPTY_SEARCH, sort: "added" })).toBe(false);
  });

  it("filters typed artist / album text anywhere, a picked one exactly", () => {
    expect(isSearchActive({ ...EMPTY_SEARCH, artist: "meta" })).toBe(true);
    expect(isSearchActive({ ...EMPTY_SEARCH, album: "  " })).toBe(false);
    expect(searchQueryString({ ...EMPTY_SEARCH, artist: " meta ", album: "Ride" })).toBe(
      "artist_contains=meta&album_contains=Ride&limit=50",
    );
    expect(searchQueryString({ ...EMPTY_SEARCH, artist: "Metallica", artist_exact: true, album: "ride" })).toBe(
      "artist=Metallica&album_contains=ride&limit=50",
    );
  });

  it("is active with notes, not with 'any key' alone", () => {
    expect(isSearchActive({ ...EMPTY_SEARCH, notes: "C E G" })).toBe(true);
    expect(isSearchActive({ ...EMPTY_SEARCH, notes: "  " })).toBe(false);
    expect(isSearchActive({ ...EMPTY_SEARCH, any_key: true })).toBe(false);
  });

  it("sends notes, and 'any key' only with them", () => {
    expect(searchQueryString({ ...EMPTY_SEARCH, notes: " F# A C# " })).toBe("notes=F%23+A+C%23&limit=50");
    expect(searchQueryString({ ...EMPTY_SEARCH, notes: "CEG", any_key: true })).toBe(
      "notes=CEG&any_key=true&limit=50",
    );
    expect(searchQueryString({ ...EMPTY_SEARCH, any_key: true })).toBe("limit=50");
  });
});

describe("parseNotes / notesProblem", () => {
  const classes = (text: string) => {
    const parsed = parseNotes(text);
    return "notes" in parsed ? parsed.notes : parsed.error;
  };

  it("reads letters with accidentals, any case and separators", () => {
    expect(classes("CEG")).toEqual([0, 4, 7]);
    expect(classes("c e g")).toEqual([0, 4, 7]);
    expect(classes("F# A C#")).toEqual([6, 9, 1]);
    expect(classes("Bb, D-F")).toEqual([10, 2, 5]);
    expect(classes("B♭ E♭ G♯")).toEqual([10, 3, 8]);
    expect(classes("Cb B#")).toEqual([11, 0]);
  });

  it("treats a lowercase b as a flat only right after a note", () => {
    expect(classes("AB")).toEqual([9, 11]);
    expect(classes("ab c")).toEqual([8, 0]);
    expect(classes("c a b")).toEqual([0, 9, 11]);
  });

  it("says what's wrong", () => {
    expect(classes("CXG")).toMatch("“X”");
    expect(classes("# C E")).toMatch("accidental");
    expect(classes("C # E")).toMatch("accidental");
    expect(classes("C")).toMatch("At least 2");
    expect(classes("C".repeat(33))).toMatch("At most 32");
    expect(classes("C".repeat(32))).toHaveLength(32);
  });

  it("finds no problem when nothing is typed", () => {
    expect(notesProblem("")).toBeNull();
    expect(notesProblem("   ")).toBeNull();
    expect(notesProblem("C E")).toBeNull();
    expect(notesProblem("C")).toBe("At least 2 notes");
  });
});

describe("passage and longest-run search", () => {
  const passage: SearchPassage = {
    passage: "aceh|cf",
    notes: 6,
    path: "/music/song.gp5",
    track: 2,
    first: 5,
    last: 8,
    label: "Song · Lead · bars 5–8",
    family: "Guitar",
  };

  it("sends a passage with its source, the typed notes aside", () => {
    const state = { ...EMPTY_SEARCH, passage, notes: "C E G", any_key: true, min_run: 4, sort: "match" as const };
    expect(isSearchActive({ ...EMPTY_SEARCH, passage })).toBe(true);
    expect(isRunSearch(state)).toBe(true);
    expect(new URLSearchParams(searchQueryString(state)).toString()).toBe(
      "passage=aceh%7Ccf&passage_path=%2Fmusic%2Fsong.gp5&passage_track=2&passage_first=5&passage_last=8" +
        "&any_key=true&min_run=4&sort=match&limit=50",
    );
  });

  it("sends an uploaded file's passage without a source", () => {
    const state = { ...EMPTY_SEARCH, passage: { ...passage, path: null } };
    expect(searchQueryString(state)).toBe("passage=aceh%7Ccf&limit=50");
  });

  it("sends typed notes as a run search with Longest run", () => {
    expect(searchQueryString({ ...EMPTY_SEARCH, notes: "C E G", run: true, sort: "match" }))
      .toBe("notes=C+E+G&run=true&sort=match&limit=50");
    // Without notes, the toggle alone searches nothing.
    expect(isRunSearch({ ...EMPTY_SEARCH, run: true })).toBe(false);
    expect(isSearchActive({ ...EMPTY_SEARCH, run: true })).toBe(false);
  });

  it("keeps the longest-match sort for run searches only", () => {
    expect(searchQueryString({ ...EMPTY_SEARCH, notes: "C E G", sort: "match" })).toBe("notes=C+E+G&limit=50");
    expect(parseSearchSort("match")).toBe("match");
  });

  it("keeps the shortest run in its bounds", () => {
    expect([1, 3, 6.4, 32, 99, Number.NaN].map(clampMinRun)).toEqual([3, 3, 6, 32, 32, 6]);
    expect([0, 1, 2.6, 16, 99, Number.NaN].map(clampMinBars)).toEqual([1, 1, 3, 16, 16, 1]);
  });

  it("sends exact bars as bars, with their own shortest run", () => {
    const bars: SearchPassage = { ...passage, kind: "bars", passage: "deadbeef40.0000000000", notes: 1 };
    expect(isBarsPassage(bars)).toBe(true);
    expect(isBarsPassage(passage)).toBe(false);
    expect(isBarsPassage(null)).toBe(false);
    const state = { ...EMPTY_SEARCH, passage: bars, any_key: true, min_run: 4, min_bars: 2, sort: "match" as const };
    expect(isRunSearch(state)).toBe(true);
    expect(new URLSearchParams(searchQueryString(state)).toString()).toBe(
      "bars=deadbeef40.0000000000&passage_path=%2Fmusic%2Fsong.gp5&passage_track=2&passage_first=5&passage_last=8" +
        "&any_key=true&min_bars=2&sort=match&limit=50",
    );
    // The default shortest run isn't sent; a melody's never.
    expect(searchQueryString({ ...state, any_key: false, min_bars: 1, passage: { ...bars, path: null } }))
      .toBe("bars=deadbeef40.0000000000&sort=match&limit=50");
    expect(searchQueryString({ ...EMPTY_SEARCH, passage: { ...passage, kind: "melody" }, min_bars: 3 }))
      .not.toContain("min_bars");
  });

  it("allows many typed notes for a run search", () => {
    const many = "C D ".repeat(40);
    expect(notesProblem(many)).toBe("At most 32 notes");
    expect(notesProblem(many, true)).toBeNull();
    expect(notesProblem("C ".repeat(300), true)).toBe("At most 256 notes");
  });
});

describe("hitNoteLine", () => {
  it("names the matching tracks and their bars", () => {
    const tracks = [track(), track({ index: 1, name: "" }), track({ index: 2, name: "Bass" })];
    const found = hit({
      tracks,
      note_matches: [
        { track: 0, bar: 12, last_bar: 12 },
        { track: 1, bar: 1, last_bar: 2 },
        { track: 2, bar: 3, last_bar: 3, run: 7, of: 9 },
      ],
    });
    expect(hitNoteLine(found)).toBe("Notes: Lead (bar 12), Track 2 (bar 1), Bass (bar 3)");
    expect(namedNoteMatches(found).map((match) => match.name)).toEqual(["Lead", "Track 2", "Bass"]);
    expect(namedNoteMatches(found)[2]).toMatchObject({ bar: 3, last_bar: 3, run: 7, of: 9 });
  });

  it("is null without a note match", () => {
    expect(hitNoteLine(hit())).toBeNull();
  });
});

describe("hitTitle / hitSubtitle", () => {
  it("falls back to the file name", () => {
    expect(hitTitle(hit())).toBe("One");
    expect(hitTitle(hit({ title: "  " }))).toBe("one.gp5");
  });

  it("joins what's known", () => {
    expect(hitSubtitle(hit())).toBe("Metallica · …And Justice for All");
    expect(hitSubtitle(hit({ album: null }))).toBe("Metallica");
    expect(hitSubtitle(hit({ artist: " ", album: null }))).toBe("");
  });

  it("adds the MusicBrainz year and length when matched", () => {
    expect(hitSubtitle(hit({ year: 1988, length_ms: 446_000 }))).toBe("Metallica · …And Justice for All · 1988 · 7:26");
    expect(hitSubtitle(hit({ album: null, year: null, length_ms: 0 }))).toBe("Metallica");
  });
});

describe("formatInfo / lyricsUnread", () => {
  it("tags each format, GP6 and GP7+ by their extension", () => {
    expect(formatInfo("gp5")).toEqual({ tag: "GP5", name: "Guitar Pro 5" });
    expect(formatInfo("gpx").tag).toBe("GP6");
    expect(formatInfo("GP").tag).toBe("GP7+");
    expect(formatInfo("mscz")).toEqual({ tag: "MSCZ", name: "MuseScore" });
    expect(formatInfo("xml")).toEqual({ tag: "XML", name: "XML" });
  });

  it("knows when a format leaves the lyrics unread", () => {
    expect(lyricsUnread({ tracks: [track({ has_lyrics: false }), track({ has_lyrics: true })] })).toBe(false);
    expect(lyricsUnread({ tracks: [track({ has_lyrics: null })] })).toBe(true);
    expect(lyricsUnread({ tracks: [] })).toBe(false);
  });
});

describe("formatLength / countryName", () => {
  it("formats a length as minutes:seconds", () => {
    expect(formatLength(392_000)).toBe("6:32");
    expect(formatLength(undefined)).toBe("");
  });

  it("names a country in the given language, the code when unknown", () => {
    expect(countryName("GB", "en")).toBe("United Kingdom");
    expect(countryName("DE", "fr")).toBe("Allemagne");
    expect(countryName("not a code", "en")).toBe("not a code");
  });
});

describe("MusicBrainz filters", () => {
  it("send the genre, artist type and country, each enough to search", () => {
    const state = { ...EMPTY_SEARCH, genre: "heavy metal", genre_exact: true, artist_type: "Group", country: "GB" };
    expect(searchQueryString(state)).toBe("genre=heavy+metal&artist_type=Group&country=GB&limit=50");
    expect(isSearchActive({ ...EMPTY_SEARCH, country: "US" })).toBe(true);
  });

  it("filters a typed genre anywhere, a picked one exactly", () => {
    expect(searchQueryString({ ...EMPTY_SEARCH, genre: " metal " })).toBe("genre_contains=metal&limit=50");
    expect(isSearchActive({ ...EMPTY_SEARCH, genre: "rock" })).toBe(true);
    expect(isSearchActive({ ...EMPTY_SEARCH, genre: "  " })).toBe(false);
  });
});

describe("genreSuggestions", () => {
  const genres = [
    { value: "alternative metal", count: 3 },
    { value: "Ballad", count: 1 },
    { value: "heavy metal", count: 9 },
    { value: "Métal progressif", count: 2 },
    { value: "pop", count: 20 },
  ];
  const values = (found: { value: string }[]) => found.map((genre) => genre.value);

  it("puts the genres starting with the text first, then the most used", () => {
    expect(values(genreSuggestions(genres, "metal"))).toEqual(["Métal progressif", "heavy metal", "alternative metal"]);
  });

  it("ignores case and accents", () => {
    expect(values(genreSuggestions(genres, "BALL"))).toEqual(["Ballad"]);
    expect(values(genreSuggestions(genres, "metal p"))).toEqual(["Métal progressif"]);
  });

  it("suggests the most used when nothing is typed, at most the limit", () => {
    expect(values(genreSuggestions(genres, " ", 2))).toEqual(["pop", "heavy metal"]);
    expect(genreSuggestions(genres, "jazz")).toEqual([]);
  });
});

describe("hitIcons", () => {
  it("shows each icon once, naming the tracks", () => {
    const icons = hitIcons([
      track({ name: "Lead", tuning_name: "Drop D" }),
      track({ index: 1, name: "Vocals", has_tab: false, string_count: 0, tuning_name: null, has_lyrics: true }),
      track({ index: 2, name: "Choir", has_tab: false, string_count: 0, tuning_name: null, has_lyrics: true }),
      track({ index: 3, name: "Kit", is_percussion: true, has_tab: false, string_count: 0, tuning_name: null }),
    ]);
    expect(icons.map((icon) => icon.kind)).toEqual(["lyrics", "tab", "setup", "drums"]);
    expect(icons[0].title).toBe("Lyrics: Vocals, Choir");
    expect(icons[2].title).toBe("Capo / tuning: Lead");
  });

  it("names unnamed tracks by number and handles none", () => {
    expect(hitIcons([track({ name: "", has_chords: true })])[0].title).toBe("Chord symbols: Track 1");
    expect(hitIcons([])).toEqual([]);
  });
});

describe("hitTooltip", () => {
  it("lists the path and each track", () => {
    const tooltip = hitTooltip(
      hit({
        tracks: [
          track({ tuning_name: "Drop D", capo: 2 }),
          track({ index: 1, name: "Bass", instrument: "Fingered Bass", tuning_name: null }),
          track({ index: 2, name: "Kit", instrument: "Drums", has_tab: false }),
        ],
      }),
    );
    expect(tooltip.split("\n")).toEqual([
      "/music/metallica/one.gp5",
      "Lead – Distortion Guitar – Drop D · Capo 2",
      "Bass – Fingered Bass – Custom tuning",
      "Kit – Drums",
    ]);
  });
});

describe("snippetSegments", () => {
  it("splits matches from plain text", () => {
    expect(snippetSegments(`Master of ${MATCH_START}Pup${MATCH_END}pets`)).toEqual([
      { text: "Master of ", match: false },
      { text: "Pup", match: true },
      { text: "pets", match: false },
    ]);
  });

  it("handles several matches and none", () => {
    expect(snippetSegments(`${MATCH_START}a${MATCH_END} ${MATCH_START}b${MATCH_END}`)).toEqual([
      { text: "a", match: true },
      { text: " ", match: false },
      { text: "b", match: true },
    ]);
    expect(snippetSegments("plain")).toEqual([{ text: "plain", match: false }]);
    expect(snippetSegments("")).toEqual([]);
  });
});

describe("formatting", () => {
  it("groups thousands", () => {
    expect(formatCount(0)).toBe("0");
    expect(formatCount(999)).toBe("999");
    expect(formatCount(1234)).toBe("1 234");
    expect(formatCount(1234567)).toBe("1 234 567");
  });

  it("formats local timestamps", () => {
    const seconds = new Date(2026, 10, 29, 14, 2).getTime() / 1000;
    expect(formatTimestamp(seconds)).toBe("2026-11-29 14:02");
  });

  it("counts results and labels facets", () => {
    expect(formatResultCount(0)).toBe("No match");
    expect(formatResultCount(1)).toBe("1 result");
    expect(formatResultCount(3)).toBe("3 results");
    expect(facetLabel({ value: "Metallica", count: 12 })).toBe("Metallica (12)");
  });
});

describe("formatIndexStatus", () => {
  it("says when disabled or never run", () => {
    expect(formatIndexStatus(status({ enabled: false }))).toBe("Disabled on this server (--no-index)");
    expect(formatIndexStatus(status())).toBe("Not indexed yet");
  });

  it("shows progress while running", () => {
    expect(formatIndexStatus(status({ running: true, progress: { current: 12, total: 1300 } }))).toBe(
      "Indexing 12/1 300…",
    );
    expect(formatIndexStatus(status({ running: true }))).toBe("Indexing…");
  });

  it("summarises the last run", () => {
    const lastRun = new Date(2026, 10, 29, 14, 2).getTime() / 1000;
    expect(formatIndexStatus(status({ last_run: lastRun, failed: 3 }))).toBe(
      "1 234 files · 3 failed · last run 2026-11-29 14:02",
    );
    expect(formatIndexStatus(status({ last_run: lastRun, files: 1 }))).toBe("1 file · last run 2026-11-29 14:02");
  });

  it("summarises a finished run", () => {
    expect(runSummary({ type: "done", files: 10, failed: 0, indexed: 2, removed: 0 })).toBe("10 files indexed");
    expect(runSummary({ type: "done", files: 1, failed: 2, indexed: 3, removed: 4 })).toBe(
      "1 file indexed · 2 failed · 4 removed",
    );
    expect(runSummary({ type: "done", files: 5, failed: 0, indexed: 3, removed: 1, added: 2 })).toBe(
      "5 files indexed · 2 new · 1 removed",
    );
  });
});

describe("latestRequest", () => {
  it("aborts the request before when the next one starts", () => {
    const requests = latestRequest();
    const first = requests.next();
    expect(first.aborted).toBe(false);
    const second = requests.next();
    expect(first.aborted).toBe(true);
    expect(second.aborted).toBe(false);
  });

  it("cancels the request in flight, and nothing twice", () => {
    const requests = latestRequest();
    requests.cancel();
    const only = requests.next();
    requests.cancel();
    expect(only.aborted).toBe(true);
    requests.cancel();
    expect(requests.next().aborted).toBe(false);
  });
});

describe("debounce", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("runs once after the calls stop, with the last arguments", () => {
    vi.useFakeTimers();
    const seen: string[] = [];
    const debounced = debounce((value: string) => seen.push(value), 250);
    debounced.call("m");
    vi.advanceTimersByTime(200);
    debounced.call("me");
    vi.advanceTimersByTime(200);
    expect(seen).toEqual([]);
    vi.advanceTimersByTime(50);
    expect(seen).toEqual(["me"]);
  });

  it("can be cancelled", () => {
    vi.useFakeTimers();
    const seen: number[] = [];
    const debounced = debounce(() => seen.push(1), 100);
    debounced.call();
    debounced.cancel();
    vi.advanceTimersByTime(500);
    expect(seen).toEqual([]);
    debounced.cancel();
  });
});

describe("hitIcons with playing styles", () => {
  it("adds the styles some track reaches, after the content icons", () => {
    const styled = track({
      name: "Rhythm",
      style: { single: 0.05, chords: 0.7, arpeggios: 0.2, thumb_bass: 0 },
    });
    const icons = hitIcons([styled], 10);
    expect(icons.map((icon) => icon.kind)).toEqual(["tab", "chord", "arpeggio"]);
    expect(icons[1].title).toBe("Chords: Rhythm 70 %");
    // A higher threshold hides the arpeggios; the default is 10 %.
    expect(hitIcons([styled], 25).map((icon) => icon.kind)).toEqual(["tab", "chord"]);
    expect(hitIcons([styled]).map((icon) => icon.kind)).toEqual(["tab", "chord", "arpeggio"]);
  });
});

describe("suggestions", () => {
  it("asks for artists, or albums of the artist set", () => {
    expect(suggestQueryString("artist", " met ", EMPTY_SEARCH)).toBe("field=artist&q=met&limit=20");
    expect(suggestQueryString("artist", "", { ...EMPTY_SEARCH, artist: "x" })).toBe("field=artist&limit=20");
    expect(suggestQueryString("album", "ride", { ...EMPTY_SEARCH, artist: "Metallica", artist_exact: true })).toBe(
      "field=album&q=ride&artist=Metallica&limit=20",
    );
    expect(suggestQueryString("album", "", { ...EMPTY_SEARCH, artist: "meta" })).toBe(
      "field=album&artist_contains=meta&limit=20",
    );
  });

  it("moves the highlight with wrapping", () => {
    expect(moveActive(-1, 3, 1)).toBe(0);
    expect(moveActive(-1, 3, -1)).toBe(2);
    expect(moveActive(2, 3, 1)).toBe(0);
    expect(moveActive(0, 3, -1)).toBe(2);
    expect(moveActive(0, 0, 1)).toBe(-1);
  });

  it("finds the typed text in a value, case and accents ignored", () => {
    expect(matchRange("Metallica", "ALLI")).toEqual([3, 7]);
    expect(matchRange("Beyoncé", "once")).toEqual([3, 7]);
    expect(matchRange("Mötley Crüe", "motley")).toEqual([0, 6]);
    expect(matchRange("ﬁre", "fi")).toEqual([0, 1]);
    expect(matchRange("Metallica", "zz")).toBeNull();
    expect(matchRange("Metallica", "  ")).toBeNull();
  });
});

describe("tunings and tempo filters", () => {
  it("send the checked tunings one per line and the tempo bounds", () => {
    const state = { ...EMPTY_SEARCH, tunings: ["Drop D", "Open G"], tempo_min: 80, tempo_max: null };
    expect(searchQueryString(state)).toBe("tuning=Drop+D%0AOpen+G&tempo_min=80&limit=50");
    expect(isSearchActive({ ...EMPTY_SEARCH, tunings: ["Drop D"] })).toBe(true);
    expect(isSearchActive({ ...EMPTY_SEARCH, tempo_max: 120 })).toBe(true);
    expect(isSearchActive(EMPTY_SEARCH)).toBe(false);
  });

  it("reads the remembered tunings, ignoring what isn't a list of names", () => {
    expect(parseSavedTunings('["Drop D","Open G"]')).toEqual(["Drop D", "Open G"]);
    expect(parseSavedTunings('["Drop D", 3, ""]')).toEqual(["Drop D"]);
    expect(parseSavedTunings("{")).toEqual([]);
    expect(parseSavedTunings('"Drop D"')).toEqual([]);
    expect(parseSavedTunings(null)).toEqual([]);
  });

  it("labels the tuning dropdown", () => {
    expect(tuningSummary([])).toBe("Tuning");
    expect(tuningSummary(["Drop D"])).toBe("Drop D");
    expect(tuningSummary(["Drop D", "Open G", "DADGAD"])).toBe("Tunings (3)");
  });

  it("turns the sliders into bounds, the ends meaning none", () => {
    const bounds = tempoBounds({ min: 41.5, max: 239.2 });
    expect(bounds).toEqual({ min: 41, max: 240 });
    expect(tempoFilter(41, 240, bounds)).toEqual({ tempo_min: null, tempo_max: null });
    expect(tempoFilter(80, 140, bounds)).toEqual({ tempo_min: 80, tempo_max: 140 });
    expect(tempoFilter(140, 80, bounds)).toEqual({ tempo_min: 80, tempo_max: 140 });
    expect(tempoFilter(41, 120, bounds)).toEqual({ tempo_min: null, tempo_max: 120 });
    expect(tempoBounds({ min: 120, max: 120 })).toEqual({ min: 120, max: 120 });
  });

  it("labels the tempo range", () => {
    expect(tempoLabel(null, null)).toBe("Tempo: any");
    expect(tempoLabel(80, 140)).toBe("Tempo: 80–140 BPM");
    expect(tempoLabel(80, null)).toBe("Tempo: from 80 BPM");
    expect(tempoLabel(null, 140)).toBe("Tempo: up to 140 BPM");
  });
});

describe("instrument filters", () => {
  it("send the strings and range, the octave shift only with a bound", () => {
    const state = { ...EMPTY_SEARCH, family: "Keys", range_low: 48, range_high: 96, octave_shift: true };
    expect(searchQueryString(state)).toBe("family=Keys&range_low=48&range_high=96&octave_shift=true&limit=50");
    expect(searchQueryString({ ...EMPTY_SEARCH, max_strings: 6 })).toBe("strings=6&limit=50");
    expect(searchQueryString({ ...EMPTY_SEARCH, q: "x", octave_shift: true })).toBe("q=x&limit=50");
    expect(isSearchActive({ ...EMPTY_SEARCH, max_strings: 6 })).toBe(true);
    expect(isSearchActive({ ...EMPTY_SEARCH, range_high: 84 })).toBe(true);
    expect(isSearchActive({ ...EMPTY_SEARCH, octave_shift: true })).toBe(false);
  });

  it("send the effort with the instrument's filters", () => {
    const state = { ...EMPTY_SEARCH, family: "Bass", max_strings: 4, max_effort: "medium" as const };
    expect(searchQueryString(state)).toBe("family=Bass&strings=4&effort=medium&limit=50");
    expect(isSearchActive({ ...EMPTY_SEARCH, max_effort: "very_hard" })).toBe(true);
  });

  it("reads the remembered instrument, dropping what doesn't fit", () => {
    expect(parseSavedInstrument('{"max_strings":6,"range_low":48,"range_high":96,"octave_shift":true}')).toEqual({
      max_strings: 6,
      range_low: 48,
      range_high: 96,
      octave_shift: true,
      max_effort: "",
    });
    expect(parseSavedInstrument('{"max_effort":"hard"}')).toEqual({ ...NO_INSTRUMENT_FILTER, max_effort: "hard" });
    expect(parseSavedInstrument('{"max_effort":"insane"}')).toEqual(NO_INSTRUMENT_FILTER);
    expect(parseSavedInstrument('{"max_strings":0,"range_low":5,"range_high":200,"octave_shift":"yes"}')).toEqual(
      NO_INSTRUMENT_FILTER,
    );
    expect(parseSavedInstrument('{"range_low":72,"range_high":60}')).toEqual({
      ...NO_INSTRUMENT_FILTER,
      range_low: 72,
    });
    expect(parseSavedInstrument('{"max_strings":6.5}')).toEqual(NO_INSTRUMENT_FILTER);
    expect(parseSavedInstrument("[")).toEqual(NO_INSTRUMENT_FILTER);
    expect(parseSavedInstrument("4")).toEqual(NO_INSTRUMENT_FILTER);
    expect(parseSavedInstrument(null)).toEqual(NO_INSTRUMENT_FILTER);
  });

  it("labels the range and its choices", () => {
    expect(rangeLabel(null, null)).toBe("Range: any");
    expect(rangeLabel(48, 96)).toBe("Range: C3–C7 (49 keys)");
    expect(rangeLabel(40, null)).toBe("Range: from E2");
    expect(rangeLabel(null, 84)).toBe("Range: up to C6");
    expect(rangeChoiceLabel(60)).toBe("C4 (middle C)");
    expect(rangeChoiceLabel(61)).toBe("C♯4");
  });

  it("shows what each track needs in the tooltip", () => {
    const tooltip = hitTooltip(
      hit({
        tracks: [
          track({ string_count: 7, strings_used: 6, pitch_low: 40, pitch_high: 76 }),
          track({ index: 1, name: "Rhythm", strings_used: 6, pitch_low: 40, pitch_high: 64 }),
          track({ index: 2, name: "Piano", instrument: "Acoustic Grand Piano", has_tab: false, pitch_low: 36, pitch_high: 84 }),
        ],
      }),
    );
    expect(tooltip.split("\n").slice(1)).toEqual([
      "Lead – Distortion Guitar – Standard – 6 of 7 strings · E2–E5",
      "Rhythm – Distortion Guitar – Standard – E2–E4",
      "Piano – Acoustic Grand Piano – C2–C6",
    ]);
  });
});
