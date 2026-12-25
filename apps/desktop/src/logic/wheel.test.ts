import { expect, test } from "vitest";
import { GESTURE_WINDOW_MS } from "./gesture";
import { NO_REST, wheelStep, type WheelRest } from "./wheel";

const rest = (px: number, at = 0): WheelRest => ({ px, at });

test("a mouse notch is one step, up is more", () => {
  expect(wheelStep(NO_REST, -100, 5)).toEqual({ step: 1, rest: rest(0, 5) });
  expect(wheelStep(NO_REST, 100, 5)).toEqual({ step: -1, rest: rest(0, 5) });
});

test("a trackpad has to add up to a step, and turning back starts over", () => {
  const first = wheelStep(NO_REST, -10, 0);
  expect(first).toEqual({ step: null, rest: rest(-10) });
  expect(wheelStep(first.rest, -10, 0)).toEqual({ step: null, rest: rest(-20) });
  expect(wheelStep(rest(-20), -10, 0)).toEqual({ step: 1, rest: rest(0) });
  expect(wheelStep(rest(-20), 10, 0)).toEqual({ step: null, rest: rest(10) });
});

test("what was left over goes away with the gesture", () => {
  const at = 1000 + GESTURE_WINDOW_MS;
  expect(wheelStep(rest(-20, 1000), -10, at).step).toBe(1);
  expect(wheelStep(rest(-20, 1000), -10, at + 1)).toEqual({ step: null, rest: rest(-10, at + 1) });
});
