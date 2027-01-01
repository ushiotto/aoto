import { expect, test } from "vitest";
import { flagText, isCovered } from "./rulerNumbers";
import type { Flag } from "./songSignature";

const flag = (left: number, thin: number | null = null): Flag => ({
  key: 400,
  at: 400,
  bar: 101,
  signature: { numerator: 7, denominator: 8 },
  left,
  thin,
});

test("a flag says its bar and its signature", () => {
  expect(flagText(flag(0))).toBe("101 7/8");
});

/** 100 px の線の 321 (字は、線の 5 px 右から、およそ 27 px まで) に、旗 (およそ 63 px) が重なるか。 */
const seen = (left: number, thin: number | null = null) => isCovered(100, 321, [flag(left, thin)]);

test("a number is left out as soon as a flag lies over one of its figures", () => {
  // 右から近づく。
  expect([seen(130), seen(120), seen(106)]).toEqual([false, true, true]);
  // 左から掛かる。
  expect([seen(30), seen(45), seen(100)]).toEqual([false, true, true]);
  // 印だけの旗は、狭い。
  expect([seen(96, 8), seen(98, 8), seen(130, 8)]).toEqual([false, true, false]);
});

test("a longer number needs more room, and without flags every number stays", () => {
  expect([isCovered(100, 9, [flag(115)]), isCovered(100, 1021, [flag(115)])]).toEqual([false, true]);
  expect(isCovered(100, 9, [])).toBe(false);
  expect(isCovered(100, 9, [flag(300), flag(104)])).toBe(true);
});
