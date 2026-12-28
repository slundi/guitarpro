// The mixer in the bottom panel: one strip per track (in the view's track
// order, hidden tracks too: they play), with mute, solo, volume and pan,
// and the master volume. Volume, mute and solo are heard at once; a pan
// once the slider is let go, when the MIDI is made again (playback goes on
// from the same place). Rules in mixer.ts.

import type * as alphaTab from "@coderline/alphatab";
import { element } from "./domKit";
import { t } from "./i18n";
import {
  type Levels,
  type MixerState,
  CENTER,
  EMPTY_MIX,
  PREF_MASTER_VOLUME,
  alphaTabFromLevel,
  isSilenced,
  levelFromAlphaTab,
  panLabel,
  readMasterVolume,
  resetTrackMix,
  setTrackMix,
  sharedChannels,
  trackMix,
  volumeFactor,
  volumeLabel,
} from "./mixer";

export interface MixerDeps {
  api: alphaTab.AlphaTabApi;
  /** The tracks in the order shown (13.2). */
  order(): number[];
  /** Indexes of the tracks shown in the score (the others are greyed). */
  shownTracks(): number[];
  /** The active tab's mixer. */
  state(): MixerState;
  /** Keep the active tab's mixer. */
  setState(state: MixerState): void;
  /** The score plays its recorded audio (no synthesizer to mix). */
  backingTrack(): boolean;
  /** Make the MIDI again from the model (alphaTab stops playback). */
  rebuildMidi(): void;
  readPref(key: string): string | null;
  writePref(key: string, value: string): void;
}

export interface MixerView {
  /** A new model, before its MIDI is made: note the file's levels, put
   * the tab's on it, draw the strips. */
  scoreLoaded(score: alphaTab.model.Score): void;
  /** Track order or shown tracks changed: draw again. */
  refresh(): void;
  /** `1`–`9` (solo) or `Shift`+`1`–`9` (mute) on the nth strip. */
  shortcut(action: "solo" | "mute", position: number): boolean;
  /** The panel is visible. */
  isShown(): boolean;
  /** Make the MIDI again, going on from where playback is. */
  rebuild(): void;
}

/** How long a pan waits for the next change before the MIDI is made again
 * (arrow keys step it). */
const PAN_DELAY_MS = 300;

export function initMixerView(deps: MixerDeps): MixerView {
  const { api } = deps;
  const panel = document.getElementById("mixer-panel")!;
  const strips = document.getElementById("mixer-strips")!;
  const notice = document.getElementById("mixer-notice")!;
  const master = document.getElementById("mixer-master") as HTMLInputElement;
  const masterValue = document.getElementById("mixer-master-value")!;
  const resetAll = document.getElementById("mixer-reset-all") as HTMLButtonElement;

  /** By track: its levels in the file. */
  let fileLevels = new Map<number, Levels>();
  /** By track: the volume in the MIDI loaded (live volume is a factor of it). */
  let midiVolumes = new Map<number, number>();
  /** By track: the pan in the MIDI loaded. */
  let midiPans = new Map<number, number>();
  let panTimer: ReturnType<typeof setTimeout> | null = null;
  /** Playback to resume once the MIDI made again is loaded. */
  let resume: { tick: number; playing: boolean } | null = null;

  const tracks = (): alphaTab.model.Track[] => api.score?.tracks ?? [];
  const fileOf = (index: number): Levels => fileLevels.get(index) ?? { volume: 100, pan: CENTER };

  // ── Master volume: one browser preference for every score ──────────────
  function setMaster(percent: number): void {
    master.value = String(percent);
    masterValue.textContent = `${percent} %`;
    api.masterVolume = percent / 100;
  }
  setMaster(readMasterVolume(deps.readPref(PREF_MASTER_VOLUME)));
  master.addEventListener("input", () => {
    const percent = readMasterVolume(master.value);
    setMaster(percent);
    deps.writePref(PREF_MASTER_VOLUME, String(percent));
  });
  master.addEventListener("dblclick", () => {
    setMaster(100);
    deps.writePref(PREF_MASTER_VOLUME, "100");
  });

  // ── Playing the mix ──────────────────────────────────────────────────────
  /** Every channel unmuted and not solo: the last score's channel states
   * stay in the synthesizer otherwise (a solo left there silences all).
   * Volumes are left alone: the metronome's channel is one of them, and
   * `playTrack` sets the tracks' own. */
  function clearChannels(): void {
    const player = api.player;
    if (!player) return;
    for (let channel = 0; channel < 16; channel++) {
      player.setChannelMute(channel, false);
      player.setChannelSolo(channel, false);
    }
  }

  /** Track `index`'s mute, solo and volume to the synthesizer. */
  function playTrack(index: number): void {
    const track = tracks()[index];
    if (!track) return;
    const mix = trackMix(deps.state(), index, fileOf(index));
    api.changeTrackMute([track], mix.mute);
    api.changeTrackSolo([track], mix.solo);
    const factor = volumeFactor(mix.volume, midiVolumes.get(index) ?? 0);
    // No factor makes a volume of 0 in the MIDI heard: the MIDI is made
    // again when the slider is let go; until then, as the MIDI has it.
    api.changeTrackVolume([track], factor ?? 1);
  }

  function playAll(): void {
    clearChannels();
    tracks().forEach((_, index) => playTrack(index));
  }

  /** Put the tab's levels on the model (the next MIDI is made with them). */
  function putOnModel(index: number): void {
    const track = tracks()[index];
    if (!track) return;
    const mix = trackMix(deps.state(), index, fileOf(index));
    track.playbackInfo.volume = alphaTabFromLevel(mix.volume);
    track.playbackInfo.balance = alphaTabFromLevel(mix.pan);
  }

  /** Make the MIDI again, going on from where playback is. */
  function rebuild(): void {
    if (panTimer !== null) clearTimeout(panTimer);
    panTimer = null;
    if (!api.score) return;
    resume = { tick: api.tickPosition, playing: api.playerState === 1 /* PlayerState.Playing */ };
    deps.rebuildMidi();
  }

  function rebuildSoon(): void {
    if (panTimer !== null) clearTimeout(panTimer);
    panTimer = setTimeout(rebuild, PAN_DELAY_MS);
  }

  // The MIDI is made from the model (a load, a transposition, a pan): note
  // the volumes it has, then play the mix on it.
  api.midiLoad.on(() => {
    midiVolumes = new Map(tracks().map((track, index) => [index, levelFromAlphaTab(track.playbackInfo.volume)]));
    midiPans = new Map(tracks().map((track, index) => [index, levelFromAlphaTab(track.playbackInfo.balance)]));
  });
  api.midiLoaded.on(() => {
    playAll();
    const pending = resume;
    resume = null;
    if (!pending) return;
    api.tickPosition = pending.tick;
    if (pending.playing) {
      // Going on, not starting: no count-in bar again.
      const countIn = api.countInVolume;
      api.countInVolume = 0;
      api.play();
      api.countInVolume = countIn;
    }
  });

  // ── Changing it ──────────────────────────────────────────────────────────
  function change(index: number, patch: Partial<Levels & { mute: boolean; solo: boolean }>): void {
    deps.setState(setTrackMix(deps.state(), index, fileOf(index), patch));
    putOnModel(index);
    // A solo silences the others: every strip's look changes.
    if ("solo" in patch || "mute" in patch) {
      tracks().forEach((_, other) => playTrack(other));
      refreshLook();
    } else {
      playTrack(index);
      refreshStrip(index);
    }
  }

  /** Make the MIDI again when track `index` needs it to be heard as mixed:
   * its pan isn't the MIDI's, or its volume is 0 there (no factor of 0
   * is heard). `soon`: wait for more steps (arrow keys on a pan). */
  function needsMidi(index: number): boolean {
    const mix = trackMix(deps.state(), index, fileOf(index));
    return mix.pan !== midiPans.get(index) || volumeFactor(mix.volume, midiVolumes.get(index) ?? 0) === null;
  }

  function settle(indexes: number[], soon: boolean): void {
    if (!indexes.some(needsMidi)) return;
    if (soon) rebuildSoon();
    else rebuild();
  }

  function resetTrack(index: number): void {
    deps.setState(resetTrackMix(deps.state(), index));
    putOnModel(index);
    tracks().forEach((_, other) => playTrack(other));
    refreshLook();
    settle([index], false);
  }

  resetAll.addEventListener("click", () => {
    deps.setState(EMPTY_MIX);
    tracks().forEach((_, index) => putOnModel(index));
    playAll();
    refreshLook();
    settle(tracks().map((_, index) => index), false);
  });

  // ── Drawing ──────────────────────────────────────────────────────────────
  function stripOf(index: number): HTMLElement | null {
    return strips.querySelector<HTMLElement>(`.mixer-strip[data-index="${index}"]`);
  }

  function toggleButton(className: string, glyph: string, label: string, onClick: () => void): HTMLButtonElement {
    const button = element("button", className, glyph);
    button.type = "button";
    button.title = label;
    button.setAttribute("aria-label", label);
    button.setAttribute("aria-pressed", "false");
    button.addEventListener("click", onClick);
    return button;
  }

  function slider(className: string, label: string): { wrap: HTMLLabelElement; input: HTMLInputElement; output: HTMLOutputElement } {
    const wrap = element("label", className);
    const input = element("input");
    input.type = "range";
    input.min = "0";
    input.max = "127";
    input.step = "1";
    input.setAttribute("aria-label", label);
    const output = element("output");
    wrap.append(element("span", "mixer-slider-label", label), input, output);
    // Let go with the mouse: the keyboard shortcuts work again.
    input.addEventListener("pointerup", () => input.blur());
    return { wrap, input, output };
  }

  function buildStrip(track: alphaTab.model.Track, position: number, shared: number[]): HTMLElement {
    const index = track.index;
    const strip = element("div", "mixer-strip");
    strip.dataset.index = String(index);
    strip.setAttribute("role", "listitem");

    const number = element("span", "mixer-number", position < 9 ? String(position + 1) : "");
    const name = element("span", "mixer-name", `${track.name}${track.isPercussion ? " 🥁" : ""}`);
    name.title = shared.length > 0
      ? `${track.name} — ${t("mixer.shared", { tracks: shared.map((other) => tracks()[other]?.name ?? "").join(", ") })}`
      : track.name;
    if (shared.length > 0) name.classList.add("mixer-shared");

    const mute = toggleButton("mixer-mute", "M", t("mixer.mute"), () => {
      change(index, { mute: !trackMix(deps.state(), index, fileOf(index)).mute });
    });
    const solo = toggleButton("mixer-solo", "S", t("mixer.solo"), () => {
      change(index, { solo: !trackMix(deps.state(), index, fileOf(index)).solo });
    });

    const volume = slider("mixer-volume", t("mixer.volume"));
    volume.input.title = t("mixer.volume.title");
    volume.input.addEventListener("input", () => change(index, { volume: Number(volume.input.value) }));
    volume.input.addEventListener("change", () => settle([index], false));
    volume.input.addEventListener("dblclick", () => {
      change(index, { volume: fileOf(index).volume });
      settle([index], false);
    });

    const pan = slider("mixer-pan", t("mixer.pan"));
    pan.input.title = t("mixer.pan.title");
    pan.input.addEventListener("input", () => change(index, { pan: Number(pan.input.value) }));
    pan.input.addEventListener("change", () => settle([index], true));
    pan.input.addEventListener("dblclick", () => {
      change(index, { pan: CENTER });
      settle([index], false);
    });

    const reset = toggleButton("mixer-reset gear-tool", "↺", t("mixer.reset"), () => resetTrack(index));
    reset.removeAttribute("aria-pressed");

    strip.append(number, name, mute, solo, volume.wrap, pan.wrap, reset);
    return strip;
  }

  /** One strip's controls from the state. */
  function refreshStrip(index: number): void {
    const strip = stripOf(index);
    if (!strip) return;
    const state = deps.state();
    const file = fileOf(index);
    const mix = trackMix(state, index, file);
    const set = (selector: string, pressed: boolean): void => {
      const button = strip.querySelector<HTMLButtonElement>(selector);
      if (!button) return;
      button.classList.toggle("active", pressed);
      button.setAttribute("aria-pressed", String(pressed));
    };
    set(".mixer-mute", mix.mute);
    set(".mixer-solo", mix.solo);
    const volume = strip.querySelector<HTMLInputElement>(".mixer-volume input");
    const pan = strip.querySelector<HTMLInputElement>(".mixer-pan input");
    if (volume && document.activeElement !== volume) volume.value = String(mix.volume);
    if (pan && document.activeElement !== pan) pan.value = String(mix.pan);
    const volumeOut = strip.querySelector(".mixer-volume output");
    const panOut = strip.querySelector(".mixer-pan output");
    if (volumeOut) volumeOut.textContent = volumeLabel(mix.volume);
    if (panOut) panOut.textContent = panLabel(mix.pan);
    strip.classList.toggle("silenced", isSilenced(state, index));
    strip.classList.toggle("changed", state[String(index)] !== undefined);
    const reset = strip.querySelector<HTMLButtonElement>(".mixer-reset");
    if (reset) reset.disabled = state[String(index)] === undefined;
    const fileText = t("mixer.file", { volume: volumeLabel(file.volume), pan: panLabel(file.pan) });
    if (reset) reset.title = `${t("mixer.reset")} (${fileText})`;
  }

  function refreshLook(): void {
    const shown = new Set(deps.shownTracks());
    strips.querySelectorAll<HTMLElement>(".mixer-strip").forEach((strip) => {
      const index = Number(strip.dataset.index);
      strip.classList.toggle("hidden-track", !shown.has(index));
      refreshStrip(index);
    });
    resetAll.disabled = Object.keys(deps.state()).length === 0;
  }

  function draw(): void {
    const all = tracks();
    const backing = deps.backingTrack();
    notice.hidden = !backing;
    notice.textContent = backing ? t("mixer.backingTrack") : "";
    const shared = sharedChannels(all.map((track) => ({
      index: track.index,
      primary: track.playbackInfo.primaryChannel,
      secondary: track.playbackInfo.secondaryChannel,
    })));
    const byIndex = new Map(all.map((track) => [track.index, track]));
    const ordered = deps.order().flatMap((index) => {
      const track = byIndex.get(index);
      return track ? [track] : [];
    });
    strips.replaceChildren(...ordered.map((track, position) => buildStrip(track, position, shared.get(track.index) ?? [])));
    strips.querySelectorAll<HTMLInputElement>("input, button").forEach((control) => {
      if (backing) control.disabled = true;
    });
    refreshLook();
    if (backing) resetAll.disabled = true;
  }

  return {
    rebuild,
    scoreLoaded(score) {
      if (panTimer !== null) clearTimeout(panTimer);
      panTimer = null;
      resume = null;
      fileLevels = new Map(score.tracks.map((track, index) => [index, {
        volume: levelFromAlphaTab(track.playbackInfo.volume),
        pan: levelFromAlphaTab(track.playbackInfo.balance),
      }]));
      score.tracks.forEach((_, index) => putOnModel(index));
      draw();
    },
    refresh() {
      if (api.score) draw();
    },
    shortcut(action, position) {
      if (panel.hidden || deps.backingTrack()) return false;
      const index = deps.order()[position];
      if (index === undefined || !tracks()[index]) return false;
      const mix = trackMix(deps.state(), index, fileOf(index));
      change(index, action === "solo" ? { solo: !mix.solo } : { mute: !mix.mute });
      return true;
    },
    isShown() {
      return !panel.hidden;
    },
  };
}
