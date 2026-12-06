// The settings kept in the server's user database (`/api/settings`), with
// a localStorage mirror for when the server can't keep them (no user
// database) or can't be reached. The server's wins: the desktop app's
// origin (and so its localStorage) changes at every launch.

import { type LangPref, PREF_LANGUAGE, parseLangPref } from "./i18n";

/** How long startup waits for the server's settings. */
export const SETTINGS_TIMEOUT_MS = 2000;

export interface ServerSettings {
  language: "en" | "fr" | null;
}

type Fetch = (input: string, init?: RequestInit) => Promise<Response>;

/** The server's settings; `null` when it can't say (no user database,
 * unreachable, too slow). */
export async function loadServerSettings(
  fetcher: Fetch = fetch,
  timeoutMs = SETTINGS_TIMEOUT_MS,
): Promise<ServerSettings | null> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const res = await fetcher("/api/settings", { signal: controller.signal });
    if (!res.ok) return null;
    const body = await res.json() as Partial<ServerSettings>;
    return { language: body.language === "en" || body.language === "fr" ? body.language : null };
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

/** Where a saved setting ended up. */
export type SaveOutcome = "server" | "browser-only";

/** Keep the language on the server (and the mirror); "browser-only" when
 * the server couldn't keep it. */
export async function saveLanguage(
  pref: LangPref,
  storage: Storage | null,
  fetcher: Fetch = fetch,
): Promise<SaveOutcome> {
  writeLangMirror(storage, pref);
  try {
    const res = await fetcher("/api/settings", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ language: pref === "auto" ? null : pref }),
    });
    return res.ok ? "server" : "browser-only";
  } catch {
    return "browser-only";
  }
}

export function readLangMirror(storage: Storage | null): LangPref {
  try {
    return parseLangPref(storage?.getItem(PREF_LANGUAGE));
  } catch {
    return "auto";
  }
}

export function writeLangMirror(storage: Storage | null, pref: LangPref): void {
  try {
    if (pref === "auto") storage?.removeItem(PREF_LANGUAGE);
    else storage?.setItem(PREF_LANGUAGE, pref);
  } catch {
    // Storage full or blocked: the server's copy (if any) still holds.
  }
}

/** The language to use: the server's when it answered, else the mirror's. */
export function chooseLangPref(server: ServerSettings | null, mirror: LangPref): LangPref {
  return server ? parseLangPref(server.language) : mirror;
}
