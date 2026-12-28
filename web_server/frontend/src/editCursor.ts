// The note editor's cursor (docs/Roadmap-editor.md, phase 1): where it is in
// the edited track and how the arrows move it.
//
// A place is a beat (staff, bar, voice, index) and a line of one of that
// staff's rows: a string on a tab, a line or space on a standard staff.
//
// Pure functions: no DOM, no alphaTab objects.

export type RowKind = "score" | "tab";

/** One staff as drawn: a staff of the track shows up to two of them. */
export interface Row {
  staff: number;
  kind: RowKind;
  /** Strings of a tab row (0 on a standard staff). */
  strings: number;
}

export interface Place {
  staff: number;
  bar: number;
  voice: number;
  beat: number;
  kind: RowKind;
  /** Tab: the string, 1 the lowest (bottom line). Standard staff: half
   * spaces up from the bottom line (0 to 8 are the staff's lines and spaces). */
  line: number;
}

/** The edited track, as the moves need it. */
export interface Sheet {
  barCount: number;
  /** Top to bottom. */
  rows: readonly Row[];
  beatCount(staff: number, bar: number, voice: number): number;
  /** The lines the notes of a place's beat are on, in the place's row. */
  noteLines(place: Place): number[];
}

export type Direction = "left" | "right" | "up" | "down" | "barLeft" | "barRight";

/** The staff's bottom and top lines. */
const BOTTOM_LINE = 0;
const TOP_LINE = 8;

/** The lines the cursor goes over before leaving a row. A standard staff
 * reaches a space past it, further when the beat has notes out there. */
function lineRange(sheet: Sheet, place: Place, row: Row): [number, number] {
  if (row.kind === "tab") return [1, row.strings];
  const notes = sheet.noteLines(place);
  return [Math.min(BOTTOM_LINE - 1, ...notes), Math.max(TOP_LINE + 1, ...notes)];
}

function rowIndex(sheet: Sheet, place: Place): number {
  return sheet.rows.findIndex((row) => row.staff === place.staff && row.kind === place.kind);
}

/** `place` with its beat (and voice) brought back inside its bar. */
function inBar(sheet: Sheet, place: Place): Place {
  let { voice } = place;
  if (sheet.beatCount(place.staff, place.bar, voice) === 0) voice = 0;
  const count = sheet.beatCount(place.staff, place.bar, voice);
  return { ...place, voice, beat: Math.max(0, Math.min(place.beat, count - 1)) };
}

/** `place` moved to a row, entering it from below (`up`) or from above. */
function enterRow(place: Place, row: Row, up: boolean): Place {
  const bottom = row.kind === "tab" ? 1 : BOTTOM_LINE;
  const top = row.kind === "tab" ? row.strings : TOP_LINE;
  return { ...place, staff: row.staff, kind: row.kind, line: up ? bottom : top };
}

function vertical(sheet: Sheet, place: Place, up: boolean): Place {
  const index = rowIndex(sheet, place);
  const row = sheet.rows[index];
  if (!row) return place;
  const [low, high] = lineRange(sheet, place, row);
  const line = place.line + (up ? 1 : -1);
  if (line >= low && line <= high) return { ...place, line };
  const next = sheet.rows[index + (up ? -1 : 1)];
  if (!next) return place;
  return inBar(sheet, enterRow(place, next, up));
}

function previousBeat(sheet: Sheet, place: Place): Place {
  if (place.beat > 0) return { ...place, beat: place.beat - 1 };
  if (place.bar === 0) return place;
  return inBar(sheet, { ...place, bar: place.bar - 1, beat: Number.MAX_SAFE_INTEGER });
}

function nextBeat(sheet: Sheet, place: Place): Place {
  if (place.beat + 1 < sheet.beatCount(place.staff, place.bar, place.voice)) {
    return { ...place, beat: place.beat + 1 };
  }
  if (place.bar + 1 >= sheet.barCount) return place;
  return inBar(sheet, { ...place, bar: place.bar + 1, beat: 0 });
}

export function move(sheet: Sheet, place: Place, direction: Direction): Place {
  switch (direction) {
    case "left":
      return previousBeat(sheet, place);
    case "right":
      return nextBeat(sheet, place);
    case "up":
    case "down":
      return vertical(sheet, place, direction === "up");
    // Like a word jump: to the start of the bar, then of the one before.
    case "barLeft":
      return inBar(sheet, { ...place, bar: place.beat > 0 ? place.bar : Math.max(0, place.bar - 1), beat: 0 });
    case "barRight":
      return place.bar + 1 >= sheet.barCount ? place : inBar(sheet, { ...place, bar: place.bar + 1, beat: 0 });
  }
}

/** The cursor on a beat, on its tab when the staff has one: on the beat's
 * first note, else the top string or the middle line. */
export function placeAt(sheet: Sheet, staff: number, bar: number, voice: number, beat: number): Place | null {
  const rows = sheet.rows.filter((row) => row.staff === staff);
  const row = rows.find((candidate) => candidate.kind === "tab") ?? rows[0] ?? sheet.rows[0];
  if (!row) return null;
  const rest = row.kind === "tab" ? row.strings : (BOTTOM_LINE + TOP_LINE) / 2;
  const place = inBar(sheet, { staff: row.staff, bar: clampBar(sheet, bar), voice, beat, kind: row.kind, line: rest });
  return { ...place, line: sheet.noteLines(place)[0] ?? rest };
}

function clampBar(sheet: Sheet, bar: number): number {
  return Math.max(0, Math.min(bar, sheet.barCount - 1));
}

/** `place` made to fit the sheet: the view (notation / tab) or the score
 * may have changed under the cursor. */
export function fit(sheet: Sheet, place: Place): Place | null {
  if (rowIndex(sheet, place) < 0) return placeAt(sheet, place.staff, place.bar, place.voice, place.beat);
  return inBar(sheet, { ...place, bar: clampBar(sheet, place.bar) });
}
