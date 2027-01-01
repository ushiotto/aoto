import { expect, test } from "vitest";
import { curve, cutAt, heightOn } from "../test/bends";
import { at, CUTOFF, FILTER, RATE } from "../test/laneFixtures";
import {
  added,
  freeBeat,
  lineAt,
  raised,
  samePoints,
  shaped,
  shifted,
  shownCount,
  snapped,
  soundsIn,
  stepOf,
  stepped,
  without,
  type Points,
} from "./lanePoints";
import { scaleOf } from "./laneScale";

const HZ = scaleOf(CUTOFF);
const RATES = scaleOf(RATE);
/** 「オフ」は、目盛りのいちばん上にある。 */
const OFF = RATES.valueAt(1, false);
const LINE: Points = [at(0, 200), at(1.1, 800), at(2, 400, "hold"), at(3, 2000)];
const one = (index: number) => ({ first: index, last: index });
const beats = (points: Points | null) => points?.map(({ beat }) => beat);
const values = (points: Points | null) => points?.map(({ value }) => value);

test("beats snap to the sixteenth, finely to a hundredth, and stay in the clip", () => {
  expect(snapped(1.13, 4, false)).toBe(1.25);
  expect(snapped(1.134, 4, true)).toBe(1.13);
  expect([snapped(-1, 4, false), snapped(9, 3.9, false)]).toEqual([0, 3.9]);
  expect([stepOf(false), stepOf(true)]).toEqual([0.25, 0.01]);
});

test("the same points are the same however they were read, and one difference is enough", () => {
  expect(samePoints([at(0, 0.1)], [at(0, Math.fround(0.1))])).toBe(true);
  expect(samePoints([at(0, 1)], [at(0, 2)])).toBe(false);
  expect(samePoints([at(0, 1)], [at(1, 1)])).toBe(false);
  expect(samePoints([at(0, 1)], [at(0, 1, "hold")])).toBe(false);
  expect(samePoints([at(0, 1)], [])).toBe(false);
  expect(samePoints([at(0, "off")], [at(0, "lowpass")])).toBe(false);
});

test("a point at the very end is shown, one beyond is hidden, and neither alone sounds", () => {
  expect(shownCount(LINE, 4)).toBe(4);
  expect(shownCount(LINE, 2)).toBe(3);
  expect(shownCount(LINE, 1.99)).toBe(2);
  expect(soundsIn([at(2, 1)], 2)).toBe(false);
  expect(soundsIn([at(1.9, 1)], 2)).toBe(true);
  expect(soundsIn([], 2)).toBe(false);
  // アプリの時刻の細かさより近ければ、終わりちょうど。鳴らす長さには下限がある。
  expect([soundsIn([at(3.999_999_99, 1)], 4), soundsIn([at(3.999_999_94, 1)], 4)]).toEqual([false, true]);
  expect([soundsIn([at(0.002, 1)], 0.001), soundsIn([at(0.0021, 1)], 0.001)]).toEqual([true, false]);
});

test("the line runs straight on the scale of the knob", () => {
  expect(lineAt([], 1, HZ, 4)).toBeNull();
  expect(lineAt([at(4, 200)], 1, HZ, 4)).toBeNull();
  expect(lineAt([at(1, 200)], 0, HZ, 4)).toEqual({ value: 200, shape: "linear" });
  // 200 Hz と 800 Hz のまん中は、対数では 400 Hz。
  expect(lineAt([at(0, 200), at(2, 800)], 1, HZ, 4)?.value).toBeCloseTo(400, -1);
  expect(lineAt(LINE, 1.1, HZ, 4)).toEqual({ value: 800, shape: "linear" });
  expect(lineAt(LINE, 2.9, HZ, 4)).toEqual({ value: 400, shape: "hold" });
  expect(lineAt(LINE, 99, HZ, 4)).toEqual({ value: 2000, shape: "linear" });
});

test("points move together by the grid, keep their place off it, and never pass a neighbour", () => {
  const by = (beat: number, span = one(1), fine = false) =>
    beats(shifted(LINE, span, { beats: beat, height: 0 }, 4, fine, HZ));
  expect(by(0.3)).toEqual([0, 1.35, 2, 3]);
  expect(by(5)).toEqual([0, 1.85, 2, 3]);
  expect(by(-5)).toEqual([0, 0.1, 2, 3]);
  expect(by(0.123, one(1), true)).toEqual([0, 1.22, 2, 3]);
  expect(by(9, { first: 1, last: 3 })).toEqual([0, 2.1, 3, 4]);
  expect(by(-9, one(0))).toEqual([0, 1.1, 2, 3]);
  // 値は、時間だけを動かすなら、丸めずにそのまま。
  expect(values(shifted([at(0, 123.456)], one(0), { beats: 1, height: 0 }, 4, false, HZ))).toEqual([123.456]);
});

test("a group keeps its form, and stops when its highest point is at the top", () => {
  const moved = shifted([at(0, 200), at(1, 2000)], { first: 0, last: 1 }, { beats: 0, height: 1 }, 4, true, HZ);
  const [low, high] = moved.map(({ value }) => HZ.heightOf(value));
  expect(high).toBeCloseTo(1, 3);
  expect(Number(high) - Number(low)).toBeCloseTo(HZ.heightOf(2000) - HZ.heightOf(200), 2);
});

test("a point on a line stops beside off; one that holds can reach it", () => {
  const up = { beats: 0, height: 2 };
  expect(values(shifted([at(0, 900), at(1, 5000)], one(1), up, 4, false, RATES))).toEqual([900, RATES.besideOff]);
  expect(values(shifted([at(0, 900), at(1, 5000)], one(0), up, 4, false, RATES))).toEqual([RATES.besideOff, 5000]);
  expect(values(shifted([at(0, 900, "hold"), at(1, 5000)], one(1), up, 4, false, RATES))).toEqual([900, OFF]);
  // まとめて動かすときは、オフの点は、オフのまま。
  const held = [at(0, OFF, "hold"), at(1, 900)];
  expect(values(shifted(held, { first: 0, last: 1 }, { beats: 0, height: -0.1 }, 4, false, RATES))?.[0]).toBe(OFF);
});

test("an arrow moves one step, or nothing when there is no room", () => {
  expect(beats(stepped(LINE, one(1), 1, 4, false))).toEqual([0, 1.35, 2, 3]);
  expect(beats(stepped(LINE, one(1), -1, 4, true))).toEqual([0, 1.09, 2, 3]);
  expect(stepped(LINE, one(0), -1, 4, false)).toBeNull();
  expect(stepped([at(0, 1), at(0.25, 1)], one(0), 1, 4, false)).toBeNull();
  expect(stepped([at(4, 1)], one(0), 1, 4, false)).toBeNull();
});

test("an arrow raises every chosen point, or none of them", () => {
  const top = HZ.valueAt(1, false);
  expect(values(raised([at(0, 200), at(1, 400)], { first: 0, last: 1 }, 1, false, HZ))).toEqual([
    HZ.nudged(200, 1, false),
    HZ.nudged(400, 1, false),
  ]);
  expect(raised([at(0, 200), at(1, top)], { first: 0, last: 1 }, 1, false, HZ)).toBeNull();
  const beside = 48_000;
  expect(raised([at(0, beside), at(1, 5000)], one(0), 1, false, RATES)).toBeNull();
  expect(values(raised([at(0, beside, "hold")], one(0), 1, false, RATES))).toEqual([OFF]);
  expect(raised([at(0, beside, "hold"), at(1, 5000)], { first: 0, last: 1 }, 1, false, RATES)).toBeNull();
});

test("taking a point away never leaves a line to off", () => {
  const points = [at(0, 5000), at(1, 900, "hold"), at(2, OFF, "hold")];
  expect(without(points, one(1), RATES)).toEqual([at(0, 5000, "hold"), at(2, OFF, "hold")]);
  expect(without(LINE, { first: 1, last: 2 }, HZ)).toEqual([at(0, 200), at(3, 2000)]);
  expect(shaped(points, one(1), "linear", RATES)).toEqual(points);
  expect(shaped(LINE, { first: 1, last: 2 }, "hold", HZ).map(({ shape }) => shape)).toEqual([
    "linear",
    "hold",
    "hold",
    "linear",
  ]);
});

test("a new point goes on in the shape that was there, and takes no beat twice", () => {
  expect(added(LINE, 1.1, 1, HZ)).toBeNull();
  expect(added(LINE, 2.5, 300, HZ)).toEqual({ points: LINE.toSpliced(3, 0, at(2.5, 300, "hold")), index: 3 });
  expect(added([], 1, 300, HZ)?.points).toEqual([at(1, 300)]);
  expect(added([], 1, "lowpass", scaleOf(FILTER))?.points).toEqual([at(1, "lowpass", "hold")]);
  // 線の途中では、オフの隣まで。段の途中と、頭なら、オフになれる (先は段)。
  expect(added([at(0, 5000), at(2, 900)], 1, OFF, RATES)?.points[1]).toEqual(at(1, 48_000));
  expect(added([], 1, OFF, RATES)?.points).toEqual([at(1, OFF, "hold")]);
  // 「オフ」の点が線の形を持てるのは、最後のあいだだけ。
  expect(added([at(0, OFF)], 1, 700, RATES)?.points).toEqual([at(0, OFF, "hold"), at(1, 700, "hold")]);
  expect(added([at(2, OFF, "hold")], 1, 700, RATES)?.points[0]).toEqual(at(1, 700, "hold"));
});

test("the button finds a free beat after the chosen point", () => {
  expect(freeBeat([], null, 4)).toBe(0);
  expect(freeBeat([at(0, 1)], null, 4)).toBe(1);
  expect(freeBeat([at(3.5, 1)], null, 4)).toBe(4);
  expect(freeBeat(LINE, 2, 4)).toBe(2.5);
  // 終わりの点しかなければ、その前。
  expect(freeBeat([at(0, 1), at(4, 1)], null, 4)).toBe(2);
  expect(freeBeat([at(4, 1)], null, 4)).toBe(2);
  // 格子の隙間がなければ、そのあいだ。
  expect(freeBeat([at(1, 1), at(1.2, 1)], 0, 4)).toBeCloseTo(1.1);
  // 隠れた点は、数えない。
  expect(freeBeat([at(0, 1), at(9, 1)], 0, 4)).toBe(1);
});

test("a point put on a curve leaves the picture as it was, and the bend is shared out", () => {
  const points = [at(0, 200, curve(0.8)), at(4, 8000, curve(-0.5)), at(6, 300)];
  for (const beat of [0.25, 1, 3.5, 4.5, 5.9]) {
    const cut = cutAt(points, beat, HZ);
    expect(cut.points[cut.index]?.shape).toEqual(cut.rest);
    expect(cut.bends.reduce((all, bend) => all + bend, 0)).toBeCloseTo(0.3, 12);
    for (let place = 0; place < 6; place += 0.1)
      expect(heightOn(cut.points, place, HZ), `${beat} ${place}`).toBeCloseTo(heightOn(points, place, HZ), 3);
  }
  // 最後の点のうしろには、線がない: 曲がりは、分けない。
  const last = added([at(0, 200, curve(0.8))], 2, 400, HZ);
  expect(last?.points.map(({ shape }) => shape)).toEqual([curve(0.8), curve(0.8)]);
});

test("a curve is a line: it cannot reach off, and two bends are two shapes", () => {
  const curved = [at(0, 1, { curve: 0.5 }), at(1, 2), at(2, OFF)];
  expect(without(curved, one(1), RATES).map(({ shape }) => shape)).toEqual(["hold", "linear"]);
  expect(samePoints([at(0, 1, { curve: 0.5 })], [at(0, 1, { curve: 0.5 })])).toBe(true);
  expect(samePoints([at(0, 1, { curve: 0.5 })], [at(0, 1, { curve: 0.4 })])).toBe(false);
});
