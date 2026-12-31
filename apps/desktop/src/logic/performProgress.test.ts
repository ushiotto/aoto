import { expect, test } from "vitest";
import type { SongRecording } from "../types";
import { drawnUntil, progressText, whereabouts } from "./performProgress";
import { project } from "../test/fixtures";

const LIVE = { turn: 3, began: 0, clips: 0, knobs: 0 };
const punch = { start: 16, end: 32 };
const NO_LOOP = { enabled: false, start: 0, end: 64 };
const LOOP = { ...NO_LOOP, enabled: true };
const said = (live: SongRecording, clips: number, beats: number, loop = NO_LOOP) =>
  progressText(live, clips, project(), whereabouts(live.punch, loop, beats));

test("without punch the bar says where recording began and how much there is", () => {
  expect(said({ turn: 1, clips: 0, knobs: 0 }, 0, 0)).toBe("再生すると録りはじめます");
  expect(said({ ...LIVE, began: 16 }, 3, 40)).toBe("小節 5 から · 3 個");
  expect(said({ ...LIVE, knobs: 2 }, 8, 40)).toBe("小節 1 から · 8 個 · つまみ 2 つ");
});

test("before the song moves the bar says what will be recorded, or that the range is behind", () => {
  const waiting = { turn: 1, clips: 0, knobs: 0, punch };
  expect(said(waiting, 0, 0)).toBe("再生すると、小節 5 から録ります (小節 8 の終わりまで)");
  expect(said(waiting, 0, 25)).toBe("再生すると、いまの位置から録ります (小節 8 の終わりまで)");
  expect(said(waiting, 0, 32)).toBe(
    "再生位置が、パンチの範囲 (小節 5 から 8) を過ぎています。前に戻してから再生します",
  );
  expect(said(waiting, 0, 32, LOOP)).toBe("再生すると、小節 5 から録ります (小節 8 の終わりまで)");
});

test("with punch the bar says where recording starts until the song is there, and again between laps", () => {
  expect(said({ ...LIVE, punch }, 0, 15.9)).toBe("小節 5 から録ります (小節 8 の終わりまで)");
  expect(said({ ...LIVE, punch }, 1, 16)).toBe("小節 5 から (小節 8 の終わりまで) · 1 個");
  // 範囲の途中から始めたら、そこから。
  expect(said({ ...LIVE, began: 25, punch }, 0, 26)).toBe("小節 7 から (小節 8 の終わりまで) · 0 個");
  expect(said({ ...LIVE, punch, knobs: 1 }, 2, 33, LOOP)).toBe(
    "小節 5 からまた録ります (小節 8 の終わりまで) · 2 個 · つまみ 1 つ",
  );
});

test("a loop brings the song back only from inside it, and only when it meets the range", () => {
  const at = (beats: number, loop: typeof LOOP) => whereabouts(punch, loop, beats);
  expect([at(0, NO_LOOP), at(16, NO_LOOP), at(32, NO_LOOP), at(32, LOOP)]).toEqual([
    "ahead",
    "inside",
    "past",
    "coming_back",
  ]);
  expect([at(65, LOOP), at(40, { ...LOOP, start: 32 }), at(3, { ...LOOP, end: 8 })]).toEqual(["past", "past", "ahead"]);
  expect(whereabouts(undefined, NO_LOOP, 99)).toBe("inside");
});

test("a clip that goes on sounding is drawn only up to the end of the range", () => {
  expect([drawnUntil(undefined, 40), drawnUntil(punch, 20), drawnUntil(punch, 40)]).toEqual([40, 20, 32]);
});
