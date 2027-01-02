// 組み合わせの選び方 (visual/cover.ts): あり得る組を 1 つも落とさず、あり得ない状態を選ばない。
import { expect, test } from "vitest";
import { cover } from "../../visual/cover";

const AXES = [
  ["a", "b", "c"],
  ["a", "b"],
  ["a", "b", "c", "d"],
  ["a", "b"],
  ["a", "b", "c"],
];
const isPossible = ([first, , third]: readonly string[]) => first !== "a" || third !== "d";
const every = AXES.reduce<string[][]>((all, axis) => all.flatMap((one) => axis.map((value) => [...one, value])), [[]]);

for (const ways of [1, 2, 3]) {
  test(`every possible group of ${String(ways)} values is in a chosen state`, () => {
    const chosen = cover(AXES, isPossible, ways);
    expect(chosen.length).toBeLessThan(every.length / 2);
    expect(chosen.filter((state) => !isPossible(state))).toEqual([]);
    // 2 進の数のそれぞれの桁が、その軸を見るかどうか。
    const picks = Array.from({ length: 2 ** AXES.length }, (_, bits) =>
      AXES.map((__, at) => at).filter((at) => Math.floor(bits / 2 ** at) % 2 === 1),
    );
    for (const pick of picks.filter(({ length }) => length === ways))
      for (const state of every.filter((one) => isPossible(one)))
        expect(chosen.some((one) => pick.every((at) => one[at] === state[at]))).toBe(true);
  });
}
