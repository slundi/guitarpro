// Our renderer in alphaTab's place (Settings › Score & tabs › Score drawn
// by): an alphaTab `IScoreRenderer`, given to its API with
// `ScoreEngine.use`. alphaTab keeps playing the score and showing the
// pieces it's handed; the drawing and every position come from here.
//
// The file is what's drawn, as saved: what the page changes in alphaTab's
// model (a transposition…) isn't in it, except the chords, finger colors and scales (chords.ts, fingers.ts, scales.ts).

import * as alphaTab from "@coderline/alphatab";
import { buildBounds } from "./bounds";
import type { ShownChords } from "./chords";
import type { ShownFingering } from "./fingers";
import type { ShownScales } from "./scales";
import { type Drawing, type LoadedRenderer, type Score, loadRenderer } from "./module";
import type { SystemPlace } from "./places";

/** Pixels per staff space at 100 %, alphaTab's size. */
export const STAFF_SPACE_PX = 8;

type Handler<Args extends unknown[]> = (...args: Args) => void;

/** alphaTab's event emitters, which it doesn't export. */
export class Emitter<Args extends unknown[]> {
  private readonly handlers: Handler<Args>[] = [];

  on(handler: Handler<Args>): () => void {
    this.handlers.push(handler);
    return () => this.off(handler);
  }

  off(handler: Handler<Args>): void {
    const index = this.handlers.indexOf(handler);
    if (index >= 0) this.handlers.splice(index, 1);
  }

  trigger(...args: Args): void {
    for (const handler of [...this.handlers]) handler(...args);
  }
}

/** How a score is drawn. */
export interface DrawChoices {
  tracks: number[];
  staves: "both" | "score" | "tab";
  /** Lines wrapped to this many pixels; null: every bar on one line. */
  width: number | null;
  /** Pixels per staff space. */
  space: number;
}

/** What alphaTab's settings ask for. */
export function drawChoices(settings: alphaTab.Settings, tracks: readonly number[], width: number): DrawChoices {
  const { staveProfile, layoutMode, scale } = settings.display;
  return {
    tracks: [...tracks],
    staves: staveProfile === alphaTab.StaveProfile.Score ? "score" : staveProfile === alphaTab.StaveProfile.Tab ? "tab" : "both",
    width: layoutMode === alphaTab.LayoutMode.Horizontal ? null : width,
    space: STAFF_SPACE_PX * scale,
  };
}

/** A score's file as the server gives it. */
export interface ScoreSource {
  /** The same for the same file. */
  key: string;
  bytes: () => Promise<Uint8Array>;
}

export interface RendererDeps {
  /** The open score's file; null when there's none. */
  source: () => ScoreSource | null;
  /** The glyphs the pieces shown refer to, to hold in the page. */
  showGlyphs: (svg: string) => void;
  /** It can't draw this score. */
  failed: (error: unknown) => void;
  /** The chords to draw over the score; without it, the file's names. */
  chords?: (score: alphaTab.model.Score) => ShownChords;
  /** The fingers to color; null: none. */
  fingering?: () => ShownFingering | null;
  /** Whether bars that repeat are drawn as measure-repeat signs. */
  repeats?: () => boolean;
  /** The page's scales, while they are shown. */
  scales?: () => ShownScales | null;
  /** The module (tests give their own). */
  load?: () => Promise<LoadedRenderer>;
}

interface Drawn {
  key: string;
  drawing: Drawing;
  systems: SystemPlace[];
  space: number;
}

/** Each result's id is its own for the page's life. */
let nextResult = 0;

export class ScoreRenderer {
  boundsLookup: alphaTab.rendering.BoundsLookup | null = null;
  width = 0;
  /** Notes alphaTab has that the last drawing hasn't. */
  lostNotes = 0;
  readonly preRender = new Emitter<[boolean]>();
  readonly renderFinished = new Emitter<[alphaTab.rendering.RenderFinishedEventArgs]>();
  readonly partialRenderFinished = new Emitter<[alphaTab.rendering.RenderFinishedEventArgs]>();
  readonly partialLayoutFinished = new Emitter<[alphaTab.rendering.RenderFinishedEventArgs]>();
  readonly postRenderFinished = new Emitter<[]>();
  readonly error = new Emitter<[Error]>();

  private settings: alphaTab.Settings | null = null;
  private score: alphaTab.model.Score | null = null;
  private tracks: number[] = [];
  /** The latest render wins: an older one stops at its next step. */
  private turn = 0;
  private file: { key: string; score: Score } | null = null;
  private drawn: Drawn | null = null;
  /** The pieces laid out, by result id. */
  private readonly pieces = new Map<string, { index: number; result: alphaTab.rendering.RenderFinishedEventArgs }>();

  constructor(private readonly deps: RendererDeps) {}

  updateSettings(settings: alphaTab.Settings): void {
    this.settings = settings;
  }

  renderScore(score: alphaTab.model.Score | null, trackIndexes: number[] | null): void {
    this.score = score;
    this.tracks = trackIndexes ?? [];
    this.render();
  }

  render(): void {
    void this.draw(false);
  }

  resizeRender(): void {
    void this.draw(true);
  }

  /** A piece came into view: hand its SVG over. */
  renderResult(resultId: string): void {
    const piece = this.pieces.get(resultId);
    if (!piece || !this.drawn || !this.loaded) return;
    piece.result.renderResult = this.drawn.drawing.systemSvg(piece.index, this.loaded.font);
    this.partialRenderFinished.trigger(piece.result);
  }

  /** The whole drawing as one SVG file, in `color` (its staff lines in
   * `lines`); null before one is drawn. */
  svgDocument(color: string, lines: string): string | null {
    if (!this.drawn || !this.loaded) return null;
    const { drawing, systems } = this.drawn;
    const { font } = this.loaded;
    const pieces = systems.map(({ area }, index) =>
      drawing.systemSvg(index, font).replace("<svg ", `<svg x="${area.x}" y="${area.y}" `));
    return [
      `<svg xmlns="http://www.w3.org/2000/svg" width="${drawing.width}" height="${drawing.height}" color="${color}">`,
      `<style>.staff-lines line { stroke: ${lines}; }</style>`,
      drawing.glyphsSvg(font),
      ...pieces,
      "</svg>",
    ].join("\n");
  }

  /** Stop drawing and give the memory back. Usable again after. */
  destroy(): void {
    this.turn += 1;
    this.pieces.clear();
    this.drawn?.drawing.free();
    this.drawn = null;
    this.file?.score.free();
    this.file = null;
    this.boundsLookup = null;
    this.deps.showGlyphs("");
  }

  private loaded: LoadedRenderer | null = null;

  private async draw(resize: boolean): Promise<void> {
    const turn = ++this.turn;
    // alphaTab does the same without a width (a hidden page): shown later,
    // it asks again.
    if (this.width <= 0 || !this.settings) return;
    this.preRender.trigger(resize);
    this.boundsLookup = null;
    try {
      const { score, settings } = this;
      const source = this.deps.source();
      if (!score || !source || this.tracks.length === 0) {
        this.lostNotes = 0;
        this.finish(0, 0);
        return;
      }
      const loaded = await (this.deps.load ?? loadRenderer)();
      if (turn !== this.turn) return;
      this.loaded = loaded;
      if (this.file?.key !== source.key) {
        const bytes = await source.bytes();
        if (turn !== this.turn) return;
        const read = new loaded.wasm.Score(bytes);
        this.file?.score.free();
        this.file = { key: source.key, score: read };
      }
      const drawn = this.layOut(loaded, this.file, drawChoices(settings, this.tracks, this.width), this.deps.chords?.(score), this.deps.fingering?.() ?? null, this.deps.scales?.() ?? null, this.deps.repeats?.() ?? false);
      this.show(score, drawn, resize);
    } catch (error) {
      if (turn !== this.turn) return;
      this.deps.failed(error);
    }
  }

  /** The drawing for `choices`: the last one when nothing changed. */
  private layOut(
    loaded: LoadedRenderer,
    file: { key: string; score: Score },
    choices: DrawChoices,
    chords: ShownChords | undefined,
    fingering: ShownFingering | null,
    scales: ShownScales | null,
    repeats: boolean,
  ): Drawn {
    const key = JSON.stringify([file.key, choices, chords, fingering, scales, repeats]);
    if (this.drawn?.key === key) return this.drawn;
    const settings = new loaded.wasm.RenderSettings();
    try {
      settings.setLayout("continuous");
      settings.setTracks(new Uint32Array(choices.tracks));
      settings.setStaves(choices.staves);
      settings.setDetectRepeats(repeats);
      settings.setScale(choices.space);
      settings.setWidth(choices.width ?? undefined);
      if (chords) {
        settings.setChords(chords.mode);
        if (chords.marks) settings.setChordMarks(JSON.stringify(chords.marks));
      }
      if (fingering) settings.setFingering(fingering.colors, JSON.stringify(fingering.marks));
      if (scales) settings.setScales(scales.diagrams, scales.outside ?? undefined, JSON.stringify(scales.marks));
      const drawing = file.score.draw(loaded.font, settings);
      const systems = JSON.parse(drawing.places(loaded.font)) as SystemPlace[];
      this.drawn?.drawing.free();
      this.drawn = { key, drawing, systems, space: choices.space };
      this.deps.showGlyphs(drawing.glyphsSvg(loaded.font));
      return this.drawn;
    } finally {
      settings.free();
    }
  }

  private show(score: alphaTab.model.Score, drawn: Drawn, resize: boolean): void {
    this.pieces.clear();
    drawn.systems.forEach((system, index) => {
      const result = new alphaTab.rendering.RenderFinishedEventArgs();
      result.id = `score-${nextResult++}`;
      result.reuseViewport = resize;
      result.x = system.area.x;
      result.y = system.area.y;
      result.width = system.area.w;
      result.height = system.area.h;
      result.totalWidth = drawn.drawing.width;
      result.totalHeight = drawn.drawing.height;
      result.firstMasterBarIndex = system.bars[0]?.index ?? -1;
      result.lastMasterBarIndex = system.bars[system.bars.length - 1]?.index ?? -1;
      this.pieces.set(result.id, { index, result });
      this.partialLayoutFinished.trigger(result);
    });
    const { lookup, lostNotes } = buildBounds(score, drawn.systems, drawn.drawing.height, drawn.space);
    this.boundsLookup = lookup;
    this.lostNotes = lostNotes;
    this.finish(drawn.drawing.width, drawn.drawing.height);
  }

  private finish(totalWidth: number, totalHeight: number): void {
    const result = new alphaTab.rendering.RenderFinishedEventArgs();
    result.totalWidth = totalWidth;
    result.totalHeight = totalHeight;
    this.renderFinished.trigger(result);
    this.postRenderFinished.trigger();
  }
}
