import { expect, test } from "vitest";
import type { LiveLoudness } from "../types";
import { METER_RESET, showLoudness } from "./loudness";

const heard = (own: Partial<LiveLoudness> = {}): LiveLoudness => ({
  momentary_lufs: -12.34,
  short_term_lufs: -13.06,
  integrated_lufs: -14.21,
  true_peak_db: -0.84,
  missing_ms: 0,
  ...own,
});

test("the three values are shown with one decimal, and all four are told", () => {
  expect(showLoudness(null, heard())).toEqual({
    shortTerm: "-13.1",
    integrated: "-14.2",
    truePeak: "-0.8",
    over: false,
    partial: false,
    told: "直近 0.4 秒 -12.3 LUFS、直近 3 秒 (S) -13.1 LUFS、再生を始めてから (I) -14.2 LUFS、ピーク (TP) -0.8 dBTP",
  });
});

test("what cannot be measured yet is a dash, and nothing is shown without a stream", () => {
  const silent = { momentary_lufs: null, short_term_lufs: null, integrated_lufs: null, true_peak_db: null };
  const own = showLoudness(null, heard(silent));
  expect(own).toMatchObject({ shortTerm: "—", integrated: "—", truePeak: "—", over: false });
  expect(own?.told).toContain("直近 3 秒 (S) まだない");
  expect(showLoudness(showLoudness(null, heard()), null)).toBeNull();
});

test("only a peak above full scale is marked", () => {
  expect([0, 0.2].map((peak) => showLoudness(null, heard({ true_peak_db: peak }))?.over)).toEqual([false, true]);
});

test("a part that was not measured is told with its length", () => {
  const own = showLoudness(null, heard({ missing_ms: 600 }));
  expect(own?.partial).toBe(true);
  expect(own?.told).toContain("0.6 秒ぶんを測れなかった");
});

test("a change that cannot be seen keeps the same object", () => {
  const first = showLoudness(null, heard());
  expect(showLoudness(first, heard({ integrated_lufs: -14.22 }))).toBe(first);
  expect(showLoudness(first, heard({ integrated_lufs: -14.4 }))).not.toBe(first);
});

test("measuring anew is one request", () => {
  expect(METER_RESET).toEqual({ op: "meter_reset" });
});
