// The chord alternatives popover (Roadmap-web 19.2): two lists of
// diagrams, cheapest first — the same notes elsewhere on the neck, and
// other voicings of a block chord — the written one marked, the one shown
// highlighted. `main.ts` finds the chord, asks the server and applies a
// pick; this draws and reports clicks.

import {
  type Alternative,
  type AlternativeKind,
  type Alternatives,
  type ChordDiagramModel,
  diagramOf,
  formatEffort,
} from "./chordAlternatives";
import { element } from "./domKit";
import { t } from "./i18n";

const SVG_NS = "http://www.w3.org/2000/svg";
/** Diagram geometry (px). */
const STRING_GAP = 11;
const FRET_GAP = 13;
const PAD_X = 14;
const PAD_TOP = 14;
const PAD_BOTTOM = 4;
const DOT_RADIUS = 5;

export type PopoverState =
  | { kind: "loading" }
  | { kind: "failed"; detail: string }
  | { kind: "no-tab" }
  | { kind: "ready"; alternatives: Alternatives; block: boolean };

export interface ChordPopoverView {
  /** "Am", "C/G". */
  name: string;
  /** 1-based. */
  bar: number;
  stringCount: number;
  state: PopoverState;
  /** Some beat of the chord is played otherwise than written. */
  changed: boolean;
  isShown(alternative: Alternative, kind: AlternativeKind): boolean;
  onPick(alternative: Alternative, kind: AlternativeKind): void;
  onWritten(): void;
  onClose(): void;
}

function svg<K extends keyof SVGElementTagNameMap>(tag: K, attributes: Record<string, string | number>): SVGElementTagNameMap[K] {
  const created = document.createElementNS(SVG_NS, tag);
  for (const [name, value] of Object.entries(attributes)) created.setAttribute(name, String(value));
  return created;
}

/** A chord diagram: strings upright, the lowest on the left; fingers on
 * the dots, barres as bars, open and unplayed strings above. */
export function diagramSvg(model: ChordDiagramModel): SVGSVGElement {
  const width = PAD_X * 2 + STRING_GAP * Math.max(1, model.strings - 1);
  const height = PAD_TOP + FRET_GAP * model.rows + PAD_BOTTOM;
  const root = svg("svg", { width, height, viewBox: `0 0 ${width} ${height}`, class: "chord-diagram", "aria-hidden": "true" });
  const stringX = (string: number) => PAD_X + STRING_GAP * (string - 1);
  const fretY = (fret: number) => PAD_TOP + FRET_GAP * (fret - model.firstFret + 0.5);
  for (let string = 1; string <= model.strings; string++) {
    root.append(svg("line", { x1: stringX(string), y1: PAD_TOP, x2: stringX(string), y2: PAD_TOP + FRET_GAP * model.rows, class: "chord-diagram-string" }));
  }
  for (let row = 0; row <= model.rows; row++) {
    const y = PAD_TOP + FRET_GAP * row;
    const nut = row === 0 && model.firstFret === 1;
    root.append(svg("line", { x1: stringX(1), y1: y, x2: stringX(model.strings), y2: y, class: nut ? "chord-diagram-nut" : "chord-diagram-fret" }));
  }
  if (model.firstFret > 1) {
    const label = svg("text", { x: 2, y: fretY(model.firstFret) + 3, class: "chord-diagram-label" });
    label.textContent = String(model.firstFret);
    root.append(label);
  }
  for (const string of model.open) {
    root.append(svg("circle", { cx: stringX(string), cy: PAD_TOP - 6, r: 3, class: "chord-diagram-open" }));
  }
  for (const string of model.muted) {
    const mark = svg("text", { x: stringX(string), y: PAD_TOP - 3, class: "chord-diagram-muted" });
    mark.textContent = "×";
    root.append(mark);
  }
  for (const barre of model.barres) {
    const y = fretY(barre.fret);
    root.append(svg("rect", {
      x: stringX(barre.low_string) - DOT_RADIUS,
      y: y - DOT_RADIUS,
      width: stringX(barre.high_string) - stringX(barre.low_string) + DOT_RADIUS * 2,
      height: DOT_RADIUS * 2,
      rx: DOT_RADIUS,
      class: "chord-diagram-dot",
    }));
  }
  for (const dot of model.dots) {
    const underBarre = model.barres.some((barre) =>
      barre.finger === dot.finger && barre.fret === dot.fret && dot.string >= barre.low_string && dot.string <= barre.high_string
    );
    const cx = stringX(dot.string);
    const cy = fretY(dot.fret);
    if (!underBarre) root.append(svg("circle", { cx, cy, r: DOT_RADIUS, class: "chord-diagram-dot" }));
    if (dot.finger > 0 && (!underBarre || barreLabelString(model, dot) === dot.string)) {
      const finger = svg("text", { x: cx, y: cy + 3, class: "chord-diagram-finger" });
      finger.textContent = String(dot.finger);
      root.append(finger);
    }
  }
  return root;
}

/** A barre's finger is written once, on its lowest string. */
function barreLabelString(model: ChordDiagramModel, dot: { string: number; fret: number; finger: number }): number {
  const barre = model.barres.find((candidate) => candidate.finger === dot.finger && candidate.fret === dot.fret);
  return barre ? barre.low_string : dot.string;
}

function card(view: ChordPopoverView, alternative: Alternative, kind: AlternativeKind): HTMLButtonElement {
  const shown = view.isShown(alternative, kind);
  const button = element("button", "chord-alt");
  button.type = "button";
  button.classList.toggle("shown", shown);
  button.classList.toggle("impossible", alternative.impossible);
  button.setAttribute("aria-pressed", String(shown));
  button.append(diagramSvg(diagramOf(alternative.notes, alternative.barres, view.stringCount)));
  const effort = element("span", "chord-alt-effort", t("chordAlt.effort", { value: formatEffort(alternative.total) }));
  button.append(effort);
  const tags: string[] = [];
  if (alternative.written) tags.push(t("chordAlt.written"));
  if (alternative.impossible) tags.push(t("chordAlt.impossible"));
  if (tags.length > 0) button.append(element("span", "chord-alt-tag", tags.join(" · ")));
  button.title = t("chordAlt.effort.title", { shape: formatEffort(alternative.shape), moves: formatEffort(alternative.moves) });
  button.addEventListener("click", () => view.onPick(alternative, kind));
  return button;
}

function section(heading: string, title: string, body: HTMLElement[]): HTMLElement {
  const block = element("section", "chord-alt-section");
  const head = element("h3", "chord-alt-heading", heading);
  head.title = title;
  const list = element("div", "chord-alt-list");
  list.append(...body);
  block.append(head, list);
  return block;
}

/** Fill `panel` with the popover for `view`. */
export function renderChordPopover(panel: HTMLElement, view: ChordPopoverView): void {
  panel.replaceChildren();
  const header = element("div", "chord-alt-header");
  header.append(element("strong", "chord-alt-name", t("chordAlt.title", { name: view.name, bar: view.bar })));
  if (view.changed) {
    const written = element("button", "chord-alt-restore", t("chordAlt.restore"));
    written.type = "button";
    written.title = t("chordAlt.restore.title");
    written.addEventListener("click", () => view.onWritten());
    header.append(written);
  }
  const close = element("button", "chord-alt-close", "×");
  close.type = "button";
  close.title = t("chordAlt.close");
  close.setAttribute("aria-label", t("chordAlt.close"));
  close.addEventListener("click", () => view.onClose());
  header.append(close);
  panel.append(header);

  const state = view.state;
  if (state.kind === "loading") {
    panel.append(element("p", "chord-alt-note", t("chordAlt.loading")));
    return;
  }
  if (state.kind === "failed") {
    const note = element("p", "chord-alt-note error", t("chordAlt.failed"));
    note.title = state.detail;
    panel.append(note);
    return;
  }
  if (state.kind === "no-tab") {
    panel.append(element("p", "chord-alt-note", t("chordAlt.noTab")));
    return;
  }
  const { alternatives, block } = state;
  panel.append(section(
    t("chordAlt.same"),
    t("chordAlt.same.title"),
    alternatives.same_notes.map((alternative) => card(view, alternative, "same")),
  ));
  const voicings: HTMLElement[] = block
    ? alternatives.voicings.map((alternative) => card(view, alternative, "voicing"))
    : [element("p", "chord-alt-note", t("chordAlt.arpeggio"))];
  if (block && voicings.length === 0) voicings.push(element("p", "chord-alt-note", t("chordAlt.none")));
  panel.append(section(t("chordAlt.voicings"), t("chordAlt.voicings.title"), voicings));
}

/** Where a popover `width` × `height` opens for a click at (`x`, `y`):
 * below and right of it, kept inside a `viewWidth` × `viewHeight` view. */
export function popoverPlace(x: number, y: number, width: number, height: number, viewWidth: number, viewHeight: number): { left: number; top: number } {
  const margin = 8;
  const left = Math.max(margin, Math.min(x, viewWidth - width - margin));
  const below = y + 12;
  const top = below + height <= viewHeight - margin ? below : Math.max(margin, y - height - 12);
  return { left, top };
}
