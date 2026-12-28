// Where our renderer drew things (`Drawing.places` of renderer_wasm, one
// entry per system, in pixels), and the arithmetic on it.
//
// Pure: no DOM, no alphaTab. `bounds.ts` turns it into alphaTab's lookup.

export interface Area {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface StaffPlace {
  /** The track's index in the file. */
  track: number;
  tab: boolean;
  /** Its lines, first to last. */
  area: Area;
}

export interface NotePlace {
  track: number;
  tab: boolean;
  voice: number;
  /** From the bar's start, 960 a quarter. */
  tick: number;
  /** 1 is the highest string; null off a fretted instrument. */
  string: number | null;
  fret: number | null;
  midi: number | null;
  area: Area;
}

export interface BarPlace {
  /** 0-based. */
  index: number;
  area: Area;
  /** `[tick, x]` of each onset, in order. */
  columns: Array<[number, number]>;
  notes: NotePlace[];
  /** The tracks showing it as a measure-repeat sign, without its notes. */
  repeats?: number[];
}

export interface SystemPlace {
  area: Area;
  staves: StaffPlace[];
  bars: BarPlace[];
}

/** The x of `tick` in `bar`: its column, or between its neighbours. */
export function xAtTick(bar: BarPlace, tick: number): number {
  const right = bar.area.x + bar.area.w;
  let before: [number, number] | null = null;
  for (const column of bar.columns) {
    if (column[0] === tick) return column[1];
    if (column[0] > tick) {
      const [fromTick, fromX] = before ?? [0, bar.area.x];
      const span = column[0] - fromTick;
      return span > 0 ? fromX + ((column[1] - fromX) * (tick - fromTick)) / span : column[1];
    }
    before = column;
  }
  // After the last onset: halfway to the barline, never past it.
  return before ? (before[1] + right) / 2 : bar.area.x + Math.min(bar.area.w / 2, 8);
}

/** The systems' heights without gaps between them, down to `height`: a
 * click between two systems is on the nearer one. */
export function tiledRows(systems: readonly SystemPlace[], height: number): Array<{ y: number; h: number }> {
  let top = 0;
  return systems.map((system, index) => {
    const next = systems[index + 1];
    const bottom = next ? (system.area.y + system.area.h + next.area.y) / 2 : Math.max(height, system.area.y + system.area.h);
    const row = { y: top, h: bottom - top };
    top = bottom;
    return row;
  });
}

/** The box around `areas`; `null` for none. */
export function around(areas: readonly Area[]): Area | null {
  if (areas.length === 0) return null;
  const x = Math.min(...areas.map((area) => area.x));
  const y = Math.min(...areas.map((area) => area.y));
  const right = Math.max(...areas.map((area) => area.x + area.w));
  const bottom = Math.max(...areas.map((area) => area.y + area.h));
  return { x, y, w: right - x, h: bottom - y };
}

/** A note to look for, as alphaTab knows it. */
export interface WantedNote {
  tick: number;
  /** Our numbering (1 is the highest string); null off a fretted one. */
  string: number | null;
  fret: number | null;
  midi: number;
  /** A grace note's tick isn't kept the same way: the nearest does. */
  grace: boolean;
  /** A drum: its pitch may be numbered differently, any note then will do. */
  percussion: boolean;
}

/** How far apart two ticks of the same onset may be (tuplets rounded
 * differently). */
const TICK_SLACK = 3;

/** Where `wanted` is among `notes` (one staff's of one bar): on its string
 * and fret, else at its pitch (a file that gives no strings, a keyboard's,
 * is put on other ones by alphaTab). */
export function findNote(notes: readonly NotePlace[], wanted: WantedNote): NotePlace | null {
  const found = nearest(notes, wanted, (note) => wanted.string !== null && note.string !== null
    ? note.string === wanted.string && note.fret === wanted.fret
    : note.midi === wanted.midi) ?? nearest(notes, wanted, (note) => note.midi === wanted.midi);
  if (found === null && wanted.percussion) {
    return notes.find((note) => Math.abs(note.tick - wanted.tick) <= TICK_SLACK) ?? null;
  }
  return found;
}

/** The note `same` accepts nearest to the tick of `wanted`, close enough. */
function nearest(notes: readonly NotePlace[], wanted: WantedNote, same: (note: NotePlace) => boolean): NotePlace | null {
  let best: NotePlace | null = null;
  let bestDistance = wanted.grace ? Infinity : TICK_SLACK;
  for (const note of notes) {
    if (!same(note)) continue;
    const distance = Math.abs(note.tick - wanted.tick);
    if (distance <= bestDistance && (best === null || distance < bestDistance)) {
      best = note;
      bestDistance = distance;
    }
  }
  return best;
}
