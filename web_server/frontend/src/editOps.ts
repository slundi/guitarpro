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
  | { kind: "removeBeat"; at: BeatRef }
  /** The beat split into a triplet of its length (`duration`: an empty
   * beat's), or the triplet it is in made one beat again. */
  | { kind: "triplet"; at: BeatRef; duration: DurationIndex }
  /** The bar shows a repeat of the `bars` (1 or 2) before it; 0 takes the
   * sign away. Either way it holds no notes of its own. */
  | { kind: "barRepeat"; at: BeatRef; bars: 0 | 1 | 2 }
  /** The `count` bars from this one become copies of the `count` before. */
  | { kind: "copyBars"; at: BeatRef; count: number }
  /** A repeat opens on the bar, for every track. */
  | { kind: "repeatStart"; at: BeatRef; on: boolean }
  /** A repeat closes on the bar, playing `count` times; 0 takes it away. */
  | { kind: "repeatEnd"; at: BeatRef; count: number };

/** The operations on the notes of one voice. */
type VoiceOp = Exclude<Op, { kind: "barRepeat" | "copyBars" | "repeatStart" | "repeatEnd" }>;

export const isVoiceOp = (op: Op): op is VoiceOp =>
  op.kind !== "barRepeat" && op.kind !== "copyBars" && op.kind !== "repeatStart" && op.kind !== "repeatEnd";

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
  "slap", "pop", "tap", "vibrato", "pickStroke", "brushType", "deadSlapped", "tupletNumerator", "tupletDenominator",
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

const BAR_FIELDS = ["simileMark"] as const;
const MASTER_BAR_FIELDS = ["isRepeatStart", "repeatCount"] as const;

/** The authored fields of a staff's bars, voices, beats and notes, and of
 * the score's repeats. */
function snapshot(staff: Staff): Change[] {
  const taken: Change[] = [];
  const take = (target: object, names: readonly string[]) => {
    taken.push([target, Object.fromEntries(names.map((name) => [name, copy((target as Fields)[name])]))]);
  };
  for (const master of staff.track.score.masterBars) take(master, MASTER_BAR_FIELDS);
  for (const bar of staff.bars) {
    take(bar, BAR_FIELDS);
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
  score.rebuildRepeatGroups();
}

/** Give every bar of the staff at least `count` voices, the new ones with an
 * empty beat: alphaTab links a voice to the same one of the next bar. An
 * empty voice isn't drawn or saved, so undo leaves them. */
export function ensureVoices(score: Score, staff: Staff, count: number, settings: alphaTab.Settings): void {
  if (staff.bars.every((bar) => bar.voices.length >= count)) return;
  for (const bar of staff.bars) {
    while (bar.voices.length < count) {
      const voice = new alphaTab.model.Voice();
      bar.addVoice(voice);
      const beat = new alphaTab.model.Beat();
      beat.isEmpty = true;
      voice.addBeat(beat);
    }
  }
  finish(score, staff, settings);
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

const hasTuplet = (beat: Beat): boolean => beat.tupletNumerator > 1 || beat.tupletDenominator > 1;

/** Split the beat into a triplet of its length, or make its triplet one beat
 * again. */
function triplet(voice: Voice, index: number, duration: DurationIndex): void {
  const beat = voice.beats[index];
  fill(beat, duration);
  if (beat.dots > 0) return;
  if (!hasTuplet(beat)) {
    if (beat.duration >= alphaTab.model.Duration.SixtyFourth) return;
    beat.duration = (beat.duration * 2) as alphaTab.model.Duration;
    beat.overrideDisplayDuration = undefined;
    Object.assign(beat, { tupletNumerator: 3, tupletDenominator: 2 });
    const rests = [0, 1].map(() => {
      const rest = newRest(voice, beat, durationIndex(beat.duration), 0);
      Object.assign(rest, { tupletNumerator: 3, tupletDenominator: 2 });
      return rest;
    });
    voice.beats = [...voice.beats.slice(0, index + 1), ...rests, ...voice.beats.slice(index + 1)];
    return;
  }
  if (beat.tupletNumerator !== 3 || beat.tupletDenominator !== 2 || beat.duration < alphaTab.model.Duration.Half) return;
  // The triplets of one value in a row, taken three by three.
  const alike = (other: Beat | undefined): boolean =>
    !!other && !isGrace(other) && other.duration === beat.duration && other.dots === 0 &&
    other.tupletNumerator === 3 && other.tupletDenominator === 2;
  let run = index;
  while (alike(voice.beats[run - 1])) run--;
  const start = run + Math.floor((index - run) / 3) * 3;
  if (![0, 1, 2].every((offset) => alike(voice.beats[start + offset]))) return;
  removeBeat(voice, start + 2);
  removeBeat(voice, start + 1);
  const whole = voice.beats[start];
  whole.duration = (whole.duration / 2) as alphaTab.model.Duration;
  whole.overrideDisplayDuration = undefined;
  Object.assign(whole, { tupletNumerator: -1, tupletDenominator: -1 });
}

// ── Whole bars ──────────────────────────────────────────────────────────────

/** Take every note of the bar off and leave each voice one empty beat.
 * Instrument and tempo changes stay on the bar. */
function emptyBar(bar: alphaTab.model.Bar): void {
  for (const voice of bar.voices) {
    for (const beat of voice.beats) removeNotes(beat, [...beat.notes]);
    const empty = new alphaTab.model.Beat();
    empty.voice = voice;
    empty.isEmpty = true;
    empty.automations = voice.beats.flatMap((beat) => beat.automations);
    voice.beats = [empty];
  }
}

/** A note as `note`, linked to nothing yet: `finish()` finds its partners. */
function cloneNote(note: Note, beat: Beat): Note {
  const clone = new alphaTab.model.Note();
  const { id } = clone;
  Object.assign(clone, note, {
    id, beat,
    bendPoints: note.bendPoints && [...note.bendPoints],
    tieOrigin: null, tieDestination: null,
    hammerPullOrigin: null, hammerPullDestination: null,
    slurOrigin: null, slurDestination: null, isSlurDestination: false,
    slideOrigin: null, slideTarget: null,
    effectSlurOrigin: null, effectSlurDestination: null, effectSlur: null,
    effectSlurSegment: null, hasEffectSlur: false, isEffectSlurOrigin: false,
  });
  return clone;
}

/** A beat as `source`, without its lyrics and instrument or tempo changes. */
function cloneBeat(source: Beat, voice: Voice): Beat {
  const clone = new alphaTab.model.Beat();
  const { id } = clone;
  Object.assign(clone, source, {
    id, voice,
    automations: [],
    lyrics: null,
    whammyBarPoints: source.whammyBarPoints && [...source.whammyBarPoints],
    noteStringLookup: new Map(), noteValueLookup: new Map(),
    nextBeat: null, previousBeat: null, tupletGroup: null, graceGroup: null,
    effectSlurOrigin: null, effectSlurDestination: null, isEffectSlurOrigin: false,
  });
  clone.notes = source.notes.map((note) => cloneNote(note, clone));
  return clone;
}

/** `to` gets the beats of `from`, voice by voice. */
function copyBar(from: alphaTab.model.Bar, to: alphaTab.model.Bar): void {
  emptyBar(to);
  to.simileMark = alphaTab.model.SimileMark.None;
  to.voices.forEach((voice, index) => {
    const beats = from.voices[index]?.beats;
    if (!beats?.length) return;
    const clones = beats.map((beat) => cloneBeat(beat, voice));
    clones[0].automations = voice.beats[0].automations;
    voice.beats = clones;
  });
}

const SIGNS: Record<0 | 1 | 2, alphaTab.model.SimileMark[]> = {
  0: [],
  1: [alphaTab.model.SimileMark.Simple],
  2: [alphaTab.model.SimileMark.FirstOfDouble, alphaTab.model.SimileMark.SecondOfDouble],
};

/** The bar holding the notes `bar` plays: itself, or the one its repeat signs
 * lead back to. */
function playedBar(staff: Staff, bar: number): alphaTab.model.Bar {
  let found = staff.bars[bar];
  while (found.simileMark !== alphaTab.model.SimileMark.None) {
    const back = found.simileMark === alphaTab.model.SimileMark.Simple ? 1 : 2;
    if (found.index < back) break;
    found = staff.bars[found.index - back];
  }
  return found;
}

/** Whether the staff has the bars a `barRepeat` or `copyBars` needs. */
export function barsAllow(staff: Staff, op: Extract<Op, { kind: "barRepeat" | "copyBars" }>): boolean {
  const { bar } = op.at;
  const [back, taken] = op.kind === "copyBars" ? [op.count, op.count] : [op.bars, Math.max(1, op.bars)];
  return back <= bar && bar + taken <= staff.bars.length;
}

/** The bar operations, on a staff that `barsAllow` them. */
function changeBars(staff: Staff, op: Extract<Op, { kind: "barRepeat" | "copyBars" }>): void {
  const { bar } = op.at;
  if (op.kind === "copyBars") {
    for (let offset = 0; offset < op.count; offset++) copyBar(playedBar(staff, bar + offset - op.count), staff.bars[bar + offset]);
    return;
  }
  const marks = SIGNS[op.bars];
  // A double sign goes, or changes, whole.
  let first = bar;
  let end = bar + Math.max(1, marks.length);
  if (staff.bars[bar].simileMark === alphaTab.model.SimileMark.SecondOfDouble && bar > 0) first--;
  if (staff.bars[end - 1].simileMark === alphaTab.model.SimileMark.FirstOfDouble && end < staff.bars.length) end++;
  for (let index = first; index < end; index++) {
    emptyBar(staff.bars[index]);
    staff.bars[index].simileMark = marks[index - bar] ?? alphaTab.model.SimileMark.None;
  }
}

function change(voice: Voice, op: VoiceOp): void {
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
      return;
    case "triplet":
      triplet(voice, op.at.beat, op.duration);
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
function graceAllows(voice: Voice, op: VoiceOp): boolean {
  if (op.kind !== "insertBeat" && isGrace(voice.beats[op.at.beat])) return false;
  const moves = op.kind === "insertBeat" || op.kind === "removeBeat" || op.kind === "removeNote" || op.kind === "rest" ||
    op.kind === "triplet";
  return !moves || !isGrace(voice.beats[op.at.beat - 1]);
}

/** Do `op`; `null` when it changes nothing. */
function perform(score: Score, settings: alphaTab.Settings, op: Op): Done | null {
  const staff = score.tracks[op.at.track]?.staves[op.at.staff];
  if (!staff || !staff.bars[op.at.bar]) return null;
  if (isVoiceOp(op)) ensureVoices(score, staff, op.at.voice + 1, settings);
  const taken = snapshot(staff);
  let beat = op.at.beat;
  if (isVoiceOp(op)) {
    const voice = voiceAt(score, op.at);
    // A repeated bar has no notes of its own to edit.
    if (!voice || staff.bars[op.at.bar].simileMark !== alphaTab.model.SimileMark.None || !graceAllows(voice, op)) return null;
    // A tie needs a note before it on the string.
    if (op.kind === "tie" && op.on && !tieSource(score, op.at, op.string)) return null;
    beat = voice.beats.slice(0, op.at.beat).filter((other) => !isGrace(other)).length;
    change(voice, op);
  } else if (op.kind === "repeatStart") {
    score.masterBars[op.at.bar].isRepeatStart = op.on;
  } else if (op.kind === "repeatEnd") {
    score.masterBars[op.at.bar].repeatCount = op.count;
  } else {
    if (!barsAllow(staff, op)) return null;
    changeBars(staff, op);
  }
  // A bar emptied again reads the same: new beats, nothing changed.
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
