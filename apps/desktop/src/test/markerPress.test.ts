// 拡大した帯を押したとき: 掴めるのも、足せるのも、見えているところだけ。
import { expect, test } from "vitest";
import { pressStrip, type MarkerRow } from "../logic/warpMarkers";
import { BREAK } from "./clipFixtures";
import { AT, MARKERS } from "./warpFixtures";

const NEAR: MarkerRow = {
  at: AT,
  source: BREAK.source,
  markers: MARKERS,
  hits: [],
  known: { start: 0, end: 48_000 },
  seen: { start: 24_050, end: 36_050, frames: 48_000 },
};

test("only what is seen can be grabbed, and nothing is added outside of it", () => {
  const box = { x: 0, width: 480 };
  // 旗 (24,000) は左の端の 2 px 外。
  expect(pressStrip(NEAR, 1, box, true)).toEqual({ frame: 24_075 });
  expect(pressStrip(NEAR, -3, box, true)).toEqual({ frame: 24_050 });
  // 打音の頭が、すぐ外にあっても、そこには足さない。
  expect(pressStrip({ ...NEAR, hits: [24_040] }, 1, box, false)).toEqual({ frame: 24_075 });
});
