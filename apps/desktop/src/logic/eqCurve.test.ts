import { expect, test } from "vitest";
import { EQ_RESPONSE, settingsOf } from "../test/eqResponse";
import { audioLost, audioStatus, stream } from "../test/fixtures";
import {
  BANDS,
  curvePath,
  curveRate,
  FALLBACK_RATE,
  GRID,
  heightOf,
  isOn,
  isSwitch,
  PLOT,
  rateText,
  responseDb,
} from "./eqCurve";

/** 表は小数 4 桁に丸めてあり、ゲインと Q は 32-bit なので、その分だけ許す。`-Infinity` は、同じ値だけ。 */
const agrees = (found: number, db: number) => found === db || Math.abs(found - db) < 0.001;

test.each(EQ_RESPONSE)("the curve is the engine's own answer: $name at $rate Hz", ({ settings, rate, points }) => {
  expect(points.length).toBeGreaterThan(5);
  expect(points.filter(([hz, db]) => !agrees(responseDb(settings, hz, rate), db))).toEqual([]);
});

test("the table covers every band alone or together, and more than one sample rate", () => {
  const settings = settingsOf("all_bands");
  expect(BANDS.every((band) => isOn(settings, band))).toBe(true);
  expect(new Set(EQ_RESPONSE.map((row) => row.rate)).size).toBeGreaterThan(3);
});

test("the curve uses the rate of the running stream, and says so when there is none", () => {
  const at44 = curveRate(audioStatus({ stream: stream(44_100) }));
  expect(at44).toEqual({ rate: 44_100, real: true });
  expect(rateText(at44)).toBe("44100 Hz で計算");
  for (const none of [null, audioLost()]) {
    expect(curveRate(none)).toEqual({ rate: FALLBACK_RATE, real: false });
  }
  expect(rateText(curveRate(null))).toBe("48000 Hz と仮定 (音が出ていない)");
});

/** path の点 (x, y)。 */
const pointsOf = (path: string) =>
  Array.from(path.matchAll(/[ML](?<x>[\d.-]+) (?<y>[\d.-]+)/gu), ([, x, y]) => ({ x: Number(x), y: Number(y) }));

const inFrame = ({ x, y }: { x: number; y: number }) => x >= 0 && x <= PLOT.width && y >= 0 && y <= PLOT.height;

test("a flat EQ is the 0 dB line from edge to edge", () => {
  const points = pointsOf(curvePath(settingsOf("default"), 48_000));
  expect(points.at(0)).toEqual({ x: 0, y: PLOT.height / 2 });
  expect(points.at(-1)).toEqual({ x: PLOT.width, y: PLOT.height / 2 });
  expect(points.every(({ y }) => y === PLOT.height / 2)).toBe(true);
});

test("the curve stops at half the sample rate, stays in the frame and reaches the top of a narrow bell", () => {
  const low = pointsOf(curvePath(settingsOf("default"), 8000));
  expect(low.at(-1)?.x).toBeLessThan(PLOT.width * 0.77);
  for (const { settings, rate } of EQ_RESPONSE) {
    const points = pointsOf(curvePath(settings, rate));
    expect(points.filter((point) => !inFrame(point))).toEqual([]);
  }
  const bell = pointsOf(curvePath(settingsOf("bell_narrow"), 48_000));
  expect(Math.min(...bell.map(({ y }) => y))).toBeCloseTo(heightOf(24) * PLOT.height, 1);
});

// 式だけでなく、点の取り方を確かめる: 描いた線のいちばん高いところが、エンジンの式のいちばん高いところと同じ高さ。
const NARROW = EQ_RESPONSE.filter(({ name }) => name.startsWith("bell_narrow"));

test.each(NARROW)("the drawn curve reaches the engine's own peak: $name at $rate Hz", ({ settings, rate, peak }) => {
  const drawn = Math.min(...pointsOf(curvePath(settings, rate)).map(({ y }) => y));
  expect(Math.abs(drawn - heightOf(peak) * PLOT.height)).toBeLessThan(0.05);
});

test("the narrow bells are drawn at every rate, some of them held down by the rate", () => {
  expect(new Set(NARROW.map(({ name }) => name)).size).toBe(2);
  expect(new Set(NARROW.map(({ rate }) => rate))).toEqual(new Set(EQ_RESPONSE.map(({ rate }) => rate)));
  expect(NARROW.filter(({ settings, rate }) => settings.eq_bell1_hz > rate / 2).map(({ rate }) => rate)).toEqual([
    8000, 32_000,
  ]);
});

test("silence is drawn at the bottom edge", () => {
  expect(heightOf(-Infinity)).toBe(1);
  expect(heightOf(0)).toBe(0.5);
  expect(heightOf(99)).toBe(0);
});

test("the grid has the zero line in the middle and decades at equal distances", () => {
  expect(GRID.db.find(({ db }) => db === 0)?.y).toBe(PLOT.height / 2);
  const at = GRID.hz.map(({ x }) => Math.round(x));
  expect(at).toEqual([70, 170, 270]);
});

test("a band switch is a button; the saturator curve is a list", () => {
  expect(isSwitch("eq_bell1")).toBe(true);
  expect(isSwitch("sat_shape")).toBe(false);
  expect(isSwitch("eq_bell1_hz")).toBe(false);
});
