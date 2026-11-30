// The instrument panel on alphaTab's own model and tick cache for a real
// file: guards the `TrackLike` / `BeatLike` / `TickCacheLike` shapes.

import { readFileSync } from "node:fs";

import * as alphaTab from "@coderline/alphatab";
import { describe, expect, it } from "vitest";

import { buildHighway, tickToMs } from "./highway";
import { beatsAtTick, instrumentTrack, soundingNotes } from "./instrument";

const DEMO = new URL("../../../test/Demo v5.gp5", import.meta.url);

function loadDemo(): { score: alphaTab.model.Score; settings: alphaTab.Settings } {
  const settings = new alphaTab.Settings();
  const score = alphaTab.importer.ScoreLoader.loadScoreFromBytes(new Uint8Array(readFileSync(DEMO)), settings);
  return { score, settings };
}

describe("instrument panel on Demo v5.gp5", () => {
  const { score, settings } = loadDemo();
  const tracks = score.tracks.map(instrumentTrack);

  it("summarises every track", () => {
    expect(tracks).toHaveLength(score.tracks.length);
    const stringed = tracks.find((track) => track.tuning.length > 0);
    expect(stringed).toBeDefined();
    if (!stringed) return;
    const staff = score.tracks[stringed.index].staves[0];
    expect(stringed.tuning).toEqual([...staff.tuning].reverse());
    expect(stringed.pitchRange).not.toBeNull();
  });

  it("finds sounding notes through the tick cache", () => {
    const midi = new alphaTab.midi.MidiFile();
    const generator = new alphaTab.midi.MidiFileGenerator(
      score,
      settings,
      new alphaTab.midi.AlphaSynthMidiFileHandler(midi),
    );
    generator.generate();
    const cache = generator.tickLookup;
    const target = tracks.find((track) => track.tuning.length > 0 && track.pitchRange);
    expect(target).toBeDefined();
    if (!target) return;

    // The first tick of the track that sounds something.
    let found = null;
    for (let tick = 0; tick < 960 * 64 && !found; tick += 240) {
      const notes = soundingNotes(beatsAtTick(cache, target.index, tick), target.index);
      if (notes.length > 0) found = notes;
    }
    expect(found).not.toBeNull();
    for (const note of found ?? []) {
      expect(note.string).toBeGreaterThanOrEqual(1);
      expect(note.string).toBeLessThanOrEqual(target.tuning.length);
      expect(note.pitch).toBe(target.tuning[note.string - 1] + note.fret);
    }
  });

  it("builds the game highway from the tick cache", () => {
    const midi = new alphaTab.midi.MidiFile();
    const generator = new alphaTab.midi.MidiFileGenerator(
      score,
      settings,
      new alphaTab.midi.AlphaSynthMidiFileHandler(midi),
    );
    generator.generate();
    const cache = generator.tickLookup;
    const target = tracks.find((track) => track.tuning.length > 0 && track.pitchRange);
    if (!target) throw new Error("Demo has no stringed track");

    // Tempo changes are absolute playback ticks, the first at the bar start.
    for (const masterBar of cache.masterBars) {
      expect(masterBar.tempoChanges[0].tick).toBe(masterBar.start);
    }

    const highway = buildHighway(cache, target.index);
    expect(highway.notes.length).toBeGreaterThan(0);
    expect(highway.bars).toHaveLength(cache.masterBars.length);
    for (let index = 1; index < highway.notes.length; index++) {
      expect(highway.notes[index].start).toBeGreaterThanOrEqual(highway.notes[index - 1].start);
    }
    for (const note of highway.notes) {
      expect(note.end).toBeGreaterThan(note.start);
      expect(note.string).toBeGreaterThanOrEqual(1);
    }
    // The last bar starts where the timeline says, at the score's tempo.
    const lastBar = cache.masterBars[cache.masterBars.length - 1];
    expect(highway.bars[highway.bars.length - 1].ms).toBeCloseTo(tickToMs(highway.tempo, lastBar.start));
    expect(highway.tempo[0].bpm).toBe(score.tempo);
  });
});
