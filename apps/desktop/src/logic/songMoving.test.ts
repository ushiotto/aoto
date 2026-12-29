import { expect, test } from "vitest";
import { grip, landing, pull, SONG } from "../test/songGrip";
import { isLow, movingOne, rowOf } from "./songMoving";

const HOLD = pull(grip(310), { y: 40, track: 11 });
const shown = (more: string | null) => {
  const to = landing(HOLD);
  return to && movingOne(SONG, HOLD, to, { low: true, more });
};

test("the words stand at the row the placement goes to, with what is added at the end", () => {
  expect(shown(null)).toMatchObject({ row: 1, start: 12, end: 20, low: true, words: "→ T2・1 つを切る" });
  expect(shown("終わり")?.words).toBe("→ T2・1 つを切る・終わり");
  expect(shown(null)?.rows.map(({ track, places }) => [track.id, places])).toEqual([[11, [{ start: 12, end: 20 }]]]);
  expect([rowOf(SONG, 11), rowOf(SONG, 5)]).toEqual([1, -1]);
});

test("a row with no room under it says its words above", () => {
  // 目盛りと、言葉の分も入れて 3 行ぶん (84 px)。
  expect(isLow(0, { scrollTop: 0, clientHeight: 84 })).toBe(false);
  expect(isLow(1, { scrollTop: 0, clientHeight: 84 })).toBe(true);
  expect(isLow(1, { scrollTop: 28, clientHeight: 84 })).toBe(false);
  expect([isLow(9, null), isLow(9, { scrollTop: 0, clientHeight: 0 })]).toEqual([false, false]);
});
