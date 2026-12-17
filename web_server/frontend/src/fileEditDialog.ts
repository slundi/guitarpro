// The confirmation every edit written into the file shares (Roadmap-web
// 22.0): what the edit does (its own lines), the loss warning for formats
// written again with less (GP7, MuseScore), the other tracks that change
// all the same (from the server's check), the .bak note; Cancel or "Save
// into the file", and for some edits a third way (a copy downloaded
// instead). Rules in fileEdit.ts.

import { element } from "./domKit";
import { type ChangePart, type EditCheckBase, type RemovedPart, changeParts, needsCare, removedParts } from "./fileEdit";
import { t } from "./i18n";

export interface FileEditConfirm {
  /** "Add the track “Lead + Solo”". */
  title: string;
  /** What the edit does (dropped notes…), one line each. */
  details: string[];
  check: EditCheckBase;
  /** A third button's label: another way than writing the file (22.5's
   * "Download a GPX copy instead"). */
  alternative?: string;
}

/** The user's answer: write the file, take the alternative, or cancel
 * (`null`). */
export type FileEditChoice = "save" | "alternative" | null;

const dialog = (): HTMLElement => document.getElementById("file-edit-dialog")!;
const body = (): HTMLElement => document.getElementById("file-edit-body")!;
const heading = (): HTMLElement => document.getElementById("file-edit-title")!;
const saveButton = (): HTMLButtonElement => document.getElementById("file-edit-save") as HTMLButtonElement;
const cancelButton = (): HTMLButtonElement => document.getElementById("file-edit-cancel") as HTMLButtonElement;
const altButton = (): HTMLButtonElement => document.getElementById("file-edit-alt") as HTMLButtonElement;

/** The open confirmation's answer. */
let answer: ((choice: FileEditChoice) => void) | null = null;
let handlersSet = false;

export function isFileEditDialogOpen(): boolean {
  return dialog().classList.contains("visible");
}

function close(choice: FileEditChoice): void {
  dialog().classList.remove("visible");
  body().textContent = "";
  const resolve = answer;
  answer = null;
  resolve?.(choice);
}

function setUpHandlers(): void {
  if (handlersSet) return;
  handlersSet = true;
  saveButton().addEventListener("click", () => close("save"));
  altButton().addEventListener("click", () => close("alternative"));
  cancelButton().addEventListener("click", () => close(null));
  document.getElementById("file-edit-close")!.addEventListener("click", () => close(null));
  dialog().addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      close(null);
    }
  });
  dialog().addEventListener("mousedown", (event) => {
    if (event.target === dialog()) close(null);
  });
}

function partText(part: ChangePart): string {
  switch (part.kind) {
    case "bars":
      return t("fileEdit.changed.bars", { count: part.count, bars: part.text });
    case "setup":
      return t("fileEdit.changed.setup");
    case "lyrics":
      return t("fileEdit.changed.lyrics");
  }
}

/** The other tracks that change, and the timeline. */
function changedSection(check: EditCheckBase): HTMLElement | null {
  if (check.changed.length === 0 && !check.timeline_changed) return null;
  const section = element("div", "file-edit-changed");
  section.append(element("div", "file-edit-changed-title", t("fileEdit.changed.title", { format: check.format.toUpperCase() })));
  const list = element("ul", "file-edit-changed-list");
  for (const change of check.changed) {
    const item = element("li");
    item.append(element("strong", undefined, change.name), document.createTextNode(`: ${changeParts(change).map(partText).join(", ")}`));
    list.append(item);
  }
  if (check.timeline_changed) list.append(element("li", undefined, t("fileEdit.changed.timeline")));
  section.append(list, element("div", "file-edit-hint", t("fileEdit.changed.hint")));
  return section;
}

function removedPartText(part: RemovedPart): string {
  switch (part.kind) {
    case "licks":
      return t("fileEdit.removed.licks", { count: part.count });
    case "favorite":
      return t("fileEdit.removed.favorite");
    case "setups":
      return t("fileEdit.removed.setups", { names: part.names });
    case "players":
      return t("fileEdit.removed.players", { names: part.names });
  }
}

/** What the user keeps on the tracks the edit removes (22.1). */
function removedSection(check: EditCheckBase): HTMLElement | null {
  const removed = check.removed_data ?? [];
  if (removed.length === 0) return null;
  const section = element("div", "file-edit-changed file-edit-removed");
  section.append(element("div", "file-edit-changed-title", t("fileEdit.removed.title")));
  const list = element("ul", "file-edit-changed-list");
  for (const data of removed) {
    const item = element("li");
    item.append(element("strong", undefined, data.name), document.createTextNode(`: ${removedParts(data).map(removedPartText).join(", ")}`));
    list.append(item);
  }
  section.append(list);
  return section;
}

/** Ask before writing an edit into the file: whether to save. */
export async function confirmFileEdit(options: FileEditConfirm): Promise<boolean> {
  return await confirmFileEditChoice({ ...options, alternative: undefined }) === "save";
}

/** Ask before writing an edit into the file, with the alternative's button
 * when `options.alternative` names one. */
export function confirmFileEditChoice(options: FileEditConfirm): Promise<FileEditChoice> {
  setUpHandlers();
  // One at a time: a confirmation still open is cancelled.
  if (answer) close(null);
  altButton().hidden = !options.alternative;
  altButton().textContent = options.alternative ?? "";
  const { check } = options;
  heading().textContent = options.title;
  const content = body();
  content.textContent = "";
  for (const line of options.details) content.append(element("div", "file-edit-detail", line));
  content.append(element("div", "file-edit-note", t("fileEdit.rewrite", { format: check.format.toUpperCase() })));
  if (check.lossy) content.append(element("div", "file-edit-warning", t("fileEdit.lossy")));
  const removed = removedSection(check);
  if (removed) content.append(removed);
  const changed = changedSection(check);
  if (changed) content.append(changed);
  content.append(element("div", "file-edit-note", check.backup ? t("fileEdit.backup") : t("fileEdit.backupKept")));
  dialog().classList.add("visible");
  (needsCare(check) ? cancelButton() : saveButton()).focus();
  return new Promise((resolve) => {
    answer = resolve;
  });
}
