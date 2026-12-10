import { describe, expect, it } from "vitest";

import {
  type GameScene,
  HIT_FLASH_MS,
  drawGame,
  fallY,
  keyboardGeometry,
  laneX,
  neckGeometry,
  stringRowY,
  wireX,
} from "./game";
import { type Highway, type HighwayNote, EMPTY_HIGHWAY, STRING_COLORS } from "./highway";
import type { InstrumentTrack } from "./instrument";

/** A canvas context that records what is drawn. */
function recordingContext(): { ctx: CanvasRenderingContext2D; calls: { name: string; args: unknown[]; fill: unknown }[] } {
  const calls: { name: string; args: unknown[]; fill: unknown }[] = [];
  const state: Record<string, unknown> = {};
  const ctx = new Proxy(state, {
    get(target, property: string) {
      if (property in target) return target[property];
      return (...args: unknown[]) => calls.push({ name: property, args, fill: target.fillStyle });
    },
    set(target, property: string, value) {
      target[property] = value;
      return true;
    },
  }) as unknown as CanvasRenderingContext2D;
  return { ctx, calls };
}

const GUITAR: InstrumentTrack = {
  index: 0,
  name: "Guitar",
  tuning: [40, 45, 50, 55, 59, 64],
  capo: 0,
  isPercussion: false,
  maxFret: 7,
  pitchRange: [40, 71],
};

function highwayNote(start: number, end: number, string: number, fret: number, pitch: number): HighwayNote {
  return { start, end, string, fret, tabFret: fret, pitch, dead: false, bar: 1, onset: 0 };
}

const HIGHWAY: Highway = {
  ...EMPTY_HIGHWAY,
  notes: [
    highwayNote(0, 400, 1, 0, 40),
    highwayNote(1000, 1100, 2, 2, 47),
    highwayNote(2000, 3000, 6, 7, 71),
    highwayNote(9000, 9100, 3, 2, 52),
  ],
  bars: [{ ms: 0, number: 1 }, { ms: 2000, number: 2 }],
  chords: [{ ms: 1000, name: "Em" }],
  longestMs: 1000,
};

function scene(overrides: Partial<GameScene> = {}): GameScene {
  return {
    width: 1000,
    height: 600,
    view: "strings",
    track: GUITAR,
    range: "fit",
    highway: HIGHWAY,
    nowMs: 100,
    lookaheadMs: 3000,
    coloring: "string",
    fingerColorOf: () => undefined,
    ...overrides,
  };
}

function texts(calls: { name: string; args: unknown[] }[]): string[] {
  return calls.filter((call) => call.name === "fillText").map((call) => String(call.args[0]));
}

describe("neck geometry", () => {
  const neck = neckGeometry(1000, 600, 6, 12);

  it("puts the lowest string at the bottom of the neck", () => {
    expect(stringRowY(neck, 1)).toBeGreaterThan(stringRowY(neck, 6));
    expect(stringRowY(neck, 1)).toBeLessThan(neck.bottom);
    expect(stringRowY(neck, 6)).toBeGreaterThan(neck.top);
  });

  it("lays frets out from the nut to the right edge", () => {
    expect(wireX(neck, 0)).toBe(neck.nut);
    expect(wireX(neck, 12)).toBeCloseTo(1000 - 16);
    expect(laneX(neck, 1)).toBeCloseTo(neck.nut + neck.fretWidth / 2);
    expect(laneX(neck, 0)).toBeLessThan(neck.nut);
  });

  it("keeps the vanishing point above the neck", () => {
    expect(neck.vanishing.y).toBeLessThan(neck.top);
    expect(neck.vanishing.x).toBe(500);
  });
});

describe("keyboard geometry", () => {
  it("spreads the white keys over the width and drops notes from the top", () => {
    const keyboard = keyboardGeometry(520, 600, 21, 108);
    expect(keyboard.keyWidth).toBe(10);
    expect(keyboard.top).toBe(480);
    expect(fallY(keyboard, 0)).toBe(480);
    expect(fallY(keyboard, 1)).toBe(0);
    expect(fallY(keyboard, 0.5)).toBe(240);
  });
});

describe("drawGame — strings", () => {
  it("draws coming gems with their fret, bar numbers, chords and the sounding note", () => {
    const { ctx, calls } = recordingContext();
    drawGame(ctx, scene());
    const labels = texts(calls);
    // Coming: fret 2 and fret 7 gems; sounding: the open string on the neck.
    expect(labels).toContain("2");
    expect(labels).toContain("7");
    expect(labels).toContain("0");
    expect(labels).toContain("Em");
    // Bar 2 is ahead; bar 1 (at 0 ms) is behind the playback position.
    expect(labels.filter((label) => label === "2").length).toBeGreaterThanOrEqual(2);
    // The fret-9000 ms note is beyond the lookahead.
    expect(labels).not.toContain("No notes on this track");
  });

  it("colors strings by string when asked", () => {
    const { ctx, calls } = recordingContext();
    drawGame(ctx, scene({ nowMs: 1000 }));
    const fills = calls.filter((call) => call.name === "fill").map((call) => call.fill);
    expect(fills).toContain(STRING_COLORS[1]);
  });

  it("flashes a note that just started", () => {
    const { ctx, calls } = recordingContext();
    drawGame(ctx, scene({ nowMs: 1000 + HIT_FLASH_MS / 2 }));
    const arcs = calls.filter((call) => call.name === "arc");
    const { ctx: later, calls: laterCalls } = recordingContext();
    drawGame(later, scene({ nowMs: 1000 + HIT_FLASH_MS * 0.9 + 10 }));
    expect(arcs.length).toBeGreaterThan(laterCalls.filter((call) => call.name === "arc").length);
  });

  it("says when the track has no notes", () => {
    const { ctx, calls } = recordingContext();
    drawGame(ctx, scene({ highway: EMPTY_HIGHWAY }));
    expect(texts(calls)).toContain("No notes on this track");
  });
});

describe("drawGame — piano", () => {
  it("drops note bars with their names and lights the sounding keys", () => {
    const { ctx, calls } = recordingContext();
    drawGame(ctx, scene({ view: "piano", nowMs: 2100, coloring: "pitch" }));
    const labels = texts(calls);
    expect(labels).toContain("B4");
    expect(labels).toContain("C3");
    // B4 is sounding: its key is filled with B's pitch color.
    const keyFills = calls.filter((call) => call.name === "fillRect").map((call) => call.fill);
    expect(keyFills).toContain("hsl(330, 78%, 62%)");
  });
});
