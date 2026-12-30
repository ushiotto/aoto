import { expect, test } from "vitest";
import { BREAK } from "../test/clipFixtures";
import { grabbed, heldLines } from "../test/sliceLinesFixture";
import {
  dragLine,
  grabLine,
  hopLine,
  isMovable,
  lineMarks,
  linesPath,
  middleOf,
  neighbourLine,
  pressLines,
  sliceRow,
  stepLine,
  type SliceRow,
} from "./sliceStrip";

/** 1 px が 100 フレーム。 */
const BOX = { x: 0, width: 480 };
const HELD = heldLines([0, 6000, 30_000]);
const ROW: SliceRow = {
  held: HELD,
  source: BREAK.source,
  seen: { start: 0, end: 48_000, frames: 48_000 },
  hits: [6000, 12_000, 30_000, 42_000],
  known: { start: 0, end: 48_000 },
};

test("there is a row only with lines", () => {
  const picture = { outline: null, part: null, seen: ROW.seen };
  expect(sliceRow(null, BREAK.source, picture)).toBeNull();
  expect(sliceRow(HELD, BREAK.source, picture)).toMatchObject({ held: HELD, hits: [] });
});

test("a press takes the line under it, or adds one on the hit nearby", () => {
  const press = (x: number, free = false) => pressLines(ROW, x, BOX, free);
  expect([press(63), press(117), press(117, true), press(200)]).toEqual([
    { index: 1 },
    { frame: 12_000 },
    { frame: 11_700 },
    { frame: 20_000 },
  ]);
  expect(pressLines(ROW, 10, { x: 0, width: 0 }, false)).toBeNull();
});

test("a press outside of what can be cut adds nothing", () => {
  const row = { ...ROW, held: { ...HELD, room: { start: 0, end: 40_000 } } };
  expect([pressLines(row, 420, BOX, false), pressLines(row, 399, BOX, true)]).toEqual([null, { frame: 39_900 }]);
});

test("a line is dragged between its neighbours, onto a hit nearby, and a small move is none", () => {
  const grab = grabbed(ROW, 1, 60);
  const at = (x: number, free = false) => dragLine(grab, ROW, x, BOX, free);
  expect([at(62).to, at(118).to, at(118).onHit, at(118, true).to, at(400, true).to]).toEqual([
    6000,
    12_000,
    true,
    11_800,
    29_999,
  ]);
  expect(grabLine(ROW, 0, 0), "いつも切れるところ").toBeNull();
});

test("arrows step by time and hop from hit to hit, up to the neighbour", () => {
  expect([stepLine(ROW, 1, 1, false), stepLine(ROW, 1, -1, true), stepLine(ROW, 0, 1, false)]).toEqual([
    6480,
    5952,
    null,
  ]);
  expect([hopLine(ROW, 1, 1), hopLine(ROW, 1, -1), hopLine(ROW, 2, 1)]).toEqual([12_000, null, 42_000]);
  expect(hopLine({ ...ROW, known: { start: 0, end: 100 } }, 1, 1), "頭の分からないところ").toBeNull();
});

test("the choice goes from line to line and stops at the ends", () => {
  expect([null, 0, 2].map((index) => neighbourLine(HELD, index, 1))).toEqual([0, 1, 2]);
  expect([null, 2, 0].map((index) => neighbourLine(HELD, index, -1))).toEqual([2, 1, 0]);
  expect([middleOf(HELD, null), middleOf(HELD, 2), middleOf(heldLines([0, 1]), 0)]).toEqual([3000, 39_000, null]);
  expect([0, 1, 9].map((index) => isMovable(HELD.lines[index]))).toEqual([false, true, false]);
});

test("the picture and what is read out hold only the lines in sight", () => {
  expect([linesPath(ROW, true, 10), linesPath(ROW, false, 100)]).toEqual(["M0.00 0v10", "M125.00 0v100M625.00 0v100"]);
  const near = { ...ROW, seen: { start: 24_000, end: 48_000, frames: 48_000 } };
  expect(lineMarks(near, 2)).toEqual([{ number: 3, chosen: true, left: "25%", label: "3 枚め、625 ms から" }]);
  expect(lineMarks(ROW, null)[0]?.label).toBe("1 枚め、0 ms から (動かせない)");
  const many = { ...ROW, held: heldLines(Array.from({ length: 300 }, (_, line) => line * 100)) };
  expect(lineMarks(many, 200).filter(({ chosen }) => chosen)).toHaveLength(1);
  expect(lineMarks(many, 200)).toHaveLength(64);
});
