import { expect, test } from "vitest";
import { dropFlag, followed, grabFlag, liveFlag, pulledFlags, pulledTo, spotsIn } from "./rulerFlags";
import type { Scale } from "./songRuler";
import { steady } from "./timed";

const ALL = [{ at: 8 }, { at: 20 }];
/** 1 拍 = 25 px。 */
const SCALE: Scale = { seen: { start: 0, end: 32 }, width: 800, meter: steady({ numerator: 4, denominator: 4 }) };
const HOLD = grabFlag(200, 8, ALL, SCALE);
const command = (from: number, to: number) => ({ type: "tempo_change_move" as const, from, to });

test("a small shake is no pull, and a pull is measured from where the flag was", () => {
  expect([pulledTo(HOLD, 201, SCALE), pulledTo(HOLD, 300, SCALE)]).toEqual([null, 12]);
  // 1 度動かしたら、もとの近くへ戻しても、引いている。
  expect(pulledTo({ ...HOLD, to: 12 }, 201, SCALE)).toBeCloseTo(8.04, 9);
});

test("what is drawn while pulling is what is sent, except on another change", () => {
  const over = { ...HOLD, to: 24 };
  expect(pulledFlags(over)).toEqual([{ at: 20 }, { at: 24 }]);
  expect(dropFlag(over, command)).toEqual({ to: [{ at: 20 }, { at: 24 }], action: { alone: command(8, 24) } });
  expect([8, 20, null].map((to) => dropFlag({ ...HOLD, to }, command))).toEqual([null, null, null]);
});

test("a hold lives only while the changes and the signature are the same", () => {
  const other = { ...SCALE, meter: steady({ numerator: 3, denominator: 4 }) };
  expect([liveFlag(HOLD, true, SCALE), liveFlag(HOLD, false, SCALE), liveFlag(HOLD, true, other)]).toEqual([
    HOLD,
    null,
    null,
  ]);
});

test("an opened change is followed when it alone moved", () => {
  const open = { at: 8, all: ALL, added: true };
  expect(followed(open, [{ at: 12 }, { at: 20 }])).toEqual({ at: 12, all: [{ at: 12 }, { at: 20 }], added: true });
  expect(followed(open, [{ at: 20 }])).toBeNull();
});

test("a flag without room for its text is a mark, and the pulled one is always there", () => {
  const thin = (width: number, hold = HOLD) =>
    spotsIn(SCALE.seen, width, ALL, hold).map((spot) => [spot.at, spot.thin]);
  expect([thin(800), thin(100), thin(6)]).toEqual([
    [
      [8, null],
      [20, null],
    ],
    [
      [8, 8],
      [20, null],
    ],
    [[20, null]],
  ]);
  // 次の旗まで 4.1 px: 枠が収まる。それより狭ければ、次の旗の下になるので、描かない。
  expect([thin(11), thin(10)].map((spots) => spots.length)).toEqual([2, 1]);
  expect(thin(6, { ...HOLD, from: 4, to: 8 })).toEqual([
    [8, 4],
    [20, null],
  ]);
});
