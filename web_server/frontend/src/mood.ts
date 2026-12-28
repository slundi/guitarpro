// The moodbar: the song as played, cut into slices of equal duration. A
// slice's hue is its register (low notes violet, high ones orange), its
// brightness its energy against the rest of the song. The server computes
// them (`guitarpro::analysis::mood`).

export interface MoodSlice {
  /** 1 (calmest) to 255 (most intense); 0 when nothing plays. */
  energy: number;
  /** 1 (lowest) to 255 (highest); 0 without a pitched note. */
  register: number;
}

/** A slice of the open score, with where it plays. */
export interface PlayedMoodSlice extends MoodSlice {
  /** 1-based. */
  bar: number;
  pass: number;
}

const STOPS: ReadonlyArray<readonly [number, number, number]> = [
  [110, 70, 190],
  [60, 120, 220],
  [60, 190, 110],
  [230, 205, 60],
  [255, 145, 40],
];

/** As `mood_color` in the library (the CLI's colours). */
export function moodColor({ energy, register }: MoodSlice): string {
  let hue: readonly number[] = [150, 150, 150];
  if (register > 0) {
    const place = ((register - 1) / 254) * (STOPS.length - 1);
    const below = Math.min(Math.floor(place), STOPS.length - 2);
    const part = place - below;
    hue = STOPS[below].map((channel, index) => channel * (1 - part) + STOPS[below + 1][index] * part);
  }
  const brightness = 0.3 + (0.7 * energy) / 255;
  return `rgb(${hue.map((channel) => Math.round(channel * brightness)).join(", ")})`;
}

/** The slices of a search hit's (energy, register) pairs. */
export function moodSlices(pairs: readonly number[]): MoodSlice[] {
  const slices: MoodSlice[] = [];
  for (let index = 0; index + 1 < pairs.length; index += 2) {
    slices.push({ energy: pairs[index], register: pairs[index + 1] });
  }
  return slices;
}

/** A CSS background drawing the slices side by side; silent ones are left
 * clear. */
export function moodGradient(slices: readonly MoodSlice[]): string {
  if (slices.length === 0) return "none";
  const at = (index: number) => `${Number(((index * 100) / slices.length).toFixed(3))}%`;
  const stops = slices.map((slice, index) => {
    const color = slice.energy === 0 ? "transparent" : moodColor(slice);
    return `${color} ${at(index)} ${at(index + 1)}`;
  });
  return `linear-gradient(to right, ${stops.join(", ")})`;
}

/** The slice at `fraction` (0–1) of the strip, or `null` without one. */
export function sliceAt<Slice>(slices: readonly Slice[], fraction: number): Slice | null {
  const index = Math.min(slices.length - 1, Math.max(0, Math.floor(fraction * slices.length)));
  return slices[index] ?? null;
}

/** The step of the timeline (0-based bars) a slice plays in: the same pass
 * of its bar, else its first. */
export function stepOfSlice<Step extends { bar: number; pass: number }>(
  steps: readonly Step[],
  slice: PlayedMoodSlice,
): Step | null {
  const bar = slice.bar - 1;
  return (
    steps.find((step) => step.bar === bar && step.pass === slice.pass) ??
    steps.find((step) => step.bar === bar) ??
    null
  );
}
