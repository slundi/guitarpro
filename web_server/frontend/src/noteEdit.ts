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
}

export type NotesSaved = NotesEdited & EditSavedBase;

/** One track's part of the confirmation: its name and bars ("1–3, 7"). */
export function noteLines(tracks: readonly TrackNotes[], unnamed: (track: number) => string): { name: string; bars: string }[] {
  return tracks.map((track) => ({ name: track.name || unnamed(track.track), bars: barRangesText(track.bars) }));
}
