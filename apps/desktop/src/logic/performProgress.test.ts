import { expect, test } from "vitest";
import type { SongRecording } from "../types";
import { drawnUntil, isOutside, progressText } from "./performProgress";

const FOUR = { numerator: 4, denominator: 4 };
const LIVE = { turn: 3, began: 0, clips: 0, knobs: 0 };
const punch = { start: 16, end: 32 };
const said = (live: SongRecording, clips: number, beats: number) =>
  progressText(live, clips, FOUR, isOutside(live.punch, beats));

test("without punch the bar says where recording began and how much there is", () => {
  expect(said({ turn: 1, clips: 0, knobs: 0 }, 0, 0)).toBe("再生すると録りはじめます");
  expect(said({ ...LIVE, began: 16 }, 3, 40)).toBe("小節 5 から · 3 個");
  expect(said({ ...LIVE, knobs: 2 }, 8, 40)).toBe("小節 1 から · 8 個 · つまみ 2 つ");
});

test("with punch it says what will be recorded before the song is there", () => {
  expect(said({ turn: 1, clips: 0, knobs: 0, punch }, 0, 0)).toBe(
    "再生すると、小節 5 から録ります (小節 8 の終わりまで)",
  );
  expect(said({ ...LIVE, punch }, 0, 15.9)).toBe("小節 5 から録ります (小節 8 の終わりまで)");
  expect(said({ ...LIVE, punch }, 1, 16)).toBe("小節 5 から (小節 8 の終わりまで) · 1 個");
  // 範囲の途中から始めたら、そこから。
  expect(said({ ...LIVE, began: 25, punch }, 0, 26)).toBe("小節 7 から (小節 8 の終わりまで) · 0 個");
  // ループで戻るのを待っている。
  expect(said({ ...LIVE, punch, knobs: 1 }, 2, 33)).toBe(
    "小節 5 からまた録ります (小節 8 の終わりまで) · 2 個 · つまみ 1 つ",
  );
});

test("a clip that goes on sounding is drawn only up to the end of the range", () => {
  expect([drawnUntil(undefined, 40), drawnUntil(punch, 20), drawnUntil(punch, 40)]).toEqual([40, 20, 32]);
});
