import { expect, test } from "vitest";
import type { Meter } from "../types";
import { lengthOf, show, SILENT } from "./meters";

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
  });
  expect(shown.get(10)).toEqual({ peak: [50, 0], rms: [0, 0], over: false });
  expect(shown.get(11)?.over).toBe(false);
  expect(shown.get("master")?.over).toBe(true);
});

test("a meter that did not move keeps its identity, so it is not drawn again", () => {
  const quiet = { tracks: [{ id: 10, meter: meter(null) }], master: meter(-27) };
  const first = show(new Map(), quiet);
  const second = show(first, { ...quiet, master: meter(-27.1) });
  expect(first.get(10)).toBe(SILENT);
  expect(second.get("master")).toBe(first.get("master"));
  expect(show(second, { ...quiet, master: meter(-6) }).get("master")).not.toBe(first.get("master"));
});
