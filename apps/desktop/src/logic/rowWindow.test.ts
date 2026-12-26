import { expect, test } from "vitest";
import { windowOf } from "./rowWindow";

const even = (count: number) => Array.from({ length: count }, () => 30);

test("only the rows in sight are drawn, with a few more on both sides, and the rest keeps its height", () => {
  expect(windowOf(even(2000), 0, 300)).toEqual({ from: 0, to: 14, before: 0, after: 59_580 });
  expect(windowOf(even(2000), 30_000, 300)).toEqual({ from: 996, to: 1014, before: 29_880, after: 29_580 });
  expect(windowOf(even(2000), 59_700, 300)).toEqual({ from: 1986, to: 2000, before: 59_580, after: 0 });
});

test("rows of different heights add up", () => {
  const heights = [...even(10), ...Array.from({ length: 10 }, () => 60)];
  const { from, to, before, after } = windowOf(heights, 420, 120);
  expect([from, to]).toEqual([8, 18]);
  expect(before).toBe(240);
  expect(after).toBe(120);
});

test("a list that became shorter than where it was scrolled to shows its end, and an empty one nothing", () => {
  expect(windowOf(even(3), 30_000, 300)).toEqual({ from: 0, to: 3, before: 0, after: 0 });
  expect(windowOf([], 100, 300)).toEqual({ from: 0, to: 0, before: 0, after: 0 });
});
