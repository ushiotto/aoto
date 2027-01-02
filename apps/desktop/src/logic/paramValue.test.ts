import { expect, test } from "vitest";
import { PARAMETERS } from "../parameters";
import { numberRange } from "./chain";
import {
  exact,
  fillOf,
  nudged,
  parseParam,
  positionOf,
  rounded,
  showParam,
  showRunning,
  spokenNow,
  spokenRange,
  valueAt,
  editText,
} from "./paramValue";

/** 数のパラメータと、つまみの両端の値: オフがあれば、クラッシャーは右端、時間は左端がオフ。 */
const NUMBERS = PARAMETERS.flatMap(({ id, unit }) => {
  const range = numberRange(id);
  if (range === null) return [];
  const [first, last] = unit === "ms" ? [range.off ?? range.min, range.max] : [range.min, range.off ?? range.max];
  return [{ param: id, min: range.min, max: range.max, first, last }];
});

test("a 32-bit value is written with the digits the CLI prints", () => {
  // `aoto show` の出力で確かめた値。
  expect(exact(0.7071067690849304)).toBe(0.70710677);
  expect(exact(440.1000061035156)).toBe(440.1);
  expect(exact(-6.5)).toBe(-6.5);
  expect(exact(0)).toBe(0);
  expect(exact(20_000)).toBe(20_000);
});

test.each(NUMBERS)(
  "$param: the position and the value are each other's inverse, and both ends are reached",
  ({ param, min, max, first, last }) => {
    expect([0, -3, 1, 4].map((position) => valueAt(param, position, true))).toEqual([first, first, last, last]);
    expect(positionOf(param, first)).toBeCloseTo(0);
    expect(positionOf(param, last)).toBeCloseTo(1);
    for (const share of [0.1, 0.35, 0.5, 0.8]) {
      const value = valueAt(param, share, true);
      expect(valueAt(param, positionOf(param, value), true)).toBe(value);
      expect(value).toBeGreaterThanOrEqual(min);
      expect(value).toBeLessThanOrEqual(max);
    }
  },
);

test("frequency and Q move on a logarithmic scale: equal distances are equal ratios", () => {
  // 20 Hz から 20 kHz の真ん中は、632 Hz (10 kHz ではない)。
  expect(valueAt("eq_bell1_hz", 0.5, false)).toBe(632);
  expect(positionOf("eq_bell1_hz", 2000) - positionOf("eq_bell1_hz", 200)).toBeCloseTo(1 / 3);
  expect(positionOf("cutoff_hz", 200)).toBeCloseTo(1 / 3);
  expect(valueAt("eq_bell1_db", 0.5, false)).toBe(0);
});

test("a value is rounded to what the drag can choose, finer when fine", () => {
  expect(rounded("eq_bell1_hz", 1234.56, false)).toBe(1230);
  expect(rounded("eq_bell1_hz", 1234.56, true)).toBe(1235);
  expect(rounded("gain_db", -3.456, false)).toBe(-3.5);
  expect(rounded("gain_db", -3.456, true)).toBe(-3.46);
  expect(rounded("sat_mix", 0.456, false)).toBe(0.46);
  expect(rounded("crush_bits", 7.6, true)).toBe(8);
  expect(Object.is(rounded("gain_db", -0.01, false), 0)).toBe(true);
  // 有効数字にそろえても、範囲の外には出ない。
  expect(rounded("eq_bell1_q", 20.4, true)).toBe(20);
});

test("off sits past the finest value, and the arrows step in and out of it", () => {
  expect(positionOf("crush_bits", 0)).toBe(1);
  expect(positionOf("crush_bits", 16)).toBeLessThan(0.95);
  expect(nudged("crush_bits", 0, 1, false)).toBeNull();
  expect(nudged("crush_bits", 0, -1, false)).toBe(16);
  expect(nudged("crush_bits", 16, 1, false)).toBe(0);
  expect(nudged("crush_bits", 8, -1, true)).toBe(7);
});

test("a time that can be off has it below the shortest one", () => {
  expect(positionOf("smp_attack_ms", 0)).toBe(0);
  expect(positionOf("smp_attack_ms", 1)).toBeGreaterThan(0.05);
  expect(positionOf("smp_attack_ms", 20_000)).toBe(1);
  expect(nudged("smp_attack_ms", 0, -1, false)).toBeNull();
  expect(nudged("smp_attack_ms", 0, 1, false)).toBe(1);
  expect(nudged("smp_attack_ms", 1, -1, false)).toBe(0);
  expect(nudged("smp_attack_ms", 20_000, 1, false)).toBeNull();
});

test("a key moves one step, finer when fine, and nothing at the end of the range", () => {
  expect(nudged("gain_db", 0, 1, false)).toBe(1);
  expect(nudged("gain_db", 0, -1, true)).toBe(-0.1);
  expect(nudged("gain_db", 24, 1, false)).toBeNull();
  expect(nudged("sat_mix", 0.5, 1, false)).toBe(0.55);
  // 6 回で 1 オクターブ。
  const octave = [1, 2, 3, 4, 5, 6].reduce((hz) => Number(nudged("cutoff_hz", hz, 1, false)), 1000);
  expect(octave).toBeGreaterThan(1980);
  expect(octave).toBeLessThan(2020);
  // 細かい刻みでも、どの値からも必ず進む (丸めて元の値に戻らない)。
  for (const start of [20, 21.3, 99.9, 100, 1000, 9999, 19_990]) {
    expect(nudged("cutoff_hz", start, 1, true)).toBeGreaterThan(start);
  }
});

test("the text is the number the CLI prints; a rounded one says so and keeps the exact number", () => {
  expect(showParam("eq_bell1_hz", 1200)).toEqual({ text: "1200 Hz", full: "1200 Hz" });
  expect(showParam("gain_db", -6.5)).toEqual({ text: "-6.5 dB", full: "-6.5 dB" });
  expect(showParam("eq_low_cut_q", 0.7071067690849304)).toEqual({ text: "≈0.7071", full: "0.70710677" });
  expect(showParam("crush_rate_hz", 0)).toEqual({ text: "off", full: "off" });
  expect(showParam("crush_bits", 8)).toEqual({ text: "8 bit", full: "8 bit" });
});

test("a typed value is read with or without its unit; what is not a number is not sent", () => {
  expect(parseParam("eq_bell1_hz", " 1200 ")).toBe(1200);
  expect(parseParam("eq_bell1_hz", "1.2 kHz")).toBe(1200);
  expect(parseParam("eq_bell1_hz", "1.2k")).toBe(1200);
  expect(parseParam("gain_db", "-6 dB")).toBe(-6);
  expect(parseParam("gain_db", "+3")).toBe(3);
  expect(parseParam("sat_mix", ".5")).toBe(0.5);
  expect(parseParam("crush_bits", "OFF")).toBe(0);
  for (const bad of ["", "abc", "1 2", "3 Hz", "3k", "--3", "off", "Infinity"]) {
    expect(parseParam("gain_db", bad), bad).toBeNull();
  }
  // 範囲の外は、直さずに送る: CLI と同じ理由で、アプリが断る。
  expect(parseParam("gain_db", "900")).toBe(900);
});

test("times are shown, typed and stepped in their own unit", () => {
  expect(showParam("delay_time_ms", 250).text).toBe("250 ms");
  expect(showParam("reverb_decay_s", 2.5).text).toBe("2.5 s");
  expect(parseParam("delay_time_ms", "87.5ms")).toBe(87.5);
  expect(parseParam("delay_time_ms", "1 s")).toBeNull();
  expect(parseParam("delay_time_ms", "1k")).toBeNull();
  // ずれは 1 ms ずつ (細かくは 0.1 ms)、割合は 0.05 ずつ。
  expect(nudged("delay_offset_ms", 0, -1, false)).toBe(-1);
  expect(nudged("delay_offset_ms", 0, 1, true)).toBe(0.1);
  expect(nudged("delay_feedback", 0.4, 1, false)).toBe(0.45);
  expect(rounded("delay_offset_ms", 7.26, false)).toBe(7.3);
});

test("the fill and the spoken range follow the same scale", () => {
  expect(fillOf("gain_db", 24)).toBe("100%");
  expect(fillOf("eq_bell1_db", 0)).toBe("50%");
  expect(spokenRange("eq_bell1_db")).toEqual({ min: -24, max: 24 });
  expect(spokenRange("crush_bits")).toEqual({ min: 0, max: 16 });
  expect([-30, 3, 30].map((value) => spokenNow("eq_bell1_db", value))).toEqual([-24, 3, 24]);
});

test("a parameter that is chosen, not turned, has no scale", () => {
  expect(() => positionOf("distortion", 1)).toThrow("distortion");
});

test("a place in a sound is set and stepped finer than other shares, a crossfade by the millisecond", () => {
  expect(rounded("smp_start", 0.123_456_7, false)).toBe(0.123);
  expect(rounded("smp_loop_end", 0.123_456_7, true)).toBe(0.123_46);
  expect(rounded("smp_sustain", 0.123_456_7, false)).toBe(0.12);
  expect(nudged("smp_start", 0.5, 1, false)).toBe(0.51);
  expect(nudged("smp_end", 0.5, -1, true)).toBe(0.499);
  expect(nudged("smp_end", 1, 1, false)).toBeNull();
  expect(nudged("smp_loop_fade_ms", 10, 1, false)).toBe(11);
  expect(nudged("smp_loop_fade_ms", 10, -1, true)).toBe(9.9);
  expect(nudged("smp_sustain", 0.5, 1, false)).toBe(0.55);
});

test("a position is read and typed in percent", () => {
  expect(showParam("share", 0.43629453)).toEqual({ text: "44 %", full: "43.63 %" });
  expect(editText("share", 0.25)).toBe("25");
  expect(["50", "12.5 %", "off"].map((typed) => parseParam("share", typed))).toEqual([0.5, 0.125, null]);
});

test("a running number has no mark, and never grows wider than it says", () => {
  expect(showRunning("cutoff_hz", 180.04).text).toBe("180 Hz");
  expect(showRunning("drive_db", 12).text).toBe("12.0 dB");
  expect(showRunning("share", 0.456).text).toBe("46 %");
  for (const param of ["cutoff_hz", "drive_db", "share", "eq_bell1_q", "crush_bits"] as const)
    for (let at = 0; at <= 1; at += 0.001) {
      const value = valueAt(param, at, true);
      const { text, width } = showRunning(param, value);
      expect(text).not.toContain("≈");
      expect(text.length).toBeLessThanOrEqual(width);
    }
});
