import { expect, test } from "vitest";
import { dice } from "../test/dice";
import { project, track } from "../test/fixtures";
import type { PlacementSummary, Project } from "../types";
import { headLeft, marksIn, roughBeat, sightIn, songEnd, songTracks, spanIn, wordsAt, rowFrom } from "./songSight";
import { barOf, gapAt, linesIn, NARROWEST } from "./songLines";
import { songProject } from "../test/songTracks";
import { steady } from "./timed";

const FOUR = steady({ numerator: 4, denominator: 4 });
const EMPTY = project({ tracks: [] });
const placement = (start: number, end: number): PlacementSummary => ({
  start,
  end,
  offset: 0,
  fade_in: 0,
  fade_out: 0,
  clip: { id: 1, changed_at: 0, name: "A", length_beats: 4, notes: 1 },
});
const until = (end: number): Project => ({
  ...EMPTY,
  tracks: [{ ...track(), song: { at: 1, placements: [placement(0, 1), placement(8, end)] } }],
});

test("the whole song ends at a bar, after the last placement or the loop that is on", () => {
  expect(barOf({ numerator: 7, denominator: 8 })).toBe(3.5);
  expect(songEnd(EMPTY)).toBe(32);
  expect(songEnd(until(61))).toBe(64);
  const loop = (enabled: boolean): Project => ({
    ...until(61),
    transport: { ...EMPTY.transport, loop: { start: 90, end: 97, enabled } },
  });
  expect([songEnd(loop(false)), songEnd(loop(true))]).toEqual([64, 100]);
});

test("the sight is the whole song until it is moved, and stays inside when the song gets shorter", () => {
  expect(sightIn(null, 64)).toEqual({ start: 0, end: 64 });
  const seen = { start: 40, end: 56 };
  expect(sightIn(seen, 64)).toBe(seen);
  expect(sightIn(seen, 48)).toEqual({ start: 32, end: 48 });
  expect(sightIn(seen, 8)).toEqual({ start: 0, end: 8 });
});

test("marks are beats when there is room, else bars, else every 2, 4, 8 bars", () => {
  expect(marksIn({ start: 2, end: 6 }, 400, FOUR)).toEqual([
    { beat: 2, bar: null, left: 0, fits: true },
    { beat: 3, bar: null, left: 100, fits: true },
    { beat: 4, bar: 2, left: 200, fits: true },
    { beat: 5, bar: null, left: 300, fits: true },
  ]);
  expect(marksIn({ start: 0, end: 16 }, 400, FOUR).map(({ bar }) => bar)).toEqual([1, 2, 3, 4]);
  expect(marksIn({ start: 0, end: 64 }, 400, FOUR).map(({ bar }) => bar)).toEqual([1, 3, 5, 7, 9, 11, 13, 15]);
  expect(marksIn({ start: 0, end: 64 }, 0, FOUR)).toEqual([]);
});

test("marks are never closer than their labels need, whatever the zoom and the signature", () => {
  for (let seed = 1; seed <= 300; seed += 1) {
    const roll = dice(seed);
    const [start, length, width] = [roll() * 1000, 0.5 + roll() * 20_000, 300 + roll() * 2000];
    const seen = { start, end: start + length };
    const signature = { numerator: 1 + Math.floor(roll() * 12), denominator: 2 ** Math.floor(roll() * 5) };
    const step = gapAt(linesIn(seen, width, steady(signature)), start);
    expect((step / length) * width).toBeGreaterThanOrEqual(NARROWEST - 1e-6);
    const marks = marksIn(seen, width, steady(signature));
    expect(marks.length).toBeLessThanOrEqual(width / NARROWEST + 1);
    for (const { beat, fits } of marks) {
      expect(beat).toBeGreaterThanOrEqual(start);
      expect(beat).toBeLessThan(seen.end);
      expect(fits).toBe((1 - (beat - start) / length) * width >= NARROWEST);
    }
  }
});

test("a span is cut at the edges, and the playhead outside the sight has no place", () => {
  const seen = { start: 8, end: 16 };
  expect(spanIn(seen, 400, 4, 12)).toEqual({ left: 0, width: 200 });
  expect(spanIn(seen, 400, 12, 40)).toEqual({ left: 200, width: 200 });
  expect([spanIn(seen, 400, 0, 8), spanIn(seen, 400, 16, 20)]).toEqual([null, null]);
  expect([headLeft(seen, 400, 7.9), headLeft(seen, 400, 10), headLeft(seen, 400, 16.1)]).toEqual(["", "100.0px", ""]);
  expect(roughBeat(12.4)).toBe("12");
});

test("only tracks that can hold placements have a row, with their own number", () => {
  const tracks = [
    track({ id: 1, role: "group" }),
    track({ id: 2 }),
    track({ id: 3, role: "return" }),
    track({ id: 4, role: "audio" }),
  ];
  expect(songTracks({ ...EMPTY, tracks }).map(({ track: { id }, number }) => [id, number])).toEqual([
    [2, 2],
    [4, 4],
  ]);
});

test("words go under the row, or over it at the lower edge, and stay inside on both sides", () => {
  const at = { row: 2, low: false };
  expect(wordsAt(at, { left: 100, width: 200 }, 800)).toEqual({ top: 112, left: "calc(var(--song-head-w) + 100px)" });
  expect(wordsAt(at, { left: 500, width: 200 }, 800)).toEqual({ top: 112, right: 100 });
  expect(wordsAt({ row: 2, low: true }, null, 800)).toEqual({ top: 84, left: "calc(var(--song-head-w) + 0px)" });
});

const ROWS = songProject([], []);
test("rows are counted from the one it was taken from; outside them it stays on its own", () => {
  expect([0, 1, 2, 3, -1].map((rows) => rowFrom(ROWS, 10, rows))).toEqual([10, 11, 99, 10, 10]);
  expect(rowFrom(ROWS, 11, -1)).toBe(10);
});
