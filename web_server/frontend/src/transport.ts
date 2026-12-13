// Transport helpers (Roadmap-web Part 4.2).
//
// Pure functions only — no DOM, no alphaTab runtime — so they can be unit
// tested with vitest. `main.ts` wires them to alphaTab events and the toolbar.

/** alphaTab's MIDI resolution: ticks per quarter note. */
export const QUARTER_TICKS = 960;

/** The slice of an alphaTab `MasterBar` the transport needs. */
export interface MasterBarLike {
  /** 0-based written bar index. */
  index: number;
  timeSignatureNumerator: number;
  timeSignatureDenominator: number;
}

/** The slice of an alphaTab `Beat` the transport needs. */
export interface BeatLike {
  /** Start of the beat in ticks, relative to the start of its bar. */
  playbackStart: number;
  voice: { bar: { masterBar: MasterBarLike } };
}

/** Musical position shown in the toolbar as `bar : beat`. */
export interface TransportPosition {
  /** 1-based written bar number. */
  bar: number;
  /** 1-based metric beat within the bar (counted in time-signature units). */
  beat: number;
  beatsPerBar: number;
}

/** Ticks per metric beat: a quarter in 4/4, an eighth in 6/8, a half in 2/2. */
export function ticksPerMetricBeat(denominator: number): number {
  const safeDenominator = denominator > 0 ? denominator : 4;
  return (QUARTER_TICKS * 4) / safeDenominator;
}

/**
 * Metric position of an alphaTab beat. Notes falling between two metric
 * beats (e.g. the "and" of 2) report the beat they fall in. The bar number
 * is the written one, so repeats replay the same bar numbers.
 */
export function positionOfBeat(beat: BeatLike): TransportPosition {
  const masterBar = beat.voice.bar.masterBar;
  const beatsPerBar = Math.max(1, masterBar.timeSignatureNumerator);
  const tick = Math.max(0, beat.playbackStart);
  const beatIndex = Math.floor(tick / ticksPerMetricBeat(masterBar.timeSignatureDenominator));
  return {
    bar: masterBar.index + 1,
    // Clamp: an over-full bar must not read "beat 5" in 4/4.
    beat: Math.min(beatsPerBar, beatIndex + 1),
    beatsPerBar,
  };
}

/** Placeholder shown before a score is loaded. */
export const EMPTY_POSITION_TEXT = "– : –";

export function formatPosition(position: TransportPosition | null): string {
  return position ? `${position.bar} : ${position.beat}` : EMPTY_POSITION_TEXT;
}

/** Format milliseconds as `m:ss`, or `h:mm:ss` from one hour on. */
export function formatClock(milliseconds: number): string {
  const totalSeconds = Number.isFinite(milliseconds)
    ? Math.max(0, Math.floor(milliseconds / 1000))
    : 0;
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  const paddedSeconds = String(seconds).padStart(2, "0");
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, "0")}:${paddedSeconds}`;
  }
  return `${minutes}:${paddedSeconds}`;
}

/** `0:12 / 3:45` — elapsed against total playback time. */
export function formatElapsed(currentMs: number, endMs: number): string {
  return `${formatClock(currentMs)} / ${formatClock(endMs)}`;
}

/** Everything that decides how the transport buttons look. */
export interface TransportInputs {
  scoreReady: boolean;
  /** The score carries its own audio (GP8 backing track): no SoundFont needed. */
  hasBackingTrack: boolean;
  soundFontReady: boolean;
  soundFontLabel: string | null;
  playing: boolean;
  /** The play / pause key as shown ("Space"), or null when it has none. */
  playKey?: string | null;
}

export interface TransportView {
  playDisabled: boolean;
  stopDisabled: boolean;
  playLabel: string;
  playTitle: string;
}

export const PLAY_LABEL = "▶ Play";
export const PAUSE_LABEL = "⏸ Pause";

/** Derive button state from the player state. Stop shares Play's
 * availability: it rewinds even when paused. */
export function transportView(inputs: TransportInputs): TransportView {
  const key = inputs.playKey ? ` (${inputs.playKey})` : "";
  const playLabel = inputs.playing ? PAUSE_LABEL : PLAY_LABEL;
  if (!inputs.scoreReady) {
    return { playDisabled: true, stopDisabled: true, playLabel, playTitle: "Load a score to play" };
  }
  if (inputs.hasBackingTrack) {
    return {
      playDisabled: false,
      stopDisabled: false,
      playLabel,
      playTitle: `Play / pause original audio${key}`,
    };
  }
  if (!inputs.soundFontReady) {
    return { playDisabled: true, stopDisabled: true, playLabel, playTitle: "Loading SoundFont…" };
  }
  return {
    playDisabled: false,
    stopDisabled: false,
    playLabel,
    playTitle: `Play / pause${key} — SoundFont: ${inputs.soundFontLabel ?? "?"}`,
  };
}
