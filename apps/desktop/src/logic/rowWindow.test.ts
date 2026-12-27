import { expect, test } from "vitest";
import { evenWindow, windowOf } from "./rowWindow";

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

test("rows of one height are found without adding them up, and are the same rows", () => {
  for (const count of [0, 1, 5, 40, 41]) {
    const heights = Array.from({ length: count }, () => 36);
    for (const room of [1, 36, 100, 400, 5000])
      for (let top = 0; top <= count * 36 + 50; top += 7) {
        const quick = evenWindow(count, 36, top, room);
        expect(quick, JSON.stringify({ count, room, top })).toEqual(windowOf(heights, top, room));
      }
  }
  expect(evenWindow(100_000, 36, 1_800_000, 360)).toEqual({
    from: 49_996,
    to: 50_014,
    before: 49_996 * 36,
    after: 49_986 * 36,
  });
});
