// Tracks removed from the score file itself (Roadmap-web 22.2): a dialog
// lists every track with a box, the ones asked for ticked (a track's menu ›
// "Remove from file…", the merge's "Remove the originals…"); then the
// server's check, the shared confirmation (fileEditDialog.ts) and the save.
// Rules in removeTracks.ts.

import { element } from "./domKit";
import { type EditCheck, type EditSavedBase, acceptedOf } from "./fileEdit";
import { confirmFileEdit } from "./fileEditDialog";
import { t } from "./i18n";
import { canRemove, quotedNames, type Removed, type RemoveNote, removeNotes } from "./removeTracks";
import { type TrackRemap, removalRemap } from "./trackRemap";

export type RemoveSaved = Removed & EditSavedBase;

export interface RemoveTracksDeps {
  /** The open score's track names (by file index) and the order shown;
   * `null` while none is ready. */
  tracks(): { names: string[]; order: number[] } | null;
  sessionId(): string | null;
  toast(kind: "success" | "error" | "info", title: string, detail?: string): void;
  parseError(res: Response): Promise<{ error: string; detail: string }>;
  /** The tracks are removed from the file of session `id`. */
  saved(result: RemoveSaved, remap: TrackRemap, id: string): void;
}

export interface RemoveTracksView {
  /** Ask which tracks to remove, `ticked` ticked. */
  open(ticked: number[]): void;
  isOpen(): boolean;
}

function noteText(note: RemoveNote): string {
  switch (note.kind) {
    case "lyrics":
      return t("removeTracks.note.lyrics");
    case "tempos":
      return t("removeTracks.note.tempos", { count: note.count, tracks: note.tracks });
    case "temposLost":
      return t("removeTracks.note.temposLost", { count: note.count });
  }
}

export function initRemoveTracksView(deps: RemoveTracksDeps): RemoveTracksView {
  const dialog = document.getElementById("remove-tracks-dialog")!;
  const list = document.getElementById("remove-tracks-list")!;
  const next = document.getElementById("remove-tracks-next") as HTMLButtonElement;
  let busy = false;

  const unnamed = (index: number): string => t("setups.track", { number: index + 1 });
  const boxes = (): HTMLInputElement[] => [...list.querySelectorAll<HTMLInputElement>("input[type=checkbox]")];
  const ticked = (): number[] =>
    boxes()
      .filter((box) => box.checked)
      .map((box) => Number(box.value))
      .sort((left, right) => left - right);

  function update(): void {
    const count = ticked().length;
    next.textContent = t("removeTracks.next", { count });
    next.disabled = busy || !canRemove(count, boxes().length);
  }

  function close(): void {
    dialog.classList.remove("visible");
    list.textContent = "";
  }

  async function remove(tracks: number[]): Promise<void> {
    const id = deps.sessionId();
    const shown = deps.tracks();
    if (!id || !shown) return;
    const post = (path: string, body: object): Promise<Response> =>
      fetch(`/api/score/${id}${path}`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
      });
    const failed = async (res: Response): Promise<void> => {
      const err = await deps.parseError(res);
      const detail = res.status === 409 ? t("merge.conflict") : err.detail || err.error;
      deps.toast("error", t("removeTracks.failed"), detail);
    };
    busy = true;
    try {
      // A trial run first: what the save writes, what goes with the tracks.
      const checked = await post("/tracks/remove/check", { tracks });
      if (!checked.ok) {
        await failed(checked);
        return;
      }
      const check = await checked.json() as EditCheck<Removed>;
      const names = quotedNames(check.removed_names, (position) => unnamed(check.tracks[position] ?? position));
      const details = [t("removeTracks.confirm.list", { names }), ...removeNotes(check).map(noteText)];
      const title = t("removeTracks.confirm.title", { count: check.tracks.length });
      if (!await confirmFileEdit({ title, details, check })) return;
      const res = await post("/tracks/remove", { tracks, accept: acceptedOf(check) });
      if (!res.ok) {
        await failed(res);
        return;
      }
      const result = await res.json() as RemoveSaved;
      deps.saved(result, removalRemap(shown.names.length, result.tracks), id);
    } catch (e) {
      deps.toast("error", t("removeTracks.failed"), e instanceof Error ? e.message : String(e));
    } finally {
      busy = false;
    }
  }

  next.addEventListener("click", () => {
    const tracks = ticked();
    if (!canRemove(tracks.length, boxes().length)) return;
    close();
    void remove(tracks);
  });
  for (const id of ["remove-tracks-cancel", "remove-tracks-close"]) {
    document.getElementById(id)!.addEventListener("click", close);
  }
  dialog.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      close();
    }
  });
  dialog.addEventListener("mousedown", (event) => {
    if (event.target === dialog) close();
  });

  return {
    open(wanted) {
      const shown = deps.tracks();
      if (!shown || busy) return;
      list.textContent = "";
      for (const index of shown.order) {
        const label = element("label");
        const box = element("input");
        box.type = "checkbox";
        box.value = String(index);
        box.checked = wanted.includes(index);
        box.addEventListener("change", update);
        label.append(box, element("span", undefined, shown.names[index]?.trim() || unnamed(index)));
        list.append(label);
      }
      update();
      dialog.classList.add("visible");
      (list.querySelector<HTMLInputElement>("input:checked") ?? next).focus();
    },
    isOpen: () => dialog.classList.contains("visible"),
  };
}
