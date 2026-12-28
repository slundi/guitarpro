// The note editor's operations (docs/Roadmap-editor.md, phase 2), applied to
// alphaTab's model and kept in order with their undo.
//
// An operation is plain data addressed by position: a tab's score loaded again
// gets the list replayed, and saving sends it to the server, which does the
// same to the file's song (`guitarpro::edit::notes`; `test/note_edits.json`
// holds cases both run).
//
// alphaTab links notes to each other (ties, slides, hammer-ons) and rebuilds
// those links in `finish()`, forgetting what no longer has a partner. An undo
// puts back exactly what an operation changed, links included.

import * as alphaTab from "@coderline/alphatab";

type Score = alphaTab.model.Score;
type Staff = alphaTab.model.Staff;
type Voice = alphaTab.model.Voice;
type Beat = alphaTab.model.Beat;
type Note = alphaTab.model.Note;

export interface BeatRef {
  track: number;
  staff: number;
  bar: number;
  voice: number;
  beat: number;
}

/** A note value by its number: 1 whole, 2 half … 7 sixty-fourth. */
export type DurationIndex = number;

export type Op =
  /** A fret on a string: a new note, or the one there changed. A bar's empty
   * beat takes `duration`. */
  | { kind: "fret"; at: BeatRef; string: number; fret: number; duration: DurationIndex }
  | { kind: "removeNote"; at: BeatRef; string: number }
  /** The note on `string` played on string `to`, which has none, at `fret`:
   * the same pitch elsewhere, or another one. */
  | { kind: "moveNote"; at: BeatRef; string: number; to: number; fret: number }
  /** The beat becomes a rest; an empty one, a rest of `duration`. */
  | { kind: "rest"; at: BeatRef; duration: DurationIndex }
  | { kind: "duration"; at: BeatRef; duration: DurationIndex; dots: number }
  /** Tie the string's note to the one before it, or untie it. With no note on
   * the string, tying makes it (`duration`: for a bar's empty beat). */
  | { kind: "tie"; at: BeatRef; string: number; on: boolean; duration: DurationIndex }
  /** A rest before beat `at.beat` (the beat count: after the last). */
  | { kind: "insertBeat"; at: BeatRef; duration: DurationIndex; dots: number }
  | { kind: "removeBeat"; at: BeatRef };

/** `duration` as alphaTab has it: the denominator. */
export function durationOf(index: DurationIndex): alphaTab.model.Duration {
  return (1 << (Math.max(1, Math.min(7, index)) - 1)) as alphaTab.model.Duration;
}

/** The number of a beat's duration (longer than a whole counts as one). */
export function durationIndex(duration: alphaTab.model.Duration): DurationIndex {
  return duration < 1 ? 1 : Math.min(7, Math.round(Math.log2(duration)) + 1);
}

function voiceAt(score: Score, at: BeatRef): Voice | null {
  return score.tracks[at.track]?.staves[at.staff]?.bars[at.bar]?.voices[at.voice] ?? null;
}

export function beatAt(score: Score, at: BeatRef): Beat | null {
  return voiceAt(score, at)?.beats[at.beat] ?? null;
}

export function noteOn(beat: Beat, string: number): Note | null {
  return beat.notes.find((note) => note.string === string) ?? null;
}

// ── What an operation changes, to put back ──────────────────────────────────

const VOICE_FIELDS = ["beats"] as const;
const BEAT_FIELDS = [
  "notes", "automations", "duration", "dots", "isEmpty", "overrideDisplayDuration",
  "slap", "pop", "tap", "vibrato", "pickStroke", "brushType", "deadSlapped",
] as const;
const NOTE_FIELDS = [
  "string", "fret", "octave", "tone", "bendType", "slideOutType", "slideTarget", "slideOrigin",
  "isTieDestination", "tieOrigin", "tieDestination",
  "isHammerPullOrigin", "hammerPullOrigin", "hammerPullDestination",
  "slurOrigin", "slurDestination", "isSlurDestination",
] as const;

type Fields = Record<string, unknown>;
type Change = [target: object, before: Fields];

const copy = (value: unknown): unknown => (Array.isArray(value) ? [...value] : value);
const same = (first: unknown, second: unknown): boolean =>
  Array.isArray(first) && Array.isArray(second)
    ? first.length === second.length && first.every((item, position) => item === second[position])
    : Object.is(first, second);

/** The authored fields of a staff's voices, beats and notes. */
function snapshot(staff: Staff): Change[] {
  const taken: Change[] = [];
  const take = (target: object, names: readonly string[]) => {
    taken.push([target, Object.fromEntries(names.map((name) => [name, copy((target as Fields)[name])]))]);
  };
  for (const bar of staff.bars) {
    for (const voice of bar.voices) {
      take(voice, VOICE_FIELDS);
      for (const beat of voice.beats) {
        take(beat, BEAT_FIELDS);
        for (const note of beat.notes) take(note, NOTE_FIELDS);
      }
    }
  }
  return taken;
}

/** Of a snapshot, what is now different. */
function changesSince(taken: Change[]): Change[] {
  return taken.flatMap(([target, before]): Change[] => {
    const changed = Object.entries(before).filter(([name, value]) => !same(value, (target as Fields)[name]));
    return changed.length > 0 ? [[target, Object.fromEntries(changed)]] : [];
  });
}

/** A beat's notes changed: their places and the string lookup follow. */
function reindex(beat: Beat): void {
  beat.noteStringLookup.clear();
  beat.notes.forEach((note, index) => {
    note.beat = beat;
    note.index = index;
    if (note.string >= 0) beat.noteStringLookup.set(note.string, note);
  });
}

/** Have alphaTab work its links, groups and timing out again. */
function finish(score: Score, staff: Staff, settings: alphaTab.Settings): void {
  for (const bar of staff.bars) {
    for (const voice of bar.voices) {
      for (const beat of voice.beats) {
        reindex(beat);
        // Derived, and only ever added to by `finish()`.
        Object.assign(beat, {
          nextBeat: null, previousBeat: null, tupletGroup: null,
          effectSlurOrigin: null, effectSlurDestination: null, isEffectSlurOrigin: false,
        });
        beat.noteValueLookup.clear();
        for (const note of beat.notes) {
          Object.assign(note, {
            effectSlurOrigin: null, effectSlurDestination: null, effectSlur: null,
            effectSlurSegment: null, hasEffectSlur: false, isEffectSlurOrigin: false,
          });
        }
      }
    }
  }
  score.finish(settings);
}

// ── The changes ─────────────────────────────────────────────────────────────

/** The notes linked to `note`, which is going away, let go of it. */
function unlink(note: Note): void {
  if (note.tieOrigin) note.tieOrigin.tieDestination = null;
  if (note.tieDestination) Object.assign(note.tieDestination, { tieOrigin: null, isTieDestination: false });
  if (note.hammerPullOrigin) Object.assign(note.hammerPullOrigin, { hammerPullDestination: null, isHammerPullOrigin: false });
  if (note.hammerPullDestination) note.hammerPullDestination.hammerPullOrigin = null;
  if (note.slurOrigin) note.slurOrigin.slurDestination = null;
  if (note.slurDestination) Object.assign(note.slurDestination, { slurOrigin: null, isSlurDestination: false });
  if (note.slideOrigin) note.slideOrigin.slideTarget = null;
  if (note.slideTarget) note.slideTarget.slideOrigin = null;
}

/** A rest has no stroke, slap or vibrato to draw. */
function clearMarks(beat: Beat): void {
  Object.assign(beat, {
    slap: false, pop: false, tap: false, deadSlapped: false,
    vibrato: alphaTab.model.VibratoType.None,
    pickStroke: alphaTab.model.PickStroke.None,
    brushType: alphaTab.model.BrushType.None,
  });
}

function removeNotes(beat: Beat, gone: readonly Note[]): void {
  gone.forEach(unlink);
  beat.notes = beat.notes.filter((note) => !gone.includes(note));
  if (beat.notes.length === 0) clearMarks(beat);
}

/** An empty beat (a bar with nothing in it) becomes a real one. */
function fill(beat: Beat, duration: DurationIndex): void {
  if (!beat.isEmpty) return;
  beat.isEmpty = false;
  beat.duration = durationOf(duration);
  beat.dots = 0;
  beat.overrideDisplayDuration = undefined;
}

function newRest(voice: Voice, like: Beat | undefined, duration: DurationIndex, dots: number): Beat {
  const beat = new alphaTab.model.Beat();
  beat.voice = voice;
  beat.duration = durationOf(duration);
  beat.dots = dots;
  if (like) beat.dynamics = like.dynamics;
  return beat;
}

function removeBeat(voice: Voice, index: number): void {
  const beat = voice.beats[index];
  removeNotes(beat, [...beat.notes]);
  // A voice keeps a beat: its last one is left empty.
  if (voice.beats.length === 1) {
    Object.assign(beat, { isEmpty: true, duration: alphaTab.model.Duration.Quarter, dots: 0, overrideDisplayDuration: undefined });
    clearMarks(beat);
    return;
  }
  const heir = voice.beats[index + 1] ?? voice.beats[index - 1];
  // Instrument and tempo changes stay where they were.
  if (beat.automations.length > 0) heir.automations = [...beat.automations, ...heir.automations];
  voice.beats = voice.beats.filter((other) => other !== beat);
}

function change(voice: Voice, op: Op): void {
  const beat = voice.beats[op.at.beat];
  if (op.kind === "insertBeat") {
    const rest = newRest(voice, beat ?? voice.beats[voice.beats.length - 1], op.duration, op.dots);
    voice.beats = [...voice.beats.slice(0, op.at.beat), rest, ...voice.beats.slice(op.at.beat)];
    return;
  }
  if (!beat) return;
  switch (op.kind) {
    case "fret": {
      fill(beat, op.duration);
      let note = noteOn(beat, op.string);
      if (note && note.fret === op.fret) return;
      if (!note) {
        note = new alphaTab.model.Note();
        note.string = op.string;
        note.beat = beat;
        beat.notes = [...beat.notes, note];
      } else if (note.isTieDestination) {
        // Another fret is another note: no longer held from the one before.
        if (note.tieOrigin) note.tieOrigin.tieDestination = null;
        note.tieOrigin = null;
        note.isTieDestination = false;
      }
      note.fret = op.fret;
      return;
    }
    case "removeNote": {
      const note = noteOn(beat, op.string);
      if (note) removeNotes(beat, [note]);
      return;
    }
    case "moveNote": {
      const note = noteOn(beat, op.string);
      if (!note || noteOn(beat, op.to)) return;
      unlink(note);
      // It leaves what it was linked to on its old string.
      Object.assign(note, {
        tieOrigin: null, tieDestination: null, isTieDestination: false,
        hammerPullOrigin: null, hammerPullDestination: null, isHammerPullOrigin: false,
        slurOrigin: null, slurDestination: null, isSlurDestination: false,
        slideOrigin: null, slideTarget: null,
        string: op.to, fret: op.fret,
      });
      return;
    }
    case "rest":
      fill(beat, op.duration);
      removeNotes(beat, [...beat.notes]);
      return;
    case "duration":
      if (beat.isEmpty) return;
      beat.duration = durationOf(op.duration);
      beat.dots = op.dots;
      beat.overrideDisplayDuration = undefined;
      return;
    case "tie": {
      let note = noteOn(beat, op.string);
      if (!note) {
        if (!op.on) return;
        fill(beat, op.duration);
        // Its fret comes from the note it holds, in `finish()`.
        note = new alphaTab.model.Note();
        Object.assign(note, { string: op.string, fret: 0, beat });
        beat.notes = [...beat.notes, note];
      }
      if (!op.on && note.tieOrigin) note.tieOrigin.tieDestination = null;
      if (!op.on) note.tieOrigin = null;
      note.isTieDestination = op.on;
      return;
    }
    case "removeBeat":
      removeBeat(voice, op.at.beat);
  }
}

/** A grace beat, which only alphaTab may have (GP3–5 keep grace notes on the
 * note they lead to). */
const isGrace = (beat: Beat | undefined): boolean => !!beat && beat.graceType !== alphaTab.model.GraceType.None;

/** An operation done: what to undo it with, and its beat as the server counts
 * them (without grace beats). */
interface Done {
  changes: Change[];
  beat: number;
}

/** Whether grace notes let `op` be done: none edited, and nothing removed from
 * or put after one (the file would not have the same result). */
function graceAllows(voice: Voice, op: Op): boolean {
  if (op.kind !== "insertBeat" && isGrace(voice.beats[op.at.beat])) return false;
  const moves = op.kind === "insertBeat" || op.kind === "removeBeat" || op.kind === "removeNote" || op.kind === "rest";
  return !moves || !isGrace(voice.beats[op.at.beat - 1]);
}

/** Do `op`; `null` when it changes nothing. */
function perform(score: Score, settings: alphaTab.Settings, op: Op): Done | null {
  const staff = score.tracks[op.at.track]?.staves[op.at.staff];
  const voice = voiceAt(score, op.at);
  if (!staff || !voice || !graceAllows(voice, op)) return null;
  const beat = voice.beats.slice(0, op.at.beat).filter((other) => !isGrace(other)).length;
  // A tie needs a note before it on the string.
  if (op.kind === "tie" && op.on && !tieSource(score, op.at, op.string)) return null;
  const taken = snapshot(staff);
  change(voice, op);
  if (changesSince(taken).length === 0) return null;
  finish(score, staff, settings);
  return { changes: changesSince(taken), beat };
}

/** The note a tie on `string` would hold: the last one before the beat. */
export function tieSource(score: Score, at: BeatRef, string: number): Note | null {
  const staff = score.tracks[at.track]?.staves[at.staff];
  if (!staff) return null;
  // As far back as alphaTab looks for it.
  for (let bar = at.bar; bar >= Math.max(0, at.bar - 3); bar--) {
    const beats = staff.bars[bar]?.voices[at.voice]?.beats ?? [];
    for (let index = bar === at.bar ? at.beat - 1 : beats.length - 1; index >= 0; index--) {
      const note = noteOn(beats[index], string);
      if (note) return note;
    }
  }
  return null;
}

/** A tab's edits, in order, with their undo and redo. */
export class EditHistory {
  private done: (Done & { op: Op })[] = [];
  private undone: Op[] = [];

  /** The operations in effect. */
  get ops(): Op[] {
    return this.done.map((step) => step.op);
  }

  /** The operations as the server takes them: beats counted without grace
   * beats. */
  get savedOps(): Op[] {
    return this.done.map((step) => ({ ...step.op, at: { ...step.op.at, beat: step.beat } }));
  }

  /** Whether it changed something. */
  apply(score: Score, settings: alphaTab.Settings, op: Op): boolean {
    const done = perform(score, settings, op);
    if (!done) return false;
    this.done.push({ op, ...done });
    this.undone = [];
    return true;
  }

  /** Put `op` in the last one's place (a fret's second digit). */
  amend(score: Score, settings: alphaTab.Settings, op: Op): boolean {
    this.undo(score, settings);
    this.undone = [];
    return this.apply(score, settings, op);
  }

  /** The operation undone, `null` with none. */
  undo(score: Score, settings: alphaTab.Settings): Op | null {
    const step = this.done.pop();
    if (!step) return null;
    for (const [target, before] of step.changes) {
      for (const [name, value] of Object.entries(before)) (target as Fields)[name] = copy(value);
    }
    const staff = score.tracks[step.op.at.track].staves[step.op.at.staff];
    finish(score, staff, settings);
    this.undone.push(step.op);
    return step.op;
  }

  redo(score: Score, settings: alphaTab.Settings): Op | null {
    const op = this.undone.pop();
    if (!op) return null;
    const done = perform(score, settings, op);
    if (!done) return null;
    this.done.push({ op, ...done });
    return op;
  }

  /** Do the edits again on the score as the file has it. */
  replay(score: Score, settings: alphaTab.Settings): void {
    const ops = this.ops;
    this.done = [];
    for (const op of ops) {
      const done = perform(score, settings, op);
      if (done) this.done.push({ op, ...done });
    }
  }
}
