import { expect, test } from "vitest";
import { FIRST_CUT } from "./tableCut";
import { dragged, gripOf, placed, rangeOf, stepped, type CutRange } from "./tableRange";

const RANGE: CutRange = { frames: 48_000, rate: 48_000, start: 12_000, end: 36_000 };

test("a range left open is the whole sound, and one beyond the sound ends with it", () => {
  const sound = { frames: 1000, rate: 48_000 };
  expect(rangeOf(FIRST_CUT, sound)).toEqual({ ...sound, start: 0, end: 1000 });
  expect(rangeOf({ ...FIRST_CUT, start: 2000, end: 3000 }, sound)).toEqual({ ...sound, start: 1000, end: 1000 });
});

test("an end never passes the other one, and at the edge of the sound it is open again", () => {
  expect(placed(RANGE, "start", 40_000)).toEqual({ start: 35_999 });
  expect(placed(RANGE, "end", 5)).toEqual({ end: 12_001 });
  expect(placed(RANGE, "start", -5)).toEqual({ start: null });
  expect(placed(RANGE, "end", 99_999)).toEqual({ end: null });
});

test("an arrow moves a hundredth of the sound, finely a thousandth, and at least one frame", () => {
  expect(stepped(RANGE, "start", 1, false)).toEqual({ start: 12_480 });
  expect(stepped(RANGE, "end", -1, true)).toEqual({ end: 35_952 });
  expect(stepped({ ...RANGE, frames: 20, start: 2, end: 9 }, "end", 1, true)).toEqual({ end: 10 });
});

test("a drag follows the pointer across the width of the picture", () => {
  expect(dragged(RANGE, "start", 100, 400)).toEqual({ start: 24_000 });
  expect(dragged(RANGE, "start", 100, 0)).toEqual({ start: 12_000 });
});

test("a grip says its place in time and in frames", () => {
  expect(gripOf(RANGE, "start")).toMatchObject({ name: "切り始め", value: 12_000, most: 48_000 });
  expect(gripOf(RANGE, "end").text).toContain("(36000 フレーム)");
});
