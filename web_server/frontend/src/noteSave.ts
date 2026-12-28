// The note edits written into the score file: the server's check, the shared
// confirmation (fileEditDialog.ts), the save. Rules in noteEdit.ts.

import type { Op } from "./editOps";
import { type EditCheck, acceptedOf } from "./fileEdit";
import { confirmFileEdit } from "./fileEditDialog";
import { t } from "./i18n";
import { type NotesEdited, type NotesRequest, type NotesSaved, noteLines } from "./noteEdit";

export interface NoteSaveDeps {
  toast(kind: "error", title: string, detail?: string): void;
  parseError(res: Response): Promise<{ error: string; detail: string }>;
}

/** Check, confirm and write `ops` into the file of session `id`; `null` when
 * it wasn't saved (refused, cancelled or failed). */
export async function saveNoteEdits(deps: NoteSaveDeps, id: string, ops: Op[]): Promise<NotesSaved | null> {
  const post = (path: string, body: NotesRequest): Promise<Response> =>
    fetch(`/api/score/${id}${path}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
  const failed = async (res: Response): Promise<null> => {
    const err = await deps.parseError(res);
    deps.toast("error", t("noteEdit.failed"), res.status === 409 ? t("merge.conflict") : err.detail || err.error);
    return null;
  };
  try {
    // A trial run first: what the save writes, what else changes.
    const checked = await post("/notes/check", { ops });
    if (!checked.ok) return await failed(checked);
    const check = await checked.json() as EditCheck<NotesEdited>;
    const details = noteLines(check.tracks, (track) => t("setups.track", { number: track + 1 }))
      .map((line) => t("noteEdit.trackLine", line));
    if (check.written_out) details.push(t("noteEdit.writtenOut"));
    const title = t("noteEdit.confirm", { count: ops.length });
    if (!await confirmFileEdit({ title, details, check })) return null;
    const res = await post("/notes", { ops, accept: acceptedOf(check) });
    if (!res.ok) return await failed(res);
    return await res.json() as NotesSaved;
  } catch (e) {
    deps.toast("error", t("noteEdit.failed"), e instanceof Error ? e.message : String(e));
    return null;
  }
}
