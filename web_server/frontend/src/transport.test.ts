import { describe, expect, it } from "vitest";

import {
  type BeatLike,
  type TransportInputs,
  EMPTY_POSITION_TEXT,
  PAUSE_LABEL,
  PLAY_LABEL,
  QUARTER_TICKS,
  formatClock,
  formatElapsed,
  formatPosition,
  positionOfBeat,
  ticksPerMetricBeat,
  transportView,
} from "./transport";

function beatAt(barIndex: number, playbackStart: number, numerator = 4, denominator = 4): BeatLike {
  return {
    playbackStart,
    voice: {
      bar: {
        masterBar: {
          index: barIndex,
          timeSignatureNumerator: numerator,
          timeSignatureDenominator: denominator,
        },
      },
    },
  };
}

describe("ticksPerMetricBeat", () => {
  it("follows the time-signature denominator", () => {
    expect(ticksPerMetricBeat(4)).toBe(QUARTER_TICKS);
    expect(ticksPerMetricBeat(8)).toBe(QUARTER_TICKS / 2);
    expect(ticksPerMetricBeat(2)).toBe(QUARTER_TICKS * 2);
    expect(ticksPerMetricBeat(16)).toBe(QUARTER_TICKS / 4);
  });

  it("falls back to a quarter for a broken denominator", () => {
    expect(ticksPerMetricBeat(0)).toBe(QUARTER_TICKS);
    expect(ticksPerMetricBeat(-3)).toBe(QUARTER_TICKS);
  });
});

describe("positionOfBeat", () => {
  it("is 1-based for the first beat of the first bar", () => {
    expect(positionOfBeat(beatAt(0, 0))).toEqual({ bar: 1, beat: 1, beatsPerBar: 4 });
  });

  it("counts quarter beats in 4/4", () => {
    expect(positionOfBeat(beatAt(4, QUARTER_TICKS * 2)).beat).toBe(3);
    expect(positionOfBeat(beatAt(4, QUARTER_TICKS * 3)).beat).toBe(4);
    expect(positionOfBeat(beatAt(4, 0)).bar).toBe(5);
  });

  it("reports an off-beat note in the beat it falls in", () => {
    // The "and" of 2 in 4/4.
    expect(positionOfBeat(beatAt(0, QUARTER_TICKS * 1.5)).beat).toBe(2);
  });

  it("counts eighths in 6/8 and halves in 2/2", () => {
    expect(positionOfBeat(beatAt(0, (QUARTER_TICKS / 2) * 5, 6, 8))).toEqual({
      bar: 1,
      beat: 6,
      beatsPerBar: 6,
    });
    expect(positionOfBeat(beatAt(0, QUARTER_TICKS * 2, 2, 2)).beat).toBe(2);
  });

  it("clamps over-full bars and negative starts", () => {
    expect(positionOfBeat(beatAt(0, QUARTER_TICKS * 7)).beat).toBe(4);
    expect(positionOfBeat(beatAt(0, -10)).beat).toBe(1);
  });

  it("never reports zero beats per bar", () => {
    expect(positionOfBeat(beatAt(0, 0, 0, 4))).toEqual({ bar: 1, beat: 1, beatsPerBar: 1 });
  });
});

describe("formatPosition", () => {
  it("renders bar : beat", () => {
    expect(formatPosition({ bar: 12, beat: 3, beatsPerBar: 4 })).toBe("12 : 3");
  });

  it("renders a placeholder without a position", () => {
    expect(formatPosition(null)).toBe(EMPTY_POSITION_TEXT);
  });
});

describe("formatClock", () => {
  it("formats minutes and zero-padded seconds", () => {
    expect(formatClock(0)).toBe("0:00");
    expect(formatClock(9_999)).toBe("0:09");
    expect(formatClock(225_000)).toBe("3:45");
    expect(formatClock(59 * 60_000 + 59_000)).toBe("59:59");
  });

  it("switches to h:mm:ss from one hour on", () => {
    expect(formatClock(3_600_000)).toBe("1:00:00");
    expect(formatClock(3_600_000 + 5 * 60_000 + 7_000)).toBe("1:05:07");
  });

  it("treats negative and non-finite input as zero", () => {
    expect(formatClock(-500)).toBe("0:00");
    expect(formatClock(Number.NaN)).toBe("0:00");
    expect(formatClock(Number.POSITIVE_INFINITY)).toBe("0:00");
  });

  it("formats elapsed against total", () => {
    expect(formatElapsed(12_400, 225_000)).toBe("0:12 / 3:45");
  });
});

describe("transportView", () => {
  const ready: TransportInputs = {
    scoreReady: true,
    hasBackingTrack: false,
    soundFontReady: true,
    soundFontLabel: "FluidR3Mono_GM.sf3",
    playing: false,
  };

  it("disables everything until a score is loaded", () => {
    const view = transportView({ ...ready, scoreReady: false });
    expect(view.playDisabled).toBe(true);
    expect(view.stopDisabled).toBe(true);
  });

  it("waits for the SoundFont on synthesized scores", () => {
    const view = transportView({ ...ready, soundFontReady: false });
    expect(view.playDisabled).toBe(true);
    expect(view.stopDisabled).toBe(true);
    expect(view.playTitle).toBe("Loading SoundFont…");
  });

  it("does not need a SoundFont when the score has a backing track", () => {
    const view = transportView({ ...ready, soundFontReady: false, hasBackingTrack: true });
    expect(view.playDisabled).toBe(false);
    expect(view.stopDisabled).toBe(false);
    expect(view.playTitle).toContain("original audio");
  });

  it("names the SoundFont in the play tooltip", () => {
    const view = transportView(ready);
    expect(view.playDisabled).toBe(false);
    expect(view.stopDisabled).toBe(false);
    expect(view.playTitle).toContain("FluidR3Mono_GM.sf3");
  });

  it("names the play key in the tooltip when it has one", () => {
    expect(transportView({ ...ready, playKey: "Space" }).playTitle).toMatch(/^Play \/ pause \(Space\) — /);
    expect(transportView({ ...ready, playKey: null }).playTitle).toMatch(/^Play \/ pause — /);
    expect(transportView({ ...ready, hasBackingTrack: true, playKey: "p" }).playTitle).toBe("Play / pause original audio (p)");
  });

  it("toggles the label between play and pause", () => {
    expect(transportView(ready).playLabel).toBe(PLAY_LABEL);
    expect(transportView({ ...ready, playing: true }).playLabel).toBe(PAUSE_LABEL);
    // The label tracks state even while the button is disabled.
    expect(transportView({ ...ready, scoreReady: false, playing: true }).playLabel).toBe(PAUSE_LABEL);
  });
});
