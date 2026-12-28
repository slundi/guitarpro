// Edit mode (docs/Roadmap-editor.md, phase 1): one track of the open score,
// drawn by alphaTab, with a cursor moved by the keyboard or a click. The
// moves are in `editCursor.ts`, the drawing places in `editGeometry.ts`.

import * as alphaTab from "@coderline/alphatab";

import { type Direction, type Place, type Row, type Sheet, fit, move, placeAt } from "./editCursor";
import { type RowBox, cursorBox, lineAt, rowAt, rowOrder } from "./editGeometry";

export interface EditState {
  /** The edited track's index. */
  track: number;
  /** `null` until the score has a place for it. */
  place: Place | null;
  /** The tracks to show again on leaving. */
  tracks: number[];
}

export interface EditorDeps {
  api: alphaTab.AlphaTabApi;
  /** Holds the drawing; the cursor is placed in it. */
  container: HTMLElement;
  /** Edit mode went on or off: the page follows (button, renderer). */
  changed(editing: boolean): void;
  showTracks(indices: number[]): void;
  /** The cursor was moved with the keyboard: playback follows. */
  moved(beat: alphaTab.model.Beat): void;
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
}

function beatsOf(score: alphaTab.model.Score, track: number, staff: number, bar: number, voice: number): alphaTab.model.Beat[] {
  return score.tracks[track]?.staves[staff]?.bars[bar]?.voices[voice]?.beats ?? [];
}

export function initEditor(deps: EditorDeps): Editor {
  const { api, container } = deps;
  let state: EditState | null = null;
  /** Where the last press was, in the drawing. */
  let pressed: { x: number; y: number } | null = null;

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
    cursor.hidden = true;
    const place = state?.place;
    if (!place) return;
    const row = rowBoxes(place.bar).find((candidate) => candidate.row.staff === place.staff && candidate.row.kind === place.kind);
    const beat = beatOf(place);
    if (!row || !beat) return;
    const bounds = beatBounds(place, beat)[0];
    // A beat without a place of its own: the start of its bar.
    const centerX = bounds ? bounds.onNotesX : row.box.x + row.box.h / 2;
    const box = cursorBox(row, place.line, centerX);
    Object.assign(cursor.style, { left: `${box.x}px`, top: `${box.y}px`, width: `${box.w}px`, height: `${box.h}px` });
    cursor.hidden = false;
    if (scroll) cursor.scrollIntoView({ block: "nearest", inline: "nearest" });
  }

  /** Keep the cursor on the sheet, or give it its first place. */
  function settle(): void {
    const current = sheet();
    if (!current || state === null) return;
    state.place = state.place ? fit(current, state.place) : placeAt(current, 0, 0, 0, 0);
  }

  api.postRenderFinished.on(() => {
    if (state === null) return;
    settle();
    draw(false);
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

  function start(next: EditState, beat: alphaTab.model.Beat | null): void {
    state = next;
    deps.changed(true);
    const current = sheet();
    if (current && beat && beat.voice.bar.staff.track.index === next.track) {
      state.place = placeAt(current, beat.voice.bar.staff.index, beat.voice.bar.index, beat.voice.index, beat.index);
    }
    deps.showTracks([next.track]);
    // Nothing to redraw when the track was the only one shown.
    settle();
    draw(true);
  }

  function off(): void {
    state = null;
    cursor.hidden = true;
    deps.changed(false);
  }

  return {
    editing: () => state !== null,
    track: () => state?.track ?? null,
    state: () => (state === null ? null : { ...state }),
    enter(track, beat) {
      start({ track, place: null, tracks: api.tracks.map((shown) => shown.index) }, beat);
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
    },
    move(direction) {
      const current = sheet();
      if (!current || state === null || !state.place) return;
      const before = state.place;
      state.place = move(current, before, direction);
      draw(true);
      const beat = beatOf(state.place);
      const sameBeat = before.bar === state.place.bar && before.beat === state.place.beat && before.staff === state.place.staff;
      if (beat && !sameBeat) deps.moved(beat);
    },
  };
}
