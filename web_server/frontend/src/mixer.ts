// The mixer (bottom panel › Mixer): per track volume, pan, mute and solo,
// heard while playing, plus a master volume. Levels are MIDI's (0–127):
// volume is the channel volume (CC 7), pan the balance (CC 10, 64 the
// center). A track starts at the file's levels; each tab keeps what was
// changed (view only, the file never changes).
//
// alphaTab changes a channel's volume, mute and solo live; its pan only
// from the MIDI made for the score, so a new pan is heard once that MIDI
// is made again (main.ts does it when a pan slider is let go).
//
// Pure functions only — no DOM, no alphaTab — so they can be unit tested
// with vitest. `mixerView.ts` draws the strips and plays them.

/** A track's channel levels (0–127). */
export interface Levels {
  volume: number;
  pan: number;
}

export interface TrackMix extends Levels {
  mute: boolean;
  solo: boolean;
}

/** By track index: the tracks whose mix differs from the file's (missing:
 * the file's levels, neither muted nor solo). */
export type MixerState = Record<string, TrackMix>;

export const EMPTY_MIX: MixerState = {};
export const MAX_LEVEL = 127;
export const CENTER = 64;

/** The browser preference of the master volume (0–100 %). */
export const PREF_MASTER_VOLUME = "masterVolume";

export function clampLevel(value: number): number {
  return Number.isFinite(value) ? Math.max(0, Math.min(MAX_LEVEL, Math.round(value))) : CENTER;
}

/** A level from alphaTab's 0–16 scale (`playbackInfo.volume`/`balance`),
 * as its MIDI generator writes it (×8). */
export function levelFromAlphaTab(value: number): number {
  return clampLevel(value * 8);
}

/** alphaTab's 0–16 value whose MIDI level is `level`. */
export function alphaTabFromLevel(level: number): number {
  return clampLevel(level) / 8;
}

export function trackMix(state: MixerState, track: number, file: Levels): TrackMix {
  return state[String(track)] ?? { volume: file.volume, pan: file.pan, mute: false, solo: false };
}

function isFileMix(mix: TrackMix, file: Levels): boolean {
  return mix.volume === file.volume && mix.pan === file.pan && !mix.mute && !mix.solo;
}

/** `state` with track `track` changed by `patch`; dropped when back to the
 * file's mix. */
export function setTrackMix(state: MixerState, track: number, file: Levels, patch: Partial<TrackMix>): MixerState {
  const merged = { ...trackMix(state, track, file), ...patch };
  const mix: TrackMix = {
    volume: clampLevel(merged.volume),
    pan: clampLevel(merged.pan),
    mute: merged.mute === true,
    solo: merged.solo === true,
  };
  const next = { ...state };
  if (isFileMix(mix, file)) delete next[String(track)];
  else next[String(track)] = mix;
  return next;
}

/** Track `track` back to the file's mix. */
export function resetTrackMix(state: MixerState, track: number): MixerState {
  const next = { ...state };
  delete next[String(track)];
  return next;
}

export function anySolo(state: MixerState): boolean {
  return Object.values(state).some((mix) => mix.solo);
}

/** Whether the mixer keeps track `track` quiet: muted, or another track is
 * solo and it isn't (a mute wins over a solo, as alphaTab's synth does). */
export function isSilenced(state: MixerState, track: number): boolean {
  const mix = state[String(track)];
  if (mix?.mute) return true;
  return anySolo(state) && !mix?.solo;
}

/** The factor alphaTab's live volume multiplies the channel volume of the
 * MIDI by to sound at `wanted`; `null` when the MIDI's is 0 (no factor
 * makes it heard: the MIDI must be made again). */
export function volumeFactor(wanted: number, inMidi: number): number | null {
  if (inMidi <= 0) return wanted <= 0 ? 1 : null;
  return clampLevel(wanted) / inMidi;
}

/** "75 %": a volume as a share of the loudest. */
export function volumeLabel(level: number): string {
  return `${Math.round((clampLevel(level) / MAX_LEVEL) * 100)} %`;
}

/** "C", "L 50", "R 100": a pan, from the center to a side. */
export function panLabel(level: number): string {
  const value = clampLevel(level);
  if (value === CENTER) return "C";
  return value < CENTER
    ? `L ${Math.round(((CENTER - value) / CENTER) * 100)}`
    : `R ${Math.round(((value - CENTER) / (MAX_LEVEL - CENTER)) * 100)}`;
}

/** What a MIDI export sends (`/extract`'s `mix`): the levels of the picked
 * tracks the mixer changed. */
export function exportMix(state: MixerState, picked: readonly number[]): Array<{ track: number } & Levels> {
  return picked.flatMap((track) => {
    const mix = state[String(track)];
    return mix ? [{ track, volume: mix.volume, pan: mix.pan }] : [];
  });
}

/** A track's MIDI channels in alphaTab (`playbackInfo`). */
export interface TrackChannels {
  index: number;
  primary: number;
  secondary: number;
}

/** By track: the other tracks sharing one of its channels (alphaTab mixes
 * a channel, so they change together). */
export function sharedChannels(tracks: readonly TrackChannels[]): Map<number, number[]> {
  const shared = new Map<number, number[]>();
  for (const track of tracks) {
    const mine = new Set([track.primary, track.secondary]);
    const others = tracks
      .filter((other) => other.index !== track.index && (mine.has(other.primary) || mine.has(other.secondary)))
      .map((other) => other.index);
    if (others.length > 0) shared.set(track.index, others);
  }
  return shared;
}

/** The mixer's keys while it's shown: 1–9 make the nth strip solo, with
 * Shift mute it (by key position, so any layout works); `null` otherwise. */
export function mixerShortcut(code: string, shift: boolean): { action: "solo" | "mute"; position: number } | null {
  const match = /^(?:Digit|Numpad)([1-9])$/.exec(code);
  if (!match) return null;
  return { action: shift ? "mute" : "solo", position: Number(match[1]) - 1 };
}

/** The master volume (0–100 %) from its preference; 100 when unset. */
export function readMasterVolume(raw: string | null): number {
  if (raw === null || raw.trim() === "") return 100;
  const value = Number(raw);
  return Number.isFinite(value) ? Math.max(0, Math.min(100, Math.round(value))) : 100;
}

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null;

/** A tab's saved mixer, checked; `EMPTY_MIX` for anything else. */
export function readMixer(raw: unknown): MixerState {
  if (!isRecord(raw)) return EMPTY_MIX;
  const state: MixerState = {};
  for (const [key, value] of Object.entries(raw)) {
    if (!/^\d+$/.test(key) || !isRecord(value)) continue;
    const { volume, pan, mute, solo } = value;
    if (typeof volume !== "number" || typeof pan !== "number") continue;
    state[key] = { volume: clampLevel(volume), pan: clampLevel(pan), mute: mute === true, solo: solo === true };
  }
  return state;
}
