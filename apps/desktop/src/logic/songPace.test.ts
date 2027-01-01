import { expect, test } from "vitest";
import { paced } from "../test/songSignature";
import { grabFlag } from "./rulerFlags";
import {
  addTempo,
  dropTempo,
  moveTempo,
  pullTempo,
  removeTempo,
  shortTempo,
  stepTempoAt,
  tempoFields,
  tempoFlagsIn,
  tempoNear,
  tempoNow,
  typedTempoAt,
} from "./songPace";
import type { Scale } from "./songRuler";
import { tempoChangesOf } from "./songTempo";
import { meterOf } from "./timed";

const SONG = paced([8, 90], [20, 174.256]);
const ALL = tempoChangesOf(SONG);
/** 1 拍 = 25 px: 線は小節ごと。 */
const SCALE: Scale = { seen: { start: 0, end: 32 }, width: 800, meter: meterOf(SONG) };

test("a new change keeps the tempo that holds there, and none is put on or too close to another", () => {
  const added = [4, 12, 24].map((at) => addTempo(at)(SONG));
  expect(added).toEqual([
    { type: "tempo_change_set", at: 4, bpm: 120 },
    { type: "tempo_change_set", at: 12, bpm: 90 },
    { type: "tempo_change_set", at: 24, bpm: 174.256 },
  ]);
  expect([7.9375, 7.95, 8, 8.0625, 8.05].map((at) => tempoNear(ALL, at))).toEqual([undefined, 8, 8, undefined, 8]);
  expect(addTempo(8.05)(SONG)).toBeNull();
});

test("the tempo is stepped from what it is when it is sent, and typed as a number", () => {
  expect(stepTempoAt(8, 1)(SONG)).toEqual({ type: "tempo_change_set", at: 8, bpm: 91 });
  expect(stepTempoAt(9, 1)(SONG)).toBeNull();
  expect(typedTempoAt(8, " 92.5 ")).toEqual({ type: "tempo_change_set", at: 8, bpm: 92.5 });
  expect(["", "x", "-3", "1e3", "92.", "0x10"].map((text) => typedTempoAt(8, text))).toEqual(
    Array.from({ length: 6 }, () => null),
  );
});

test("a change is moved to a typed place, and removed by its beat", () => {
  expect(moveTempo(8, "4:1")).toEqual({ type: "tempo_change_move", from: 8, to: { bar: 4, beat: 1, tick: 0 } });
  expect([moveTempo(8, "8"), moveTempo(8, "x")]).toEqual([null, null]);
  expect(removeTempo(8)).toEqual({ type: "tempo_change_remove", at: 8 });
});

test("a flag is pulled to the lines, over another change, and never to the head", () => {
  const hold = grabFlag(200, 8, ALL, SCALE);
  const to = (x: number, fine = false) => pullTempo(hold, { x, fine }, SCALE).to;
  expect([201, 290, 0, 700].map((x) => to(x))).toEqual([null, 12, 4, 28]);
  expect(to(230, true)).toBe(9);
  expect(dropTempo(pullTempo(hold, { x: 700, fine: false }, SCALE))?.action).toEqual({
    alone: { type: "tempo_change_move", from: 8, to: 28 },
  });
});

test("a place too close to another change is skipped, and what is shown is what is sent", () => {
  const near = tempoChangesOf(paced([8, 90], [20.05, 60]));
  const hold = grabFlag(200, 8, near, SCALE);
  const before = pullTempo(hold, { x: 400, fine: false }, SCALE);
  expect(before.to).toBe(16);
  // 20 拍の線は、20.05 の変化に近すぎる。
  const over = pullTempo(before, { x: 500, fine: false }, SCALE);
  expect([over.to, tempoFlagsIn(SCALE, near, over).length]).toEqual([16, 2]);
  expect(pullTempo(over, { x: 600, fine: false }, SCALE).to).toBe(24);
  // いきなり近すぎるところへ引いたら、もとの場所。離しても、何も送らない。
  const straight = pullTempo(hold, { x: 500, fine: false }, SCALE);
  expect([straight.to, dropTempo(straight)]).toEqual([8, null]);
  // 引いてから、もとの場所へ戻したら、やめたのと同じ (自分のいた場所は、近すぎない)。
  const back = pullTempo(before, { x: 200, fine: false }, SCALE);
  expect([back.to, dropTempo(back)]).toEqual([8, null]);
});

test("a flag and the panel say the place in bars and the tempo", () => {
  expect(tempoFlagsIn(SCALE, ALL).map(({ place, bpm }) => `${place} ${shortTempo(bpm)}`)).toEqual([
    "3:1:000 90",
    "6:1:000 174.26",
  ]);
  expect(tempoFields(SONG, { at: 20, bpm: 174.256 })).toEqual({ place: "6:1:000", bpm: "174.256", on: "20 174.256" });
});

test("the tempo that sounds now is told only where it is not the one of the start", () => {
  const song = paced([8, 92.5], [16, 120]);
  expect([0, 7.99, 8, 15.9, 16].map((beats) => tempoNow(song, beats))).toEqual(["", "", "92.5", "92.5", ""]);
});
