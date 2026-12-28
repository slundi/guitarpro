// The chords our renderer draws: the file's (read by itself), or, when the
// page shows others (Overlays › Chords, hand edits not saved yet), those on
// alphaTab's model.

import type * as alphaTab from "@coderline/alphatab";

/** A chord over a beat, as `RenderSettings.setChordMarks` reads it. */
export interface ChordMark {
  track: number;
  bar: number;
  /** Where its beat starts in the bar, in ticks (960 a quarter). */
  onset: number;
  name: string;
  /** The diagram's frets from the highest string, −1 not played. */
  frets?: number[];
  first_fret?: number;
}

export interface ShownChords {
  mode: "names" | "diagrams";
  /** In place of the file's chords; null: the file's. */
  marks: ChordMark[] | null;
}

/** Every chord on the model's beats, with the diagram alphaTab draws in the
 * score for it. */
export function modelChords(score: alphaTab.model.Score): ChordMark[] {
  const inScore = score.stylesheet.globalDisplayChordDiagramsInScore;
  return score.tracks.flatMap((track) =>
    track.staves.flatMap((staff) =>
      staff.bars.flatMap((bar) =>
        bar.voices.flatMap((voice) =>
          voice.beats.flatMap((beat): ChordMark[] => {
            const chord = beat.chordId ? staff.chords?.get(beat.chordId) : undefined;
            if (!chord) return [];
            const mark: ChordMark = { track: track.index, bar: bar.index, onset: beat.playbackStart, name: chord.name };
            if (inScore && chord.showDiagram && chord.strings.length > 0) {
              mark.frets = [...chord.strings];
              mark.first_fret = chord.firstFret;
            }
            return [mark];
          }),
        ),
      ),
    ),
  );
}

/** What to draw: the model's chords when `changed`, else the file's, with
 * diagrams when alphaTab has them in the score. */
export function shownChords(score: alphaTab.model.Score, changed: boolean): ShownChords {
  if (!changed) {
    return { mode: score.stylesheet.globalDisplayChordDiagramsInScore ? "diagrams" : "names", marks: null };
  }
  const marks = modelChords(score);
  return { mode: marks.some((mark) => mark.frets) ? "diagrams" : "names", marks };
}
