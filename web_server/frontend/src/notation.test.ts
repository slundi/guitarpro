import { describe, expect, it } from "vitest";
import { isNotationOnly, isReadOnlyFile, NOTATION_ONLY_MARKER } from "./notation";

describe("notation-only scores", () => {
  it("are told by the server's mark", () => {
    expect(isNotationOnly({ instructions: NOTATION_ONLY_MARKER })).toBe(true);
    expect(isNotationOnly({ instructions: "Play softly" })).toBe(false);
    expect(isNotationOnly(null)).toBe(false);
  });

  it("come from files that are never written", () => {
    expect(isReadOnlyFile("/music/Reel.ABC")).toBe(true);
    expect(isReadOnlyFile("/music/abc.gp5")).toBe(false);
  });
});

describe("a tune of a book", () => {
  it("is read-only like its file", () => {
    expect(isReadOnlyFile("/m/book.ABC#12")).toBe(true);
    expect(isReadOnlyFile("/m/book.abc#@2")).toBe(true);
  });
});
