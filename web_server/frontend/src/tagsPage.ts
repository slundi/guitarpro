// Favorites › Tags (Part 14): every tag under its namespace with its files,
// to list, rename (onto another: the two become one) or delete; the
// namespaces' color and "one value per file"; and the tagged files that
// are no longer there.

import { element, postJson, toolButton } from "./domKit";
import { t } from "./i18n";
import {
  type MissingTaggedFile,
  TAG_COLORS,
  type Tag,
  type TagNamespace,
  type TagSection,
  findTag,
  tagLabel,
  tagSections,
  tagsOf,
} from "./tags";
import { type TagStore, tagChip } from "./tagsView";

export interface TagsPageDeps {
  /** List the tag's files in Search. */
  list(tag: Tag): void;
}

/** The file's title, else its name. */
function shownName(title: string, path: string): string {
  return title || (path.split("/").pop() ?? path);
}

interface Candidate {
  path: string;
  title: string;
  similarity: number;
}

export interface TagsPage {
  /** The catalog, as the store knows it now. */
  render(): void;
  /** The files no longer there, asked again. */
  loadMissing(): Promise<void>;
}

export function initTagsPage(store: TagStore, deps: TagsPageDeps): TagsPage {
  const list = document.getElementById("tags-list")!;
  const missingBox = document.getElementById("tags-missing")!;
  const count = document.getElementById("tags-count")!;
  const form = document.getElementById("tags-add") as HTMLFormElement;
  const input = document.getElementById("tags-add-input") as HTMLInputElement;
  /** What's being renamed, as a key ("tag 3", "namespace 1"). */
  let renaming: string | null = null;
  /** The namespace whose colors are shown. */
  let coloring: number | null = null;

  const failed = async (res: Response, title: string): Promise<void> => {
    const err = await store.deps.apiError(res);
    store.deps.toast("error", title, err.detail || err.error);
  };
  const thrown = (title: string, error: unknown): void =>
    store.deps.toast("error", title, error instanceof Error ? error.message : String(error));

  /** A field in place of a name: Enter saves, Escape (or leaving) doesn't. */
  function renameField(value: string, save: (text: string) => Promise<boolean>): HTMLInputElement {
    const field = element("input", "tag-rename");
    field.type = "text";
    field.maxLength = 121;
    field.value = value;
    field.setAttribute("aria-label", t("tags.rename"));
    const leave = (): void => {
      renaming = null;
      render();
    };
    let saving = false;
    field.addEventListener("keydown", (event) => {
      event.stopPropagation();
      if (event.key === "Escape") leave();
      if (event.key !== "Enter") return;
      event.preventDefault();
      if (field.value.trim() === value) {
        leave();
        return;
      }
      saving = true;
      const before = renaming;
      renaming = null;
      void save(field.value.trim()).then((done) => {
        saving = false;
        if (done) return;
        // Refused: the field stays, to be corrected.
        renaming = before;
        field.focus();
      });
    });
    field.addEventListener("blur", () => {
      if (!saving && renaming !== null && field.isConnected) leave();
    });
    setTimeout(() => {
      field.focus();
      field.select();
    }, 0);
    return field;
  }

  function rename(key: string): void {
    renaming = key;
    render();
  }

  async function renameTag(tag: Tag, text: string): Promise<boolean> {
    const other = findTag(store.catalog, text);
    const names = { tag: tagLabel(store.catalog, tag), other: text };
    if (other && other.id !== tag.id && !confirm(t("tags.mergeConfirm", names))) return false;
    return store.edit("/api/tags/rename", { id: tag.id, name: text });
  }

  function renderTag(tag: Tag): HTMLElement {
    const row = element("div", "tag-row");
    const label = tagLabel(store.catalog, tag);
    const key = `tag ${tag.id}`;
    if (renaming === key) {
      row.append(renameField(label, (text) => renameTag(tag, text)));
      return row;
    }
    const open = element("button", "tag-row-open");
    open.type = "button";
    open.title = t("tags.list.title", { tag: label });
    open.append(tagChip(store.catalog, tag), element("span", "saved-sub", t("tags.files", { count: tag.files })));
    open.addEventListener("click", () => deps.list(tag));
    row.append(
      open,
      toolButton("✎", t("tags.rename"), false, () => rename(key)),
      toolButton("✕", t("tags.delete"), false, () => {
        if (tag.files > 0 && !confirm(t("tags.deleteConfirm", { tag: label, count: tag.files }))) return;
        void store.edit("/api/tags/remove", { id: tag.id });
      }),
    );
    return row;
  }

  function renderNamespace(space: TagNamespace): HTMLElement {
    const head = element("div", "tag-space-head");
    const key = `namespace ${space.id}`;
    const change = (edit: object): Promise<boolean> => store.edit("/api/tags/namespace", { id: space.id, ...edit });
    const dot = element("button", "tag-dot");
    dot.type = "button";
    dot.dataset.color = space.color;
    dot.title = t("tags.color");
    dot.setAttribute("aria-label", t("tags.color"));
    dot.setAttribute("aria-expanded", String(coloring === space.id));
    dot.addEventListener("click", () => {
      coloring = coloring === space.id ? null : space.id;
      render();
    });
    head.append(dot);
    if (renaming === key) {
      head.append(renameField(space.name, (name) => change({ name })));
    } else {
      head.append(
        element("h3", "tag-space-name", space.name),
        toolButton("✎", t("tags.namespace.rename"), false, () => rename(key)),
      );
    }
    const one = element("label", "tag-one-value");
    one.title = t("tags.oneValue.title");
    const box = element("input");
    box.type = "checkbox";
    box.checked = space.one_value;
    box.addEventListener("change", () => void change({ one_value: box.checked }));
    one.append(box, element("span", "", t("tags.oneValue")));
    head.append(one);
    if (coloring === space.id) {
      const swatches = element("div", "tag-swatches");
      for (const color of TAG_COLORS) {
        const swatch = element("button", "tag-dot");
        swatch.type = "button";
        swatch.dataset.color = color;
        swatch.title = t(`tags.color.${color}`);
        swatch.setAttribute("aria-label", swatch.title);
        swatch.setAttribute("aria-pressed", String(color === space.color));
        swatch.addEventListener("click", () => {
          coloring = null;
          void change({ color });
        });
        swatches.append(swatch);
      }
      head.append(swatches);
    }
    if (space.several > 0) head.append(element("p", "tag-several", t("tags.several", { count: space.several })));
    return head;
  }

  function renderSection(section: TagSection): HTMLElement {
    const box = element("section", "tag-section");
    box.append(
      section.namespace
        ? renderNamespace(section.namespace)
        : element("h3", "tag-space-name tag-space-head", t("tags.plain")),
    );
    const rows = element("div", "tag-rows");
    rows.append(...section.tags.map(renderTag));
    box.append(rows);
    return box;
  }

  function render(): void {
    const { catalog, available } = store;
    count.textContent = catalog.tags.length > 0 ? `(${catalog.tags.length})` : "";
    form.hidden = !available;
    list.replaceChildren(...tagSections(catalog).map(renderSection));
    if (available && catalog.tags.length === 0) list.append(element("p", "panel-note", t("tags.none")));
  }

  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const text = input.value.trim();
    if (text === "") return;
    void store.apply([], [text], []).then((done) => {
      if (done) input.value = "";
    });
  });

  // ── Files no longer there ─────────────────────────────────────────────────

  function renderMissing(files: MissingTaggedFile[]): void {
    missingBox.replaceChildren();
    if (files.length === 0) return;
    missingBox.append(
      element("h3", "tag-space-name tag-space-head", t("tags.missing", { count: files.length })),
      element("p", "settings-hint", t("tags.missing.hint")),
    );
    for (const file of files) {
      const row = element("div", "setup-file missing");
      const head = element("div", "setup-file-head");
      const title = shownName(file.title, file.path);
      head.append(element("span", "gear-row-name", file.artist ? `${title} — ${file.artist}` : title));
      const chips = element("span", "tag-chips");
      chips.append(...tagsOf(store.catalog, file.tags).map((tag) => tagChip(store.catalog, tag)));
      const actions = element("div", "gear-actions");
      const candidates = element("div", "setup-file-candidates");
      if (file.can_find) {
        const find = element("button", "secondary", t("setupFiles.find"));
        find.type = "button";
        find.addEventListener("click", () => void findFor(file, candidates));
        actions.append(find);
      }
      const forget = element("button", "secondary danger", t("setupFiles.forget"));
      forget.type = "button";
      forget.addEventListener("click", () => {
        if (!confirm(t("tags.forgetConfirm", { name: title }))) return;
        void moveOrForget("/api/tags/forget", { path: file.path }, t("tags.failed"));
      });
      actions.append(forget);
      row.append(head, element("span", "saved-sub setup-file-path", file.path), chips, actions, candidates);
      missingBox.append(row);
    }
  }

  async function findFor(file: MissingTaggedFile, box: HTMLElement): Promise<void> {
    box.textContent = t("setupFiles.searching");
    try {
      const res = await fetch(`/api/tags/find?${new URLSearchParams({ path: file.path })}`);
      box.textContent = "";
      if (!res.ok) {
        await failed(res, t("setupFiles.findFailed"));
        return;
      }
      const { candidates } = await res.json() as { candidates: Candidate[] };
      if (candidates.length === 0) box.append(element("p", "settings-hint", t("setupFiles.noCandidate")));
      for (const candidate of candidates) {
        const line = element("div", "setup-file-candidate");
        const percent = Math.round(candidate.similarity * 100);
        line.append(
          element("span", undefined, `${shownName(candidate.title, candidate.path)} (${percent} %)`),
          element("span", "saved-sub", candidate.path),
        );
        const move = element("button", "link-button", t("tags.moveHere"));
        move.type = "button";
        move.addEventListener("click", () =>
          void moveOrForget("/api/tags/move", { from: file.path, to: candidate.path }, t("tags.failed")));
        line.append(move);
        box.append(line);
      }
    } catch (error) {
      box.textContent = "";
      thrown(t("setupFiles.findFailed"), error);
    }
  }

  async function moveOrForget(url: string, request: object, title: string): Promise<void> {
    try {
      const res = await postJson(url, request);
      if (!res.ok) {
        await failed(res, title);
        return;
      }
    } catch (error) {
      thrown(title, error);
      return;
    }
    await store.refresh();
    await loadMissing();
  }

  async function loadMissing(): Promise<void> {
    if (!store.available) return;
    try {
      const res = await fetch("/api/tags/missing");
      if (!res.ok) return;
      renderMissing((await res.json() as { files: MissingTaggedFile[] }).files);
    } catch {
      // Asked again with the next visit.
    }
  }

  return { render, loadMissing };
}
