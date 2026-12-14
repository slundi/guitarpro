import { describe, expect, it } from "vitest";
import {
  EMPTY_CATALOG,
  NO_TAG_FILTER,
  type TagCatalog,
  findTag,
  groupByNamespace,
  groupNamespace,
  isTagFilterSet,
  isTagQuerySet,
  knownTagFilter,
  matchesTags,
  parseTagWords,
  setTagFilter,
  sharedTags,
  tagFilterSummary,
  tagLabel,
  tagQuery,
  tagSections,
  tagSuggestions,
  tagsOf,
} from "./tags";

const CATALOG: TagCatalog = {
  namespaces: [
    { id: 1, name: "Ambiance", one_value: false, color: "blue", several: 0 },
    { id: 2, name: "band", one_value: true, color: "green", several: 0 },
  ],
  tags: [
    { id: 10, namespace: null, name: "Été", files: 2 },
    { id: 11, namespace: null, name: "to learn", files: 9 },
    { id: 20, namespace: 1, name: "calm", files: 5 },
    { id: 21, namespace: 1, name: "very calm", files: 1 },
    { id: 22, namespace: 1, name: "rock", files: 7 },
    { id: 30, namespace: 2, name: "approved", files: 3 },
    { id: 31, namespace: 2, name: "app idea", files: 0 },
  ],
};

const parse = (text: string) => parseTagWords(text, CATALOG);
const query = (text: string, filter = NO_TAG_FILTER) => tagQuery(CATALOG, filter, parse(text).words);

describe("the catalog", () => {
  it("writes tags as typed", () => {
    expect(CATALOG.tags.map((tag) => tagLabel(CATALOG, tag)).slice(0, 3)).toEqual(["Été", "to learn", "Ambiance:calm"]);
  });

  it("finds a tag whatever the case, accents and spaces", () => {
    expect(findTag(CATALOG, "ete")?.id).toBe(10);
    expect(findTag(CATALOG, " ambiance : VERY  calm ")?.id).toBe(21);
    expect(findTag(CATALOG, "calm")).toBeNull();
    expect(findTag(CATALOG, "band:calm")).toBeNull();
  });

  it("lists the tags by namespace, the plain ones first", () => {
    expect(tagSections(CATALOG).map((section) => [section.namespace?.name ?? null, section.tags.length])).toEqual([
      [null, 2],
      ["Ambiance", 3],
      ["band", 2],
    ]);
    expect(tagSections(EMPTY_CATALOG)).toEqual([]);
  });

  it("gives a file's tags in the catalog's order", () => {
    expect(tagsOf(CATALOG, [30, 10, 99]).map((tag) => tag.id)).toEqual([10, 30]);
  });
});

describe("tagSuggestions", () => {
  const values = (typed: string, except: number[] = []) => tagSuggestions(CATALOG, typed, except).map((item) => item.value);

  it("suggests the most used first", () => {
    expect(values("")[0]).toBe("to learn");
    expect(values("", [11])[0]).toBe("Ambiance:rock");
    expect(tagSuggestions(CATALOG, "", [], 2)).toHaveLength(2);
  });

  it("puts the names that start with the text before the others", () => {
    expect(values("calm")).toEqual(["Ambiance:calm", "Ambiance:very calm"]);
    expect(values("amb")).toHaveLength(3);
    expect(values("zzz")).toEqual([]);
  });
});

describe("parseTagWords", () => {
  it("takes the namespaces there are out of the text", () => {
    expect(parse("one ambiance:calm metallica")).toEqual({
      text: "one metallica",
      words: [{ namespace: 1, ids: [20], without: false }],
    });
    expect(parse("-band:approved")).toEqual({ text: "", words: [{ namespace: 2, ids: [30], without: true }] });
  });

  it("leaves anything else as it was typed", () => {
    for (const text of ["AC:DC  live", "mood:calm", "12:30", "x-band:y", ":calm"]) {
      expect(parse(text)).toEqual({ text, words: [] });
    }
    expect(parseTagWords("tag:calm", EMPTY_CATALOG).text).toBe("tag:calm");
  });

  it("reads quotes, half-typed names and a bare namespace", () => {
    expect(parse('ambiance:"very calm" x').words[0].ids).toEqual([21]);
    expect(parse('ambiance:"very ca').words[0].ids).toEqual([21]);
    expect(parse("band:app").words[0].ids).toEqual([30, 31]);
    expect(parse("ambiance:").words[0].ids).toEqual([20, 21, 22]);
    expect(parse("ambiance:zzz").words[0].ids).toEqual([]);
  });

  it("finds a tag by name alone with tag:", () => {
    expect(parse("tag:calm").words[0]).toEqual({ namespace: null, ids: [20], without: false });
    expect(parse("tag:ete").words[0].ids).toEqual([10]);
    expect(parse("-tag:").words[0]).toMatchObject({ without: true, ids: CATALOG.tags.map((tag) => tag.id) });
  });
});

describe("the filter", () => {
  it("is any inside a namespace, all between them and the plain tags", () => {
    const filter = { include: [20, 22, 30, 10, 11], exclude: [31] };
    expect(tagQuery(CATALOG, filter, [])).toEqual({ all: [[10], [11], [20, 22], [30]], none: [31] });
  });

  it("joins the typed tags to the picked ones", () => {
    expect(query("ambiance:rock -band:approved", { include: [20], exclude: [] })).toEqual({ all: [[20, 22]], none: [30] });
    expect(query("ambiance:calm ambiance:rock").all).toEqual([[20, 22]]);
    expect(query("ambiance:zzz").all).toEqual([[0]]);
    expect(query("tag:zzz").all).toEqual([[0]]);
    expect(query("-ambiance:zzz")).toEqual({ all: [], none: [] });
  });

  it("tells the files it wants", () => {
    const wanted = query("ambiance:calm tag:ete -band:");
    expect(matchesTags([10, 20], wanted)).toBe(true);
    expect(matchesTags([20], wanted)).toBe(false);
    expect(matchesTags([10, 20, 31], wanted)).toBe(false);
    expect(matchesTags([], query(""))).toBe(true);
    expect(matchesTags([], query("ambiance:zzz"))).toBe(false);
    expect(isTagQuerySet(query(""))).toBe(false);
    expect(isTagQuerySet(query("-band:"))).toBe(true);
  });

  it("has a tag wanted, unwanted or neither", () => {
    const wanted = setTagFilter(NO_TAG_FILTER, 20, "include");
    const unwanted = setTagFilter(wanted, 20, "exclude");
    expect([wanted, unwanted]).toEqual([{ include: [20], exclude: [] }, { include: [], exclude: [20] }]);
    expect(isTagFilterSet(unwanted)).toBe(true);
    expect(isTagFilterSet(setTagFilter(unwanted, 20, null))).toBe(false);
  });

  it("says what is picked", () => {
    const summary = (include: number[], exclude: number[]) => tagFilterSummary(CATALOG, { include, exclude }, "Tags");
    expect(summary([], [])).toBe("Tags");
    expect(summary([20], [])).toBe("Ambiance:calm");
    expect(summary([], [11])).toBe("≠ to learn");
    expect(summary([20], [11])).toBe("Tags (2)");
    expect(summary([99], [])).toBe("Tags");
  });

  it("forgets the tags that are gone", () => {
    expect(knownTagFilter(CATALOG, { include: [20, 99], exclude: [98] })).toEqual({ include: [20], exclude: [] });
  });
});

describe("grouping by a namespace", () => {
  const files = [{ ids: [22, 20] }, { ids: [30] }, { ids: [20] }];

  it("puts a file under each of its tags, those without one last", () => {
    const groups = groupByNamespace(files, CATALOG, 1, (file) => file.ids, "(none)");
    expect(groups.map((group) => [group.key, group.label, group.items])).toEqual([
      ["20", "calm", [files[0], files[2]]],
      ["22", "rock", [files[0]]],
      ["", "(none)", [files[1]]],
    ]);
  });

  it("knows a tag grouping", () => {
    expect(groupNamespace("tag:12")).toBe(12);
    expect(groupNamespace("artist")).toBeNull();
  });
});

describe("sharedTags", () => {
  it("counts the files with each tag", () => {
    expect(sharedTags(CATALOG, [[20, 11], [20], []]).map(({ tag, count }) => [tag.id, count])).toEqual([
      [11, 1],
      [20, 2],
    ]);
  });
});
