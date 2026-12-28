// The scales our renderer draws: the page's own (Overlays › Scales), with
// what Settings add to their names.

/** Where the neck diagrams go, as `RenderSettings.setScales` reads it. */
export const SCALE_DIAGRAMS = ["off", "once", "changes"] as const;
export type ScaleDiagrams = (typeof SCALE_DIAGRAMS)[number];

export const PREF_SCALE_DIAGRAMS = "scaleDiagrams";
export const PREF_SCALE_OUTSIDE = "scaleOutside";
export const PREF_SCALE_OUTSIDE_COLOR = "scaleOutsideColor";

export const DEFAULT_OUTSIDE_COLOR = "#9b59b6";

/** A passage's scale, as `renderer::ScaleMark` reads it. */
export interface ScaleMark {
  track: number;
  /** First and last bar, 0-based. */
  first: number;
  last: number;
  name: string;
  /** Pitch class of the root. */
  root: number;
  /** Semitones above the root. */
  intervals: number[];
}

export interface ScaleStyle {
  diagrams: ScaleDiagrams;
  /** Color the notes outside their scale. */
  outside: boolean;
  outsideColor: string;
}

export interface ShownScales {
  diagrams: ScaleDiagrams;
  outside: string | null;
  marks: ScaleMark[];
}

export function parseScaleDiagrams(value: string | null): ScaleDiagrams {
  return SCALE_DIAGRAMS.find((diagrams) => diagrams === value) ?? "off";
}

/** `value` when it is a `#rrggbb` color. */
export function outsideColorFrom(value: unknown): string | undefined {
  return typeof value === "string" && /^#[0-9a-f]{6}$/i.test(value) ? value.toLowerCase() : undefined;
}

/** `marks`, named after what sounds, over a score drawn as written: the
 * roots go back down by the transposition, the names stay. */
export function shownScales(marks: ScaleMark[], semitones: number, style: ScaleStyle): ShownScales {
  return {
    diagrams: style.diagrams,
    outside: style.outside ? style.outsideColor : null,
    marks: marks.map((mark) => ({ ...mark, root: (((mark.root - semitones) % 12) + 12) % 12 })),
  };
}
