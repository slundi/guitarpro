// Tracks removed from the score file itself (Roadmap-web 22.2): the
// server's outcome, and what the confirmation says beside the shared file
// edit lines (fileEdit.ts). Pure.

/** What a removal makes (the check's and the save's outcome). */
export interface Removed {
  /** The file's track indexes removed, in the file's order. */
  tracks: number[];
  removed_names: string[];
  /** The names of the tracks left. */
  names: string[];
  /** The file's GP3–5 lyrics were on a removed track: they go too. */
  lyrics_dropped: boolean;
  /** GP3–5 tempo changes on removed tracks' beats moved onto kept tracks. */
  tempos_moved: number;
  tempo_tracks: string[];
  /** Those no kept track had a beat for. */
  tempos_lost: number;
}

/** Whether `ticked` of `count` tracks may be removed: some, never all. */
export function canRemove(ticked: number, count: number): boolean {
  return ticked > 0 && ticked < count;
}

/** What else a removal does, in the order shown. */
export type RemoveNote =
  | { kind: "lyrics" }
  | { kind: "tempos"; count: number; tracks: string }
  | { kind: "temposLost"; count: number };

export function removeNotes(removed: Removed): RemoveNote[] {
  const notes: RemoveNote[] = [];
  if (removed.lyrics_dropped) notes.push({ kind: "lyrics" });
  if (removed.tempos_moved > 0) {
    notes.push({ kind: "tempos", count: removed.tempos_moved, tracks: removed.tempo_tracks.map((name) => `“${name}”`).join(", ") });
  }
  if (removed.tempos_lost > 0) notes.push({ kind: "temposLost", count: removed.tempos_lost });
  return notes;
}

/** "“Solo”, “Drums”". */
export function quotedNames(names: readonly string[], unnamed: (position: number) => string): string {
  return names.map((name, position) => `“${name.trim() || unnamed(position)}”`).join(", ");
}
