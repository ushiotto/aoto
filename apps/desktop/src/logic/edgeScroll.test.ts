import { expect, test } from "vitest";
import { edgeSpeed, edgeStep } from "./edgeScroll";

const LIST = { top: 100, bottom: 400 };

test("nothing moves away from the edges; near one the list goes that way, faster the closer, and no faster outside", () => {
  expect([128, 250, 372].map((y) => edgeSpeed(y, LIST))).toEqual([0, 0, 0]);
  expect(edgeSpeed(100, { top: 100, bottom: 100 })).toBe(0);
  expect(edgeSpeed(100, LIST)).toBe(-600);
  expect(edgeSpeed(400, LIST)).toBe(600);
  expect(edgeSpeed(-500, LIST)).toBe(-600);
  expect(edgeSpeed(4000, LIST)).toBe(600);
  const down = Array.from({ length: 28 }, (_, at) => edgeSpeed(373 + at, LIST));
  expect(down).toEqual(down.toSorted((a, b) => a - b));
  expect(down[0]).toBeGreaterThan(100);
  expect(down[0]).toBeLessThan(130);
  expect(down.map((speed) => -speed)).toEqual(Array.from({ length: 28 }, (_, at) => edgeSpeed(127 - at, LIST)));
});

test("a list lower than both edges goes to the nearer one", () => {
  expect(edgeSpeed(102, { top: 100, bottom: 120 })).toBeLessThan(0);
  expect(edgeSpeed(118, { top: 100, bottom: 120 })).toBeGreaterThan(0);
});

/** 1 秒を、`frames` 回に分けて進んだ px。 */
function inOneSecond(frames: number, speed: number): number {
  let [sum, rest] = [0, 0];
  for (let at = 0; at < frames; at += 1) {
    const step = edgeStep(speed, 1000 / frames, rest);
    ({ rest } = step);
    sum += step.by;
  }
  return sum;
}

test("the way in one second does not depend on how often the window is drawn", () => {
  for (const speed of [-600, -117, 117, 600])
    for (const frames of [24, 60, 120, 240])
      expect(Math.abs(inOneSecond(frames, speed) - speed)).toBeLessThanOrEqual(1);
});

test("after a long pause the list does not jump, and away from the edge nothing is carried over", () => {
  expect(edgeStep(600, 5000, 0).by).toBe(60);
  expect(edgeStep(0, 16, 0.9)).toEqual({ by: 0, rest: 0 });
});
