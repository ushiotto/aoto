import { expect, test } from "vitest";
import { dice } from "../test/dice";
import { at, CUTOFF } from "../test/laneFixtures";
import { alongLines } from "./laneShift";
import { shifted, stepped, type Points } from "./lanePoints";
import { scaleOf } from "./laneScale";
import { linesFrom, lineUnder, type Lines } from "./songLines";
import { changing, steady } from "./timed";

const HZ = scaleOf(CUTOFF);
const FOUR = { numerator: 4, denominator: 4 };
/** 線は 0, 4, 8, 11, 14, … (3/4 が 8 拍めから)。 */
const LINES: Lines = { meter: changing(FOUR, [{ start: 8, signature: { numerator: 3, denominator: 4 } }]), bars: 1 };
const on = (...beats: number[]): Points => beats.map((beat) => at(beat, 200));
const one = { first: 0, last: 0 };

const to = (points: Points, beats: number) => alongLines(points, one, { beats }, 100, LINES);

test("a point on a line lands on a line of the other signature, and one beside a line keeps its distance", () => {
  expect([5, 6, 7.2, 10].map((beats) => 4 + to(on(4), beats))).toEqual([8, 11, 11, 14]);
  expect(5 + to(on(5), 5.6)).toBe(12);
  expect(11 + to(on(11), -5)).toBe(8);
});

const step = (beat: number, direction: 1 | -1) => alongLines(on(beat), one, { direction }, 100, LINES);

test("a key moves by the space where the point is", () => {
  expect([step(4, 1), step(8, 1), step(8, -1), step(11, -1), step(0, -1)]).toEqual([4, 3, -4, -3, 0]);
});

test("the neighbours and the ends of the song are not passed", () => {
  const all = on(4, 8, 14);
  const middle = { first: 1, last: 1 };
  expect(alongLines(all, middle, { beats: 50 }, 100, LINES)).toBe(3);
  expect(alongLines(all, middle, { beats: -50 }, 100, LINES)).toBe(0);
  expect(alongLines(on(4), one, { beats: 90 }, 12, LINES)).toBe(7);
  expect(alongLines(on(4), one, { beats: -90 }, 12, LINES)).toBe(-4);
});

/** でたらめな並びの、動かすところと、動く先になれる線。 */
function rolled(seed: number) {
  const roll = dice(seed);
  let beat = 0;
  const points = Array.from({ length: 4 }, () => at((beat += 0.5 + Math.floor(roll() * 24) / 2), 200));
  const span = { first: 1, last: 1 + Math.floor(roll() * 2) };
  const [start = 0, end = 0] = [points[span.first]?.beat, points[span.last]?.beat];
  const [before = 0, after = 0] = [points[span.first - 1]?.beat, points[span.last + 1]?.beat];
  const home = lineUnder(LINES, start);
  const free = linesFrom(LINES, 0, 200)
    .map((line) => line.beat - home)
    .filter((by) => start + by > before && end + by < after);
  const beats = roll() * 60 - 30;
  const nearest = Math.min(...free.map((by) => Math.abs(by - beats)));
  return { points, span, beats, free, nearest };
}

test("of the lines that are free, the point goes to one of the nearest", () => {
  for (let seed = 1; seed <= 2_000; seed += 1) {
    const { points, span, beats, free, nearest } = rolled(seed);
    const by = alongLines(points, span, { beats }, 200, LINES);
    expect(free).toContain(by);
    expect(Math.abs(by - beats)).toBeCloseTo(nearest, 9);
  }
});

const beatsOf = (points: Points | null) => points?.map(({ beat }) => beat);

test("the hand and the keys go along the lines, but not when they move finely or the song has one signature", () => {
  const hand = (fine: boolean, lines: Lines) =>
    beatsOf(shifted(on(4), one, { beats: 6.4, height: 0, step: lines }, 100, fine, HZ));
  expect([hand(false, LINES), hand(true, LINES)]).toEqual([[11], [10.4]]);
  expect(hand(false, { meter: steady(FOUR), bars: 1 })).toEqual([12]);
  expect(beatsOf(stepped(on(8), one, 1, 100, false, LINES))).toEqual([11]);
});
