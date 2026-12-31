import { expect, test } from "vitest";
import { near, SWINGS, travel } from "../test/lfoSwings";
import { levelAt, reachOf, swungAt, travelOf, type Pull } from "./lfoWave";

test.each(SWINGS)("the swing is the engine's own answer: $name", ({ own, base, pulls, points }) => {
  expect(points.length).toBeGreaterThan(5);
  expect(points.filter(([beats, played, value]) => !near(swungAt(pulls, own, base, { beats, played }), value))).toEqual(
    [],
  );
  // 帯は、どの答えも含む。
  const { low, high } = reachOf(pulls, own, base);
  const slack = 1e-6 * Math.max(1, Math.abs(high));
  expect(points.map(([, , value]) => Math.min(high + slack, Math.max(low - slack, value)))).toEqual(
    points.map(([, , value]) => value),
  );
});

const edges = SWINGS.filter(({ name }) => name.startsWith("the edge"));

test.each(edges)("an end of the band is what the engine plays: $name", ({ own, base, pulls, points }) => {
  const { low, high } = reachOf(pulls, own, base);
  // 四角の前の半分は、量そのもの。
  const [[, , first] = [0, 0, Number.NaN]] = points;
  expect([low, high].filter((end) => near(end, first))).not.toEqual([]);
});

test("the table covers every shape at both kinds of rate, both scales, a clamped value and one that is off", () => {
  expect(edges.length).toBeGreaterThan(8);
  const shapes = SWINGS.flatMap(({ lfos }) => lfos.map(({ shape, rate }) => `${shape} ${"hz" in rate}`));
  expect(new Set(shapes).size).toBe(12);
  expect(new Set(SWINGS.map(({ own }) => own.log)).size).toBe(2);
  expect(SWINGS.filter(({ own, points }) => points.some(([, , value]) => value === own.max))).not.toEqual([]);
  const off = SWINGS.filter(({ own, base }) => base < own.min);
  expect(off).not.toEqual([]);
  expect(off.filter(({ base, points }) => points.some(([, , value]) => value !== base))).toEqual([]);
});

const pull = (rate: Pull["lfo"]["rate"], depth: number): Pull => ({
  number: 1,
  lfo: { id: 1, shape: "sine", rate, phase: 0, seed: 0, targets: [] },
  depth,
});

test("a rate in seconds has no known place without the seconds played, unless it moves nothing", () => {
  const pan = travel({ type: "track_mix", param: "pan" });
  const beats = pull({ beats: 4 }, 0.25);
  const hz = pull({ hz: 1 }, 0.25);
  const now = { beats: 1, played: null };
  expect(levelAt(hz.lfo, now)).toBeNull();
  expect(swungAt([beats, hz], pan, 0, now)).toBeNull();
  expect(swungAt([beats, { ...hz, depth: 0 }], pan, 0, now)).toBeCloseTo(0.5);
  expect(swungAt([beats, hz], pan, 0, { ...now, played: 0.25 })).toBeCloseTo(1);
  expect(reachOf([beats, hz], pan, 0)).toEqual({ low: -1, high: 1 });
});

test("a choice has no travel", () => {
  expect(travelOf({ type: "device_param", device: 1, param: "filter" })).toBeNull();
});
