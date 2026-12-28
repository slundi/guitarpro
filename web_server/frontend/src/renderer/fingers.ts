// The fingers our renderer colors: those of the notes the "Colored"
// fingering marked on alphaTab's model.

import type * as alphaTab from "@coderline/alphatab";

/** A note's finger, as `RenderSettings.setFingering` reads it. */
export interface FingerMark {
  track: number;
  bar: number;
  /** Where its beat starts in the bar, in ticks (960 a quarter). */
  onset: number;
  /** 1 = the lowest string. */
  string: number;
  fret: number;
  /** 1 index … 4 pinky. */
  finger: number;
}

export interface ShownFingering {
  /** Four `#rrggbb`, index to pinky, separated by commas. */
  colors: string;
  marks: FingerMark[];
}

/** `notes` with the left-hand finger each was given. */
export function fingerMarks(notes: Iterable<alphaTab.model.Note>): FingerMark[] {
  return Array.from(notes, (note) => {
    const bar = note.beat.voice.bar;
    return {
      track: bar.staff.track.index,
      bar: bar.index,
      onset: note.beat.displayStart,
      string: note.string,
      fret: note.fret,
      finger: note.leftHandFinger,
    };
  });
}
