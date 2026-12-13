// Export the selected bars as an image (Roadmap-web 20.1): the browser
// parts. A second alphaTab renders only those bars of the loaded model
// (transposition, chord rewrites and the other view-only changes included),
// out of sight, at the score view's width; its pieces become one SVG with
// the music font inside, then a PNG when asked. The pure parts are in
// imageExport.ts.

import * as alphaTab from "@coderline/alphatab";
import { type Box, type SvgPart, composeSvg, contentBox, pngSize, standaloneFontCss } from "./imageExport";
import type { BarRange } from "./practice";
import type { ScoreColors } from "./theme";

/** Score elements a snippet leaves out: the title block, the tuning, the
 * chord diagram list. */
const LEFT_OUT = [
  alphaTab.NotationElement.ScoreTitle,
  alphaTab.NotationElement.ScoreSubTitle,
  alphaTab.NotationElement.ScoreArtist,
  alphaTab.NotationElement.ScoreAlbum,
  alphaTab.NotationElement.ScoreWords,
  alphaTab.NotationElement.ScoreMusic,
  alphaTab.NotationElement.ScoreWordsAndMusic,
  alphaTab.NotationElement.ScoreCopyright,
  alphaTab.NotationElement.GuitarTuning,
  alphaTab.NotationElement.ChordDiagrams,
];

const RENDER_TIMEOUT_MS = 30_000;
/** Room kept around the bars. */
const PAD = 10;

export interface RenderRequest {
  api: alphaTab.AlphaTabApi;
  bars: BarRange;
  /** The score view's width: page layout wraps there. */
  width: number;
  /** The notation's colors. */
  colors: ScoreColors;
  background: string | null;
  title: { text: string; color: string } | null;
}

export interface RenderedImage {
  svg: string;
  width: number;
  height: number;
}

/** Render `bars` of the shown tracks and put them in one SVG document. */
export async function renderBarsSvg(request: RenderRequest): Promise<RenderedImage> {
  const { api, bars } = request;
  if (!api.score) throw new Error("No score loaded");
  const host = document.createElement("div");
  host.style.cssText = `position: fixed; left: 0; top: 0; width: ${Math.max(200, Math.round(request.width))}px;`
    + " visibility: hidden; pointer-events: none; z-index: -1;";
  document.body.append(host);
  let view: alphaTab.AlphaTabApi | null = null;
  try {
    // A copy of the view's settings, as alphaTab's own print does.
    const settings = alphaTab.model.JsonConverter.jsObjectToSettings(alphaTab.model.JsonConverter.settingsToJsObject(api.settings));
    settings.core.enableLazyLoading = false;
    settings.core.includeNoteBounds = false;
    settings.core.file = null;
    settings.core.tracks = null;
    settings.player.playerMode = alphaTab.PlayerMode.Disabled;
    settings.player.enableCursor = false;
    settings.player.enableElementHighlighting = false;
    settings.player.enableSeekToClick = false;
    settings.player.enablePlaybackRangeSelection = false;
    settings.player.soundFont = null;
    settings.display.startBar = bars.firstBar + 1;
    settings.display.barCount = bars.lastBar - bars.firstBar + 1;
    settings.fillFromJson({ display: { resources: { ...request.colors } } });
    for (const element of LEFT_OUT) settings.notation.elements.set(element, false);

    const rendering = new alphaTab.AlphaTabApi(host, settings);
    view = rendering;
    await new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("The render took too long")), RENDER_TIMEOUT_MS);
      rendering.postRenderFinished.on(() => {
        clearTimeout(timer);
        resolve();
      });
      rendering.error.on((error) => {
        clearTimeout(timer);
        reject(error instanceof Error ? error : new Error(String(error)));
      });
      rendering.renderTracks(api.tracks);
    });

    const parts = svgParts(host);
    if (parts.length === 0) throw new Error("Nothing was drawn");
    const box = cropBox(rendering, host);
    const css = standaloneFontCss(alphaTabFontCss(), await musicFontDataUrl(api));
    return composeSvg({ parts, box, background: request.background, css, title: request.title });
  } finally {
    view?.destroy();
    host.remove();
  }
}

/** alphaTab's pieces: each absolutely placed `<div>` of its surface holds
 * one `<svg>`. */
function svgParts(host: HTMLElement): SvgPart[] {
  const serializer = new XMLSerializer();
  const parts: SvgPart[] = [];
  for (const piece of host.querySelectorAll<HTMLElement>(".at-surface > div")) {
    const svg = piece.querySelector("svg");
    if (!svg) continue;
    parts.push({ x: parseFloat(piece.style.left) || 0, y: parseFloat(piece.style.top) || 0, svg: serializer.serializeToString(svg) });
  }
  return parts;
}

/** The systems drawn, each from its start to its last barline. The
 * "♪ alphaTab.net" attribution must stay in the image (alphaTab's terms:
 * never cropped out): alphaTab draws it above a system's top staff, ending
 * at the barline of one of its bars, so it lies inside these boxes. Without
 * bounds, the whole surface is kept. */
function cropBox(view: alphaTab.AlphaTabApi, host: HTMLElement): Box {
  const boxes: Box[] = [];
  // A system's bounds span the layout's width even when its bars stop
  // short (the last system isn't stretched): it ends with its last bar.
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  for (const system of ((view.renderer as any).boundsLookup?.staffSystems ?? []) as any[]) {
    const bounds = system.realBounds;
    if (!bounds) continue;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const ends = ((system.bars ?? []) as any[])
      .map((bar) => bar.realBounds)
      .filter((barBounds) => !!barBounds)
      .map((barBounds) => barBounds.x + barBounds.w);
    const right = ends.length > 0 ? Math.max(...ends) : bounds.x + bounds.w;
    boxes.push({ x: bounds.x, y: bounds.y, w: right - bounds.x, h: bounds.h });
  }
  const box = contentBox(boxes, PAD);
  if (box) return box;
  const surface = host.querySelector<HTMLElement>(".at-surface");
  return { x: 0, y: 0, w: surface?.offsetWidth || 1, h: surface?.offsetHeight || 1 };
}

/** The style alphaTab put in the page for its music font. */
function alphaTabFontCss(): string {
  for (const style of document.querySelectorAll("style")) {
    const text = style.textContent ?? "";
    if (text.includes("@font-face") && /\.at-surface\.at\d* \.at\b/.test(text)) return text;
  }
  throw new Error("alphaTab's music font style is missing");
}

let fontDataUrl: Promise<string> | null = null;

/** The music font (Bravura woff2) as a data URL, fetched once. */
function musicFontDataUrl(api: alphaTab.AlphaTabApi): Promise<string> {
  if (!fontDataUrl) {
    const sources = api.settings.core.smuflFontSources;
    const url = sources?.get(alphaTab.FontFileFormat.Woff2) ?? `${api.settings.core.fontDirectory ?? ""}Bravura.woff2`;
    fontDataUrl = fetch(url)
      .then((res) => {
        if (!res.ok) throw new Error(`Music font: HTTP ${res.status}`);
        return res.blob();
      })
      .then((blob) => new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result).replace(/^data:[^;,]*/, "data:font/woff2"));
        reader.onerror = () => reject(reader.error ?? new Error("Music font unreadable"));
        reader.readAsDataURL(blob);
      }));
    fontDataUrl.catch(() => {
      fontDataUrl = null;
    });
  }
  return fontDataUrl;
}

/** `image` drawn at `scale` into a PNG. */
export async function svgToPng(image: RenderedImage, scale: number): Promise<Blob> {
  const size = pngSize(image.width, image.height, scale);
  if (!size) throw new Error("Too big for a PNG at this scale: pick a smaller scale or fewer bars");
  const url = URL.createObjectURL(new Blob([image.svg], { type: "image/svg+xml" }));
  try {
    const picture = new Image(image.width, image.height);
    picture.src = url;
    await picture.decode();
    const canvas = document.createElement("canvas");
    canvas.width = size.width;
    canvas.height = size.height;
    const context = canvas.getContext("2d");
    if (!context) throw new Error("No canvas");
    context.drawImage(picture, 0, 0, size.width, size.height);
    return await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("PNG encoding failed"))), "image/png");
    });
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** Whether this page may put an image on the clipboard: a secure context
 * (HTTPS, localhost, the desktop app) with the async clipboard. */
export function canCopyImage(): boolean {
  return window.isSecureContext && typeof ClipboardItem !== "undefined" && typeof navigator.clipboard?.write === "function";
}

/** Put the PNG `png` will give on the clipboard. Called within the click:
 * the clipboard takes the promise, so the render may finish later. */
export function copyPng(png: Promise<Blob>): Promise<void> {
  return navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
}
