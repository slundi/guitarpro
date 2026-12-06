// The track timeline in the bottom panel (Part 13.1): track names on the
// left (fixed while scrolling sideways), the header on top (fixed while
// scrolling down), the cells on a canvas (hundreds of bars × tracks stay
// cheap), the cursor and the loop range as overlays. Click a cell to go to
// its bar, drag across cells to loop them. Rules in timeline.ts.

import { formColor } from "./analysis";
import type { FormSection } from "./analysis";
import { element } from "./domKit";
import { t } from "./i18n";
import {
  type HeaderBar,
  type TimelineCell,
  type TimelineScore,
  barAt,
  cellLabel,
  cursorX,
  fitCellWidth,
  fittingItems,
  headerBars,
  sectionSpans,
  timelineCells,
} from "./timeline";
import { fileOrder, isFileOrder, moveTrack } from "./trackOrder";

export interface TimelineDeps {
  score(): TimelineScore | null;
  /** Indexes of the tracks shown in the score (the others are greyed). */
  shownTracks(): number[];
  /** The form analysis' sections, when it has run. */
  sections(): FormSection[];
  /** Track setup parts to flag (12.3): the shown setups' parts. */
  setupFlags(): Array<{ bar: number; name: string }>;
  jumpToBar(bar: number): void;
  /** Loop bars `first`–`last` (0-based). */
  loopBars(first: number, last: number): void;
  /** The loop range (0-based bars), if any. */
  loopRange(): { firstBar: number; lastBar: number } | null;
  /** The tracks in the order shown (13.2). */
  order(): number[];
  /** Show the tracks in `order` (`null`: the file's) and keep it. */
  setOrder(order: number[] | null): void;
}

export interface TimelineView {
  /** A new score: count its notes again. */
  scoreLoaded(): void;
  /** Shown tracks, sections, setups, theme or loop changed: draw again. */
  refresh(): void;
  /** The panel was shown (sizes are known only then). */
  shown(): void;
  /** The cursor at bar `bar` (1-based), `fraction` of the way through it. */
  showPosition(bar: number, fraction: number): void;
}

const NAME_WIDTH = 150;
const CELL_WIDTH = 22;
const MIN_CELL_WIDTH = 6;
const MAX_CANVAS_WIDTH = 30_000;
const ROW_HEIGHT = 18;
const SECTION_ROW = 16;
const BAR_ROW = 15;
const INFO_ROW = 15;
const HEADER_HEIGHT = SECTION_ROW + BAR_ROW + INFO_ROW;
const PREF_HEIGHT = "timelineHeight";
const MIN_HEIGHT = 90;

/** Opacity of each busy level's fill (0: an empty bar's dot). */
const LEVEL_ALPHA = [0, 0.28, 0.5, 0.74, 1];

function cssVar(name: string, fallback: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

/** A canvas sized `width` × `height` CSS pixels, sharp on dense screens. */
function sizeCanvas(canvas: HTMLCanvasElement, width: number, height: number): CanvasRenderingContext2D | null {
  const ratio = Math.max(1, Math.min(window.devicePixelRatio || 1, MAX_CANVAS_WIDTH / Math.max(width, 1)));
  canvas.width = Math.max(1, Math.round(width * ratio));
  canvas.height = Math.max(1, Math.round(height * ratio));
  canvas.style.width = `${width}px`;
  canvas.style.height = `${height}px`;
  const context = canvas.getContext("2d");
  context?.setTransform(ratio, 0, 0, ratio, 0, 0);
  return context;
}

function readHeight(): number | null {
  try {
    const value = Number(localStorage.getItem(PREF_HEIGHT));
    return Number.isFinite(value) && value >= MIN_HEIGHT ? value : null;
  } catch {
    return null;
  }
}

export function initTimelineView(deps: TimelineDeps): TimelineView {
  const panel = document.getElementById("timeline-panel")!;
  const scroller = document.getElementById("timeline-scroll")!;
  const grid = document.getElementById("timeline-grid")!;
  const names = document.getElementById("timeline-names")!;
  const headerCanvas = document.getElementById("timeline-header") as HTMLCanvasElement;
  const bodyCanvas = document.getElementById("timeline-body") as HTMLCanvasElement;
  const cursor = document.getElementById("timeline-cursor")!;
  const loop = document.getElementById("timeline-loop")!;
  const resizer = document.getElementById("timeline-resize")!;
  const resetOrder = document.getElementById("timeline-reset-order") as HTMLButtonElement;
  const dropLine = document.getElementById("timeline-drop")!;
  resetOrder.addEventListener("click", () => deps.setOrder(null));

  let cells: TimelineCell[][] = [];
  let header: HeaderBar[] = [];
  let trackNames: string[] = [];
  let cellWidth = CELL_WIDTH;
  let position = { bar: 0, fraction: 0 };
  /** A drag across cells: the bar it started on, and where it is now. */
  let drag: { from: number; to: number } | null = null;

  const savedHeight = readHeight();
  if (savedHeight) panel.style.height = `${savedHeight}px`;

  function recount(): void {
    const score = deps.score();
    if (!score) {
      cells = [];
      header = [];
      trackNames = [];
      return;
    }
    cells = timelineCells(score);
    header = headerBars(score);
    trackNames = score.tracks.map((track, index) => track.name.trim() || t("setups.track", { number: index + 1 }));
    cellWidth = fitCellWidth(header.length, CELL_WIDTH, MIN_CELL_WIDTH, MAX_CANVAS_WIDTH);
  }

  // ── Drawing ───────────────────────────────────────────────────────────────

  function drawHeader(width: number): void {
    const context = sizeCanvas(headerCanvas, width, HEADER_HEIGHT);
    if (!context) return;
    const text = cssVar("--text-dim", "#aaa");
    const muted = cssVar("--text-muted", "#888");
    const line = cssVar("--border-soft", "#333");
    context.clearRect(0, 0, width, HEADER_HEIGHT);
    context.font = "10px system-ui, sans-serif";
    context.textBaseline = "middle";

    // Sections (form analysis).
    for (const span of sectionSpans(deps.sections(), header.length)) {
      const x = span.first * cellWidth;
      const spanWidth = (span.last - span.first + 1) * cellWidth;
      context.fillStyle = formColor(span.label);
      context.globalAlpha = 0.35;
      context.fillRect(x + 0.5, 1, spanWidth - 1, SECTION_ROW - 2);
      context.globalAlpha = 1;
      context.fillStyle = text;
      const label = span.name ? `${span.label} · ${span.name}` : span.label;
      context.save();
      context.beginPath();
      context.rect(x, 0, spanWidth, SECTION_ROW);
      context.clip();
      context.fillText(label, x + 3, SECTION_ROW / 2);
      context.restore();
    }

    // Bar numbers, repeats and voltas.
    const every = cellWidth >= 18 ? 1 : cellWidth >= 10 ? 4 : 8;
    const barY = SECTION_ROW + BAR_ROW / 2;
    header.forEach((bar, index) => {
      const x = index * cellWidth;
      context.strokeStyle = line;
      context.beginPath();
      context.moveTo(x + 0.5, SECTION_ROW);
      context.lineTo(x + 0.5, SECTION_ROW + BAR_ROW);
      context.stroke();
      if (bar.endings.length > 0) {
        context.strokeStyle = muted;
        context.beginPath();
        context.moveTo(x + 1, SECTION_ROW + 2.5);
        context.lineTo(x + cellWidth - 1, SECTION_ROW + 2.5);
        context.stroke();
      }
      context.fillStyle = muted;
      if (index % every === 0 || bar.number === 1) context.fillText(String(bar.number), x + 3, barY);
      if (bar.repeatStart) {
        context.fillStyle = text;
        context.fillRect(x + 0.5, SECTION_ROW + 2, 2, BAR_ROW - 4);
      }
      if (bar.repeatEnd !== null) {
        context.fillStyle = text;
        context.fillRect(x + cellWidth - 2.5, SECTION_ROW + 2, 2, BAR_ROW - 4);
      }
    });

    // Markers, tempo and time signature changes, setup parts.
    const infoY = SECTION_ROW + BAR_ROW + INFO_ROW / 2;
    const items: Array<{ x: number; width: number; label: string; color: string }> = [];
    const add = (bar: number, label: string, color: string): void => {
      items.push({ x: bar * cellWidth + 2, width: context.measureText(label).width, label, color });
    };
    header.forEach((bar, index) => {
      if (bar.marker) add(index, `◆ ${bar.marker}`, text);
      if (bar.tempo !== null) add(index, `♩=${bar.tempo}`, muted);
      if (bar.timeSignature) add(index, bar.timeSignature, muted);
    });
    for (const flag of deps.setupFlags()) add(flag.bar, `▸ ${flag.name}`, cssVar("--accent", "#7bc"));
    for (const item of fittingItems(items, 6)) {
      context.fillStyle = item.color;
      context.fillText(item.label, item.x, infoY);
    }
    context.strokeStyle = line;
    context.beginPath();
    context.moveTo(0, HEADER_HEIGHT - 0.5);
    context.lineTo(width, HEADER_HEIGHT - 0.5);
    context.stroke();
  }

  function drawBody(width: number, height: number): void {
    const context = sizeCanvas(bodyCanvas, width, height);
    if (!context) return;
    const fill = cssVar("--accent", "#7bc");
    const dot = cssVar("--text-faint", "#777");
    const line = cssVar("--border-soft", "#333");
    const shown = new Set(deps.shownTracks());
    context.clearRect(0, 0, width, height);
    rowOrder().forEach((trackIndex, position) => {
      const row = cells[trackIndex] ?? [];
      const y = position * ROW_HEIGHT;
      const dim = shown.has(trackIndex) ? 1 : 0.35;
      row.forEach((cell, bar) => {
        const x = bar * cellWidth;
        if (cell.level === 0) {
          context.globalAlpha = 0.6 * dim;
          context.fillStyle = dot;
          context.fillRect(x + cellWidth / 2 - 1, y + ROW_HEIGHT / 2 - 1, 2, 2);
        } else {
          context.globalAlpha = LEVEL_ALPHA[cell.level] * dim;
          context.fillStyle = fill;
          context.fillRect(x + 1, y + 2, cellWidth - 2, ROW_HEIGHT - 4);
        }
      });
      context.globalAlpha = 1;
      context.strokeStyle = line;
      context.beginPath();
      context.moveTo(0, y + ROW_HEIGHT - 0.5);
      context.lineTo(width, y + ROW_HEIGHT - 0.5);
      context.stroke();
    });
    context.globalAlpha = 1;
  }

  /** The tracks in row order (the view's order; every track once). */
  function rowOrder(): number[] {
    const order = deps.order().filter((index) => index >= 0 && index < cells.length);
    return order.length === cells.length ? order : fileOrder(cells.length);
  }

  /** Move the row at `from` to just before position `before` (0…rows). */
  function moveRow(from: number, before: number): void {
    const target = before > from ? before - 1 : before;
    if (target === from) return;
    const moved = moveTrack(rowOrder(), from, target);
    deps.setOrder(isFileOrder(moved) ? null : moved);
  }

  function drawNames(): void {
    names.innerHTML = "";
    const shown = new Set(deps.shownTracks());
    rowOrder().forEach((index, position) => {
      const name = trackNames[index] ?? "";
      const row = element("div", "timeline-name");
      row.classList.toggle("hidden-track", !shown.has(index));
      const handle = element("button", "timeline-handle", "≡");
      handle.type = "button";
      handle.dataset.track = String(index);
      handle.title = t("timeline.handle");
      handle.setAttribute("aria-label", t("timeline.handleFor", { track: name }));
      handle.addEventListener("keydown", (event) => {
        const step = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : 0;
        if (step === 0) return;
        event.preventDefault();
        const to = position + step;
        if (to < 0 || to >= cells.length) return;
        moveRow(position, step > 0 ? to + 1 : to);
        // The rows were drawn again: keep the focus on the moved track.
        names.querySelector<HTMLButtonElement>(`.timeline-handle[data-track="${index}"]`)?.focus();
      });
      handle.addEventListener("pointerdown", (event) => startRowDrag(event, position));
      const label = element("span", "timeline-name-text", name);
      label.title = shown.has(index) ? name : `${name} — ${t("timeline.hiddenTrack")}`;
      row.append(handle, label);
      names.append(row);
    });
    resetOrder.hidden = isFileOrder(rowOrder());
  }

  /** Drag a row by its handle: a line shows where it goes. */
  function startRowDrag(event: PointerEvent, from: number): void {
    if (event.button !== 0) return;
    event.preventDefault();
    const top = names.getBoundingClientRect().top;
    let before = from;
    const place = (clientY: number): void => {
      before = Math.max(0, Math.min(cells.length, Math.round((clientY - top) / ROW_HEIGHT)));
      dropLine.hidden = false;
      dropLine.style.top = `${HEADER_HEIGHT + before * ROW_HEIGHT - 1}px`;
    };
    const move = (moved: PointerEvent): void => place(moved.clientY);
    const up = (): void => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      dropLine.hidden = true;
      moveRow(from, before);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }

  function placeOverlays(): void {
    const height = HEADER_HEIGHT + cells.length * ROW_HEIGHT;
    cursor.style.height = `${height}px`;
    cursor.style.left = `${NAME_WIDTH + cursorX(position.bar, position.fraction, cellWidth)}px`;
    cursor.hidden = header.length === 0;
    const range = drag ? { firstBar: Math.min(drag.from, drag.to), lastBar: Math.max(drag.from, drag.to) } : deps.loopRange();
    loop.hidden = range === null;
    if (range) {
      loop.style.left = `${NAME_WIDTH + range.firstBar * cellWidth}px`;
      loop.style.width = `${(range.lastBar - range.firstBar + 1) * cellWidth}px`;
      loop.style.height = `${height}px`;
    }
  }

  function draw(): void {
    if (panel.hidden) return;
    const width = Math.max(header.length * cellWidth, 1);
    const height = Math.max(cells.length * ROW_HEIGHT, 1);
    grid.style.gridTemplateColumns = `${NAME_WIDTH}px ${width}px`;
    grid.style.gridTemplateRows = `${HEADER_HEIGHT}px ${height}px`;
    drawHeader(width);
    drawBody(width, height);
    drawNames();
    placeOverlays();
  }

  /** Keep the cursor in view (while playing, it walks off the right edge). */
  function followCursor(): void {
    const x = cursorX(position.bar, position.fraction, cellWidth);
    const visible = scroller.clientWidth - NAME_WIDTH;
    if (visible <= 0) return;
    if (x < scroller.scrollLeft || x > scroller.scrollLeft + visible - cellWidth) {
      scroller.scrollLeft = Math.max(0, x - visible / 3);
    }
  }

  // ── Interaction ───────────────────────────────────────────────────────────

  function cellAt(event: MouseEvent): { bar: number | null; track: number | null } {
    const box = bodyCanvas.getBoundingClientRect();
    const bar = barAt(event.clientX - box.left, cellWidth, header.length);
    const row = Math.floor((event.clientY - box.top) / ROW_HEIGHT);
    return { bar, track: row >= 0 && row < cells.length ? rowOrder()[row] ?? null : null };
  }

  const words = {
    bar: (number: number) => t("timeline.bar", { number }),
    notes: (count: number) => t("timeline.notes", { count }),
    empty: t("timeline.empty"),
  };

  bodyCanvas.addEventListener("mousemove", (event) => {
    const { bar, track } = cellAt(event);
    if (drag && bar !== null && bar !== drag.to) {
      drag.to = bar;
      placeOverlays();
    }
    const cell = bar !== null && track !== null ? cells[track]?.[bar] : undefined;
    bodyCanvas.title = cell && bar !== null && track !== null ? cellLabel(trackNames[track], bar, cell, words) : "";
  });
  for (const canvas of [bodyCanvas, headerCanvas]) {
    canvas.addEventListener("mousedown", (event) => {
      if (event.button !== 0) return;
      const box = canvas.getBoundingClientRect();
      const bar = barAt(event.clientX - box.left, cellWidth, header.length);
      if (bar === null) return;
      event.preventDefault();
      drag = { from: bar, to: bar };
    });
  }
  headerCanvas.addEventListener("mousemove", (event) => {
    const box = headerCanvas.getBoundingClientRect();
    const bar = barAt(event.clientX - box.left, cellWidth, header.length);
    if (drag && bar !== null && bar !== drag.to) {
      drag.to = bar;
      placeOverlays();
    }
    const info = bar !== null ? header[bar] : undefined;
    headerCanvas.title = info ? [t("timeline.bar", { number: info.number }), info.marker, info.timeSignature, info.tempo !== null ? `♩=${info.tempo}` : null].filter(Boolean).join(" · ") : "";
  });
  window.addEventListener("mouseup", () => {
    if (!drag) return;
    const { from, to } = drag;
    drag = null;
    if (from === to) deps.jumpToBar(from + 1);
    else deps.loopBars(Math.min(from, to), Math.max(from, to));
    placeOverlays();
  });

  // The panel's height: drag its top edge.
  resizer.addEventListener("pointerdown", (event) => {
    event.preventDefault();
    const startY = event.clientY;
    const startHeight = panel.getBoundingClientRect().height;
    const move = (moved: PointerEvent): void => {
      const limit = Math.round(window.innerHeight * 0.7);
      const next = Math.min(limit, Math.max(MIN_HEIGHT, startHeight + startY - moved.clientY));
      panel.style.height = `${next}px`;
    };
    const up = (): void => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      try {
        localStorage.setItem(PREF_HEIGHT, String(Math.round(panel.getBoundingClientRect().height)));
      } catch {
        // Not remembered.
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  });

  return {
    scoreLoaded() {
      recount();
      position = { bar: 0, fraction: 0 };
      scroller.scrollLeft = 0;
      draw();
    },
    refresh() {
      if (cells.length === 0) recount();
      draw();
    },
    shown() {
      if (cells.length === 0) recount();
      draw();
      followCursor();
    },
    showPosition(bar, fraction) {
      const next = { bar: Math.max(bar - 1, 0), fraction };
      if (next.bar === position.bar && Math.abs(next.fraction - position.fraction) < 0.01) return;
      position = next;
      if (panel.hidden) return;
      placeOverlays();
      followCursor();
    },
  };
}
