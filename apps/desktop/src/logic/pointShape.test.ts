import { expect, test } from "vitest";
import { curve, HEIGHTS } from "../test/bends";
import { heightIn, HOLD, isLine, LINE, sameShape, shapeWord, split } from "./pointShape";

test("a line is as high as the app plays it, for every bend, both ways", () => {
  expect(HEIGHTS.length).toBeGreaterThan(100);
  for (const { name, app, window } of HEIGHTS) expect(window, name).toBeCloseTo(app, 12);
  expect(HEIGHTS.map(({ bend }) => bend)).toEqual(expect.arrayContaining([-1, 1]));
});

test("a bend up is above the straight line, whether the line rises or falls", () => {
  expect(heightIn(curve(0.5), true, 0.5)).toBeGreaterThan(0.5);
  // 下がる線では、まだあまり進んでいないほうが、上。
  expect(heightIn(curve(0.5), false, 0.5)).toBeLessThan(0.5);
  expect(heightIn(LINE, true, 0.3)).toBe(0.3);
});

test("the two parts of a cut run along the whole", () => {
  for (const { name, bend, sum, gap } of HEIGHTS) {
    expect(sum, name).toBe(bend);
    expect(gap, name).toBeLessThan(1e-9);
  }
  expect(split(HOLD, 0.5)).toEqual([HOLD, HOLD]);
  expect(split(LINE, 0.5)).toEqual([LINE, LINE]);
});

test("shapes are told apart by their bend, and written as in the CLI", () => {
  expect([HOLD, LINE, curve(0.5), undefined].map((own) => isLine(own))).toEqual([false, true, true, false]);
  expect(sameShape(curve(0.5), curve(0.5))).toBe(true);
  expect(sameShape(curve(0.5), LINE)).toBe(false);
  expect(sameShape(HOLD, LINE)).toBe(false);
  expect([HOLD, LINE, curve(-0.25)].map((own) => shapeWord(own))).toEqual(["hold", "linear", "-0.25"]);
});
