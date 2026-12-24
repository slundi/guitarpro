// Our renderer in alphaTab's place, on real files: the events alphaTab
// waits for, and a position for every beat it can play.

import { readFileSync, readdirSync } from "node:fs";

import * as alphaTab from "@coderline/alphatab";
import { describe, expect, it, vi } from "vitest";

import type { LoadedRenderer } from "./module";
import * as wasm from "./pkg/renderer_wasm";
import { ScoreRenderer, type ScoreSource, drawChoices } from "./scoreRenderer";

const TEST_FILES = new URL("../../../../test/", import.meta.url);

wasm.initSync({ module: readFileSync(new URL("./pkg/renderer_wasm_bg.wasm", import.meta.url)) });
const loaded: LoadedRenderer = { wasm, font: wasm.Font.bravura() };

const fileBytes = (name: string) => new Uint8Array(readFileSync(new URL(encodeURIComponent(name), TEST_FILES)));
const readAlphaTab = (name: string) =>
  alphaTab.importer.ScoreLoader.loadScoreFromBytes(fileBytes(name), new alphaTab.Settings());
const source = (name: string): ScoreSource => ({ key: name, bytes: () => Promise.resolve(fileBytes(name)) });

function setUp(first: ScoreSource | null) {
  const state = { source: first, glyphs: "", failures: [] as unknown[], events: [] as string[] };
  const renderer = new ScoreRenderer({
    source: () => state.source,
    showGlyphs: (svg) => { state.glyphs = svg; },
    failed: (error) => { state.failures.push(error); },
    load: () => Promise.resolve(loaded),
  });
  const pieces: alphaTab.rendering.RenderFinishedEventArgs[] = [];
  renderer.preRender.on((resize) => { pieces.length = 0; state.events.push(`pre ${resize}`); });
  renderer.partialLayoutFinished.on((piece) => { pieces.push(piece); });
  renderer.renderFinished.on((result) => { state.events.push(`finished ${result.totalWidth > 0}`); });
  renderer.postRenderFinished.on(() => { state.events.push("post"); });
  const settings = new alphaTab.Settings();
  renderer.updateSettings(settings);
  renderer.width = 900;
  /** Resolves with the next render's end, or its failure. */
  const settled = () => vi.waitFor(() => {
    if (state.events[state.events.length - 1] !== "post" && state.failures.length === 0) throw new Error("still drawing");
  }, { interval: 1, timeout: 5000 });
  return { renderer, state, pieces, settings, settled };
}

type Lookup = alphaTab.rendering.BoundsLookup;
const lookupOf = (renderer: ScoreRenderer): Lookup => {
  if (!renderer.boundsLookup) throw new Error("no bounds");
  return renderer.boundsLookup;
};

describe("ScoreRenderer on Demo v5.gp5", () => {
  const score = readAlphaTab("Demo v5.gp5");

  it("lays the systems out, then draws the ones asked for", async () => {
    const { renderer, state, pieces, settled } = setUp(source("Demo v5.gp5"));
    const drawn: string[] = [];
    renderer.partialRenderFinished.on((piece) => { drawn.push(String(piece.renderResult)); });
    renderer.renderScore(score, [0]);
    await settled();
    expect(state.events).toEqual(["pre false", "finished true", "post"]);
    expect(pieces.length).toBeGreaterThan(1);
    expect(pieces[0].firstMasterBarIndex).toBe(0);
    expect(pieces[pieces.length - 1].lastMasterBarIndex).toBe(score.masterBars.length - 1);
    expect(new Set(pieces.map((piece) => piece.id)).size).toBe(pieces.length);
    expect(state.glyphs).toContain('id="smufl-noteheadBlack"');

    renderer.renderResult(pieces[1].id);
    renderer.renderResult("gone");
    expect(drawn).toHaveLength(1);
    expect(drawn[0]).toMatch(/^<svg/);
  });

  it("finds the beat under a click and the note under a head", async () => {
    const { renderer, settled } = setUp(source("Demo v5.gp5"));
    renderer.renderScore(score, [0]);
    await settled();
    const lookup = lookupOf(renderer);
    const beats = score.tracks[0].staves[0].bars.flatMap((bar) => bar.voices[0].beats);
    const withNotes = beats.filter((beat) => (lookup.findBeat(beat)?.notes?.length ?? 0) > 0);
    expect(withNotes.length).toBeGreaterThan(20);
    for (const beat of withNotes.slice(0, 20)) {
      const bounds = lookup.findBeat(beat);
      if (!bounds) continue;
      const { x, y, h } = bounds.realBounds;
      const middle = (x + bounds.onNotesX) / 2;
      expect(lookup.getBeatAtPos(middle, y + h / 2)?.id).toBe(beat.id);
      const head = bounds.notes?.[0].noteHeadBounds;
      if (head) expect(lookup.getNoteAtPos(beat, head.x + head.w / 2, head.y + head.h / 2)).not.toBeNull();
    }
  });

  it("goes on one line in the horizontal layout, wider with the zoom", async () => {
    const { renderer, pieces, settings, settled } = setUp(source("Demo v5.gp5"));
    settings.display.layoutMode = alphaTab.LayoutMode.Horizontal;
    renderer.renderScore(score, [0]);
    await settled();
    expect(pieces).toHaveLength(1);
    const width = pieces[0].width;
    settings.display.scale = 2;
    renderer.render();
    await settled();
    expect(pieces[0].width).toBeGreaterThan(width * 1.8);
  });

  it("only keeps the latest of several renders", async () => {
    const { renderer, state, settled } = setUp(source("Demo v5.gp5"));
    renderer.renderScore(score, [0]);
    renderer.renderScore(score, [1]);
    renderer.resizeRender();
    await settled();
    expect(state.events).toEqual(["pre false", "pre false", "pre true", "finished true", "post"]);
    expect(lookupOf(renderer).staffSystems[0].bars[0].bars[0].bar.staff.track.index).toBe(1);
  });

  it("writes one SVG file, and forgets everything once destroyed", async () => {
    const { renderer, state, settled } = setUp(source("Demo v5.gp5"));
    expect(renderer.svgDocument("#000", "#aaa")).toBeNull();
    renderer.renderScore(score, [0]);
    await settled();
    const svg = renderer.svgDocument("#123456", "#abcdef") ?? "";
    expect(svg).toContain('color="#123456"');
    expect(svg).toContain("<defs>");
    expect(svg.match(/<svg x=/g)?.length).toBe(lookupOf(renderer).staffSystems.length);
    renderer.destroy();
    expect(renderer.svgDocument("#000", "#aaa")).toBeNull();
    expect(state.glyphs).toBe("");
    renderer.render();
    await vi.waitFor(() => expect(renderer.boundsLookup).not.toBeNull());
  });
});

describe("ScoreRenderer without a drawing", () => {
  it("finishes empty without a score, and waits for a width", async () => {
    const { renderer, state, settled } = setUp(null);
    renderer.renderScore(null, null);
    await settled();
    expect(state.events).toEqual(["pre false", "finished false", "post"]);
    renderer.width = 0;
    renderer.render();
    expect(state.events).toHaveLength(3);
  });

  it("says when it can't draw the file", async () => {
    const { renderer, state, settled } = setUp({ key: "junk", bytes: () => Promise.resolve(new Uint8Array([1, 2, 3])) });
    renderer.renderScore(readAlphaTab("Demo v5.gp5"), [0]);
    await settled();
    expect(state.failures).toHaveLength(1);
    expect(state.events).toEqual(["pre false"]);
  });
});

describe("drawChoices", () => {
  it("reads alphaTab's display settings", () => {
    const settings = new alphaTab.Settings();
    settings.display.staveProfile = alphaTab.StaveProfile.Tab;
    settings.display.scale = 1.5;
    expect(drawChoices(settings, [2], 700)).toEqual({ tracks: [2], staves: "tab", width: 700, space: 12 });
    settings.display.staveProfile = alphaTab.StaveProfile.Score;
    expect(drawChoices(settings, [2], 700).staves).toBe("score");
    settings.display.staveProfile = alphaTab.StaveProfile.ScoreTab;
    expect(drawChoices(settings, [2], 700).staves).toBe("both");
  });
});

/** Files our reader (guitarpro) misreads: notes alphaTab has, we haven't.
 * One fixed there leaves this list. */
const MISREAD = [
  "Chords.gp3", "Demo v5.gp5", "all-percussion.gpx", "chordnames_keyboard.gpx", "clefs.gpx", "the-beatles-let_it_be.gp3",
];

describe("every file in test/", () => {
  const names = readdirSync(TEST_FILES).filter((name) => /\.(gp3|gp4|gp5|gpx|gp)$/.test(name));

  it("has a place for every playable beat, and every note unless misread", async () => {
    const missing: string[] = [];
    const lost: string[] = [];
    for (const name of names) {
      let score: alphaTab.model.Score;
      try {
        score = readAlphaTab(name);
      } catch {
        continue; // alphaTab can't open it: the page has nothing to draw.
      }
      const { renderer, state, settled } = setUp(source(name));
      renderer.renderScore(score, score.tracks.map((track) => track.index));
      await settled();
      expect(state.failures, name).toEqual([]);
      const lookup = lookupOf(renderer);
      const voices = score.tracks.flatMap((track) => track.staves).flatMap((staff) => staff.bars).flatMap((bar) => bar.voices);
      for (const voice of voices) {
        if (voice.isEmpty && voice.index > 0) continue;
        if (voice.beats.some((beat) => !lookup.findBeat(beat))) missing.push(`${name} bar ${voice.bar.index}`);
      }
      if (renderer.lostNotes > 0) lost.push(name);
      renderer.destroy();
    }
    expect(missing).toEqual([]);
    expect(lost.sort()).toEqual([...MISREAD].sort());
  }, 30_000);
});
