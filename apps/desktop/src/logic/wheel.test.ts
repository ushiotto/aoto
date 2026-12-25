import { expect, test } from "vitest";
import { wheelStep } from "./wheel";

test("a mouse notch is one step, up is more", () => {
  expect(wheelStep(0, -100)).toEqual({ step: 1, rest: 0 });
  expect(wheelStep(0, 100)).toEqual({ step: -1, rest: 0 });
});

test("a trackpad has to add up to a step, and turning back starts over", () => {
  const first = wheelStep(0, -10);
  expect(first).toEqual({ step: null, rest: -10 });
  expect(wheelStep(first.rest, -10)).toEqual({ step: null, rest: -20 });
  expect(wheelStep(-20, -10)).toEqual({ step: 1, rest: 0 });
  expect(wheelStep(-20, 10)).toEqual({ step: null, rest: 10 });
});
