// The transport bar's Synth / Recording switch and its picker of recordings
// (Roadmap-audio-sync phase 2). A recording is an <audio> element of ours,
// driven by alphaTab's external media player.

import * as alphaTab from "@coderline/alphatab";

import {
  audioName,
  formatDuration,
  identitySyncPoints,
  playable,
  scoreMilliseconds,
  type AudioFile,
  type AudioLink,
  type PlayedBar,
} from "./audioSource";
import { element, textInput, toolButton } from "./domKit";
import { postEventStream } from "./eventStream";
import { t } from "./i18n";
import { closePopover, openPopover } from "./popover";

export interface AudioSourceDeps {
  api: alphaTab.AlphaTabApi;
  /** The loaded score's path; null for one without a file. */
  path: () => string | null;
  /** The score carries its own recording (GP8): nothing to choose. */
  embedded: () => boolean;
  transposed: () => boolean;
  /** The player changed: `synthAgain` when a synthesizer was made anew. */
  changed: (synthAgain: boolean) => void;
  error: (title: string, detail?: string) => void;
  parseError: (res: Response) => Promise<{ error: string; detail: string }>;
}

/** How often the cursor is told where the recording is. */
const POSITION_EVERY_MS = 50;
const SEARCH_AFTER_MS = 250;

export function initAudioSource(deps: AudioSourceDeps) {
  const { api } = deps;
  const group = document.getElementById("audio-source")!;
  const synthButton = document.getElementById("source-synth-btn") as HTMLButtonElement;
  const recordingButton = document.getElementById("source-recording-btn") as HTMLButtonElement;
  const pickButton = document.getElementById("source-pick-btn") as HTMLButtonElement;
  const notice = document.getElementById("source-notice")!;

  let links: AudioLink[] = [];
  /** The recording being played, if any. */
  let audio: HTMLAudioElement | null = null;
  let playing: number | null = null;
  let timer: number | undefined;
  /** Raised by each new score: answers for the one before are dropped. */
  let generation = 0;
  let stopWaiting: (() => void) | null = null;

  const recording = (): boolean => audio !== null;

  function refresh(): void {
    synthButton.classList.toggle("active", !recording());
    synthButton.setAttribute("aria-pressed", String(!recording()));
    recordingButton.classList.toggle("active", recording());
    recordingButton.setAttribute("aria-pressed", String(recording()));
    const link = links.find((each) => each.id === playing) ?? playable(links);
    recordingButton.title = link ? audioName(link) : t("audio.recording.title");
    notice.hidden = !(recording() && deps.transposed());
  }

  async function request<T>(url: string, init?: RequestInit): Promise<T | null> {
    try {
      const res = await fetch(url, init);
      if (!res.ok) {
        const problem = await deps.parseError(res);
        deps.error(problem.error, problem.detail);
        return null;
      }
      return (res.status === 204 ? {} : await res.json()) as T;
    } catch (failure) {
      deps.error(t("audio.failed"), failure instanceof Error ? failure.message : String(failure));
      return null;
    }
  }

  const send = (method: string, body: unknown): Promise<object | null> =>
    request("/api/audio/links", { method, headers: { "content-type": "application/json" }, body: JSON.stringify(body) });

  const query = (path: string): string => `path=${encodeURIComponent(path)}`;

  async function loadLinks(path: string): Promise<void> {
    const found = await request<{ links: AudioLink[] }>(`/api/audio/links?${query(path)}`);
    if (found) links = found.links;
  }

  /** The tick cache is the shown score's (it's the last one's until its
   * MIDI is made). */
  const playedBars = (): PlayedBar[] | null => {
    const bars = api.tickCache?.masterBars;
    return bars?.[0]?.masterBar.score === api.score && bars ? bars : null;
  };

  /** Run `then` once, after the next MIDI load. */
  function afterMidi(then: () => void): void {
    stopWaiting?.();
    // Subscribing replays the last load at once: that one isn't the next.
    let replaying = true;
    const off: () => void = api.midiLoaded.on(() => {
      if (replaying) return;
      off();
      // The player finishes its load (from the start) after telling of it.
      const later = window.setTimeout(() => {
        stopWaiting = null;
        then();
      });
      stopWaiting = () => window.clearTimeout(later);
    });
    replaying = false;
    stopWaiting = off;
  }

  function stopClock(): void {
    window.clearInterval(timer);
    timer = undefined;
  }

  const output = (): alphaTab.synth.IExternalMediaSynthOutput =>
    api.player!.output as alphaTab.synth.IExternalMediaSynthOutput;

  function tell(element_: HTMLAudioElement): void {
    if (audio === element_) output().updatePosition(element_.currentTime * 1000);
  }

  function handlerFor(media: HTMLAudioElement, duration: number | null): alphaTab.synth.IExternalMediaHandler {
    return {
      get backingTrackDuration() {
        return duration ?? (Number.isFinite(media.duration) ? media.duration * 1000 : 0);
      },
      get playbackRate() {
        return media.playbackRate;
      },
      set playbackRate(rate: number) {
        media.defaultPlaybackRate = rate;
        media.playbackRate = rate;
      },
      get masterVolume() {
        return media.volume;
      },
      set masterVolume(volume: number) {
        media.volume = Math.min(1, Math.max(0, volume));
      },
      seekTo(time: number) {
        media.currentTime = time / 1000;
      },
      play() {
        stopClock();
        timer = window.setInterval(() => tell(media), POSITION_EVERY_MS);
        media.play().catch((failure: unknown) => {
          // A pause right after is not a failure.
          if (failure instanceof DOMException && failure.name === "AbortError") return;
          api.pause();
          deps.error(t("audio.playFailed"), failure instanceof Error ? failure.message : String(failure));
        });
      },
      pause() {
        stopClock();
        media.pause();
      },
    };
  }

  /** Keep the place and the loop across a change of player. */
  function keepingPlace(newPlayer: boolean, change: () => void): void {
    const tick = api.tickPosition;
    const range = api.playbackRange;
    const restore = (): void => {
      api.playbackRange = range;
      api.tickPosition = tick;
    };
    api.pause();
    // A new player makes the MIDI again before it can be placed.
    if (newPlayer) afterMidi(restore);
    change();
    if (!newPlayer) restore();
  }

  function playRecording(link: AudioLink): void {
    const score = api.score;
    if (!score || link.id === null) return;
    const bars = playedBars();
    if (!bars) {
      const wanted = generation;
      afterMidi(() => {
        if (wanted === generation) playRecording(link);
      });
      return;
    }
    const points = identitySyncPoints(bars);
    const newPlayer = api.settings.player.playerMode !== alphaTab.PlayerMode.EnabledExternalMedia;
    keepingPlace(newPlayer, () => {
      dropRecording();
      const media = new Audio(`/api/audio/file/${link.id}`);
      media.preload = "auto";
      media.volume = Math.min(1, api.masterVolume);
      media.defaultPlaybackRate = api.playbackSpeed;
      media.playbackRate = api.playbackSpeed;
      audio = media;
      playing = link.id;
      score.applyFlatSyncPoints(points);
      if (newPlayer) {
        api.settings.player.playerMode = alphaTab.PlayerMode.EnabledExternalMedia;
        api.updateSettings();
      } else {
        api.updateSyncPoints();
      }
      output().handler = handlerFor(media, link.duration_ms);
      media.addEventListener("seeked", () => tell(media));
      media.addEventListener("ended", () => {
        if (audio === media) api.pause();
      });
      media.addEventListener("error", () => {
        if (audio !== media) return;
        deps.error(t("audio.playFailed"), audioName(link));
        playSynth();
      });
    });
    deps.changed(false);
    refresh();
  }

  function dropRecording(): void {
    stopClock();
    const media = audio;
    audio = null;
    playing = null;
    if (!media) return;
    media.pause();
    media.removeAttribute("src");
    media.load();
  }

  function playSynth(): void {
    if (!recording()) return;
    keepingPlace(true, () => {
      output().handler = undefined;
      dropRecording();
      api.score?.applyFlatSyncPoints([]);
      api.settings.player.playerMode = alphaTab.PlayerMode.EnabledAutomatic;
      api.updateSettings();
    });
    deps.changed(true);
    refresh();
  }

  /** The score is about to be replaced or closed. */
  function reset(): void {
    generation += 1;
    closePopover();
    playSynth();
    // What waited for a MIDI load, a kept place too, belonged to the score
    // leaving.
    stopWaiting?.();
    stopWaiting = null;
    links = [];
    group.hidden = true;
    notice.hidden = true;
  }

  /** The loaded score's path is known: show the switch and its recording. */
  async function scoreKnown(): Promise<void> {
    const wanted = generation;
    const path = deps.path();
    if (!path || deps.embedded()) return;
    const status = await request<{ enabled: boolean }>("/api/audio/index");
    if (!status?.enabled || wanted !== generation) return;
    await loadLinks(path);
    if (wanted !== generation) return;
    group.hidden = false;
    refresh();
    const link = playable(links);
    if (link?.active) playRecording(link);
  }

  async function choose(id: number): Promise<void> {
    const path = deps.path();
    const wanted = generation;
    if (!path) return;
    const linked = await send("PUT", { path, audio_id: id, active: true, bar_count: api.score?.masterBars.length });
    if (!linked || wanted !== generation) return;
    await loadLinks(path);
    const link = playable(links);
    if (link && wanted === generation) playRecording(link);
  }

  async function remove(link: AudioLink): Promise<void> {
    const path = deps.path();
    const wanted = generation;
    if (!path || !(await send("DELETE", { path, audio_path: link.path }))) return;
    if (wanted !== generation) return;
    if (link.id !== null && link.id === playing) playSynth();
    await loadLinks(path);
    refresh();
    openPicker();
  }

  // ── The picker ──

  function fileRow(file: AudioFile): HTMLElement {
    const row = element("button", "audio-row");
    row.type = "button";
    row.title = file.path;
    row.append(element("span", "audio-name", audioName(file)));
    if (file.reason) row.append(element("span", "audio-tag", t(`audio.reason.${file.reason}`)));
    row.append(element("span", "audio-duration", formatDuration(file.duration_ms)));
    row.addEventListener("click", () => {
      closePopover();
      void choose(file.id);
    });
    return row;
  }

  function linkRow(link: AudioLink): HTMLElement {
    const line = element("div", "audio-line");
    const name = element("button", "audio-row");
    name.type = "button";
    name.title = link.path;
    name.disabled = link.missing || link.id === null;
    name.append(element("span", "audio-name", audioName(link)));
    if (link.missing) name.append(element("span", "audio-tag", t("audio.missing")));
    else if (link.is_default) name.append(element("span", "audio-tag", t("audio.default")));
    name.append(element("span", "audio-duration", formatDuration(link.duration_ms)));
    name.addEventListener("click", () => {
      closePopover();
      if (link.id !== null) void choose(link.id);
    });
    line.append(name, toolButton("✕", t("audio.remove"), false, () => void remove(link)));
    return line;
  }

  function openPicker(): void {
    const path = deps.path();
    if (!path) return;
    const panel = openPopover(pickButton, pickButton.getBoundingClientRect(), t("audio.picker"), t("audio.picker"), "audio-picker");
    const bars = playedBars();
    if (bars) {
      panel.append(element("div", "popover-hint", t("audio.scoreLength", { length: formatDuration(scoreMilliseconds(bars)) })));
    }
    const section = (title: string): HTMLElement => {
      const list = element("div", "audio-list");
      panel.append(element("div", "audio-heading", title), list);
      return list;
    };
    if (links.length > 0) section(t("audio.linked")).append(...links.map(linkRow));

    const offered = section(t("audio.candidates"));
    offered.textContent = t("loading.message");
    const linkedPaths = new Set(links.map((link) => link.path));
    const listed = (list: HTMLElement, files: AudioFile[]): void => {
      const others = files.filter((file) => !linkedPaths.has(file.path));
      if (others.length > 0) list.replaceChildren(...others.map(fileRow));
      else list.replaceChildren(element("div", "popover-hint", t("audio.none")));
    };
    const offer = async (): Promise<void> => {
      const found = await request<{ candidates: AudioFile[] }>(`/api/audio/candidates?${query(path)}`);
      listed(offered, found?.candidates ?? []);
    };
    void offer();

    let asked: number | undefined;
    let latest = 0;
    let results: HTMLElement;
    const search = textInput("", 200, (text) => {
      window.clearTimeout(asked);
      latest += 1;
      const mine = latest;
      asked = window.setTimeout(async () => {
        if (!text.trim()) {
          results.replaceChildren();
          return;
        }
        const found = await request<{ results: AudioFile[] }>(`/api/audio/search?q=${encodeURIComponent(text)}`);
        if (mine === latest) listed(results, found?.results ?? []);
      }, SEARCH_AFTER_MS);
    });
    search.type = "search";
    search.placeholder = t("audio.search");
    search.setAttribute("aria-label", t("audio.search"));
    panel.append(search);
    results = element("div", "audio-list");
    panel.append(results);

    const index = element("button", "audio-index", t("audio.index"));
    index.type = "button";
    index.addEventListener("click", async () => {
      index.disabled = true;
      try {
        const failed = await postEventStream("/api/audio/index", { full: false }, (message) => {
          const progress = message as { type?: string; current?: number; total?: number };
          if (progress.type === "progress") index.textContent = t("audio.indexing", { done: progress.current ?? 0, total: progress.total ?? 0 });
        });
        if (failed) {
          const problem = await deps.parseError(failed);
          deps.error(problem.error, problem.detail);
        }
        await loadLinks(path);
        await offer();
      } catch (failure) {
        deps.error(t("audio.failed"), failure instanceof Error ? failure.message : String(failure));
      } finally {
        index.disabled = false;
        index.textContent = t("audio.index");
      }
    });
    panel.append(index);
  }

  synthButton.addEventListener("click", () => {
    const path = deps.path();
    if (!recording() || !path) return;
    playSynth();
    void send("PUT", { path, active: false });
  });
  recordingButton.addEventListener("click", () => {
    const link = playable(links);
    if (recording()) return;
    if (typeof link?.id === "number") void choose(link.id);
    else openPicker();
  });
  pickButton.addEventListener("click", openPicker);

  return { reset, scoreKnown, recording, refresh };
}
