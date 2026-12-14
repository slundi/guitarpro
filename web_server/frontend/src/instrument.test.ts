import { describe, expect, it } from "vitest";

import {
  type BeatLike,
  type InstrumentTrack,
  type NoteLike,
  type TickCacheLike,
  type TrackLike,
  FULL_FRETS,
  MIN_FIT_FRETS,
  NOTICE_DRUMS,
  NOTICE_NO_STRINGS,
  NOTICE_NO_TRACK,
  PIANO_FULL,
  beatsAtTick,
  defaultTrack,
  fretCount,
  fretboardLayout,
  fretboardNotesSvg,
  fretboardPassageSvg,
  fretboardScaleSvg,
  fretboardSvg,
  instrumentTrack,
  isBlackKey,
  notesKey,
  notesSummary,
  parseInstrumentPref,
  parseInstrumentRange,
  pianoKeys,
  pianoLayout,
  pianoRange,
  pianoSvg,
  passageTopFret,
  pitchName,
  resolveView,
  scaleMarksKey,
  soundingNotes,
  whiteKeyCount,
} from "./instrument";

// Standard tuning, alphaTab order (top tab line = high E first).
const STANDARD_TOP_FIRST = [64, 59, 55, 50, 45, 40];

function fretted(string: number, fret: number, extra: Partial<NoteLike> = {}): NoteLike {
  const tuningLowFirst = [...STANDARD_TOP_FIRST].reverse();
  return {
    fret,
    string,
    realValue: tuningLowFirst[string - 1] + fret,
    isDead: false,
    isPercussion: false,
    isStringed: true,
    ...extra,
  };
}

function beat(trackIndex: number, notes: NoteLike[], capo = 0): BeatLike {
  return { notes, voice: { bar: { staff: { capo, track: { index: trackIndex } } } } };
}

function guitarTrack(index: number, beats: BeatLike[], capo = 0): TrackLike {
  return {
    index,
    name: `Guitar ${index}`,
    staves: [{ capo, isPercussion: false, tuning: STANDARD_TOP_FIRST, bars: [{ voices: [{ beats }] }] }],
  };
}

function track(overrides: Partial<InstrumentTrack> = {}): InstrumentTrack {
  return {
    index: 0,
    name: "Guitar",
    tuning: [40, 45, 50, 55, 59, 64],
    capo: 0,
    isPercussion: false,
    maxFret: 5,
    pitchRange: [40, 69],
    ...overrides,
  };
}

const PIANO = track({ name: "Piano", tuning: [], maxFret: 0, pitchRange: [48, 76] });
const DRUMS = track({ name: "Drums", tuning: [], isPercussion: true, maxFret: 0, pitchRange: null });

describe("preferences", () => {
  it("parses known values and falls back otherwise", () => {
    expect(parseInstrumentPref("piano")).toBe("piano");
    expect(parseInstrumentPref("auto")).toBe("auto");
    expect(parseInstrumentPref("banjo")).toBe("off");
    expect(parseInstrumentPref(null)).toBe("off");
    expect(parseInstrumentRange("full")).toBe("full");
    expect(parseInstrumentRange("")).toBe("fit");
    expect(parseInstrumentRange(undefined)).toBe("fit");
  });
});

describe("instrumentTrack", () => {
  it("reverses the tuning to lowest string first and measures the track", () => {
    const summary = instrumentTrack(guitarTrack(2, [beat(2, [fretted(1, 3), fretted(6, 12)])], 2));
    expect(summary.index).toBe(2);
    expect(summary.tuning).toEqual([40, 45, 50, 55, 59, 64]);
    expect(summary.capo).toBe(2);
    expect(summary.maxFret).toBe(14);
    expect(summary.pitchRange).toEqual([43, 76]);
  });

  it("ignores dead notes for the pitch range and the frets", () => {
    const summary = instrumentTrack(guitarTrack(0, [beat(0, [fretted(1, 0), fretted(2, 20, { isDead: true })])]));
    expect(summary.maxFret).toBe(0);
    expect(summary.pitchRange).toEqual([40, 40]);
  });

  it("has no pitch range for an empty track", () => {
    const summary = instrumentTrack(guitarTrack(0, []));
    expect(summary.pitchRange).toBeNull();
    expect(summary.maxFret).toBe(0);
  });

  it("drops the tuning of a drum track", () => {
    const drums: TrackLike = {
      index: 1,
      name: "Drums",
      staves: [{ capo: 0, isPercussion: true, tuning: [1, 2, 3], bars: [] }],
    };
    expect(instrumentTrack(drums)).toMatchObject({ tuning: [], isPercussion: true });
  });

  it("copes with a track without staves", () => {
    expect(instrumentTrack({ index: 0, name: "Empty", staves: [] })).toMatchObject({
      tuning: [],
      capo: 0,
      isPercussion: false,
      pitchRange: null,
    });
  });
});

describe("resolveView", () => {
  it("is off when the user says so", () => {
    expect(resolveView("off", track())).toEqual({ view: "off", notice: null });
  });

  it("picks strings or piano in auto", () => {
    expect(resolveView("auto", track())).toEqual({ view: "strings", notice: null });
    expect(resolveView("auto", PIANO)).toEqual({ view: "piano", notice: null });
  });

  it("shows any pitched track on the piano", () => {
    expect(resolveView("piano", track())).toEqual({ view: "piano", notice: null });
  });

  it("explains what it can't draw", () => {
    expect(resolveView("strings", PIANO)).toEqual({ view: "off", notice: NOTICE_NO_STRINGS });
    expect(resolveView("auto", DRUMS)).toEqual({ view: "off", notice: NOTICE_DRUMS });
    expect(resolveView("piano", DRUMS)).toEqual({ view: "off", notice: NOTICE_DRUMS });
    expect(resolveView("piano", null)).toEqual({ view: "off", notice: NOTICE_NO_TRACK });
  });
});

describe("defaultTrack", () => {
  const tracks = [
    track({ ...DRUMS, index: 0 }),
    track({ ...PIANO, index: 1 }),
    track({ index: 2 }),
    track({ index: 3 }),
  ];

  it("prefers a rendered stringed track for strings and auto", () => {
    expect(defaultTrack(tracks, "strings", [0, 1, 2, 3])).toBe(2);
    expect(defaultTrack(tracks, "auto", [0, 1, 3])).toBe(3);
  });

  it("takes the first rendered pitched track for the piano", () => {
    expect(defaultTrack(tracks, "piano", [0, 1, 2, 3])).toBe(1);
  });

  it("falls back to a rendered pitched track, then any pitched track", () => {
    expect(defaultTrack(tracks, "strings", [0, 1])).toBe(1);
    expect(defaultTrack(tracks, "piano", [0])).toBe(1);
  });

  it("is null for a drums-only score", () => {
    expect(defaultTrack([DRUMS], "auto", [0])).toBeNull();
    expect(defaultTrack([], "auto", [])).toBeNull();
  });
});

describe("soundingNotes", () => {
  it("keeps the track's notes, capo added, lowest pitch first", () => {
    const beats = [
      beat(0, [fretted(6, 0), fretted(1, 3)], 2),
      beat(1, [fretted(3, 5)]),
    ];
    expect(soundingNotes(beats, 0)).toEqual([
      { string: 1, fret: 5, pitch: 43, dead: false },
      { string: 6, fret: 2, pitch: 64, dead: false },
    ]);
  });

  it("drops duplicates from several voices and percussion notes", () => {
    const beats = [
      beat(0, [fretted(2, 2)]),
      beat(0, [fretted(2, 2), { ...fretted(1, 0), isPercussion: true }]),
    ];
    expect(soundingNotes(beats, 0)).toHaveLength(1);
  });

  it("places non-stringed notes by pitch only", () => {
    const pianoNote: NoteLike = { fret: 0, string: 0, realValue: 60, isDead: false, isPercussion: false, isStringed: false };
    expect(soundingNotes([beat(0, [pianoNote])], 0)).toEqual([{ string: 0, fret: 0, pitch: 60, dead: false }]);
  });

  it("keys equal sets equally", () => {
    const first = soundingNotes([beat(0, [fretted(1, 0), fretted(2, 2)])], 0);
    const second = soundingNotes([beat(0, [fretted(2, 2)]), beat(0, [fretted(1, 0)])], 0);
    expect(notesKey(first)).toBe(notesKey(second));
    expect(notesKey(first)).not.toBe(notesKey(soundingNotes([beat(0, [fretted(1, 1)])], 0)));
    expect(notesKey([])).toBe("");
  });
});

describe("beatsAtTick", () => {
  it("asks the cache for the one track and returns its highlighted beats", () => {
    const sounding = beat(3, [fretted(1, 0)]);
    let asked: { tracks: number[]; tick: number } | null = null;
    const cache: TickCacheLike = {
      findBeat(tracks, tick) {
        asked = { tracks: [...tracks], tick };
        return { beatLookup: { highlightedBeats: [{ beat: sounding }] } };
      },
    };
    expect(beatsAtTick(cache, 3, 1920)).toEqual([sounding]);
    expect(asked).toEqual({ tracks: [3], tick: 1920 });
  });

  it("is empty without a cache or a beat", () => {
    expect(beatsAtTick(null, 0, 0)).toEqual([]);
    expect(beatsAtTick({ findBeat: () => null }, 0, 0)).toEqual([]);
  });
});

describe("names", () => {
  it("names pitches in scientific notation", () => {
    expect(pitchName(60)).toBe("C4");
    expect(pitchName(40)).toBe("E2");
    expect(pitchName(21)).toBe("A0");
    expect(pitchName(66)).toBe("F♯4");
  });

  it("summarises the sounding notes", () => {
    expect(notesSummary([
      { string: 1, fret: 0, pitch: 40, dead: false },
      { string: 2, fret: 0, pitch: 45, dead: true },
    ])).toBe("E2 ×");
    expect(notesSummary([])).toBe("");
  });
});

describe("ranges", () => {
  it("fits the frets to the track with a 12-fret minimum", () => {
    expect(fretCount("fit", track({ maxFret: 3 }))).toBe(MIN_FIT_FRETS);
    expect(fretCount("fit", track({ maxFret: 17 }))).toBe(18);
  });

  it("draws 24 frets in full, more when the track needs them", () => {
    expect(fretCount("full", track({ maxFret: 3 }))).toBe(FULL_FRETS);
    expect(fretCount("full", track({ maxFret: 27 }))).toBe(27);
  });

  it("fits the keyboard to whole octaves around the track", () => {
    expect(pianoRange("fit", track({ pitchRange: [40, 69] }))).toEqual([36, 71]);
  });

  it("grows a narrow fit to two octaves towards C4", () => {
    expect(pianoRange("fit", track({ pitchRange: [40, 45] }))).toEqual([36, 59]);
    expect(pianoRange("fit", track({ pitchRange: [84, 86] }))).toEqual([72, 95]);
    expect(pianoRange("fit", track({ pitchRange: null }))).toEqual([48, 71]);
  });

  it("draws the 88 keys in full, widened for notes outside them", () => {
    expect(pianoRange("full", track())).toEqual(PIANO_FULL);
    expect(pianoRange("full", track({ pitchRange: null }))).toEqual(PIANO_FULL);
    expect(pianoRange("full", track({ pitchRange: [16, 110] }))).toEqual([12, 119]);
  });

  it("stays within MIDI", () => {
    expect(pianoRange("fit", track({ pitchRange: [0, 127] }))).toEqual([0, 127]);
  });
});

describe("piano geometry", () => {
  it("knows the black keys", () => {
    expect([60, 61, 62, 63, 64, 65, 66].map(isBlackKey)).toEqual([false, true, false, true, false, false, true]);
  });

  it("lays out white keys first, black keys straddling them", () => {
    const keys = pianoKeys(60, 64);
    expect(keys.map((key) => key.pitch)).toEqual([60, 62, 64, 61, 63]);
    expect(keys.find((key) => key.pitch === 62)?.left).toBe(1);
    expect(keys.find((key) => key.pitch === 61)?.left).toBeCloseTo(0.7);
    expect(whiteKeyCount(...PIANO_FULL)).toBe(52);
  });

  it("fills the width or keeps keys readable", () => {
    expect(pianoLayout(520, 21, 108).keyWidth).toBe(12);
    expect(pianoLayout(1040, 21, 108)).toMatchObject({ keyWidth: 20, width: 1040 });
  });

  it("lights the sounding keys, not dead notes", () => {
    const svg = pianoSvg(pianoLayout(700, 48, 71), [
      { string: 0, fret: 0, pitch: 60, dead: false },
      { string: 0, fret: 0, pitch: 62, dead: true },
    ]);
    // C4 is the 8th white key from C3, 50 px each.
    expect(svg).toContain('class="key white lit" x="350"');
    expect(svg.match(/ lit"/g)).toHaveLength(1);
    expect(svg).toContain(">C4</text>");
    expect(svg).toContain("<title>C♯3</title>");
  });
});

describe("fretboard geometry", () => {
  it("fills the width or keeps frets readable", () => {
    expect(fretboardLayout(400, 6, 24).fretWidth).toBe(22);
    const wide = fretboardLayout(1248, 6, 24);
    expect(wide.fretWidth).toBe(50);
    expect(wide.width).toBe(1248);
    expect(wide.height).toBe(12 + 24 + 18 * 5);
  });

  it("draws strings, frets, string names, inlays and the capo", () => {
    const layout = fretboardLayout(1248, 6, 24);
    const svg = fretboardSvg(layout, track({ capo: 2 }));
    expect(svg.match(/class="string"/g)).toHaveLength(6);
    expect(svg.match(/class="fret"/g)).toHaveLength(24);
    expect(svg.match(/class="inlay"/g)).toHaveLength(12);
    expect(svg).toContain('class="capo"');
    expect(svg.match(/class="string-name"[^>]*>E</g)).toHaveLength(2);
  });

  it("has no capo without one", () => {
    expect(fretboardSvg(fretboardLayout(800, 6, 12), track())).not.toContain("capo");
  });

  it("puts each note on its string and fret", () => {
    const layout = fretboardLayout(1248, 6, 24);
    const svg = fretboardNotesSvg(layout, [
      { string: 1, fret: 0, pitch: 40, dead: false },
      { string: 6, fret: 3, pitch: 67, dead: false },
      { string: 3, fret: 5, pitch: 55, dead: true },
    ]);
    expect(svg).toContain('<g class="note open"><title>E2</title><circle cx="28" cy="102"');
    expect(svg).toContain('<g class="note fretted"><title>G4</title><circle cx="163" cy="12"');
    expect(svg).toContain('<g class="note dead">');
    expect(svg).toContain(">×</text>");
  });

  it("skips notes the neck can't show", () => {
    const layout = fretboardLayout(800, 6, 12);
    expect(fretboardNotesSvg(layout, [
      { string: 7, fret: 1, pitch: 40, dead: false },
      { string: 1, fret: 13, pitch: 53, dead: false },
      { string: 0, fret: 0, pitch: 60, dead: false },
    ])).toBe("");
  });
});

describe("scale marks", () => {
  const aMinorPentatonic = { root: 9, pitchClasses: [9, 0, 2, 4, 7] };

  it("dots every place of the scale on the neck, the root marked", () => {
    const layout = fretboardLayout(1248, 6, 12);
    const svg = fretboardScaleSvg(layout, track(), aMinorPentatonic);
    // Low E string, frets 0–12: E G A C D E at 0 3 5 8 10 12.
    expect(svg.match(/cy="102"/g)).toHaveLength(6);
    // A on the low E string (fret 5) and the open A string are roots.
    expect(svg).toContain('<circle class="scale-dot root" cx="488" cy="102" r="4.5"><title>A2</title>');
    expect(svg).toContain('<circle class="scale-dot root" cx="28" cy="84" r="4.5"><title>A2</title>');
    expect(svg.match(/scale-dot root/g)).toHaveLength(7);
    expect(fretboardScaleSvg(layout, track(), null)).toBe("");
  });

  it("starts at the capo", () => {
    const layout = fretboardLayout(1248, 6, 12);
    const svg = fretboardScaleSvg(layout, track({ capo: 3 }), aMinorPentatonic);
    expect(svg).not.toContain('cx="28"');
    expect(svg).not.toContain(`cx="${38 + 1.5 * 100}"`);
  });

  it("dots the keys of the scale on the piano", () => {
    const svg = pianoSvg(pianoLayout(700, 48, 59), [], aMinorPentatonic);
    expect(svg.match(/class="scale-dot( root)?"/g)).toHaveLength(5);
    expect(svg.match(/class="scale-dot root"/g)).toHaveLength(1);
    expect(pianoSvg(pianoLayout(700, 48, 59), [])).not.toContain("scale-dot");
  });

  it("keys the marks for redraws", () => {
    expect(scaleMarksKey(null)).toBe("");
    expect(scaleMarksKey(aMinorPentatonic)).toBe("9:9.0.2.4.7");
  });
});

describe("a passage previewed (Other positions)", () => {
  it("labels each spot with its finger, once", () => {
    const layout = fretboardLayout(1248, 6, 24);
    const svg = fretboardPassageSvg(layout, [
      { string: 1, fret: 0, pitch: 40, finger: 0 },
      { string: 6, fret: 3, pitch: 67, finger: 2 },
      { string: 6, fret: 3, pitch: 67, finger: 2 },
    ]);
    expect(svg.match(/<g /g)).toHaveLength(2);
    expect(svg).toContain('<g class="note open preview"><title>E2</title>');
    expect(svg).toContain('<g class="note fretted preview"><title>G4</title><circle cx="163" cy="12" r="7.5"/><text x="163" y="15.5">2</text>');
  });

  it("joins the fingers of a spot played with several", () => {
    const layout = fretboardLayout(1248, 6, 24);
    const svg = fretboardPassageSvg(layout, [
      { string: 2, fret: 5, pitch: 50, finger: 3 },
      { string: 2, fret: 5, pitch: 50, finger: 1 },
    ]);
    expect(svg).toContain('r="9.5"');
    expect(svg).toContain(">1/3</text>");
  });

  it("skips notes the neck can't show and finds the highest fret", () => {
    const layout = fretboardLayout(800, 6, 12);
    const notes = [{ string: 1, fret: 15, pitch: 55, finger: 1 }, { string: 2, fret: 3, pitch: 48, finger: 3 }];
    expect(fretboardPassageSvg(layout, notes).match(/<g /g)).toHaveLength(1);
    expect(passageTopFret(notes)).toBe(15);
    expect(passageTopFret([])).toBe(0);
  });
});
