// Instrument panel: the notes sounding at the playback position, drawn on a
// fretboard ("strings") or a piano keyboard at the bottom of the page.
//
// Pure functions only — no DOM, no alphaTab runtime — so they can be unit
// tested with vitest. The SVG is produced as markup strings; `main.ts` puts
// it in the panel and feeds it the beats under the playback tick.

// ── Preferences ──────────────────────────────────────────────────────────────

/** What the user asked for in the toolbar. */
export type InstrumentPref = "off" | "auto" | "strings" | "piano";
/** What is drawn. */
export type InstrumentView = "off" | "strings" | "piano";
/** Fit the instrument to the track, or draw the whole instrument. */
export type InstrumentRange = "fit" | "full";

export const PREF_INSTRUMENT = "instrumentView";
export const PREF_INSTRUMENT_RANGE = "instrumentRange";
export const DEFAULT_INSTRUMENT: InstrumentPref = "off";
export const DEFAULT_INSTRUMENT_RANGE: InstrumentRange = "fit";

const INSTRUMENT_PREFS: readonly InstrumentPref[] = ["off", "auto", "strings", "piano"];
const INSTRUMENT_RANGES: readonly InstrumentRange[] = ["fit", "full"];

export function parseInstrumentPref(raw: string | null | undefined): InstrumentPref {
  return INSTRUMENT_PREFS.find((pref) => pref === raw) ?? DEFAULT_INSTRUMENT;
}

export function parseInstrumentRange(raw: string | null | undefined): InstrumentRange {
  return INSTRUMENT_RANGES.find((range) => range === raw) ?? DEFAULT_INSTRUMENT_RANGE;
}

// ── Tracks ───────────────────────────────────────────────────────────────────

/** The parts of an alphaTab note the panel reads. */
export interface NoteLike {
  /** From the capo (alphaTab's `fret`); 0 = open string, or the capo. */
  fret: number;
  /** 1 = lowest string. */
  string: number;
  /** Sounding MIDI pitch, capo and tuning included. */
  realValue: number;
  isDead: boolean;
  isPercussion: boolean;
  isStringed: boolean;
}

export interface StaffLike {
  capo: number;
  isPercussion: boolean;
  /** MIDI pitches, top tab line (highest string) first — alphaTab's order. */
  tuning: number[];
  bars: { voices: { beats: BeatLike[] }[] }[];
}

export interface BeatLike {
  notes: NoteLike[];
  voice: { bar: { staff: { capo: number; track: { index: number } } } };
}

export interface TrackLike {
  index: number;
  name: string;
  staves: StaffLike[];
}

/** One track as the panel sees it. */
export interface InstrumentTrack {
  index: number;
  name: string;
  /** MIDI pitches, lowest string first; empty for a non-stringed track. */
  tuning: number[];
  capo: number;
  isPercussion: boolean;
  /** Highest neck position played (capo included); 0 when nothing. */
  maxFret: number;
  /** Lowest and highest sounding pitch; `null` when the track plays none. */
  pitchRange: [number, number] | null;
}

/** Summarise a track from alphaTab's model (its first staff). */
export function instrumentTrack(track: TrackLike): InstrumentTrack {
  const staff = track.staves[0];
  const isPercussion = staff?.isPercussion ?? false;
  let maxFret = 0;
  let lowest = Infinity;
  let highest = -Infinity;
  for (const bar of staff?.bars ?? []) {
    for (const voice of bar.voices) {
      for (const beat of voice.beats) {
        for (const note of beat.notes) {
          if (note.isPercussion) continue;
          if (note.isStringed && !note.isDead) maxFret = Math.max(maxFret, staff.capo + note.fret);
          if (note.isDead) continue;
          lowest = Math.min(lowest, note.realValue);
          highest = Math.max(highest, note.realValue);
        }
      }
    }
  }
  return {
    index: track.index,
    name: track.name,
    tuning: isPercussion ? [] : [...(staff?.tuning ?? [])].reverse(),
    capo: staff?.capo ?? 0,
    isPercussion,
    maxFret,
    pitchRange: Number.isFinite(lowest) ? [lowest, highest] : null,
  };
}

export function isStringedTrack(track: InstrumentTrack): boolean {
  return !track.isPercussion && track.tuning.length > 0;
}

/** What to draw for `pref` on `track`, and why nothing is drawn when the
 * user asked for something the track can't show. */
export interface ResolvedView {
  view: InstrumentView;
  notice: string | null;
}

export const NOTICE_NO_TRACK = "No track to show.";
export const NOTICE_DRUMS = "Drum track: no pitches to show.";
export const NOTICE_NO_STRINGS = "This track has no strings: pick another track or the piano.";

export function resolveView(pref: InstrumentPref, track: InstrumentTrack | null): ResolvedView {
  if (pref === "off") return { view: "off", notice: null };
  if (!track) return { view: "off", notice: NOTICE_NO_TRACK };
  if (track.isPercussion) return { view: "off", notice: NOTICE_DRUMS };
  if (pref === "auto") return { view: isStringedTrack(track) ? "strings" : "piano", notice: null };
  if (pref === "strings" && !isStringedTrack(track)) return { view: "off", notice: NOTICE_NO_STRINGS };
  return { view: pref, notice: null };
}

/** The track the panel starts on: the first rendered track that can show
 * `pref` (a stringed one for strings/auto), else the first rendered pitched
 * track, else the first pitched track; `null` for a drums-only score. */
export function defaultTrack(
  tracks: InstrumentTrack[],
  pref: InstrumentPref,
  rendered: number[],
): number | null {
  const shown = new Set(rendered);
  const pitched = tracks.filter((track) => !track.isPercussion);
  const visible = pitched.filter((track) => shown.has(track.index));
  const wantsStrings = pref === "strings" || pref === "auto";
  const candidates = [
    ...(wantsStrings ? visible.filter(isStringedTrack) : []),
    ...visible,
    ...pitched,
  ];
  return candidates[0]?.index ?? null;
}

// ── Sounding notes ───────────────────────────────────────────────────────────

/** A note sounding at the playback position. */
export interface SoundingNote {
  /** 1 = lowest string; 0 for a non-stringed track. */
  string: number;
  /** Neck position from the nut, capo included. */
  fret: number;
  pitch: number;
  dead: boolean;
}

/** The parts of alphaTab's tick cache the panel reads. */
export interface TickCacheLike {
  findBeat(
    trackLookup: Set<number>,
    tick: number,
  ): { beatLookup: { highlightedBeats: { beat: BeatLike }[] } } | null;
}

/** Beats of `trackIndex` sounding at `tick`, across all its voices. */
export function beatsAtTick(cache: TickCacheLike | null, trackIndex: number, tick: number): BeatLike[] {
  if (!cache) return [];
  const found = cache.findBeat(new Set([trackIndex]), tick);
  return (found?.beatLookup.highlightedBeats ?? []).map((item) => item.beat);
}

/** The notes of `trackIndex` in `beats`, without duplicates, lowest pitch
 * first. */
export function soundingNotes(beats: BeatLike[], trackIndex: number): SoundingNote[] {
  const seen = new Set<string>();
  const notes: SoundingNote[] = [];
  for (const beat of beats) {
    const staff = beat.voice.bar.staff;
    if (staff.track.index !== trackIndex) continue;
    for (const note of beat.notes) {
      if (note.isPercussion) continue;
      const sounding: SoundingNote = note.isStringed
        ? { string: note.string, fret: staff.capo + note.fret, pitch: note.realValue, dead: note.isDead }
        : { string: 0, fret: 0, pitch: note.realValue, dead: note.isDead };
      const key = noteKey(sounding);
      if (seen.has(key)) continue;
      seen.add(key);
      notes.push(sounding);
    }
  }
  return notes.sort((left, right) => left.pitch - right.pitch || left.string - right.string);
}

function noteKey(note: SoundingNote): string {
  return `${note.string}:${note.fret}:${note.pitch}:${note.dead ? 1 : 0}`;
}

/** Identity of a set of notes: redraw only when it changes. */
export function notesKey(notes: SoundingNote[]): string {
  return notes.map(noteKey).join(",");
}

// ── Names ────────────────────────────────────────────────────────────────────

const PITCH_CLASSES = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];

/** "E", "F♯". */
export function pitchClassName(pitch: number): string {
  return PITCH_CLASSES[((pitch % 12) + 12) % 12];
}

/** Scientific pitch notation: 60 → "C4". */
export function pitchName(pitch: number): string {
  return `${pitchClassName(pitch)}${Math.floor(pitch / 12) - 1}`;
}

/** Readout under the panel header: "E2 B2 E3", dead notes as "×". */
export function notesSummary(notes: SoundingNote[]): string {
  return notes.map((note) => (note.dead ? "×" : pitchName(note.pitch))).join(" ");
}

// ── Ranges ───────────────────────────────────────────────────────────────────

export const FULL_FRETS = 24;
export const MIN_FIT_FRETS = 12;
/** A0–C8, the 88 keys. */
export const PIANO_FULL: [number, number] = [21, 108];
export const MIN_FIT_OCTAVES = 2;

/** Frets drawn after the nut. Fit: the highest one played plus one, at
 * least 12. Full: 24, or more for a track that goes higher. */
export function fretCount(range: InstrumentRange, track: InstrumentTrack): number {
  const needed = track.maxFret + 1;
  return range === "full" ? Math.max(FULL_FRETS, track.maxFret) : Math.max(MIN_FIT_FRETS, needed);
}

/** Lowest and highest key drawn. Fit: the track's pitches rounded out to
 * whole octaves (C to B), at least two octaves around C4 for a track
 * without notes. Full: the 88 keys, widened to whole octaves for a track
 * going outside them. */
export function pianoRange(range: InstrumentRange, track: InstrumentTrack): [number, number] {
  const pitches = track.pitchRange;
  if (range === "full") {
    if (!pitches) return PIANO_FULL;
    const low = pitches[0] < PIANO_FULL[0] ? octaveStart(pitches[0]) : PIANO_FULL[0];
    const high = pitches[1] > PIANO_FULL[1] ? octaveStart(pitches[1]) + 11 : PIANO_FULL[1];
    return [Math.max(0, low), Math.min(127, high)];
  }
  const [lowest, highest] = pitches ?? [60, 60];
  let low = octaveStart(lowest);
  let high = octaveStart(highest) + 11;
  while (high - low + 1 < MIN_FIT_OCTAVES * 12) {
    // Grow on the side closer to C4 first, so the range stays centred.
    if (low + high < 2 * 60) high += 12;
    else low -= 12;
  }
  return [Math.max(0, low), Math.min(127, high)];
}

function octaveStart(pitch: number): number {
  return pitch - (((pitch % 12) + 12) % 12);
}

export function isBlackKey(pitch: number): boolean {
  return [1, 3, 6, 8, 10].includes(((pitch % 12) + 12) % 12);
}

// ── Geometry ─────────────────────────────────────────────────────────────────

/** A piano key, in white-key units from the left edge. */
export interface PianoKey {
  pitch: number;
  black: boolean;
  left: number;
  width: number;
}

export const BLACK_KEY_WIDTH = 0.6;

/** Keys from `low` to `high`; white keys first so black ones draw on top. */
export function pianoKeys(low: number, high: number): PianoKey[] {
  const whites: PianoKey[] = [];
  const blacks: PianoKey[] = [];
  let whiteIndex = 0;
  for (let pitch = low; pitch <= high; pitch++) {
    if (isBlackKey(pitch)) {
      blacks.push({ pitch, black: true, left: whiteIndex - BLACK_KEY_WIDTH / 2, width: BLACK_KEY_WIDTH });
    } else {
      whites.push({ pitch, black: false, left: whiteIndex, width: 1 });
      whiteIndex++;
    }
  }
  return [...whites, ...blacks];
}

export function whiteKeyCount(low: number, high: number): number {
  let count = 0;
  for (let pitch = low; pitch <= high; pitch++) if (!isBlackKey(pitch)) count++;
  return count;
}

/** Frets with an inlay dot; 12 and 24 get two. */
export const INLAY_FRETS = [3, 5, 7, 9, 12, 15, 17, 19, 21, 24];

// ── SVG ──────────────────────────────────────────────────────────────────────

export const FRETBOARD_STRING_GAP = 18;
/** Above the top string. */
export const FRETBOARD_TOP = 12;
/** Below the bottom string: room for the fret numbers. */
export const FRETBOARD_BOTTOM = 24;
/** Right of the last fret. */
export const FRETBOARD_RIGHT = 10;
/** Width of the string-name and open-string column left of the nut. */
export const OPEN_COLUMN = 38;
/** Centre of the string names, and of open-string notes. */
const STRING_NAME_X = 10;
const OPEN_NOTE_X = OPEN_COLUMN - 10;
export const MIN_FRET_WIDTH = 22;
export const PIANO_HEIGHT = 96;
export const MIN_WHITE_KEY_WIDTH = 12;

export interface FretboardLayout {
  width: number;
  height: number;
  strings: number;
  frets: number;
  fretWidth: number;
}

/** Fill `availableWidth`, or scroll when the frets would get too narrow. */
export function fretboardLayout(availableWidth: number, strings: number, frets: number): FretboardLayout {
  const fretWidth = Math.max(MIN_FRET_WIDTH, (availableWidth - OPEN_COLUMN - FRETBOARD_RIGHT) / frets);
  return {
    width: Math.round(OPEN_COLUMN + fretWidth * frets + FRETBOARD_RIGHT),
    height: FRETBOARD_TOP + FRETBOARD_BOTTOM + FRETBOARD_STRING_GAP * Math.max(0, strings - 1),
    strings,
    frets,
    fretWidth,
  };
}

/** Y of a string, 1 = lowest (drawn at the bottom, as in tab). */
function stringY(layout: FretboardLayout, string: number): number {
  return FRETBOARD_TOP + (layout.strings - string) * FRETBOARD_STRING_GAP;
}

/** X of the nut. */
function nutX(): number {
  return OPEN_COLUMN;
}

/** X of the centre of the space before fret `fret` (0 = open column). */
function fretCentreX(layout: FretboardLayout, fret: number): number {
  return fret === 0 ? OPEN_COLUMN / 2 : nutX() + (fret - 0.5) * layout.fretWidth;
}

function round(value: number): number {
  return Math.round(value * 10) / 10;
}

/** The neck without notes: strings, frets, inlays, capo, string names. */
export function fretboardSvg(layout: FretboardLayout, track: InstrumentTrack): string {
  const parts: string[] = [];
  const top = stringY(layout, layout.strings);
  const bottom = stringY(layout, 1);
  const middle = (top + bottom) / 2;
  for (const fret of INLAY_FRETS) {
    if (fret > layout.frets) continue;
    const centre = round(fretCentreX(layout, fret));
    const offsets = fret % 12 === 0 && layout.strings > 2 ? [-FRETBOARD_STRING_GAP, FRETBOARD_STRING_GAP] : [0];
    for (const offset of offsets) {
      parts.push(`<circle class="inlay" cx="${centre}" cy="${round(middle + offset)}" r="4"/>`);
    }
  }
  for (let fret = 1; fret <= layout.frets; fret++) {
    const posX = round(nutX() + fret * layout.fretWidth);
    parts.push(`<line class="fret" x1="${posX}" y1="${top}" x2="${posX}" y2="${bottom}"/>`);
    if (INLAY_FRETS.includes(fret) || fret === 1) {
      const centre = round(fretCentreX(layout, fret));
      parts.push(`<text class="fret-number" x="${centre}" y="${layout.height - 6}">${fret}</text>`);
    }
  }
  parts.push(`<line class="nut" x1="${nutX()}" y1="${top}" x2="${nutX()}" y2="${bottom}"/>`);
  if (track.capo > 0 && track.capo <= layout.frets) {
    // Just behind the capo's fret wire.
    const capoX = round(nutX() + track.capo * layout.fretWidth - Math.min(10, layout.fretWidth / 3));
    parts.push(`<rect class="capo" x="${capoX}" y="${top - 6}" width="6" height="${bottom - top + 12}" rx="3"/>`);
  }
  for (let string = 1; string <= layout.strings; string++) {
    const posY = stringY(layout, string);
    const thickness = round(0.8 + (string - 1) * (1.2 / Math.max(1, layout.strings - 1)));
    const lineEnd = round(nutX() + layout.frets * layout.fretWidth);
    parts.push(
      `<line class="string" x1="${nutX()}" y1="${posY}" x2="${lineEnd}" y2="${posY}" stroke-width="${thickness}"/>`,
    );
    const tuning = track.tuning[string - 1];
    if (tuning !== undefined) {
      parts.push(`<text class="string-name" x="${STRING_NAME_X}" y="${posY + 4}">${pitchClassName(tuning)}</text>`);
    }
  }
  return parts.join("");
}

/** The sounding notes on the neck. */
export function fretboardNotesSvg(layout: FretboardLayout, notes: SoundingNote[]): string {
  const parts: string[] = [];
  for (const note of notes) {
    if (note.string < 1 || note.string > layout.strings || note.fret > layout.frets) continue;
    const posX = round(note.fret === 0 ? OPEN_NOTE_X : fretCentreX(layout, note.fret));
    const posY = stringY(layout, note.string);
    const label = note.dead ? "×" : String(note.fret);
    const kind = note.dead ? "dead" : note.fret === 0 ? "open" : "fretted";
    parts.push(
      `<g class="note ${kind}"><title>${pitchName(note.pitch)}</title>`
        + `<circle cx="${posX}" cy="${posY}" r="7.5"/>`
        + `<text x="${posX}" y="${posY + 3.5}">${label}</text></g>`,
    );
  }
  return parts.join("");
}

/** A note of a previewed passage (selection › Other positions, 20.3). */
export interface FingeredNote {
  /** 1 = lowest string. */
  string: number;
  /** Neck position from the nut, capo included. */
  fret: number;
  pitch: number;
  /** 1 index … 4 pinky; 0 open (or none). */
  finger: number;
}

/** Every spot a passage plays, once, labelled with its finger (fingers
 * joined when one spot gets several, "0" for an open string). */
export function fretboardPassageSvg(layout: FretboardLayout, notes: FingeredNote[]): string {
  const spots = new Map<string, { note: FingeredNote; fingers: number[] }>();
  for (const note of notes) {
    if (note.string < 1 || note.string > layout.strings || note.fret > layout.frets) continue;
    const key = `${note.string}:${note.fret}`;
    const spot = spots.get(key) ?? { note, fingers: [] };
    if (note.finger > 0 && !spot.fingers.includes(note.finger)) spot.fingers.push(note.finger);
    spots.set(key, spot);
  }
  const parts: string[] = [];
  for (const { note, fingers } of spots.values()) {
    const posX = round(note.fret === 0 ? OPEN_NOTE_X : fretCentreX(layout, note.fret));
    const posY = stringY(layout, note.string);
    const open = note.fret === 0 || fingers.length === 0;
    const label = open ? "0" : fingers.sort((left, right) => left - right).join("/");
    parts.push(
      `<g class="note ${open ? "open" : "fretted"} preview"><title>${pitchName(note.pitch)}</title>`
        + `<circle cx="${posX}" cy="${posY}" r="${label.length > 1 ? 9.5 : 7.5}"/>`
        + `<text x="${posX}" y="${posY + 3.5}">${label}</text></g>`,
    );
  }
  return parts.join("");
}

/** The highest neck fret of a passage's notes. */
export function passageTopFret(notes: readonly FingeredNote[]): number {
  return notes.reduce((top, note) => Math.max(top, note.fret), 0);
}

/** A scale shown on the instrument (Overlays › Scales): its notes, dimmed
 * behind the sounding ones, the root marked. */
export interface ScaleMarks {
  /** Pitch class, 0 = C. */
  root: number;
  pitchClasses: number[];
}

/** Identity of the marks drawn: redraw only when it changes. */
export function scaleMarksKey(scale: ScaleMarks | null): string {
  return scale ? `${scale.root}:${scale.pitchClasses.join(".")}` : "";
}

function scaleClass(scale: ScaleMarks | null, pitch: number): string | null {
  if (!scale) return null;
  const pc = ((pitch % 12) + 12) % 12;
  if (pc === scale.root) return "scale-dot root";
  return scale.pitchClasses.includes(pc) ? "scale-dot" : null;
}

/** Every place on the neck playing a note of `scale`, from the capo up. */
export function fretboardScaleSvg(layout: FretboardLayout, track: InstrumentTrack, scale: ScaleMarks | null): string {
  if (!scale) return "";
  const parts: string[] = [];
  const first = Math.min(track.capo, layout.frets);
  for (let string = 1; string <= layout.strings; string++) {
    const open = track.tuning[string - 1];
    if (open === undefined) continue;
    const posY = stringY(layout, string);
    for (let fret = first; fret <= layout.frets; fret++) {
      const kind = scaleClass(scale, open + fret);
      if (!kind) continue;
      const posX = round(fret === 0 ? OPEN_NOTE_X : fretCentreX(layout, fret));
      parts.push(`<circle class="${kind}" cx="${posX}" cy="${posY}" r="4.5"><title>${pitchName(open + fret)}</title></circle>`);
    }
  }
  return parts.join("");
}

export interface PianoLayout {
  width: number;
  height: number;
  low: number;
  high: number;
  keyWidth: number;
}

/** Fill `availableWidth`, or scroll when the keys would get too narrow. */
export function pianoLayout(availableWidth: number, low: number, high: number): PianoLayout {
  const whites = Math.max(1, whiteKeyCount(low, high));
  const keyWidth = Math.max(MIN_WHITE_KEY_WIDTH, availableWidth / whites);
  return { width: Math.round(keyWidth * whites), height: PIANO_HEIGHT, low, high, keyWidth };
}

/** The keyboard, with the sounding pitches lit and the notes of `scale`
 * dotted. Drawn whole on each change: a lit white key must stay under its
 * black neighbours. */
export function pianoSvg(layout: PianoLayout, notes: SoundingNote[], scale: ScaleMarks | null = null): string {
  const lit = new Set(notes.filter((note) => !note.dead).map((note) => note.pitch));
  const parts: string[] = [];
  const blackHeight = round(layout.height * 0.62);
  for (const key of pianoKeys(layout.low, layout.high)) {
    const posX = round(key.left * layout.keyWidth);
    const width = round(key.width * layout.keyWidth);
    const height = key.black ? blackHeight : layout.height;
    const classes = `key ${key.black ? "black" : "white"}${lit.has(key.pitch) ? " lit" : ""}`;
    parts.push(
      `<rect class="${classes}" x="${posX}" y="0" width="${width}" height="${height}">`
        + `<title>${pitchName(key.pitch)}</title></rect>`,
    );
    const dot = scaleClass(scale, key.pitch);
    if (dot) {
      const dotY = round((key.black ? blackHeight : layout.height - 14) - 8);
      parts.push(`<circle class="${dot}" cx="${round(posX + width / 2)}" cy="${dotY}" r="${round(Math.min(4, width / 3))}"/>`);
    }
    if (!key.black && key.pitch % 12 === 0) {
      parts.push(
        `<text class="key-label" x="${round(posX + width / 2)}" y="${layout.height - 6}">${pitchName(key.pitch)}</text>`,
      );
    }
  }
  return parts.join("");
}
