// 値の目盛り: 高さと値は互いに逆で、周波数は対数、選ぶ値は同じ間隔。範囲と「オフ」は、パラメータの表が決める。
import { expect, test } from "vitest";
import { PARAMETERS } from "../parameters";
import { CUTOFF, FILTER, PAN, RATE, SEND, VOLUME } from "../test/laneFixtures";
import { MACRO } from "../test/macroLineFixtures";
import type { ParamId, ParamValue } from "../types";
import { descriptor } from "./chain";
import { plain, scaleOf } from "./laneScale";

const of = (param: ParamId) => scaleOf({ type: "device_param", device: 1, param });
const DRAWN = PARAMETERS.filter(({ automation }) => automation !== "never").map(({ id }) => id);

test("a height gives a value that lies at that height, for every parameter an envelope can move", () => {
  expect(DRAWN.length).toBeGreaterThan(50);
  for (const id of DRAWN) {
    const scale = of(id);
    for (let height = 0; height <= 1; height += 1 / 64) {
      const value = scale.valueAt(height, true);
      // 値は刻みに丸まる。丸めた値の高さから戻すと、同じ値になる。
      expect(scale.valueAt(scale.heightOf(value), true), `${id} at ${height}`).toStrictEqual(value);
      expect(scale.heightOf(value)).toBeGreaterThanOrEqual(0);
      expect(scale.heightOf(value)).toBeLessThanOrEqual(1);
    }
  }
});

test("the position of a macro is shown and typed as a percentage, and what the field opens with reads back the same", () => {
  const scale = scaleOf(MACRO);
  expect([scale.show(0.5).text, scale.edit(0.5), scale.read("25"), scale.read("25 %")]).toEqual([
    "50 %",
    "50",
    0.25,
    0.25,
  ]);
  for (let at = 0; at <= 1000; at += 1) {
    const value = scale.valueAt(at / 1000, true);
    expect(scale.read(scale.edit(value)), `${value}`).toBe(value);
  }
  expect([scale.lines, scale.low, scale.high]).toEqual([true, 0, 1]);
});

test("higher is never lower", () => {
  for (const id of DRAWN) {
    const heights = Array.from({ length: 65 }, (_, at) => of(id).heightOf(of(id).valueAt(at / 64, true)));
    expect(heights, id).toStrictEqual(heights.toSorted((a, b) => a - b));
  }
});

test("a frequency is drawn on a log scale", () => {
  const scale = scaleOf(CUTOFF);
  const [low, mid, high] = [200, 1000, 5000].map((hz) => scale.heightOf(hz));
  expect(Number(low) + Number(high)).toBeCloseTo(2 * Number(mid), 6);
});

test("only what the table calls linear gets a line", () => {
  for (const id of DRAWN) expect(of(id).lines, id).toBe(descriptor(id).automation === "linear");
  expect([VOLUME, PAN, SEND].map((target) => scaleOf(target).lines)).toEqual([true, true, true]);
});

test("choices stand at even heights, and a key goes to the next one", () => {
  const scale = scaleOf(FILTER);
  expect(scale.lines).toBe(false);
  expect(scale.choices.map((choice) => scale.heightOf(choice)).at(-1)).toBe(1);
  expect(scale.heightOf("off")).toBe(0);
  expect(scale.nudged("off", 1, false)).toBe(scale.choices[1]);
  expect(scale.nudged("off", -1, false)).toBeNull();
  expect(scale.read(" LowPass ")).toBe("lowpass");
  expect(scale.read("nothing")).toBeNull();
  expect([scale.show("lowpass").full, scale.edit("lowpass"), scale.isOff("off")]).toEqual([
    "lowpass",
    "lowpass",
    false,
  ]);
});

test("a rate can be off, and the value beside off is the highest that is not", () => {
  const scale = scaleOf(RATE);
  // ふだんは「オフ」が、いちばん上 (粗くしない側) にある。
  const off = scale.valueAt(1, false);
  expect(scale.isOff(off)).toBe(true);
  expect(scale.edit(off)).toBe("off");
  expect(scale.besideOff).toBe(48_000);
  expect(scale.high).toBeLessThan(1);
  expect(scaleOf(CUTOFF).besideOff).toBeNull();
  expect(scale.isOff(900)).toBe(false);
});

test("a pan reads what the screen shows, and what the CLI takes", () => {
  const scale = scaleOf(PAN);
  expect([0, -0.5, 1].map((pan) => scale.show(pan).text)).toEqual(["C", "L50", "R100"]);
  expect(["c", "L50", " r 25 ", "-0.5", "left"].map((typed) => scale.read(typed))).toEqual([0, -0.5, 0.25, -0.5, null]);
  expect([scale.edit(0.123), scale.show(0.123).full, scale.show(0.123).text]).toEqual(["R12.3", "R12.3", "R12"]);
  // ふつうの 1 刻みは、ミキサーの − / ＋ と同じ。
  expect([scale.nudged(0, 1, false), scale.nudged(0, 1, true), scale.nudged(1, 1, false)]).toEqual([0.1, 0.01, null]);
});

/** アプリの持つ 32-bit の数にする。 */
const narrow = (value: ParamValue | null) => (typeof value === "number" ? Math.fround(value) : value);
/** 開いた文字を読み戻すと、同じ値になる。 */
const same = (scale: ReturnType<typeof of>, value: ParamValue) => {
  expect(narrow(scale.read(scale.edit(value))), scale.edit(value)).toBe(narrow(value));
};

test("the text a value opens with reads back as the same value, for every target", () => {
  expect(scaleOf(PAN).edit(1 / 3)).toMatch(/^R33\.33/u);
  for (const id of DRAWN)
    for (let height = 0; height <= 1; height += 1 / 37) same(of(id), of(id).valueAt(height, true));
  for (let step = -500; step <= 500; step += 1) {
    same(scaleOf(PAN), Math.fround(step / 500 / 1.0007));
    same(scaleOf(VOLUME), Math.fround(step / 10 / 7));
  }
});

test("a number goes to the app as short as it can be written", () => {
  expect(plain(Math.fround(0.1))).toBe(0.1);
  expect(plain("lowpass")).toBe("lowpass");
  // 同じ種類の先の目盛りは、いつも同じもの。
  expect(scaleOf(VOLUME)).toBe(scaleOf(SEND));
});
