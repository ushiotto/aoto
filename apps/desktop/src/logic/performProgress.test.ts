import { expect, test } from "vitest";
import { drawnUntil, progressText } from "./performProgress";

const FOUR = { numerator: 4, denominator: 4 };
const LIVE = { turn: 3, began: 0, clips: 0, knobs: 0 };
const punch = { start: 16, end: 32 };

test("without punch the bar says where recording began and how much there is", () => {
  expect(progressText({ turn: 1, clips: 0, knobs: 0 }, 0, FOUR, 0)).toBe("再生すると録りはじめます");
  expect(progressText({ ...LIVE, began: 16 }, 3, FOUR, 40)).toBe("小節 5 から · 3 個");
  expect(progressText({ ...LIVE, knobs: 2 }, 8, FOUR, 40)).toBe("小節 1 から · 8 個 · つまみ 2 つ");
});

test("with punch it says what will be recorded before the song is there", () => {
  expect(progressText({ turn: 1, clips: 0, knobs: 0, punch }, 0, FOUR, 0)).toBe(
    "再生すると、小節 5 から録ります (小節 8 の終わりまで)",
  );
  expect(progressText({ ...LIVE, punch }, 0, FOUR, 15.9)).toBe("小節 5 から録ります (小節 8 の終わりまで)");
  expect(progressText({ ...LIVE, punch }, 1, FOUR, 16)).toBe("小節 5 から (小節 8 の終わりまで) · 1 個");
  // 範囲の途中から始めたら、そこから。
  expect(progressText({ ...LIVE, began: 25, punch }, 0, FOUR, 26)).toBe("小節 7 から (小節 8 の終わりまで) · 0 個");
  // ループで戻るのを待っている。
  expect(progressText({ ...LIVE, punch, knobs: 1 }, 2, FOUR, 33)).toBe(
    "小節 5 からまた録ります (小節 8 の終わりまで) · 2 個 · つまみ 1 つ",
  );
});

test("a clip that goes on sounding is drawn only up to the end of the range", () => {
  expect([drawnUntil(undefined, 40), drawnUntil(punch, 20), drawnUntil(punch, 40)]).toEqual([40, 20, 32]);
});
