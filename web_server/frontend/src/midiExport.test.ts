import { describe, expect, it } from "vitest";

import {
  ByteWriter,
  type MidiEventKind,
  type MidiEventLike,
  midiFileName,
  sectionMarkers,
  splitEvents,
  writeMidiFile,
} from "./midiExport";

/** A fake alphaTab event writing `bytes` (its status and data). */
function event(track: number, tick: number, kind: MidiEventKind, bytes: number[]): MidiEventLike {
  return { track, tick, kind, writeTo: (sink) => sink.write(new Uint8Array(bytes), 0, bytes.length) };
}

const noteOn = (track: number, tick: number, key: number) => event(track, tick, "other", [0x90, key, 100]);
const noteOff = (track: number, tick: number, key: number) => event(track, tick, "note-off", [0x80, key, 0]);
const tempo = (tick: number) => event(0, tick, "conductor", [0xff, 0x51, 3, 0x07, 0xa1, 0x20]);

/** A decoded track: each entry with its absolute tick. */
interface ReadEntry {
  tick: number;
  bytes: number[];
}

/** Reads a whole file back (only what writeMidiFile and the fakes write:
 * meta events and 3-byte channel events). */
function readFile(data: Uint8Array): { format: number; division: number; tracks: ReadEntry[][] } {
  let position = 0;
  const ascii = (count: number) => String.fromCharCode(...data.subarray(position, (position += count)));
  const uint = (count: number) => {
    let value = 0;
    for (let index = 0; index < count; index++) value = value * 256 + data[position++];
    return value;
  };
  const variable = () => {
    let value = 0;
    let byte: number;
    do {
      byte = data[position++];
      value = value * 128 + (byte & 0x7f);
    } while (byte & 0x80);
    return value;
  };
  expect(ascii(4)).toBe("MThd");
  expect(uint(4)).toBe(6);
  const format = uint(2);
  const count = uint(2);
  const division = uint(2);
  const tracks: ReadEntry[][] = [];
  for (let index = 0; index < count; index++) {
    expect(ascii(4)).toBe("MTrk");
    const end = uint(4) + position;
    const entries: ReadEntry[] = [];
    let tick = 0;
    while (position < end) {
      tick += variable();
      const start = position;
      if (data[position] === 0xff) {
        position += 2;
        const length = variable();
        position += length;
      } else {
        position += 3;
      }
      entries.push({ tick, bytes: [...data.subarray(start, position)] });
    }
    expect(position).toBe(end);
    tracks.push(entries);
  }
  expect(position).toBe(data.length);
  return { format, division, tracks };
}

const text = (entry: ReadEntry) => new TextDecoder().decode(new Uint8Array(entry.bytes.slice(3)));

describe("splitEvents", () => {
  it("puts tempo and time signatures in the conductor, the picked tracks in order", () => {
    const events = [tempo(0), noteOn(0, 0, 40), noteOn(1, 0, 60), noteOn(2, 0, 36), noteOff(1, 480, 60)];
    const split = splitEvents(events, [1, 0]);
    expect(split.conductor).toEqual([events[0]]);
    expect(split.tracks).toEqual([[events[2], events[4]], [events[1]]]);
  });

  it("leaves out alphaTab's end-of-track events and unpicked tracks", () => {
    const split = splitEvents([noteOn(0, 0, 40), event(0, 960, "end", [0xff, 0x2f, 0]), noteOn(3, 0, 50)], [0]);
    expect(split.tracks).toHaveLength(1);
    expect(split.tracks[0].map((entry) => entry.kind)).toEqual(["other"]);
  });

  it("writes note-offs before note-ons of the same tick, other ties in order", () => {
    const first = noteOn(0, 0, 60);
    const again = noteOn(0, 480, 60);
    const off = noteOff(0, 480, 60);
    const control = event(0, 480, "other", [0xb0, 7, 100]);
    const split = splitEvents([first, again, control, off], [0]);
    expect(split.tracks[0]).toEqual([first, off, again, control]);
  });

  it("gives an empty list to a picked track without events", () => {
    expect(splitEvents([tempo(0)], [4]).tracks).toEqual([[]]);
  });
});

describe("sectionMarkers", () => {
  it("marks each played bar opening a section, shifted", () => {
    const bars = [
      { start: 0, section: { text: "Intro", marker: "A" } },
      { start: 3840, section: null },
      { start: 7680, section: { text: "  ", marker: "B" } },
      { start: 11520, section: { text: "Intro", marker: "A" } },
      { start: 15360, section: { text: "", marker: "" } },
    ];
    expect(sectionMarkers(bars, 120)).toEqual([
      { tick: 120, text: "Intro" },
      { tick: 7800, text: "B" },
      { tick: 11640, text: "Intro" },
    ]);
  });
});

describe("writeMidiFile", () => {
  it("writes a format 1 file: conductor first, then the named tracks", () => {
    const file = readFile(
      writeMidiFile(960, "Song", [tempo(0)], [{ tick: 1920, text: "Verse" }], [
        { name: "Guitar", events: [noteOn(0, 0, 40), noteOff(0, 960, 40)] },
        { name: "Bass", events: [noteOn(1, 480, 28), noteOff(1, 3840, 28)] },
      ]),
    );
    expect(file.format).toBe(1);
    expect(file.division).toBe(960);
    expect(file.tracks).toHaveLength(3);

    const [conductor, guitar, bass] = file.tracks;
    expect(conductor[0].bytes.slice(0, 2)).toEqual([0xff, 0x03]);
    expect(text(conductor[0])).toBe("Song");
    expect(conductor[1]).toEqual({ tick: 0, bytes: [0xff, 0x51, 3, 0x07, 0xa1, 0x20] });
    expect(conductor[2].tick).toBe(1920);
    expect(conductor[2].bytes.slice(0, 2)).toEqual([0xff, 0x06]);
    expect(text(conductor[2])).toBe("Verse");

    expect(text(guitar[0])).toBe("Guitar");
    expect(guitar.slice(1, 3)).toEqual([
      { tick: 0, bytes: [0x90, 40, 100] },
      { tick: 960, bytes: [0x80, 40, 0] },
    ]);
    expect(text(bass[0])).toBe("Bass");
    expect(bass[1].tick).toBe(480);

    // Every track ends at the last event of the file.
    for (const track of file.tracks) {
      expect(track[track.length - 1]).toEqual({ tick: 3840, bytes: [0xff, 0x2f, 0] });
    }
  });

  it("puts markers after the tempo of their tick", () => {
    const file = readFile(writeMidiFile(960, "Song", [tempo(0)], [{ tick: 0, text: "Intro" }], []));
    expect(file.tracks[0].map((entry) => entry.bytes[1])).toEqual([0x03, 0x51, 0x06, 0x2f]);
  });

  it("writes names as UTF-8", () => {
    const file = readFile(writeMidiFile(960, "Été", [], [], [{ name: "Guitare ♪", events: [] }]));
    expect(text(file.tracks[0][0])).toBe("Été");
    expect(text(file.tracks[1][0])).toBe("Guitare ♪");
  });

  it("writes an empty score as tracks that end at once", () => {
    const file = readFile(writeMidiFile(480, "", [], [], [{ name: "Guitar", events: [] }]));
    expect(file.tracks.map((track) => track.map((entry) => entry.tick))).toEqual([[0, 0], [0, 0]]);
  });
});

describe("ByteWriter", () => {
  it("writes variable-length quantities as the MIDI file format does", () => {
    const cases: [number, number[]][] = [
      [0, [0x00]],
      [0x40, [0x40]],
      [0x7f, [0x7f]],
      [0x80, [0x81, 0x00]],
      [0x2000, [0xc0, 0x00]],
      [0x3fff, [0xff, 0x7f]],
      [0x4000, [0x81, 0x80, 0x00]],
      [0x0fffffff, [0xff, 0xff, 0xff, 0x7f]],
    ];
    for (const [value, bytes] of cases) {
      const writer = new ByteWriter();
      writer.writeVariableInt(value);
      expect([...writer.bytes()], `0x${value.toString(16)}`).toEqual(bytes);
    }
  });

  it("grows past its first buffer and counts what it wrote", () => {
    const writer = new ByteWriter();
    const block = new Uint8Array(1000).fill(7);
    writer.write(block, 0, block.length);
    writer.writeByte(0x1ff);
    expect(writer.bytesWritten).toBe(1001);
    expect(writer.bytes()[999]).toBe(7);
    expect(writer.bytes()[1000]).toBe(0xff);
  });
});

describe("midiFileName", () => {
  it("names the file after the title", () => {
    expect(midiFileName("Hysteria", ["Guitar", "Bass"])).toBe("Hysteria.mid");
  });

  it("adds the track's name for one track", () => {
    expect(midiFileName("Hysteria", ["Bass"])).toBe("Hysteria - Bass.mid");
  });

  it("removes characters a file name can't hold", () => {
    expect(midiFileName('AC/DC: "Back" <in> Black?', ["Lead | Rhythm"])).toBe("AC DC Back in Black - Lead Rhythm.mid");
  });

  it("falls back to 'score' and drops an empty track name", () => {
    expect(midiFileName("  ", ["  "])).toBe("score.mid");
    expect(midiFileName("...", [])).toBe("score.mid");
  });
});
