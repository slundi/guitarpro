// MIDI export (Part 18.1): a Standard MIDI File, format 1, from the events
// alphaTab generates for playback. alphaTab writes each event's bytes; this
// module lays out the file around them: a conductor track (song name, tempo,
// time signatures, section markers) then one named track per picked score
// track, all ending together.
//
// Pure functions only — no DOM, no alphaTab — so they can be unit tested
// with vitest. `main.ts` runs alphaTab's generator and calls them.

/** Where an event's bytes go (the shape of alphaTab's `IWriteable`). */
export interface ByteSink {
  readonly bytesWritten: number;
  writeByte(value: number): void;
  write(data: Uint8Array, offset: number, count: number): void;
}

/** What the file needs of an event. */
export type MidiEventKind =
  /** Tempo or time signature: goes to the conductor track. */
  | "conductor"
  /** Written before the note-ons of the same tick. */
  | "note-off"
  /** alphaTab's end of track: dropped, every track gets its own. */
  | "end"
  | "other";

/** An alphaTab event as the file sees it: its score track, its absolute
 * tick, its kind, and how it writes its bytes (status and data, no delta). */
export interface MidiEventLike {
  track: number;
  tick: number;
  kind: MidiEventKind;
  writeTo(sink: ByteSink): void;
}

/** A marker meta event (a section's name where a pass of it starts). */
export interface MidiMarker {
  tick: number;
  text: string;
}

/** One MIDI track of the file: its name and its events. */
export interface MidiTrackPart {
  name: string;
  events: MidiEventLike[];
}

/** The events split for the file: the conductor's, then each picked
 * track's in the order given. */
export interface SplitEvents {
  conductor: MidiEventLike[];
  tracks: MidiEventLike[][];
}

const META = 0xff;
const META_TEXT_TRACK_NAME = 0x03;
const META_MARKER = 0x06;
const META_END_OF_TRACK = 0x2f;

/** Each event in its place: the conductor events (whatever their track),
 * then the events of `picked` (score track indexes, in file order of the
 * MIDI tracks). alphaTab's own end-of-track events and the tracks not
 * picked are left out. Each list is sorted by tick, note-offs first within a
 * tick, otherwise in the order generated. */
export function splitEvents(events: readonly MidiEventLike[], picked: readonly number[]): SplitEvents {
  const conductor: MidiEventLike[] = [];
  const byTrack = new Map<number, MidiEventLike[]>(picked.map((index) => [index, []]));
  for (const event of events) {
    if (event.kind === "end") continue;
    if (event.kind === "conductor") conductor.push(event);
    else byTrack.get(event.track)?.push(event);
  }
  return {
    conductor: sortEvents(conductor),
    tracks: picked.map((index) => sortEvents(byTrack.get(index) ?? [])),
  };
}

function sortEvents(events: MidiEventLike[]): MidiEventLike[] {
  const rank = (event: MidiEventLike) => (event.kind === "note-off" ? 0 : 1);
  // Array.prototype.sort is stable: same tick and rank keep their order.
  return [...events].sort((left, right) => left.tick - right.tick || rank(left) - rank(right));
}

/** A played bar: where it starts (without the file's shift) and the
 * section it opens, if any. */
export interface PlayedBar {
  start: number;
  section: { text: string; marker: string } | null;
}

/** A marker where each played bar opens a section, so repeated sections are
 * marked on every pass: its text, else its letter. `tickShift` is the
 * file's (grace notes before the first beat). */
export function sectionMarkers(bars: readonly PlayedBar[], tickShift: number): MidiMarker[] {
  const markers: MidiMarker[] = [];
  for (const bar of bars) {
    const text = (bar.section?.text.trim() || bar.section?.marker.trim()) ?? "";
    if (text) markers.push({ tick: bar.start + tickShift, text });
  }
  return markers;
}

/** The whole file: header, conductor track, then `tracks`. Every track ends
 * at the last event's tick. */
export function writeMidiFile(
  division: number,
  title: string,
  conductor: readonly MidiEventLike[],
  markers: readonly MidiMarker[],
  tracks: readonly MidiTrackPart[],
): Uint8Array<ArrayBuffer> {
  const end = lastTick([conductor, ...tracks.map((track) => track.events)], markers);
  const chunks = [
    trackChunk(title, mergeMarkers(conductor, markers), end),
    ...tracks.map((track) => trackChunk(track.name, track.events.map(asEntry), end)),
  ];
  const header = new ByteWriter();
  header.writeAscii("MThd");
  header.writeUint32(6);
  header.writeUint16(1);
  header.writeUint16(chunks.length);
  header.writeUint16(division);
  return concat([header.bytes(), ...chunks]);
}

/** An event or a marker, in the order a track writes them. */
interface Entry {
  tick: number;
  write(sink: ByteWriter): void;
}

function asEntry(event: MidiEventLike): Entry {
  return { tick: event.tick, write: (sink) => event.writeTo(sink) };
}

/** The conductor's events and the markers by tick; at the same tick the
 * tempo and time signature come first. */
function mergeMarkers(conductor: readonly MidiEventLike[], markers: readonly MidiMarker[]): Entry[] {
  const entries: Entry[] = conductor.map(asEntry);
  const sortedMarkers = [...markers].sort((left, right) => left.tick - right.tick);
  for (const marker of sortedMarkers) {
    entries.push({ tick: marker.tick, write: (sink) => sink.writeMeta(META_MARKER, utf8(marker.text)) });
  }
  // Stable: conductor events (added first) stay before markers of their tick.
  return entries.sort((left, right) => left.tick - right.tick);
}

function lastTick(lists: readonly (readonly MidiEventLike[])[], markers: readonly MidiMarker[]): number {
  let end = 0;
  for (const list of lists) for (const event of list) end = Math.max(end, event.tick);
  for (const marker of markers) end = Math.max(end, marker.tick);
  return end;
}

function trackChunk(name: string, entries: readonly Entry[], end: number): Uint8Array {
  const body = new ByteWriter();
  body.writeVariableInt(0);
  body.writeMeta(META_TEXT_TRACK_NAME, utf8(name));
  let previous = 0;
  for (const entry of entries) {
    // Events are sorted; a negative delta can't be written.
    const tick = Math.max(previous, entry.tick);
    body.writeVariableInt(tick - previous);
    entry.write(body);
    previous = tick;
  }
  body.writeVariableInt(Math.max(0, end - previous));
  body.writeMeta(META_END_OF_TRACK, new Uint8Array());
  const data = body.bytes();
  const chunk = new ByteWriter();
  chunk.writeAscii("MTrk");
  chunk.writeUint32(data.length);
  chunk.write(data, 0, data.length);
  return chunk.bytes();
}

function utf8(text: string): Uint8Array {
  return new TextEncoder().encode(text);
}

function concat(parts: readonly Uint8Array[]): Uint8Array<ArrayBuffer> {
  const total = parts.reduce((sum, part) => sum + part.length, 0);
  const out = new Uint8Array(total);
  let offset = 0;
  for (const part of parts) {
    out.set(part, offset);
    offset += part.length;
  }
  return out;
}

/** A growing byte buffer; also the sink alphaTab's events write into. */
export class ByteWriter implements ByteSink {
  private data = new Uint8Array(256);
  private length = 0;

  get bytesWritten(): number {
    return this.length;
  }

  writeByte(value: number): void {
    this.reserve(1);
    this.data[this.length++] = value & 0xff;
  }

  write(data: Uint8Array, offset: number, count: number): void {
    this.reserve(count);
    this.data.set(data.subarray(offset, offset + count), this.length);
    this.length += count;
  }

  writeAscii(text: string): void {
    for (let position = 0; position < text.length; position++) this.writeByte(text.charCodeAt(position));
  }

  writeUint16(value: number): void {
    this.writeByte(value >> 8);
    this.writeByte(value);
  }

  writeUint32(value: number): void {
    this.writeByte(value >>> 24);
    this.writeByte(value >>> 16);
    this.writeByte(value >>> 8);
    this.writeByte(value);
  }

  /** A MIDI variable-length quantity: 7 bits a byte, high bit = more. */
  writeVariableInt(value: number): void {
    const groups = [value & 0x7f];
    let rest = Math.floor(value / 128);
    while (rest > 0) {
      groups.unshift((rest & 0x7f) | 0x80);
      rest = Math.floor(rest / 128);
    }
    for (const group of groups) this.writeByte(group);
  }

  writeMeta(type: number, payload: Uint8Array): void {
    this.writeByte(META);
    this.writeByte(type);
    this.writeVariableInt(payload.length);
    this.write(payload, 0, payload.length);
  }

  bytes(): Uint8Array {
    return this.data.slice(0, this.length);
  }

  private reserve(count: number): void {
    if (this.length + count <= this.data.length) return;
    let size = this.data.length * 2;
    while (size < this.length + count) size *= 2;
    const grown = new Uint8Array(size);
    grown.set(this.data.subarray(0, this.length));
    this.data = grown;
  }
}

/** Characters no file name may hold (Windows' set, which covers the rest). */
const FORBIDDEN = /[\\/:*?"<>|\u0000-\u001f]/g;

function cleanName(text: string): string {
  return text.replace(FORBIDDEN, " ").replace(/\s+/g, " ").trim().replace(/^\.+|\.+$/g, "").trim();
}

/** `{title}.mid`, or `{title} - {track}.mid` for one track; "score" when
 * the title is empty. */
export function midiFileName(title: string, trackNames: readonly string[]): string {
  const stem = cleanName(title) || "score";
  const track = trackNames.length === 1 ? cleanName(trackNames[0]) : "";
  return track ? `${stem} - ${track}.mid` : `${stem}.mid`;
}
