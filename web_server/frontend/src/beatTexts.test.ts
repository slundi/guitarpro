import { describe, expect, it } from "vitest";

import { BeatTexts, type TextBeat } from "./beatTexts";

describe("BeatTexts", () => {
  it("joins the overlays' labels on one line, before the file's own text", () => {
    const texts = new BeatTexts();
    const plain: TextBeat = { text: null };
    const verse: TextBeat = { text: "Verse" };
    expect(texts.set("setup", [[plain, "Clean"], [verse, "Crunch"]])).toBe(true);
    expect(plain.text).toBe("Clean");
    expect(verse.text).toBe("Crunch — Verse");
    texts.set("scale", [[plain, "A minor pentatonic"], [verse, "C major"]]);
    expect(plain.text).toBe("A minor pentatonic · Clean");
    expect(verse.text).toBe("C major · Crunch — Verse");
  });

  it("puts the file's text back when the labels go", () => {
    const texts = new BeatTexts();
    const verse: TextBeat = { text: "Verse" };
    const plain: TextBeat = { text: null };
    texts.set("scale", [[verse, "C major"], [plain, "A minor"]]);
    texts.set("setup", [[verse, "Clean"]]);
    texts.set("scale", []);
    expect(verse.text).toBe("Clean — Verse");
    expect(plain.text).toBeNull();
    expect(texts.has("scale")).toBe(false);
    expect(texts.has("setup")).toBe(true);
    texts.set("setup", []);
    expect(verse.text).toBe("Verse");
    expect(texts.has("setup")).toBe(false);
  });

  it("moves a layer's labels to other beats", () => {
    const texts = new BeatTexts();
    const first: TextBeat = { text: null };
    const second: TextBeat = { text: "Solo" };
    texts.set("scale", [[first, "E minor"]]);
    expect(texts.set("scale", [[second, "E minor"]])).toBe(true);
    expect(first.text).toBeNull();
    expect(second.text).toBe("E minor — Solo");
  });

  it("tells whether anything changed", () => {
    const texts = new BeatTexts();
    const beat: TextBeat = { text: null };
    expect(texts.set("scale", [])).toBe(false);
    texts.set("scale", [[beat, "C major"]]);
    expect(texts.set("scale", [[beat, "C major"]])).toBe(false);
  });
});
