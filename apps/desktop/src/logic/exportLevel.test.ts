import { expect, test } from "vitest";
import { aimed, aimsNote, aimsOrder, FIRST_AIMS, parseTarget } from "./exportLevel";

test("only the chosen levels go into the order, each with its own number", () => {
  expect(aimsOrder(FIRST_AIMS)).toEqual({});
  const loud = aimed(FIRST_AIMS, "lufs", { on: true });
  expect(aimsOrder(loud)).toEqual({ lufs: -14 });
  const both = aimed(aimed(loud, "true_peak", { on: true, at: -1.5 }), "normalize", { at: -3 });
  expect(aimsOrder(both)).toEqual({ lufs: -14, true_peak: -1.5 });
  expect(aimsOrder(aimed(both, "normalize", { on: true }))).toEqual({ lufs: -14, true_peak: -1.5, normalize: -3 });
});

test("what the choice means is said only when something is chosen", () => {
  expect(aimsNote(FIRST_AIMS)).toBeNull();
  const one = aimed(FIRST_AIMS, "normalize", { on: true });
  expect(aimsNote(one)).toBe("2 度鳴らすので、時間は倍");
  expect(aimsNote(aimed(one, "lufs", { on: true }))).toContain("どれも超えない");
});

test.each([
  ["-1", -1],
  [" -0.25 ", -0.25],
  ["0", 0],
  ["-60", -60],
  ["-60.01", null],
  ["0.1", null],
  ["-", null],
  ["", null],
])("a typed level %s is read as %s", (typed, own) => {
  expect(parseTarget(typed)).toBe(own);
});
