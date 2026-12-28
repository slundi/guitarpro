// The tap editor (Roadmap-audio-sync phase 4), a tab of the bottom panel: the
// recording's waveform with a marker per played bar. Tap on the downbeats as
// it plays, drag a marker to fix it, remove one to have it worked out again.

import { passesOf } from "./audioSync";
import { element, toolButton } from "./domKit";
import { t } from "./i18n";
import { formatPrecise, type Synced } from "./syncView";
import { barStart, dragged, loudestBetween, markerNear, markers, peaksOf, removed, tapped, type Marker } from "./tapEditor";

const MIN_ZOOM = 5;
const MAX_ZOOM = 400;
const DEFAULT_ZOOM = 50;
/** How close (pixels) a press is to take a marker. */
const GRAB_PX = 6;
/** Room above the waveform for the bar numbers. */
const LABELS_PX = 14;
/** The waveform is decoded at this rate: enough to draw, and a long song
 * takes tens of megabytes rather than hundreds. */
const DECODE_RATE = 8000;

export function initTapView(synced: Synced, close: () => void) {
  const panel = document.getElementById("tap-panel")!;
  let built = false;
  let peaks: Float32Array | null = null;
  /** The recording the peaks (or the attempt) are of. */
  let peaksUrl: string | null = null;
  let zoom = DEFAULT_ZOOM;
  /** The played bar the next tap places (index into the markers). */
  let selected = 0;
  let every = 1;
  let looped: number | null = null;
  let drag: { index: number; ms: number; moved: boolean; from: number } | null = null;
  let frame: number | undefined;
  let playhead = 0;

  const toolbar = element("div", "tap-toolbar");
  const status = element("span", "tap-status");
  const scroll = element("div", "tap-scroll");
  const space = element("div", "tap-space");
  const canvas = element("canvas");
  let loopButton: HTMLButtonElement;
  let undoButton: HTMLButtonElement;
  let removeButton: HTMLButtonElement;

  const all = (): Marker[] => markers(synced.sync(), synced.bars());
  const msAt = (event: MouseEvent): number => ((scroll.scrollLeft + event.clientX - canvas.getBoundingClientRect().left) / zoom) * 1000;

  function select(index: number): void {
    selected = Math.min(Math.max(0, index), Math.max(0, synced.bars().length - 1));
  }

  function save(anchors: ReturnType<typeof tapped>): boolean {
    if (!anchors) {
      synced.error(t("audio.sync.backwards"));
      return false;
    }
    synced.change({ ...synced.sync(), anchors });
    return true;
  }

  /** The key: the selected bar starts now. */
  function tap(): void {
    const bar = synced.bars()[selected];
    if (!bar) return;
    if (save(tapped(synced.sync().anchors, barStart(bar), synced.position(), synced.bars()))) select(selected + every);
  }

  function remove(): void {
    const bar = synced.bars()[selected];
    if (bar) save(removed(synced.sync().anchors, barStart(bar)));
  }

  function loop(): void {
    looped = looped === null ? selected : null;
    loopButton.setAttribute("aria-pressed", String(looped !== null));
    loopButton.classList.toggle("active", looped !== null);
    if (looped !== null) synced.seek(Math.max(0, all()[looped]?.ms ?? 0));
  }

  /** Back to the looped bar once past it (or before it). */
  function keepLooping(list: readonly Marker[]): void {
    if (looped === null) return;
    const start = list[looped]?.ms;
    if (start === undefined) return;
    const end = list[looped + 1]?.ms ?? synced.duration();
    const position = synced.position();
    if (position >= end || position < start - 250) synced.seek(Math.max(0, start));
  }

  function zoomBy(factor: number): void {
    const middle = (scroll.scrollLeft + scroll.clientWidth / 2) / zoom;
    zoom = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom * factor));
    layout();
    scroll.scrollLeft = middle * zoom - scroll.clientWidth / 2;
  }

  function layout(): void {
    space.style.width = `${Math.ceil((synced.duration() / 1000) * zoom)}px`;
  }

  function draw(list: readonly Marker[]): void {
    const width = scroll.clientWidth;
    const height = scroll.clientHeight;
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    const context = canvas.getContext("2d");
    if (!context) return;
    const style = getComputedStyle(panel);
    const color = (name: string): string => style.getPropertyValue(name).trim() || style.color;
    const left = scroll.scrollLeft;
    const x = (ms: number): number => (ms / 1000) * zoom - left;
    const middle = LABELS_PX + (height - LABELS_PX) / 2;
    context.clearRect(0, 0, width, height);
    context.font = "11px sans-serif";

    if (peaks) {
      context.fillStyle = color("--text-muted");
      for (let column = 0; column < width; column += 1) {
        const from = ((left + column) / zoom) * 1000;
        const loudest = loudestBetween(peaks, from, from + 1000 / zoom);
        const half = Math.max(0.5, (loudest * (height - LABELS_PX)) / 2);
        if (from < synced.duration()) context.fillRect(column, middle - half, 1, half * 2);
      }
    }

    let labelled = Number.NEGATIVE_INFINITY;
    list.forEach((marker, index) => {
      const ms = drag?.index === index && drag.moved ? drag.ms : marker.ms;
      const at = x(ms);
      if (at < -40 || at > width + 40) return;
      const current = index === selected;
      context.strokeStyle = current ? color("--accent") : color("--text-soft");
      context.lineWidth = current || marker.anchored ? 2 : 1;
      context.setLineDash(marker.anchored ? [] : [3, 3]);
      context.beginPath();
      context.moveTo(at, LABELS_PX);
      context.lineTo(at, height);
      context.stroke();
      context.setLineDash([]);
      context.fillStyle = context.strokeStyle;
      if (marker.anchored) context.fillRect(at - 4, LABELS_PX, 8, 6);
      // Numbers that would overlap are left out.
      if (current || at - labelled > 26) {
        context.fillText(String(marker.bar + 1), at + 2, 11);
        labelled = at;
      }
    });

    context.fillStyle = color("--text");
    context.fillRect(x(synced.position()), 0, 1, height);
  }

  function describe(list: readonly Marker[]): void {
    const marker = list[selected];
    if (!marker) return;
    const bar = passesOf(synced.bars(), marker.bar) > 1
      ? t("audio.tap.barPass", { bar: marker.bar + 1, pass: marker.occurrence + 1 })
      : t("audio.tap.bar", { bar: marker.bar + 1 });
    const text = t("audio.tap.next", { bar, time: formatPrecise(marker.ms) });
    if (status.textContent !== text) status.textContent = text;
    removeButton.disabled = !marker.anchored;
    undoButton.disabled = !synced.canUndo();
  }

  /** While shown: the recording moves. */
  function tick(): void {
    frame = undefined;
    if (panel.hidden) {
      looped = null;
      loopButton.setAttribute("aria-pressed", "false");
      loopButton.classList.remove("active");
      return;
    }
    const list = all();
    keepLooping(list);
    const position = synced.position();
    if (position !== playhead && !drag) {
      // Turn the page when the playhead leaves it.
      const at = (position / 1000) * zoom;
      if (at < scroll.scrollLeft || at > scroll.scrollLeft + scroll.clientWidth * 0.9) scroll.scrollLeft = at - scroll.clientWidth * 0.1;
      playhead = position;
    }
    layout();
    describe(list);
    draw(list);
    frame = requestAnimationFrame(tick);
  }

  async function load(): Promise<void> {
    const url = synced.url();
    if (!url || url === peaksUrl) return;
    peaksUrl = url;
    peaks = null;
    selected = 0;
    toolbar.classList.add("loading");
    try {
      const res = await fetch(url);
      if (!res.ok) throw new Error(res.statusText);
      const decoded = await new OfflineAudioContext(1, 1, DECODE_RATE).decodeAudioData(await res.arrayBuffer());
      const channels = Array.from({ length: decoded.numberOfChannels }, (_, index) => decoded.getChannelData(index));
      // Another recording may be playing by now.
      if (url === peaksUrl) peaks = peaksOf(channels, decoded.sampleRate);
    } catch (failure) {
      synced.error(`${t("audio.tap.noWaveform")} (${failure instanceof Error ? failure.message : String(failure)})`);
    } finally {
      toolbar.classList.remove("loading");
    }
  }

  function build(): void {
    built = true;
    const button = (label: string, title: string, onClick: () => void): HTMLButtonElement => {
      const made = element("button", undefined, label);
      made.type = "button";
      made.title = title;
      made.addEventListener("click", onClick);
      return made;
    };
    const everyInput = element("input");
    everyInput.type = "number";
    everyInput.min = "1";
    everyInput.max = "64";
    everyInput.value = "1";
    everyInput.addEventListener("input", () => {
      every = Math.max(1, Math.round(Number(everyInput.value)) || 1);
    });
    const everyField = element("label", "tap-every");
    everyField.append(t("audio.tap.every"), " ", everyInput);

    loopButton = button(t("audio.tap.loop"), t("audio.tap.loop.title"), loop);
    loopButton.setAttribute("aria-pressed", "false");
    undoButton = button(t("audio.tap.undo"), t("audio.tap.undo.title"), () => synced.undo());
    removeButton = button(t("audio.tap.remove"), t("audio.tap.remove.title"), remove);
    toolbar.append(
      button(t("audio.tap.tap"), t("audio.tap.tap.title"), tap),
      status,
      everyField,
      loopButton,
      removeButton,
      undoButton,
      toolButton("−", t("audio.tap.zoomOut"), false, () => zoomBy(1 / 1.5)),
      toolButton("+", t("audio.tap.zoomIn"), false, () => zoomBy(1.5)),
      element("span", "popover-hint tap-hint", t("audio.tap.hint")),
      toolButton("✕", t("common.close"), false, close),
    );
    space.append(canvas);
    scroll.append(space);
    panel.append(toolbar, scroll);

    canvas.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      const ms = msAt(event);
      const index = markerNear(all(), ms, (GRAB_PX / zoom) * 1000);
      if (index === null) {
        synced.seek(Math.max(0, ms));
        return;
      }
      select(index);
      drag = { index, ms, moved: false, from: event.clientX };
      canvas.setPointerCapture(event.pointerId);
    });
    canvas.addEventListener("pointermove", (event) => {
      if (!drag) return;
      drag.ms = msAt(event);
      drag.moved ||= Math.abs(event.clientX - drag.from) > 2;
    });
    canvas.addEventListener("pointerup", () => {
      const done = drag;
      drag = null;
      const bar = done?.moved ? synced.bars()[done.index] : undefined;
      if (bar && done) save(dragged(synced.sync().anchors, barStart(bar), done.ms, synced.bars()));
    });
    canvas.addEventListener("pointercancel", () => {
      drag = null;
    });
    scroll.addEventListener("wheel", (event) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      zoomBy(event.deltaY < 0 ? 1.25 : 0.8);
    }, { passive: false });
  }

  /** The panel may have been shown or hidden, or the recording changed. */
  function refresh(): void {
    if (panel.hidden) return;
    if (!built) build();
    void load();
    frame ??= requestAnimationFrame(tick);
  }

  return {
    refresh,
    tap,
    remove,
    loop,
    undo: () => synced.undo(),
    shown: () => !panel.hidden,
  };
}
