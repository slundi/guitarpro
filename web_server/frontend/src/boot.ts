// The page's entry: pick the UI language (the server's setting, else this
// browser's copy, else the system's), translate the static page, then
// start the app. `main.ts` is loaded only now so that every string it
// builds, even at import time, is in that language.

import { applyTranslations, resolveLang, setLang, systemLanguages, t } from "./i18n";
import { chooseLangPref, loadServerSettings, readLangMirror, writeLangMirror } from "./serverSettings";

function browserStorage(): Storage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

async function boot(): Promise<void> {
  const storage = browserStorage();
  const server = await loadServerSettings();
  const pref = chooseLangPref(server, readLangMirror(storage));
  if (server) writeLangMirror(storage, pref);
  const lang = resolveLang(pref, systemLanguages());
  setLang(lang);
  document.documentElement.lang = lang;
  document.title = t("app.title");
  applyTranslations(document);
  await import("./main");
}

void boot();
