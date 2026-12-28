// LFO の揺れのいまの値の印は、曲が進んでいるあいだだけ、描画のたびに求め直す。
import { act } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, external, renderApp, serve } from "./appHarness";
import { chainApp, settled } from "./chainHarness";
import { playhead, playing, view } from "./fixtures";
import { lfo, lfoSong } from "./lfoFixtures";
import { openStrip } from "./lfoScreens";
import { press } from "./screenSteps";

vi.mock(import("../api"));

test("the marks ask for frames only while the song moves, and stop with it", async () => {
  serve(view({ project: lfoSong() }));
  answering(chainApp);
  await renderApp();
  await openStrip();
  await press("Bass 4 Filter");
  expect(document.querySelectorAll(".swing-band")).toHaveLength(1);
  const frames = vi.spyOn(window, "requestAnimationFrame");
  const cancelled = vi.spyOn(window, "cancelAnimationFrame");
  act(() => {
    external({ project: lfoSong([lfo()]), revision: 1 }, { op: "show" });
  });
  expect(frames).not.toHaveBeenCalled();
  act(() => {
    external({ ...playing(10, 50), playhead: playhead({ rolling: true, at_ms: 5 }), revision: 2 }, { op: "show" });
  });
  const moving = frames.mock.results.map(({ value }): unknown => value);
  expect(moving.length).toBeGreaterThan(1);
  act(() => {
    external({ runtime: view().runtime, playhead: playhead({ at_ms: 6 }), revision: 3 }, { op: "show" });
  });
  frames.mockClear();
  await settled();
  expect(frames).not.toHaveBeenCalled();
  expect(cancelled.mock.calls.length).toBeGreaterThanOrEqual(moving.length);
  frames.mockRestore();
  cancelled.mockRestore();
});
