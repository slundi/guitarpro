// The track timeline in the bottom panel (Part 13.1): track names on the
// left (fixed while scrolling sideways), the header on top (fixed while
// scrolling down), the cells on a canvas (hundreds of bars × tracks stay
// cheap), the cursor and the loop range as overlays. Click a cell to go to
// its bar, drag across cells to loop them. Three layout switches (13.3):
// played order, width = duration, collapse runs; and the effort shading
// (19.3): guitar and bass bars colored by their effort. Rules in
// timeline.ts.

import { formColor } from "./analysis";
import type { FormSection } from "./analysis";
import { element } from "./domKit";
import { type BarEffort, barEffortLabel, effortColorVar } from "./effort";
import { t } from "./i18n";
import {
  type HeaderBar,
  type TimelineCell,
  type TimelineColumn,
  type TimelineLayout,
  type TimelineScore,
  type TimelineStep,
  barContents,
  barSignatures,
  cellLabel,
  columnAt,
  columnSections,
  columnWidths,
  fittingItems,
  headerBars,
  isJump,
  joinsPrevious,
  parseLayout,
  placeColumns,
  sectionSpans,
  stepAtTick,
  stepGroups,
  stepX,
  timelineCells,
  writtenSteps,
} from "./timeline";
import { fileOrder, isFileOrder, moveTrack } from "./trackOrder";
import { moodGradient, type PlayedMoodSlice, sliceAt, stepOfSlice } from "./mood";

export interface TimelineDeps {
  score(): TimelineScore | null;
  /** Every bar as played (alphaTab's tick cache), `null` until it's ready. */
  playedSteps(): TimelineStep[] | null;
  /** Indexes of the tracks shown in the score (the others are greyed). */
  shownTracks(): number[];
  /** The form analysis' sections, when it has run. */
  sections(): FormSection[];
  /** Track setup parts to flag (12.3): the shown setups' parts. */
  setupFlags(): Array<{ bar: number; name: string }>;
  /** Go to bar `bar` (1-based), at playback tick `tick` when given (a pass). */
  jumpToBar(bar: number, tick?: number): void;
  /** Loop bars `first`–`last` (0-based). */
  loopBars(first: number, last: number): void;
  /** Loop from the start of step `first` to the end of step `last`. */
  loopSteps(first: TimelineStep, last: TimelineStep): void;
  /** The loop range (0-based bars), if any. */
  loopRange(): { firstBar: number; lastBar: number } | null;
  /** The loop range in playback ticks, if any. */
  loopTicks(): { startTick: number; endTick: number } | null;
  /** The tracks in the order shown (13.2). */
  order(): number[];
  /** A track's bar efforts by bar (1-based), computed at open; empty but
   * for guitar and bass tracks. */
  barEfforts(track: number): Map<number, BarEffort>;
  /** The score's moodbar; empty when unknown. */
  mood(): readonly PlayedMoodSlice[];
  /** Show the tracks in `order` (`null`: the file's) and keep it. */
  setOrder(order: number[] | null): void;
  /** The order shown may be written into the file (22.4): editing on, a
   * file on disk. */
  canWriteOrder(): boolean;
  /** Write the order shown into the file. */
  writeOrder(): void;
  /** Merging tracks: the preview row under the tracks, `null` otherwise. */
  mergeRow(): MergeRow | null;
}

/** An extra row under the tracks showing a merge (`mergeView.ts`). */
export interface MergeRow {
  label: string;
  /** Short marks before some tracks' names (track index → "A"). */
  badges: ReadonlyMap<number, string>;
  /** Written bar `bar`'s cell (0-based); `null`: nothing to draw. */
  cell(bar: number): { color: string; alpha: number; text: string; edge: string | null } | null;
  /** The hover text of bar `bar`'s cell. */
  hover(bar: number): string;
  /** A click on bar `bar`'s cell; whether it was taken (else it goes to the
   * bar, as on a track's row). */
  click(bar: number, shift: boolean): boolean;
}

export interface TimelineView {
  /** A new score: count its notes again. */
  scoreLoaded(): void;
  /** The tick cache is ready (played order, durations): lay out again. */
  ticksReady(): void;
  /** Shown tracks, sections, setups, theme or loop changed: draw again. */
  refresh(): void;
  /** The panel was shown (sizes are known only then). */
  shown(): void;
  /** The cursor at bar `bar` (1-based), `fraction` of the way through it
   * (its first pass, in played order). */
  showPosition(bar: number, fraction: number): void;
  /** The cursor at playback tick `tick` (the right pass, in played order). */
  showTick(tick: number): void;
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
const PREF_LAYOUT = "timelineLayout";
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

function readLayout(): TimelineLayout {
  try {
    return parseLayout(localStorage.getItem(PREF_LAYOUT));
  } catch {
    return parseLayout(null);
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
  const switches = {
    played: document.getElementById("timeline-played") as HTMLButtonElement,
    duration: document.getElementById("timeline-duration") as HTMLButtonElement,
    collapse: document.getElementById("timeline-collapse") as HTMLButtonElement,
    effort: document.getElementById("timeline-effort") as HTMLButtonElement,
  };
  const legend = panel.querySelector<HTMLElement>(".timeline-legend");
  const corner = panel.querySelector<HTMLElement>(".timeline-corner");
  const writeOrder = document.getElementById("timeline-write-order") as HTMLButtonElement;
  resetOrder.addEventListener("click", () => deps.setOrder(null));
  writeOrder.addEventListener("click", () => deps.writeOrder());

  let cells: TimelineCell[][] = [];
  let contents: string[][] = [];
  let header: HeaderBar[] = [];
  let signatures: string[] = [];
  let trackNames: string[] = [];
  /** Every bar as played, once the tick cache is ready. */
  let played: TimelineStep[] | null = null;
  /** The steps on the grid (written or played order) and their columns. */
  let steps: TimelineStep[] = [];
  let columns: TimelineColumn[] = [];
  /** Collapsed runs opened by a click (their first step). */
  let expanded = new Set<number>();
  let layout = readLayout();
  /** The cursor: a playback tick when known, else a written bar. */
  let position: { tick: number | null; bar: number; fraction: number } = { tick: null, bar: 0, fraction: 0 };
  /** A drag across columns: the column it started on, and where it is now. */
  let drag: { from: number; to: number } | null = null;

  const savedHeight = readHeight();
  if (savedHeight) panel.style.height = `${savedHeight}px`;

  // ── Layout switches (13.3) ────────────────────────────────────────────────

  const SWITCHES = ["played", "duration", "collapse", "effort"] as const;

  function showSwitches(): void {
    for (const key of SWITCHES) {
      switches[key].setAttribute("aria-pressed", String(layout[key]));
      switches[key].classList.toggle("active", layout[key]);
    }
    legend?.classList.toggle("effort", layout.effort);
    if (corner) corner.title = layout.effort ? t("timeline.effortLegend") : t("timeline.legend");
  }

  for (const key of SWITCHES) {
    switches[key].addEventListener("click", () => {
      layout = { ...layout, [key]: !layout[key] };
      try {
        localStorage.setItem(PREF_LAYOUT, JSON.stringify(layout));
      } catch {
        // Not remembered.
      }
      showSwitches();
      expanded = new Set();
      relayout();
      draw();
      followCursor();
    });
  }
  showSwitches();

  // ── Moodbar: the whole song as played, above the grid ─────────────────────
  const moodRow = document.getElementById("timeline-mood")!;
  const moodBar = document.getElementById("timeline-mood-bar")!;

  function drawMood(): void {
    const slices = deps.mood();
    moodRow.hidden = slices.length === 0;
    moodBar.style.backgroundImage = moodGradient(slices);
  }

  function moodUnder(event: MouseEvent): PlayedMoodSlice | null {
    const box = moodBar.getBoundingClientRect();
    return sliceAt(deps.mood(), (event.clientX - box.left) / box.width);
  }

  moodBar.addEventListener("mousemove", (event) => {
    const slice = moodUnder(event);
    if (!slice) return;
    const words = slice.pass > 1 ? t("mood.barPass", { bar: slice.bar, pass: slice.pass }) : t("mood.bar", { bar: slice.bar });
    moodBar.title = `${words}\n${t("mood.title")}`;
  });
  moodBar.addEventListener("click", (event) => {
    const slice = moodUnder(event);
    if (!slice) return;
    const step = stepOfSlice(deps.playedSteps() ?? [], slice);
    deps.jumpToBar(slice.bar, step?.start);
  });

  function recount(): void {
    const score = deps.score();
    played = null;
    expanded = new Set();
    if (!score) {
      cells = [];
      contents = [];
      header = [];
      signatures = [];
      trackNames = [];
      steps = [];
      columns = [];
      return;
    }
    cells = timelineCells(score);
    contents = barContents(score);
    header = headerBars(score);
    signatures = barSignatures(header);
    trackNames = score.tracks.map((track, index) => track.name.trim() || t("setups.track", { number: index + 1 }));
    played = deps.playedSteps();
    relayout();
  }

  /** The steps and columns for the switches. */
  function relayout(): void {
    const score = deps.score();
    if (!score) return;
    steps = layout.played && played ? played : writtenSteps(score, played);
    const marks = new Set<number>(deps.setupFlags().map((flag) => flag.bar));
    for (const span of sectionSpans(deps.sections(), header.length)) marks.add(span.first);
    const joins = steps.map((_, index) => layout.collapse && joinsPrevious(steps, index, header, contents, marks));
    const groups = stepGroups(joins, expanded);
    columns = placeColumns(groups, columnWidths(groups, steps, layout.duration, CELL_WIDTH, MIN_CELL_WIDTH, MAX_CANVAS_WIDTH));
  }

  const isRun = (column: TimelineColumn): boolean => column.last > column.first;
  const gridWidth = (): number => {
    const last = columns[columns.length - 1];
    return last ? last.x + last.width : 0;
  };

  // ── Drawing ───────────────────────────────────────────────────────────────

  function drawHeader(width: number): void {
    const context = sizeCanvas(headerCanvas, width, HEADER_HEIGHT);
    if (!context) return;
    const text = cssVar("--text-dim", "#aaa");
    const muted = cssVar("--text-muted", "#888");
    const line = cssVar("--border-soft", "#333");
    const accent = cssVar("--accent", "#7bc");
    context.clearRect(0, 0, width, HEADER_HEIGHT);
    context.font = "10px system-ui, sans-serif";
    context.textBaseline = "middle";

    // Sections (form analysis).
    for (const { span, x, width: spanWidth } of columnSections(columns, steps, sectionSpans(deps.sections(), header.length))) {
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

    // Bar numbers ("×N" on a collapsed run), repeats, voltas and jumps.
    const barY = SECTION_ROW + BAR_ROW / 2;
    const labels: Array<{ x: number; width: number; label: string; run: boolean }> = [];
    columns.forEach((column) => {
      const step = steps[column.first];
      const bar = header[step.bar];
      if (!bar) return;
      const lastBar = header[steps[column.last].bar] ?? bar;
      const x = column.x;
      context.strokeStyle = line;
      context.beginPath();
      context.moveTo(x + 0.5, SECTION_ROW);
      context.lineTo(x + 0.5, SECTION_ROW + BAR_ROW);
      context.stroke();
      if (isRun(column)) {
        context.fillStyle = accent;
        context.globalAlpha = 0.18;
        context.fillRect(x + 1, SECTION_ROW + 1, column.width - 2, BAR_ROW - 2);
        context.globalAlpha = 1;
      }
      if (bar.endings.length > 0) {
        context.strokeStyle = muted;
        context.beginPath();
        context.moveTo(x + 1, SECTION_ROW + 2.5);
        context.lineTo(x + column.width - 1, SECTION_ROW + 2.5);
        context.stroke();
      }
      if (bar.repeatStart) {
        context.fillStyle = text;
        context.fillRect(x + 0.5, SECTION_ROW + 2, 2, BAR_ROW - 4);
      }
      if (lastBar.repeatEnd !== null) {
        context.fillStyle = text;
        context.fillRect(x + column.width - 2.5, SECTION_ROW + 2, 2, BAR_ROW - 4);
      }
      if (isJump(steps, column.first)) {
        // Played order: the bar doesn't follow the one before.
        context.fillStyle = accent;
        context.fillRect(x, SECTION_ROW, 2, HEADER_HEIGHT - SECTION_ROW);
      }
      const label = isRun(column) ? `×${column.last - column.first + 1}` : String(bar.number);
      labels.push({ x: x + 3, width: context.measureText(label).width, label, run: isRun(column) });
    });
    for (const item of fittingItems(labels, 4)) {
      context.fillStyle = item.run ? text : muted;
      context.fillText(item.label, item.x, barY);
    }

    // Markers, tempo and time signature changes, setup parts: at the first
    // step of a column (a run never has any past its first step).
    const infoY = SECTION_ROW + BAR_ROW + INFO_ROW / 2;
    const items: Array<{ x: number; width: number; label: string; color: string }> = [];
    const add = (x: number, label: string, color: string): void => {
      items.push({ x: x + 2, width: context.measureText(label).width, label, color });
    };
    const flags = new Map<number, string[]>();
    for (const flag of deps.setupFlags()) flags.set(flag.bar, [...(flags.get(flag.bar) ?? []), flag.name]);
    columns.forEach((column) => {
      const step = steps[column.first];
      const bar = header[step.bar];
      if (!bar) return;
      if (bar.marker) add(column.x, `◆ ${bar.marker}`, text);
      if (bar.tempo !== null) add(column.x, `♩=${bar.tempo}`, muted);
      // After a jump, the time signature where it differs from the bar before.
      const before = column.first > 0 ? signatures[steps[column.first - 1].bar] : null;
      const signature = bar.timeSignature ?? (before !== null && before !== signatures[step.bar] ? signatures[step.bar] : null);
      if (signature) add(column.x, signature, muted);
      for (const name of flags.get(step.bar) ?? []) add(column.x, `▸ ${name}`, accent);
    });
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
    const effortFills = new Map(
      (["easy", "medium", "hard", "very_hard"] as const).map((level) => [level, cssVar(effortColorVar(level), fill)]),
    );
    const shown = new Set(deps.shownTracks());
    context.clearRect(0, 0, width, height);
    rowOrder().forEach((trackIndex, row) => {
      const trackCells = cells[trackIndex] ?? [];
      const y = row * ROW_HEIGHT;
      const dim = shown.has(trackIndex) ? 1 : 0.35;
      // Effort shading: a guitar or bass track's bars by their effort.
      const efforts = layout.effort ? deps.barEfforts(trackIndex) : null;
      const byEffort = efforts !== null && efforts.size > 0;
      for (const column of columns) {
        const bar = steps[column.first].bar;
        const cell = trackCells[bar];
        if (!cell) continue;
        const effort = byEffort ? efforts.get(bar + 1) : undefined;
        if (effort) {
          context.globalAlpha = 0.9 * dim;
          context.fillStyle = effortFills.get(effort.level) ?? fill;
          context.fillRect(column.x + 1, y + 2, Math.max(column.width - 2, 1), ROW_HEIGHT - 4);
        } else if (cell.level === 0 || byEffort) {
          context.globalAlpha = 0.6 * dim;
          context.fillStyle = dot;
          context.fillRect(column.x + column.width / 2 - 1, y + ROW_HEIGHT / 2 - 1, 2, 2);
        } else {
          context.globalAlpha = LEVEL_ALPHA[cell.level] * dim;
          context.fillStyle = fill;
          context.fillRect(column.x + 1, y + 2, Math.max(column.width - 2, 1), ROW_HEIGHT - 4);
        }
      }
      context.globalAlpha = 1;
      context.strokeStyle = line;
      context.beginPath();
      context.moveTo(0, y + ROW_HEIGHT - 0.5);
      context.lineTo(width, y + ROW_HEIGHT - 0.5);
      context.stroke();
    });
    // A collapsed run: dashed edges down the rows.
    context.globalAlpha = 1;
    context.strokeStyle = cssVar("--text-faint", "#777");
    context.setLineDash([2, 3]);
    context.beginPath();
    for (const column of columns.filter(isRun)) {
      context.moveTo(column.x + 0.5, 0);
      context.lineTo(column.x + 0.5, height);
      context.moveTo(column.x + column.width - 0.5, 0);
      context.lineTo(column.x + column.width - 0.5, height);
    }
    context.stroke();
    context.setLineDash([]);
    drawMergeRow(context, width);
  }

  /** The merge preview under the tracks, with a line above it. */
  function drawMergeRow(context: CanvasRenderingContext2D, width: number): void {
    const merge = deps.mergeRow();
    if (!merge) return;
    const y = cells.length * ROW_HEIGHT;
    context.globalAlpha = 1;
    context.strokeStyle = cssVar("--border", "#555");
    context.beginPath();
    context.moveTo(0, y + 0.5);
    context.lineTo(width, y + 0.5);
    context.stroke();
    context.font = "9px system-ui, sans-serif";
    context.textAlign = "center";
    context.textBaseline = "middle";
    for (const column of columns) {
      const cell = merge.cell(steps[column.first].bar);
      if (!cell) continue;
      const cellWidth = Math.max(column.width - 2, 1);
      context.globalAlpha = cell.alpha;
      context.fillStyle = cell.color;
      context.fillRect(column.x + 1, y + 2, cellWidth, ROW_HEIGHT - 4);
      if (cell.edge) {
        context.globalAlpha = 1;
        context.strokeStyle = cell.edge;
        context.lineWidth = 2;
        context.strokeRect(column.x + 2, y + 3, Math.max(cellWidth - 2, 1), ROW_HEIGHT - 6);
        context.lineWidth = 1;
      }
      if (cell.text && context.measureText(cell.text).width <= cellWidth) {
        context.globalAlpha = 1;
        context.fillStyle = cssVar("--text-strong", "#fff");
        context.fillText(cell.text, column.x + column.width / 2, y + ROW_HEIGHT / 2);
      }
    }
    context.globalAlpha = 1;
    context.textAlign = "start";
  }

  /** Rows on the grid: the tracks, and the merge preview while merging. */
  function rowCount(): number {
    return cells.length + (deps.mergeRow() ? 1 : 0);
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
    const merge = deps.mergeRow();
    rowOrder().forEach((index, row) => {
      const name = trackNames[index] ?? "";
      const line = element("div", "timeline-name");
      line.classList.toggle("hidden-track", !shown.has(index));
      const handle = element("button", "timeline-handle", "≡");
      handle.type = "button";
      handle.dataset.track = String(index);
      handle.title = t("timeline.handle");
      handle.setAttribute("aria-label", t("timeline.handleFor", { track: name }));
      handle.addEventListener("keydown", (event) => {
        const step = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : 0;
        if (step === 0) return;
        event.preventDefault();
        const to = row + step;
        if (to < 0 || to >= cells.length) return;
        moveRow(row, step > 0 ? to + 1 : to);
        // The rows were drawn again: keep the focus on the moved track.
        names.querySelector<HTMLButtonElement>(`.timeline-handle[data-track="${index}"]`)?.focus();
      });
      handle.addEventListener("pointerdown", (event) => startRowDrag(event, row));
      const label = element("span", "timeline-name-text", name);
      label.title = shown.has(index) ? name : `${name} — ${t("timeline.hiddenTrack")}`;
      line.append(handle);
      const badge = merge?.badges.get(index);
      if (badge) line.append(element("span", `merge-badge ${badge === "A" ? "a" : "b"}`, badge));
      line.append(label);
      names.append(line);
    });
    if (merge) {
      const line = element("div", "timeline-name merge-row");
      const label = element("span", "timeline-name-text", merge.label);
      label.title = merge.label;
      line.append(label);
      names.append(line);
    }
    resetOrder.hidden = isFileOrder(rowOrder());
    writeOrder.hidden = resetOrder.hidden || !deps.canWriteOrder();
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

  /** The x of playback tick `tick`: its pass in played order, its written
   * bar otherwise. */
  function tickX(tick: number): number | null {
    const source = played ?? steps;
    const index = stepAtTick(source, tick);
    if (index === null) return null;
    const step = source[index];
    const fraction = (tick - step.start) / Math.max(step.end - step.start, 1);
    if (steps === source) return stepX(columns, index, fraction);
    return stepX(columns, step.bar, fraction);
  }

  /** The x of written bar `bar` (0-based): its first step on the grid. */
  function barX(bar: number, fraction: number): number | null {
    const index = steps.findIndex((step) => step.bar === bar);
    return index < 0 ? null : stepX(columns, index, fraction);
  }

  function cursorLeft(): number | null {
    return position.tick !== null ? tickX(position.tick) ?? barX(position.bar, position.fraction) : barX(position.bar, position.fraction);
  }

  /** The loop range's left and right edges on the grid. */
  function loopEdges(): { left: number; right: number } | null {
    if (drag) {
      const first = columns[Math.min(drag.from, drag.to)];
      const last = columns[Math.max(drag.from, drag.to)];
      return first && last ? { left: first.x, right: last.x + last.width } : null;
    }
    if (steps === played) {
      const ticks = deps.loopTicks();
      if (!ticks) return null;
      const left = tickX(ticks.startTick);
      const right = tickX(ticks.endTick);
      if (left === null || right === null) return null;
      return { left: Math.min(left, right), right: Math.max(left, right) };
    }
    const range = deps.loopRange();
    if (!range) return null;
    const left = barX(range.firstBar, 0);
    const right = barX(range.lastBar, 1);
    return left === null || right === null ? null : { left, right };
  }

  function placeOverlays(): void {
    const height = HEADER_HEIGHT + rowCount() * ROW_HEIGHT;
    const left = cursorLeft();
    cursor.style.height = `${height}px`;
    cursor.hidden = left === null || columns.length === 0;
    if (left !== null) cursor.style.left = `${NAME_WIDTH + left}px`;
    const edges = loopEdges();
    loop.hidden = edges === null;
    if (edges) {
      loop.style.left = `${NAME_WIDTH + edges.left}px`;
      loop.style.width = `${Math.max(edges.right - edges.left, 2)}px`;
      loop.style.height = `${height}px`;
    }
  }

  function draw(): void {
    if (panel.hidden) return;
    const width = Math.max(gridWidth(), 1);
    const height = Math.max(rowCount() * ROW_HEIGHT, 1);
    grid.style.gridTemplateColumns = `${NAME_WIDTH}px ${width}px`;
    grid.style.gridTemplateRows = `${HEADER_HEIGHT}px ${height}px`;
    drawHeader(width);
    drawBody(width, height);
    drawNames();
    placeOverlays();
  }

  /** Keep the cursor in view (while playing, it walks off the right edge). */
  function followCursor(): void {
    const x = cursorLeft();
    const visible = scroller.clientWidth - NAME_WIDTH;
    if (x === null || visible <= 0) return;
    if (x < scroller.scrollLeft || x > scroller.scrollLeft + visible - CELL_WIDTH) {
      scroller.scrollLeft = Math.max(0, x - visible / 3);
    }
  }

  // ── Interaction ───────────────────────────────────────────────────────────

  function columnUnder(event: MouseEvent, canvas: HTMLCanvasElement): number | null {
    return columnAt(columns, event.clientX - canvas.getBoundingClientRect().left);
  }

  /** "Bar 3", "Bar 3 · pass 2", or a run's "Bars 5–8 · ×4". */
  function columnWords(column: TimelineColumn): string {
    const first = steps[column.first];
    if (isRun(column)) {
      return t("timeline.run", { first: first.bar + 1, last: steps[column.last].bar + 1, count: column.last - column.first + 1 });
    }
    const bar = t("timeline.bar", { number: first.bar + 1 });
    return steps === played && first.pass > 1 ? `${bar} · ${t("timeline.pass", { number: first.pass })}` : bar;
  }

  bodyCanvas.addEventListener("mousemove", (event) => {
    const index = columnUnder(event, bodyCanvas);
    if (drag && index !== null && index !== drag.to) {
      drag.to = index;
      placeOverlays();
    }
    const row = Math.floor((event.clientY - bodyCanvas.getBoundingClientRect().top) / ROW_HEIGHT);
    const track = row >= 0 && row < cells.length ? rowOrder()[row] : undefined;
    const column = index !== null ? columns[index] : undefined;
    const merge = deps.mergeRow();
    if (merge && row === cells.length) {
      bodyCanvas.title = column ? `${columnWords(column)} · ${merge.hover(steps[column.first].bar)}` : "";
      return;
    }
    const cell = column && track !== undefined ? cells[track]?.[steps[column.first].bar] : undefined;
    if (!column || track === undefined || !cell) {
      bodyCanvas.title = "";
      return;
    }
    const label = cellLabel(trackNames[track], steps[column.first].bar, cell, {
      bar: () => columnWords(column),
      notes: (count) => t("timeline.notes", { count }),
      empty: t("timeline.empty"),
    });
    const effort = layout.effort ? deps.barEfforts(track).get(steps[column.first].bar + 1) : undefined;
    const withEffort = effort ? `${label} · ${barEffortLabel(effort)}` : label;
    bodyCanvas.title = isRun(column) ? `${withEffort}\n${t("timeline.expand")}` : withEffort;
  });
  for (const canvas of [bodyCanvas, headerCanvas]) {
    canvas.addEventListener("mousedown", (event) => {
      if (event.button !== 0) return;
      const index = columnUnder(event, canvas);
      if (index === null) return;
      event.preventDefault();
      // The merge preview's own cells choose a take (a collapsed run opens
      // first, as anywhere else).
      const merge = deps.mergeRow();
      const row = Math.floor((event.clientY - canvas.getBoundingClientRect().top) / ROW_HEIGHT);
      if (canvas === bodyCanvas && merge && row === cells.length && !isRun(columns[index])) {
        if (merge.click(steps[columns[index].first].bar, event.shiftKey)) return;
      }
      drag = { from: index, to: index };
    });
  }
  headerCanvas.addEventListener("mousemove", (event) => {
    const index = columnUnder(event, headerCanvas);
    if (drag && index !== null && index !== drag.to) {
      drag.to = index;
      placeOverlays();
    }
    const column = index !== null ? columns[index] : undefined;
    const info = column ? header[steps[column.first].bar] : undefined;
    if (!column || !info) {
      headerCanvas.title = "";
      return;
    }
    const words = [columnWords(column), info.marker, info.timeSignature, info.tempo !== null ? `♩=${info.tempo}` : null];
    if (isRun(column)) words.push(t("timeline.expand"));
    headerCanvas.title = words.filter(Boolean).join(" · ");
  });
  window.addEventListener("mouseup", () => {
    if (!drag) return;
    const { from, to } = drag;
    drag = null;
    const first = columns[Math.min(from, to)];
    const last = columns[Math.max(from, to)];
    if (!first || !last) return;
    if (from === to && isRun(first)) {
      // A collapsed run opens up.
      expanded.add(first.first);
      relayout();
      draw();
      return;
    }
    if (from === to) {
      const step = steps[first.first];
      if (steps === played) deps.jumpToBar(step.bar + 1, step.start);
      else deps.jumpToBar(step.bar + 1);
    } else if (steps === played) {
      deps.loopSteps(steps[first.first], steps[last.last]);
    } else {
      deps.loopBars(steps[first.first].bar, steps[last.last].bar);
    }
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

  function moveCursor(next: typeof position): void {
    position = next;
    if (panel.hidden) return;
    placeOverlays();
    followCursor();
  }

  return {
    scoreLoaded() {
      drawMood();
      recount();
      position = { tick: null, bar: 0, fraction: 0 };
      scroller.scrollLeft = 0;
      draw();
    },
    ticksReady() {
      played = deps.playedSteps();
      relayout();
      draw();
    },
    refresh() {
      drawMood();
      if (cells.length === 0) recount();
      else relayout();
      draw();
    },
    shown() {
      drawMood();
      if (cells.length === 0) recount();
      draw();
      followCursor();
    },
    showPosition(bar, fraction) {
      const next = { tick: null, bar: Math.max(bar - 1, 0), fraction };
      if (position.tick === null && next.bar === position.bar && Math.abs(next.fraction - position.fraction) < 0.01) return;
      moveCursor(next);
    },
    showTick(tick) {
      if (position.tick !== null && Math.abs(tick - position.tick) < 10) return;
      const index = played ? stepAtTick(played, tick) : null;
      const bar = index !== null && played ? played[index].bar : position.bar;
      moveCursor({ tick, bar, fraction: position.fraction });
    },
  };
}
