// Lyrics written into the score file itself (Roadmap-web 22.5):
// - the lyrics a track shows from another (10.2) saved as its own: the
//   server's check, the shared confirmation (fileEditDialog.ts), the save.
//   GP4–5 keep one lyric track, so the source loses its lyrics: the
//   confirmation says so and offers a GPX copy instead;
// - a track's lyrics removed (its menu › "Remove lyrics…"): a small dialog
//   picks all lines or one (a single-line track goes straight on), then the
//   same check, confirmation and save.
// Rules in lyricsEdit.ts.

import { element } from "./domKit";
import { type EditCheck, type EditSavedBase, acceptedOf } from "./fileEdit";
import { confirmFileEditChoice } from "./fileEditDialog";
import { t } from "./i18n";
import { type Cleared, type LyricLineChoice, type ProjectNote, type Projected, gpxCopyUrl, projectNotes } from "./lyricsEdit";

export type ProjectSaved = Projected & EditSavedBase;
export type ClearSaved = Cleared & EditSavedBase;

export interface LyricsEditDeps {
  sessionId(): string | null;
  /** A track's name (0-based index). */
  trackName(index: number): string;
  toast(kind: "success" | "error" | "info", title: string, detail?: string): void;
  parseError(res: Response): Promise<{ error: string; detail: string }>;
  /** Download `url` (the GPX copy). */
  download(url: string): void;
  /** The shown lyrics are now the target's own in the file of session `id`. */
  projected(result: ProjectSaved, id: string): void;
  /** The lyrics are removed from the file of session `id`. */
  cleared(result: ClearSaved, id: string): void;
}

export interface LyricsEditView {
  /** Save the lyrics `target` shows from `source` into the file. */
  saveProjection(target: number, source: number): void;
  /** Remove `track`'s lyrics (`lines`: those it has). */
  removeLyrics(track: number, lines: LyricLineChoice[]): void;
  isOpen(): boolean;
}

function noteText(note: ProjectNote): string {
  switch (note.kind) {
    case "replaced":
      return t("lyricsEdit.note.replaced");
    case "sourceLoses":
      return t("lyricsEdit.note.sourceLoses", { source: note.source });
    case "moved":
      return t("lyricsEdit.note.moved", { count: note.count });
    case "merged":
      return t("lyricsEdit.note.merged", { count: note.count });
    case "dropped":
      return t("lyricsEdit.note.dropped", { count: note.count });
  }
}

/** "Line 2: Sun-ny day …". */
function lineLabel(choice: LyricLineChoice): string {
  return t("lyricsEdit.line", { number: choice.line + 1, words: choice.words });
}

export function initLyricsEditView(deps: LyricsEditDeps): LyricsEditView {
  const dialog = document.getElementById("remove-lyrics-dialog")!;
  const title = document.getElementById("remove-lyrics-title")!;
  const list = document.getElementById("remove-lyrics-list")!;
  const next = document.getElementById("remove-lyrics-next") as HTMLButtonElement;
  let busy = false;
  /** The track the dialog is open for. */
  let dialogTrack: number | null = null;

  function post(id: string, path: string, body: object): Promise<Response> {
    return fetch(`/api/score/${id}${path}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
  }

  async function failed(res: Response, what: string): Promise<void> {
    const err = await deps.parseError(res);
    const detail = res.status === 409 ? t("merge.conflict") : err.detail || err.error;
    deps.toast("error", what, detail);
  }

  /** The check, the confirmation and the save of one edit; `alternative`
   * is the confirmation's third way, if any. */
  async function run<T>(
    path: string,
    body: object,
    what: string,
    confirm: (check: EditCheck<T>) => { title: string; details: string[]; alternative?: () => void },
    saved: (result: T & EditSavedBase, id: string) => void,
  ): Promise<void> {
    const id = deps.sessionId();
    if (!id || busy) return;
    busy = true;
    try {
      // A trial run first: what the save writes.
      const checked = await post(id, `${path}/check`, body);
      if (!checked.ok) {
        await failed(checked, what);
        return;
      }
      const check = await checked.json() as EditCheck<T>;
      const asked = confirm(check);
      const alternative = asked.alternative ? t("lyricsEdit.gpxCopy") : undefined;
      const choice = await confirmFileEditChoice({ title: asked.title, details: asked.details, check, alternative });
      if (choice === "alternative") asked.alternative?.();
      if (choice !== "save") return;
      const res = await post(id, path, { ...body, accept: acceptedOf(check) });
      if (!res.ok) {
        await failed(res, what);
        return;
      }
      saved(await res.json() as T & EditSavedBase, id);
    } catch (e) {
      deps.toast("error", what, e instanceof Error ? e.message : String(e));
    } finally {
      busy = false;
    }
  }

  function clear(track: number, line: number | null): void {
    void run<Cleared>(
      "/lyrics/clear",
      line === null ? { track } : { track, line },
      t("lyricsEdit.clearFailed"),
      (check) => ({
        title: check.line === null
          ? t("lyricsEdit.clear.title", { name: check.name || deps.trackName(track) })
          : t("lyricsEdit.clear.lineTitle", { number: check.line + 1, name: check.name || deps.trackName(track) }),
        details: [],
      }),
      deps.cleared,
    );
  }

  function closeDialog(): void {
    dialog.classList.remove("visible");
    list.textContent = "";
    dialogTrack = null;
  }

  next.addEventListener("click", () => {
    const track = dialogTrack;
    const picked = list.querySelector<HTMLInputElement>("input:checked");
    if (track === null || !picked) return;
    closeDialog();
    clear(track, picked.value === "" ? null : Number(picked.value));
  });
  for (const id of ["remove-lyrics-cancel", "remove-lyrics-close"]) {
    document.getElementById(id)!.addEventListener("click", closeDialog);
  }
  dialog.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      closeDialog();
    }
  });
  dialog.addEventListener("mousedown", (event) => {
    if (event.target === dialog) closeDialog();
  });

  function radio(value: string, label: string, checked: boolean): HTMLLabelElement {
    const row = element("label");
    const input = element("input");
    input.type = "radio";
    input.name = "remove-lyrics-line";
    input.value = value;
    input.checked = checked;
    row.append(input, element("span", undefined, label));
    return row;
  }

  return {
    saveProjection(target, source) {
      void run<Projected>(
        "/lyrics/project",
        { target, source },
        t("lyricsEdit.projectFailed"),
        (check) => ({
          title: t("lyricsEdit.project.title", { target: check.target_name || deps.trackName(target) }),
          details: [
            t("lyricsEdit.project.from", { source: check.source_name || deps.trackName(source), count: check.copied }),
            ...projectNotes(check).map(noteText),
          ],
          alternative: check.source_loses
            ? () => {
              const id = deps.sessionId();
              if (id) deps.download(gpxCopyUrl(id, target, source));
            }
            : undefined,
        }),
        deps.projected,
      );
    },
    removeLyrics(track, lines) {
      if (busy || lines.length === 0) return;
      if (lines.length === 1) {
        clear(track, null);
        return;
      }
      dialogTrack = track;
      title.textContent = t("lyricsEdit.clear.dialogTitle", { name: deps.trackName(track) });
      list.textContent = "";
      list.append(radio("", t("lyricsEdit.allLines", { count: lines.length }), true));
      for (const choice of lines) list.append(radio(String(choice.line), lineLabel(choice), false));
      dialog.classList.add("visible");
      list.querySelector<HTMLInputElement>("input:checked")?.focus();
    },
    isOpen: () => dialog.classList.contains("visible"),
  };
}
