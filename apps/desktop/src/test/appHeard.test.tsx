// 曲が進んで、鳴る配置が替わると、つまみの印も替わる。替わらないあいだは、描き直さない。
import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { useHeard } from "../hooks/useHeard";
import { answering, external, renderApp, serve } from "./appHarness";
import { chainApp } from "./chainHarness";
import { playhead, playing, view } from "./fixtures";
import { PAN } from "./laneFixtures";
import { lfoAlong } from "./lfoFixtures";
import { openStrip } from "./lfoScreens";
import { placement } from "./songRoll";

vi.mock(import("../api"));
beforeEach(() => {
  vi.useFakeTimers({ toFake: ["requestAnimationFrame", "cancelAnimationFrame", "performance"] });
});
afterEach(() => {
  vi.useRealTimers();
});

const lined = (id: number, start: number, end: number) => {
  const own = placement(id, start, end);
  return { ...own, clip: { ...own.clip, lines: [PAN] } };
};
// すき間なく並ぶ 2 つと、すき間のあとの 1 つ。はじめのものだけに、線がない。
const placements = [placement(71, 0, 4), lined(72, 4, 6), lined(73, 8, 9)];
const SONG = { ...lfoAlong([], { song: { at: 1, list: placements } }), tempo: 60 };
/** 60 BPM: 1 秒で 1 拍。 */
const beats = (count: number) => {
  act(() => {
    vi.advanceTimersByTime(count * 1000);
  });
};
const rolling = (from: number) => ({
  runtime: playing(10, 50).runtime,
  playhead: playhead({ rolling: true, at_ms: 5, beats: from }),
});

test("what is heard is drawn again only where another placement begins or one ends", () => {
  const drawn: string[] = [];
  const seen = view({ project: SONG, ...rolling(0) });
  renderHook(() => {
    drawn.push(JSON.stringify(useHeard(seen)));
  });
  for (let half = 0; half < 20; half += 1) beats(0.5);
  const changes = drawn
    .join("|")
    .replaceAll(/([^|]*)(\|\1)+(?=\||$)/gu, "$1")
    .split("|");
  expect(changes).toEqual(["[71]", "[72]", "[]", "[73]", "[]"]);
  // 600 コマのうち、境ごとに多くても 2 度と、はじめの 1 度。
  expect(drawn.length).toBeLessThanOrEqual(2 * changes.length + 1);
});

const marked = () => document.querySelectorAll(".driven").length;

test("the mark on a knob comes and goes with the placement whose line moves it", async () => {
  serve(view({ project: SONG }));
  answering(chainApp);
  await renderApp();
  await openStrip();
  act(() => {
    external({ ...rolling(3), revision: 1 }, { op: "show" });
  });
  const seen = [marked()];
  for (const count of [0.9, 0.2, 2, 2]) {
    beats(count);
    seen.push(marked());
  }
  expect(seen).toEqual([0, 0, 1, 0, 1]);
});
