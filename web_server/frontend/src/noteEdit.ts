// Saving the note editor's edits into the file (docs/Roadmap-editor.md,
// phase 3): what `/api/score/{id}/notes` takes and tells. Pure rules here.

import type { Op } from "./editOps";
import { type Accepted, type BarRange, type EditSavedBase, barRangesText } from "./fileEdit";

export interface NotesRequest {
  ops: Op[];
  accept?: Accepted;
}

/** The bars a save writes in one track. */
export interface TrackNotes {
  track: number;
  name: string;
  bars: BarRange[];
}

export interface NotesEdited {
  tracks: TrackNotes[];
  /** Bar repeat signs became the bars they repeat: the format has none. */
  written_out: boolean;
}

export type NotesSaved = NotesEdited & EditSavedBase;

/** The voices a bar of the file at `path` can hold. */
export function maxVoices(path: string): number {
  const extension = /\.(\w+)$/.exec(path)?.[1].toLowerCase();
  if (extension === "gp3" || extension === "gp4") return 1;
  return extension === "gp5" ? 2 : 4;
}

/** One track's part of the confirmation: its name and bars ("1–3, 7"). */
export function noteLines(tracks: readonly TrackNotes[], unnamed: (track: number) => string): { name: string; bars: string }[] {
  return tracks.map((track) => ({ name: track.name || unnamed(track.track), bars: barRangesText(track.bars) }));
}
