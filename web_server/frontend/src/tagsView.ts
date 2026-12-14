// Tags (Part 14) on the page: the files' chips, the editor opened by a 🏷
// (one file or several), and the tag filter menu of Search and Favorites.
// The Tags page itself is `tagsPage.ts`; what's computed, `tags.ts`.

import { element, postJson } from "./domKit";
import { t } from "./i18n";
import { attachSuggest } from "./suggest";
import {
  EMPTY_CATALOG,
  NO_TAG_FILTER,
  type Tag,
  type TagCatalog,
  type TagFilter,
  findTag,
  isTagFilterSet,
  knownTagFilter,
  namespaceOf,
  setTagFilter,
  sharedTags,
  tagFilterSummary,
  tagLabel,
  tagSections,
  tagSuggestions,
  tagsOf,
} from "./tags";

/** The most files one request tells the tags of (the server's bound). */
const FILES_PER_REQUEST = 2000;

export interface TagsDeps {
  toast(kind: "success" | "error" | "info", title: string, detail?: string): void;
  apiError(res: Response): Promise<{ error: string; detail: string }>;
}

interface Applied extends TagCatalog {
  files: Record<string, number[]>;
  skipped: number;
}

/** The catalog and the files' tags as last heard from the server; whoever
 * shows them listens (`onChange`). */
export class TagStore {
  catalog: TagCatalog = EMPTY_CATALOG;
  /** The server keeps tags (`false` until it answered). */
  available = false;
  private readonly files = new Map<string, number[]>();
  /** The files whose tags are up to date (`refresh` forgets that). */
  private readonly fresh = new Set<string>();
  private readonly wanted = new Set<string>();
  private readonly listeners: Array<() => void> = [];

  constructor(readonly deps: TagsDeps) {}

  onChange(listener: () => void): void {
    this.listeners.push(listener);
  }

  private changed(): void {
    for (const listener of this.listeners) listener();
  }

  /** The tags of `path` as known now ([] until heard). */
  of(path: string): readonly number[] {
    return this.files.get(path) ?? [];
  }

  /** Ask for the tags of `path` (with the others wanted at the same time);
   * `onChange` tells them. */
  want(path: string): void {
    if (!this.available || this.fresh.has(path) || this.wanted.has(path)) return;
    if (this.wanted.size === 0) {
      setTimeout(() => {
        const paths = [...this.wanted];
        this.wanted.clear();
        void this.load(paths).then((some) => {
          if (some) this.changed();
        });
      }, 0);
    }
    this.wanted.add(path);
  }

  /** Get the tags of `paths` not known yet; whether there were any such. */
  async load(paths: readonly string[]): Promise<boolean> {
    const missing = this.available ? [...new Set(paths)].filter((path) => !this.fresh.has(path)) : [];
    for (let start = 0; start < missing.length; start += FILES_PER_REQUEST) {
      const some = missing.slice(start, start + FILES_PER_REQUEST);
      try {
        const res = await postJson("/api/tags/files", { paths: some });
        if (!res.ok) return false;
        const { files } = await res.json() as { files: Record<string, number[]> };
        for (const path of some) {
          this.files.set(path, files[path] ?? []);
          this.fresh.add(path);
        }
      } catch {
        // The rows just show no tags.
        return false;
      }
    }
    return missing.length > 0;
  }

  /** The catalog again, and every file's tags when next wanted. */
  async refresh(): Promise<void> {
    try {
      const res = await fetch("/api/tags");
      this.available = res.ok;
      if (res.ok) this.catalog = await res.json() as TagCatalog;
    } catch {
      return;
    }
    this.fresh.clear();
    this.changed();
  }

  /** Put `add` (as typed) on the files and take `remove` off; whether it
   * was done. No file: the tags are only created. */
  async apply(paths: string[], add: string[], remove: number[]): Promise<boolean> {
    return this.send("/api/tags/apply", { paths, add, remove }, (body) => {
      const { files, skipped, ...catalog } = body as Applied;
      this.catalog = catalog;
      for (const [path, ids] of Object.entries(files)) {
        this.files.set(path, ids);
        this.fresh.add(path);
      }
      if (skipped > 0) this.deps.toast("info", t("tags.skipped", { count: skipped }));
    });
  }

  /** Rename a tag, remove it, change a namespace: the server answers the
   * catalog; the files' tags may have changed with it. */
  async edit(url: string, request: object): Promise<boolean> {
    return this.send(url, request, (body) => {
      this.catalog = body as TagCatalog;
      this.fresh.clear();
    });
  }

  private async send(url: string, request: object, done: (body: unknown) => void): Promise<boolean> {
    try {
      const res = await postJson(url, request);
      if (!res.ok) {
        const err = await this.deps.apiError(res);
        this.deps.toast("error", t("tags.failed"), err.detail || err.error);
        return false;
      }
      done(await res.json());
    } catch (error) {
      this.deps.toast("error", t("tags.failed"), error instanceof Error ? error.message : String(error));
      return false;
    }
    this.changed();
    return true;
  }

  /** A file moved in the app (the server moved its tags). */
  rename(from: string, to: string): void {
    const ids = this.files.get(from);
    if (from === to || !ids) return;
    this.files.delete(from);
    this.fresh.delete(from);
    this.files.set(to, ids);
  }
}

// ── Chips ────────────────────────────────────────────────────────────────────

/** A tag in its namespace's color (a plain one gray). */
export function tagChip(catalog: TagCatalog, tag: Tag): HTMLSpanElement {
  const space = namespaceOf(catalog, tag);
  const chip = element("span", "tag-chip");
  if (space) {
    chip.dataset.color = space.color;
    chip.append(element("span", "tag-chip-space", `${space.name}:`));
  }
  chip.append(tag.name);
  return chip;
}

function fillChips(store: TagStore, box: HTMLElement): void {
  const path = box.dataset.tagsOf ?? "";
  const tags = tagsOf(store.catalog, store.of(path));
  box.replaceChildren(...tags.map((tag) => tagChip(store.catalog, tag)));
  box.hidden = tags.length === 0;
  store.want(path);
}

/** The chips of the file at `path`, kept up to date by `refreshChips`. */
export function tagChips(store: TagStore, path: string): HTMLSpanElement {
  const box = element("span", "tag-chips");
  box.dataset.tagsOf = path;
  fillChips(store, box);
  return box;
}

/** Every chip shown, as the store knows them now. */
export function refreshChips(store: TagStore): void {
  document.querySelectorAll<HTMLElement>(".tag-chips[data-tags-of]").forEach((box) => fillChips(store, box));
}

/** A row's 🏷: opens the editor on its file. */
export function tagButton(store: TagStore, path: string): HTMLButtonElement {
  const button = element("button", "tag-btn", "🏷");
  button.type = "button";
  button.title = t("tags.edit");
  button.setAttribute("aria-label", t("tags.edit"));
  button.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    void openTagEditor(store, button, [path]);
  });
  return button;
}

// ── The editor ───────────────────────────────────────────────────────────────

let closeEditor: (() => void) | null = null;

/** Close the tag editor; whether it was open. */
export function closeTagEditor(): boolean {
  if (!closeEditor) return false;
  closeEditor();
  return true;
}

/** Under `anchor` (above it without room), inside the window. */
function placeUnder(panel: HTMLElement, anchor: DOMRect): void {
  const margin = 8;
  const { innerWidth, innerHeight } = window;
  const left = Math.min(anchor.left, innerWidth - panel.offsetWidth - margin);
  panel.style.left = `${Math.max(margin, left)}px`;
  // Its suggestions open under it: what matters is the room they need.
  if (innerHeight - anchor.bottom < 320 && anchor.top > innerHeight / 2) {
    panel.style.bottom = `${innerHeight - anchor.top + 4}px`;
  } else {
    panel.style.top = `${anchor.bottom + 4}px`;
  }
}

/** Edit the tags of `paths` in a small panel by `anchor`: what's added or
 * taken off is saved at once. */
export async function openTagEditor(store: TagStore, anchor: HTMLElement, paths: string[]): Promise<void> {
  closeTagEditor();
  if (paths.length === 0) return;
  const place = anchor.getBoundingClientRect();
  await store.load(paths);

  const panel = element("div", "tag-editor");
  panel.setAttribute("role", "dialog");
  panel.setAttribute("aria-label", t("tags.edit"));
  const head = element("div", "tag-editor-head");
  const name = paths[0].split("/").pop() ?? paths[0];
  head.append(
    element("span", "tag-editor-title", paths.length === 1 ? t("tags.editor.one", { name }) : t("tags.editor.several", { count: paths.length })),
  );
  const close = element("button", "tag-editor-close", "✕");
  close.type = "button";
  close.title = t("common.close");
  close.setAttribute("aria-label", t("common.close"));
  head.append(close);

  const chips = element("div", "tag-editor-chips");
  const field = element("div", "suggest");
  const input = element("input");
  input.type = "text";
  input.maxLength = 121;
  input.autocomplete = "off";
  input.spellcheck = false;
  input.placeholder = t("tags.editor.placeholder");
  input.setAttribute("aria-label", t("tags.editor.placeholder"));
  input.setAttribute("role", "combobox");
  input.setAttribute("aria-autocomplete", "list");
  input.setAttribute("aria-expanded", "false");
  const list = element("ul", "suggest-list");
  list.id = "tag-editor-list";
  list.hidden = true;
  list.setAttribute("role", "listbox");
  input.setAttribute("aria-controls", list.id);
  field.append(input, list);
  const hint = element("div", "tag-editor-hint");
  panel.append(head, chips, field, hint);
  document.body.append(panel);

  const shared = () => sharedTags(store.catalog, paths.map((path) => store.of(path)));
  const change = async (add: string[], remove: number[]): Promise<boolean> => {
    const done = await store.apply(paths, add, remove);
    // A chip's button clicked is gone: the keys go on in the field.
    if (panel.isConnected) input.focus();
    return done;
  };
  const showHint = (): void => {
    const typed = input.value.trim();
    hint.textContent = typed !== "" && !findTag(store.catalog, typed)
      ? t("tags.editor.creates", { tag: typed })
      : t("tags.editor.hint");
  };
  const render = (): void => {
    const tags = shared();
    chips.replaceChildren(...tags.map(({ tag, count }) => {
      const chip = tagChip(store.catalog, tag);
      const label = tagLabel(store.catalog, tag);
      if (count < paths.length) {
        chip.classList.add("partial");
        chip.append(element("span", "tag-chip-count", `${count}/${paths.length}`));
        const all = element("button", "tag-chip-action", "＋");
        all.type = "button";
        all.title = t("tags.editor.toAll", { tag: label });
        all.setAttribute("aria-label", all.title);
        all.addEventListener("click", () => void change([label], []));
        chip.append(all);
      }
      const remove = element("button", "tag-chip-action", "✕");
      remove.type = "button";
      remove.title = t("tags.editor.remove", { tag: label });
      remove.setAttribute("aria-label", remove.title);
      remove.addEventListener("click", () => void change([], [tag.id]));
      chip.append(remove);
      return chip;
    }));
    if (tags.length === 0) chips.append(element("span", "tag-editor-none", t("tags.editor.none")));
    showHint();
  };

  const suggest = attachSuggest({
    input,
    list,
    load: (text) => {
      const onAll = shared().filter(({ count }) => count === paths.length).map(({ tag }) => tag.id);
      return Promise.resolve(tagSuggestions(store.catalog, text, onAll));
    },
    emptyText: (typed) => typed.trim() ? t("tags.editor.creates", { tag: typed.trim() }) : t("tags.editor.noTags"),
    onChange: (immediate) => {
      const typed = input.value.trim();
      if (immediate && typed !== "") {
        void change([typed], []).then((done) => {
          if (done) suggest.set("", false);
          showHint();
        });
      }
      showHint();
    },
  });

  const outside = (event: MouseEvent): void => {
    if (!panel.contains(event.target as Node | null)) closeTagEditor();
  };
  const onKey = (event: KeyboardEvent): void => {
    if (event.key === "Escape") {
      event.preventDefault();
      closeTagEditor();
      if (anchor.isConnected) anchor.focus();
    }
    // The page's shortcuts aren't for what's typed here.
    event.stopPropagation();
  };
  panel.addEventListener("keydown", onKey);
  document.addEventListener("mousedown", outside);
  close.addEventListener("click", () => closeTagEditor());
  closeEditor = () => {
    closeEditor = null;
    document.removeEventListener("mousedown", outside);
    panel.remove();
  };
  openRender = { panel, render };
  render();
  placeUnder(panel, place);
  input.focus();
}

/** The open editor's render, called when the store changes. */
let openRender: { panel: HTMLElement; render: () => void } | null = null;

/** The open editor, as the store knows its files now. */
export function refreshTagEditor(): void {
  if (openRender?.panel.isConnected) openRender.render();
}

// ── The filter menu ──────────────────────────────────────────────────────────

interface FilterRow {
  box: HTMLInputElement;
  not: HTMLButtonElement;
}

/** A dropdown of the tags, each wanted (☑) or unwanted (≠). Hidden while
 * there is no tag. */
export class TagFilterMenu {
  private picked: TagFilter = NO_TAG_FILTER;
  private readonly summary = element("summary", "", t("tags.filter"));
  private readonly list = element("div", "search-tuning-list");
  private readonly rows = new Map<number, FilterRow>();

  constructor(
    private readonly menu: HTMLDetailsElement,
    private readonly store: TagStore,
    private readonly changed: () => void,
  ) {
    this.summary.title = t("tags.filter.title");
    const panel = element("div", "menu-panel search-tuning-panel");
    panel.setAttribute("role", "group");
    panel.setAttribute("aria-label", t("tags.filter"));
    const clear = element("button", "link-button", t("common.clear"));
    clear.type = "button";
    clear.addEventListener("click", () => this.change(NO_TAG_FILTER));
    panel.append(this.list, clear);
    menu.replaceChildren(this.summary, panel);
    this.refresh();
  }

  get filter(): TagFilter {
    return this.picked;
  }

  /** Show `filter` (no change is reported). */
  set filter(filter: TagFilter) {
    this.picked = filter;
    this.show();
  }

  private change(filter: TagFilter): void {
    this.filter = filter;
    this.changed();
  }

  /** The catalog changed: its tags and counts; those gone are unpicked. */
  refresh(): void {
    const { catalog } = this.store;
    this.menu.hidden = !this.store.available || catalog.tags.length === 0;
    if (this.store.available) this.picked = knownTagFilter(catalog, this.picked);
    this.rows.clear();
    this.list.replaceChildren(...tagSections(catalog).flatMap((section) => {
      const rows = section.tags.map((tag) => this.row(tag));
      if (!section.namespace) return rows;
      const heading = element("div", "tag-filter-space", section.namespace.name);
      heading.dataset.color = section.namespace.color;
      return [heading, ...rows];
    }));
    this.show();
  }

  private row(tag: Tag): HTMLElement {
    const label = tagLabel(this.store.catalog, tag);
    const row = element("div", "tag-filter-row");
    const wanted = element("label", "search-tuning-item");
    const box = element("input");
    box.type = "checkbox";
    box.addEventListener("change", () => this.change(setTagFilter(this.picked, tag.id, box.checked ? "include" : null)));
    wanted.append(box, element("span", "tag-filter-name", tag.name), element("span", "suggest-count", String(tag.files)));
    const not = element("button", "tag-filter-not", "≠");
    not.type = "button";
    not.title = t("tags.filter.without", { tag: label });
    not.setAttribute("aria-label", not.title);
    not.addEventListener("click", () => {
      const without = this.picked.exclude.includes(tag.id);
      this.change(setTagFilter(this.picked, tag.id, without ? null : "exclude"));
    });
    row.append(wanted, not);
    this.rows.set(tag.id, { box, not });
    return row;
  }

  private show(): void {
    this.summary.textContent = tagFilterSummary(this.store.catalog, this.picked, t("tags.filter"));
    this.menu.classList.toggle("has-active", isTagFilterSet(this.picked));
    for (const [id, { box, not }] of this.rows) {
      box.checked = this.picked.include.includes(id);
      not.setAttribute("aria-pressed", String(this.picked.exclude.includes(id)));
    }
  }
}
