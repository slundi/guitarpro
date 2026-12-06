// 🎛 Gear › Track setups (Part 12.3): the scores that have track setups,
// with their tracks' setups; a score opens in its tab; a moved one offers
// Find (same notes elsewhere in the index) and Move, or Forget.

import { element, postJson } from "./domKit";
import { t } from "./i18n";
import type { SetupFile } from "./setups";

export interface SetupFilesDeps {
  toast(kind: "success" | "error" | "info", title: string, detail?: string): void;
  apiError(res: Response): Promise<{ error: string; detail: string }>;
  /** Open the score at `path` (its tab). */
  open(path: string): void;
}

export interface SetupFilesPage {
  refresh(): Promise<void>;
}

interface Candidate {
  path: string;
  title: string;
  artist: string | null;
  similarity: number;
}

export function initSetupFilesPage(deps: SetupFilesDeps): SetupFilesPage {
  const list = document.getElementById("setup-files-list")!;
  const message = (error: unknown): string => (error instanceof Error ? error.message : String(error));

  async function failed(res: Response, title: string): Promise<void> {
    const err = await deps.apiError(res);
    deps.toast("error", title, err.detail || err.error);
  }

  function render(files: SetupFile[]): void {
    list.innerHTML = "";
    if (files.length === 0) {
      list.append(element("p", "panel-note", t("setupFiles.none")));
      return;
    }
    for (const file of files) list.append(renderFile(file));
  }

  function renderFile(file: SetupFile): HTMLElement {
    const row = element("div", "setup-file");
    row.classList.toggle("missing", !file.exists);
    const head = element("div", "setup-file-head");
    const title = element("span", "gear-row-name", file.artist ? `${file.title} — ${file.artist}` : file.title);
    head.append(title);
    if (file.exists) {
      const open = element("button", "link-button", t("setupFiles.open"));
      open.type = "button";
      open.addEventListener("click", () => deps.open(file.path));
      head.append(open);
    } else {
      head.append(element("span", "setup-file-missing", t("setupFiles.missing")));
    }
    row.append(head, element("span", "saved-sub setup-file-path", file.path));

    const byTrack = new Map<string, string[]>();
    for (const setup of file.setups) {
      const track = setup.track_name || t("setups.track", { number: setup.track + 1 });
      byTrack.set(track, [...(byTrack.get(track) ?? []), setup.is_default ? `★ ${setup.name}` : setup.name]);
    }
    for (const [track, names] of byTrack) {
      row.append(element("div", "setup-file-track", `${track}: ${names.join(", ")}`));
    }

    if (!file.exists) {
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
      forget.addEventListener("click", () => void forgetFile(file));
      actions.append(forget);
      row.append(actions, candidates);
    }
    return row;
  }

  async function findFor(file: SetupFile, box: HTMLElement): Promise<void> {
    box.textContent = t("setupFiles.searching");
    try {
      const res = await fetch(`/api/setups/find?${new URLSearchParams({ path: file.path })}`);
      if (!res.ok) {
        box.textContent = "";
        await failed(res, t("setupFiles.findFailed"));
        return;
      }
      const { candidates } = await res.json() as { candidates: Candidate[] };
      box.innerHTML = "";
      if (candidates.length === 0) {
        box.append(element("p", "settings-hint", t("setupFiles.noCandidate")));
        return;
      }
      for (const candidate of candidates) {
        const line = element("div", "setup-file-candidate");
        const percent = Math.round(candidate.similarity * 100);
        line.append(element("span", undefined, `${candidate.title || candidate.path} (${percent} %)`), element("span", "saved-sub", candidate.path));
        const move = element("button", "link-button", t("setupFiles.move"));
        move.type = "button";
        move.addEventListener("click", () => void moveTo(file, candidate.path));
        line.append(move);
        box.append(line);
      }
    } catch (error) {
      box.textContent = "";
      deps.toast("error", t("setupFiles.findFailed"), message(error));
    }
  }

  async function moveTo(file: SetupFile, to: string): Promise<void> {
    try {
      const res = await postJson("/api/setups/move", { from: file.path, to });
      if (!res.ok) {
        await failed(res, t("setupFiles.moveFailed"));
        return;
      }
      deps.toast("success", t("setupFiles.moved"));
      await refresh();
    } catch (error) {
      deps.toast("error", t("setupFiles.moveFailed"), message(error));
    }
  }

  async function forgetFile(file: SetupFile): Promise<void> {
    if (!confirm(t("setupFiles.forgetConfirm", { name: file.title }))) return;
    try {
      const res = await postJson("/api/setups/forget", { path: file.path });
      if (!res.ok) {
        await failed(res, t("gear.deleteFailed"));
        return;
      }
      await refresh();
    } catch (error) {
      deps.toast("error", t("gear.deleteFailed"), message(error));
    }
  }

  async function refresh(): Promise<void> {
    try {
      const res = await fetch("/api/setups/files");
      if (res.status === 503) {
        list.innerHTML = "";
        list.append(element("p", "panel-note", t("gear.unavailable")));
        return;
      }
      if (!res.ok) {
        await failed(res, t("setups.loadFailed"));
        return;
      }
      render(await res.json() as SetupFile[]);
    } catch (error) {
      deps.toast("error", t("setups.loadFailed"), message(error));
    }
  }

  return { refresh };
}
