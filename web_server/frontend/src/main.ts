import * as alphaTab from "@coderline/alphatab";

import {
  EMPTY_POSITION_TEXT,
  type BeatLike,
  formatElapsed,
  formatPosition,
  positionOfBeat,
  transportView,
} from "./transport";
import {
  type BarRange,
  type LoopSelection,
  DEFAULT_SPEED_PCT,
  IDLE_SELECTION,
  SPEED_STEP_PCT,
  beginLoopSelection,
  clampSpeedPct,
  clickVolume,
  effectiveBpm,
  formatBarRange,
  formatBpm,
  formatSpeed,
  loadFlag,
  loopSelectionPrompt,
  loopTickRange,
  orderedBarRange,
  saveFlag,
  selectLoopBar,
  speedFactor,
} from "./practice";
import {
  type TrackInfo,
  infoForTrack,
  isEmptyTrack,
  measureAtFraction,
  occupancySegments,
  stripTitle,
  trackIcons,
} from "./tracks";
import {
  type BarLyrics,
  type LyricBar,
  loadLyricChoices,
  lyricSourcesFor,
  needsNotice,
  projectLyrics,
  projectionSummary,
  type ProjectionStats,
  saveLyricChoice,
  showsLyricsControl,
  snapshotLyrics,
  withLyrics,
  writeLyrics,
} from "./lyrics";
import {
  type FacetCount,
  type Facets,
  type IndexEvent,
  type IndexStatus,
  type SearchHit,
  type SearchResults,
  type SearchState,
  SEARCH_DEBOUNCE_MS,
  debounce,
  facetLabel,
  formatCount,
  formatIndexStatus,
  formatResultCount,
  hitIcons,
  hitSubtitle,
  hitTitle,
  hitTooltip,
  isSearchActive,
  parseSseChunk,
  runSummary,
  searchQueryString,
  snippetSegments,
} from "./search";
import {
  type FavoriteView,
  type FindCandidate,
  type RecentView,
  PREF_FAVORITES_OPEN,
  PREF_RECENTS_OPEN,
  candidateLabel,
  findBlocker,
  savedSubtitle,
  savedTitle,
  scoreStar,
  sectionCount,
  starLook,
  withFavorite,
} from "./favorites";

// ── DOM refs ──────────────────────────────────────────────────────────────────
const atContainer       = document.getElementById("alphatab")!;
const placeholder       = document.getElementById("placeholder")!;
const sidebar           = document.getElementById("sidebar")!;
const sidebarToggle     = document.getElementById("sidebar-toggle") as HTMLButtonElement;
const trackList         = document.getElementById("track-list")!;
const hideEmptyTracks   = document.getElementById("hide-empty-tracks") as HTMLInputElement;
const scoreTitle        = document.getElementById("score-title")!;
const fileInput         = document.getElementById("file-input") as HTMLInputElement;
const zoomSlider        = document.getElementById("zoom-slider") as HTMLInputElement;
const zoomValue         = document.getElementById("zoom-value")!;
const playBtn           = document.getElementById("play-btn") as HTMLButtonElement;
const stopBtn           = document.getElementById("stop-btn") as HTMLButtonElement;
const transportPos      = document.getElementById("transport-pos")!;
const transportTime     = document.getElementById("transport-time")!;
const tempoSlider       = document.getElementById("tempo-slider") as HTMLInputElement;
const tempoValue        = document.getElementById("tempo-value")!;
const tempoBpm          = document.getElementById("tempo-bpm")!;
const loopBtn           = document.getElementById("loop-btn") as HTMLButtonElement;
const loopSetBtn        = document.getElementById("loop-set-btn") as HTMLButtonElement;
const loopRange         = document.getElementById("loop-range")!;
const loopRangeLabel    = document.getElementById("loop-range-label")!;
const loopClearBtn      = document.getElementById("loop-clear-btn") as HTMLButtonElement;
const countInBtn        = document.getElementById("count-in-btn") as HTMLButtonElement;
const metronomeBtn      = document.getElementById("metronome-btn") as HTMLButtonElement;
const statusBar         = document.getElementById("status-bar")!;
const scoreContainer    = document.getElementById("score-container")!;
const repeatsDivider    = document.getElementById("repeats-divider")!;
const repeatsLabel      = document.getElementById("repeats-label")!;
const repeatsInfo       = document.getElementById("repeats-info")!;
const expandSeqBtn      = document.getElementById("expand-sequence-btn") as HTMLButtonElement;
const sequenceList      = document.getElementById("sequence-list")!;
const repeatsBtn        = document.getElementById("repeats-btn") as HTMLButtonElement;
const formBtn           = document.getElementById("form-btn") as HTMLButtonElement;
const formLegend        = document.getElementById("form-legend")!;
const formDivider       = document.getElementById("form-divider")!;
const formSidebarLabel  = document.getElementById("form-sidebar-label")!;
const formTrackWrap     = document.getElementById("form-track-select-wrap")!;
const formTrackSelect   = document.getElementById("form-track-select") as HTMLSelectElement;
const formInfo          = document.getElementById("form-info")!;
const findDivider       = document.getElementById("find-divider")!;
const findLabel         = document.getElementById("find-label")!;
const findInfo          = document.getElementById("find-info")!;
const findBtn           = document.getElementById("find-btn") as HTMLButtonElement;
const markersDivider    = document.getElementById("markers-divider")!;
const markersLabel      = document.getElementById("markers-label")!;
const markersSearchWrap = document.getElementById("markers-search-wrap")!;
const markersSearch     = document.getElementById("markers-search") as HTMLInputElement;
const markersList       = document.getElementById("markers-list")!;

// ── Toast notifications + loading spinner ────────────────────────────────────
const toastContainer  = document.getElementById("toast-container")!;
const globalLoading   = document.getElementById("global-loading")!;
const globalLoadingMsg = document.getElementById("global-loading-msg")!;

type ToastKind = "success" | "error" | "info";

function showToast(kind: ToastKind, title: string, detail?: string, timeoutMs?: number): void {
  const toast = document.createElement("div");
  toast.className = `toast ${kind}`;

  const icon = document.createElement("span");
  icon.className = "toast-icon";
  icon.textContent = kind === "success" ? "✓" : kind === "error" ? "✕" : "ℹ";

  const body = document.createElement("div");
  body.className = "toast-body";

  const titleEl = document.createElement("div");
  titleEl.className = "toast-title";
  titleEl.textContent = title;
  body.appendChild(titleEl);

  if (detail) {
    const detailEl = document.createElement("div");
    detailEl.className = "toast-detail";
    detailEl.textContent = detail;
    body.appendChild(detailEl);
  }

  const close = document.createElement("button");
  close.className = "toast-close";
  close.setAttribute("aria-label", "Close notification");
  close.textContent = "✕";

  toast.append(icon, body, close);
  toastContainer.appendChild(toast);
  requestAnimationFrame(() => toast.classList.add("visible"));

  const dismiss = (): void => {
    toast.classList.remove("visible");
    setTimeout(() => toast.remove(), 200);
  };

  close.addEventListener("click", dismiss);
  const timeout = timeoutMs ?? (kind === "error" ? 6000 : 3500);
  if (timeout > 0) setTimeout(dismiss, timeout);
}

/**
 * Parse a fetch response as an `ApiError` payload `{ error, detail }`.
 * Falls back to the HTTP status text when the body is empty or malformed.
 */
async function parseApiError(res: Response): Promise<{ error: string; detail: string }> {
  try {
    const body = await res.json() as { error?: string; detail?: string };
    return {
      error: body.error ?? res.statusText ?? "Request failed",
      detail: body.detail ?? "",
    };
  } catch {
    return { error: res.statusText || "Request failed", detail: "" };
  }
}

let loadingDepth = 0;
function showLoading(message: string): void {
  loadingDepth++;
  globalLoadingMsg.textContent = message;
  globalLoading.classList.add("visible");
}
function hideLoading(): void {
  loadingDepth = Math.max(0, loadingDepth - 1);
  if (loadingDepth === 0) globalLoading.classList.remove("visible");
}

/** Insert a small spinner+label under a sidebar section while its data loads. */
function makeSidebarSpinner(text: string): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "sidebar-loading";
  const sp = document.createElement("span");
  sp.className = "spinner";
  const label = document.createElement("span");
  label.textContent = text;
  wrap.append(sp, label);
  return wrap;
}

// ── Persisted preferences ─────────────────────────────────────────────────────
const PREF_MODE      = "staveProfile";
const PREF_LAYOUT    = "layoutMode";
const PREF_SCALE     = "scale";
const PREF_SOUNDFONT = "soundFontUrl";

const DEFAULT_MODE   = "notation-tab";
const DEFAULT_LAYOUT = "page";
const DEFAULT_SCALE  = "1";
/** alphaTab's own small GM SoundFont (~1 MB), copied into `dist/assets/` by
 * the alphaTab vite plugin. Used when the server has no SoundFont configured. */
const BUNDLED_SOUNDFONT = "/assets/soundfont/sonivox.sf3";
const BUNDLED_SOUNDFONT_LABEL = "Sonivox (bundled)";

const staveProfileMap: Record<string, alphaTab.StaveProfile> = {
  "notation-tab": alphaTab.StaveProfile.ScoreTab,
  "notation":     alphaTab.StaveProfile.Score,
  "tab":          alphaTab.StaveProfile.Tab,
};

const layoutModeMap: Record<string, alphaTab.LayoutMode> = {
  "page":       alphaTab.LayoutMode.Page,
  "horizontal": alphaTab.LayoutMode.Horizontal,
};

const initStaveProfile = staveProfileMap[localStorage.getItem(PREF_MODE) ?? ""] ?? alphaTab.StaveProfile.ScoreTab;
const initLayoutMode   = layoutModeMap[localStorage.getItem(PREF_LAYOUT) ?? ""] ?? alphaTab.LayoutMode.Page;
const initScale        = parseFloat(localStorage.getItem(PREF_SCALE) ?? "1");

// ── alphaTab initialisation ───────────────────────────────────────────────────
const api = new alphaTab.AlphaTabApi(atContainer, {
  core: { includeNoteBounds: true },
  // Player in automatic mode: scores with an embedded backing track (GP8)
  // play the original audio; others fall back to the SoundFont synthesizer.
  // The SoundFont URL is resolved asynchronously (server font vs bundled),
  // see `resolveSoundFont()` below.
  player: {
    playerMode: alphaTab.PlayerMode.EnabledAutomatic,
    soundFont: null,
  },
  display: {
    scale:        initScale,
    staveProfile: initStaveProfile,
    layoutMode:   initLayoutMode,
  },
});
(window as unknown as Record<string, unknown>).__api = api; // debug hook

// ── Sync toolbar state from localStorage ──────────────────────────────────────
const savedMode   = localStorage.getItem(PREF_MODE)   ?? "notation-tab";
const savedLayout = localStorage.getItem(PREF_LAYOUT) ?? "page";
const savedPct    = Math.round(initScale * 100);

document.querySelectorAll<HTMLButtonElement>(".mode-btn").forEach((btn) =>
  btn.classList.toggle("active", btn.dataset.mode === savedMode)
);
document.querySelectorAll<HTMLButtonElement>(".layout-btn").forEach((btn) =>
  btn.classList.toggle("active", btn.dataset.layout === savedLayout)
);
zoomSlider.value      = String(savedPct);
zoomValue.textContent = `${savedPct}%`;

// ── Analysis state ────────────────────────────────────────────────────────────

interface RepeatsBlock {
  open_bar: number;
  close_bar: number;
  /** Passes as written on the repeat close. */
  total_plays: number;
  /** Passes as played: raised to the last ending's number for a repeat with endings. */
  plays: number;
  volta_bars: Array<{ bar: number; endings: number[] }>;
}

interface RepeatsData {
  written_measures: number;
  sounding_measures: number;
  sounding_includes_jumps: boolean;
  /** Jumps the sequence can't follow (D.S.S., double coda, D.S. without a segno) were skipped. */
  sounding_skips_jumps: boolean;
  /** The repeats don't resolve to an end: the sequence was cut short. */
  sounding_truncated: boolean;
  navigation_events: Array<{
    bar: number;
    repeat_open: boolean;
    repeat_close?: number;
    /** Passes the close plays (`repeat_close` is as written). */
    repeat_plays?: number;
    volta?: number[];
    /** One sign, as the GP reader kept it before `directions` (GP files only). */
    direction?: string;
    /** Every direction sign in the bar. */
    directions?: string[];
    marker?: string;
  }>;
  repeat_blocks: RepeatsBlock[];
  play_sequence: Array<{ bar: number; pass: number }>;
  /** The server lists only the first bars of a very long sequence. */
  play_sequence_truncated: boolean;
  simile_runs: Array<{
    track: string;
    bars: string;
    source_bars?: string;
    kind: string;
  }>;
}

// Palette for repeat blocks (semi-transparent for overlay, opaque for labels).
const BLOCK_COLORS = [
  "#e74c3c", "#3498db", "#2ecc71", "#e67e22", "#9b59b6",
  "#1abc9c", "#e91e63", "#ff9800", "#00bcd4", "#8bc34a",
];

let repeatsData: RepeatsData | null = null;
let repeatsVisible = false;
let currentScoreId: string | null = null;
let sequenceExpanded = false;

async function fetchRepeats(id: string): Promise<void> {
  repeatsDivider.style.display = "";
  repeatsLabel.style.display = "";
  repeatsInfo.innerHTML = "";
  const spinner = makeSidebarSpinner("Analyzing repeats…");
  repeatsInfo.appendChild(spinner);
  try {
    const res = await fetch(`/api/score/${id}/analysis/repeats`);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Repeats analysis failed: ${err.error}`, err.detail);
      spinner.remove();
      return;
    }
    repeatsData = await res.json() as RepeatsData;
    renderRepeatsSidebar();
    if (repeatsVisible) drawRepeatsOverlay();
  } catch (e) {
    spinner.remove();
    showToast("error", "Repeats analysis failed", e instanceof Error ? e.message : String(e));
  }
}

function renderRepeatsSidebar(): void {
  if (!repeatsData) return;

  const blocks = repeatsData.repeat_blocks;
  const hasSomething = blocks.length > 0 || repeatsData.sounding_measures !== repeatsData.written_measures;

  repeatsDivider.style.display = "";
  repeatsLabel.style.display = "";
  repeatsInfo.innerHTML = "";
  repeatsJsonBtn.style.display = "";

  if (blocks.length === 0) {
    const p = document.createElement("p");
    p.style.cssText = "padding:0 10px 6px;font-size:0.78rem;color:#666;";
    p.textContent = "(no repeat barlines)";
    repeatsInfo.appendChild(p);
  } else {
    const summary = document.createElement("p");
    summary.style.cssText = "padding:0 10px 4px;font-size:0.74rem;color:#777;";
    summary.textContent =
      `${blocks.length} block${blocks.length !== 1 ? "s" : ""} · ` +
      `${repeatsData.sounding_measures} sounding bars` +
      (repeatsData.sounding_includes_jumps ? " (incl. jumps)" : "") +
      (repeatsData.sounding_skips_jumps
        ? " (without jumps that can't be followed: D.S.S., double coda, D.S. without a segno)"
        : "") +
      (repeatsData.sounding_truncated ? " (cut short: the repeats don't resolve to an end)" : "");
    repeatsInfo.appendChild(summary);

    for (const [i, block] of blocks.entries()) {
      const color = BLOCK_COLORS[i % BLOCK_COLORS.length];
      const item = document.createElement("div");
      item.className = "repeat-block-item";

      const swatch = document.createElement("span");
      swatch.className = "repeat-swatch";
      swatch.style.background = color;

      const label = document.createElement("span");
      label.textContent = `Bars ${block.open_bar}–${block.close_bar} ×${block.plays}`;
      if (block.volta_bars.length > 0) {
        const voltaDesc = block.volta_bars.map(v => `[${v.endings.join(",")}] bar ${v.bar}`).join(", ");
        label.title = voltaDesc;
        label.textContent += ` (${block.volta_bars.length} volta)`;
      }

      item.append(swatch, label);
      repeatsInfo.appendChild(item);
    }
  }

  // Simile runs
  if (repeatsData.simile_runs.length > 0) {
    const simHeading = document.createElement("p");
    simHeading.style.cssText = "padding:4px 10px 2px;font-size:0.74rem;color:#777;";
    simHeading.textContent =
      `${repeatsData.simile_runs.length} simile run${repeatsData.simile_runs.length !== 1 ? "s" : ""}:`;
    repeatsInfo.appendChild(simHeading);

    for (const run of repeatsData.simile_runs) {
      const item = document.createElement("div");
      item.className = "repeat-block-item";

      const glyph = document.createElement("span");
      glyph.style.cssText = "color:#c8a000;font-weight:bold;font-size:0.88rem;flex-shrink:0;";
      glyph.textContent = "%";

      const lbl = document.createElement("span");
      lbl.textContent = `${run.track}: bars ${run.bars}`;
      lbl.title = `source: ${run.source_bars ? `bars ${run.source_bars}` : "none"} · ${run.kind}`;

      item.append(glyph, lbl);
      repeatsInfo.appendChild(item);
    }
  }

  if (hasSomething && repeatsData.play_sequence.length > 0) {
    expandSeqBtn.style.display = "";
  }
}

function drawRepeatsOverlay(): void {
  removeRepeatsOverlay();
  if (!repeatsData || !repeatsData.repeat_blocks.length) return;

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const boundsLookup = (api as any).renderer?.boundsLookup;
  if (!boundsLookup) return;

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const masterBars: any[] = (boundsLookup.staffSystems ?? []).flatMap((ss: any) => ss.bars ?? []);
  if (!masterBars.length) return;

  // Build 0-based measure index → bounds map
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const boundsMap = new Map<number, any>();
  for (const mb of masterBars) {
    const idx: number = mb.masterBar?.index ?? -1;
    if (idx >= 0) boundsMap.set(idx, mb);
  }

  const svgNS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(svgNS, "svg");
  svg.id = "repeats-overlay";

  // Cover the full rendered height
  let maxY = 0;
  let maxX = 0;
  for (const mb of masterBars) {
    const rb = mb.realBounds;
    if (rb) {
      maxY = Math.max(maxY, rb.y + rb.h);
      maxX = Math.max(maxX, rb.x + rb.w);
    }
  }
  svg.setAttribute("width", String(maxX + 20));
  svg.setAttribute("height", String(maxY + 20));

  for (const [i, block] of repeatsData.repeat_blocks.entries()) {
    const color = BLOCK_COLORS[i % BLOCK_COLORS.length];
    // open_bar and close_bar are 1-based; convert to 0-based index
    const openBounds = boundsMap.get(block.open_bar - 1);
    const closeBounds = boundsMap.get(block.close_bar - 1);
    if (!openBounds || !closeBounds) continue;

    const ob = openBounds.realBounds;
    const cb = closeBounds.realBounds;
    if (!ob || !cb) continue;

    const g = document.createElementNS(svgNS, "g");
    g.setAttribute("data-block", String(i));

    // Left bracket  |—  at open bar
    appendBracket(g, svgNS, ob.x - 1, ob.y + 4, ob.x + 7, ob.x - 1, ob.y + ob.h - 4, color, "left");

    // Right bracket  —|  at close bar, with ×N label
    const rx = cb.x + cb.w + 1;
    appendBracket(g, svgNS, rx, cb.y + 4, rx - 7, rx, cb.y + cb.h - 4, color, "right");

    // "×N" label
    const text = document.createElementNS(svgNS, "text");
    text.setAttribute("x", String(rx - 2));
    text.setAttribute("y", String(cb.y + 1));
    text.setAttribute("fill", color);
    text.setAttribute("font-size", "10");
    text.setAttribute("font-weight", "bold");
    text.setAttribute("text-anchor", "end");
    text.setAttribute("dominant-baseline", "hanging");
    text.textContent = `×${block.plays}`;
    g.appendChild(text);

    // Volta bar markers
    for (const vb of block.volta_bars) {
      const vBounds = boundsMap.get(vb.bar - 1);
      if (!vBounds?.realBounds) continue;
      const vb2 = vBounds.realBounds;
      const rect = document.createElementNS(svgNS, "rect");
      rect.setAttribute("x", String(vb2.x));
      rect.setAttribute("y", String(vb2.y));
      rect.setAttribute("width", String(vb2.w));
      rect.setAttribute("height", "3");
      rect.setAttribute("fill", color);
      rect.setAttribute("opacity", "0.5");
      g.appendChild(rect);
      const vLabel = document.createElementNS(svgNS, "text");
      vLabel.setAttribute("x", String(vb2.x + 3));
      vLabel.setAttribute("y", String(vb2.y + 1));
      vLabel.setAttribute("fill", color);
      vLabel.setAttribute("font-size", "9");
      vLabel.setAttribute("dominant-baseline", "hanging");
      vLabel.textContent = vb.endings.join(",") + ".";
      g.appendChild(vLabel);
    }

    svg.appendChild(g);
  }

  // ── Simile mark glyphs (%) ───────────────────────────────────────────────
  const drawnSimMeasures = new Set<number>();
  for (const run of repeatsData.simile_runs) {
    const [startStr, endStr] = run.bars.split("-");
    const barStart = parseInt(startStr);
    const barEnd = parseInt(endStr ?? startStr);
    if (isNaN(barStart)) continue;

    for (let bar = barStart; bar <= barEnd; bar++) {
      if (drawnSimMeasures.has(bar)) continue;
      drawnSimMeasures.add(bar);

      const mb = boundsMap.get(bar - 1);
      if (!mb?.realBounds) continue;
      const rb = mb.realBounds;

      const simText = document.createElementNS(svgNS, "text");
      simText.setAttribute("x", String(rb.x + rb.w / 2));
      simText.setAttribute("y", String(rb.y - 3));
      simText.setAttribute("fill", "#c8a000");
      simText.setAttribute("font-size", "12");
      simText.setAttribute("font-weight", "bold");
      simText.setAttribute("text-anchor", "middle");
      simText.setAttribute("dominant-baseline", "auto");
      simText.setAttribute("font-family", "system-ui,sans-serif");
      simText.textContent = "%";
      svg.appendChild(simText);
    }
  }

  atContainer.style.position = "relative";
  atContainer.appendChild(svg);
}

function appendBracket(
  parent: SVGElement,
  ns: string,
  x: number,
  topY: number,
  tickX: number,
  vertX: number,
  botY: number,
  color: string,
  _side: "left" | "right",
): void {
  const vert = document.createElementNS(ns, "line");
  vert.setAttribute("x1", String(vertX));
  vert.setAttribute("y1", String(topY));
  vert.setAttribute("x2", String(vertX));
  vert.setAttribute("y2", String(botY));
  vert.setAttribute("stroke", color);
  vert.setAttribute("stroke-width", "2");

  const top = document.createElementNS(ns, "line");
  top.setAttribute("x1", String(x));
  top.setAttribute("y1", String(topY));
  top.setAttribute("x2", String(tickX));
  top.setAttribute("y2", String(topY));
  top.setAttribute("stroke", color);
  top.setAttribute("stroke-width", "2");

  const bot = document.createElementNS(ns, "line");
  bot.setAttribute("x1", String(x));
  bot.setAttribute("y1", String(botY));
  bot.setAttribute("x2", String(tickX));
  bot.setAttribute("y2", String(botY));
  bot.setAttribute("stroke", color);
  bot.setAttribute("stroke-width", "2");

  parent.append(vert, top, bot);
}

function removeRepeatsOverlay(): void {
  document.getElementById("repeats-overlay")?.remove();
}

function renderSequence(): void {
  if (!repeatsData) return;
  const seq = repeatsData.play_sequence;
  if (!seq.length) { sequenceList.textContent = "(empty)"; return; }

  const hasMultiPass = seq.some(b => b.pass > 1);

  // Compact into ranges
  const parts: string[] = [];
  let i = 0;
  while (i < seq.length) {
    const pass = seq[i].pass;
    let end = i;
    while (
      end + 1 < seq.length &&
      seq[end + 1].pass === pass &&
      seq[end + 1].bar === seq[end].bar + 1
    ) end++;
    const first = seq[i].bar;
    const last = seq[end].bar;
    const passStr = hasMultiPass ? ` (p${pass})` : "";
    parts.push(first === last ? `${first}${passStr}` : `${first}–${last}${passStr}`);
    i = end + 1;
  }

  const more = repeatsData.play_sequence_truncated
    ? `, … (${repeatsData.sounding_measures - seq.length} more)`
    : "";
  const cut = repeatsData.sounding_truncated && !repeatsData.play_sequence_truncated ? ", … (cut short)" : "";
  sequenceList.textContent = parts.join(", ") + more + cut;
}

// ── Form analysis state ───────────────────────────────────────────────────────

interface FormSection {
  label: string;
  bar_start: number;
  bar_end: number;
  name?: string;
}

interface FormTrackData {
  name: string;
  form: string;
  sections: FormSection[];
}

interface FormData {
  tracks: FormTrackData[];
}

// Base-letter → color (consistent across variants A, A', A'')
const FORM_COLORS = [
  '#3498db', '#e74c3c', '#2ecc71', '#e67e22',
  '#9b59b6', '#1abc9c', '#e91e63', '#ff9800',
  '#00bcd4', '#8bc34a', '#795548', '#607d8b',
];

function formColor(label: string): string {
  const base = label.charCodeAt(0) - 65; // 'A' = 0
  return FORM_COLORS[Math.max(0, base) % FORM_COLORS.length];
}

let formData: FormData | null = null;
let formVisible = false;
let activeFormTrackIdx = 0;

async function fetchForm(id: string): Promise<void> {
  formDivider.style.display = "";
  formSidebarLabel.style.display = "";
  formInfo.innerHTML = "";
  const spinner = makeSidebarSpinner("Analyzing form…");
  formInfo.appendChild(spinner);
  try {
    const res = await fetch(`/api/score/${id}/analysis/form`);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Form analysis failed: ${err.error}`, err.detail);
      spinner.remove();
      return;
    }
    formData = await res.json() as FormData;
    renderFormSidebar();
    updateSectionNav();
    if (formVisible) {
      renderFormLegend();
      drawFormOverlay();
    }
  } catch (e) {
    spinner.remove();
    showToast("error", "Form analysis failed", e instanceof Error ? e.message : String(e));
  }
}

function activeFormTrack(): FormTrackData | null {
  if (!formData || !formData.tracks.length) return null;
  return formData.tracks[activeFormTrackIdx] ?? formData.tracks[0];
}

function renderFormSidebar(): void {
  if (!formData || !formData.tracks.length) return;

  formDivider.style.display = "";
  formSidebarLabel.style.display = "";
  formJsonBtn.style.display = "";

  // Track selector (only when more than one track)
  if (formData.tracks.length > 1) {
    formTrackSelect.innerHTML = "";
    for (const [i, t] of formData.tracks.entries()) {
      const opt = document.createElement("option");
      opt.value = String(i);
      opt.textContent = t.name;
      formTrackSelect.appendChild(opt);
    }
    formTrackWrap.style.display = "";
  }

  renderFormInfo();
}

function renderFormInfo(): void {
  const track = activeFormTrack();
  formInfo.innerHTML = "";
  if (!track) return;

  const summary = document.createElement("p");
  summary.style.cssText = "padding:0 10px 4px;font-size:0.74rem;color:#777;";
  summary.textContent = track.form;
  formInfo.appendChild(summary);

  // Deduplicate: one item per unique label (first occurrence)
  const seen = new Set<string>();
  for (const sec of track.sections) {
    if (seen.has(sec.label)) continue;
    seen.add(sec.label);

    const color = formColor(sec.label);
    const item = document.createElement("div");
    item.className = "form-section-item";

    const swatch = document.createElement("span");
    swatch.className = "form-swatch";
    swatch.style.background = color;

    const occurrences = track.sections.filter(s => s.label === sec.label);
    const rangeStr = occurrences.map(s => `${s.bar_start}–${s.bar_end}`).join(", ");

    const lbl = document.createElement("span");
    lbl.title = rangeStr;
    lbl.textContent = `${sec.label}  ${rangeStr}`;

    item.append(swatch, lbl);
    formInfo.appendChild(item);
  }
}

function renderFormLegend(): void {
  const track = activeFormTrack();
  formLegend.innerHTML = "";
  if (!track) {
    formLegend.style.display = "none";
    return;
  }

  formLegend.style.display = "";
  for (const sec of track.sections) {
    const color = formColor(sec.label);
    const badge = document.createElement("span");
    badge.className = "form-badge";
    badge.style.background = color;

    const lbl = document.createElement("span");
    lbl.textContent = sec.name ? `${sec.name} (${sec.label})` : sec.label;

    const bars = document.createElement("span");
    bars.className = "badge-bars";
    bars.textContent = `${sec.bar_start}–${sec.bar_end}`;

    badge.append(lbl, bars);
    formLegend.appendChild(badge);
  }
}

// Band = one colored rectangle on one rendered line
interface FormBand {
  x: number;
  y: number;
  w: number;
  h: number;
  label: string;
  firstOfSection: boolean;
}

function buildFormBands(
  sections: FormSection[],
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  boundsMap: Map<number, any>,
): FormBand[] {
  const bands: FormBand[] = [];

  for (const sec of sections) {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    let cur: { x: number; y: number; w: number; h: number } | null = null;
    let isFirstBand = true;

    for (let idx = sec.bar_start - 1; idx < sec.bar_end; idx++) {
      const mb = boundsMap.get(idx);
      if (!mb) continue;
      const rb = mb.realBounds;
      if (!rb) continue;

      const lineBreak: boolean = mb.isFirstOfLine === true && idx !== sec.bar_start - 1;

      if (cur === null || lineBreak) {
        if (cur !== null) {
          bands.push({ ...cur, label: sec.label, firstOfSection: isFirstBand });
          isFirstBand = false;
        }
        cur = { x: rb.x, y: rb.y, w: rb.w, h: rb.h };
      } else {
        const right = Math.max(cur.x + cur.w, rb.x + rb.w);
        const bottom = Math.max(cur.y + cur.h, rb.y + rb.h);
        cur.w = right - cur.x;
        cur.h = bottom - cur.y;
      }
    }

    if (cur !== null) {
      bands.push({ ...cur, label: sec.label, firstOfSection: isFirstBand });
    }
  }

  return bands;
}

function drawFormOverlay(): void {
  removeFormOverlay();
  const track = activeFormTrack();
  if (!track || !track.sections.length) return;

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const boundsLookup = (api as any).renderer?.boundsLookup;
  if (!boundsLookup) return;

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const masterBars: any[] = (boundsLookup.staffSystems ?? []).flatMap((ss: any) => ss.bars ?? []);
  if (!masterBars.length) return;

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const boundsMap = new Map<number, any>();
  for (const mb of masterBars) {
    const idx: number = mb.masterBar?.index ?? -1;
    if (idx >= 0) boundsMap.set(idx, mb);
  }

  let maxY = 0, maxX = 0;
  for (const mb of masterBars) {
    const rb = mb.realBounds;
    if (rb) { maxY = Math.max(maxY, rb.y + rb.h); maxX = Math.max(maxX, rb.x + rb.w); }
  }

  const svgNS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(svgNS, "svg");
  svg.id = "form-overlay";
  svg.setAttribute("width", String(maxX + 20));
  svg.setAttribute("height", String(maxY + 20));

  const bands = buildFormBands(track.sections, boundsMap);

  for (const band of bands) {
    const color = formColor(band.label);
    const hex = color;

    // Translucent fill band
    const rect = document.createElementNS(svgNS, "rect");
    rect.setAttribute("x", String(band.x));
    rect.setAttribute("y", String(band.y));
    rect.setAttribute("width", String(band.w));
    rect.setAttribute("height", String(band.h));
    rect.setAttribute("fill", hex);
    rect.setAttribute("opacity", "0.12");
    svg.appendChild(rect);

    // Top border line to mark the section
    const line = document.createElementNS(svgNS, "line");
    line.setAttribute("x1", String(band.x));
    line.setAttribute("y1", String(band.y));
    line.setAttribute("x2", String(band.x + band.w));
    line.setAttribute("y2", String(band.y));
    line.setAttribute("stroke", hex);
    line.setAttribute("stroke-width", "2");
    line.setAttribute("opacity", "0.7");
    svg.appendChild(line);

    // Label badge on the first band of each section only
    if (band.firstOfSection) {
      const badgeH = 14;
      const badgePad = 5;

      const labelText = band.label;
      const badgeW = labelText.length * 7 + badgePad * 2;

      const badgeRect = document.createElementNS(svgNS, "rect");
      badgeRect.setAttribute("x", String(band.x + 2));
      badgeRect.setAttribute("y", String(band.y + 2));
      badgeRect.setAttribute("width", String(badgeW));
      badgeRect.setAttribute("height", String(badgeH));
      badgeRect.setAttribute("rx", "2");
      badgeRect.setAttribute("fill", hex);
      badgeRect.setAttribute("opacity", "0.85");
      svg.appendChild(badgeRect);

      const text = document.createElementNS(svgNS, "text");
      text.setAttribute("x", String(band.x + 2 + badgePad));
      text.setAttribute("y", String(band.y + 2 + badgeH - 3));
      text.setAttribute("fill", "#fff");
      text.setAttribute("font-size", "10");
      text.setAttribute("font-weight", "bold");
      text.setAttribute("font-family", "system-ui,sans-serif");
      text.textContent = labelText;
      svg.appendChild(text);
    }
  }

  atContainer.style.position = "relative";
  atContainer.appendChild(svg);
}

function removeFormOverlay(): void {
  document.getElementById("form-overlay")?.remove();
}

// ── Fingering analysis state ──────────────────────────────────────────────────

interface FindAssignment {
  string: number;
  fret: number;
  finger: number;
  role: string;
  position_shift: boolean;
}

interface FindData {
  tracks: Array<{
    name: string;
    measures: Array<{ measure: number; assignments: FindAssignment[] }>;
  }>;
}

// index 0 unused; 1=index(blue), 2=middle(green), 3=ring(orange), 4=pinky(red)
const FIND_COLORS = ["", "#3498db", "#2ecc71", "#e67e22", "#e74c3c"];
const FIND_NAMES  = ["", "Index", "Middle", "Ring", "Pinky"];

let fingeringData: FindData | null = null;
let fingeringVisible = false;
// trackIdx → measureNum(1-based) → `string:fret` → assignment
let fingeringLookup: Map<number, Map<number, Map<string, FindAssignment>>> = new Map();

async function fetchFingering(id: string): Promise<void> {
  findDivider.style.display = "";
  findLabel.style.display = "";
  findInfo.innerHTML = "";
  const spinner = makeSidebarSpinner("Analyzing fingering…");
  findInfo.appendChild(spinner);
  try {
    const res = await fetch(`/api/score/${id}/analysis/fingering`);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Fingering analysis failed: ${err.error}`, err.detail);
      spinner.remove();
      return;
    }
    fingeringData = await res.json() as FindData;
    buildFingeringLookup();
    renderFindInfo();
    if (fingeringVisible) drawFingeringOverlay();
  } catch (e) {
    spinner.remove();
    showToast("error", "Fingering analysis failed", e instanceof Error ? e.message : String(e));
  }
}

function buildFingeringLookup(): void {
  fingeringLookup.clear();
  if (!fingeringData) return;
  fingeringData.tracks.forEach((track, trackIdx) => {
    const measMap = new Map<number, Map<string, FindAssignment>>();
    for (const m of track.measures) {
      const noteMap = new Map<string, FindAssignment>();
      for (const a of m.assignments) {
        noteMap.set(`${a.string}:${a.fret}`, a);
      }
      measMap.set(m.measure, noteMap);
    }
    fingeringLookup.set(trackIdx, measMap);
  });
}

function renderFindInfo(): void {
  if (!fingeringData) return;
  const hasData = fingeringData.tracks.some(t => t.measures.length > 0);
  if (!hasData) return;

  findDivider.style.display = "";
  findLabel.style.display = "";
  findInfo.innerHTML = "";
  findJsonBtn.style.display = "";

  for (let f = 1; f <= 4; f++) {
    const item = document.createElement("div");
    item.className = "form-section-item";
    const swatch = document.createElement("span");
    swatch.className = "form-swatch";
    swatch.style.background = FIND_COLORS[f];
    const lbl = document.createElement("span");
    lbl.textContent = FIND_NAMES[f];
    item.append(swatch, lbl);
    findInfo.appendChild(item);
  }
}

function drawFingeringOverlay(): void {
  removeFingeringOverlay();
  if (!fingeringData) return;

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const boundsLookup = (api as any).renderer?.boundsLookup;
  if (!boundsLookup) return;

  const svgNS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(svgNS, "svg");
  svg.id = "fingering-overlay";

  let maxY = 0, maxX = 0;

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const staffSystems: any[] = boundsLookup.staffSystems ?? [];
  for (const ss of staffSystems) {
    for (const mb of (ss.bars ?? []) as any[]) {
      const measureNum: number = (mb.masterBar?.index ?? 0) + 1;
      for (const barBounds of (mb.bars ?? []) as any[]) {
        const rb = barBounds.realBounds;
        if (rb) {
          maxY = Math.max(maxY, rb.y + rb.h);
          maxX = Math.max(maxX, rb.x + rb.w);
        }
        for (const beatBounds of (barBounds.beats ?? []) as any[]) {
          const notes: any[] = beatBounds.notes ?? [];
          for (const nb of notes) {
            const note = nb.note;
            if (!note) continue;
            const trackIdx: number = note.voice?.bar?.track?.index ?? 0;
            const string: number = note.string ?? 0;
            const fret: number = note.fret ?? 0;
            const assignment = fingeringLookup.get(trackIdx)?.get(measureNum)?.get(`${string}:${fret}`);
            if (!assignment) continue;

            const hb = nb.noteHeadBounds;
            if (!hb) continue;

            const cx = hb.x + hb.w / 2;
            const cy = hb.y + hb.h / 2;
            const r = 6;
            const color = FIND_COLORS[assignment.finger] ?? "#888";
            maxY = Math.max(maxY, cy + r + 2);
            maxX = Math.max(maxX, cx + r + 2);

            const isBarre = assignment.role !== "single";

            const circle = document.createElementNS(svgNS, "circle");
            circle.setAttribute("cx", String(cx));
            circle.setAttribute("cy", String(cy));
            circle.setAttribute("r", String(r));
            circle.setAttribute("fill", color);
            circle.setAttribute("opacity", isBarre ? "0.55" : "0.80");
            if (isBarre) {
              circle.setAttribute("stroke", color);
              circle.setAttribute("stroke-width", "1.5");
            }
            svg.appendChild(circle);

            const text = document.createElementNS(svgNS, "text");
            text.setAttribute("x", String(cx));
            text.setAttribute("y", String(cy + 1));
            text.setAttribute("fill", "#fff");
            text.setAttribute("font-size", "8");
            text.setAttribute("font-weight", "bold");
            text.setAttribute("font-family", "system-ui,sans-serif");
            text.setAttribute("text-anchor", "middle");
            text.setAttribute("dominant-baseline", "middle");
            text.textContent = String(assignment.finger);
            svg.appendChild(text);
          }
        }
      }
    }
  }

  svg.setAttribute("width",  String(maxX + 20));
  svg.setAttribute("height", String(maxY + 20));
  atContainer.style.position = "relative";
  atContainer.appendChild(svg);
}

function removeFingeringOverlay(): void {
  document.getElementById("fingering-overlay")?.remove();
}

// ── File loading ──────────────────────────────────────────────────────────────
async function uploadFile(file: File): Promise<void> {
  const form = new FormData();
  form.append("file", file);

  showLoading(`Parsing ${file.name}…`);
  try {
    const res = await fetch("/api/score/upload", { method: "POST", body: form });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Upload failed: ${err.error}`, err.detail);
      return;
    }
    const { id, name } = await res.json() as { id: string; name: string };
    showToast("success", "File loaded", name);
    loadScore(id);
  } catch (e) {
    showToast("error", "Upload failed", e instanceof Error ? e.message : String(e));
  } finally {
    hideLoading();
  }
}

function loadScore(id: string): void {
  currentScoreId = id;
  currentFileName = null;
  currentScorePath = null;
  updateSaveasLinks();
  // Reset repeats state
  repeatsData = null;
  removeRepeatsOverlay();
  repeatsInfo.innerHTML = "";
  expandSeqBtn.style.display = "none";
  sequenceList.style.display = "none";
  sequenceExpanded = false;
  repeatsDivider.style.display = "none";
  repeatsLabel.style.display = "none";
  repeatsJsonBtn.style.display = "none";
  // Reset form state
  formData = null;
  activeFormTrackIdx = 0;
  removeFormOverlay();
  formLegend.style.display = "none";
  formLegend.innerHTML = "";
  formInfo.innerHTML = "";
  formTrackWrap.style.display = "none";
  formDivider.style.display = "none";
  formSidebarLabel.style.display = "none";
  formJsonBtn.style.display = "none";
  // Reset markers state
  markersData = [];
  markersDivider.style.display = "none";
  markersLabel.style.display = "none";
  markersSearchWrap.style.display = "none";
  markersSearch.value = "";
  markersList.innerHTML = "";
  // Reset section nav
  currentMeasure = 1;
  updateSectionNav();
  // Reset transport until the new score is parsed
  scoreReady = false;
  updateTransportButtons();
  updateScoreStar();
  setTransportPosition(EMPTY_POSITION_TEXT);
  setTransportTime("");
  // A loop range belongs to the previous score; looping/tempo are kept.
  cancelLoopSelection();
  api.playbackRange = null;
  showLoopRange(null);
  loopSetBtn.disabled = true;
  // Reset fingering state
  fingeringData = null;
  fingeringLookup.clear();
  removeFingeringOverlay();
  findInfo.innerHTML = "";
  findDivider.style.display = "none";
  findLabel.style.display = "none";
  findJsonBtn.style.display = "none";
  const url = new URL(location.href);
  url.searchParams.set("id", id);
  history.replaceState(null, "", url.toString());
  saveasSvgBtn.disabled = true;
  saveasSvgBtn.title = "Render must complete before export";
  api.load(`/api/score/${id}/raw`);
}

// ── scoreLoaded ───────────────────────────────────────────────────────────────
api.scoreLoaded.on((score) => {
  placeholder.style.display = "none";

  const title = score.title || "Guitar Score Viewer";
  document.title = title;
  scoreTitle.textContent = title;

  // Open sidebar on first load so the user sees the track list.
  if (!sidebar.classList.contains("open")) {
    sidebar.classList.add("open");
    sidebarToggle.textContent = "‹ Tracks";
  }

  buildTrackList(score.tracks as Array<{ name: string }>);

  // Audio-sync diagnostics: which player mode alphaTab picked and whether the
  // GP file carried an embedded backing track + sync points.
  const flat = (score as unknown as { exportFlatSyncPoints?: () => unknown[] })
    .exportFlatSyncPoints?.() ?? [];
  const backing = (score as unknown as { backingTrack?: { rawAudioFile?: unknown } })
    .backingTrack?.rawAudioFile;
  const diag = {
    playerMode: (api as unknown as { playerMode?: unknown }).playerMode,
    backingTrack: backing ? (backing as Uint8Array).length : 0,
    syncPoints: flat.length,
  };
  console.info("[score]", diag);
  (window as unknown as Record<string, unknown>).__scoreDiag = diag;
  scoreReady = true;
  scoreHasBackingTrack = diag.backingTrack > 0;
  updateTransportButtons();
  setTransportPosition(formatPosition({ bar: 1, beat: 1, beatsPerBar: 1 }));
  loopSetBtn.disabled = false;
  updateTempoBpm();
  // alphaTab creates the player right after this event; hook it next tick
  // (the worker boots asynchronously, so no SoundFont failure can be missed).
  setTimeout(hookSoundFontFailure, 0);

  if (currentScoreId) {
    void fetchRepeats(currentScoreId);
    void fetchForm(currentScoreId);
    void fetchFingering(currentScoreId);
    void fetchScoreInfo(currentScoreId);
  }
});

// ── postRenderFinished — redraw overlays after each render ───────────────────
api.postRenderFinished.on(() => {
  if (repeatsVisible) drawRepeatsOverlay();
  if (formVisible) drawFormOverlay();
  if (fingeringVisible) drawFingeringOverlay();
  saveasSvgBtn.disabled = false;
  saveasSvgBtn.title = "Download score as SVG";
});

// ── Track selector ────────────────────────────────────────────────────────────
let singleSelect = false;
/** The current score's track indicators from `/info` (10.1); empty until
 * they arrive. */
let trackInfos: TrackInfo[] = [];
const PREF_HIDE_EMPTY_TRACKS = "hideEmptyTracks";

function buildTrackList(tracks: Array<{ name: string }>): void {
  trackList.innerHTML = "";
  trackInfos = [];
  // A new score model: the previous one's projections are gone with it.
  lyricSources.clear();
  lyricOriginals.clear();
  tracks.forEach((track, i) => {
    const label = document.createElement("label");
    label.className = "track-item";
    label.dataset.index = String(i);

    const cb = document.createElement("input");
    cb.type = "checkbox";
    cb.checked = true;
    cb.dataset.index = String(i);
    cb.addEventListener("change", () => applyTrackSelection(cb));

    const body = document.createElement("div");
    body.className = "track-body";
    const head = document.createElement("div");
    head.className = "track-head";
    const name = document.createElement("span");
    name.className = "track-name";
    name.textContent = track.name;
    name.title = track.name;
    head.append(name);
    body.append(head);

    label.append(cb, body);
    trackList.appendChild(label);
  });
}

/** Add the 10.1 indicators (icons, occupancy strip) to the track list once
 * the score's info is in. */
function decorateTrackList(): void {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const measureCount: number = ((api.score as any)?.masterBars ?? []).length;
  trackList.querySelectorAll<HTMLLabelElement>(".track-item").forEach((item) => {
    const info = infoForTrack(trackInfos, parseInt(item.dataset.index ?? "-1", 10));
    const head = item.querySelector<HTMLDivElement>(".track-head");
    const body = item.querySelector<HTMLDivElement>(".track-body");
    if (!info || !head || !body) return;
    item.querySelector(".track-icons")?.remove();
    item.querySelector(".track-strip")?.remove();

    const icons = document.createElement("span");
    icons.className = "track-icons";
    for (const icon of trackIcons(info)) {
      const glyph = document.createElement("span");
      glyph.className = `track-icon track-icon-${icon.kind}`;
      glyph.textContent = icon.glyph;
      glyph.title = icon.title;
      glyph.setAttribute("aria-label", icon.title);
      icons.append(glyph);
    }
    head.append(icons);

    const strip = document.createElement("div");
    strip.className = "track-strip";
    strip.title = stripTitle(info, measureCount);
    strip.setAttribute("role", "button");
    strip.setAttribute("aria-label", `${info.name}: ${strip.title}. Click to jump to a bar.`);
    for (const segment of occupancySegments(info.occupancy, measureCount)) {
      const fill = document.createElement("span");
      fill.className = "track-strip-fill";
      fill.style.left = `${segment.left}%`;
      fill.style.width = `${segment.width}%`;
      strip.append(fill);
    }
    strip.addEventListener("click", (event) => {
      // Inside the <label>: don't toggle the track's checkbox.
      event.preventDefault();
      event.stopPropagation();
      const bounds = strip.getBoundingClientRect();
      if (bounds.width <= 0) return;
      jumpToMeasure(measureAtFraction((event.clientX - bounds.left) / bounds.width, measureCount));
    });
    body.append(strip);

    item.querySelector(".track-lyrics")?.remove();
    if (showsLyricsControl(info, trackInfos)) body.append(buildLyricsControl(info));
  });
  applyHideEmptyTracks();
  restoreLyricChoices();
}

// ── Lyrics from another track (10.2) ──────────────────────────────────────────
/** The current score's file name (from `/info`): the key of its remembered
 * lyrics choices; `null` until it arrives. */
let currentFileName: string | null = null;
/** Target track index → the track whose lyrics it shows. */
const lyricSources = new Map<number, number>();
/** Target track index → its own lyrics, kept while another's are shown. */
const lyricOriginals = new Map<number, BarLyrics>();
const LYRICS_CONTROL_TITLE = "Show another track's lyrics on this one";

/** A track's lyric beats as drawn now: voice 1 of its first staff, bar by
 * bar (where Guitar Pro keeps lyrics). */
function lyricBars(trackIndex: number): LyricBar[] {
  const staff = api.score?.tracks[trackIndex]?.staves[0];
  return staff ? staff.bars.map((bar) => bar.voices[0]?.beats ?? []) : [];
}

/** A source track's own lyrics, even while it shows another track's. */
function sourceLyricBars(trackIndex: number): LyricBar[] {
  const bars = lyricBars(trackIndex);
  const own = lyricOriginals.get(trackIndex);
  return own ? withLyrics(bars, own) : bars;
}

/** Show `source`'s lyrics on `target`, or with `null` its own again (the
 * kept copy, exactly). Returns what was copied; doesn't render. */
function setLyricsSource(target: number, source: number | null): ProjectionStats | null {
  const bars = lyricBars(target);
  const own = lyricOriginals.get(target);
  if (source === null) {
    if (own) writeLyrics(bars, own);
    lyricOriginals.delete(target);
    lyricSources.delete(target);
    return null;
  }
  if (!own) lyricOriginals.set(target, snapshotLyrics(bars));
  const projection = projectLyrics(sourceLyricBars(source), bars);
  writeLyrics(bars, projection.lyrics);
  lyricSources.set(target, source);
  return projection.stats;
}

/** Apply a choice and reflect it on its select: the summary as tooltip, and
 * a notice when syllables were merged or dropped (or none found). */
function applyLyricsChoice(target: number, source: number | null, select: HTMLSelectElement): void {
  const stats = setLyricsSource(target, source);
  if (source === null || !stats) {
    select.title = LYRICS_CONTROL_TITLE;
    return;
  }
  const name = infoForTrack(trackInfos, source)?.name ?? `Track ${source + 1}`;
  const summary = projectionSummary(name, stats);
  select.title = summary;
  if (needsNotice(stats)) showToast("info", summary);
}

/** The "🎤 from [none ▾]" row under a track. */
function buildLyricsControl(info: TrackInfo): HTMLElement {
  const row = document.createElement("div");
  row.className = "track-lyrics";
  const caption = document.createElement("span");
  caption.className = "track-lyrics-caption";
  caption.textContent = "🎤 from";
  const select = document.createElement("select");
  select.className = "track-lyrics-select";
  select.dataset.index = String(info.index);
  select.setAttribute("aria-label", `${info.name}: show lyrics from another track`);
  select.append(new Option("none", ""));
  for (const source of lyricSourcesFor(trackInfos, info.index)) {
    select.append(new Option(source.name, String(source.index)));
  }
  select.value = String(lyricSources.get(info.index) ?? "");
  select.title = LYRICS_CONTROL_TITLE;
  select.addEventListener("change", () => {
    const source = select.value === "" ? null : parseInt(select.value, 10);
    applyLyricsChoice(info.index, source, select);
    if (currentFileName) saveLyricChoice(browserStorage(), currentFileName, info.index, source);
    api.render();
  });
  // Inside the <label>: a click beside the select mustn't toggle the
  // track's checkbox (one on the select doesn't).
  row.addEventListener("click", (event) => {
    if (event.target !== select) event.preventDefault();
  });
  row.append(caption, select);
  return row;
}

/** Re-apply this file's remembered choices that still make sense. */
function restoreLyricChoices(): void {
  if (!currentFileName) return;
  let applied = false;
  for (const [target, source] of loadLyricChoices(browserStorage(), currentFileName)) {
    if (lyricSources.has(target)) continue;
    if (!lyricSourcesFor(trackInfos, target).some((info) => info.index === source)) continue;
    const select = trackList.querySelector<HTMLSelectElement>(
      `.track-lyrics-select[data-index="${target}"]`,
    );
    if (!select) continue;
    select.value = String(source);
    applyLyricsChoice(target, source, select);
    applied = true;
  }
  if (applied) api.render();
}

/** "Hide empty tracks": list only the tracks that play something. */
function applyHideEmptyTracks(): void {
  trackList.querySelectorAll<HTMLLabelElement>(".track-item").forEach((item) => {
    const info = infoForTrack(trackInfos, parseInt(item.dataset.index ?? "-1", 10));
    item.hidden = hideEmptyTracks.checked && info !== undefined && isEmptyTrack(info);
  });
}

hideEmptyTracks.checked = loadFlag(browserStorage(), PREF_HIDE_EMPTY_TRACKS, false);
hideEmptyTracks.addEventListener("change", () => {
  saveFlag(browserStorage(), PREF_HIDE_EMPTY_TRACKS, hideEmptyTracks.checked);
  applyHideEmptyTracks();
});

function applyTrackSelection(changed: HTMLInputElement): void {
  const score = api.score;
  if (!score) return;

  if (singleSelect && changed.checked) {
    // Behave like a radio: uncheck siblings.
    trackList
      .querySelectorAll<HTMLInputElement>("input[type=checkbox]")
      .forEach((cb) => { if (cb !== changed) cb.checked = false; });
  }

  const selected = Array.from(
    trackList.querySelectorAll<HTMLInputElement>("input[type=checkbox]:checked")
  ).map((cb) => parseInt(cb.dataset.index ?? "0"));

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  api.renderTracks((score as any).tracks.filter((_: unknown, i: number) => selected.includes(i)));
}

// Track-mode radio: "all" | "current"
document.querySelectorAll<HTMLInputElement>('input[name="track-mode"]').forEach((radio) => {
  radio.addEventListener("change", () => {
    singleSelect = radio.value === "current";
    if (radio.value === "all") {
      const score = api.score;
      trackList
        .querySelectorAll<HTMLInputElement>("input[type=checkbox]")
        .forEach((cb) => { cb.checked = true; });
      if (score) api.renderTracks((score as any).tracks);
    }
  });
});

// ── Sidebar toggle ────────────────────────────────────────────────────────────
sidebarToggle.addEventListener("click", () => {
  sidebar.classList.toggle("open");
  sidebarToggle.textContent = sidebar.classList.contains("open") ? "‹ Tracks" : "Tracks ›";
});

// ── File input ────────────────────────────────────────────────────────────────
fileInput.addEventListener("change", () => {
  const file = fileInput.files?.[0];
  if (file) void uploadFile(file);
  fileInput.value = ""; // allow re-selecting the same file
});

// ── Drag and drop ─────────────────────────────────────────────────────────────
scoreContainer.addEventListener("dragover", (e) => {
  e.preventDefault();
  scoreContainer.classList.add("drag-over");
});
scoreContainer.addEventListener("dragleave", () =>
  scoreContainer.classList.remove("drag-over")
);
scoreContainer.addEventListener("drop", (e) => {
  e.preventDefault();
  scoreContainer.classList.remove("drag-over");
  const file = e.dataTransfer?.files[0];
  if (file) void uploadFile(file);
});

// ── Rendering mode buttons ────────────────────────────────────────────────────
document.querySelectorAll<HTMLButtonElement>(".mode-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    const mode = btn.dataset.mode ?? "notation-tab";
    localStorage.setItem(PREF_MODE, mode);
    document.querySelectorAll(".mode-btn").forEach((b) => b.classList.remove("active"));
    btn.classList.add("active");
    api.settings.display.staveProfile =
      staveProfileMap[mode] ?? alphaTab.StaveProfile.ScoreTab;
    api.updateSettings();
    api.render();
  });
});

// ── Layout buttons ────────────────────────────────────────────────────────────
document.querySelectorAll<HTMLButtonElement>(".layout-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    const layout = btn.dataset.layout ?? "page";
    localStorage.setItem(PREF_LAYOUT, layout);
    document.querySelectorAll(".layout-btn").forEach((b) => b.classList.remove("active"));
    btn.classList.add("active");
    api.settings.display.layoutMode =
      layoutModeMap[layout] ?? alphaTab.LayoutMode.Page;
    api.updateSettings();
    api.render();
  });
});

// ── Zoom ──────────────────────────────────────────────────────────────────────
const ZOOM_MIN = 50;
const ZOOM_MAX = 200;
const ZOOM_STEP = 10;

function setZoomPct(pct: number): void {
  const clamped = Math.max(ZOOM_MIN, Math.min(ZOOM_MAX, Math.round(pct)));
  const scale = clamped / 100;
  zoomSlider.value = String(clamped);
  zoomValue.textContent = `${clamped}%`;
  localStorage.setItem(PREF_SCALE, String(scale));
  api.settings.display.scale = scale;
  api.updateSettings();
  api.render();
}

function currentZoomPct(): number {
  return parseInt(zoomSlider.value, 10) || 100;
}

zoomSlider.addEventListener("input", () => setZoomPct(parseInt(zoomSlider.value, 10)));

// ── Print ─────────────────────────────────────────────────────────────────────
document.getElementById("print-btn")!.addEventListener("click", () => window.print());

// ── Measure cursor (status bar) ───────────────────────────────────────────────
let currentMeasure = 1;

api.beatMouseDown.on((beat) => {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const bar = (beat as any)?.voice?.bar;
  if (bar !== undefined) {
    currentMeasure = (bar.index as number) + 1;
    statusBar.textContent = `Measure ${currentMeasure}`;
    updateSectionNav();
  }
  // Clicking a beat also moves the playback cursor there.
  if (beat) showBeatPosition(beat);
});

// ── Repeats toggle ────────────────────────────────────────────────────────────
repeatsBtn.addEventListener("click", () => {
  repeatsVisible = !repeatsVisible;
  repeatsBtn.classList.toggle("active", repeatsVisible);
  if (repeatsVisible) {
    drawRepeatsOverlay();
  } else {
    removeRepeatsOverlay();
  }
});

// ── Form toggle ───────────────────────────────────────────────────────────────
formBtn.addEventListener("click", () => {
  formVisible = !formVisible;
  formBtn.classList.toggle("active", formVisible);
  if (formVisible) {
    renderFormLegend();
    drawFormOverlay();
  } else {
    formLegend.style.display = "none";
    removeFormOverlay();
  }
});

// ── Form track selector ───────────────────────────────────────────────────────
formTrackSelect.addEventListener("change", () => {
  activeFormTrackIdx = parseInt(formTrackSelect.value);
  renderFormInfo();
  updateSectionNav();
  if (formVisible) {
    renderFormLegend();
    drawFormOverlay();
  }
});

// ── Expand sequence ───────────────────────────────────────────────────────────
expandSeqBtn.addEventListener("click", () => {
  sequenceExpanded = !sequenceExpanded;
  if (sequenceExpanded) {
    renderSequence();
    sequenceList.style.display = "";
    expandSeqBtn.textContent = "Hide sequence";
  } else {
    sequenceList.style.display = "none";
    expandSeqBtn.textContent = "Show sequence";
  }
});

// ── Fingering toggle ──────────────────────────────────────────────────────────
findBtn.addEventListener("click", () => {
  fingeringVisible = !fingeringVisible;
  findBtn.classList.toggle("active", fingeringVisible);
  if (fingeringVisible) {
    drawFingeringOverlay();
  } else {
    removeFingeringOverlay();
  }
});

// ── Marker search ─────────────────────────────────────────────────────────────

interface MarkerInfo {
  measure: number;
  title: string;
}

let markersData: MarkerInfo[] = [];

/** Score info: the markers (6.3) and the tracks' content indicators (10.1). */
async function fetchScoreInfo(id: string): Promise<void> {
  try {
    const res = await fetch(`/api/score/${id}/info`);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Score info failed: ${err.error}`, err.detail);
      return;
    }
    const info = await res.json() as {
      file_name?: string;
      path?: string | null;
      favorite?: boolean;
      markers?: MarkerInfo[];
      tracks?: TrackInfo[];
    };
    // A score loaded meanwhile has its own info coming.
    if (id !== currentScoreId) return;
    markersData = info.markers ?? [];
    renderMarkersList("");
    currentFileName = info.file_name ?? null;
    currentScorePath = info.path ?? null;
    if (currentScorePath) favoritePaths = withFavorite(favoritePaths, currentScorePath, info.favorite === true);
    updateScoreStar();
    trackInfos = info.tracks ?? [];
    decorateTrackList();
  } catch (e) {
    showToast("error", "Score info failed", e instanceof Error ? e.message : String(e));
  }
}

function renderMarkersList(filter: string): void {
  markersList.innerHTML = "";

  if (!markersData.length) {
    markersDivider.style.display = "none";
    markersLabel.style.display = "none";
    markersSearchWrap.style.display = "none";
    return;
  }

  markersDivider.style.display = "";
  markersLabel.style.display = "";
  markersSearchWrap.style.display = "";

  const lf = filter.toLowerCase();
  const visible = lf
    ? markersData.filter(
        (m) => m.title.toLowerCase().includes(lf) || String(m.measure).includes(lf),
      )
    : markersData;

  if (!visible.length) {
    const p = document.createElement("p");
    p.style.cssText = "padding:4px 10px;font-size:0.74rem;color:#666;";
    p.textContent = "No match";
    markersList.appendChild(p);
    return;
  }

  for (const marker of visible) {
    const item = document.createElement("button");
    item.className = "marker-item";

    const bar = document.createElement("span");
    bar.className = "marker-bar";
    bar.textContent = String(marker.measure);

    const title = document.createElement("span");
    title.className = "marker-title";
    title.textContent = marker.title;
    title.title = marker.title;

    item.append(bar, title);
    item.addEventListener("click", () => jumpToMeasure(marker.measure));
    markersList.appendChild(item);
  }
}

markersSearch.addEventListener("input", () => renderMarkersList(markersSearch.value));

// ── Section navigation ────────────────────────────────────────────────────────
const sectionNav       = document.getElementById("section-nav")!;
const prevSectionBtn   = document.getElementById("prev-section-btn") as HTMLButtonElement;
const sectionIndicator = document.getElementById("section-indicator")!;
const nextSectionBtn   = document.getElementById("next-section-btn") as HTMLButtonElement;

function findSectionIndex(measure: number): number {
  const sections = activeFormTrack()?.sections ?? [];
  return sections.findIndex((s) => measure >= s.bar_start && measure <= s.bar_end);
}

function updateSectionNav(): void {
  const sections = activeFormTrack()?.sections ?? [];
  if (!sections.length) {
    sectionNav.classList.remove("visible");
    return;
  }
  sectionNav.classList.add("visible");

  const idx = findSectionIndex(currentMeasure);
  sectionIndicator.textContent = idx >= 0 ? sections[idx].label : "–";
  sectionIndicator.title = idx >= 0
    ? `${sections[idx].label}: bars ${sections[idx].bar_start}–${sections[idx].bar_end}`
    : "";

  prevSectionBtn.disabled = idx <= 0;
  nextSectionBtn.disabled = idx < 0 || idx >= sections.length - 1;
}

function prevSection(): void {
  const sections = activeFormTrack()?.sections ?? [];
  const idx = findSectionIndex(currentMeasure);
  if (idx > 0) jumpToMeasure(sections[idx - 1].bar_start);
}

function nextSection(): void {
  const sections = activeFormTrack()?.sections ?? [];
  const idx = findSectionIndex(currentMeasure);
  if (idx >= 0 && idx < sections.length - 1) jumpToMeasure(sections[idx + 1].bar_start);
}

prevSectionBtn.addEventListener("click", prevSection);
nextSectionBtn.addEventListener("click", nextSection);

// ── Jump-to-measure ───────────────────────────────────────────────────────────
const jumpDialog = document.getElementById("jump-dialog")!;
const jumpInput  = document.getElementById("jump-input") as HTMLInputElement;
const jumpHint   = document.getElementById("jump-hint")!;

function openJumpDialog(): void {
  const score = api.score as unknown as { masterBars?: unknown[] } | null;
  if (!score) return;
  const total = (score.masterBars ?? []).length;
  jumpInput.max   = String(total);
  jumpInput.value = "";
  jumpHint.textContent = `1–${total}  ·  Enter · Esc`;
  jumpDialog.classList.add("visible");
  jumpInput.focus();
}

function closeJumpDialog(): void {
  jumpDialog.classList.remove("visible");
}

function jumpToMeasure(n: number): void {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const score = api.score as any;
  if (!score) return;
  const masterBars: unknown[] = score.masterBars ?? [];
  if (n < 1 || n > masterBars.length) return;

  // Set tick position (scrolls cursor when player is active; no-op when disabled)
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const barTick = (masterBars[n - 1] as any)?.start;
  if (barTick !== undefined) {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    (api as any).tickPosition = barTick;
  }

  // Scroll the score container to the bar using rendered bounds
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const boundsLookup = (api as any).renderer?.boundsLookup;
  if (boundsLookup) {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const allBars: any[] = (boundsLookup.staffSystems ?? []).flatMap((ss: any) => ss.bars ?? []);
    const target = allBars.find((mb) => (mb.masterBar?.index ?? -1) === n - 1);
    if (target?.realBounds) {
      scoreContainer.scrollTo({ top: Math.max(0, target.realBounds.y - 32), behavior: "smooth" });
    }
  }
}

jumpInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    const n = parseInt(jumpInput.value, 10);
    if (!isNaN(n)) jumpToMeasure(n);
    closeJumpDialog();
    e.preventDefault();
  } else if (e.key === "Escape") {
    closeJumpDialog();
    e.preventDefault();
  }
});

// Close when clicking outside the dialog
jumpDialog.addEventListener("mousedown", (e) => e.stopPropagation());
document.addEventListener("mousedown", () => {
  if (jumpDialog.classList.contains("visible")) closeJumpDialog();
});

// ── Global keyboard shortcuts (Part 9.3) ─────────────────────────────────────

const MODE_CYCLE = ["notation-tab", "notation", "tab"] as const;

/** Cycle through rendering modes: N+T → Notation → Tab → N+T. */
function cycleRenderingMode(): void {
  const current = localStorage.getItem(PREF_MODE) ?? "notation-tab";
  const idx = MODE_CYCLE.indexOf(current as typeof MODE_CYCLE[number]);
  const next = MODE_CYCLE[(idx + 1) % MODE_CYCLE.length];
  const btn = document.querySelector<HTMLButtonElement>(`.mode-btn[data-mode="${next}"]`);
  btn?.click();
}

/** Fire a click on the button that owns a given overlay toggle. */
function toggleRepeatsOverlay(): void { repeatsBtn.click(); }
function toggleFingeringOverlay(): void { findBtn.click(); }

/** Space / Escape and the toolbar buttons. alphaTab ignores these until the
 * player is ready for playback; the guard covers a missing player. */
function tryPlayPause(): void {
  try { api.playPause(); }
  catch (err) { console.warn("[transport] playPause failed", err); }
}
function tryStop(): void {
  try { api.stop(); }
  catch (err) { console.warn("[transport] stop failed", err); }
}

// ── Transport controls (Part 4.2) ────────────────────────────────────────────
playBtn.addEventListener("click", tryPlayPause);
stopBtn.addEventListener("click", tryStop);

// Player state shared with the SoundFont section below. Declared before any
// alphaTab subscription: its emitters fire handlers synchronously on `.on()`.
let scoreReady = false;
let scoreHasBackingTrack = false;
let soundFontReady = false;
let currentSoundFont: SoundFontChoice | null = null;
let playerPlaying = false;

function updateTransportButtons(): void {
  const view = transportView({
    scoreReady,
    hasBackingTrack: scoreHasBackingTrack,
    soundFontReady,
    soundFontLabel: currentSoundFont?.label ?? null,
    playing: playerPlaying,
  });
  playBtn.disabled = view.playDisabled;
  stopBtn.disabled = view.stopDisabled;
  playBtn.textContent = view.playLabel;
  playBtn.title = view.playTitle;
}

/** Only touch the DOM when the text actually changes: position events fire
 * many times per second during playback. */
function setTransportPosition(text: string): void {
  if (transportPos.textContent !== text) transportPos.textContent = text;
}
function setTransportTime(text: string): void {
  if (transportTime.textContent !== text) transportTime.textContent = text;
}

function showBeatPosition(beat: BeatLike): void {
  const position = positionOfBeat(beat);
  setTransportPosition(formatPosition(position));
  if (playerPlaying && position.bar !== currentMeasure) {
    // Keep the section navigator in step with playback.
    currentMeasure = position.bar;
    updateSectionNav();
  }
}

/** Beat under a playback tick — for updates while not playing (stop, seek),
 * when alphaTab does not fire `playedBeatChanged`. */
function beatAtTick(tick: number): BeatLike | null {
  const cache = api.tickCache;
  const tracks = api.tracks;
  if (!cache || tracks.length === 0) return null;
  const trackLookup = new Set(tracks.map((track) => track.index));
  return cache.findBeat(trackLookup, tick)?.beat ?? null;
}

api.playerStateChanged.on((e) => {
  playerPlaying = e.state === alphaTab.synth.PlayerState.Playing;
  updateTransportButtons();
});

// Fires only while playing; bar = written bar (repeats replay bar numbers).
api.playedBeatChanged.on((beat) => showBeatPosition(beat));

api.playerPositionChanged.on((e) => {
  if (!scoreReady) return;
  setTransportTime(formatElapsed(e.currentTime, e.endTime));
  if (!playerPlaying) {
    const beat = beatAtTick(e.currentTick);
    if (beat) showBeatPosition(beat);
  }
});

// ── Tempo, loop, count-in (Part 4.3) ─────────────────────────────────────────
// alphaTab's player wrapper stores speed / looping / count-in / metronome and
// re-applies them to every synth it creates, so these can be set before a
// score loads.

const PREF_COUNT_IN  = "countIn";
const PREF_METRONOME = "metronome";

let speedPct = DEFAULT_SPEED_PCT;

function setSpeedPct(pct: number): void {
  speedPct = clampSpeedPct(pct);
  api.playbackSpeed = speedFactor(speedPct);
  tempoSlider.value = String(speedPct);
  tempoValue.textContent = formatSpeed(speedPct);
  updateTempoBpm();
}

/** Effective tempo next to the slider — the score's initial tempo scaled. */
function updateTempoBpm(): void {
  tempoBpm.textContent = formatBpm(effectiveBpm(api.score?.tempo ?? 0, speedPct));
}

tempoSlider.addEventListener("input", () => setSpeedPct(parseInt(tempoSlider.value, 10)));
tempoSlider.addEventListener("dblclick", () => setSpeedPct(DEFAULT_SPEED_PCT));

/** `window.localStorage`, or `null` where even accessing it throws. */
function browserStorage(): Storage | null {
  try { return window.localStorage; } catch { return null; }
}

/** Reflect an on/off toolbar toggle (visual + accessibility state). */
function reflectToggle(button: HTMLButtonElement, enabled: boolean): void {
  button.classList.toggle("active", enabled);
  button.setAttribute("aria-pressed", String(enabled));
}

function isToggleOn(button: HTMLButtonElement): boolean {
  return button.getAttribute("aria-pressed") === "true";
}

function setLooping(enabled: boolean): void {
  api.isLooping = enabled;
  reflectToggle(loopBtn, enabled);
}

loopBtn.addEventListener("click", () => setLooping(!api.isLooping));

// Two-click bar selection. Handled on `beatMouseUp`, which alphaTab fires
// *after* its own click handling — a plain click clears the playback range
// there, so the range has to be applied afterwards to stick.
let loopSelection: LoopSelection = IDLE_SELECTION;

function setLoopSelection(selection: LoopSelection): void {
  loopSelection = selection;
  const prompt = loopSelectionPrompt(selection);
  const selecting = prompt !== null;
  loopSetBtn.classList.toggle("active", selecting);
  loopSetBtn.setAttribute("aria-pressed", String(selecting));
  scoreContainer.classList.toggle("selecting-loop", selecting);
  statusBar.textContent = prompt ?? `Measure ${currentMeasure}`;
}

/** Leave loop-selection mode. Returns whether it was active (for Escape). */
function cancelLoopSelection(): boolean {
  if (loopSelection.phase === "idle") return false;
  setLoopSelection(IDLE_SELECTION);
  return true;
}

function toggleLoopSelection(): void {
  if (cancelLoopSelection() || !api.score) return;
  setLoopSelection(beginLoopSelection());
}

loopSetBtn.addEventListener("click", toggleLoopSelection);

/** Turn a bar range into a whole-bar MIDI tick range and loop it. Setting
 * `api.playbackRange` also makes alphaTab highlight the selection. */
function applyLoopBars(range: BarRange): void {
  const score = api.score;
  const cache = api.tickCache;
  if (!score || !cache) return;
  const firstBar = score.masterBars[range.firstBar];
  const lastBar = score.masterBars[range.lastBar];
  if (!firstBar || !lastBar) return;
  const ticks = loopTickRange(
    cache.getMasterBarStart(firstBar),
    cache.getMasterBarStart(lastBar),
    lastBar.calculateDuration(),
  );
  if (!ticks) {
    showToast("error", "Cannot loop these bars",
      `${formatBarRange(range)} do not form a forward range in playback order`);
    return;
  }
  api.playbackRange = ticks;
  setLooping(true);
}

api.beatMouseUp.on((beat) => {
  if (loopSelection.phase === "idle" || !beat) return;
  const step = selectLoopBar(loopSelection, beat.voice.bar.masterBar.index);
  setLoopSelection(step.selection);
  if (step.range) applyLoopBars(step.range);
});

function showLoopRange(range: { startTick: number; endTick: number } | null): void {
  loopRange.hidden = range === null;
  if (!range) return;
  const startBeat = beatAtTick(range.startTick);
  const endBeat = beatAtTick(range.endTick);
  const bars = startBeat && endBeat
    ? orderedBarRange(startBeat.voice.bar.masterBar.index, endBeat.voice.bar.masterBar.index)
    : null;
  // A drag selection from alphaTab itself lands here too.
  loopRangeLabel.textContent = bars ? formatBarRange(bars) : "Selection";
}

api.playbackRangeChanged.on((e) => showLoopRange(e.playbackRange));

loopClearBtn.addEventListener("click", () => {
  cancelLoopSelection();
  api.playbackRange = null;
  showLoopRange(null);
});

function setCountIn(enabled: boolean): void {
  api.countInVolume = clickVolume(enabled);
  reflectToggle(countInBtn, enabled);
  saveFlag(browserStorage(), PREF_COUNT_IN, enabled);
}

countInBtn.addEventListener("click", () => setCountIn(!isToggleOn(countInBtn)));

// ── Metronome (Part 4.4) ─────────────────────────────────────────────────────
// Clicks on every beat during playback (synthesizer and backing-track modes).

function setMetronome(enabled: boolean): void {
  api.metronomeVolume = clickVolume(enabled);
  reflectToggle(metronomeBtn, enabled);
  saveFlag(browserStorage(), PREF_METRONOME, enabled);
}

function toggleMetronome(): void {
  setMetronome(!isToggleOn(metronomeBtn));
}

metronomeBtn.addEventListener("click", toggleMetronome);

setSpeedPct(DEFAULT_SPEED_PCT);
setLooping(false);
setCountIn(loadFlag(browserStorage(), PREF_COUNT_IN, false));
setMetronome(loadFlag(browserStorage(), PREF_METRONOME, false));

// ── SoundFont loading (Part 4.1) ─────────────────────────────────────────────
// Priority: user override (Settings) > server SoundFont (`--soundfont`,
// config, or ~/.local/share/guitar-io/soundfonts/) > alphaTab's bundled one.

interface SoundFontInfo {
  available: boolean;
  name: string | null;
  size_bytes: number | null;
  url: string | null;
}

interface SoundFontChoice {
  url: string;
  label: string;
  /** Where the choice came from — a failed non-bundled font falls back. */
  source: "override" | "server" | "bundled";
}

const BUNDLED_CHOICE: SoundFontChoice = {
  url: BUNDLED_SOUNDFONT,
  label: BUNDLED_SOUNDFONT_LABEL,
  source: "bundled",
};

const soundFontStatus   = document.getElementById("soundfont-status")!;
const soundFontProgress = document.getElementById("soundfont-progress") as HTMLProgressElement;
const soundFontLabel    = document.getElementById("soundfont-label")!;


type SoundFontState = "loading" | "ready" | "error";

function setSoundFontStatus(state: SoundFontState, label: string, tooltip: string): void {
  soundFontStatus.hidden = false;
  soundFontStatus.className = state;
  soundFontLabel.textContent = label;
  soundFontStatus.title = tooltip;
}

function formatMegabytes(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/** Last path segment of a URL, for a readable label of a custom override. */
function labelFromUrl(url: string): string {
  const segment = url.split(/[?#]/)[0].split("/").filter(Boolean).pop() ?? url;
  try { return decodeURIComponent(segment); } catch { return segment; }
}

async function resolveSoundFont(): Promise<SoundFontChoice> {
  const override = localStorage.getItem(PREF_SOUNDFONT)?.trim();
  if (override) return { url: override, label: labelFromUrl(override), source: "override" };
  try {
    const res = await fetch("/api/soundfont/info");
    if (res.ok) {
      const info = await res.json() as SoundFontInfo;
      if (info.available && info.url) {
        return { url: info.url, label: info.name ?? "Server SoundFont", source: "server" };
      }
    }
  } catch { /* server unreachable — fall through to the bundled font */ }
  return BUNDLED_CHOICE;
}

/** Point alphaTab at `choice`. The URL is always stored in settings because
 * alphaTab reloads `settings.player.soundFont` whenever it (re)creates a
 * synthesizer worker — at startup, and when switching back from a
 * backing-track score. If a worker is already up, load it right away. */
function applySoundFont(choice: SoundFontChoice): void {
  currentSoundFont = choice;
  soundFontReady = false;
  updateTransportButtons();
  soundFontProgress.removeAttribute("value"); // indeterminate until first progress event

  api.settings.player.soundFont = choice.url;
  // In automatic mode the synthesizer only exists once a score is loaded, so
  // the (possibly large) download is deferred until then; the status pill
  // appears with the first progress event.
  if (api.player?.isReady) {
    setSoundFontStatus("loading", "SoundFont…", `Loading ${choice.label}`);
    api.loadSoundFont(choice.url, false);
  }
}

api.soundFontLoad.on((e) => {
  if (!currentSoundFont) return;
  if (e.total > 0) {
    const pct = Math.min(100, Math.round((e.loaded / e.total) * 100));
    soundFontProgress.max = 100;
    soundFontProgress.value = pct;
    setSoundFontStatus("loading", `SoundFont ${pct}%`,
      `Loading ${currentSoundFont.label}: ${formatMegabytes(e.loaded)} / ${formatMegabytes(e.total)}`);
  } else {
    setSoundFontStatus("loading", `SoundFont ${formatMegabytes(e.loaded)}`,
      `Loading ${currentSoundFont.label}`);
  }
});

api.soundFontLoaded.on(() => {
  soundFontReady = true;
  updateTransportButtons();
  const label = currentSoundFont?.label ?? "SoundFont";
  setSoundFontStatus("ready", `♪ ${label}`, `SoundFont loaded: ${label}`);
});

// A bad override URL or a corrupt file surfaces here (a 404 body also lands
// here, as the synthesizer fails to parse it). Fall back to the bundled font
// once so playback still works.
function onSoundFontLoadFailed(err: unknown): void {
  const failed = currentSoundFont;
  console.warn("[soundfont] load failed", failed, err);
  if (failed && failed.source !== "bundled") {
    showToast("error", "SoundFont failed to load",
      `${failed.label} — falling back to ${BUNDLED_SOUNDFONT_LABEL}`);
    applySoundFont(BUNDLED_CHOICE);
    return;
  }
  soundFontReady = false;
  updateTransportButtons();
  setSoundFontStatus("error", "SoundFont failed", "No SoundFont could be loaded — playback unavailable");
}

/** `api.player` stays null until alphaTab creates a player for the first
 * score (just after `scoreLoaded` fires). It returns a long-lived wrapper
 * that re-emits events from whichever synth instance is active, so
 * subscribing once is enough. */
let soundFontFailureHooked = false;
function hookSoundFontFailure(): void {
  const player = api.player;
  if (soundFontFailureHooked || !player) return;
  soundFontFailureHooked = true;
  player.soundFontLoadFailed.on(onSoundFontLoadFailed);
}

void resolveSoundFont().then(applySoundFont);

/** Truthy iff any dismissable overlay is currently visible. `Escape` should
 * dismiss the topmost overlay before falling through to `api.stop()`. */
function dismissTopOverlay(): boolean {
  if (cancelLoopSelection()) return true;
  if (jumpDialog.classList.contains("visible")) { closeJumpDialog(); return true; }
  if (extractDialog.classList.contains("visible")) { closeExtractDialog(); return true; }
  if (settingsModal.classList.contains("visible")) { closeSettings(); return true; }
  if (shortcutsModal.classList.contains("visible")) { closeShortcuts(); return true; }
  if (filesModal.classList.contains("visible")) { closeFilesModal(); return true; }
  if (saveasPopover.classList.contains("visible")) { closeSaveasPopover(); return true; }
  return false;
}

document.addEventListener("keydown", (e) => {
  const tag = (document.activeElement as HTMLElement)?.tagName?.toLowerCase();
  if (tag === "input" || tag === "select" || tag === "textarea") return;
  if (e.ctrlKey || e.metaKey || e.altKey) return;

  // Handle keys by e.key (single-source dispatch)
  switch (e.key) {
    case " ":
      // Space toggles playback. Prevent page-scroll default.
      e.preventDefault();
      tryPlayPause();
      return;
    case "Escape":
      // Escape first dismisses any open overlay, otherwise stops playback.
      if (dismissTopOverlay()) { e.preventDefault(); return; }
      tryStop();
      return;
    case "g":
      if (api.score) { e.preventDefault(); openJumpDialog(); }
      return;
    case "[":
      e.preventDefault();
      prevSection();
      return;
    case "]":
      e.preventDefault();
      nextSection();
      return;
    case "+":
    case "=":
      e.preventDefault();
      setZoomPct(currentZoomPct() + ZOOM_STEP);
      return;
    case "-":
    case "_":
      e.preventDefault();
      setZoomPct(currentZoomPct() - ZOOM_STEP);
      return;
    case "t":
      e.preventDefault();
      cycleRenderingMode();
      return;
    case "f":
      e.preventDefault();
      toggleFingeringOverlay();
      return;
    case "r":
      e.preventDefault();
      toggleRepeatsOverlay();
      return;
    case "?":
      e.preventDefault();
      openShortcuts();
      return;
    case "l":
      e.preventDefault();
      setLooping(!api.isLooping);
      return;
    case "m":
      e.preventDefault();
      toggleMetronome();
      return;
    case "L":
      e.preventDefault();
      toggleLoopSelection();
      return;
    case ",":
      e.preventDefault();
      setSpeedPct(speedPct - SPEED_STEP_PCT);
      return;
    case ".":
      e.preventDefault();
      setSpeedPct(speedPct + SPEED_STEP_PCT);
      return;
  }
});

// ── Files modal ───────────────────────────────────────────────────────────────

const filesBtn         = document.getElementById("files-btn") as HTMLButtonElement;
const filesModal       = document.getElementById("files-modal")!;
const filesModalClose  = document.getElementById("files-modal-close") as HTMLButtonElement;
const breadcrumbs      = document.getElementById("breadcrumbs")!;
const fileList         = document.getElementById("file-list")!;
const dupDirInput      = document.getElementById("dup-dir-input") as HTMLInputElement;
const dupThresholdInput = document.getElementById("dup-threshold-input") as HTMLInputElement;
const dupThresholdVal  = document.getElementById("dup-threshold-val")!;
const dupRecursiveInput = document.getElementById("dup-recursive-input") as HTMLInputElement;
const dupScanBtn       = document.getElementById("dup-scan-btn") as HTMLButtonElement;
const dupProgress      = document.getElementById("dup-progress")!;
const dupResults       = document.getElementById("dup-results")!;

interface FileEntry { name: string; path: string; size: number; modified: number; is_dir: boolean; }
interface DupFile   { path: string; name: string; similarity: number; }
interface DupGroup  { files: DupFile[]; }
type SseMsg =
  | { type: "progress"; file: string; current: number; total: number }
  | { type: "result";   groups: DupGroup[] }
  | { type: "error";    message: string };

let dupAbortController: AbortController | null = null;

function openFilesModal(): void {
  filesModal.classList.add("visible");
  void browseDir("");
  void refreshLibrarySearch();
  void refreshSavedLists();
}

function closeFilesModal(): void {
  filesModal.classList.remove("visible");
  if (dupAbortController) {
    dupAbortController.abort();
    dupAbortController = null;
  }
}

async function browseDir(path: string): Promise<void> {
  try {
    const url = path ? `/api/files?path=${encodeURIComponent(path)}` : "/api/files";
    const res = await fetch(url);
    if (!res.ok) {
      const err = await parseApiError(res);
      fileList.textContent = "Error loading directory";
      showToast("error", `Directory list failed: ${err.error}`, err.detail);
      return;
    }
    const data = await res.json() as { current: string; entries: FileEntry[] };
    renderBreadcrumbs(data.current);
    renderFileList(data.entries);
    dupDirInput.value = data.current;
  } catch (e) {
    fileList.textContent = "Failed to fetch file list";
    showToast("error", "Directory list failed", e instanceof Error ? e.message : String(e));
  }
}

function renderBreadcrumbs(current: string): void {
  breadcrumbs.innerHTML = "";
  const parts = current.split("/").filter((p) => p.length > 0);

  // Root segment
  const rootBtn = document.createElement("button");
  rootBtn.className = "breadcrumb-btn";
  rootBtn.textContent = "/";
  rootBtn.addEventListener("click", () => void browseDir("/"));
  breadcrumbs.appendChild(rootBtn);

  // Build up paths segment by segment
  let accumulated = "";
  for (let i = 0; i < parts.length; i++) {
    accumulated += "/" + parts[i];
    const capturedPath = accumulated;

    const sep = document.createElement("span");
    sep.className = "breadcrumb-sep";
    sep.textContent = "/";
    breadcrumbs.appendChild(sep);

    const btn = document.createElement("button");
    btn.className = "breadcrumb-btn";
    btn.textContent = parts[i];
    if (i === parts.length - 1) {
      btn.style.color = "#ccc";
      btn.style.cursor = "default";
    } else {
      btn.addEventListener("click", () => void browseDir(capturedPath));
    }
    breadcrumbs.appendChild(btn);
  }
}

function renderFileList(entries: FileEntry[]): void {
  fileList.innerHTML = "";
  if (entries.length === 0) {
    const p = document.createElement("p");
    p.style.cssText = "padding: 12px 14px; color: #555; font-size: 0.8rem;";
    p.textContent = "(empty directory)";
    fileList.appendChild(p);
    return;
  }

  for (const entry of entries) {
    const btn = document.createElement("button");
    btn.className = "file-entry";

    const icon = document.createElement("span");
    icon.className = "file-entry-icon";
    icon.textContent = entry.is_dir ? "📁" : "🎵";

    const name = document.createElement("span");
    name.className = "file-entry-name";
    name.textContent = entry.name;
    name.title = entry.path;

    btn.append(icon, name);

    if (entry.is_dir) {
      btn.addEventListener("click", () => void browseDir(entry.path));
      fileList.appendChild(btn);
    } else {
      btn.addEventListener("click", () => void openFilePath(entry.path));
      // A button can't hold another: the row holds both.
      const row = document.createElement("div");
      row.className = "file-row";
      row.append(btn);
      if (userdataAvailable) row.append(buildStarButton(entry.path));
      fileList.appendChild(row);
    }
  }
}

async function openFilePath(path: string): Promise<void> {
  showLoading("Opening file…");
  try {
    const res = await fetch("/api/score/open", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ path }),
    });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Open failed: ${err.error}`, err.detail);
      return;
    }
    const { id, name } = await res.json() as { id: string; name: string };
    showToast("success", "File loaded", name);
    loadScore(id);
    closeFilesModal();
  } catch (e) {
    showToast("error", "Open failed", e instanceof Error ? e.message : String(e));
  } finally {
    hideLoading();
  }
}

async function runDupScan(): Promise<void> {
  if (dupAbortController) {
    dupAbortController.abort();
  }
  dupAbortController = new AbortController();

  dupProgress.textContent = "Starting scan…";
  dupResults.innerHTML = "";
  dupScanBtn.disabled = true;

  const body = {
    dir: dupDirInput.value,
    threshold: parseFloat(dupThresholdInput.value),
    recursive: dupRecursiveInput.checked,
  };

  try {
    const res = await fetch("/api/duplicates", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
      signal: dupAbortController.signal,
    });

    if (!res.ok) {
      const err = await parseApiError(res);
      dupProgress.textContent = `Error: ${err.error}`;
      showToast("error", `Duplicate scan failed: ${err.error}`, err.detail);
      return;
    }

    const reader = res.body!.getReader();
    const decoder = new TextDecoder();
    let buffer = "";

    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const messages = buffer.split("\n\n");
      buffer = messages.pop() ?? "";
      for (const message of messages) {
        for (const line of message.split("\n")) {
          if (!line.startsWith("data: ")) continue;
          const raw = line.slice(6).trim();
          if (!raw || raw === "ping") continue;
          try { handleDupEvent(JSON.parse(raw) as SseMsg); } catch { /* skip */ }
        }
      }
    }
  } catch (err) {
    if ((err as Error).name !== "AbortError") {
      dupProgress.textContent = "Scan failed";
    }
  } finally {
    dupScanBtn.disabled = false;
    dupAbortController = null;
  }
}

function handleDupEvent(msg: SseMsg): void {
  if (msg.type === "progress") {
    dupProgress.textContent = `${msg.current}/${msg.total}: ${msg.file.split("/").pop() ?? msg.file}`;
  } else if (msg.type === "result") {
    if (msg.groups.length === 0) {
      dupProgress.textContent = "No duplicates found.";
    } else {
      dupProgress.textContent = `Found ${msg.groups.length} group${msg.groups.length !== 1 ? "s" : ""}.`;
      renderDupResults(msg.groups);
    }
  } else if (msg.type === "error") {
    dupProgress.textContent = `Error: ${msg.message}`;
  }
}

function renderDupResults(groups: DupGroup[]): void {
  dupResults.innerHTML = "";
  for (const [gi, group] of groups.entries()) {
    const card = document.createElement("div");
    card.className = "dup-group";

    const header = document.createElement("div");
    header.className = "dup-group-header";
    header.textContent = `Group ${gi + 1} · ${group.files.length} files`;
    card.appendChild(header);

    for (const file of group.files) {
      const item = document.createElement("div");
      item.className = "dup-file-item";

      const nameLine = document.createElement("div");
      nameLine.className = "dup-file-name";
      nameLine.textContent = file.name;
      nameLine.title = file.path;

      const metaLine = document.createElement("div");
      metaLine.className = "dup-file-meta";

      const simBadge = document.createElement("span");
      simBadge.className = "dup-sim-badge";
      simBadge.textContent = `${Math.round(file.similarity * 100)}%`;

      const pathSpan = document.createElement("span");
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      const dirPart = file.path.split("/").slice(0, -1).join("/") || "/";
      pathSpan.textContent = dirPart;
      pathSpan.title = file.path;
      pathSpan.style.overflow = "hidden";
      pathSpan.style.textOverflow = "ellipsis";
      pathSpan.style.whiteSpace = "nowrap";

      metaLine.append(simBadge, pathSpan);
      item.append(nameLine, metaLine);
      card.appendChild(item);
    }

    dupResults.appendChild(card);
  }
}

// ── Files modal event wiring ──────────────────────────────────────────────────
filesBtn.addEventListener("click", openFilesModal);
filesModalClose.addEventListener("click", closeFilesModal);

filesModal.addEventListener("mousedown", (e) => {
  if (e.target === filesModal) closeFilesModal();
});

dupThresholdInput.addEventListener("input", () => {
  const pct = Math.round(parseFloat(dupThresholdInput.value) * 100);
  dupThresholdVal.textContent = `${pct}%`;
});

dupScanBtn.addEventListener("click", () => void runDupScan());

// ── Library search (Part 10.3) ────────────────────────────────────────────────
const librarySearch = document.getElementById("library-search")!;
const searchInput   = document.getElementById("search-input") as HTMLInputElement;
const searchArtist  = document.getElementById("search-artist") as HTMLSelectElement;
const searchAlbum   = document.getElementById("search-album") as HTMLSelectElement;
const searchTuning  = document.getElementById("search-tuning") as HTMLSelectElement;
const searchFamily  = document.getElementById("search-family") as HTMLSelectElement;
const searchLyrics  = document.getElementById("search-lyrics") as HTMLSelectElement;
const searchFavorites = document.getElementById("search-favorites") as HTMLInputElement;
const searchFavoritesLabel = document.getElementById("search-favorites-label")!;
const searchInfo    = document.getElementById("search-info")!;
const searchResults = document.getElementById("search-results")!;

/** Each facet dropdown, the facet list filling it, and its placeholder. */
const FACET_SELECTS: Array<[HTMLSelectElement, keyof Facets, string]> = [
  [searchArtist, "artists", "Artist"],
  [searchAlbum, "albums", "Album"],
  [searchTuning, "tunings", "Tuning"],
  [searchFamily, "families", "Instrument"],
];
const SEARCH_SELECTS = [searchArtist, searchAlbum, searchTuning, searchFamily, searchLyrics];

/** The last index status fetched (`null` until then, or when it failed). */
let indexStatus: IndexStatus | null = null;
/** Bumped by every search, so a slow answer to an older one is ignored. */
let searchSeq = 0;

function readSearchState(): SearchState {
  const lyrics = searchLyrics.value;
  return {
    q: searchInput.value,
    artist: searchArtist.value,
    album: searchAlbum.value,
    tuning: searchTuning.value,
    family: searchFamily.value,
    has_lyrics: lyrics === "true" || lyrics === "false" ? lyrics : "",
    favorite: searchFavorites.checked,
  };
}

async function fetchIndexStatus(): Promise<IndexStatus | null> {
  try {
    const res = await fetch("/api/index/status");
    return res.ok ? await res.json() as IndexStatus : null;
  } catch {
    return null;
  }
}

/** What the info line says while no search is active. */
function searchIdleHint(): string {
  if (!indexStatus?.enabled) return "";
  if (indexStatus.last_run === null && indexStatus.files === 0) {
    return "Library not indexed yet — Settings ⚙ › Re-index";
  }
  return `${formatCount(indexStatus.files)} files indexed`;
}

/** Show the search box if the server has an index; re-run an active search. */
async function refreshLibrarySearch(): Promise<void> {
  indexStatus = await fetchIndexStatus();
  librarySearch.hidden = !indexStatus?.enabled;
  if (!indexStatus?.enabled) {
    showDirectoryListing();
    return;
  }
  await loadFacets();
  if (isSearchActive(readSearchState())) void runSearch(0);
  else showDirectoryListing();
}

function fillFacet(select: HTMLSelectElement, values: FacetCount[], placeholder: string): void {
  const current = select.value;
  select.innerHTML = "";
  select.append(new Option(placeholder, ""));
  for (const facet of values) select.append(new Option(facetLabel(facet), facet.value));
  // A choice that no longer exists is dropped rather than kept invisibly.
  select.value = values.some((facet) => facet.value === current) ? current : "";
}

async function loadFacets(): Promise<void> {
  try {
    const res = await fetch("/api/search/facets");
    if (!res.ok) return;
    const facets = await res.json() as Facets;
    for (const [select, key, placeholder] of FACET_SELECTS) fillFacet(select, facets[key] ?? [], placeholder);
    markActiveFilters();
  } catch {
    // Facets are a convenience: the text search still works without them.
  }
}

function markActiveFilters(): void {
  for (const select of SEARCH_SELECTS) select.classList.toggle("active", select.value !== "");
}

function showDirectoryListing(): void {
  searchResults.hidden = true;
  searchResults.innerHTML = "";
  fileList.hidden = false;
  savedLists.hidden = !userdataAvailable;
  searchInfo.textContent = searchIdleHint();
}

const debouncedSearch = debounce(() => void runSearch(0), SEARCH_DEBOUNCE_MS);

/** Typing waits for a pause; a picked filter searches at once. */
function onSearchChange(immediate: boolean): void {
  markActiveFilters();
  if (!isSearchActive(readSearchState())) {
    debouncedSearch.cancel();
    searchSeq += 1;
    showDirectoryListing();
    return;
  }
  if (immediate) {
    debouncedSearch.cancel();
    void runSearch(0);
  } else {
    debouncedSearch.call();
  }
}

async function runSearch(offset: number): Promise<void> {
  const state = readSearchState();
  if (!isSearchActive(state)) {
    showDirectoryListing();
    return;
  }
  searchSeq += 1;
  const seq = searchSeq;
  if (offset === 0) searchInfo.textContent = "Searching…";
  try {
    const res = await fetch(`/api/search?${searchQueryString(state, offset)}`);
    if (seq !== searchSeq) return;
    if (!res.ok) {
      const err = await parseApiError(res);
      searchInfo.textContent = `Search failed: ${err.error}`;
      showToast("error", `Search failed: ${err.error}`, err.detail);
      return;
    }
    const data = await res.json() as SearchResults;
    if (seq !== searchSeq) return;
    renderSearchResults(data, offset);
  } catch (e) {
    if (seq !== searchSeq) return;
    searchInfo.textContent = "Search failed";
    showToast("error", "Search failed", e instanceof Error ? e.message : String(e));
  }
}

function renderSearchResults(data: SearchResults, offset: number): void {
  fileList.hidden = true;
  savedLists.hidden = true;
  searchResults.hidden = false;
  if (offset === 0) searchResults.innerHTML = "";
  searchResults.querySelector(".search-more")?.remove();
  searchInfo.textContent = formatResultCount(data.total);
  for (const hit of data.results) searchResults.append(buildSearchHit(hit));
  const shown = offset + data.results.length;
  if (shown < data.total && data.results.length > 0) {
    const more = document.createElement("button");
    more.className = "search-more";
    more.textContent = `Show more (${formatCount(shown)} of ${formatCount(data.total)})`;
    more.addEventListener("click", () => void runSearch(shown));
    searchResults.append(more);
  }
}

/** A result row: the hit (opens it) and its star. */
function buildSearchHit(hit: SearchHit): HTMLElement {
  favoritePaths = withFavorite(favoritePaths, hit.path, hit.favorite);
  const wrapper = document.createElement("div");
  wrapper.className = "search-row";
  wrapper.append(buildSearchHitButton(hit));
  if (userdataAvailable) wrapper.append(buildStarButton(hit.path));
  return wrapper;
}

function buildSearchHitButton(hit: SearchHit): HTMLButtonElement {
  const row = document.createElement("button");
  row.className = "search-hit";
  row.title = hitTooltip(hit);

  const head = document.createElement("div");
  head.className = "search-hit-head";
  const title = document.createElement("span");
  title.className = "search-hit-title";
  title.textContent = hitTitle(hit);
  const icons = document.createElement("span");
  icons.className = "search-hit-icons";
  for (const icon of hitIcons(hit.tracks)) {
    const glyph = document.createElement("span");
    glyph.className = `track-icon track-icon-${icon.kind}`;
    glyph.textContent = icon.glyph;
    glyph.title = icon.title;
    glyph.setAttribute("aria-label", icon.title);
    icons.append(glyph);
  }
  head.append(title, icons);
  row.append(head);

  const sub = document.createElement("div");
  sub.className = "search-hit-sub";
  sub.textContent = hitSubtitle(hit) || (hit.path.split("/").slice(0, -1).join("/") || "/");
  row.append(sub);

  if (hit.snippet) {
    const snippet = document.createElement("div");
    snippet.className = "search-hit-snippet";
    for (const segment of snippetSegments(hit.snippet)) {
      if (segment.match) {
        const mark = document.createElement("mark");
        mark.textContent = segment.text;
        snippet.append(mark);
      } else {
        snippet.append(document.createTextNode(segment.text));
      }
    }
    row.append(snippet);
  }

  row.addEventListener("click", () => void openFilePath(hit.path));
  return row;
}

searchInput.addEventListener("input", () => onSearchChange(false));
searchInput.addEventListener("keydown", (event) => {
  if (event.key === "Enter") onSearchChange(true);
});
for (const select of SEARCH_SELECTS) select.addEventListener("change", () => onSearchChange(true));
searchFavorites.addEventListener("change", () => onSearchChange(true));

// ── Favorites and recent files ────────────────────────────────────────────────
const savedLists       = document.getElementById("saved-lists")!;
const favoritesSection = document.getElementById("favorites-section") as HTMLDetailsElement;
const favoritesList    = document.getElementById("favorites-list")!;
const favoritesCount   = document.getElementById("favorites-count")!;
const recentsSection   = document.getElementById("recents-section") as HTMLDetailsElement;
const recentsList      = document.getElementById("recents-list")!;
const recentsCount     = document.getElementById("recents-count")!;
const recentsClear     = document.getElementById("recents-clear") as HTMLButtonElement;
const favoriteBtn      = document.getElementById("favorite-btn") as HTMLButtonElement;

/** The favorite paths known to the page, for every ☆/★ toggle. */
let favoritePaths = new Set<string>();
/** The server has the favorites database (`false` until it answered). */
let userdataAvailable = false;
/** The open score's path (from `/info`); `null` for an upload. */
let currentScorePath: string | null = null;

function applyStarLook(button: HTMLButtonElement, favorite: boolean): void {
  const look = starLook(favorite);
  button.textContent = look.glyph;
  button.title = look.label;
  button.setAttribute("aria-label", look.label);
  button.setAttribute("aria-pressed", String(look.pressed));
}

/** A ☆/★ toggle for `path`; every toggle of a path is kept in step. */
function buildStarButton(path: string): HTMLButtonElement {
  const button = document.createElement("button");
  button.className = "star-btn";
  button.dataset.path = path;
  applyStarLook(button, favoritePaths.has(path));
  button.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    void toggleFavorite(path);
  });
  return button;
}

function updateScoreStar(): void {
  if (!userdataAvailable || !scoreReady) {
    favoriteBtn.hidden = true;
    return;
  }
  const look = scoreStar(currentScorePath, currentScorePath !== null && favoritePaths.has(currentScorePath));
  favoriteBtn.hidden = false;
  favoriteBtn.disabled = look.disabled;
  favoriteBtn.textContent = look.glyph;
  favoriteBtn.title = look.label;
  favoriteBtn.setAttribute("aria-label", look.label);
  favoriteBtn.setAttribute("aria-pressed", String(look.pressed));
}

/** Bring every toggle (lists, rows, toolbar) in line with `favoritePaths`. */
function refreshStars(): void {
  document.querySelectorAll<HTMLButtonElement>(".star-btn[data-path]").forEach((button) => {
    applyStarLook(button, favoritePaths.has(button.dataset.path ?? ""));
  });
  updateScoreStar();
}

async function postJson(url: string, body: unknown): Promise<Response> {
  return fetch(url, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}

async function toggleFavorite(path: string): Promise<void> {
  const starring = !favoritePaths.has(path);
  try {
    const res = await postJson(starring ? "/api/favorites/add" : "/api/favorites/remove", { path });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `${starring ? "Starring" : "Unstarring"} failed: ${err.error}`, err.detail);
      return;
    }
    favoritePaths = withFavorite(favoritePaths, path, starring);
    refreshStars();
    if (filesModal.classList.contains("visible")) void loadFavorites();
  } catch (e) {
    showToast("error", "Favorites failed", e instanceof Error ? e.message : String(e));
  }
}

/** A row of the Favorites / Recent lists. */
function buildSavedRow(item: { path: string; title: string; artist: string | null; exists: boolean }): HTMLDivElement {
  const row = document.createElement("div");
  row.className = "saved-row";
  row.classList.toggle("missing", !item.exists);
  const open = document.createElement("button");
  open.className = "saved-open";
  open.title = item.path;
  const title = document.createElement("span");
  title.textContent = savedTitle(item);
  const sub = document.createElement("span");
  sub.className = "saved-sub";
  sub.textContent = savedSubtitle(item);
  open.append(title, sub);
  if (item.exists) {
    open.addEventListener("click", () => void openFilePath(item.path));
  } else {
    open.disabled = true;
    const missing = document.createElement("span");
    missing.className = "saved-missing";
    missing.textContent = "File not found";
    open.append(missing);
  }
  row.append(open);
  return row;
}

function savedAction(label: string, title: string, action: () => void): HTMLButtonElement {
  const button = document.createElement("button");
  button.className = "saved-action";
  button.textContent = label;
  button.title = title;
  button.addEventListener("click", (event) => {
    event.stopPropagation();
    action();
  });
  return button;
}

function renderSavedEmpty(list: HTMLElement, text: string): void {
  const empty = document.createElement("div");
  empty.className = "saved-empty";
  empty.textContent = text;
  list.append(empty);
}

/** Show the candidates for a missing favorite under its row. */
async function findFavorite(favorite: FavoriteView, row: HTMLElement): Promise<void> {
  const previous = row.nextElementSibling;
  if (previous?.classList.contains("saved-candidates")) previous.remove();
  const box = document.createElement("div");
  box.className = "saved-candidates";
  box.textContent = "Looking in the library…";
  row.after(box);
  try {
    const res = await fetch(`/api/favorites/find?${new URLSearchParams({ path: favorite.path })}`);
    if (!res.ok) {
      const err = await parseApiError(res);
      box.textContent = `Find failed: ${err.error}`;
      return;
    }
    const { candidates } = await res.json() as { candidates: FindCandidate[] };
    box.textContent = "";
    if (candidates.length === 0) {
      const note = document.createElement("span");
      note.className = "saved-note";
      note.textContent = "No match in the library (Re-index after moving files)";
      box.append(note);
      return;
    }
    for (const candidate of candidates) {
      const pick = document.createElement("button");
      pick.className = "saved-candidate";
      pick.textContent = `${candidateLabel(candidate)} · ${candidate.path}`;
      pick.title = `Move the favorite to ${candidate.path}`;
      pick.addEventListener("click", () => void moveFavorite(favorite.path, candidate.path));
      box.append(pick);
    }
  } catch (e) {
    box.textContent = `Find failed: ${e instanceof Error ? e.message : String(e)}`;
  }
}

async function moveFavorite(from: string, to: string): Promise<void> {
  try {
    const res = await postJson("/api/favorites/move", { from, to });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Moving the favorite failed: ${err.error}`, err.detail);
      return;
    }
    favoritePaths = withFavorite(withFavorite(favoritePaths, from, false), to, true);
    refreshStars();
    showToast("success", "Favorite found", to);
    await loadFavorites();
  } catch (e) {
    showToast("error", "Moving the favorite failed", e instanceof Error ? e.message : String(e));
  }
}

async function removeSaved(url: string, path: string, reload: () => Promise<void>): Promise<void> {
  try {
    const res = await postJson(url, { path });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Removing failed: ${err.error}`, err.detail);
      return;
    }
    await reload();
  } catch (e) {
    showToast("error", "Removing failed", e instanceof Error ? e.message : String(e));
  }
}

/** Fetch the favorites: fills the list and the known paths; tells whether
 * the server has the favorites database at all. */
async function loadFavorites(): Promise<void> {
  let favorites: FavoriteView[];
  try {
    const res = await fetch("/api/favorites");
    userdataAvailable = res.ok;
    if (!res.ok) {
      savedLists.hidden = true;
      searchFavoritesLabel.hidden = true;
      updateScoreStar();
      return;
    }
    favorites = await res.json() as FavoriteView[];
  } catch {
    return;
  }
  searchFavoritesLabel.hidden = false;
  favoritePaths = new Set(favorites.map((favorite) => favorite.path));
  refreshStars();
  favoritesCount.textContent = sectionCount(favorites.length);
  favoritesList.innerHTML = "";
  if (favorites.length === 0) renderSavedEmpty(favoritesList, "Star a score with ☆ to keep it here");
  for (const favorite of favorites) {
    const row = buildSavedRow(favorite);
    if (favorite.exists) {
      row.append(buildStarButton(favorite.path));
    } else {
      const findButton = savedAction("Find", "Look for the moved file in the library", () => {
        void findFavorite(favorite, row);
      });
      const blocker = findBlocker(favorite);
      if (blocker) {
        findButton.disabled = true;
        findButton.title = blocker;
      }
      row.append(
        findButton,
        savedAction("Remove", "Remove from favorites", () => {
          favoritePaths = withFavorite(favoritePaths, favorite.path, false);
          void removeSaved("/api/favorites/remove", favorite.path, loadFavorites);
        }),
      );
    }
    favoritesList.append(row);
  }
}

async function loadRecents(): Promise<void> {
  let recents: RecentView[];
  try {
    const res = await fetch("/api/recents");
    if (!res.ok) return;
    recents = await res.json() as RecentView[];
  } catch {
    return;
  }
  recentsCount.textContent = sectionCount(recents.length);
  recentsClear.disabled = recents.length === 0;
  recentsList.innerHTML = "";
  if (recents.length === 0) renderSavedEmpty(recentsList, "Scores you open from Files show up here");
  for (const recent of recents) {
    const row = buildSavedRow(recent);
    row.append(
      recent.exists
        ? buildStarButton(recent.path)
        : savedAction("Remove", "Forget this file", () => {
            void removeSaved("/api/recents/remove", recent.path, loadRecents);
          }),
    );
    recentsList.append(row);
  }
}

/** Refresh both lists (when Files opens). */
async function refreshSavedLists(): Promise<void> {
  await loadFavorites();
  if (!userdataAvailable) return;
  await loadRecents();
  if (!isSearchActive(readSearchState())) savedLists.hidden = false;
}

favoritesSection.open = loadFlag(browserStorage(), PREF_FAVORITES_OPEN, true);
recentsSection.open = loadFlag(browserStorage(), PREF_RECENTS_OPEN, true);
favoritesSection.addEventListener("toggle", () => {
  saveFlag(browserStorage(), PREF_FAVORITES_OPEN, favoritesSection.open);
});
recentsSection.addEventListener("toggle", () => {
  saveFlag(browserStorage(), PREF_RECENTS_OPEN, recentsSection.open);
});
recentsClear.addEventListener("click", (event) => {
  // Inside the <summary>: don't fold the section.
  event.preventDefault();
  event.stopPropagation();
  void (async () => {
    try {
      const res = await fetch("/api/recents/clear", { method: "POST" });
      if (!res.ok) {
        const err = await parseApiError(res);
        showToast("error", `Clearing failed: ${err.error}`, err.detail);
        return;
      }
      await loadRecents();
    } catch (e) {
      showToast("error", "Clearing failed", e instanceof Error ? e.message : String(e));
    }
  })();
});
favoriteBtn.addEventListener("click", () => {
  if (currentScorePath) void toggleFavorite(currentScorePath);
});
// Know the favorites (and whether there are any) before Files is opened,
// for the toolbar star.
void loadFavorites();

// ── Analysis JSON export (Part 8.3) ──────────────────────────────────────────
const repeatsJsonBtn = document.getElementById("repeats-json-btn") as HTMLButtonElement;
const formJsonBtn    = document.getElementById("form-json-btn")    as HTMLButtonElement;
const findJsonBtn    = document.getElementById("find-json-btn")    as HTMLButtonElement;

function downloadJson(data: unknown, filename: string): void {
  const blob = new Blob([JSON.stringify(data, null, 2)], { type: "application/json" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}

function jsonFilename(suffix: string): string {
  const title = document.title.replace(/[^\w\-]/g, "_").replace(/_+/g, "_").replace(/^_|_$/g, "");
  return `${title || "score"}_${suffix}.json`;
}

repeatsJsonBtn.addEventListener("click", () => {
  if (repeatsData) downloadJson(repeatsData, jsonFilename("repeats"));
});

formJsonBtn.addEventListener("click", () => {
  if (formData) downloadJson(formData, jsonFilename("form"));
});

findJsonBtn.addEventListener("click", () => {
  if (fingeringData) downloadJson(fingeringData, jsonFilename("fingering"));
});

// ── SVG export (Part 8.4) ────────────────────────────────────────────────────
const saveasSvgBtn = document.getElementById("saveas-svg") as HTMLButtonElement;

function getTopLevelSvgs(): SVGSVGElement[] {
  const container = document.getElementById("alphatab")!;
  return Array.from(container.querySelectorAll<SVGSVGElement>("svg")).filter(
    (svg) => !svg.parentElement?.closest("svg")
  );
}

function mergeSvgs(svgs: SVGSVGElement[]): string {
  const ns = "http://www.w3.org/2000/svg";
  const serializer = new XMLSerializer();

  if (svgs.length === 0) return "";
  if (svgs.length === 1) return serializer.serializeToString(svgs[0]);

  // Collect per-SVG dimensions from viewBox or bounding rect
  const dims = svgs.map((svg) => {
    const vb = svg.viewBox.baseVal;
    return {
      w: vb.width  > 0 ? vb.width  : svg.getBoundingClientRect().width,
      h: vb.height > 0 ? vb.height : svg.getBoundingClientRect().height,
    };
  });

  const totalH = dims.reduce((s, d) => s + d.h, 0);
  const maxW   = dims.reduce((m, d) => Math.max(m, d.w), 0);

  // Build merged SVG by extracting inner markup from each SVG and wrapping in
  // a translated <g>. IDs within each group are prefixed to avoid conflicts.
  let out = `<svg xmlns="${ns}" xmlns:xlink="http://www.w3.org/1999/xlink"`;
  out += ` width="${maxW}" height="${totalH}"`;
  out += ` viewBox="0 0 ${maxW} ${totalH}">`;

  let yOffset = 0;
  svgs.forEach((svg, i) => {
    // Serialize full SVG string then pull out its inner content.
    let inner = serializer.serializeToString(svg);
    // Strip outer <svg …> wrapper
    inner = inner.replace(/^<svg[^>]*>/, "").replace(/<\/svg>$/, "");
    // Prefix every id= and url(#…) reference with "p{i}_" to avoid conflicts
    const prefix = `p${i}_`;
    inner = inner.replace(/\bid="([^"]+)"/g, `id="${prefix}$1"`);
    inner = inner.replace(/url\(#([^)]+)\)/g, `url(#${prefix}$1)`);
    inner = inner.replace(/xlink:href="#([^"]+)"/g, `xlink:href="#${prefix}$1"`);
    inner = inner.replace(/href="#([^"]+)"/g, `href="#${prefix}$1"`);
    out += `<g transform="translate(0,${yOffset})">${inner}</g>`;
    yOffset += dims[i].h;
  });

  out += `</svg>`;
  return out;
}

function downloadSvg(): void {
  const svgs = getTopLevelSvgs();
  if (svgs.length === 0) {
    showToast("error", "No SVG content", "Make sure a score is loaded and fully rendered.");
    return;
  }
  const svgStr = mergeSvgs(svgs);
  const blob = new Blob([svgStr], { type: "image/svg+xml" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  const stem = document.title.replace(/[^\w\-]/g, "_").replace(/_+/g, "_").replace(/^_|_$/g, "") || "score";
  a.download = `${stem}.svg`;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
  showToast("success", "SVG saved", `${stem}.svg`);
  closeSaveasPopover();
}

saveasSvgBtn.addEventListener("click", downloadSvg);

// ── Format conversion download (Part 8.2) ────────────────────────────────────
const saveasBtn      = document.getElementById("saveas-btn")!;
const saveasPopover  = document.getElementById("saveas-popover")!;
const saveasGp5      = document.getElementById("saveas-gp5") as HTMLAnchorElement;
const saveasGpx      = document.getElementById("saveas-gpx") as HTMLAnchorElement;

function updateSaveasLinks(): void {
  if (!currentScoreId) return;
  saveasGp5.href = `/api/score/${currentScoreId}/download?format=gp5`;
  saveasGpx.href = `/api/score/${currentScoreId}/download?format=gpx`;
}

function openSaveasPopover(): void {
  if (!currentScoreId) return;
  updateSaveasLinks();
  const rect = saveasBtn.getBoundingClientRect();
  saveasPopover.style.top = `${rect.bottom + 4}px`;
  saveasPopover.style.left = `${rect.left}px`;
  saveasPopover.classList.add("visible");
}

function closeSaveasPopover(): void {
  saveasPopover.classList.remove("visible");
}

saveasBtn.addEventListener("click", (e) => {
  e.stopPropagation();
  if (saveasPopover.classList.contains("visible")) {
    closeSaveasPopover();
  } else {
    openSaveasPopover();
  }
});

saveasGp5.addEventListener("click", () => closeSaveasPopover());
saveasGpx.addEventListener("click", () => closeSaveasPopover());

document.addEventListener("click", (e) => {
  if (!saveasPopover.contains(e.target as Node) && e.target !== saveasBtn) {
    closeSaveasPopover();
  }
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") closeSaveasPopover();
}, { capture: false });

// ── Track extraction (Part 8.1) ───────────────────────────────────────────────
const extractBtn      = document.getElementById("extract-btn")!;
const extractDialog   = document.getElementById("extract-dialog")!;
const extractFmtGp5   = document.getElementById("extract-fmt-gp5") as HTMLButtonElement;
const extractFmtGpx   = document.getElementById("extract-fmt-gpx") as HTMLButtonElement;
const extractInvert   = document.getElementById("extract-invert") as HTMLInputElement;
const extractSummary  = document.getElementById("extract-summary")!;
const extractDownload = document.getElementById("extract-download-btn") as HTMLButtonElement;
const extractClose    = document.getElementById("extract-close-btn") as HTMLButtonElement;

let extractFormat: "gp5" | "gpx" = "gp5";

function getSelectedTrackIndices(): number[] {
  return Array.from(
    trackList.querySelectorAll<HTMLInputElement>("input[type=checkbox]:checked")
  ).map((cb) => parseInt(cb.dataset.index ?? "0"));
}

function updateExtractSummary(): void {
  const selected = getSelectedTrackIndices();
  const total = trackList.querySelectorAll<HTMLInputElement>("input[type=checkbox]").length;
  const invert = extractInvert.checked;
  const kept = invert ? total - selected.length : selected.length;
  const keptStr = kept === 1 ? "1 track" : `${kept} tracks`;
  if (total === 0) {
    extractSummary.textContent = "No score loaded";
    extractDownload.disabled = true;
    return;
  }
  if (kept === 0) {
    extractSummary.textContent = "No tracks would remain";
    extractDownload.disabled = true;
    return;
  }
  extractSummary.textContent = `${keptStr} of ${total} will be exported`;
  extractDownload.disabled = false;
}

function openExtractDialog(): void {
  if (!currentScoreId) return;
  updateExtractSummary();
  extractDialog.classList.add("visible");
}

function closeExtractDialog(): void {
  extractDialog.classList.remove("visible");
}

async function runExtract(): Promise<void> {
  if (!currentScoreId) return;
  const selected = getSelectedTrackIndices();
  const invert = extractInvert.checked;
  const format = extractFormat;

  if (!invert && selected.length === 0) {
    extractSummary.textContent = "Select at least one track";
    return;
  }

  extractDownload.disabled = true;
  extractDownload.textContent = "Downloading…";

  try {
    const res = await fetch(`/api/score/${currentScoreId}/extract`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ tracks: selected, invert, format }),
    });

    if (!res.ok) {
      const err = await parseApiError(res);
      extractSummary.textContent = `Error: ${err.error}`;
      showToast("error", `Extract failed: ${err.error}`, err.detail);
      return;
    }

    const blob = await res.blob();
    const disposition = res.headers.get("Content-Disposition") ?? "";
    const fnMatch = disposition.match(/filename="([^"]+)"/);
    const fileName = fnMatch ? fnMatch[1] : `extracted.${format}`;

    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = fileName;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);

    showToast("success", "Extract complete", fileName);
    closeExtractDialog();
  } catch (e) {
    const msg = e instanceof Error ? e.message : String(e);
    extractSummary.textContent = `Error: ${msg}`;
    showToast("error", "Extract failed", msg);
  } finally {
    extractDownload.disabled = false;
    extractDownload.textContent = "Download";
  }
}

extractBtn.addEventListener("click", openExtractDialog);
extractClose.addEventListener("click", closeExtractDialog);
extractDownload.addEventListener("click", () => void runExtract());

extractInvert.addEventListener("change", updateExtractSummary);

extractFmtGp5.addEventListener("click", () => {
  extractFormat = "gp5";
  extractFmtGp5.classList.add("active");
  extractFmtGpx.classList.remove("active");
});

extractFmtGpx.addEventListener("click", () => {
  extractFormat = "gpx";
  extractFmtGpx.classList.add("active");
  extractFmtGp5.classList.remove("active");
});

// ── Settings modal (Part 9.2) ────────────────────────────────────────────────
const settingsBtn      = document.getElementById("settings-btn") as HTMLButtonElement;
const settingsModal    = document.getElementById("settings-modal")!;
const settingsClose    = document.getElementById("settings-close") as HTMLButtonElement;
const settingsMode     = document.getElementById("settings-mode") as HTMLSelectElement;
const settingsLayout   = document.getElementById("settings-layout") as HTMLSelectElement;
const settingsZoom     = document.getElementById("settings-zoom") as HTMLInputElement;
const settingsZoomVal  = document.getElementById("settings-zoom-val")!;
const settingsSoundfont = document.getElementById("settings-soundfont") as HTMLInputElement;
const settingsSoundfontCurrent = document.getElementById("settings-soundfont-current")!;
const settingsSave     = document.getElementById("settings-save") as HTMLButtonElement;
const settingsReset    = document.getElementById("settings-reset") as HTMLButtonElement;

function loadSettingsFromStorage(): void {
  const mode      = localStorage.getItem(PREF_MODE)      ?? DEFAULT_MODE;
  const layout    = localStorage.getItem(PREF_LAYOUT)    ?? DEFAULT_LAYOUT;
  const scale     = parseFloat(localStorage.getItem(PREF_SCALE) ?? DEFAULT_SCALE);
  const soundfont = localStorage.getItem(PREF_SOUNDFONT) ?? "";
  const zoomPct   = Math.round((isNaN(scale) ? 1 : scale) * 100);

  settingsMode.value     = mode in staveProfileMap ? mode : DEFAULT_MODE;
  settingsLayout.value   = layout in layoutModeMap ? layout : DEFAULT_LAYOUT;
  settingsZoom.value     = String(zoomPct);
  settingsZoomVal.textContent = `${zoomPct}%`;
  settingsSoundfont.value = soundfont;
  settingsSoundfontCurrent.textContent = currentSoundFont
    ? `In use: ${currentSoundFont.label}${soundFontReady ? "" : " (not loaded yet)"}`
    : "";
}

/** Re-resolve and reload the SoundFont after the override changed. */
function reloadSoundFontIfChanged(previousOverride: string | null): void {
  if ((localStorage.getItem(PREF_SOUNDFONT) ?? null) === previousOverride) return;
  void resolveSoundFont().then(applySoundFont);
}

function openSettings(): void {
  loadSettingsFromStorage();
  settingsModal.classList.add("visible");
  void refreshIndexStatus();
}

function closeSettings(): void {
  settingsModal.classList.remove("visible");
}

// ── Library index controls (Part 10.3) ───────────────────────────────────────
const indexStatusText = document.getElementById("index-status")!;
const indexReindexBtn = document.getElementById("index-reindex") as HTMLButtonElement;
const indexRebuildBtn = document.getElementById("index-rebuild") as HTMLButtonElement;
const INDEX_POLL_MS = 1000;
/** A run this page started and is following over SSE. */
let indexStreaming = false;
let indexPoll: ReturnType<typeof setTimeout> | null = null;

function setIndexButtonsEnabled(enabled: boolean): void {
  indexReindexBtn.disabled = !enabled;
  indexRebuildBtn.disabled = !enabled;
}

function showIndexStatus(status: IndexStatus | null): void {
  if (!status) {
    indexStatusText.textContent = "Index status unavailable";
    setIndexButtonsEnabled(false);
    return;
  }
  indexStatusText.textContent = formatIndexStatus(status);
  setIndexButtonsEnabled(status.enabled && !status.running && !indexStreaming);
}

/** Fetch and show the status; while another run goes on (e.g. from another
 * tab), keep polling as long as Settings is open. */
async function refreshIndexStatus(): Promise<void> {
  const status = await fetchIndexStatus();
  if (status) indexStatus = status;
  if (indexStreaming) return;
  showIndexStatus(status);
  if (status?.running && settingsModal.classList.contains("visible") && indexPoll === null) {
    indexPoll = setTimeout(() => {
      indexPoll = null;
      void refreshIndexStatus();
    }, INDEX_POLL_MS);
  }
}

function handleIndexEvent(event: IndexEvent): void {
  if (event.type === "progress") {
    const name = event.file.split("/").pop() ?? event.file;
    indexStatusText.textContent = `Indexing ${formatCount(event.current)}/${formatCount(event.total)}: ${name}`;
  } else if (event.type === "done") {
    showToast("success", "Library indexed", runSummary(event));
  } else if (event.type === "error") {
    showToast("error", "Indexing failed", event.message);
  }
}

/** Start an index run (`full`: parse every file again) and follow it. */
async function startIndexRun(full: boolean): Promise<void> {
  indexStreaming = true;
  setIndexButtonsEnabled(false);
  indexStatusText.textContent = "Starting…";
  try {
    const res = await fetch("/api/index/rebuild", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ full }),
    });
    if (res.status === 409) {
      showToast("info", "An index run is already in progress");
      return;
    }
    if (!res.ok || !res.body) {
      const err = await parseApiError(res);
      showToast("error", `Indexing failed: ${err.error}`, err.detail);
      return;
    }
    const reader = res.body.getReader();
    const decoder = new TextDecoder();
    let buffer = "";
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const parsed = parseSseChunk(buffer);
      buffer = parsed.rest;
      for (const message of parsed.messages) handleIndexEvent(message as IndexEvent);
    }
  } catch (e) {
    showToast("error", "Indexing failed", e instanceof Error ? e.message : String(e));
  } finally {
    indexStreaming = false;
    await refreshIndexStatus();
    // New facets and counts for the Files dialog.
    if (!librarySearch.hidden) {
      await loadFacets();
      if (!isSearchActive(readSearchState())) searchInfo.textContent = searchIdleHint();
    }
  }
}

indexReindexBtn.addEventListener("click", () => void startIndexRun(false));
indexRebuildBtn.addEventListener("click", () => void startIndexRun(true));

/** Apply a saved rendering mode: toggle toolbar button + push into alphaTab. */
function applyRenderingMode(mode: string): void {
  document.querySelectorAll<HTMLButtonElement>(".mode-btn").forEach((btn) =>
    btn.classList.toggle("active", btn.dataset.mode === mode)
  );
  api.settings.display.staveProfile =
    staveProfileMap[mode] ?? alphaTab.StaveProfile.ScoreTab;
}

/** Apply a saved layout mode: toggle toolbar button + push into alphaTab. */
function applyLayoutMode(layout: string): void {
  document.querySelectorAll<HTMLButtonElement>(".layout-btn").forEach((btn) =>
    btn.classList.toggle("active", btn.dataset.layout === layout)
  );
  api.settings.display.layoutMode =
    layoutModeMap[layout] ?? alphaTab.LayoutMode.Page;
}

/** Apply a saved zoom scale: sync slider readout + push into alphaTab. */
function applyZoomScale(scale: number): void {
  const pct = Math.round(scale * 100);
  zoomSlider.value = String(pct);
  zoomValue.textContent = `${pct}%`;
  api.settings.display.scale = scale;
}

function saveSettings(): void {
  const mode    = settingsMode.value;
  const layout  = settingsLayout.value;
  const zoomPct = parseInt(settingsZoom.value, 10);
  const scale   = (isNaN(zoomPct) ? 100 : zoomPct) / 100;
  const soundfont = settingsSoundfont.value.trim();
  const previousSoundfont = localStorage.getItem(PREF_SOUNDFONT);

  localStorage.setItem(PREF_MODE, mode);
  localStorage.setItem(PREF_LAYOUT, layout);
  localStorage.setItem(PREF_SCALE, String(scale));
  if (soundfont) {
    localStorage.setItem(PREF_SOUNDFONT, soundfont);
  } else {
    localStorage.removeItem(PREF_SOUNDFONT);
  }

  applyRenderingMode(mode);
  applyLayoutMode(layout);
  applyZoomScale(scale);
  api.updateSettings();
  api.render();
  reloadSoundFontIfChanged(previousSoundfont);

  showToast("success", "Settings saved");
  closeSettings();
}

function resetSettings(): void {
  const previousSoundfont = localStorage.getItem(PREF_SOUNDFONT);
  localStorage.removeItem(PREF_MODE);
  localStorage.removeItem(PREF_LAYOUT);
  localStorage.removeItem(PREF_SCALE);
  localStorage.removeItem(PREF_SOUNDFONT);
  loadSettingsFromStorage();

  applyRenderingMode(DEFAULT_MODE);
  applyLayoutMode(DEFAULT_LAYOUT);
  applyZoomScale(parseFloat(DEFAULT_SCALE));
  api.updateSettings();
  api.render();
  reloadSoundFontIfChanged(previousSoundfont);

  showToast("info", "Settings reset to defaults");
}

settingsBtn.addEventListener("click", openSettings);
settingsClose.addEventListener("click", closeSettings);
settingsSave.addEventListener("click", saveSettings);
settingsReset.addEventListener("click", resetSettings);

settingsZoom.addEventListener("input", () => {
  settingsZoomVal.textContent = `${settingsZoom.value}%`;
});

// Click outside modal closes it
settingsModal.addEventListener("mousedown", (e) => {
  if (e.target === settingsModal) closeSettings();
});

// ── Keyboard shortcuts help modal (Part 9.3) ─────────────────────────────────
const shortcutsBtn   = document.getElementById("shortcuts-btn") as HTMLButtonElement;
const shortcutsModal = document.getElementById("shortcuts-modal")!;
const shortcutsClose = document.getElementById("shortcuts-close") as HTMLButtonElement;

function openShortcuts(): void  { shortcutsModal.classList.add("visible"); }
function closeShortcuts(): void { shortcutsModal.classList.remove("visible"); }

shortcutsBtn.addEventListener("click", openShortcuts);
shortcutsClose.addEventListener("click", closeShortcuts);
shortcutsModal.addEventListener("mousedown", (e) => {
  if (e.target === shortcutsModal) closeShortcuts();
});

// ── URL ?id= auto-load ────────────────────────────────────────────────────────
const urlId = new URLSearchParams(location.search).get("id");
if (urlId) loadScore(urlId);
