import { expect, test } from "vitest";
import type { SampleOutline } from "../types";
import { band, isIn, pictureOf, rule } from "./waveDrawing";
import { outlinePath, peakOf, samplePath } from "./waveform";
import { wholeOf, type WaveWindow } from "./waveWindow";

const SEEN: WaveWindow = { start: 12_000, end: 24_000, frames: 48_000 };
const outline = (start: number, end: number, points: [number, number][]): SampleOutline => ({
  asset: 1,
  content: { bytes: 1, sha256: "x" },
  span: { start, end },
  points,
  onsets: [],
  onsets_left_out: 0,
  hit_before: null,
  last_hit: null,
});

test("lines and bands are placed in the window", () => {
  expect(rule(SEEN, 0.375)).toEqual({ x1: 500, x2: 500, y1: 0, y2: 100 });
  expect(band(SEEN, { from: 0, to: 0.375 })).toEqual({ x: 0, width: 500 });
  expect([isIn(SEEN, 0.2), isIn(SEEN, 0.3), isIn(SEEN, 0.6)]).toEqual([false, true, false]);
  expect([band(SEEN, { from: 0.9, to: 1 }), band(SEEN, null)]).toEqual([null, null]);
});

const LOUD: [number, number][] = [[-65_536, 65_536]];
const STEPS: [number, number][] = [
  [-100, 100],
  [-200, 200],
  [-300, 300],
  [-400, 400],
];

test("only the points that are seen are drawn, and the ones at the edges are cut there", () => {
  const whole = outline(0, 48_000, STEPS);
  expect(pictureOf(null, null, SEEN)).toBe("");
  expect(pictureOf(whole, null, wholeOf(48_000))).toBe(outlinePath(STEPS));
  // 見ているのは、4 点のうちの 2 点め。
  expect(pictureOf(whole, null, SEEN)).toBe(outlinePath(STEPS.slice(1, 2), peakOf(STEPS)));
  const half = { start: 6000, end: 18_000, frames: 48_000 };
  expect(pictureOf(whole, null, half)).toBe(outlinePath(STEPS.slice(0, 2), 1));
});

test("the closer picture keeps the height of the whole", () => {
  const whole = outline(0, 48_000, LOUD);
  expect(pictureOf(whole, outline(12_000, 24_000, STEPS), SEEN)).toBe(outlinePath(STEPS, peakOf(LOUD)));
  expect(pictureOf(null, outline(12_000, 24_000, STEPS), SEEN)).toBe(outlinePath(STEPS));
});

const line = (...placed: [at: number, value: number][]) =>
  samplePath(
    placed.map(([share, value]) => ({ at: share, point: [-value, value] })),
    1,
  );

test("samples are joined when each has a point, and the line is cut where the window ends", () => {
  const part = outline(100, 104, STEPS);
  const at = (from: number, to: number) => pictureOf(null, part, { start: from, end: to, frames: 48_000 });
  expect(at(100, 104)).toBe(line([0, 100], [0.25, 200], [0.5, 300], [0.75, 400]));
  expect(at(101, 103)).toBe(line([0, 200], [0.5, 300], [1, 400]));
  expect(at(100.5, 102.5)).toBe(line([0, 150], [0.25, 200], [0.75, 300], [1, 350]));
  expect(at(101.25, 101.75)).toBe(line([0, 225], [1, 275]));
});
