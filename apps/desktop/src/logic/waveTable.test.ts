import { expect, test } from "vitest";
import { CHOICES } from "../parameters";
import { bentTo, wavePath, wavesOf } from "./waveTable";

const outline = (wt_table: (typeof CHOICES.wt_table)[number], wt_position: number, wt_warp = 0) =>
  wavePath(wavesOf({ wt_table }, []), { wt_position, wt_warp })
    .slice(1, -1)
    .split("L")
    .map((point) => {
      const [x = Number.NaN, y = Number.NaN] = point.split(" ").map(Number);
      return { x, y };
    });
/** 高いほうの線 (左から右)。 */
const drawn = (...own: Parameters<typeof outline>) => outline(...own).slice(0, 129);
const heightsOf = (...own: Parameters<typeof outline>) => drawn(...own).map(({ y }) => y);

test("the first wave of the shapes is a sine that starts and ends in the middle", () => {
  const points = drawn("shapes", 0);
  expect(outline("shapes", 0)).toHaveLength(258);
  const heights = heightsOf("shapes", 0);
  const middle = heights.at(0);
  expect(points.at(0)).toEqual({ x: 0, y: middle });
  expect(points.at(-1)).toEqual({ x: 1000, y: middle });
  expect(Math.abs(Number(middle) - 50)).toBeLessThan(3);
  // 山は 1/4 周期、谷は 3/4 周期 (いちばん端の高さが続くところの、真ん中)。
  const centre = (height: number) => (heights.indexOf(height) + heights.lastIndexOf(height)) / 2;
  expect(Math.abs(centre(Math.min(...heights)) - 32)).toBeLessThan(2);
  expect(Math.abs(centre(Math.max(...heights)) - 96)).toBeLessThan(2);
});

test("a wave too fine for the plot is a band, not a flat line", () => {
  const high = drawn("comb", 1);
  const low = outline("comb", 1).slice(129).toReversed();
  expect(low.map(({ x }) => x)).toEqual(high.map(({ x }) => x));
  const thinnest = Math.min(...low.map(({ y }, index) => y - Number(high[index]?.y)));
  expect(thinnest).toBeGreaterThan(5);
});

test("every table has a picture that changes with the position, up to the very end", () => {
  for (const table of CHOICES.wt_table.filter((name) => name !== "own")) {
    const [start, middle, end] = [0, 0.51, 1].map((position) => JSON.stringify(drawn(table, position)));
    expect(new Set([start, middle, end]).size).toBe(3);
    expect(end).not.toContain("null");
  }
});

test("between two waves the picture is halfway", () => {
  const [low, half, high] = [heightsOf("sync", 6 / 15), heightsOf("sync", 6.5 / 15), heightsOf("sync", 7 / 15)];
  half.forEach((height, index) => {
    expect(height).toBeCloseTo((Number(low[index]) + Number(high[index])) / 2, 1);
  });
});

test("the warp squeezes the first half towards the start and keeps both ends", () => {
  expect([0, 0.25, 0.5, 1].map((phase) => bentTo(phase, 0))).toEqual([0, 0.25, 0.5, 1]);
  expect([0, 1].map((phase) => bentTo(phase, 1))).toEqual([0, 1]);
  expect(bentTo(0.5, 1)).toBeCloseTo(0.01, 9);
  const xs = drawn("shapes", 0.3, 0.8).map(({ x }) => x);
  expect(xs).toEqual(xs.toSorted((a, b) => a - b));
  expect(xs[64]).toBeCloseTo(108, 5);
});

const at = (waves: readonly string[], wt_position: number) => wavePath(waves, { wt_position, wt_warp: 0 });

test("the table of a file is drawn from the picture of the app, and not before it is there", () => {
  expect(at(wavesOf({ wt_table: "own" }, []), 0.5)).toBe("");
  const [low, high] = ["0".repeat(256), "z".repeat(256)];
  const two = wavesOf({ wt_table: "own" }, [low, high]);
  expect([0, 0.5, 1].map((position) => at(two, position).split("L")[0])).toEqual(["M0 100", "M0 50", "M0 0"]);
  // 波形が 1 つなら、どの位置でも同じ絵。
  expect(new Set([0, 0.4, 1].map((position) => at([high], position)))).toEqual(new Set([at([high], 0)]));
  expect(at([high], 1)).toMatch(/^M0 0L/u);
});
