import { expect, test } from "vitest";
import { change, changingSong } from "../test/songSignature";
import { project } from "../test/fixtures";
import { followed, grabFlag, liveFlag, pulledFlags } from "./rulerFlags";
import type { Scale } from "./songRuler";
import {
  addChange,
  changeAt,
  changesOf,
  dropSignature,
  flagsIn,
  moveChange,
  placeOf,
  placeToAdd,
  pullFlag,
  removeChange,
  sameChangeAt,
  sameChanges,
  setChangeDenominator,
  stepChange,
} from "./songSignature";
import { meterOf } from "./timed";

/** 4/4 が 2 小節、3/4 が 8 拍めから、7/8 が 20 拍めから。 */
const SONG = changingSong(change(8, 3), change(20, 7, 8));
const ALL = changesOf(SONG);
const METER = meterOf(SONG);
/** 1 拍 = 25 px: 線は小節ごと。 */
const SCALE: Scale = { seen: { start: 0, end: 32 }, width: 800, meter: METER };

test("a song without changes has none, and a change is found by its beat only", () => {
  expect(changesOf(project())).toEqual([]);
  expect(changeAt(SONG, 8)).toBe(ALL[0]);
  expect(changeAt(SONG, 9)).toBeUndefined();
});

test("two lists are the same when each change is, and one beat is compared alone", () => {
  expect(sameChanges(ALL, [change(8, 3), change(20, 7, 8)])).toBe(true);
  for (const other of [[], [change(8, 3)], [change(8, 3), change(20, 7, 4)], [change(9, 3), change(20, 7, 8)]])
    expect(sameChanges(ALL, other)).toBe(false);
  const later = changingSong(change(8, 3), change(20, 5, 8));
  expect([8, 9, 20].map((at) => sameChangeAt(SONG, later, at))).toEqual([true, true, false]);
});

test("a change is put at the bar of the playhead, and never at the head of the song", () => {
  expect([0, 3.9, 4, 7, 12, 21].map((beats) => placeToAdd(METER, beats))).toEqual([4, 4, 4, 4, 11, 20]);
});

test("a new change has the signature that holds there, and a beat that has one gets no second", () => {
  const set = { type: "signature_change_set" };
  expect(addChange(4)(SONG)).toEqual({ ...set, at: 4, numerator: 4, denominator: 4 });
  expect(addChange(14)(SONG)).toEqual({ ...set, at: 14, numerator: 3, denominator: 4 });
  expect(addChange(30.5)(SONG)).toEqual({ ...set, at: 30.5, numerator: 7, denominator: 8 });
  expect(addChange(20)(SONG)).toBeNull();
});

test("the numbers of a change are changed from what they are when it is sent", () => {
  const set = { type: "signature_change_set", at: 20 };
  expect(stepChange(20, 1)(SONG)).toEqual({ ...set, numerator: 8, denominator: 8 });
  expect(stepChange(20, -1)(SONG)).toEqual({ ...set, numerator: 6, denominator: 8 });
  expect(setChangeDenominator(20, "16")(SONG)).toEqual({ ...set, numerator: 7, denominator: 16 });
  expect([stepChange(21, 1)(SONG), setChangeDenominator(21, "4")(SONG)]).toEqual([null, null]);
});

test("a change is removed by its beat, and moved to what is typed", () => {
  expect(removeChange(8)).toEqual({ type: "signature_change_remove", at: 8 });
  expect(moveChange(8, "12")).toEqual({ type: "signature_change_move", from: 8, to: 12 });
  expect(moveChange(8, "4:1")).toEqual({ type: "signature_change_move", from: 8, to: { bar: 4, beat: 1, tick: 0 } });
  expect([moveChange(8, "8"), moveChange(8, "x")]).toEqual([null, null]);
});

test("the panel follows its change when that one alone moved, and closes when it is gone", () => {
  const open = { at: 8, all: ALL, added: true };
  expect(followed(open, ALL)).toBe(open);
  expect(followed(open, [change(8, 5), change(20, 7, 8)])?.at).toBe(8);
  expect(followed(open, [change(20, 7, 8), change(24, 3)])?.at).toBe(24);
  expect(followed(open, [change(20, 7, 8)])).toBeNull();
  // 時間を入れて、いくつも動いた。
  expect(followed(open, [change(12, 3), change(24, 7, 8)])).toBeNull();
});

test("a flag is pulled to the lines of the song without it, and never to the head", () => {
  const hold = grabFlag(200, 8, ALL, SCALE);
  const to = (x: number, fine = false) => pullFlag(hold, { x, fine }, SCALE).to;
  expect(to(201)).toBeNull();
  // 4/4 のままなら、小節は 4 拍ごと。
  expect([290, 310, 0].map((x) => to(x))).toEqual([12, 12, 4]);
  expect(to(230, true)).toBe(9);
});

test("a flag let go on another beat moves its change once, and not onto another change", () => {
  const pulled = pullFlag(grabFlag(200, 8, ALL, SCALE), { x: 700, fine: true }, SCALE);
  expect(pulledFlags(pulled)).toEqual([change(20, 7, 8), change(28, 3)]);
  expect(dropSignature(pulled)).toEqual({
    to: [change(20, 7, 8), change(28, 3)],
    action: { alone: { type: "signature_change_move", from: 8, to: 28 } },
  });
  expect(dropSignature({ ...pulled, to: 20 })).toBeNull();
  expect(pulledFlags({ ...pulled, to: 20 })).toEqual([change(20, 3)]);
  expect(dropSignature({ ...pulled, to: null })).toBeNull();
  expect(pulledFlags({ ...pulled, to: null })).toBe(ALL);
});

test("a pull ends when the changes or the signature of the head become others", () => {
  const hold = grabFlag(200, 8, ALL, SCALE);
  const live = (all: typeof ALL, scale = SCALE) => liveFlag(hold, sameChanges(hold.all, all), scale);
  expect(live([...ALL])).toBe(hold);
  expect(live([change(8, 3)])).toBeNull();
  expect(live(ALL, { ...SCALE, meter: meterOf(changingSong(change(8, 5))) })).toBeNull();
});

test("the flags in sight have their bar, and only a mark when there is no room", () => {
  const flags = flagsIn(SCALE.seen, 800, METER, ALL);
  expect(flags.map(({ at, bar, left, thin }) => [at, bar, left, thin])).toEqual([
    [8, 3, 200, null],
    [20, 7, 500, null],
  ]);
  expect(flagsIn(SCALE.seen, 100, METER, ALL).map(({ thin }) => thin)).toEqual([8, null]);
  // 隣が近ければ、その手前まで。もっと近ければ、描かない。
  expect(flagsIn(SCALE.seen, 16, METER, ALL).map(({ thin }) => thin)).toEqual([6, null]);
  expect(flagsIn(SCALE.seen, 6, METER, ALL).map(({ at }) => at)).toEqual([20]);
  expect(flagsIn({ start: 9, end: 20 }, 800, METER, ALL)).toEqual([]);
});

test("a flag that is pulled stays the same element, whatever it passes", () => {
  const pulled = pullFlag(grabFlag(200, 8, ALL, SCALE), { x: 700, fine: true }, SCALE);
  expect(flagsIn(SCALE.seen, 800, METER, pulledFlags(pulled), pulled).map(({ key, at }) => [key, at])).toEqual([
    [20, 20],
    [8, 28],
  ]);
});

test("the panel says where its change is, in the bars of the song", () => {
  expect(placeOf(SONG, change(20, 7, 8))).toEqual({ bar: 7, text: "7:1:000", on: "20 7/8" });
});
