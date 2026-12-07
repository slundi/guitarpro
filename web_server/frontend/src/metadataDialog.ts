// The "Edit info" dialog (Roadmap-web 15.3 / 15.4): one file's metadata, or
// several files' at once ("(mixed)" where they differ). One file saves at
// once (its new name previewed); a batch is reviewed first (a dry run lists
// what changes per file), then saved, then each file's result is shown.

import { element, postJson } from "./domKit";
import { type MessageKey, t } from "./i18n";
import {
  type EditModel,
  type FieldState,
  type FileChange,
  type MetadataField,
  type ReadItem,
  type SaveItem,
  buildModel,
  buildSaveRequest,
  changedValues,
  fileName,
  hasChanges,
  isMultiline,
  matchedCount,
  musicBrainzValues,
  NAME_FIELDS,
  summarizeSave,
  valueProblem,
} from "./metadataEdit";

export type ToastKind = "success" | "error" | "info";

export interface EditorHooks {
  toast(kind: ToastKind, title: string, detail?: string): void;
  /** The rename pattern from the settings (the default without one). */
  renamePattern(): Promise<string>;
  /** Files were saved: the page brings its lists and tabs up to date. */
  saved(items: SaveItem[]): void;
}

const dialog = (): HTMLElement => document.getElementById("meta-dialog")!;
const body = (): HTMLElement => document.getElementById("meta-dialog-body")!;
const heading = (): HTMLElement => document.getElementById("meta-dialog-title")!;

/** Which open of the dialog is current (a late answer of a closed one is dropped). */
let openSeq = 0;
let closeHandlerSet = false;

/** Whether the dialog is shown (the page's shortcuts stay quiet). */
export function isMetadataEditorOpen(): boolean {
  return document.getElementById("meta-dialog")?.classList.contains("visible") ?? false;
}

function closeDialog(): void {
  openSeq += 1;
  dialog().classList.remove("visible");
  body().textContent = "";
}

function setUpClose(): void {
  if (closeHandlerSet) return;
  closeHandlerSet = true;
  document.getElementById("meta-dialog-close")!.addEventListener("click", closeDialog);
  dialog().addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      closeDialog();
    }
  });
  // A click on the backdrop (not in the box) closes it.
  dialog().addEventListener("mousedown", (event) => {
    if (event.target === dialog()) closeDialog();
  });
}

/** The server's `{ error, detail }`, or the status text. */
async function errorOf(res: Response): Promise<{ error: string; detail: string }> {
  try {
    const parsed = await res.json() as { error?: string; detail?: string };
    return { error: parsed.error ?? res.statusText, detail: parsed.detail ?? "" };
  } catch {
    return { error: res.statusText || t("meta.failed"), detail: "" };
  }
}

const FIELD_KEYS = {
  title: "meta.field.title",
  subtitle: "meta.field.subtitle",
  artist: "meta.field.artist",
  album: "meta.field.album",
  music: "meta.field.music",
  words: "meta.field.words",
  copyright: "meta.field.copyright",
  tabber: "meta.field.tabber",
  instructions: "meta.field.instructions",
  notice: "meta.field.notice",
} as const satisfies Record<MetadataField, MessageKey>;

/** A field's name in this form ("Words & music" when every file is GP3/GP4). */
export function fieldLabel(field: MetadataField, model?: EditModel): string {
  if (field === "music" && model?.wordsAndMusic) return t("meta.field.wordsAndMusic");
  return t(FIELD_KEYS[field]);
}

/** Open the editor for `paths` (one file, or a batch). */
export async function openMetadataEditor(paths: string[], hooks: EditorHooks): Promise<void> {
  if (paths.length === 0) return;
  setUpClose();
  const seq = ++openSeq;
  heading().textContent = paths.length === 1 ? t("meta.title.one") : t("meta.title.many", { count: paths.length });
  body().textContent = t("meta.reading");
  dialog().classList.add("visible");
  let items: ReadItem[];
  try {
    const res = await postJson("/api/files/metadata/read", { paths });
    if (!res.ok) {
      const err = await errorOf(res);
      if (seq === openSeq) body().textContent = `${t("meta.readFailed")}: ${err.error} ${err.detail}`;
      return;
    }
    items = (await res.json() as { files: ReadItem[] }).files;
  } catch (e) {
    if (seq === openSeq) body().textContent = `${t("meta.readFailed")}: ${e instanceof Error ? e.message : String(e)}`;
    return;
  }
  if (seq !== openSeq) return;
  const pattern = await hooks.renamePattern();
  if (seq !== openSeq) return;
  new Editor(buildModel(items), pattern, hooks, paths).show();
}

/** One open of the dialog: the form, then (a batch) its review and results. */
class Editor {
  /** Fields the user typed in: their text. */
  private readonly edits = new Map<MetadataField, string>();
  private readonly inputs = new Map<MetadataField, HTMLInputElement | HTMLTextAreaElement>();
  private rename = false;
  private musicbrainzNames = false;
  private readonly status = element("div", "meta-status");
  private readonly preview = element("div", "meta-preview");
  private previewTimer: ReturnType<typeof setTimeout> | null = null;
  private previewSeq = 0;
  private readonly seq = openSeq;

  constructor(
    private readonly model: EditModel,
    private readonly pattern: string,
    private readonly hooks: EditorHooks,
    private readonly asked: string[],
  ) {}

  private get single(): boolean {
    return this.asked.length === 1;
  }

  private get live(): boolean {
    return this.seq === openSeq;
  }

  show(): void {
    const root = body();
    root.textContent = "";
    this.inputs.clear();
    if (this.model.files.length === 0) {
      root.append(this.failedList(this.model.failed.map(({ path, error }) => ({ path, detail: error.detail }))));
      root.append(this.buttons([[t("common.close"), closeDialog, false]]));
      return;
    }
    if (this.single) {
      root.append(element("div", "meta-file", fileName(this.model.files[0].path)));
    } else {
      root.append(element("div", "meta-file", t("meta.files", { count: this.model.files.length })));
    }
    if (this.model.failed.length > 0) {
      root.append(this.failedList(this.model.failed.map(({ path, error }) => ({ path, detail: error.detail }))));
    }
    const form = element("form", "meta-form");
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      void this.primary();
    });
    for (const state of this.model.fields) form.append(this.fieldRow(state));
    root.append(form);
    root.append(...this.musicBrainzControls(), this.renameControls(), this.status);
    const primaryLabel = this.single ? t("common.save") : t("meta.review");
    root.append(this.buttons([[t("common.cancel"), closeDialog, false], [primaryLabel, () => void this.primary(), true]]));
    this.inputs.values().next().value?.focus();
  }

  private failedList(files: Array<{ path: string; detail: string }>): HTMLElement {
    const box = element("details", "meta-failed");
    box.open = files.length <= 3;
    box.append(element("summary", "", t("meta.unreadable", { count: files.length })));
    for (const file of files) {
      const line = element("div", "meta-failed-line");
      line.append(element("span", "meta-failed-name", fileName(file.path)), element("span", "meta-failed-detail", file.detail));
      line.title = file.path;
      box.append(line);
    }
    return box;
  }

  private fieldRow(state: FieldState): HTMLElement {
    const row = element("label", "meta-field");
    row.append(element("span", "meta-field-label", fieldLabel(state.field, this.model)));
    const input = isMultiline(state.field) ? element("textarea") : element("input");
    if (input instanceof HTMLTextAreaElement) input.rows = 3;
    else input.type = "text";
    input.value = this.edits.get(state.field) ?? state.value;
    input.disabled = this.musicbrainzNames && NAME_FIELDS.includes(state.field);
    input.spellcheck = false;
    if (state.mixed) input.placeholder = t("meta.mixed");
    input.addEventListener("input", () => {
      this.edits.set(state.field, input.value);
      keep.hidden = !state.mixed;
      this.checkValue(state.field, input);
      this.schedulePreview();
    });
    this.inputs.set(state.field, input);
    // A touched "(mixed)" field writes its value to all; ↺ gives each file
    // its own back.
    const keep = element("button", "meta-keep", "↺");
    keep.type = "button";
    keep.hidden = !(state.mixed && this.edits.has(state.field));
    keep.title = t("meta.keepEach");
    keep.setAttribute("aria-label", t("meta.keepEach"));
    keep.addEventListener("click", (event) => {
      event.preventDefault();
      this.edits.delete(state.field);
      input.value = "";
      keep.hidden = true;
      this.checkValue(state.field, input);
      this.schedulePreview();
    });
    const control = element("span", "meta-field-control");
    control.append(input, keep);
    row.append(control);
    const hints: string[] = [];
    if (state.missingIn > 0) hints.push(t("meta.notStoredIn", { count: state.missingIn }));
    if (state.field === "music" && this.model.someWordsAndMusic) hints.push(t("meta.wordsAndMusicHint"));
    if (state.mixed) hints.push(t("meta.mixedHint"));
    if (hints.length > 0) row.append(element("span", "meta-field-hint", hints.join(" · ")));
    return row;
  }

  private checkValue(field: MetadataField, input: HTMLInputElement | HTMLTextAreaElement): void {
    const problem = valueProblem(field, input.value);
    input.setCustomValidity(problem === "tooLong" ? t("meta.tooLong") : problem === "lineBreak" ? t("meta.lineBreak") : "");
    input.classList.toggle("invalid", problem !== null);
  }

  private musicBrainzControls(): HTMLElement[] {
    const matched = matchedCount(this.model);
    if (matched === 0) return [];
    if (this.single) {
      const names = musicBrainzValues(this.model.files[0].musicbrainz);
      const button = element("button", "link-button meta-mb", t("meta.useMusicBrainz"));
      button.type = "button";
      button.title = NAME_FIELDS.filter((field) => names[field]).map((field) => `${fieldLabel(field)}: ${names[field]}`).join("\n");
      button.addEventListener("click", () => {
        for (const field of NAME_FIELDS) {
          const value = names[field];
          const input = this.inputs.get(field);
          if (value === undefined || !input) continue;
          input.value = value;
          this.edits.set(field, value);
        }
        this.schedulePreview();
      });
      return [button];
    }
    const label = element("label", "meta-check");
    const box = element("input");
    box.type = "checkbox";
    box.checked = this.musicbrainzNames;
    box.addEventListener("change", () => {
      this.musicbrainzNames = box.checked;
      for (const field of NAME_FIELDS) {
        const input = this.inputs.get(field);
        if (input) input.disabled = box.checked;
      }
    });
    label.append(box, element("span", "", t("meta.applyMusicBrainz", { matched, count: this.model.files.length })));
    return [label];
  }

  private renameControls(): HTMLElement {
    const wrapper = element("div", "meta-rename");
    const label = element("label", "meta-check");
    const box = element("input");
    box.type = "checkbox";
    box.checked = this.rename;
    box.addEventListener("change", () => {
      this.rename = box.checked;
      this.schedulePreview();
    });
    const text = this.single ? t("meta.renameOne", { pattern: this.pattern }) : t("meta.renameMany", { pattern: this.pattern });
    label.append(box, element("span", "", text));
    label.title = t("meta.rename.title");
    wrapper.append(label, this.preview);
    return wrapper;
  }

  private buttons(actions: Array<[string, () => void, boolean]>): HTMLElement {
    const row = element("div", "meta-actions");
    row.append(element("div", "meta-spacer"));
    for (const [label, action, primary] of actions) {
      const button = element("button", primary ? "meta-primary" : "", label);
      button.type = "button";
      button.addEventListener("click", action);
      row.append(button);
    }
    return row;
  }

  /** Whether every typed value can be saved (the first wrong one focused). */
  private valid(): boolean {
    for (const [field, input] of this.inputs) {
      if (valueProblem(field, input.value) !== null) {
        input.reportValidity();
        input.focus();
        return false;
      }
    }
    return true;
  }

  private request(dryRun: boolean): ReturnType<typeof buildSaveRequest> | null {
    const set = changedValues(this.model, this.edits);
    if (!hasChanges(set, this.rename, this.musicbrainzNames)) return null;
    return buildSaveRequest(this.model, set, { rename: this.rename, musicbrainzNames: this.musicbrainzNames, dryRun });
  }

  /** One file: the new name, from a dry run, a moment after typing stops. */
  private schedulePreview(): void {
    if (!this.single) return;
    if (this.previewTimer) clearTimeout(this.previewTimer);
    this.preview.textContent = "";
    if (!this.rename) return;
    this.previewTimer = setTimeout(() => void this.showPreview(), 300);
  }

  private async showPreview(): Promise<void> {
    const request = this.request(true);
    if (!request || !this.valid()) return;
    const seq = ++this.previewSeq;
    try {
      const res = await postJson("/api/files/metadata", request);
      if (seq !== this.previewSeq || !this.live) return;
      if (!res.ok) {
        this.preview.textContent = (await errorOf(res)).detail;
        return;
      }
      const item = (await res.json() as { files: SaveItem[] }).files[0];
      this.preview.textContent = item?.new_path ? `→ ${fileName(item.new_path)}` : t("meta.nameKept");
    } catch {
      // A preview is a convenience.
    }
  }

  private async primary(): Promise<void> {
    if (!this.valid()) return;
    if (this.single) await this.save();
    else await this.review();
  }

  private busy(on: boolean): void {
    body().querySelectorAll<HTMLButtonElement>("button").forEach((button) => (button.disabled = on));
    body().classList.toggle("busy", on);
  }

  /** POST the request; its items, or `null` (the error shown). */
  private async send(dryRun: boolean): Promise<SaveItem[] | null> {
    const request = this.request(dryRun);
    if (!request) {
      this.status.textContent = t("meta.nothing");
      return null;
    }
    this.status.textContent = dryRun ? t("meta.checking") : t("meta.saving");
    this.busy(true);
    try {
      const res = await postJson("/api/files/metadata", request);
      if (!this.live) return null;
      if (!res.ok) {
        const err = await errorOf(res);
        this.status.textContent = "";
        if (res.status === 409) this.showConflict(err.detail);
        else this.status.textContent = `${err.error}: ${err.detail}`;
        return null;
      }
      this.status.textContent = "";
      return (await res.json() as { files: SaveItem[] }).files;
    } catch (e) {
      if (this.live) this.status.textContent = `${t("meta.failed")}: ${e instanceof Error ? e.message : String(e)}`;
      return null;
    } finally {
      if (this.live) this.busy(false);
    }
  }

  /** The file changed on disk since it was read: read it again. */
  private showConflict(detail: string): void {
    this.status.textContent = "";
    this.status.append(element("span", "meta-error", `${t("meta.conflict")} `));
    const reload = element("button", "link-button", t("meta.reload"));
    reload.type = "button";
    reload.title = detail;
    reload.addEventListener("click", () => void openMetadataEditor(this.asked, this.hooks));
    this.status.append(reload);
  }

  /** One file: save, close, say so. */
  private async save(): Promise<void> {
    const items = await this.send(false);
    if (!items) return;
    const item = items[0];
    if (!item || item.status === "failed") {
      this.status.textContent = `${t("meta.failed")}: ${item?.error?.detail ?? ""}`;
      this.status.classList.add("meta-error");
      return;
    }
    closeDialog();
    this.hooks.saved(items);
    if (item.status === "unchanged") {
      this.hooks.toast("info", t("meta.unchanged"));
      return;
    }
    const details = [item.new_path ? `→ ${fileName(item.new_path)}` : "", ...(item.warnings ?? [])].filter(Boolean);
    if (item.skipped?.length) {
      details.push(t("meta.skipped", { fields: item.skipped.map((field) => fieldLabel(field)).join(", ") }));
    }
    this.hooks.toast("success", t("meta.saved"), details.join("\n") || undefined);
  }

  /** A batch: what will change, per file, before saving. */
  private async review(): Promise<void> {
    const items = await this.send(true);
    if (!items) return;
    const summary = summarizeSave(this.model, items);
    const root = body();
    root.textContent = "";
    heading().textContent = t("meta.reviewTitle");
    if (summary.changed.length === 0) {
      root.append(element("p", "meta-note", t("meta.nothingChanges")));
    } else {
      root.append(element("p", "meta-note", t("meta.willChange", { count: summary.changed.length })));
    }
    root.append(this.changeList(summary.changed, summary.unchanged, summary.failed.map(({ path, error }) => ({ path, detail: error.detail }))));
    root.append(this.status);
    const actions: Array<[string, () => void, boolean]> = [[t("meta.back"), () => this.backToForm(), false]];
    if (summary.changed.length > 0) {
      actions.push([t("meta.saveFiles", { count: summary.changed.length }), () => void this.saveBatch(), true]);
    }
    root.append(this.buttons(actions));
  }

  /** The form again, as it was left (it's built from the editor's state). */
  private backToForm(): void {
    heading().textContent = t("meta.title.many", { count: this.asked.length });
    this.show();
  }

  private changeList(
    changed: FileChange[],
    unchanged: number,
    failed: Array<{ path: string; detail: string }>,
  ): HTMLElement {
    const list = element("div", "meta-changes");
    for (const file of changed) {
      const entry = element("div", "meta-change");
      entry.title = file.path;
      const name = element("div", "meta-change-name", file.name);
      if (file.newName) name.append(element("span", "meta-change-rename", ` → ${file.newName}`));
      entry.append(name);
      for (const change of file.changes) {
        const line = element("div", "meta-change-line");
        line.append(
          element("span", "meta-change-field", `${fieldLabel(change.field)}: `),
          element("del", "", change.from || t("meta.empty")),
          document.createTextNode(" → "),
          element("ins", "", change.to || t("meta.empty")),
        );
        entry.append(line);
      }
      if (file.skipped.length > 0) {
        entry.append(element("div", "meta-change-note", t("meta.skipped", { fields: file.skipped.map((field) => fieldLabel(field)).join(", ") })));
      }
      for (const warning of file.warnings) entry.append(element("div", "meta-change-note", warning));
      list.append(entry);
    }
    if (unchanged > 0) list.append(element("div", "meta-note", t("meta.unchangedCount", { count: unchanged })));
    if (failed.length > 0) list.append(this.failedList(failed));
    return list;
  }

  /** A batch: save, then each file's result. */
  private async saveBatch(): Promise<void> {
    const items = await this.send(false);
    if (!items) return;
    this.hooks.saved(items);
    const summary = summarizeSave(this.model, items);
    const root = body();
    root.textContent = "";
    heading().textContent = t("meta.doneTitle");
    root.append(element("p", "meta-note", t("meta.savedCount", { count: summary.changed.length })));
    root.append(this.changeList(summary.changed, summary.unchanged, summary.failed.map(({ path, error }) => ({ path, detail: error.detail }))));
    root.append(this.buttons([[t("common.close"), closeDialog, true]]));
  }
}
