import { describe, expect, it } from "vitest";
import {
  DEFAULT_IMAGE_OPTIONS,
  composeSvg,
  contentBox,
  escapeXml,
  imageFileName,
  imageTitle,
  parseImageOptions,
  pngSize,
  standaloneFontCss,
} from "./imageExport";

describe("the saved image options", () => {
  it("default when none were saved or they can't be read", () => {
    expect(parseImageOptions(null)).toEqual(DEFAULT_IMAGE_OPTIONS);
    expect(parseImageOptions("{oops")).toEqual(DEFAULT_IMAGE_OPTIONS);
    expect(parseImageOptions("[1]")).toEqual(DEFAULT_IMAGE_OPTIONS);
  });

  it("keep each valid field", () => {
    const saved = { format: "svg", scale: 3, colors: "print", transparent: true, title: false };
    expect(parseImageOptions(JSON.stringify(saved))).toEqual(saved);
  });

  it("default each unknown field alone", () => {
    const parsed = parseImageOptions(JSON.stringify({ format: "gif", scale: 4, colors: "print", transparent: "yes" }));
    expect(parsed).toEqual({ ...DEFAULT_IMAGE_OPTIONS, colors: "print" });
  });
});

describe("the title line", () => {
  const bars = { firstBar: 4, lastBar: 7 };

  it("names the song, the artist and the bars", () => {
    expect(imageTitle("Song", "Artist", bars)).toBe("Song — Artist · bars 5–8");
  });

  it("leaves blank parts out", () => {
    expect(imageTitle("Song", " ", bars)).toBe("Song · bars 5–8");
    expect(imageTitle("", "", { firstBar: 2, lastBar: 2 })).toBe("bar 3");
  });
});

describe("the image's file name", () => {
  it("names the bars", () => {
    expect(imageFileName("Song", { firstBar: 4, lastBar: 7 }, "png")).toBe("Song - bars 5-8.png");
    expect(imageFileName("Song", { firstBar: 0, lastBar: 0 }, "svg")).toBe("Song - bar 1.svg");
  });

  it("replaces what a file system may refuse", () => {
    expect(imageFileName("AC/DC: Back?", { firstBar: 0, lastBar: 1 }, "png")).toBe("AC_DC_ Back_ - bars 1-2.png");
    expect(imageFileName("  ", { firstBar: 0, lastBar: 1 }, "png")).toBe("score - bars 1-2.png");
  });
});

describe("the crop box", () => {
  it("surrounds every box with the padding", () => {
    const box = contentBox([{ x: 20, y: 30, w: 100, h: 50 }, { x: 40, y: 90, w: 300, h: 40 }], 10);
    expect(box).toEqual({ x: 10, y: 20, w: 340, h: 120 });
  });

  it("never starts before the render", () => {
    expect(contentBox([{ x: 3, y: 4, w: 10, h: 10 }], 10)).toEqual({ x: 0, y: 0, w: 23, h: 24 });
  });

  it("is nothing without boxes", () => {
    expect(contentBox([], 10)).toBeNull();
  });
});

describe("the PNG's size", () => {
  it("scales the SVG's size up", () => {
    expect(pngSize(400.2, 300, 2)).toEqual({ width: 801, height: 600 });
  });

  it("refuses what a canvas can't hold", () => {
    expect(pngSize(9000, 100, 2)).toBeNull();
    expect(pngSize(16000, 16000, 1.1)).toBeNull();
  });
});

describe("the music font's CSS", () => {
  const alphaTabCss = `
    @font-face {
        font-display: block;
        font-family: 'alphaTab';
        src: url("/font/Bravura.woff2") format('woff2'),url("/font/Bravura.otf") format('opentype');
        font-weight: normal;
    }
    .at-surface.at .at {
        font-family: 'alphaTab';
        font-size: 34px;
    }`;

  it("loads the font from the data URL", () => {
    const css = standaloneFontCss(alphaTabCss, "data:font/woff2;base64,AAAA");
    expect(css).toContain(`src: url("data:font/woff2;base64,AAAA") format('woff2');`);
    expect(css).not.toContain("Bravura");
  });

  it("applies to any .at element", () => {
    const css = standaloneFontCss(alphaTabCss, "data:,");
    expect(css).toContain(".at { font-family: 'alphaTab'; font-size: 34px; }");
    expect(css).not.toContain("at-surface");
  });

  it("handles a numbered font family", () => {
    expect(standaloneFontCss(".at-surface.at2 .at { x: 1; }", "data:,")).toBe(".at { x: 1; }");
  });
});

describe("the composed SVG", () => {
  const parts = [
    { x: 0, y: 0, svg: `<svg width="500" height="100"><path id="a" fill="url(#g)"/><use href="#a"/></svg>` },
    { x: 0, y: 100, svg: `<svg width="500" height="80"><path id="a"/></svg>` },
  ];

  it("cuts the parts to the box", () => {
    const { svg, width, height } = composeSvg({ parts, box: { x: 10, y: 20, w: 300.4, h: 150 }, background: null, css: "", title: null });
    expect(width).toBe(301);
    expect(height).toBe(150);
    expect(svg).toContain(`viewBox="0 0 301 150"`);
    expect(svg).toContain(`<g transform="translate(-10,-20)">`);
    expect(svg).toContain(`<g transform="translate(0,100)">`);
    expect(svg).not.toContain("<rect");
    expect(svg).not.toContain("<style>");
  });

  it("gives each part's ids their own prefix", () => {
    const { svg } = composeSvg({ parts, box: { x: 0, y: 0, w: 500, h: 180 }, background: null, css: "", title: null });
    expect(svg).toContain(`id="p0_a" fill="url(#p0_g)"`);
    expect(svg).toContain(`href="#p0_a"`);
    expect(svg).toContain(`id="p1_a"`);
  });

  it("puts the page color, the font and the title above", () => {
    const { svg, height } = composeSvg({
      parts,
      box: { x: 0, y: 0, w: 500, h: 180 },
      background: "#FFFFFF",
      css: ".at { x: 1; }",
      title: { text: "Rock & Roll <live>", color: "#000000" },
    });
    expect(height).toBe(206);
    expect(svg).toContain(`<style>.at { x: 1; }</style>`);
    expect(svg).toContain(`<rect width="100%" height="100%" fill="#FFFFFF"/>`);
    expect(svg).toContain(">Rock &amp; Roll &lt;live&gt;</text>");
    expect(svg).toContain(`<g transform="translate(0,26)">`);
  });

  it("escapes XML text", () => {
    expect(escapeXml(`a<b>&"c"`)).toBe("a&lt;b&gt;&amp;&quot;c&quot;");
  });
});
