// UI translations: English is the source catalog, French must have the
// same keys (a missing one fails `tsc`) and the same placeholders
// (i18n.test.ts). The language is chosen once at startup (`boot.ts`):
// changing it reloads the page, so nothing is re-rendered live.

import { en } from "./locales/en";
import { fr } from "./locales/fr";

export type Lang = "en" | "fr";
/** What the user picked: a language, or the system's ("auto"). */
export type LangPref = Lang | "auto";

export const LANGS: readonly Lang[] = ["en", "fr"];
/** Each language's own name, the same in every UI language. */
export const LANG_NAMES: Record<Lang, string> = { en: "English", fr: "Français" };

/** The localStorage mirror of the server's setting (see `boot.ts`). */
export const PREF_LANGUAGE = "language";

/** A message with plural forms, picked by `Intl.PluralRules` on `count`. */
export type Plural = Partial<Record<Intl.LDMLPluralRule, string>> & { other: string };
export type Message = string | Plural;
export type Catalog = Record<string, Message>;

export type MessageKey = keyof typeof en;
/** Every language's catalog has exactly the English keys. */
export type Translations = Record<MessageKey, Message>;

/** `{name}` placeholders of a message string. */
type Placeholders<S extends string> = S extends `${string}{${infer Name}}${infer Rest}`
  ? Name | Placeholders<Rest>
  : never;

type ParamsOf<M> = M extends string
  ? Placeholders<M>
  : M extends Plural
    ? "count" | { [Form in keyof M]: M[Form] extends string ? Placeholders<M[Form]> : never }[keyof M]
    : never;

export type Params<K extends MessageKey> = Record<ParamsOf<(typeof en)[K]>, string | number>;
/** The keys of messages without placeholders (`t(key)` alone). */
export type PlainKey = { [K in MessageKey]: [ParamsOf<(typeof en)[K]>] extends [never] ? K : never }[MessageKey];
/** No argument for a message without placeholders, the values otherwise. */
type ParamArgs<K extends MessageKey> = [ParamsOf<(typeof en)[K]>] extends [never] ? [] : [params: Params<K>];

const CATALOGS: Record<Lang, Translations> = { en, fr };

let current: Lang = "en";

export function parseLangPref(raw: unknown): LangPref {
  return raw === "en" || raw === "fr" ? raw : "auto";
}

/** The first of the system's languages we have (`fr-CA` → `fr`), else
 * English. */
export function detectLang(languages: readonly string[]): Lang {
  for (const tag of languages) {
    const base = tag.toLowerCase().split(/[-_]/)[0];
    const found = LANGS.find((lang) => lang === base);
    if (found) return found;
  }
  return "en";
}

export function resolveLang(pref: LangPref, languages: readonly string[]): Lang {
  return pref === "auto" ? detectLang(languages) : pref;
}

/** The system's languages, most wanted first. */
export function systemLanguages(): readonly string[] {
  if (typeof navigator === "undefined") return [];
  return navigator.languages?.length ? navigator.languages : [navigator.language].filter(Boolean);
}

export function setLang(lang: Lang): void {
  current = lang;
}

export function lang(): Lang {
  return current;
}

/** `{name}` → its value; numbers in the language's format. */
function interpolate(text: string, params: Record<string, string | number> | undefined): string {
  if (!params) return text;
  return text.replace(/\{(\w+)\}/g, (whole, name: string) => {
    const value = params[name];
    if (value === undefined) return whole;
    return typeof value === "number" ? value.toLocaleString(current) : value;
  });
}

function pick(message: Message, params: Record<string, string | number> | undefined): string {
  if (typeof message === "string") return message;
  const count = Number(params?.count ?? 0);
  const form = new Intl.PluralRules(current).select(count);
  return message[form] ?? message.other;
}

function lookup(key: string): Message | undefined {
  const catalog: Catalog = CATALOGS[current];
  const english: Catalog = en;
  return catalog[key] ?? english[key];
}

/** A message in the current language's rules: its plural form for
 * `count`, `{placeholders}` filled. */
export function formatMessage(message: Message, params?: Record<string, string | number>): string {
  return interpolate(pick(message, params), params);
}

/** The message `key` in the current language, `{placeholders}` filled
 * (English, then the key itself, should a key slip past the types). */
export function t<K extends MessageKey>(key: K, ...args: ParamArgs<K>): string {
  const message = lookup(key);
  if (message === undefined) return key;
  return formatMessage(message, args[0] as Record<string, string | number> | undefined);
}

/** `t` for a key that isn't known at compile time (the page's
 * `data-i18n*` attributes): the key itself when unknown. */
export function translateKey(key: string): string {
  const message = lookup(key);
  if (message === undefined) {
    console.warn(`i18n: no message "${key}"`);
    return key;
  }
  return pick(message, undefined);
}

/** The attributes an element names its messages with, and what they set. */
const ATTRIBUTES: readonly [attribute: string, apply: (el: HTMLElement, text: string) => void][] = [
  ["data-i18n", (el, text) => { el.textContent = text; }],
  ["data-i18n-title", (el, text) => { el.title = text; }],
  ["data-i18n-placeholder", (el, text) => { el.setAttribute("placeholder", text); }],
  ["data-i18n-aria-label", (el, text) => { el.setAttribute("aria-label", text); }],
];

/** Translate the static text under `root`: `data-i18n` (the element's
 * text: put it on a span holding only that text), `data-i18n-title`,
 * `data-i18n-placeholder` and `data-i18n-aria-label`. */
export function applyTranslations(root: ParentNode): void {
  for (const [attribute, apply] of ATTRIBUTES) {
    root.querySelectorAll<HTMLElement>(`[${attribute}]`).forEach((el) => {
      const key = el.getAttribute(attribute);
      if (key) apply(el, translateKey(key));
    });
  }
}

/** The keys a catalog's message uses as placeholders (tests). */
export function placeholdersOf(message: Message): string[] {
  const texts = typeof message === "string" ? [message] : Object.values(message);
  const names = new Set<string>();
  for (const text of texts) {
    for (const found of text.matchAll(/\{(\w+)\}/g)) names.add(found[1]);
  }
  return [...names].sort();
}
