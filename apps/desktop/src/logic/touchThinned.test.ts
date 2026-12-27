// 長く待たされた動きの間引き: 行き来した端を、どちらも残す。
import { expect, test } from "vitest";
import { drive, DRIVE } from "../test/handStage";
import { armed, ARMED, desk, touches } from "../test/touchDesk";
import { thinned } from "./touch";

/** 覚えきれないほど長く待つあいだに、`count` 回、`each` 番めを `to(each)` へ動かす。返すのは、送った動き。 */
async function waited(count: number, to: (each: number) => number) {
  const at = desk(armed(1));
  at.press("g", DRIVE);
  at.move("g", 0.1);
  Array.from({ length: count }, (_, index) => index).forEach((index) => {
    at.move("g", to(index));
  });
  await at.answer(armed(2, ARMED, drive(4.8)));
  return touches(at.sent)[1]?.moves ?? [];
}

test("a long wait keeps the whole way, thinned evenly", async () => {
  const moves = await waited(1500, (index) => 0.2 + (index % 2) / 10);
  const times = moves.map((move) => move.at);
  expect(times.length).toBeGreaterThan(700);
  expect(times.at(0)).toBe(1020);
  expect(times.at(-1)).toBe(16_010);
  const gaps = times.slice(1).map((time, index) => time - Number(times[index]));
  expect(Math.max(...gaps)).toBeLessThanOrEqual(60);
});

test.each([
  ["every other move", 2],
  ["every third move", 3],
  ["now and then", 97],
])("thinning keeps both ends of a knob that goes back and forth: %s", async (_, period) => {
  const count = 1100;
  const moves = await waited(count, (index) => 0.1 + 0.2 * Number(index % period === 0));
  const values = moves.map((move) => Number(move.value));
  const [high, low] = [Math.max(...values), Math.min(...values)];
  expect(high).toBeGreaterThan(low);
  const highs = moves.filter((move) => move.value === high).map((move) => move.at);
  const lows = moves.filter((move) => move.value === low).map((move) => move.at);
  // どの高いところも、低いところも、60 ms (間引く組 1 つ) のうちにある。
  Array.from({ length: count - 6 }, (_index, index) => index)
    .filter((index) => index % period === 0)
    .forEach((index) => {
      const near = (time: number) => Math.abs(time - (1020 + index * 10)) <= 60;
      expect(highs.some((time) => near(time))).toBe(true);
      expect(lows.some((time) => near(time))).toBe(true);
    });
});

test("thinning keeps the ends of each of two values, and the first and the last move", () => {
  const moves = Array.from({ length: 21 }, (_, at) => ({ at, values: [9 * Number(at === 4), -9 * Number(at === 7)] }));
  const kept = thinned(moves);
  expect(kept.length).toBeLessThan(12);
  expect(kept.map(({ at }) => at)).toEqual(expect.arrayContaining([0, 4, 7, 20]));
  expect(kept.map(({ at }) => at)).toEqual(kept.map(({ at }) => at).toSorted((a, b) => a - b));
  expect(thinned([])).toEqual([]);
});
