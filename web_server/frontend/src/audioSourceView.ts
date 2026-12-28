// The transport bar's Synth / Recording switch and its picker of recordings
// (Roadmap-audio-sync phase 2). A recording is an <audio> element of ours,
// driven by alphaTab's external media player.

import * as alphaTab from "@coderline/alphatab";

import { audioName, formatDuration, playable, type AudioFile, type AudioLink } from "./audioSource";
import {
  audioAt,
  clicks,
  countIn,
  dueClicks,
  scoreLength,
  syncMap,
  syncPoints,
  timeline,
  type Click,
  type PlayedBar,
  type Sync,
  type SyncMap,
  type TimedBar,
} from "./audioSync";
import { createClickTrack } from "./clickTrack";
import { element, textInput, toolButton } from "./domKit";
import { postEventStream } from "./eventStream";
import { t } from "./i18n";
import { closePopover, openPopover } from "./popover";
import { initSyncView, type Synced } from "./syncView";
import { initTapView } from "./tapView";

export interface AudioSourceDeps {
  api: alphaTab.AlphaTabApi;
  /** The loaded score's path; null for one without a file. */
  path: () => string | null;
  /** The score carries its own recording (GP8): nothing to choose. */
  embedded: () => boolean;
  transposed: () => boolean;
  /** The player changed: `synthAgain` when a synthesizer was made anew. */
  changed: (synthAgain: boolean) => void;
  /** The transport bar's toggles, for the clicks over a recording. */
  countIn: () => boolean;
  metronome: () => boolean;
  /** Open or close the tap editor's tab. */
  toggleEditor: () => void;
  error: (title: string, detail?: string) => void;
  parseError: (res: Response) => Promise<{ error: string; detail: string }>;
}

/** How often the cursor is told where the recording is. */
const POSITION_EVERY_MS = 50;
const SEARCH_AFTER_MS = 250;
/** How far ahead the metronome's clicks are prepared. */
const CLICKS_AHEAD_MS = 200;
const UNDO_STEPS = 200;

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

  // ── The sync of the recording being played ──
  const syncButton = document.getElementById("source-sync-btn") as HTMLButtonElement;
  const clickTrack = createClickTrack(() => api.masterVolume);
  let sync: Sync = { tempoFactor: 1, anchors: [] };
  let bars: TimedBar[] = [];
  let map: SyncMap = [];
  let beats: Click[] = [];
  /** Up to where in the file clicks are prepared. */
  let clickedTo: number | null = null;
  let countingIn: number | undefined;
  /** Set while alphaTab takes new sync points: it would seek the recording,
   * and it's the cursor that has to move. */
  let holdPosition = false;
  /** Saves go one after the other: the last one wins. */
  let saving: Promise<unknown> = Promise.resolve();
  let savedBarCount: number | null = null;
  /** The syncs before each change to the recording's, to undo. */
  let history: Sync[] = [];

  /** Work the map out of `sync` and give it to the score. */
  function applySync(score: alphaTab.model.Score): void {
    map = syncMap(sync, bars);
    score.applyFlatSyncPoints(syncPoints(map, bars));
    clickTrack.silence();
    clickedTo = null;
  }

  function changeSync(next: Sync, undoable = true): void {
    const path = deps.path();
    const score = api.score;
    const media = audio;
    const link = links.find((each) => each.id === playing);
    if (!path || !score || !media || !link) return;
    if (undoable) history = [...history.slice(1 - UNDO_STEPS), sync];
    sync = next;
    savedBarCount = score.masterBars.length;
    Object.assign(link, { tempo_factor: next.tempoFactor, anchors: next.anchors, bar_count: savedBarCount });
    applySync(score);
    holdPosition = true;
    api.updateSyncPoints();
    holdPosition = false;
    tell(media);
    syncView.update();
    tapView.refresh();
    const body = { path, audio_path: link.path, tempo_factor: next.tempoFactor, anchors: next.anchors, bar_count: savedBarCount };
    saving = saving.then(() => send("PUT", body, "/api/audio/links/sync"));
  }

  const synced: Synced = {
    sync: () => sync,
    bars: () => bars,
    barCount: () => api.score?.masterBars.length ?? 0,
    savedBarCount: () => savedBarCount,
    tempo: () => api.score?.tempo || 120,
    position: () => (audio?.currentTime ?? 0) * 1000,
    duration: () => (audio && Number.isFinite(audio.duration) ? audio.duration * 1000 : 0),
    seek: (ms) => {
      if (audio) audio.currentTime = ms / 1000;
    },
    change: (next) => changeSync(next),
    undo: () => {
      const before = history.pop();
      if (before) changeSync(before, false);
    },
    canUndo: () => history.length > 0,
    url: () => (audio ? audio.src : null),
    error: (title) => deps.error(title),
  };
  const syncView = initSyncView(synced, () => deps.toggleEditor());
  const tapView = initTapView(synced, () => deps.toggleEditor());

  /** Prepare the metronome's clicks a little ahead of the recording. */
  function metronome(media: HTMLAudioElement): void {
    if (!deps.metronome() || media.paused) {
      clickedTo = null;
      return;
    }
    const now = media.currentTime * 1000;
    const rate = media.playbackRate;
    const ahead = now + CLICKS_AHEAD_MS * rate;
    for (const beat of dueClicks(beats, map, clickedTo ?? now, ahead)) clickTrack.click((beat.ms - now) / 1000 / rate, beat.accent);
    clickedTo = ahead;
  }

  /** A bar of clicks, then `start`. */
  function countThen(media: HTMLAudioElement, start: () => void): void {
    const plan = deps.countIn() ? countIn(map, bars, media.currentTime * 1000) : null;
    if (!plan) {
      start();
      return;
    }
    const interval = plan.interval / media.playbackRate / 1000;
    for (let beat = 0; beat < plan.beats; beat += 1) clickTrack.click(beat * interval, beat === 0);
    countingIn = window.setTimeout(start, plan.beats * interval * 1000);
  }

  function refresh(): void {
    synthButton.classList.toggle("active", !recording());
    synthButton.setAttribute("aria-pressed", String(!recording()));
    recordingButton.classList.toggle("active", recording());
    recordingButton.setAttribute("aria-pressed", String(recording()));
    const link = links.find((each) => each.id === playing) ?? playable(links);
    recordingButton.title = link ? audioName(link) : t("audio.recording.title");
    syncButton.hidden = !recording();
    if (!recording()) syncView.close();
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

  const send = (method: string, body: unknown, url = "/api/audio/links"): Promise<object | null> =>
    request(url, { method, headers: { "content-type": "application/json" }, body: JSON.stringify(body) });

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
    window.clearTimeout(countingIn);
    clickTrack.silence();
    clickedTo = null;
  }

  const output = (): alphaTab.synth.IExternalMediaSynthOutput =>
    api.player!.output as alphaTab.synth.IExternalMediaSynthOutput;

  function tell(media: HTMLAudioElement): void {
    if (audio !== media) return;
    // Before bar 1 (an intro) the cursor waits there.
    output().updatePosition(Math.max(media.currentTime * 1000, audioAt(map, 0)));
    syncView.moved();
  }

  function handlerFor(media: HTMLAudioElement, duration: number | null): alphaTab.synth.IExternalMediaHandler {
    // Pausing, alphaTab first seeks to the beat's first pass: in a repeat's
    // second one the recording would go back. Stop seeks after pausing.
    let seekedFrom: number | null = null;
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
        if (holdPosition) return;
        if (!media.paused) {
          seekedFrom = media.currentTime;
          window.setTimeout(() => {
            seekedFrom = null;
          });
        }
        media.currentTime = time / 1000;
      },
      play() {
        stopClock();
        countThen(media, () => {
          timer = window.setInterval(() => {
            tell(media);
            metronome(media);
          }, POSITION_EVERY_MS);
          media.play().catch((failure: unknown) => {
            // A pause right after is not a failure.
            if (failure instanceof DOMException && failure.name === "AbortError") return;
            api.pause();
            deps.error(t("audio.playFailed"), failure instanceof Error ? failure.message : String(failure));
          });
        });
      },
      pause() {
        stopClock();
        media.pause();
        if (seekedFrom !== null) media.currentTime = seekedFrom;
        seekedFrom = null;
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
    const played = playedBars();
    if (!played) {
      const wanted = generation;
      afterMidi(() => {
        if (wanted === generation) playRecording(link);
      });
      return;
    }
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
      bars = timeline(played);
      beats = clicks(bars);
      sync = { tempoFactor: link.tempo_factor, anchors: link.anchors };
      history = [];
      savedBarCount = link.bar_count;
      const count = score.masterBars.length;
      if (savedBarCount !== null && savedBarCount !== count && (sync.anchors.length > 0 || sync.tempoFactor !== 1)) {
        deps.error(t("audio.sync.barCount", { saved: savedBarCount, bars: count }));
      }
      applySync(score);
      if (newPlayer) {
        api.settings.player.playerMode = alphaTab.PlayerMode.EnabledExternalMedia;
        api.updateSettings();
      } else {
        api.updateSyncPoints();
      }
      output().handler = handlerFor(media, link.duration_ms);
      media.addEventListener("seeked", () => {
        clickTrack.silence();
        clickedTo = null;
        tell(media);
      });
      media.addEventListener("loadedmetadata", () => syncView.update());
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
    syncView.update();
    tapView.refresh();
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
    const played = playedBars();
    if (played) {
      panel.append(element("div", "popover-hint", t("audio.scoreLength", { length: formatDuration(scoreLength(timeline(played))) })));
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

  return { reset, scoreKnown, recording, refresh, closeSync: syncView.close, editor: tapView };
}
