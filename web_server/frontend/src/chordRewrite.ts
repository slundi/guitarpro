// The view-only rewrite of a chord's beats on alphaTab's loaded model
// (Roadmap-web 19.2): an alternative picked in the chord popover puts other
// strings and frets on those beats; the file never changes. Like the
// transposition, it is redone on each load from the tab's picks.
//
// alphaTab finishes its model once, when it loads (`Beat.finish` and
// `Note.finish` link ties, slides, let-ring…); running them again would
// apply some of that twice. So a rewrite edits what a beat's drawing and
// sound read — its notes' strings and frets, its string and pitch lookups,
// its lowest and highest notes — and the ties held on from its notes. Every
// note and beat it touches is kept as it was, and put back exactly by
// `restore`.

import * as alphaTab from "@coderline/alphatab";

import type { AlternativeNote, BeatAddress, TabNote } from "./chordAlternatives";

type Beat = alphaTab.model.Beat;
type Note = alphaTab.model.Note;
type Score = alphaTab.model.Score;

/** What a rewrite may change on a note. */
interface NoteFields {
  string: number;
  fret: number;
  tieOrigin: Note | null;
  tieDestination: Note | null;
  isTieDestination: boolean;
}

interface BeatOriginal {
  notes: Note[];
  fields: Map<Note, NoteFields>;
}

/** A note struck on a string: not dead, not held from a tie. */
export function isStruck(note: Note): boolean {
  return note.isStringed && !note.isDead && !note.isTieDestination;
}

export function beatAddress(beat: Beat): BeatAddress {
  const bar = beat.voice.bar;
  return { track: bar.staff.track.index, staff: bar.staff.index, bar: bar.index, voice: beat.voice.index, beat: beat.index };
}

export function beatAt(score: Score, at: BeatAddress): Beat | null {
  return score.tracks[at.track]?.staves[at.staff]?.bars[at.bar]?.voices[at.voice]?.beats[at.beat] ?? null;
}

function fieldsOf(note: Note): NoteFields {
  return {
    string: note.string,
    fret: note.fret,
    tieOrigin: note.tieOrigin,
    tieDestination: note.tieDestination,
    isTieDestination: note.isTieDestination,
  };
}

/** `notes` as the beat's, its lookups and extremes made again. */
export function setNotes(beat: Beat, notes: Note[]): void {
  beat.notes.splice(0, beat.notes.length, ...notes);
  beat.noteStringLookup.clear();
  beat.noteValueLookup.clear();
  beat.minNote = null;
  beat.maxNote = null;
  beat.minStringNote = null;
  beat.maxStringNote = null;
  notes.forEach((note, index) => {
    note.beat = beat;
    note.index = index;
    if (note.string >= 0) beat.noteStringLookup.set(note.string, note);
    beat.noteValueLookup.set(note.realValue, note);
    if (!note.isVisible) return;
    if (!beat.minNote || note.realValue < beat.minNote.realValue) beat.minNote = note;
    if (!beat.maxNote || note.realValue > beat.maxNote.realValue) beat.maxNote = note;
    if (!beat.minStringNote || note.string < beat.minStringNote.string) beat.minStringNote = note;
    if (!beat.maxStringNote || note.string > beat.maxStringNote.string) beat.maxStringNote = note;
  });
}

/** A new note for a beat, dynamics and accent as `like` has them. */
function noteLike(like: Note | undefined): Note {
  const note = new alphaTab.model.Note();
  if (like) {
    note.dynamics = like.dynamics;
    note.accentuated = like.accentuated;
  }
  return note;
}

/** The rewrites of one loaded score. */
export class ChordRewriter {
  /** Every beat changed, as it was. */
  private readonly saved = new Map<Beat, BeatOriginal>();
  /** A rewritten beat → the beats its ties changed. */
  private readonly chains = new Map<Beat, Beat[]>();
  /** The finger of each rewritten note (the alternative's fingering). */
  private readonly fingers = new Map<Note, number>();

  /** The finger an alternative gives `note`; `undefined` when it wasn't
   * rewritten. */
  fingerOf(note: Note): number | undefined {
    return this.fingers.get(note);
  }

  /** Whether `beat` is played otherwise than written (rewritten itself or
   * held on from one). */
  isChanged(beat: Beat): boolean {
    return this.saved.has(beat);
  }

  get changed(): boolean {
    return this.saved.size > 0;
  }

  /** The struck notes of `beat` as the file has them. */
  written(beat: Beat): TabNote[] {
    const original = this.saved.get(beat);
    const notes = original ? original.notes : beat.notes;
    return notes.flatMap((note) => {
      const fields = original?.fields.get(note) ?? fieldsOf(note);
      const struck = note.isStringed && !note.isDead && !fields.isTieDestination;
      return struck ? [{ string: fields.string, fret: fields.fret }] : [];
    });
  }

  /** The notes `written(beat)` lists, in its order: alphaTab's own, for
   * what links them (hammer-ons, slides). */
  writtenNotes(beat: Beat): Note[] {
    const original = this.saved.get(beat);
    const notes = original ? original.notes : beat.notes;
    return notes.filter((note) => {
      const fields = original?.fields.get(note) ?? fieldsOf(note);
      return note.isStringed && !note.isDead && !fields.isTieDestination;
    });
  }

  private save(beat: Beat): void {
    if (this.saved.has(beat)) return;
    this.saved.set(beat, { notes: [...beat.notes], fields: new Map(beat.notes.map((note) => [note, fieldsOf(note)])) });
  }

  private putBack(beat: Beat): void {
    const original = this.saved.get(beat);
    if (!original) return;
    for (const note of beat.notes) this.fingers.delete(note);
    for (const [note, fields] of original.fields) {
      note.string = fields.string;
      note.fret = fields.fret;
      note.tieOrigin = fields.tieOrigin;
      note.tieDestination = fields.tieDestination;
      note.isTieDestination = fields.isTieDestination;
      this.fingers.delete(note);
    }
    setNotes(beat, original.notes);
    this.saved.delete(beat);
  }

  /** `beat` as written again, with the beats its ties changed. */
  restore(beat: Beat): void {
    for (const held of this.chains.get(beat) ?? []) this.putBack(held);
    this.chains.delete(beat);
    this.putBack(beat);
  }

  restoreAll(): void {
    for (const beat of [...this.chains.keys()]) this.restore(beat);
    for (const beat of [...this.saved.keys()]) this.putBack(beat);
  }

  /** Play the struck notes of `beat` as `targets` (in their order; more or
   * fewer for another voicing). A note held on by a tie follows it; when
   * the whole chord is held into one beat, that beat holds the new notes. */
  rewrite(beat: Beat, targets: AlternativeNote[]): void {
    this.restore(beat);
    this.save(beat);
    const chain: Beat[] = [];
    this.place(beat, targets, chain, null);
    this.chains.set(beat, chain);
  }

  /** Put `targets` on `beat` in place of its struck notes — or, for a beat
   * the chord is held into, in place of `held.notes` (tied from the notes
   * `held.origins` replaced). */
  private place(beat: Beat, targets: AlternativeNote[], chain: Beat[], held: { notes: Note[]; origins: Note[] } | null): void {
    const replaced = held ? held.notes : beat.notes.filter(isStruck);
    const strings = new Set(targets.map((target) => target.string));
    // A dead note or another held note on a string now played gives way.
    const kept = beat.notes.filter((note) => !replaced.includes(note) && !strings.has(note.string));
    const placed = targets.map((target, index) => {
      const note = replaced[index] ?? noteLike(replaced[0]);
      note.string = target.string;
      note.fret = target.fret;
      this.fingers.set(note, target.finger);
      return note;
    });
    if (held) {
      placed.forEach((note, index) => {
        const origin = held.origins[index];
        note.tieOrigin = origin;
        note.isTieDestination = true;
        origin.tieDestination = note;
      });
    }
    setNotes(beat, [...placed, ...kept]);

    // Where the replaced notes were held on to.
    const holds = replaced.map((note) => note.tieDestination);
    const next = holds[0]?.beat ?? null;
    if (next && holds.every((hold) => hold?.beat === next)) {
      this.save(next);
      chain.push(next);
      // The held beat links the notes placed here again.
      for (const note of placed) note.tieDestination = null;
      this.place(next, targets, chain, { notes: holds as Note[], origins: placed });
      return;
    }
    // Some held, some not: each held note follows its own (dropped: the
    // hold goes too; added: nothing held).
    replaced.forEach((note, index) => {
      let hold = note.tieDestination;
      const target = index < targets.length ? note : null;
      while (hold) {
        const holder = hold.beat;
        this.save(holder);
        if (!chain.includes(holder)) chain.push(holder);
        const after: Note | null = hold.tieDestination;
        if (target) {
          hold.string = target.string;
          hold.fret = target.fret;
          setNotes(holder, [...holder.notes]);
        } else {
          setNotes(holder, holder.notes.filter((other) => other !== hold));
        }
        hold = after;
      }
      if (!target) note.tieDestination = null;
    });
  }
}
