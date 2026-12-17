// Chord symbols written into the score file itself (Roadmap-web 22.6):
// - one save for all three ways (a track's chords removed, the detected
//   ones saved in their place, the hand edits waiting in the tab): the
//   server's check, the shared confirmation (fileEditDialog.ts), the save;
// - the beat's chord editor (right-click a beat › Chord…): a name (with
//   suggestions: the detected chord, the file's), its diagram from the
//   notes or none, remove; the edit waits in the tab.
// Rules in chordEdit.ts.

import {
  type ChordBeat,
  type ChordNotePart,
  type ChordsEdited,
  type ChordsRequest,
  type NewChord,
  type NewDiagram,
  chordNoteParts,
  parseChordName,
} from "./chordEdit";
import { element } from "./domKit";
import { type EditCheck, type EditSavedBase, acceptedOf } from "./fileEdit";
import { confirmFileEdit } from "./fileEditDialog";
import { t } from "./i18n";

export type ChordsSaved = ChordsEdited & EditSavedBase;

/** The beat the editor opens on. */
export interface BeatChordTarget {
  beat: ChordBeat;
  /** "Rhythm Guitar, bar 3". */
  where: string;
  /** The chord the beat shows now (its waiting edit's, else the file's). */
  current: string | null;
  /** The beat has a chord in the file. */
  fileChord: boolean;
  /** The beat has an edit waiting. */
  pending: boolean;
  /** Names offered (the detected chord, the file's). */
  suggestions: string[];
  /** The shape its notes make (tab tracks), for the diagram. */
  diagram: NewDiagram | null;
}

/** What the editor asks: a chord, none (`null`), or back to the file's. */
export type BeatChordEdit = NewChord | null | "revert";

export interface ChordEditDeps {
  sessionId(): string | null;
  toast(kind: "success" | "error" | "info", title: string, detail?: string): void;
  parseError(res: Response): Promise<{ error: string; detail: string }>;
  /** The chords are written into the file of session `id`. */
  saved(result: ChordsSaved, request: ChordsRequest, id: string): void;
  /** A beat's edit, to wait in the tab. */
  edited(beat: ChordBeat, edit: BeatChordEdit): void;
}

export interface ChordEditView {
  /** Check, confirm and write `request`, titled `title`. */
  save(request: ChordsRequest, title: string): void;
  /** Open the editor on a beat. */
  editBeat(target: BeatChordTarget): void;
  isOpen(): boolean;
  isBusy(): boolean;
}

function partText(part: ChordNotePart): string {
  switch (part.kind) {
    case "set":
      return part.diagrams > 0
        ? t("chordEdit.part.setDiagrams", { count: part.count, diagrams: part.diagrams })
        : t("chordEdit.part.set", { count: part.count });
    case "replaced":
      return t("chordEdit.part.replaced", { count: part.count });
    case "removed":
      return t("chordEdit.part.removed", { count: part.count });
  }
}

export function initChordEditView(deps: ChordEditDeps): ChordEditView {
  const dialog = document.getElementById("chord-edit-dialog")!;
  const title = document.getElementById("chord-edit-title")!;
  const input = document.getElementById("chord-edit-name") as HTMLInputElement;
  const list = document.getElementById("chord-edit-suggestions") as HTMLDataListElement;
  const error = document.getElementById("chord-edit-error")!;
  const diagramRow = document.getElementById("chord-edit-diagram-row")!;
  const diagramBox = document.getElementById("chord-edit-diagram") as HTMLInputElement;
  const removeButton = document.getElementById("chord-edit-remove") as HTMLButtonElement;
  const revertButton = document.getElementById("chord-edit-revert") as HTMLButtonElement;
  const okButton = document.getElementById("chord-edit-ok") as HTMLButtonElement;
  let busy = false;
  let target: BeatChordTarget | null = null;

  function post(id: string, path: string, body: object): Promise<Response> {
    return fetch(`/api/score/${id}${path}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
  }

  async function failed(res: Response): Promise<void> {
    const err = await deps.parseError(res);
    const detail = res.status === 409 ? t("merge.conflict") : err.detail || err.error;
    deps.toast("error", t("chordEdit.failed"), detail);
  }

  async function save(request: ChordsRequest, heading: string): Promise<void> {
    const id = deps.sessionId();
    if (!id || busy) return;
    busy = true;
    try {
      // A trial run first: what the save writes.
      const checked = await post(id, "/chords/check", request);
      if (!checked.ok) {
        await failed(checked);
        return;
      }
      const check = await checked.json() as EditCheck<ChordsEdited>;
      const details = check.tracks.map((track) =>
        t("chordEdit.trackLine", { name: track.name, what: chordNoteParts(track).map(partText).join(", ") || t("chordEdit.part.none") })
      );
      if (!await confirmFileEdit({ title: heading, details, check })) return;
      const res = await post(id, "/chords", { ...request, accept: acceptedOf(check) });
      if (!res.ok) {
        await failed(res);
        return;
      }
      deps.saved(await res.json() as ChordsSaved, request, id);
    } catch (e) {
      deps.toast("error", t("chordEdit.failed"), e instanceof Error ? e.message : String(e));
    } finally {
      busy = false;
    }
  }

  function close(): void {
    dialog.classList.remove("visible");
    target = null;
  }

  function finish(edit: BeatChordEdit): void {
    const beat = target?.beat;
    close();
    if (beat) deps.edited(beat, edit);
  }

  function validate(): void {
    const text = input.value.trim();
    const parsed = parseChordName(text);
    error.textContent = text && !parsed ? t("chordEdit.badName") : "";
    okButton.disabled = parsed === null;
  }

  input.addEventListener("input", validate);
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !okButton.disabled) {
      event.preventDefault();
      okButton.click();
    }
  });
  okButton.addEventListener("click", () => {
    const parsed = parseChordName(input.value);
    if (!parsed || !target) return;
    const diagram = diagramBox.checked && target.diagram ? target.diagram : undefined;
    finish(diagram ? { name: parsed.name, diagram } : { name: parsed.name });
  });
  removeButton.addEventListener("click", () => finish(null));
  revertButton.addEventListener("click", () => finish("revert"));
  for (const id of ["chord-edit-cancel", "chord-edit-close"]) {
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
    save(request, heading) {
      void save(request, heading);
    },
    editBeat(next) {
      target = next;
      title.textContent = t("chordEdit.title", { where: next.where });
      input.value = next.current ?? next.suggestions[0] ?? "";
      list.textContent = "";
      for (const name of new Set(next.suggestions)) list.append(element("option", undefined, name));
      diagramRow.hidden = next.diagram === null;
      diagramBox.checked = next.diagram !== null;
      // Remove: the beat shows a chord. Undo: its waiting edit goes.
      removeButton.hidden = next.current === null;
      revertButton.hidden = !next.pending;
      validate();
      dialog.classList.add("visible");
      input.focus();
      input.select();
    },
    isOpen: () => dialog.classList.contains("visible"),
    isBusy: () => busy,
  };
}
