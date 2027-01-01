import { expect, test } from "vitest";
import { at } from "../test/laneFixtures";
import { bendEdit, bentBy, bentStep, canBend, isAgain, lineThrough, straightened } from "./laneBend";

const POINTS = [at(0, 200, { curve: 0.9 }), at(1, 800), at(2, 400, "hold"), at(3, 600)];
const shapes = (points: readonly { shape: unknown }[]) => points.map(({ shape }) => shape);

test("only a line that goes on to another point can be bent", () => {
  expect(POINTS.map((_, index) => canBend(POINTS, index))).toEqual([true, true, false, false]);
  expect([-1, 0, 0.5, 1, 1.5, 2.5, 3, 9].map((beat) => lineThrough(POINTS, beat))).toEqual([
    null,
    0,
    0,
    1,
    1,
    null,
    null,
    null,
  ]);
  expect(POINTS.map((_, index) => bendEdit(POINTS, index))).toEqual(["90", "0", null, null]);
});

test("several lines bend by the same amount from their own bends, each to its own end, and come back", () => {
  const all = { first: 0, last: 3 };
  expect(shapes(bentBy(POINTS, all, 0.3))).toEqual([{ curve: 1 }, { curve: 0.3 }, "hold", "linear"]);
  expect(shapes(bentBy(POINTS, all, -0.3))).toEqual([{ curve: 0.6 }, { curve: -0.3 }, "hold", "linear"]);
  expect(bentBy(POINTS, all, 0)).toBe(POINTS);
  expect(bentBy(POINTS, all, 0.004)).toBe(POINTS);
});

test("a key bends by 5 %, finely by 1 %, and keeps the digits a cut has left", () => {
  const cut = [at(0, 200, { curve: 0.375 }), at(1, 800)];
  const one = { first: 0, last: 0 };
  expect(shapes(bentStep(cut, one, 1, false))[0]).toEqual({ curve: 0.425 });
  expect(shapes(bentStep(cut, one, -1, true))[0]).toEqual({ curve: 0.365 });
  expect(shapes(bentStep([at(0, 1, { curve: 0.05 }), at(1, 2)], one, -1, false))[0]).toBe("linear");
  expect(shapes(straightened(cut, 0))).toEqual(["linear", "linear"]);
});

test("a second press is one on the same line, at the same place, soon after", () => {
  const first = { grip: 1, x: 10, y: 20, time: 1000 };
  expect(isAgain(first, { ...first, time: 1300 })).toBe(true);
  expect(isAgain(null, first)).toBe(false);
  for (const other of [{ grip: 2 }, { x: 30 }, { time: 1500 }])
    expect(isAgain(first, { ...first, time: 1300, ...other })).toBe(false);
});
