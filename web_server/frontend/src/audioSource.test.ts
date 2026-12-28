import { describe, expect, it } from "vitest";

import { audioName, formatDuration, playable, type AudioLink } from "./audioSource";

const link = (values: Partial<AudioLink>): AudioLink => ({
  id: 1,
  path: "/music/Hush.mp3",
  title: null,
  artist: null,
  duration_ms: null,
  is_default: true,
  active: false,
  missing: false,
  tempo_factor: 1,
  anchors: [],
  bar_count: null,
  ...values,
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
