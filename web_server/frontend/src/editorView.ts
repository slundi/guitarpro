// Edit mode (docs/Roadmap-editor.md, phases 1 and 2): one track of the open
// score, drawn by alphaTab, with a cursor moved by the keyboard or a click,
// and notes typed on its tab (frets) or by their letters. The moves are in
// `editCursor.ts`, the drawing places in `editGeometry.ts`, the typing (and
// the repeat signs, phase 5) in `editEntry.ts` and `editPitch.ts`, and the changes to the score in
// `editOps.ts`.

import * as alphaTab from "@coderline/alphatab";

import { type Direction, type Place, type Row, type RowKind, type Sheet, fit, move, placeAt } from "./editCursor";
import { type BarFill, type PendingSign, type SignKey, type Typed, barFill, signDigit, typeDigit, typeSign } from "./editEntry";
import { type RowBox, cursorBox, lineAt, rowAt, rowOrder } from "./editGeometry";
import { type Letter, type OpenString, type Placed, nextString, placePitch, typedPitch } from "./editPitch";
import {
  type BeatRef, type DurationIndex, type EditHistory, type Op,
  barsAllow, durationIndex, ensureVoices, isVoiceOp, noteOn, tieSource,
} from "./editOps";

export interface EditState {
  /** The edited track's index. */
  track: number;
  /** `null` until the score has a place for it. */
  place: Place | null;
  /** The tracks to show again on leaving. */
  tracks: number[];
  /** The note value new beats get. */
  duration: DurationIndex;
}

/** A key of the editor other than a move or a digit. */
export type EditCommand =
  | "rest" | "dot" | "tie" | "delete" | "backspace" | "insert" | "undo" | "redo"
  | "sharp" | "flat" | "octaveUp" | "octaveDown" | "stringUp" | "stringDown" | "triplet";

/** Why something couldn't be entered: the staff has no strings to put a note
 * on, or no free one plays it; the file's format has no such voice; the bars
 * to repeat aren't there; the bar only repeats another; no triplet of the
 * beat. */
export type Refusal = "noStrings" | "outOfRange" | "voices" | "notEnoughBars" | "repeatedBar" | "triplet";

export interface EditorDeps {
  api: alphaTab.AlphaTabApi;
  /** Holds the drawing; the cursor is placed in it. */
  container: HTMLElement;
  /** Edit mode went on or off: the page follows (button, renderer). */
  changed(editing: boolean): void;
  showTracks(indices: number[]): void;
  /** The cursor was moved with the keyboard: playback follows. */
  moved(beat: alphaTab.model.Beat): void;
  /** The open tab's edits; `null` without a tab. */
  history(): EditHistory | null;
  /** The score changed from `bar` on: draw and play it again. */
  edited(bar: number): void;
  /** Sound what was just entered. */
  sound(beat: alphaTab.model.Beat): void;
  /** The duration new beats get changed. */
  duration(index: DurationIndex): void;
  /** The voice the cursor is in, from 1. */
  voice(number: number): void;
  /** Voices a bar of the file can hold. */
  maxVoices(): number;
  refused(why: Refusal): void;
}

export interface Editor {
  editing(): boolean;
  /** The edited track; `null` outside edit mode. */
  track(): number | null;
  state(): EditState | null;
  /** Edit `track`, with the cursor on `beat` when it's one of its own. */
  enter(track: number, beat: alphaTab.model.Beat | null): void;
  /** Edit again as a tab left it. */
  resume(state: EditState): void;
  /** Leave and show the tracks from before; `keepTracks`: the page is
   * showing others already. */
  leave(keepTracks?: boolean): void;
  /** The score is another one: off, without touching what's shown. */
  reset(): void;
  /** Another track is shown in the edited one's place. */
  switchTrack(track: number): void;
  move(direction: Direction): void;
  /** A digit: a fret on the tab, a duration on the staff or with `alt`. */
  digit(digit: number, alt: boolean): void;
  /** A key of a repeat sign (`|:`, `:|`, `%`). */
  sign(key: SignKey): void;
  /** A digit after a sign (`:|3`, `%2`, `%4`); whether it was one. */
  signDigit(digit: number): boolean;
  /** Put the cursor in voice `number` (1–4). */
  voice(number: number): void;
  /** A note letter: the beat's note, or with `add` one more in its chord. */
  letter(letter: Letter, add: boolean): void;
  /** The staff the cursor is on, `null` outside edit mode. */
  row(): RowKind | null;
  command(command: EditCommand): void;
  /** End a fret or a sign waiting for more; whether one was. */
  commit(): boolean;
  /** The beat under the cursor. */
  beat(): alphaTab.model.Beat | null;
}

function beatsOf(score: alphaTab.model.Score, track: number, staff: number, bar: number, voice: number): alphaTab.model.Beat[] {
  return score.tracks[track]?.staves[staff]?.bars[bar]?.voices[voice]?.beats ?? [];
}

const isGrace = (beat: alphaTab.model.Beat): boolean => beat.graceType !== alphaTab.model.GraceType.None;

/** Semitones an ottava sign (15ma … 15mb) takes a written pitch from its
 * sound, by alphaTab's `Ottavia`. */
const OTTAVA = [-24, -12, 0, 12, 24];

/** The pitch in the middle of an empty staff, by clef: where the first
 * note's octave is taken from. */
const MIDDLE_PITCH: Record<alphaTab.model.Clef, number> = {
  [alphaTab.model.Clef.G2]: 71,
  [alphaTab.model.Clef.F4]: 50,
  [alphaTab.model.Clef.C3]: 60,
  [alphaTab.model.Clef.C4]: 57,
  [alphaTab.model.Clef.Neutral]: 71,
};

/** Beats looked back at for where the hand is. */
const HAND_REACH = 4;

/** The written pitch of each string's open fret under `beat`. */
function openStrings(beat: alphaTab.model.Beat): OpenString[] {
  const bar = beat.voice.bar;
  const staff = bar.staff;
  const shift = staff.capo - staff.transpositionPitch - staff.displayTranspositionPitch +
    OTTAVA[beat.ottava] + OTTAVA[bar.clefOttava];
  // alphaTab lists the tuning from the highest string.
  return [...staff.tuning].reverse().map((tuning, index) => ({ string: index + 1, base: tuning + shift }));
}

/** The notes of the last beat with some before `beat` in its voice. */
function notesBefore(beat: alphaTab.model.Beat): alphaTab.model.Note[] {
  const voice = beat.voice;
  for (let bar: alphaTab.model.Bar | null = voice.bar; bar; bar = bar.previousBar) {
    const beats = bar.voices[voice.index]?.beats ?? [];
    for (let index = (bar === voice.bar ? beat.index : beats.length) - 1; index >= 0; index--) {
      if (beats[index].notes.length > 0) return beats[index].notes;
    }
  }
  return [];
}

/** The written pitches of the bar's notes before `beat`. */
function pitchesInBar(beat: alphaTab.model.Beat): number[] {
  return beat.voice.beats.slice(0, beat.index).flatMap((each) => each.notes.map((note) => note.displayValueWithoutBend));
}

/** The frets fretted around `beat`: its own and the few beats' before. */
function handAround(beat: alphaTab.model.Beat, but: alphaTab.model.Note | null): number[] {
  const own = beat.notes.filter((note) => note !== but);
  const earlier = beat.voice.beats.slice(Math.max(0, beat.index - HAND_REACH), beat.index).flatMap((each) => each.notes);
  const near = earlier.length > 0 ? earlier : notesBefore(beat);
  return [...own, ...near].map((note) => note.fret);
}

export function initEditor(deps: EditorDeps): Editor {
  const { api, container } = deps;
  let state: EditState | null = null;
  /** Where the last press was, in the drawing. */
  let pressed: { x: number; y: number } | null = null;
  /** A fret waiting for its second digit, and whether it changed anything. */
  let typed: (Typed & { recorded: boolean }) | null = null;
  /** A repeat sign waiting for more keys, and whether it changed anything. */
  let signed: (PendingSign & { recorded: boolean }) | null = null;
  /** The string of the note just entered or changed: the one `#`, `'`…
   * work on. */
  let selected: number | null = null;
  /** The score changed and isn't drawn yet. */
  let stale = false;
  /** Bring the cursor into view once it is. */
  let follow = false;

  const cursor = document.createElement("div");
  cursor.className = "edit-cursor";
  cursor.hidden = true;
  container.append(cursor);

  /** The kinds of the boxes drawn for a staff, top to bottom. */
  function drawnKinds(staff: alphaTab.model.Staff): ReturnType<typeof rowOrder> {
    const profile = api.settings.display.staveProfile;
    return rowOrder({
      slash: staff.showSlash,
      score: profile !== alphaTab.StaveProfile.Tab && staff.showStandardNotation,
      numbered: staff.showNumbered,
      tab: profile !== alphaTab.StaveProfile.Score && staff.showTablature && !staff.isPercussion && staff.tuning.length > 0,
    });
  }

  function rowsOfStaff(staff: alphaTab.model.Staff): Row[] {
    return drawnKinds(staff).flatMap((kind) =>
      kind === null ? [] : [{ staff: staff.index, kind, strings: kind === "tab" ? staff.tuning.length : 0 }],
    );
  }

  /** The drawn boxes of the edited track in a bar. */
  function rowBoxes(bar: number): RowBox[] {
    const score = api.score;
    const master = api.boundsLookup?.findMasterBarByIndex(bar);
    if (!score || !master || state === null) return [];
    const track = state.track;
    return (score.tracks[track]?.staves ?? []).flatMap((staff) => {
      const boxes = master.bars
        .filter((bounds) => bounds.bar.staff.track.index === track && bounds.bar.staff.index === staff.index)
        .map((bounds) => bounds.visualBounds)
        .sort((first, second) => first.y - second.y);
      return drawnKinds(staff).flatMap((kind, position) => {
        const box = boxes[position];
        if (kind === null || !box) return [];
        const lines = kind === "tab" ? staff.tuning.length : staff.standardNotationLineCount;
        const row = { staff: staff.index, kind, strings: kind === "tab" ? lines : 0 };
        return [{ row, box, lines }];
      });
    });
  }

  function beatBounds(place: Place, beat: alphaTab.model.Beat): alphaTab.rendering.BeatBounds[] {
    const master = api.boundsLookup?.findMasterBarByIndex(place.bar);
    return (master?.bars ?? []).flatMap((bar) => bar.beats.filter((bounds) => bounds.beat.id === beat.id));
  }

  function beatOf(place: Place): alphaTab.model.Beat | null {
    if (!api.score || state === null) return null;
    return beatsOf(api.score, state.track, place.staff, place.bar, place.voice)[place.beat] ?? null;
  }

  /** The lines a beat's notes are drawn on in a standard staff's box. */
  function scoreLines(place: Place, beat: alphaTab.model.Beat): number[] {
    const row = rowBoxes(place.bar).find((candidate) => candidate.row.staff === place.staff && candidate.row.kind === "score");
    if (!row) return [];
    const bottom = row.box.y + row.box.h;
    return beatBounds(place, beat)
      .flatMap((bounds) => bounds.notes ?? [])
      .map((bounds) => bounds.noteHeadBounds.y + bounds.noteHeadBounds.h / 2)
      .filter((y) => y > row.box.y - row.box.h && y < bottom + row.box.h)
      .map((y) => lineAt(row, y));
  }

  function sheet(): Sheet | null {
    const score = api.score;
    if (!score || state === null) return null;
    const track = state.track;
    const staves = score.tracks[track]?.staves;
    if (!staves) return null;
    return {
      barCount: score.masterBars.length,
      rows: staves.flatMap(rowsOfStaff),
      beatCount: (staff, bar, voice) => beatsOf(score, track, staff, bar, voice).length,
      noteLines: (place) => {
        const beat = beatOf(place);
        if (!beat) return [];
        if (place.kind === "score") return scoreLines(place, beat);
        return beat.notes.filter((note) => note.isStringed).map((note) => note.string);
      },
    };
  }

  /** Draw the cursor where it is; `scroll`: bring it into view. */
  function draw(scroll: boolean): void {
    // alphaTab may have emptied the container.
    if (cursor.parentElement !== container) container.append(cursor);
    const place = state?.place;
    const row = place
      ? rowBoxes(place.bar).find((candidate) => candidate.row.staff === place.staff && candidate.row.kind === place.kind)
      : undefined;
    const beat = place ? beatOf(place) : null;
    const bounds = place && beat ? beatBounds(place, beat)[0] : undefined;
    // A new beat has no place until the score is drawn again: stay put.
    if (stale && !bounds) return;
    cursor.hidden = true;
    if (!place || !row || !beat) return;
    // A beat without a place of its own: the start of its bar.
    const centerX = bounds ? bounds.onNotesX : row.box.x + row.box.h / 2;
    deps.voice(place.voice + 1);
    const box = cursorBox(row, place.line, centerX);
    Object.assign(cursor.style, { left: `${box.x}px`, top: `${box.y}px`, width: `${box.w}px`, height: `${box.h}px` });
    cursor.hidden = false;
    if (scroll) cursor.scrollIntoView({ block: "nearest", inline: "nearest" });
  }

  /** How the edited track fills a bar; `null` when it's as it should be. */
  function fillOf(score: alphaTab.model.Score, track: number, bar: number): BarFill | null {
    const master = score.masterBars[bar];
    const fills = (score.tracks[track]?.staves ?? []).flatMap((staff) => {
      const drawn = staff.bars[bar];
      if (!drawn || drawn.simileMark !== alphaTab.model.SimileMark.None) return [];
      return drawn.voices
        .filter((voice) => voice.beats.some((beat) => !beat.isEmpty))
        .map((voice) =>
          barFill(voice.beats.filter((beat) => !isGrace(beat)).map((beat) => beat.displayDuration), master.calculateDuration()),
        );
    });
    if (fills.includes("overfull")) return "overfull";
    // A pickup bar is short on purpose.
    return fills.includes("incomplete") && !master.isAnacrusis ? "incomplete" : null;
  }

  function removeMarks(): void {
    container.querySelectorAll(".edit-bar-mark").forEach((mark) => mark.remove());
  }

  /** Frame the bars that don't hold what their time signature says. */
  function drawMarks(): void {
    removeMarks();
    const score = api.score;
    if (!score || state === null) return;
    for (const master of score.masterBars) {
      const fill = fillOf(score, state.track, master.index);
      const bounds = fill ? api.boundsLookup?.findMasterBarByIndex(master.index)?.visualBounds : undefined;
      if (!bounds) continue;
      const mark = document.createElement("div");
      mark.className = `edit-bar-mark ${fill}`;
      Object.assign(mark.style, { left: `${bounds.x}px`, top: `${bounds.y}px`, width: `${bounds.w}px`, height: `${bounds.h}px` });
      container.append(mark);
    }
  }

  /** Keep the cursor on the sheet, or give it its first place. */
  function settle(): void {
    const current = sheet();
    if (!current || state === null) return;
    state.place = state.place ? fit(current, state.place) : placeAt(current, 0, 0, 0, 0);
  }

  api.postRenderFinished.on(() => {
    if (state === null) return;
    stale = false;
    settle();
    aim();
    draw(follow);
    follow = false;
    drawMarks();
  });

  container.addEventListener(
    "mousedown",
    (event) => {
      const area = container.getBoundingClientRect();
      pressed = { x: event.clientX - area.left, y: event.clientY - area.top };
    },
    true,
  );

  api.beatMouseDown.on((beat) => {
    if (state === null || !beat || !pressed || beat.voice.bar.staff.track.index !== state.track) return;
    const staff = beat.voice.bar.staff.index;
    const bar = beat.voice.bar.index;
    const row = rowAt(rowBoxes(bar).filter((candidate) => candidate.row.staff === staff), pressed.y);
    if (!row) return;
    typed = null;
    signed = null;
    selected = null;
    state.place = {
      staff,
      bar,
      voice: beat.voice.index,
      beat: beat.index,
      kind: row.row.kind,
      line: lineAt(row, pressed.y),
    };
    draw(false);
  });

  /** The drawn note heads of a beat on its standard staff, with their line. */
  function headsAt(place: Place, beat: alphaTab.model.Beat): { string: number; line: number }[] {
    const row = rowBoxes(place.bar).find((candidate) => candidate.row.staff === place.staff && candidate.row.kind === "score");
    if (!row) return [];
    return beatBounds(place, beat)
      .flatMap((bounds) => bounds.notes ?? [])
      .map((bounds) => ({ string: bounds.note.string, head: bounds.noteHeadBounds }))
      // The tab's numbers are far below the staff.
      .filter(({ head }) => head.y > row.box.y - row.box.h && head.y < row.box.y + 2 * row.box.h)
      .map(({ string, head }) => ({ string, line: lineAt(row, head.y + head.h / 2) }));
  }

  /** Put the cursor on the selected note's head, once it is drawn. */
  function aim(): void {
    const place = state?.place;
    if (!place || place.kind !== "score" || selected === null) return;
    const beat = beatOf(place);
    const head = beat && headsAt(place, beat).find((each) => each.string === selected);
    if (head) place.line = head.line;
  }

  /** The note under the cursor: on the tab's string, or on the staff the
   * selected one, else the one on the cursor's line. */
  function noteAtCursor(place: Place, beat: alphaTab.model.Beat): alphaTab.model.Note | null {
    if (place.kind === "tab") return noteOn(beat, place.line);
    const string = selected ?? headsAt(place, beat).find((head) => head.line === place.line)?.string;
    return string === undefined ? null : noteOn(beat, string);
  }

  /** The note a change of pitch works on: under the cursor, else the beat's
   * only one. */
  function target(place: Place, beat: alphaTab.model.Beat): alphaTab.model.Note | null {
    return noteAtCursor(place, beat) ?? (beat.notes.length === 1 ? beat.notes[0] : null);
  }

  /** Select the note on `string`: the cursor goes to it. */
  function select(string: number): void {
    selected = string;
    if (state?.place?.kind === "tab") state.place = { ...state.place, line: string };
  }

  /** The note on `from` (`null`: a new one) played at `to`. */
  function put(place: Place, from: number | null, to: Placed): void {
    if (state === null) return;
    const at = refOf(place);
    const op: Op = from === null || from === to.string
      ? { kind: "fret", at, string: to.string, fret: to.fret, duration: state.duration }
      : { kind: "moveNote", at, string: from, to: to.string, fret: to.fret };
    const changed = apply(op);
    if (changed || noteOn(beatOf(place)!, to.string)) select(to.string);
    if (changed) redraw(place.bar);
    sound();
  }

  /** The strings of the beat free for a note, `but` counting as free. */
  function freeStrings(beat: alphaTab.model.Beat, but: alphaTab.model.Note | null): OpenString[] {
    return openStrings(beat).filter((open) => {
      const note = noteOn(beat, open.string);
      return note === null || note === but;
    });
  }

  function typeLetter(letter: Letter, add: boolean): void {
    const place = state?.place;
    const beat = place ? beatOf(place) : null;
    if (!place || !beat || isGrace(beat)) return;
    const staff = beat.voice.bar.staff;
    if (staff.isPercussion || staff.tuning.length === 0) {
      deps.refused("noStrings");
      return;
    }
    const replaced = add ? null : target(place, beat);
    // The octave: by the note before; in a chord, by the one just entered.
    const own = add ? (target(place, beat) ?? beat.notes[beat.notes.length - 1]) : undefined;
    const before = notesBefore(beat).map((note) => note.displayValueWithoutBend);
    const reference = own?.displayValueWithoutBend ??
      (before.length > 0 ? Math.min(...before) : replaced?.displayValueWithoutBend ?? MIDDLE_PITCH[beat.voice.bar.clef]);
    const written = [...pitchesInBar(beat), ...(replaced ? [replaced.displayValueWithoutBend] : [])];
    let pitch = typedPitch(letter, beat.voice.bar.keySignature, reference, add ? written : pitchesInBar(beat));
    // A chord has each pitch once: the next one up.
    while (add && beat.notes.some((note) => note.displayValueWithoutBend === pitch)) pitch += 12;
    const to = placePitch(pitch, freeStrings(beat, replaced), handAround(beat, replaced));
    if (!to) {
      deps.refused("outOfRange");
      return;
    }
    put(place, replaced?.string ?? null, to);
  }

  /** `#`, `-`, `'`, `,`: the note a semitone or an octave away. */
  function shift(place: Place, beat: alphaTab.model.Beat, semitones: number): void {
    const note = target(place, beat);
    if (!note || !note.isStringed) return;
    const pitch = note.displayValueWithoutBend + semitones;
    const free = freeStrings(beat, note);
    // A semitone stays on its string when it can.
    const same = Math.abs(semitones) === 1 ? free.filter((open) => open.string === note.string) : [];
    const around = handAround(beat, note);
    const to = placePitch(pitch, same, around) ?? placePitch(pitch, free, around);
    if (!to) {
      deps.refused("outOfRange");
      return;
    }
    put(place, note.string, to);
  }

  function changeString(place: Place, beat: alphaTab.model.Beat, up: boolean): void {
    const note = target(place, beat);
    if (!note || !note.isStringed) return;
    const to = nextString(note.displayValueWithoutBend, freeStrings(beat, note), note.string, up);
    if (to) put(place, note.string, to);
  }

  function refOf(place: Place): BeatRef {
    return { track: state?.track ?? 0, staff: place.staff, bar: place.bar, voice: place.voice, beat: place.beat };
  }

  /** The page draws the changed score; the cursor follows once it has. */
  function redraw(bar: number): void {
    // Beats may have come or gone under the cursor.
    const current = sheet();
    if (current && state?.place) state.place = fit(current, state.place);
    stale = true;
    follow = true;
    deps.edited(bar);
    draw(true);
  }

  /** Do `op`; whether it changed the score. */
  function apply(op: Op): boolean {
    const score = api.score;
    const history = deps.history();
    if (!score || !history || onRepeatedBar(score, op)) return false;
    return history.apply(score, api.settings, op);
  }

  /** Notes aren't edited in a bar that repeats another: say so. */
  function onRepeatedBar(score: alphaTab.model.Score, op: Op): boolean {
    const bar = score.tracks[op.at.track]?.staves[op.at.staff]?.bars[op.at.bar];
    const repeated = isVoiceOp(op) && !!bar && bar.simileMark !== alphaTab.model.SimileMark.None;
    if (repeated) deps.refused("repeatedBar");
    return repeated;
  }

  function sound(): void {
    const beat = state?.place ? beatOf(state.place) : null;
    if (beat && !beat.isRest) deps.sound(beat);
  }

  function setDuration(index: DurationIndex): void {
    const place = state?.place;
    if (state === null || !place) return;
    state.duration = index;
    deps.duration(index);
    const beat = beatOf(place);
    if (!beat || beat.isEmpty || isGrace(beat)) return;
    if (apply({ kind: "duration", at: refOf(place), duration: index, dots: 0 })) redraw(place.bar);
  }

  function typeFret(place: Place, digit: number): void {
    const score = api.score;
    const history = deps.history();
    if (state === null || !score || !history) return;
    const at = refOf(place);
    if (onRepeatedBar(score, { kind: "rest", at, duration: state.duration })) return;
    const where = [at.staff, at.bar, at.voice, at.beat, place.line].join(".");
    const next = typeDigit(typed, where, digit);
    const op: Op = { kind: "fret", at, string: place.line, fret: next.fret, duration: state.duration };
    // The second digit takes the first one's place: one undo for the fret.
    const changed = next.second && typed?.recorded ? history.amend(score, api.settings, op) : history.apply(score, api.settings, op);
    typed = next.pending && { ...next.pending, recorded: changed };
    if (changed) redraw(place.bar);
    sound();
  }

  /** `→` on the last beat of a bar with room left adds a rest there. */
  function appendBeat(place: Place): boolean {
    const score = api.score;
    if (state === null || !score) return false;
    const beats = beatsOf(score, state.track, place.staff, place.bar, place.voice);
    const beat = beats[place.beat];
    const master = score.masterBars[place.bar];
    if (!beat || place.beat + 1 < beats.length || beat.isEmpty || master.isAnacrusis) return false;
    const durations = beats.filter((each) => !isGrace(each)).map((each) => each.displayDuration);
    if (barFill(durations, master.calculateDuration()) !== "incomplete") return false;
    const at = { ...refOf(place), beat: place.beat + 1 };
    selected = null;
    if (!apply({ kind: "insertBeat", at, duration: state.duration, dots: 0 })) return false;
    state.place = { ...place, beat: at.beat };
    redraw(place.bar);
    return true;
  }

  function deleteBeatBefore(place: Place): void {
    const score = api.score;
    if (state === null || !score) return;
    let { bar } = place;
    let beat = place.beat - 1;
    if (beat < 0) {
      if (bar === 0) return;
      bar -= 1;
      beat = beatsOf(score, state.track, place.staff, bar, place.voice).length - 1;
    }
    if (beat < 0) return;
    const count = beatsOf(score, state.track, place.staff, bar, place.voice).length;
    if (!apply({ kind: "removeBeat", at: { ...refOf(place), bar, beat } })) return;
    // The cursor stays on its beat, one place earlier now.
    if (bar === place.bar && count > 1) state.place = { ...place, beat: place.beat - 1 };
    redraw(bar);
  }

  /** Where a sign is typed: its bar, whatever the beat. */
  function signPlace(place: Place): string {
    return [state?.track, place.staff, place.bar].join(".");
  }

  /** Redraw after a change of whole bars: the barline before may change. */
  function redrawBars(bar: number): void {
    redraw(Math.max(0, bar - 1));
  }

  function typeSignKey(key: SignKey): void {
    const score = api.score;
    const place = state?.place;
    if (!score || !place) return;
    const next = typeSign(signed, signPlace(place), key);
    signed = next.pending && { ...next.pending, recorded: false };
    if (next.sign === null) return;
    const at = refOf(place);
    const master = score.masterBars[place.bar];
    const staff = score.tracks[at.track].staves[at.staff];
    let op: Op;
    if (next.sign === "repeatStart") {
      op = { kind: "repeatStart", at, on: !master.isRepeatStart };
    } else if (next.sign === "repeatEnd") {
      op = { kind: "repeatEnd", at, count: master.isRepeatEnd ? 0 : 2 };
    } else {
      // `%` on a repeated bar takes its sign away.
      const marked = staff.bars[place.bar].simileMark !== alphaTab.model.SimileMark.None;
      op = { kind: "barRepeat", at, bars: marked ? 0 : 1 };
      if (marked) signed = null;
      if (!barsAllow(staff, op)) {
        signed = null;
        deps.refused("notEnoughBars");
        return;
      }
    }
    const changed = apply(op);
    if (signed) signed.recorded = changed;
    if (changed) redrawBars(place.bar);
  }

  function typeSignDigit(digit: number): boolean {
    const score = api.score;
    const place = state?.place;
    const history = deps.history();
    if (!score || !place || !history) return false;
    const next = signDigit(signed, signPlace(place), digit);
    if (next === null) return false;
    const recorded = signed?.recorded ?? false;
    signed = null;
    const at = refOf(place);
    let op: Op;
    if (next.sign === "passes") {
      op = { kind: "repeatEnd", at, count: next.count };
    } else {
      op = next.sign === "doubleBar" ? { kind: "barRepeat", at, bars: 2 } : { kind: "copyBars", at, count: 4 };
      if (!barsAllow(score.tracks[at.track].staves[at.staff], op)) {
        deps.refused("notEnoughBars");
        return true;
      }
    }
    // The longer sign takes the shorter one's place: one undo for it.
    const changed = recorded ? history.amend(score, api.settings, op) : history.apply(score, api.settings, op);
    if (changed || recorded) redrawBars(place.bar);
    return true;
  }

  function moveToVoice(number: number): void {
    const score = api.score;
    const place = state?.place;
    if (state === null || !score || !place) return;
    if (number > deps.maxVoices()) {
      deps.refused("voices");
      return;
    }
    // A voice the bar doesn't have is made, empty, to put the cursor in.
    const staff = score.tracks[state.track].staves[place.staff];
    ensureVoices(score, staff, number, api.settings);
    state.place = { ...place, voice: number - 1 };
    const current = sheet();
    if (current) state.place = fit(current, state.place);
    selected = null;
    draw(true);
  }

  /** Undo or redo, with the cursor on what changed. */
  function travel(direction: "undo" | "redo"): void {
    const score = api.score;
    const history = deps.history();
    if (state === null || !score || !history) return;
    const op = history[direction](score, api.settings);
    if (!op) return;
    const { at } = op;
    if (at.track !== state.track) {
      state.track = at.track;
      deps.showTracks([at.track]);
    }
    const current = sheet();
    selected = null;
    if (current && state.place) {
      // On a tab, the cursor goes to the string that changed.
      const onString = "string" in op && state.place.kind === "tab";
      const line = onString ? (op.kind === "moveNote" && direction === "redo" ? op.to : op.string) : state.place.line;
      const kind = state.place.kind;
      state.place = fit(current, { staff: at.staff, bar: at.bar, voice: at.voice, beat: at.beat, kind, line });
    }
    if (isVoiceOp(op)) redraw(at.bar);
    else redrawBars(at.bar);
  }

  function command(name: EditCommand): void {
    typed = null;
    signed = null;
    if (name === "undo" || name === "redo") {
      travel(name);
      return;
    }
    const score = api.score;
    const place = state?.place;
    if (state === null || !score || !place) return;
    const beat = beatOf(place);
    if (!beat) return;
    const at = refOf(place);
    const note = noteAtCursor(place, beat);
    switch (name) {
      case "sharp":
      case "flat":
        shift(place, beat, name === "sharp" ? 1 : -1);
        return;
      case "octaveUp":
      case "octaveDown":
        shift(place, beat, name === "octaveUp" ? 12 : -12);
        return;
      case "stringUp":
      case "stringDown":
        changeString(place, beat, name === "stringUp");
        return;
      case "triplet":
        if (apply({ kind: "triplet", at, duration: state.duration })) redraw(place.bar);
        else if (!isGrace(beat) && beat.voice.bar.simileMark === alphaTab.model.SimileMark.None) deps.refused("triplet");
        return;
      case "rest":
        if (apply({ kind: "rest", at, duration: state.duration })) redraw(place.bar);
        return;
      case "dot":
        if (beat.isEmpty || isGrace(beat)) return;
        if (apply({ kind: "duration", at, duration: durationIndex(beat.duration), dots: beat.dots > 0 ? 0 : 1 })) redraw(place.bar);
        return;
      case "tie": {
        // On an empty spot of the staff: the note before, held.
        const string = place.kind === "tab" ? place.line : (note ?? (beat.notes.length === 0 ? notesBefore(beat)[0] : target(place, beat)))?.string;
        if (string === undefined) return;
        const on = !noteOn(beat, string)?.isTieDestination;
        if (on && !tieSource(score, at, string)) return;
        if (!apply({ kind: "tie", at, string, on, duration: state.duration })) return;
        select(string);
        redraw(place.bar);
        sound();
        return;
      }
      // The note under the cursor; on a rest, the beat.
      case "delete": {
        const gone = place.kind === "tab" ? note : target(place, beat);
        const op: Op | null = gone ? { kind: "removeNote", at, string: gone.string } : beat.isRest ? { kind: "removeBeat", at } : null;
        selected = null;
        if (op && apply(op)) redraw(place.bar);
        return;
      }
      case "backspace":
        deleteBeatBefore(place);
        return;
      case "insert": {
        const op: Op = beat.isEmpty
          ? { kind: "rest", at, duration: state.duration }
          : { kind: "insertBeat", at, duration: state.duration, dots: 0 };
        if (apply(op)) redraw(place.bar);
      }
    }
  }

  function start(next: EditState, beat: alphaTab.model.Beat | null): void {
    state = next;
    typed = null;
    signed = null;
    selected = null;
    stale = false;
    deps.changed(true);
    const current = sheet();
    if (current && beat && beat.voice.bar.staff.track.index === next.track) {
      state.place = placeAt(current, beat.voice.bar.staff.index, beat.voice.bar.index, beat.voice.index, beat.index);
    }
    deps.showTracks([next.track]);
    // Nothing to redraw when the track was the only one shown.
    settle();
    draw(true);
    drawMarks();
    deps.duration(state.duration);
  }

  function off(): void {
    state = null;
    typed = null;
    signed = null;
    cursor.hidden = true;
    removeMarks();
    deps.changed(false);
  }

  return {
    editing: () => state !== null,
    track: () => state?.track ?? null,
    state: () => (state === null ? null : { ...state }),
    enter(track, beat) {
      // New beats start as long as the one edit mode was entered on.
      const duration = beat && !beat.isEmpty ? durationIndex(beat.duration) : 3;
      start({ track, place: null, tracks: api.tracks.map((shown) => shown.index), duration }, beat);
    },
    resume(saved) {
      start({ ...saved }, null);
    },
    leave(keepTracks = false) {
      if (state === null) return;
      const tracks = state.tracks;
      off();
      if (!keepTracks) deps.showTracks(tracks);
    },
    reset() {
      if (state !== null) off();
    },
    switchTrack(track) {
      if (state === null || state.track === track) return;
      state.track = track;
      state.place = null;
      typed = null;
      signed = null;
    },
    row: () => state?.place?.kind ?? null,
    sign(key) {
      typed = null;
      typeSignKey(key);
    },
    signDigit(digit) {
      typed = null;
      return typeSignDigit(digit);
    },
    voice(number) {
      typed = null;
      signed = null;
      moveToVoice(number);
    },
    letter(letter, add) {
      typed = null;
      signed = null;
      typeLetter(letter, add);
    },
    move(direction) {
      typed = null;
      signed = null;
      selected = null;
      const current = sheet();
      if (!current || state === null || !state.place) return;
      const before = state.place;
      if (!(direction === "right" && appendBeat(before))) {
        state.place = move(current, before, direction);
        draw(true);
      }
      const after = state.place;
      const beat = beatOf(after);
      const sameBeat = before.bar === after.bar && before.beat === after.beat && before.staff === after.staff;
      if (beat && !sameBeat) deps.moved(beat);
    },
    digit(digit, alt) {
      const place = state?.place;
      if (!place) return;
      selected = null;
      signed = null;
      if (!alt && place.kind === "tab") {
        typeFret(place, digit);
        return;
      }
      typed = null;
      if (digit >= 1 && digit <= 7) setDuration(digit);
    },
    command,
    commit() {
      const waiting = typed !== null || signed !== null;
      typed = null;
      signed = null;
      return waiting;
    },
    beat: () => (state?.place ? beatOf(state.place) : null),
  };
}
