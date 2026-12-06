import { readFileSync } from "node:fs";
import { afterEach, describe, expect, it, vi } from "vitest";

import {
  type Catalog,
  LANGS,
  applyTranslations,
  detectLang,
  formatMessage,
  lang,
  parseLangPref,
  placeholdersOf,
  resolveLang,
  setLang,
  t,
  translateKey,
} from "./i18n";
import { en } from "./locales/en";
import { fr } from "./locales/fr";

const catalogs: Record<string, Catalog> = { en, fr };

afterEach(() => setLang("en"));

describe("catalogs", () => {
  it("every language has the English keys, no more", () => {
    for (const code of LANGS) {
      expect(Object.keys(catalogs[code]).sort(), code).toEqual(Object.keys(en).sort());
    }
  });

  it("every message keeps the English placeholders", () => {
    for (const code of LANGS) {
      for (const [key, message] of Object.entries(en)) {
        // A plural form may leave {count} out ("un fichier").
        const expected = placeholdersOf(message).filter((name) => name !== "count");
        const found = placeholdersOf(catalogs[code][key]).filter((name) => name !== "count");
        expect(found, `${code} ${key}`).toEqual(expected);
      }
    }
  });

  it("no message is empty", () => {
    for (const code of LANGS) {
      for (const [key, message] of Object.entries(catalogs[code])) {
        const texts = typeof message === "string" ? [message] : Object.values(message);
        for (const text of texts) expect(text.trim(), `${code} ${key}`).not.toBe("");
      }
    }
  });

  it("index.html names only known keys", () => {
    const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");
    const keys = [...html.matchAll(/data-i18n(?:-[a-z-]+)?="([^"]+)"/g)].map((found) => found[1]);
    expect(keys.length).toBeGreaterThan(100);
    const unknown = keys.filter((key) => !(key in en));
    expect(unknown).toEqual([]);
  });
});

describe("t", () => {
  it("translates in the current language, numbers in its format", () => {
    expect(t("library.browse")).toBe("Browse");
    setLang("fr");
    expect(lang()).toBe("fr");
    expect(t("library.browse")).toBe("Parcourir");
    expect(t("settings.language.auto", { language: "Français" })).toBe("Automatique (Français)");
  });

  it("checks keys and parameters at compile time", () => {
    // @ts-expect-error: no such key (at run time: the key itself)
    expect(t("no.such.key")).toBe("no.such.key");
    // @ts-expect-error: the message needs {language}
    t("settings.language.auto");
    // @ts-expect-error: the message has no parameter
    t("library.browse", { language: "x" });
  });

  it("leaves an unknown placeholder as written", () => {
    expect(t("settings.language.auto", { language: "{x}" })).toBe("Automatic ({x})");
  });
});

describe("translateKey", () => {
  it("is the key itself, with a warning, when unknown", () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    expect(translateKey("tabs.library")).toBe("Library");
    expect(translateKey("nope")).toBe("nope");
    expect(warn).toHaveBeenCalledOnce();
    warn.mockRestore();
  });
});

describe("language choice", () => {
  it("parses the saved choice, auto for anything else", () => {
    expect(parseLangPref("fr")).toBe("fr");
    expect(parseLangPref("en")).toBe("en");
    expect(parseLangPref("de")).toBe("auto");
    expect(parseLangPref(null)).toBe("auto");
  });

  it("auto takes the first system language we have, else English", () => {
    expect(detectLang(["fr-FR", "en-US"])).toBe("fr");
    expect(detectLang(["de-DE", "fr-CA"])).toBe("fr");
    expect(detectLang(["de", "en-GB", "fr"])).toBe("en");
    expect(detectLang(["FR_be"])).toBe("fr");
    expect(detectLang(["de", "it"])).toBe("en");
    expect(detectLang([])).toBe("en");
  });

  it("a chosen language beats the system's", () => {
    expect(resolveLang("en", ["fr-FR"])).toBe("en");
    expect(resolveLang("auto", ["fr-FR"])).toBe("fr");
  });
});

describe("plurals", () => {
  const files = { one: "{count} file", other: "{count} files" };
  const fichiers = { one: "{count} fichier", other: "{count} fichiers" };

  it("pick the form by count with the language's rules", () => {
    expect(formatMessage(files, { count: 1 })).toBe("1 file");
    expect(formatMessage(files, { count: 0 })).toBe("0 files");
    setLang("fr");
    // French: 0 and 1 are singular; thousands grouped.
    expect(formatMessage(fichiers, { count: 0 })).toBe("0 fichier");
    expect(formatMessage(fichiers, { count: 1234 })).toMatch(/^1\s234 fichiers$/u);
  });

  it("fall back to other for a form the message lacks", () => {
    setLang("fr");
    // French "many" (1 000 000) isn't written: other is used.
    expect(formatMessage(fichiers, { count: 1_000_000 })).toMatch(/fichiers$/);
  });
});

/** Just enough of the DOM for `applyTranslations`. */
class FakeElement {
  textContent = "";
  title = "";
  readonly attributes = new Map<string, string>();
  constructor(attributes: Record<string, string>) {
    for (const [name, value] of Object.entries(attributes)) this.attributes.set(name, value);
  }
  getAttribute(name: string): string | null {
    return this.attributes.get(name) ?? null;
  }
  setAttribute(name: string, value: string): void {
    this.attributes.set(name, value);
  }
}

describe("applyTranslations", () => {
  it("sets text, title, placeholder and aria-label", () => {
    const text = new FakeElement({ "data-i18n": "library.browse" });
    const input = new FakeElement({
      "data-i18n-title": "search.artist.title",
      "data-i18n-placeholder": "search.artist",
      "data-i18n-aria-label": "search.artist",
    });
    const all = [text, input];
    const root = {
      querySelectorAll: (selector: string) => {
        const attribute = selector.slice(1, -1);
        return all.filter((el) => el.attributes.has(attribute));
      },
    } as unknown as ParentNode;
    setLang("fr");
    applyTranslations(root);
    expect(text.textContent).toBe("Parcourir");
    expect(input.title).toBe("Texte n'importe où dans l'artiste, ou en choisir un");
    expect(input.getAttribute("placeholder")).toBe("Artiste");
    expect(input.getAttribute("aria-label")).toBe("Artiste");
  });
});
