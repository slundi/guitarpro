import { describe, expect, it, vi } from "vitest";

import { PREF_LANGUAGE } from "./i18n";
import {
  chooseLangPref,
  loadServerSettings,
  readLangMirror,
  saveLanguage,
  writeLangMirror,
} from "./serverSettings";

function memoryStorage(): Storage {
  const items = new Map<string, string>();
  return {
    get length() { return items.size; },
    clear: () => items.clear(),
    getItem: (key) => items.get(key) ?? null,
    key: (index) => [...items.keys()][index] ?? null,
    removeItem: (key) => { items.delete(key); },
    setItem: (key, value) => { items.set(key, value); },
  };
}

function json(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}

describe("loadServerSettings", () => {
  it("reads the server's language", async () => {
    const fetcher = vi.fn(async () => json(200, { language: "fr" }));
    expect(await loadServerSettings(fetcher)).toEqual({ language: "fr" });
    expect(fetcher).toHaveBeenCalledWith("/api/settings", expect.anything());
  });

  it("an unknown language is the default", async () => {
    expect(await loadServerSettings(async () => json(200, { language: "de" }))).toEqual({ language: null });
    expect(await loadServerSettings(async () => json(200, {}))).toEqual({ language: null });
  });

  it("is null when the server can't say", async () => {
    expect(await loadServerSettings(async () => json(503, { error: "Unavailable" }))).toBeNull();
    expect(await loadServerSettings(async () => { throw new TypeError("offline"); })).toBeNull();
    expect(await loadServerSettings(async () => new Response("<html>", { status: 200 }))).toBeNull();
  });

  it("gives up after the timeout", async () => {
    const hanging = (_url: string, init?: RequestInit) =>
      new Promise<Response>((_resolve, reject) => {
        init?.signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError")));
      });
    expect(await loadServerSettings(hanging, 10)).toBeNull();
  });
});

describe("saveLanguage", () => {
  it("posts the choice, null for auto, and mirrors it", async () => {
    const storage = memoryStorage();
    const fetcher = vi.fn(async () => json(200, { language: "fr" }));
    expect(await saveLanguage("fr", storage, fetcher)).toBe("server");
    expect(fetcher).toHaveBeenCalledWith("/api/settings", expect.objectContaining({
      method: "POST",
      body: JSON.stringify({ language: "fr" }),
    }));
    expect(storage.getItem(PREF_LANGUAGE)).toBe("fr");

    expect(await saveLanguage("auto", storage, fetcher)).toBe("server");
    expect(fetcher).toHaveBeenLastCalledWith("/api/settings", expect.objectContaining({
      body: JSON.stringify({ language: null }),
    }));
    expect(storage.getItem(PREF_LANGUAGE)).toBeNull();
  });

  it("is browser-only when the server can't keep it", async () => {
    const storage = memoryStorage();
    expect(await saveLanguage("fr", storage, async () => json(503, {}))).toBe("browser-only");
    expect(await saveLanguage("en", storage, async () => { throw new TypeError("offline"); })).toBe("browser-only");
    expect(storage.getItem(PREF_LANGUAGE)).toBe("en");
  });
});

describe("mirror", () => {
  it("round-trips, auto when absent or unknown", () => {
    const storage = memoryStorage();
    expect(readLangMirror(storage)).toBe("auto");
    writeLangMirror(storage, "fr");
    expect(readLangMirror(storage)).toBe("fr");
    storage.setItem(PREF_LANGUAGE, "de");
    expect(readLangMirror(storage)).toBe("auto");
    expect(readLangMirror(null)).toBe("auto");
  });

  it("survives a storage that throws", () => {
    const broken = {
      getItem: () => { throw new Error("blocked"); },
      setItem: () => { throw new Error("full"); },
      removeItem: () => { throw new Error("blocked"); },
    } as unknown as Storage;
    expect(readLangMirror(broken)).toBe("auto");
    expect(() => writeLangMirror(broken, "fr")).not.toThrow();
  });
});

describe("chooseLangPref", () => {
  it("the server's answer wins, even auto; the mirror when it can't say", () => {
    expect(chooseLangPref({ language: "fr" }, "en")).toBe("fr");
    expect(chooseLangPref({ language: null }, "fr")).toBe("auto");
    expect(chooseLangPref(null, "fr")).toBe("fr");
  });
});
