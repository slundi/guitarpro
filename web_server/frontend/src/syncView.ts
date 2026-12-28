// The panel that lines a recording up with the score (Roadmap-audio-sync
// phase 3). It stays open while the page is used: the recording has to play.

import {
  BAR_ONE,
  MAX_TEMPO_FACTOR,
  MIN_TEMPO_FACTOR,
  audioAt,
  nudged,
  passesOf,
  syncMap,
  withAnchor,
  type Anchor,
  type Sync,
  type TimedBar,
} from "./audioSync";
import { element, toolButton } from "./domKit";
import { t } from "./i18n";

/** What the panel reads and changes: the recording being played. */
export interface Synced {
  sync: () => Sync;
  bars: () => readonly TimedBar[];
  /** The score's written bars, and how many when the sync was saved. */
  barCount: () => number;
  savedBarCount: () => number | null;
  /** The written tempo at the start. */
  tempo: () => number;
  /** In the file, milliseconds. */
  position: () => number;
  duration: () => number;
  seek: (ms: number) => void;
  change: (sync: Sync) => void;
  /** Back to the sync before the last change. */
  undo: () => void;
  canUndo: () => boolean;
  /** The recording's address. */
  url: () => string | null;
  error: (title: string) => void;
}

const NUDGES = [-100, -10, 10, 100];

/** "1:02.35" (negative: before the file). */
export function formatPrecise(milliseconds: number): string {
  const hundredths = Math.round(Math.abs(milliseconds) / 10);
  const minutes = Math.floor(hundredths / 6000);
  const seconds = ((hundredths % 6000) / 100).toFixed(2).padStart(5, "0");
  return `${milliseconds < 0 && hundredths > 0 ? "−" : ""}${minutes}:${seconds}`;
}

export function initSyncView(synced: Synced, toggleEditor: () => void) {
  const panel = document.getElementById("sync-panel")!;
  const openButton = document.getElementById("source-sync-btn") as HTMLButtonElement;
  let built = false;

  const button = (label: string, onClick: () => void, title?: string): HTMLButtonElement => {
    const made = element("button", undefined, label);
    made.type = "button";
    if (title) made.title = title;
    made.addEventListener("click", onClick);
    return made;
  };
  const row = (...content: (Node | string)[]): HTMLElement => {
    const made = element("div", "sync-row");
    made.append(...content);
    return made;
  };

  const slider = element("input");
  const time = element("span", "sync-time");
  const offset = element("span", "sync-time");
  const bpm = element("input");
  const bpmHint = element("span", "popover-hint");
  const bar = element("input");
  const pass = element("select");
  const points = element("div", "sync-points");
  const warning = element("div", "sync-warning");

  /** Mark `place` as being where the recording is now. */
  function mark(place: Omit<Anchor, "ms">): void {
    const sync = synced.sync();
    const anchors = withAnchor(sync.anchors, { ...place, ms: Math.round(synced.position()) }, synced.bars());
    if (anchors) synced.change({ ...sync, anchors });
    else synced.error(t("audio.sync.backwards"));
  }

  const markedBar = (): number => Math.min(synced.barCount(), Math.max(1, Math.round(Number(bar.value)) || 1)) - 1;

  function showPasses(): void {
    const passes = passesOf(synced.bars(), markedBar());
    const chosen = Math.min(Number(pass.value) || 0, Math.max(0, passes - 1));
    pass.replaceChildren(...Array.from({ length: passes }, (_, index) => {
      const option = element("option", undefined, t("audio.sync.pass", { pass: index + 1 }));
      option.value = String(index);
      return option;
    }));
    pass.value = String(chosen);
    pass.hidden = passes < 2;
  }

  function build(): void {
    built = true;
    const head = element("div", "popover-head");
    head.append(element("span", "popover-title", t("audio.sync.title")), toolButton("✕", t("common.close"), false, () => close()));

    slider.type = "range";
    slider.min = "0";
    slider.step = "10";
    slider.setAttribute("aria-label", t("audio.sync.file"));
    slider.addEventListener("input", () => synced.seek(Number(slider.value)));

    bpm.type = "number";
    bpm.step = "0.1";
    bpm.addEventListener("change", () => {
      const factor = Number(bpm.value) / synced.tempo();
      if (Number.isFinite(factor) && factor > 0) {
        synced.change({ ...synced.sync(), tempoFactor: Math.min(MAX_TEMPO_FACTOR, Math.max(MIN_TEMPO_FACTOR, factor)) });
      }
    });
    const tempo = element("label");
    tempo.append(t("audio.sync.tempo"), " ", bpm);

    bar.type = "number";
    bar.min = "1";
    bar.value = "1";
    bar.addEventListener("input", showPasses);
    bar.addEventListener("keydown", (event) => {
      if (event.key === "Enter") mark({ bar: markedBar(), occurrence: Number(pass.value) || 0, position: 0 });
    });
    const barField = element("label");
    barField.append(t("audio.sync.bar"), " ", bar);

    panel.replaceChildren(
      head,
      warning,
      row(slider, time),
      row(
        button(t("audio.sync.barOne"), () => mark(BAR_ONE)),
        ...NUDGES.map((delta) =>
          button(`${delta > 0 ? "+" : "−"}${Math.abs(delta)}`, () => {
            const sync = synced.sync();
            synced.change({ ...sync, anchors: nudged(sync.anchors, delta) });
          }, t("audio.sync.nudge", { milliseconds: delta })),
        ),
        offset,
      ),
      row(barField, pass, button(t("audio.sync.here"), () => mark({ bar: markedBar(), occurrence: Number(pass.value) || 0, position: 0 }))),
      row(tempo, bpmHint),
      points,
      element("div", "popover-hint", t("audio.sync.hint")),
      row(
        button(t("audio.sync.editor"), () => {
          close();
          toggleEditor();
        }),
        button(t("audio.sync.reset"), () => synced.change({ tempoFactor: 1, anchors: [] })),
      ),
    );
  }

  /** The recording's position only: called as it plays. */
  function moved(): void {
    if (panel.hidden) return;
    const position = synced.position();
    if (document.activeElement !== slider) slider.value = String(position);
    time.textContent = `${formatPrecise(position)} / ${formatPrecise(synced.duration())}`;
  }

  /** Show the sync as it is now. */
  function update(): void {
    if (panel.hidden) return;
    const sync = synced.sync();
    const bars = synced.bars();
    slider.max = String(synced.duration());
    const map = syncMap(sync, bars);
    offset.textContent = t("audio.sync.offset", { time: formatPrecise(audioAt(map, 0)) });
    const fitted = sync.anchors.length > 1;
    const [first, second] = map;
    const factor = fitted && first && second ? (second.score - first.score) / (second.audio - first.audio) : sync.tempoFactor;
    if (document.activeElement !== bpm) bpm.value = (synced.tempo() * factor).toFixed(1);
    bpm.disabled = fitted;
    bpmHint.textContent = fitted ? t("audio.sync.fitted") : t("audio.sync.written", { tempo: synced.tempo() });
    bar.max = String(synced.barCount());
    showPasses();
    points.replaceChildren(...sync.anchors.map((anchor) => {
      const chip = element("span", "sync-point");
      const name = passesOf(bars, anchor.bar) > 1
        ? t("audio.sync.pointPass", { bar: anchor.bar + 1, pass: anchor.occurrence + 1, time: formatPrecise(anchor.ms) })
        : t("audio.sync.point", { bar: anchor.bar + 1, time: formatPrecise(anchor.ms) });
      chip.append(name, toolButton("✕", t("audio.sync.removePoint"), false, () => {
        synced.change({ ...sync, anchors: sync.anchors.filter((each) => each !== anchor) });
      }));
      return chip;
    }));
    const saved = synced.savedBarCount();
    const differs = saved !== null && saved !== synced.barCount() && (sync.anchors.length > 0 || sync.tempoFactor !== 1);
    warning.hidden = !differs;
    warning.textContent = differs ? t("audio.sync.barCount", { saved: saved!, bars: synced.barCount() }) : "";
    moved();
  }

  function close(): boolean {
    if (panel.hidden) return false;
    panel.hidden = true;
    openButton.setAttribute("aria-expanded", "false");
    return true;
  }

  openButton.addEventListener("click", () => {
    if (close()) return;
    if (!built) build();
    panel.hidden = false;
    openButton.setAttribute("aria-expanded", "true");
    update();
  });

  return { update, moved, close };
}
