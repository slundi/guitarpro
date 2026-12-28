// Overlays › Scales in a score tab: the scale each shown track plays in,
// passage by passage (scales.ts) — its name above the bar where it starts
// (alphaTab beat text, on one line with the Setups labels), the passages in
// the Tracks sidebar (click: go there), a popover of the other scales that
// fit (click a name), and its notes on the instrument view (`marksAt`).
// Detected from the loaded model's sounding notes, so a transposition
// renames them.

import type * as alphaTab from "@coderline/alphatab";

import type { BeatTexts } from "./beatTexts";
import { pitchClassName } from "./chords";
import { popoverPlace } from "./chordPopover";
import { element } from "./domKit";
import { t, translateKey } from "./i18n";
import type { ScaleMarks } from "./instrument";
import type { ScaleMark } from "./renderer/scales";
import {
  type ScaleGuess,
  type ScalePassage,
  detectScales,
  formatFit,
  passageAt,
  scaleBarsOf,
  scaleFlats,
  scalePitchClasses,
} from "./scales";

export interface ScalesViewDeps {
  score(): alphaTab.model.Score | null;
  /** Indexes of the tracks shown. */
  shownTracks(): number[];
  /** Render the score again (the labels changed). */
  render(): void;
  /** The text above beats, shared with the other overlays. */
  texts: BeatTexts;
  /** 1-based. */
  jumpToBar(bar: number): void;
  /** The scales changed (the instrument view redraws its marks). */
  changed(): void;
}

export interface ScalesView {
  /** The model's notes are new or changed (loaded, transposed, chords
   * played otherwise): detect again; render when `render` and the labels
   * changed. */
  notesChanged(render: boolean): void;
  /** The shown tracks may have changed. */
  tracksChanged(): void;
  /** The cursor or playback is at `bar` (1-based). */
  showBar(bar: number): void;
  /** The scale of `track` at `bar` (0-based) for the instrument view, or
   * `null` (overlay off, no scale there). */
  marksAt(track: number, bar: number): ScaleMarks | null;
  /** Its name, or `null`. */
  nameAt(track: number, bar: number): string | null;
  /** The named passages, for our renderer; `null` while the overlay is off. */
  marks(): ScaleMark[] | null;
  /** Whether `beat` carries a scale label. */
  isLabel(beat: alphaTab.model.Beat): boolean;
  /** Open the other scales of the label on `beat`, at (`x`, `y`) of the page. */
  open(beat: alphaTab.model.Beat, x: number, y: number): void;
}

const PREF_OVERLAY = "scalesOverlay";

function readOverlayPref(): boolean {
  try {
    return localStorage.getItem(PREF_OVERLAY) === "on";
  } catch {
    return false;
  }
}

function writeOverlayPref(on: boolean): void {
  try {
    localStorage.setItem(PREF_OVERLAY, on ? "on" : "off");
  } catch {
    // Not remembered: off next time.
  }
}

/** One track's passages, and whether its key signature has flats at each. */
interface TrackScales {
  passages: ScalePassage[];
  keyFlats: boolean[];
}

interface Label {
  track: number;
  passage: ScalePassage;
}

/** "A minor pentatonic", spelled as its key would. */
export function scaleName(guess: ScaleGuess, keyFlats: boolean): string {
  const root = pitchClassName(guess.root, scaleFlats(guess.root, guess.kind, keyFlats));
  return t("scales.name", { root, scale: translateKey(`scales.kind.${guess.kind}`) });
}

/** The scale's notes from its root: "A C D E G". */
function scaleNotes(guess: ScaleGuess, keyFlats: boolean): string {
  const flats = scaleFlats(guess.root, guess.kind, keyFlats);
  return scalePitchClasses(guess.root, guess.kind)
    .map((pc) => pitchClassName(pc, flats))
    .join(" ");
}

export function initScalesView(deps: ScalesViewDeps): ScalesView {
  const button = document.getElementById("scales-btn") as HTMLButtonElement;
  const divider = document.getElementById("scales-divider")!;
  const label = document.getElementById("scales-label")!;
  const section = document.getElementById("scales-info")!;
  const popover = element("div", "chord-popover scale-popover");
  popover.setAttribute("role", "dialog");
  popover.hidden = true;
  document.body.appendChild(popover);

  let overlay = readOverlayPref();
  /** By track index; drum tracks have none. */
  let scales = new Map<number, TrackScales>();
  let labels = new Map<alphaTab.model.Beat, Label>();
  let shownKey = "";
  let bar = 0;

  const keyFlatsAt = (track: number, index: number): boolean => scales.get(track)?.keyFlats[index] ?? false;

  function detect(score: alphaTab.model.Score): void {
    scales = new Map();
    if (!overlay) return;
    for (const track of score.tracks) {
      const bars = scaleBarsOf(track);
      if (!bars) continue;
      const keyFlats = score.masterBars.map((_, index) => (track.staves[0]?.bars[index]?.keySignature ?? 0) < 0);
      scales.set(track.index, { passages: detectScales(bars), keyFlats });
    }
  }

  /** Each passage's name on the first beat of its first bar. */
  function putLabels(score: alphaTab.model.Score): boolean {
    labels = new Map();
    const entries: Array<[alphaTab.model.Beat, string]> = [];
    for (const [index, { passages }] of scales) {
      for (const passage of passages) {
        const guess = passage.guesses[0];
        const beat = score.tracks[index]?.staves[0]?.bars[passage.first]?.voices[0]?.beats[0];
        if (!guess || !beat) continue;
        entries.push([beat, scaleName(guess, keyFlatsAt(index, passage.first))]);
        labels.set(beat, { track: index, passage });
      }
    }
    return deps.texts.set("scale", entries);
  }

  // ── Sidebar ───────────────────────────────────────────────────────────────

  function renderSection(): void {
    divider.hidden = !overlay;
    label.hidden = !overlay;
    section.replaceChildren();
    if (!overlay) return;
    const score = deps.score();
    if (!score) return;
    const shown = deps.shownTracks().filter((index) => scales.has(index));
    if (shown.length === 0) {
      section.append(element("p", "scales-note", t("scales.noTrack")));
      return;
    }
    for (const index of shown) {
      if (shown.length > 1) section.append(element("div", "scales-track", score.tracks[index]?.name ?? ""));
      for (const passage of scales.get(index)?.passages ?? []) {
        const guess = passage.guesses[0];
        const item = element("button", "scales-item");
        item.type = "button";
        item.dataset.first = String(passage.first);
        item.dataset.last = String(passage.last);
        item.title = t("scales.go.title", { bar: passage.first + 1 });
        item.append(
          element("span", "scales-bars", t("scales.bars", { first: passage.first + 1, last: passage.last + 1 })),
          element("span", guess ? "scales-name" : "scales-name unknown", guess ? scaleName(guess, keyFlatsAt(index, passage.first)) : t("scales.unknown")),
        );
        item.addEventListener("click", () => deps.jumpToBar(passage.first + 1));
        section.append(item);
      }
    }
    markBar();
  }

  function markBar(): void {
    for (const item of section.querySelectorAll<HTMLElement>(".scales-item")) {
      const inside = Number(item.dataset.first) <= bar && bar <= Number(item.dataset.last);
      item.classList.toggle("current", inside);
    }
  }

  // ── Popover ───────────────────────────────────────────────────────────────

  function close(): void {
    popover.hidden = true;
    popover.replaceChildren();
  }

  function open(beat: alphaTab.model.Beat, x: number, y: number): void {
    const found = labels.get(beat);
    const score = deps.score();
    if (!found || !score) return;
    const { track, passage } = found;
    const keyFlats = keyFlatsAt(track, passage.first);
    const shown = passage.guesses[0];
    if (!shown) return;
    const closeButton = element("button", "chord-alt-close", "✕");
    closeButton.type = "button";
    closeButton.title = t("chordAlt.close");
    closeButton.setAttribute("aria-label", t("chordAlt.close"));
    closeButton.addEventListener("click", close);
    const header = element("div", "chord-alt-header");
    header.append(
      element("span", "chord-alt-name", t("scales.popover.title", { name: scaleName(shown, keyFlats), first: passage.first + 1, last: passage.last + 1 })),
      closeButton,
    );
    const list = element("div", "scale-alt-list");
    passage.guesses.forEach((guess, index) => {
      const row = element("div", index === 0 ? "scale-alt shown" : "scale-alt");
      const fit = element("span", "scale-alt-fit", formatFit(guess.fit));
      fit.title = t("scales.popover.fit.title");
      row.append(element("span", "scale-alt-name", scaleName(guess, keyFlats)), fit, element("span", "scale-alt-notes", scaleNotes(guess, keyFlats)));
      // Four cells a row (the grid's columns).
      row.append(index === 0 ? element("span", "chord-alt-tag", t("scales.popover.shown")) : element("span"));
      list.append(row);
    });
    popover.replaceChildren(header, element("p", "chord-alt-heading", t("scales.popover.heading")), list);
    popover.setAttribute("aria-label", scaleName(shown, keyFlats));
    popover.hidden = false;
    const place = popoverPlace(x, y, popover.offsetWidth, popover.offsetHeight, window.innerWidth, window.innerHeight);
    popover.style.left = `${place.left}px`;
    popover.style.top = `${place.top}px`;
  }

  // Escape or a click elsewhere closes it (before the page's own Escape).
  document.addEventListener(
    "keydown",
    (event) => {
      if (event.key !== "Escape" || popover.hidden) return;
      close();
      event.stopPropagation();
    },
    true,
  );
  document.addEventListener(
    "mousedown",
    (event) => {
      if (!popover.hidden && event.target instanceof Node && !popover.contains(event.target)) close();
    },
    true,
  );

  // ── Overlay ───────────────────────────────────────────────────────────────

  function refresh(render: boolean): void {
    close();
    const score = deps.score();
    if (score) {
      detect(score);
      const changed = putLabels(score);
      if (render && changed) deps.render();
    } else {
      scales = new Map();
      labels = new Map();
    }
    renderSection();
    deps.changed();
  }

  function showButton(): void {
    button.classList.toggle("active", overlay);
    button.setAttribute("aria-checked", String(overlay));
  }

  button.addEventListener("click", () => {
    overlay = !overlay;
    writeOverlayPref(overlay);
    showButton();
    refresh(true);
  });
  showButton();
  renderSection();

  function passageOf(track: number, index: number): ScalePassage | null {
    const found = scales.get(track);
    return found ? passageAt(found.passages, index) : null;
  }

  return {
    notesChanged: refresh,
    tracksChanged() {
      const key = deps.shownTracks().join(",");
      if (key === shownKey) return;
      shownKey = key;
      renderSection();
    },
    showBar(next) {
      if (next - 1 === bar) return;
      bar = next - 1;
      markBar();
    },
    marksAt(track, index) {
      const guess = passageOf(track, index)?.guesses[0];
      return guess ? { root: guess.root, pitchClasses: scalePitchClasses(guess.root, guess.kind) } : null;
    },
    nameAt(track, index) {
      const passage = passageOf(track, index);
      const guess = passage?.guesses[0];
      return passage && guess ? scaleName(guess, keyFlatsAt(track, passage.first)) : null;
    },
    marks() {
      if (!overlay) return null;
      return [...scales].flatMap(([track, { passages }]) =>
        passages.flatMap((passage) => {
          const guess = passage.guesses[0];
          if (!guess) return [];
          return [{
            track,
            first: passage.first,
            last: passage.last,
            name: scaleName(guess, keyFlatsAt(track, passage.first)),
            root: guess.root,
            intervals: scalePitchClasses(0, guess.kind),
          }];
        }),
      );
    },
    isLabel: (beat) => labels.has(beat),
    open,
  };
}
