// Export the selected bars as an image (Roadmap-web 20.1): the pure parts —
// the dialog's options, the title line, the file name, the crop box, the
// music font's CSS, and the SVG put together from alphaTab's pieces. The
// rendering itself is in imageRender.ts.

import type { BarRange } from "./practice";

export const PREF_IMAGE_EXPORT = "selectionImage";

export type ImageFormat = "png" | "svg";
/** The score's theme, or black on white as printed. */
export type ImageColors = "theme" | "print";
export type ImageScale = 1 | 2 | 3;

export interface ImageOptions {
  format: ImageFormat;
  /** PNG only: pixels per SVG unit. */
  scale: ImageScale;
  colors: ImageColors;
  /** No page color behind the notation. */
  transparent: boolean;
  /** "Song — Artist · bars 5–8" above the bars. */
  title: boolean;
}

export const DEFAULT_IMAGE_OPTIONS: ImageOptions = {
  format: "png",
  scale: 2,
  colors: "theme",
  transparent: false,
  title: true,
};

/** The saved options; each missing or unknown field takes its default. */
export function parseImageOptions(text: string | null): ImageOptions {
  let saved: Record<string, unknown> = {};
  try {
    const parsed: unknown = text === null ? null : JSON.parse(text);
    if (parsed !== null && typeof parsed === "object" && !Array.isArray(parsed)) saved = parsed as Record<string, unknown>;
  } catch {
    // Unreadable: the defaults.
  }
  const defaults = DEFAULT_IMAGE_OPTIONS;
  return {
    format: saved.format === "svg" || saved.format === "png" ? saved.format : defaults.format,
    scale: saved.scale === 1 || saved.scale === 2 || saved.scale === 3 ? saved.scale : defaults.scale,
    colors: saved.colors === "theme" || saved.colors === "print" ? saved.colors : defaults.colors,
    transparent: typeof saved.transparent === "boolean" ? saved.transparent : defaults.transparent,
    title: typeof saved.title === "boolean" ? saved.title : defaults.title,
  };
}

/** "bars 5–8" or "bar 3" (1-based, from 0-based `bars`). */
function barsText(bars: BarRange): string {
  return bars.firstBar === bars.lastBar ? `bar ${bars.firstBar + 1}` : `bars ${bars.firstBar + 1}–${bars.lastBar + 1}`;
}

/** "Song — Artist · bars 5–8"; the parts that are blank are left out. */
export function imageTitle(title: string, artist: string, bars: BarRange): string {
  const song = [title.trim(), artist.trim()].filter((part) => part !== "").join(" — ");
  return song === "" ? barsText(bars) : `${song} · ${barsText(bars)}`;
}

/** "Song - bars 5-8.png": characters a file system may refuse replaced. */
export function imageFileName(title: string, bars: BarRange, format: ImageFormat): string {
  const stem = title.replace(/[\\/:*?"<>|\u0000-\u001f]/g, "_").replace(/\s+/g, " ").trim() || "score";
  const where = bars.firstBar === bars.lastBar ? `bar ${bars.firstBar + 1}` : `bars ${bars.firstBar + 1}-${bars.lastBar + 1}`;
  return `${stem} - ${where}.${format}`;
}

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** The smallest box around `boxes`, grown by `pad` on each side (never
 * past 0, 0); `null` without any box. */
export function contentBox(boxes: readonly Box[], pad: number): Box | null {
  if (boxes.length === 0) return null;
  const left = Math.max(0, Math.min(...boxes.map((box) => box.x)) - pad);
  const top = Math.max(0, Math.min(...boxes.map((box) => box.y)) - pad);
  const right = Math.max(...boxes.map((box) => box.x + box.w)) + pad;
  const bottom = Math.max(...boxes.map((box) => box.y + box.h)) + pad;
  return { x: left, y: top, w: right - left, h: bottom - top };
}

/** The PNG's size at `scale`, or `null` when a browser can't make a canvas
 * that big (16384 px a side, 16384² in all). */
export function pngSize(width: number, height: number, scale: number): { width: number; height: number } | null {
  const pixelsWide = Math.ceil(width * scale);
  const pixelsHigh = Math.ceil(height * scale);
  const limit = 16384;
  if (pixelsWide > limit || pixelsHigh > limit || pixelsWide * pixelsHigh > limit * limit) return null;
  return { width: pixelsWide, height: pixelsHigh };
}

/** alphaTab's style for its music glyphs (its `@font-face` and the
 * `.at-surface.at .at` rule), made to stand alone in an SVG file: the font
 * as the data URL `fontUrl`, the rule for any `.at`. */
export function standaloneFontCss(alphaTabCss: string, fontUrl: string): string {
  return alphaTabCss
    .replace(/src:[^;]*;/, `src: url("${fontUrl}") format('woff2');`)
    .replace(/\.at-surface\.at\d* \.at\b/g, ".at")
    .replace(/\s+/g, " ")
    .trim();
}

export function escapeXml(text: string): string {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

/** One of alphaTab's pieces: a serialized `<svg>` and where it sits. */
export interface SvgPart {
  x: number;
  y: number;
  svg: string;
}

export interface ComposeInput {
  parts: readonly SvgPart[];
  /** What of the render to keep. */
  box: Box;
  /** The page color; `null` for none (transparent). */
  background: string | null;
  /** Put in a `<style>` (the music font). */
  css: string;
  title: { text: string; color: string } | null;
}

const TITLE_SIZE = 15;
const TITLE_HEIGHT = 26;

/** One SVG document of `parts` cut to `box`, the title line above. Ids
 * are given a prefix per part so pieces can't clash. */
export function composeSvg(input: ComposeInput): { svg: string; width: number; height: number } {
  const titleHeight = input.title ? TITLE_HEIGHT : 0;
  const width = Math.ceil(input.box.w);
  const height = Math.ceil(input.box.h + titleHeight);
  let out = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">`;
  if (input.css !== "") out += `<style>${input.css}</style>`;
  if (input.background !== null) out += `<rect width="100%" height="100%" fill="${escapeXml(input.background)}"/>`;
  if (input.title) {
    out += `<text x="${TITLE_SIZE}" y="${TITLE_SIZE + 4}" fill="${escapeXml(input.title.color)}"`
      + ` font-family="Georgia, 'Times New Roman', serif" font-size="${TITLE_SIZE}">${escapeXml(input.title.text)}</text>`;
  }
  out += `<g transform="translate(${-input.box.x},${titleHeight - input.box.y})">`;
  input.parts.forEach((part, index) => {
    const prefix = `p${index}_`;
    const inner = part.svg
      .replace(/\bid="([^"]+)"/g, `id="${prefix}$1"`)
      .replace(/url\(#([^)]+)\)/g, `url(#${prefix}$1)`)
      .replace(/href="#([^"]+)"/g, `href="#${prefix}$1"`);
    out += `<g transform="translate(${part.x},${part.y})">${inner}</g>`;
  });
  out += `</g></svg>`;
  return { svg: out, width, height };
}
