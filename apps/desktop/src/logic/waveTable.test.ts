import { expect, test } from "vitest";
import { CHOICES } from "../parameters";
import { bentTo, wavePath } from "./waveTable";

const outline = (wt_table: (typeof CHOICES.wt_table)[number], wt_position: number, wt_warp = 0) =>
  wavePath({ wt_table, wt_position, wt_warp })
    .slice(1, -1)
    .split("L")
    .map((point) => point.split(" ").map(Number));
/** 高いほうの線 (左から右)。 */
const drawn = (...own: Parameters<typeof outline>) => outline(...own).slice(0, 129);

test("the first wave of the shapes is a sine that starts and ends in the middle", () => {
  const points = drawn("shapes", 0);
  expect(outline("shapes", 0)).toHaveLength(258);
  const heights = points.map(([, y = Number.NaN]) => y);
  expect(points.at(0)?.[0]).toBe(0);
  expect(points.at(-1)).toEqual([1000, heights[0]]);
  expect(Math.abs((heights[0] ?? 0) - 50)).toBeLessThan(3);
  // 山は 1/4 周期、谷は 3/4 周期。
  expect(Math.abs(heights.indexOf(Math.min(...heights)) - 32)).toBeLessThan(5);
  expect(Math.abs(heights.indexOf(Math.max(...heights)) - 96)).toBeLessThan(5);
});

test("a wave too fine for the plot is a band, not a flat line", () => {
  const [high = [], low = []] = [outline("comb", 1).slice(0, 129), outline("comb", 1).slice(129).toReversed()];
  high.forEach(([x, y = Number.NaN], index) => {
    expect(low[index]?.[0]).toBe(x);
    expect((low[index]?.[1] ?? Number.NaN) - y).toBeGreaterThan(5);
  });
});

test("every table has a picture that changes with the position, up to the very end", () => {
  for (const table of CHOICES.wt_table) {
    const [start, middle, end] = [0, 0.51, 1].map((position) => JSON.stringify(drawn(table, position)));
    expect(new Set([start, middle, end]).size).toBe(3);
    expect(end).not.toContain("null");
  }
});

test("between two waves the picture is halfway", () => {
  const heights = (position: number) => drawn("sync", position).map(([, y = Number.NaN]) => y);
  const [low, half, high] = [heights(0.4), heights(6.5 / 15), heights(7 / 15)];
  half.forEach((height, index) => {
    expect(height).toBeCloseTo(((low[index] ?? 0) + (high[index] ?? 0)) / 2, 1);
  });
});

test("the warp squeezes the first half towards the start and keeps both ends", () => {
  expect([0, 0.25, 0.5, 1].map((phase) => bentTo(phase, 0))).toEqual([0, 0.25, 0.5, 1]);
  expect([0, 0.5, 1].map((phase) => bentTo(phase, 1))).toEqual([0, 0.01, 1]);
  const xs = drawn("shapes", 0.3, 0.8).map(([x = Number.NaN]) => x);
  expect(xs).toEqual(xs.toSorted((a, b) => a - b));
  expect(xs[64]).toBeCloseTo(108, 5);
});
