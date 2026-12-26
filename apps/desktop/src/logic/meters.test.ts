import { expect, test } from "vitest";
import type { Meter } from "../types";
import { lengthOf, reductionBar, reductionsOf, show, SILENT } from "./meters";

const meter = (peak: number | null, rms: number | null = peak): Meter => ({
  peak_db: [peak, null],
  rms_db: [rms, null],
  samples_over_0db: 0,
  samples_not_finite: 0,
});

test("a bar runs from -60 to +6 dBFS", () => {
  expect([null, -90, -60, -27, 0, 6, 20].map((db) => lengthOf(db))).toEqual([0, 0, 0, 50, 91, 100, 100]);
});

test("each side and each track has its own bars, and only a peak above 0 dB lights the over lamp", () => {
  const shown = show(new Map(), {
    tracks: [
      { id: 10, meter: meter(-27, -60) },
      { id: 11, meter: meter(0) },
    ],
    master: meter(0.1),
    reductions: [],
  });
  expect(shown.get(10)).toEqual({ peak: [50, 0], rms: [0, 0], over: false, samplesOver: 0, level: "-27 dB" });
  expect(shown.get("master")?.level).toBe("0 dB");
  expect(SILENT.level).toBe("無音");
  expect(shown.get(11)?.over).toBe(false);
  expect(shown.get("master")?.over).toBe(true);
});

test("a meter that did not move keeps its identity, so it is not drawn again", () => {
  const quiet = { tracks: [{ id: 10, meter: meter(null) }], master: meter(-27), reductions: [] };
  const first = show(new Map(), quiet);
  const second = show(first, { ...quiet, master: meter(-27.1) });
  expect(first.get(10)).toBe(SILENT);
  expect(second.get("master")).toBe(first.get("master"));
  expect(show(second, { ...quiet, master: meter(-6) }).get("master")).not.toBe(first.get("master"));
});

const loud = (samples_over_0db: number) => ({ tracks: [], master: { ...meter(3), samples_over_0db }, reductions: [] });

test("the number of samples over 0 dB is kept, and a change of it alone is drawn", () => {
  const first = show(new Map(), loud(12));
  expect(first.get("master")).toMatchObject({ over: true, samplesOver: 12 });
  expect(show(first, loud(12)).get("master")).toBe(first.get("master"));
  expect(show(first, loud(13)).get("master")?.samplesOver).toBe(13);
});

test("the reduction runs from nothing to 24 dB, in tenths of a decibel", () => {
  const shown = reductionsOf({ ...loud(0), reductions: [{ device: 7, reduction_db: 6.234, key_wait_frames: 38 }] });
  expect(shown).toEqual(new Map([[7, { db: 6.2, wait: 38 }]]));
  expect([0, 0.1, 6.2, 24, 60].map((db) => reductionBar(db))).toEqual([
    { length: 0, text: "0.0 dB" },
    { length: 0, text: "-0.1 dB" },
    { length: 26, text: "-6.2 dB" },
    { length: 100, text: "-24.0 dB" },
    { length: 100, text: "-60.0 dB" },
  ]);
});
