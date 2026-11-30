// Game mode drawing: notes travel toward a fretboard (in perspective) or fall
// onto a piano keyboard, reaching it when they sound.
//
// Canvas 2D only, no DOM lookups: `main.ts` owns the canvas and the clock and
// calls `drawGame` once per animation frame.

import {
  type Highway,
  type HighwayBar,
  type HighwayChord,
  type HighwayNote,
  type NoteColoring,
  type Vanishing,
  STRING_COLORS,
  depthOf,
  markersBetween,
  noteColor,
  notesBetween,
  project,
  soundingAt,
} from "./highway";
import {
  type InstrumentRange,
  type InstrumentTrack,
  INLAY_FRETS,
  fretCount,
  pianoKeys,
  pianoRange,
  pitchClassName,
  pitchName,
  whiteKeyCount,
} from "./instrument";

export interface GameScene {
  /** CSS pixels. */
  width: number;
  height: number;
  view: "strings" | "piano";
  track: InstrumentTrack;
  range: InstrumentRange;
  highway: Highway;
  nowMs: number;
  lookaheadMs: number;
  coloring: NoteColoring;
  /** The finger color of a note, when the fingering analysis has one. */
  fingerColorOf: (note: HighwayNote) => string | undefined;
}

const BACKGROUND = "#141414";
const TEXT = "#d4d4d4";
const MUTED = "#7a7a7a";
/** Notes shorter than this get no sustain tail. */
export const TAIL_MIN_MS = 200;
/** A note just reached flashes for this long. */
export const HIT_FLASH_MS = 160;
/** Notes stay visible this long after they ended, sinking into the neck. */
const PAST_MS = 60;

export function drawGame(ctx: CanvasRenderingContext2D, scene: GameScene): void {
  ctx.fillStyle = BACKGROUND;
  ctx.fillRect(0, 0, scene.width, scene.height);
  if (scene.view === "strings") drawStrings(ctx, scene);
  else drawPiano(ctx, scene);
  if (scene.highway.notes.length === 0) drawCentredText(ctx, scene, "No notes on this track");
}

/** A message in the middle of the highway (no notes, drums, …). */
export function drawCentredText(ctx: CanvasRenderingContext2D, scene: { width: number; height: number }, text: string): void {
  ctx.fillStyle = MUTED;
  ctx.font = "14px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(text, scene.width / 2, scene.height * 0.35);
}

function colorOf(scene: GameScene, note: HighwayNote): string {
  return noteColor(note, scene.coloring, () => scene.fingerColorOf(note));
}

function roundedRect(ctx: CanvasRenderingContext2D, left: number, top: number, width: number, height: number, radius: number): void {
  const corner = Math.max(0, Math.min(radius, width / 2, height / 2));
  ctx.beginPath();
  ctx.moveTo(left + corner, top);
  ctx.arcTo(left + width, top, left + width, top + height, corner);
  ctx.arcTo(left + width, top + height, left, top + height, corner);
  ctx.arcTo(left, top + height, left, top, corner);
  ctx.arcTo(left, top, left + width, top, corner);
  ctx.closePath();
}

function polygon(ctx: CanvasRenderingContext2D, points: { x: number; y: number }[]): void {
  ctx.beginPath();
  points.forEach((point, index) => (index === 0 ? ctx.moveTo(point.x, point.y) : ctx.lineTo(point.x, point.y)));
  ctx.closePath();
}

// ── Strings: a perspective highway onto the neck ─────────────────────────────

export interface NeckGeometry {
  strings: number;
  frets: number;
  /** Left edge of the open-string column. */
  openLeft: number;
  /** X of the nut. */
  nut: number;
  fretWidth: number;
  /** Neck top and bottom (the bottom is also the highway floor). */
  top: number;
  bottom: number;
  stringGap: number;
  vanishing: Vanishing;
}

export function neckGeometry(width: number, height: number, strings: number, frets: number): NeckGeometry {
  const openWidth = Math.min(64, Math.max(36, width * 0.05));
  const right = 16;
  const neckHeight = Math.min(height * 0.42, Math.max(100, strings * 34));
  const bottom = height - 26;
  const top = bottom - neckHeight;
  return {
    strings,
    frets,
    openLeft: 0,
    nut: openWidth,
    fretWidth: (width - openWidth - right) / Math.max(1, frets),
    top,
    bottom,
    stringGap: neckHeight / Math.max(1, strings),
    vanishing: { x: width / 2, y: Math.max(16, height * 0.04) },
  };
}

/** Y of a string on the neck, 1 = lowest (at the bottom, as in tab). */
export function stringRowY(neck: NeckGeometry, string: number): number {
  return neck.top + neck.stringGap / 2 + (neck.strings - string) * neck.stringGap;
}

/** X of fret wire `fret` (0 = the nut). */
export function wireX(neck: NeckGeometry, fret: number): number {
  return neck.nut + fret * neck.fretWidth;
}

/** X where a note on `fret` sits: mid-space, or the open column for 0. */
export function laneX(neck: NeckGeometry, fret: number): number {
  return fret === 0 ? (neck.openLeft + neck.nut) / 2 : neck.nut + (fret - 0.5) * neck.fretWidth;
}

function drawStrings(ctx: CanvasRenderingContext2D, scene: GameScene): void {
  const { track, highway, nowMs, lookaheadMs } = scene;
  const strings = Math.max(1, track.tuning.length);
  const neck = neckGeometry(scene.width, scene.height, strings, fretCount(scene.range, track));
  drawLanes(ctx, neck);
  for (const bar of markersBetween(highway.bars, nowMs, nowMs + lookaheadMs)) drawBarLine(ctx, scene, neck, bar);
  for (const chord of markersBetween(highway.chords, nowMs, nowMs + lookaheadMs)) drawChord(ctx, scene, neck, chord);

  const coming = notesBetween(highway, nowMs - PAST_MS, nowMs + lookaheadMs)
    .filter((note) => note.string >= 1 && note.string <= strings && note.fret <= neck.frets);
  // Far ones first so near ones draw on top.
  const farFirst = [...coming].sort((left, right) => right.start - left.start);
  for (const note of farFirst) drawTail(ctx, scene, neck, note);
  for (const note of farFirst) if (note.start >= nowMs) drawGem(ctx, scene, neck, note);

  drawNeck(ctx, scene, neck);
  for (const note of soundingAt(highway, nowMs)) {
    if (note.string >= 1 && note.string <= strings && note.fret <= neck.frets) drawHit(ctx, scene, neck, note);
  }
}

/** The highway floor: one lane per fret, inlay frets lighter. */
function drawLanes(ctx: CanvasRenderingContext2D, neck: NeckGeometry): void {
  const { vanishing, bottom } = neck;
  for (let fret = 0; fret <= neck.frets; fret++) {
    const left = fret === 0 ? neck.openLeft : wireX(neck, fret - 1);
    const right = wireX(neck, fret);
    polygon(ctx, [
      project(vanishing, left, bottom, 0),
      project(vanishing, right, bottom, 0),
      project(vanishing, right, bottom, 1),
      project(vanishing, left, bottom, 1),
    ]);
    ctx.fillStyle = fret === 0 ? "#1d1d24" : INLAY_FRETS.includes(fret) ? "#26262c" : fret % 2 === 0 ? "#1c1c1f" : "#19191b";
    ctx.fill();
  }
  ctx.strokeStyle = "#2c2c30";
  ctx.lineWidth = 1;
  for (let fret = 0; fret <= neck.frets; fret++) {
    const near = project(vanishing, wireX(neck, fret), bottom, 0);
    const far = project(vanishing, wireX(neck, fret), bottom, 1);
    ctx.beginPath();
    ctx.moveTo(near.x, near.y);
    ctx.lineTo(far.x, far.y);
    ctx.stroke();
  }
}

function drawBarLine(ctx: CanvasRenderingContext2D, scene: GameScene, neck: NeckGeometry, bar: HighwayBar): void {
  const depth = depthOf(bar.ms, scene.nowMs, scene.lookaheadMs);
  const left = project(neck.vanishing, neck.openLeft, neck.bottom, depth);
  const right = project(neck.vanishing, wireX(neck, neck.frets), neck.bottom, depth);
  ctx.strokeStyle = `rgba(200, 200, 210, ${0.15 + 0.35 * left.scale})`;
  ctx.lineWidth = Math.max(1, 2 * left.scale);
  ctx.beginPath();
  ctx.moveTo(left.x, left.y);
  ctx.lineTo(right.x, right.y);
  ctx.stroke();
  const size = 8 + 6 * left.scale;
  ctx.fillStyle = MUTED;
  ctx.font = `${size}px system-ui, sans-serif`;
  ctx.textAlign = "right";
  ctx.textBaseline = "middle";
  ctx.fillText(String(bar.number), left.x - 4, left.y);
}

function drawChord(ctx: CanvasRenderingContext2D, scene: GameScene, neck: NeckGeometry, chord: HighwayChord): void {
  const depth = depthOf(chord.ms, scene.nowMs, scene.lookaheadMs);
  const anchor = project(neck.vanishing, neck.nut, neck.top - 10, depth);
  ctx.fillStyle = TEXT;
  ctx.font = `600 ${Math.round(10 + 8 * anchor.scale)}px system-ui, sans-serif`;
  ctx.textAlign = "left";
  ctx.textBaseline = "bottom";
  ctx.fillText(chord.name, anchor.x, anchor.y);
}

function drawTail(ctx: CanvasRenderingContext2D, scene: GameScene, neck: NeckGeometry, note: HighwayNote): void {
  if (note.dead || note.end - note.start < TAIL_MIN_MS) return;
  const near = Math.max(0, depthOf(note.start, scene.nowMs, scene.lookaheadMs));
  const far = Math.min(1, depthOf(note.end, scene.nowMs, scene.lookaheadMs));
  if (far <= near) return;
  const centre = laneX(neck, note.fret);
  const row = stringRowY(neck, note.string);
  const half = Math.min(neck.fretWidth, 40) * 0.16;
  polygon(ctx, [
    project(neck.vanishing, centre - half, row, near),
    project(neck.vanishing, centre + half, row, near),
    project(neck.vanishing, centre + half, row, far),
    project(neck.vanishing, centre - half, row, far),
  ]);
  ctx.globalAlpha = 0.45;
  ctx.fillStyle = colorOf(scene, note);
  ctx.fill();
  ctx.globalAlpha = 1;
}

function gemSize(neck: NeckGeometry): { width: number; height: number } {
  return { width: Math.min(neck.fretWidth * 0.66, 46), height: neck.stringGap * 0.74 };
}

function drawGem(ctx: CanvasRenderingContext2D, scene: GameScene, neck: NeckGeometry, note: HighwayNote): void {
  const depth = depthOf(note.start, scene.nowMs, scene.lookaheadMs);
  if (depth > 1) return;
  const centre = laneX(neck, note.fret);
  const row = stringRowY(neck, note.string);
  const point = project(neck.vanishing, centre, row, depth);
  const floor = project(neck.vanishing, centre, neck.bottom, depth);
  const size = gemSize(neck);
  const width = size.width * point.scale;
  const height = size.height * point.scale;
  const color = colorOf(scene, note);

  // A stem down to the floor shows how high (which string) the gem flies.
  ctx.strokeStyle = color;
  ctx.globalAlpha = 0.35;
  ctx.lineWidth = Math.max(1, 2 * point.scale);
  ctx.beginPath();
  ctx.moveTo(point.x, point.y + height / 2);
  ctx.lineTo(floor.x, floor.y);
  ctx.stroke();
  ctx.globalAlpha = 1;

  roundedRect(ctx, point.x - width / 2, point.y - height / 2, width, height, height * 0.35);
  ctx.fillStyle = color;
  ctx.fill();
  ctx.strokeStyle = "rgba(0, 0, 0, 0.55)";
  ctx.lineWidth = 1;
  ctx.stroke();
  const fontSize = height * 0.68;
  if (fontSize >= 6) {
    ctx.fillStyle = "#111";
    ctx.font = `700 ${fontSize}px system-ui, sans-serif`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(note.dead ? "×" : String(note.fret), point.x, point.y + fontSize * 0.05);
  }
}

function drawNeck(ctx: CanvasRenderingContext2D, scene: GameScene, neck: NeckGeometry): void {
  const { track } = scene;
  const right = wireX(neck, neck.frets);
  const middle = (neck.top + neck.bottom) / 2;
  ctx.fillStyle = "rgba(48, 38, 28, 0.62)";
  ctx.fillRect(neck.nut, neck.top, right - neck.nut, neck.bottom - neck.top);

  ctx.fillStyle = "rgba(230, 225, 210, 0.22)";
  for (const fret of INLAY_FRETS) {
    if (fret > neck.frets) continue;
    const centre = laneX(neck, fret);
    const offsets = fret % 12 === 0 && neck.strings > 2 ? [-neck.stringGap, neck.stringGap] : [0];
    for (const offset of offsets) {
      ctx.beginPath();
      ctx.arc(centre, middle + offset, Math.min(6, neck.stringGap * 0.22), 0, Math.PI * 2);
      ctx.fill();
    }
  }

  ctx.strokeStyle = "#8a8a8a";
  ctx.lineWidth = 2;
  ctx.fillStyle = MUTED;
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "top";
  for (let fret = 1; fret <= neck.frets; fret++) {
    const posX = wireX(neck, fret);
    ctx.beginPath();
    ctx.moveTo(posX, neck.top);
    ctx.lineTo(posX, neck.bottom);
    ctx.stroke();
    if (fret === 1 || INLAY_FRETS.includes(fret)) ctx.fillText(String(fret), laneX(neck, fret), neck.bottom + 6);
  }

  ctx.strokeStyle = "#e6e0d0";
  ctx.lineWidth = 5;
  ctx.beginPath();
  ctx.moveTo(neck.nut, neck.top);
  ctx.lineTo(neck.nut, neck.bottom);
  ctx.stroke();

  if (track.capo > 0 && track.capo <= neck.frets) {
    ctx.fillStyle = "rgba(160, 125, 60, 0.9)";
    const capoX = wireX(neck, track.capo) - Math.min(12, neck.fretWidth / 3);
    roundedRect(ctx, capoX, neck.top - 6, 7, neck.bottom - neck.top + 12, 3);
    ctx.fill();
  }

  ctx.font = "12px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  for (let string = 1; string <= neck.strings; string++) {
    const row = stringRowY(neck, string);
    ctx.strokeStyle = scene.coloring === "string" ? STRING_COLORS[(string - 1) % STRING_COLORS.length] : "#c9c2b2";
    ctx.lineWidth = 1 + (string - 1) * (1.6 / Math.max(1, neck.strings - 1));
    ctx.beginPath();
    ctx.moveTo(neck.nut, row);
    ctx.lineTo(right, row);
    ctx.stroke();
    const tuning = track.tuning[string - 1];
    if (tuning !== undefined) {
      ctx.fillStyle = MUTED;
      ctx.fillText(pitchClassName(tuning), (neck.openLeft + neck.nut) / 2 - 8, row);
    }
  }
}

/** A sounding note on the neck, with a flash when it just started. */
function drawHit(ctx: CanvasRenderingContext2D, scene: GameScene, neck: NeckGeometry, note: HighwayNote): void {
  const centre = note.fret === 0 ? (neck.openLeft + neck.nut) / 2 + 8 : laneX(neck, note.fret);
  const row = stringRowY(neck, note.string);
  const radius = Math.min(neck.stringGap * 0.45, neck.fretWidth * 0.4, 16);
  const color = colorOf(scene, note);
  const since = scene.nowMs - note.start;
  if (since < HIT_FLASH_MS) {
    const progress = since / HIT_FLASH_MS;
    ctx.strokeStyle = color;
    ctx.globalAlpha = 1 - progress;
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.arc(centre, row, radius * (1 + progress * 1.4), 0, Math.PI * 2);
    ctx.stroke();
    ctx.globalAlpha = 1;
  }
  ctx.beginPath();
  ctx.arc(centre, row, radius, 0, Math.PI * 2);
  ctx.fillStyle = color;
  ctx.fill();
  ctx.strokeStyle = "#111";
  ctx.lineWidth = 1.5;
  ctx.stroke();
  ctx.fillStyle = "#111";
  ctx.font = `700 ${Math.round(radius * 1.05)}px system-ui, sans-serif`;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(note.dead ? "×" : String(note.fret), centre, row + 1);
}

// ── Piano: notes falling onto the keys ───────────────────────────────────────

export interface KeyboardGeometry {
  low: number;
  high: number;
  keyWidth: number;
  /** Top of the keys: where falling notes land. */
  top: number;
  height: number;
}

export function keyboardGeometry(width: number, height: number, low: number, high: number): KeyboardGeometry {
  const keysHeight = Math.min(150, Math.max(70, height * 0.2));
  return {
    low,
    high,
    keyWidth: width / Math.max(1, whiteKeyCount(low, high)),
    top: height - keysHeight,
    height: keysHeight,
  };
}

/** Y of a time above the keys: the keys' top now, the canvas top at the far end. */
export function fallY(keyboard: KeyboardGeometry, depth: number): number {
  return keyboard.top * (1 - depth);
}

function drawPiano(ctx: CanvasRenderingContext2D, scene: GameScene): void {
  const { highway, nowMs, lookaheadMs } = scene;
  const [low, high] = pianoRange(scene.range, scene.track);
  const keyboard = keyboardGeometry(scene.width, scene.height, low, high);
  const keys = pianoKeys(low, high);
  const keyByPitch = new Map(keys.map((key) => [key.pitch, key]));
  const depth = (ms: number): number => depthOf(ms, nowMs, lookaheadMs);

  // Octave guides: a line left of every C and F.
  ctx.strokeStyle = "#232326";
  ctx.lineWidth = 1;
  for (const key of keys) {
    const pitchClass = key.pitch % 12;
    if (key.black || (pitchClass !== 0 && pitchClass !== 5)) continue;
    const posX = key.left * keyboard.keyWidth;
    ctx.beginPath();
    ctx.moveTo(posX, 0);
    ctx.lineTo(posX, keyboard.top);
    ctx.stroke();
  }

  ctx.font = "11px system-ui, sans-serif";
  ctx.textBaseline = "bottom";
  for (const bar of markersBetween(highway.bars, nowMs, nowMs + lookaheadMs)) {
    const posY = fallY(keyboard, depth(bar.ms));
    ctx.strokeStyle = "rgba(200, 200, 210, 0.3)";
    ctx.beginPath();
    ctx.moveTo(0, posY);
    ctx.lineTo(scene.width, posY);
    ctx.stroke();
    ctx.fillStyle = MUTED;
    ctx.textAlign = "right";
    ctx.fillText(String(bar.number), scene.width - 4, posY - 2);
  }
  ctx.font = "600 15px system-ui, sans-serif";
  for (const chord of markersBetween(highway.chords, nowMs, nowMs + lookaheadMs)) {
    ctx.fillStyle = TEXT;
    ctx.textAlign = "left";
    ctx.fillText(chord.name, 6, fallY(keyboard, depth(chord.ms)) - 2);
  }

  const lit = new Map<number, string>();
  for (const note of notesBetween(highway, nowMs - PAST_MS, nowMs + lookaheadMs)) {
    const key = keyByPitch.get(note.pitch);
    if (!key) continue;
    const color = colorOf(scene, note);
    if (note.start <= nowMs && note.end > nowMs && !note.dead) lit.set(note.pitch, color);
    const bottom = Math.min(keyboard.top, fallY(keyboard, depth(note.start)));
    const top = Math.max(0, fallY(keyboard, Math.min(1, depth(note.end))));
    const barHeight = Math.max(6, bottom - top);
    if (bottom <= 0 || note.end <= nowMs) continue;
    const left = key.left * keyboard.keyWidth + 1.5;
    const width = Math.max(2, key.width * keyboard.keyWidth - 3);
    roundedRect(ctx, left, bottom - barHeight, width, barHeight, Math.min(5, width / 3));
    ctx.fillStyle = color;
    ctx.fill();
    ctx.strokeStyle = "rgba(0, 0, 0, 0.5)";
    ctx.lineWidth = 1;
    ctx.stroke();
    if (width >= 16 && barHeight >= 14) {
      ctx.fillStyle = "#111";
      ctx.font = `700 ${Math.min(11, width * 0.42)}px system-ui, sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "bottom";
      ctx.fillText(note.dead ? "×" : pitchName(note.pitch), left + width / 2, bottom - 2);
    }
  }

  // The keys, lit when sounding.
  const blackHeight = keyboard.height * 0.62;
  for (const key of keys) {
    const left = key.left * keyboard.keyWidth;
    const width = key.width * keyboard.keyWidth;
    ctx.fillStyle = lit.get(key.pitch) ?? (key.black ? "#1e1e1e" : "#ece9e2");
    ctx.fillRect(left, keyboard.top, width, key.black ? blackHeight : keyboard.height);
    ctx.strokeStyle = key.black ? "#000" : "#555";
    ctx.lineWidth = 1;
    ctx.strokeRect(left, keyboard.top, width, key.black ? blackHeight : keyboard.height);
    if (!key.black && key.pitch % 12 === 0 && width >= 14) {
      ctx.fillStyle = "#666";
      ctx.font = "10px system-ui, sans-serif";
      ctx.textAlign = "center";
      ctx.textBaseline = "bottom";
      ctx.fillText(pitchName(key.pitch), left + width / 2, keyboard.top + keyboard.height - 4);
    }
  }
  ctx.fillStyle = "rgba(232, 196, 106, 0.6)";
  ctx.fillRect(0, keyboard.top - 2, scene.width, 2);
}
