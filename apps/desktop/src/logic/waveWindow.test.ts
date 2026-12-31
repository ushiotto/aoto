import { expect, test } from "vitest";
import { present } from "../test/present";
import {
  CLOSEST,
  edgedShare,
  frameAt,
  grainOf,
  isSeen,
  isWhole,
  partOf,
  partSeen,
  revealing,
  seenStretch,
  shareAt,
  slid,
  wholeOf,
  zoomed,
  type WaveWindow,
} from "./waveWindow";

const WHOLE = wholeOf(48_000);
const MIDDLE: WaveWindow = { start: 12_000, end: 24_000, frames: 48_000 };
const widthOf = ({ start, end }: WaveWindow) => end - start;

test("a place and its position in the window are each other's inverse", () => {
  expect([shareAt(MIDDLE, 12_000), shareAt(MIDDLE, 15_000), shareAt(MIDDLE, 48_000)]).toEqual([0, 0.25, 3]);
  expect(frameAt(MIDDLE, shareAt(MIDDLE, 17_321))).toBeCloseTo(17_321);
  expect([edgedShare(MIDDLE, 0), edgedShare(MIDDLE, 15_000), edgedShare(MIDDLE, 48_000)]).toEqual([0, 0.25, 1]);
  expect([isSeen(MIDDLE, 11_999), isSeen(MIDDLE, 12_000), isSeen(MIDDLE, 24_000), isSeen(MIDDLE, 24_001)]).toEqual([
    false,
    true,
    true,
    false,
  ]);
  expect(partSeen(MIDDLE)).toBe(0.25);
});

test("zooming in keeps the place under the pointer, down to the limit, at both ends too", () => {
  for (const share of [0, 0.001, 0.3, 0.5, 0.999, 1]) {
    let seen = WHOLE;
    const under = frameAt(seen, share);
    for (let turn = 0; turn < 60; turn += 1) {
      seen = zoomed(seen, 0.83, share);
      expect(frameAt(seen, share)).toBeCloseTo(under, 5);
    }
    expect(widthOf(seen)).toBeCloseTo(CLOSEST, 6);
    // 限りに着いたら、続けても動かない。
    expect(zoomed(seen, 0.83, 0)).toBe(seen);
  }
});

test("zooming out keeps the place while there is room, and never shows anything outside the sound", () => {
  const seen = zoomed(MIDDLE, 1.5, 0.5);
  expect(seen).toEqual({ start: 9000, end: 27_000, frames: 48_000 });
  expect(zoomed(MIDDLE, 2, 1)).toEqual({ start: 0, end: 24_000, frames: 48_000 });
  expect(zoomed({ start: 40_000, end: 46_000, frames: 48_000 }, 2, 0)).toEqual({
    start: 36_000,
    end: 48_000,
    frames: 48_000,
  });
  expect(isWhole(zoomed(MIDDLE, 9, 0.2))).toBe(true);
  expect([isWhole(WHOLE), isWhole(MIDDLE)]).toEqual([true, false]);
});

test("a sound shorter than the limit cannot be zoomed", () => {
  expect(zoomed(wholeOf(100), 0.5, 0.5)).toEqual(wholeOf(100));
});

test("the window slides by its own width and stops at the ends", () => {
  expect(slid(MIDDLE, 0.5)).toEqual({ start: 18_000, end: 30_000, frames: 48_000 });
  expect(slid(MIDDLE, -9)).toEqual({ start: 0, end: 12_000, frames: 48_000 });
  expect(slid(MIDDLE, 9)).toEqual({ start: 36_000, end: 48_000, frames: 48_000 });
});

test("a place outside comes to the middle, and one that is seen moves nothing", () => {
  expect(revealing(MIDDLE, 13_000)).toBe(MIDDLE);
  expect(revealing(MIDDLE, 30_000)).toEqual({ start: 24_000, end: 36_000, frames: 48_000 });
  expect(revealing(MIDDLE, 0)).toEqual({ start: 0, end: 12_000, frames: 48_000 });
});

test("the picture asked for holds the window, is mostly seen, and stays the same for a small move", () => {
  expect(partOf(WHOLE)).toBeNull();
  expect(partOf(MIDDLE)).toEqual({ start: 10_240, end: 24_576, points: 4096 });
  expect(partOf({ ...MIDDLE, start: 12_100, end: 24_100 })).toEqual(partOf(MIDDLE));
  const frames = 9_000_000;
  for (let width = CLOSEST; width < frames; width *= 1.37) {
    for (const at of [0, 0.123, 0.5, 0.77, 1]) {
      const start = at * (frames - width);
      const part = partOf({ start, end: start + width, frames });
      const { start: from, end: to } = present(part);
      expect(from).toBeLessThanOrEqual(start);
      expect(to).toBeGreaterThanOrEqual(start + width);
      expect(to).toBeLessThanOrEqual(frames);
      expect([from, to].every((place) => Number.isInteger(place))).toBe(true);
      expect(width / (to - from)).toBeGreaterThan(0.66);
    }
  }
});

test("a stretch is cut at the edges of the window, and one outside is not drawn", () => {
  expect(seenStretch(MIDDLE, { from: 0, to: 0.375 })).toEqual({ from: 0, to: 0.5 });
  expect(seenStretch(MIDDLE, { from: 0.375, to: 1 })).toEqual({ from: 0.5, to: 1 });
  expect([seenStretch(MIDDLE, { from: 0, to: 0.2 }), seenStretch(MIDDLE, { from: 0.6, to: 1 })]).toEqual([null, null]);
});

test("the grain is the frames in one point", () => {
  const outline = {
    asset: 1,
    content: { bytes: 1, sha256: "x" },
    onsets: [],
    onsets_left_out: 0,
    hit_before: null,
    last_hit: null,
  };
  const points: [number, number][] = [
    [0, 1],
    [0, 1],
  ];
  expect(grainOf({ ...outline, span: { start: 100, end: 300 }, points })).toBe(100);
  expect(grainOf({ ...outline, span: { start: 0, end: 5 }, points: [] })).toBe(5);
});
