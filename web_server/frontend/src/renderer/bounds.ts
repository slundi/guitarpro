// alphaTab's `BoundsLookup` for a score our renderer drew: its playback
// cursor, clicks, loop highlight and scrolling, and our own overlays, all
// read positions from there, so they work the same whoever drew the score.
//
// alphaTab's own beats are walked (they're what it plays and looks up), and
// each is placed by its tick in the bar.

import * as alphaTab from "@coderline/alphatab";
import { type Area, type BarPlace, type StaffPlace, type SystemPlace, around, findNote, tiledRows, xAtTick } from "./places";

const { Bounds, BoundsLookup, StaffSystemBounds, MasterBarBounds, BarBounds, BeatBounds, NoteBounds } = alphaTab.rendering;

/** A grace note's room before its main note, in staff spaces. */
const GRACE_STEP = 1;
/** A beat starts this far before its note heads, in staff spaces. */
const BEAT_LEAD = 0.5;

function boundsOf(area: Area): alphaTab.rendering.Bounds {
  const bounds = new Bounds();
  bounds.x = area.x;
  bounds.y = area.y;
  bounds.w = area.w;
  bounds.h = area.h;
  return bounds;
}

/** alphaTab's staff for each drawn one: a track's first score staff is its
 * first staff, and so is its first tab. A staff of alphaTab's drawn
 * nowhere still gets the track's first place, for its beats to have one. */
function pairStaves(score: alphaTab.model.Score, drawn: readonly StaffPlace[]): Array<{ place: StaffPlace; staff: alphaTab.model.Staff }> {
  const pairs: Array<{ place: StaffPlace; staff: alphaTab.model.Staff }> = [];
  const counts = new Map<string, number>();
  for (const place of drawn) {
    const staves = score.tracks[place.track]?.staves ?? [];
    if (staves.length === 0) continue;
    const key = `${place.track}:${place.tab}`;
    const nth = counts.get(key) ?? 0;
    counts.set(key, nth + 1);
    pairs.push({ place, staff: staves[Math.min(nth, staves.length - 1)] });
  }
  for (const track of new Set(drawn.map((place) => place.track))) {
    const place = drawn.find((one) => one.track === track);
    if (!place) continue;
    for (const staff of score.tracks[track]?.staves ?? []) {
      if (!pairs.some((pair) => pair.staff === staff)) pairs.push({ place, staff });
    }
  }
  return pairs;
}

/** The voices alphaTab plays: those with something, and the first. */
function playedVoices(bar: alphaTab.model.Bar): alphaTab.model.Voice[] {
  return bar.voices.filter((voice, index) => index === 0 || !voice.isEmpty);
}

function beatX(beat: alphaTab.model.Beat, bar: BarPlace, space: number): number {
  const group = beat.graceGroup;
  if (beat.graceType === alphaTab.model.GraceType.None || !group) return xAtTick(bar, beat.displayStart);
  const main = group.beats[group.beats.length - 1]?.nextBeat;
  const mainTick = main && main.voice.bar === beat.voice.bar ? main.displayStart : beat.displayStart;
  const before = group.beats.length - Math.max(0, beat.graceIndex);
  return Math.max(bar.area.x, xAtTick(bar, mainTick) - before * GRACE_STEP * space);
}

/** Adds `voice` beats and notes of a bar's staff; the notes found nowhere
 * go to `lost`. */
function addBeats(
  barBounds: alphaTab.rendering.BarBounds,
  alphaBar: alphaTab.model.Bar,
  bar: BarPlace,
  place: StaffPlace,
  space: number,
  lost: Set<alphaTab.model.Note>,
): void {
  const right = bar.area.x + bar.area.w;
  const notes = bar.notes.filter((note) => note.track === place.track && note.tab === place.tab);
  for (const voice of playedVoices(alphaBar)) {
    const spots = voice.beats.map((beat) => ({ beat, x: beatX(beat, bar, space) }));
    spots.forEach(({ beat, x }, index) => {
      const start = index === 0 ? Math.max(bar.area.x, Math.min(x, x - BEAT_LEAD * space)) : x - BEAT_LEAD * space;
      const next = spots[index + 1];
      const end = next ? Math.max(start, next.x - BEAT_LEAD * space) : Math.max(start, right);
      const beatBounds = new BeatBounds();
      beatBounds.beat = beat;
      beatBounds.onNotesX = x;
      beatBounds.realBounds = boundsOf({ x: start, y: place.area.y, w: end - start, h: place.area.h });
      beatBounds.visualBounds = boundsOf({ x: start, y: place.area.y, w: end - start, h: place.area.h });
      barBounds.addBeat(beatBounds);
      const grace = beat.graceType !== alphaTab.model.GraceType.None;
      const strings = beat.voice.bar.staff.tuning.length;
      for (const note of beat.notes) {
        const found = findNote(notes, {
          tick: beat.displayStart,
          // alphaTab counts strings from the lowest.
          string: note.isStringed && strings > 0 ? strings + 1 - note.string : null,
          fret: note.isStringed ? note.fret : null,
          midi: note.realValue,
          grace,
          percussion: note.isPercussion,
        });
        if (!found) {
          // Grace notes have no place of their own, nor tied ones in a tab.
          const signed = bar.repeats?.includes(place.track) ?? false;
          if (!signed && !grace && !note.isTieDestination) lost.add(note);
          continue;
        }
        const noteBounds = new NoteBounds();
        noteBounds.note = note;
        noteBounds.noteHeadBounds = boundsOf(found.area);
        beatBounds.addNote(noteBounds);
      }
    });
  }
}

export interface ScoreBounds {
  lookup: alphaTab.rendering.BoundsLookup;
  /** Notes alphaTab has and the drawing hasn't: our reader read the file
   * differently (or the page changed the notes). */
  lostNotes: number;
}

/** The lookup for `score` drawn as `systems`, `height` pixels high,
 * `space` pixels a staff space. */
export function buildBounds(
  score: alphaTab.model.Score,
  systems: readonly SystemPlace[],
  height: number,
  space: number,
): ScoreBounds {
  const lookup = new BoundsLookup();
  const lost = new Set<alphaTab.model.Note>();
  const rows = tiledRows(systems, height);
  systems.forEach((system, systemIndex) => {
    const row = rows[systemIndex];
    const lines = around(system.staves.map((staff) => staff.area)) ?? system.area;
    const systemBounds = new StaffSystemBounds();
    systemBounds.realBounds = boundsOf({ ...system.area, ...row });
    systemBounds.visualBounds = boundsOf(system.area);
    lookup.addStaffSystem(systemBounds);
    const pairs = pairStaves(score, system.staves);
    system.bars.forEach((bar, position) => {
      const masterBounds = new MasterBarBounds();
      masterBounds.index = bar.index;
      masterBounds.isFirstOfLine = position === 0;
      const inBar = { x: bar.area.x, w: bar.area.w };
      masterBounds.realBounds = boundsOf({ ...inBar, ...row });
      // The cursor and the played bar's tint: a little past the lines.
      masterBounds.visualBounds = boundsOf({ ...inBar, y: lines.y - space, h: lines.h + 2 * space });
      masterBounds.lineAlignedBounds = boundsOf({ ...inBar, y: lines.y, h: lines.h });
      lookup.addMasterBar(masterBounds);
      for (const { place, staff } of pairs) {
        const alphaBar = staff.bars[bar.index];
        if (!alphaBar) continue;
        const barBounds = new BarBounds();
        barBounds.bar = alphaBar;
        barBounds.realBounds = boundsOf({ ...inBar, y: place.area.y, h: place.area.h });
        barBounds.visualBounds = boundsOf({ ...inBar, y: place.area.y, h: place.area.h });
        masterBounds.addBar(barBounds);
        addBeats(barBounds, alphaBar, bar, place, space, lost);
      }
    });
  });
  lookup.finish();
  return { lookup, lostNotes: lost.size };
}
