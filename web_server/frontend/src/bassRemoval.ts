// Remove bass from the selected bars (Roadmap-web 20.4), view only: the
// notes go from their beats on alphaTab's loaded model (a beat left without
// notes is a rest), so the drawing, the sound, the instrument panel and the
// overlays follow; the file never changes. Like the transposition and the
// chord picks, each tab keeps its removals and they are put on the model
// again at each load: removals first (on the notes as written), then the
// chord picks (19.2, 20.3) on top.
//
// Four modes, on the selection's track (all its staves):
// - lowest: the lowest note of each chord, a chord being 2+ notes struck at
//   one onset (all voices); single notes stay;
// - slash: a chord's bass when it isn't its root (Dm/A → Dm), the chord
//   named as the chord overlay names it; root-position chords stay;
// - lowString / lowStrings: every note on the lowest string, or the two
//   lowest, whatever the instrument (held and grace notes too);
// - leftHand: the lower staff of a grand staff, else every note below
//   middle C.
// A struck note removed takes the notes tied on from it along, past the
// selection too: they are the same sound.

import * as alphaTab from "@coderline/alphatab";

import { identifyChord } from "./chords";
import { setNotes } from "./chordRewrite";

type Beat = alphaTab.model.Beat;
type Note = alphaTab.model.Note;
type Score = alphaTab.model.Score;

export type BassMode = "lowest" | "slash" | "lowString" | "lowStrings" | "leftHand";

export const BASS_MODES: readonly BassMode[] = ["lowest", "slash", "lowString", "lowStrings", "leftHand"];

/** One removal: a mode on bars `firstBar`–`lastBar` (0-based) of a track. */
export interface BassRemoval {
  track: number;
  firstBar: number;
  lastBar: number;
  mode: BassMode;
}

/** Below this the left hand plays, on a piano drawn on one staff (C4). */
export const MIDDLE_C = 60;

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null;
const isIndex = (value: unknown): value is number => typeof value === "number" && Number.isInteger(value) && value >= 0;

/** A tab's saved removals; anything unreadable dropped. */
export function readBassRemovals(raw: unknown): BassRemoval[] {
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((item): BassRemoval[] => {
    if (!isRecord(item)) return [];
    const { track, firstBar, lastBar, mode } = item;
    if (!isIndex(track) || !isIndex(firstBar) || !isIndex(lastBar) || lastBar < firstBar) return [];
    if (typeof mode !== "string" || !BASS_MODES.includes(mode as BassMode)) return [];
    return [{ track, firstBar, lastBar, mode: mode as BassMode }];
  });
}

export function sameRemoval(left: BassRemoval, right: BassRemoval): boolean {
  return left.track === right.track && left.firstBar === right.firstBar && left.lastBar === right.lastBar && left.mode === right.mode;
}

/** The modes already used on exactly these bars of this track. */
export function modesDone(removals: readonly BassRemoval[], track: number, firstBar: number, lastBar: number): BassMode[] {
  return removals
    .filter((removal) => removal.track === track && removal.firstBar === firstBar && removal.lastBar === lastBar)
    .map((removal) => removal.mode);
}

// ── Which notes (pure) ──────────────────────────────────────────────────────

/** A note of the selection, as the choice needs it. */
export interface BassNote {
  /** Sounding MIDI pitch. */
  pitch: number;
  /** 1 = the lowest string; `null` off tab. */
  string: number | null;
  /** Ticks, the same clock for every staff and voice. */
  onset: number;
  /** The track's staff (0 = the top one). */
  staff: number;
  /** Struck here: not held on by a tie, not dead. */
  struck: boolean;
  grace: boolean;
}

function pitchClass(pitch: number): number {
  return ((pitch % 12) + 12) % 12;
}

/** The chords: 2+ notes struck together (grace notes aside), by onset. */
function chordsOf(notes: readonly BassNote[]): number[][] {
  const groups = new Map<number, number[]>();
  notes.forEach((note, index) => {
    if (!note.struck || note.grace) return;
    groups.set(note.onset, [...(groups.get(note.onset) ?? []), index]);
  });
  return [...groups.values()].filter((group) => group.length >= 2);
}

/** The lowest note of `group` (the first of equals). */
function lowestOf(notes: readonly BassNote[], group: number[]): number {
  return group.reduce((lowest, index) => (notes[index].pitch < notes[lowest].pitch ? index : lowest));
}

/** A slash chord's bass notes: those of the bass's pitch class below the
 * lowest root, when the chord left is the same chord in root position. */
function slashBass(notes: readonly BassNote[], group: number[]): number[] {
  const pitches = group.map((index) => notes[index].pitch);
  const chord = identifyChord(pitches, false, true, true);
  if (!chord || chord.bass === null) return [];
  const lowestRoot = Math.min(...pitches.filter((pitch) => pitchClass(pitch) === chord.root));
  const bass = group.filter((index) => pitchClass(notes[index].pitch) === chord.bass && notes[index].pitch < lowestRoot);
  const left = group.filter((index) => !bass.includes(index)).map((index) => notes[index].pitch);
  if (left.length < 2) return [];
  const after = identifyChord(left, false, true, true);
  return after && after.root === chord.root && after.suffix === chord.suffix && after.bass === null ? bass : [];
}

/** The indexes of `notes` that `mode` removes. `staves`: how many staves
 * the track has (2+: a grand staff). */
export function bassToRemove(notes: readonly BassNote[], mode: BassMode, staves: number): Set<number> {
  switch (mode) {
    case "lowest":
      return new Set(chordsOf(notes).map((group) => lowestOf(notes, group)));
    case "slash":
      return new Set(chordsOf(notes).flatMap((group) => slashBass(notes, group)));
    case "lowString":
    case "lowStrings": {
      const top = mode === "lowString" ? 1 : 2;
      return new Set(notes.flatMap((note, index) => (note.string !== null && note.string <= top ? [index] : [])));
    }
    case "leftHand":
      return new Set(
        notes.flatMap((note, index) => ((staves >= 2 ? note.staff >= 1 : note.pitch < MIDDLE_C) ? [index] : [])),
      );
  }
}

// ── On the model ────────────────────────────────────────────────────────────

/** What a removal may change on a note it keeps (links to a removed one). */
interface LinkFields {
  tieDestination: Note | null;
  hammerPullDestination: Note | null;
  isHammerPullOrigin: boolean;
  hammerPullOrigin: Note | null;
  slurDestination: Note | null;
  isSlurDestination: boolean;
  slurOrigin: Note | null;
  slideTarget: Note | null;
  slideOrigin: Note | null;
  tieOrigin: Note | null;
  isTieDestination: boolean;
}

function linksOf(note: Note): LinkFields {
  return {
    tieDestination: note.tieDestination,
    hammerPullDestination: note.hammerPullDestination,
    isHammerPullOrigin: note.isHammerPullOrigin,
    hammerPullOrigin: note.hammerPullOrigin,
    slurDestination: note.slurDestination,
    isSlurDestination: note.isSlurDestination,
    slurOrigin: note.slurOrigin,
    slideTarget: note.slideTarget,
    slideOrigin: note.slideOrigin,
    tieOrigin: note.tieOrigin,
    isTieDestination: note.isTieDestination,
  };
}

function putLinks(note: Note, fields: LinkFields): void {
  Object.assign(note, fields);
}

/** What a beat left without notes stops showing: its playing marks. */
interface BeatMarks {
  slap: boolean;
  pop: boolean;
  tap: boolean;
  vibrato: alphaTab.model.VibratoType;
  pickStroke: alphaTab.model.PickStroke;
  brushType: alphaTab.model.BrushType;
}

function marksOf(beat: Beat): BeatMarks {
  return { slap: beat.slap, pop: beat.pop, tap: beat.tap, vibrato: beat.vibrato, pickStroke: beat.pickStroke, brushType: beat.brushType };
}

/** A rest has no stroke, slap or vibrato to draw. */
function clearMarks(beat: Beat): void {
  beat.slap = false;
  beat.pop = false;
  beat.tap = false;
  beat.vibrato = alphaTab.model.VibratoType.None;
  beat.pickStroke = alphaTab.model.PickStroke.None;
  beat.brushType = alphaTab.model.BrushType.None;
}

/** The notes of `track`'s bars `firstBar`–`lastBar`, with their beats. */
function selectionNotes(score: Score, removal: BassRemoval): { notes: BassNote[]; objects: Note[]; staves: number } {
  const track = score.tracks[removal.track];
  const notes: BassNote[] = [];
  const objects: Note[] = [];
  if (!track) return { notes, objects, staves: 0 };
  track.staves.forEach((staff, staffIndex) => {
    if (staff.isPercussion) return;
    const tab = staff.tuning.length > 0;
    for (const bar of staff.bars.slice(removal.firstBar, removal.lastBar + 1)) {
      for (const voice of bar.voices) {
        for (const beat of voice.beats) {
          for (const note of beat.notes) {
            notes.push({
              pitch: note.realValue,
              string: tab && note.isStringed ? note.string : null,
              onset: bar.masterBar.start + beat.playbackStart,
              staff: staffIndex,
              struck: !note.isDead && !note.isTieDestination,
              grace: beat.graceType !== alphaTab.model.GraceType.None,
            });
            objects.push(note);
          }
        }
      }
    }
  });
  return { notes, objects, staves: track.staves.filter((staff) => !staff.isPercussion).length };
}

/** The removals of one loaded score, undone exactly by `restoreAll`. */
export class BassRemover {
  /** Each beat changed: its notes as they were. */
  private readonly beats = new Map<Beat, Note[]>();
  /** Each kept note whose links changed: its links as they were. */
  private readonly links = new Map<Note, LinkFields>();
  /** Each beat left without notes: its marks as they were. */
  private readonly marks = new Map<Beat, BeatMarks>();

  /** `beat`'s notes before any removal; `undefined` when none changed it. */
  original(beat: Beat): Note[] | undefined {
    return this.beats.get(beat);
  }

  /** The beats some removal changed. */
  get changedBeats(): Beat[] {
    return [...this.beats.keys()];
  }

  /** Take `removal`'s notes off the model; how many went. */
  apply(score: Score, removal: BassRemoval): number {
    const { notes, objects, staves } = selectionNotes(score, removal);
    const chosen = [...bassToRemove(notes, removal.mode, staves)].map((index) => objects[index]);
    // A note held on from a removed one is the same sound: it goes too.
    const removed = new Set<Note>();
    for (const note of chosen) {
      for (let held: Note | null = note; held && !removed.has(held); held = held.tieDestination) removed.add(held);
    }
    for (const note of removed) this.unlink(note, removed);
    const byBeat = new Map<Beat, Note[]>();
    for (const note of removed) byBeat.set(note.beat, [...(byBeat.get(note.beat) ?? []), note]);
    for (const [beat, gone] of byBeat) {
      if (!this.beats.has(beat)) this.beats.set(beat, [...beat.notes]);
      setNotes(beat, beat.notes.filter((note) => !gone.includes(note)));
      if (beat.notes.length === 0 && !this.marks.has(beat)) {
        this.marks.set(beat, marksOf(beat));
        clearMarks(beat);
      }
    }
    return removed.size;
  }

  /** The kept notes linked to `note` let go of it. */
  private unlink(note: Note, removed: Set<Note>): void {
    const edit = (other: Note | null, change: (kept: Note) => void) => {
      if (!other || removed.has(other)) return;
      if (!this.links.has(other)) this.links.set(other, linksOf(other));
      change(other);
    };
    edit(note.tieOrigin, (kept) => { kept.tieDestination = null; });
    edit(note.hammerPullOrigin, (kept) => {
      kept.hammerPullDestination = null;
      kept.isHammerPullOrigin = false;
    });
    edit(note.hammerPullDestination, (kept) => { kept.hammerPullOrigin = null; });
    edit(note.slurOrigin, (kept) => { kept.slurDestination = null; });
    edit(note.slurDestination, (kept) => {
      kept.slurOrigin = null;
      kept.isSlurDestination = false;
    });
    edit(note.slideOrigin, (kept) => { kept.slideTarget = null; });
    edit(note.slideTarget, (kept) => { kept.slideOrigin = null; });
  }

  /** Every removed note back, its links too. */
  restoreAll(): void {
    for (const [note, fields] of this.links) putLinks(note, fields);
    for (const [beat, notes] of this.beats) setNotes(beat, notes);
    for (const [beat, marks] of this.marks) Object.assign(beat, marks);
    this.marks.clear();
    this.links.clear();
    this.beats.clear();
  }
}
