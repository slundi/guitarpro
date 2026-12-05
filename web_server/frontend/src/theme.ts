// Themes (Settings): the UI's (dark, light) and the score's own (white, light
// gray, warm paper, dark).
//
// Pure functions only — no DOM — so they can be unit tested with vitest.
// The UI's colors are the CSS variables of `styles/theme.css`; the score's are
// here, because alphaTab writes them into the SVG it draws.

/** Also read by the inline script in `index.html`, before the first paint. */
export const PREF_UI_THEME = "uiTheme";
export const PREF_SCORE_THEME = "scoreTheme";

export type UiTheme = "dark" | "light";
export type ScoreTheme = "white" | "light" | "warm" | "dark";

/** The saved UI theme; dark unless light was chosen. */
export function parseUiTheme(value: string | null): UiTheme {
  return value === "light" ? "light" : "dark";
}

/** The saved score theme; dark when none, or an unknown one, was saved. */
export function parseScoreTheme(value: string | null): ScoreTheme {
  return value !== null && Object.keys(SCORE_THEMES).includes(value) ? (value as ScoreTheme) : "dark";
}

/** The colors of alphaTab's `display.resources`. Opaque `#RRGGBB` in capitals,
 * as alphaTab writes them into the SVG: {@link printColorRules} matches them. */
export interface ScoreColors {
  mainGlyphColor: string;
  /** The notes of the voices after the first. */
  secondaryGlyphColor: string;
  scoreInfoColor: string;
  staffLineColor: string;
  barSeparatorColor: string;
  barNumberColor: string;
}

export interface ScorePalette {
  /** The page behind the score. */
  background: string;
  /** The vertical bar following playback. */
  cursor: string;
  /** The tint over the bar being played. */
  barTint: string;
  colors: ScoreColors;
}

export const SCORE_THEMES: Record<ScoreTheme, ScorePalette> = {
  white: {
    background: "#FFFFFF",
    cursor: "#0A72B8",
    barTint: "rgba(10, 114, 184, 0.09)",
    colors: {
      mainGlyphColor: "#000000",
      secondaryGlyphColor: "#767676",
      scoreInfoColor: "#000000",
      staffLineColor: "#A5A5A5",
      barSeparatorColor: "#222211",
      barNumberColor: "#C80000",
    },
  },
  light: {
    background: "#E6E6E6",
    cursor: "#08629E",
    barTint: "rgba(8, 98, 158, 0.10)",
    colors: {
      mainGlyphColor: "#1A1A1A",
      secondaryGlyphColor: "#666666",
      scoreInfoColor: "#1A1A1A",
      staffLineColor: "#8E8E8E",
      barSeparatorColor: "#333333",
      barNumberColor: "#B00000",
    },
  },
  warm: {
    background: "#F6F0E0",
    cursor: "#B04A12",
    barTint: "rgba(176, 74, 18, 0.09)",
    colors: {
      mainGlyphColor: "#2B2118",
      secondaryGlyphColor: "#786C5A",
      scoreInfoColor: "#2B2118",
      staffLineColor: "#A89C86",
      barSeparatorColor: "#4A3C2C",
      barNumberColor: "#A83A1A",
    },
  },
  dark: {
    background: "#1A1A1A",
    cursor: "#4FC3F7",
    barTint: "rgba(79, 195, 247, 0.12)",
    colors: {
      mainGlyphColor: "#E6E6E6",
      secondaryGlyphColor: "#999999",
      scoreInfoColor: "#E6E6E6",
      staffLineColor: "#6E6E6E",
      barSeparatorColor: "#B4B4B4",
      barNumberColor: "#FF7B72",
    },
  },
};

/** CSS that prints a score drawn in `theme` with the white theme's colors:
 * paper is white whatever the screen shows. Colors outside the palette (the
 * fingering's) are left alone. */
export function printColorRules(theme: ScoreTheme): string {
  const screen = SCORE_THEMES[theme].colors;
  const paper = SCORE_THEMES.white.colors;
  const rules = new Set<string>();
  for (const role of Object.keys(screen) as (keyof ScoreColors)[]) {
    if (screen[role] === paper[role]) continue;
    for (const attribute of ["fill", "stroke"]) {
      rules.add(`.at-surface [${attribute}="${screen[role]}"] { ${attribute}: ${paper[role]}; }`);
    }
  }
  return rules.size ? `@media print {\n${[...rules].join("\n")}\n}` : "";
}
