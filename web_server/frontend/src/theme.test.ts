import * as alphaTab from "@coderline/alphatab";
import { describe, expect, it } from "vitest";

import { hexToRgb } from "./analysis";
import {
  type ScoreColors,
  type ScoreTheme,
  SCORE_THEMES,
  parseScoreTheme,
  parseUiTheme,
  printColorRules,
} from "./theme";

const THEMES = Object.keys(SCORE_THEMES) as ScoreTheme[];

/** WCAG contrast ratio of two `#RRGGBB` colors. */
function contrast(first: string, second: string): number {
  const luminance = (hex: string): number => {
    const [red, green, blue] = hexToRgb(hex)!.map((channel) => {
      const value = channel / 255;
      return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
  };
  const [darker, lighter] = [luminance(first), luminance(second)].sort((left, right) => left - right);
  return (lighter + 0.05) / (darker + 0.05);
}

describe("saved themes", () => {
  it("reads the UI theme, dark by default", () => {
    expect(parseUiTheme("light")).toBe("light");
    expect(parseUiTheme("dark")).toBe("dark");
    expect(parseUiTheme(null)).toBe("dark");
    expect(parseUiTheme("blue")).toBe("dark");
  });

  it("reads the score theme, dark by default", () => {
    for (const theme of THEMES) expect(parseScoreTheme(theme)).toBe(theme);
    expect(parseScoreTheme(null)).toBe("dark");
    expect(parseScoreTheme("sepia")).toBe("dark");
    expect(parseScoreTheme("toString")).toBe("dark");
  });
});

describe.each(THEMES)("score theme %s", (theme) => {
  const { background, colors } = SCORE_THEMES[theme];

  it("is readable on its page", () => {
    expect(contrast(colors.mainGlyphColor, background)).toBeGreaterThan(12);
    expect(contrast(colors.scoreInfoColor, background)).toBeGreaterThan(12);
    expect(contrast(colors.secondaryGlyphColor, background)).toBeGreaterThan(4.5);
    expect(contrast(colors.barNumberColor, background)).toBeGreaterThan(4.5);
    expect(contrast(colors.staffLineColor, background)).toBeGreaterThan(2);
  });

  it("shows the playback cursor apart from the notes", () => {
    const { cursor, barTint } = SCORE_THEMES[theme];
    expect(contrast(cursor, background)).toBeGreaterThan(3);
    expect(cursor).not.toBe(colors.mainGlyphColor);
    expect(barTint).toMatch(/^rgba\(\d+, \d+, \d+, 0\.\d+\)$/);
  });

  it("is written by alphaTab exactly as listed, so the print rules match", () => {
    const settings = new alphaTab.Settings();
    settings.fillFromJson({ display: { resources: { ...colors } } });
    for (const role of Object.keys(colors) as (keyof ScoreColors)[]) {
      expect(settings.display.resources[role].rgba).toBe(colors[role]);
    }
  });

  it("gives a color one meaning on paper", () => {
    const paper = new Map<string, string>();
    for (const role of Object.keys(colors) as (keyof ScoreColors)[]) {
      const printed = SCORE_THEMES.white.colors[role];
      expect(paper.get(colors[role]) ?? printed).toBe(printed);
      paper.set(colors[role], printed);
    }
  });
});

describe("printColorRules", () => {
  it("prints a dark score black on white", () => {
    const rules = printColorRules("dark");
    expect(rules).toMatch(/^@media print \{/);
    expect(rules).toContain('.at-surface [fill="#E6E6E6"] { fill: #000000; }');
    expect(rules).toContain('.at-surface [stroke="#E6E6E6"] { stroke: #000000; }');
  });

  it("has nothing to change for the white theme", () => {
    expect(printColorRules("white")).toBe("");
  });
});
