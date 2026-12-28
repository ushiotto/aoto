import { expect, test } from "vitest";
import { sketchPath } from "./clipSketch";

test("the small picture of a slot is the played part, in few columns that keep every peak", () => {
  const points = Array.from({ length: 1000 }, (): [number, number] => [0, 0]).with(700, [-1000, 1000]);
  const path = sketchPath(points, 0, 1);
  expect(path.match(/H/gu)?.length).toBeLessThanOrEqual(130);
  expect(path).toContain("V0H");
  expect(sketchPath(points, 0, 0.5)).not.toContain("V0H");
  expect(sketchPath(points, 0.7, 0.701)).toContain("V0H");
  expect(sketchPath([], 0, 1)).toBe("");
  expect(sketchPath(points, 0.5, 0.5)).toBe("");
});
