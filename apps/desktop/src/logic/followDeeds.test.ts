import { expect, test } from "vitest";
import { chanceOf, movedChance, wordsOf } from "./followDeeds";

const chances = (a: number, b: number) => ({ chance_a: a, chance_b: b });

test.each([
  [70, 30, 1, 80],
  [70, 30, -1, 60],
  [1, 2, 1, 40],
  [1, 2, -1, 30],
  [5, 0, -1, 90],
  [0, 3, 1, 10],
] as const)("%i : %i moved by %i becomes %i %%", (a, b, direction, to) => {
  expect(movedChance(chances(a, b), direction)).toEqual(chances(to, 100 - to));
});

test("a chance never moves past its ends", () => {
  expect(movedChance(chances(1, 0), 1)).toBeNull();
  expect(movedChance(chances(0, 1), -1)).toBeNull();
  expect(chanceOf(chances(1, 2))).toBe(33);
});

test("only what can happen is said", () => {
  const units = { bars: "小節" };
  const own = { count: 4, unit: "bars" as const };
  expect(wordsOf({ ...own, ...chances(7, 3) }, units, ["次へ", "止める"])).toBe("4 小節ごとに 次へ 70% / 止める 30%");
  expect(wordsOf({ ...own, ...chances(1, 0) }, units, ["次へ", "止める"])).toBe("4 小節ごとに 次へ");
  expect(wordsOf({ ...own, ...chances(0, 1) }, units, ["次へ", "止める"])).toBe("4 小節ごとに 止める");
});
