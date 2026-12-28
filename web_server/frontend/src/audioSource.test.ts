import { describe, expect, it } from "vitest";

import { audioName, formatDuration, identitySyncPoints, playable, scoreMilliseconds, type AudioLink, type PlayedBar } from "./audioSource";

const bar = (index: number, start: number, tempoChanges: PlayedBar["tempoChanges"] = []): PlayedBar => ({
  start,
  end: start + 3840,
  tempoChanges,
  masterBar: { index },
});

const link = (values: Partial<AudioLink>): AudioLink => ({
  id: 1,
  path: "/music/Hush.mp3",
  title: null,
  artist: null,
  duration_ms: null,
  is_default: true,
  active: false,
  missing: false,
  ...values,
});

describe("scoreMilliseconds", () => {
  it("follows the tempo changes, within a bar too", () => {
    // A bar at 120, then half a bar at 120 and half at 60.
    const bars = [
      bar(0, 0, [{ tick: 0, tempo: 120 }]),
      bar(1, 3840, [{ tick: 5760, tempo: 60 }]),
    ];
    expect(scoreMilliseconds(bars)).toBe(2000 + 1000 + 2000);
  });

  it("is 120 bpm without a tempo", () => {
    expect(scoreMilliseconds([bar(0, 0)])).toBe(2000);
  });
});

describe("identitySyncPoints", () => {
  it("ties the start and the end of the last bar's last pass", () => {
    const bars = [bar(0, 0), bar(1, 3840), bar(0, 7680), bar(1, 11520)];
    expect(identitySyncPoints(bars)).toEqual([
      { barIndex: 0, barOccurence: 0, barPosition: 0, millisecondOffset: 0 },
      { barIndex: 1, barOccurence: 1, barPosition: 1, millisecondOffset: 8000 },
    ]);
  });

  it("has none for an empty score", () => {
    expect(identitySyncPoints([])).toEqual([]);
  });
});

describe("recordings", () => {
  it("plays the default one when its file is there", () => {
    const other = link({ id: 2, is_default: false });
    expect(playable([other, link({})])?.id).toBe(1);
    expect(playable([other, link({ missing: true })])).toBeNull();
    expect(playable([link({ id: null })])).toBeNull();
  });

  it("are named by their tags, else their file", () => {
    expect(audioName(link({}))).toBe("Hush.mp3");
    expect(audioName(link({ title: "Hush" }))).toBe("Hush");
    expect(audioName(link({ title: "Hush", artist: "Deep Purple" }))).toBe("Deep Purple – Hush");
  });

  it("show minutes and seconds", () => {
    expect(formatDuration(65_400)).toBe("1:05");
    expect(formatDuration(null)).toBe("–:––");
  });
});
