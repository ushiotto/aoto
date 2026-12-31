// 画像の上限に届いたときに、消してよい状態を探す道具 (visual/shown.ts)。
import { expect, test } from "vitest";
import { lostWith, withNothingOwn } from "../../visual/shown";

const shown = new Map([
  ["all", new Set(["a", "b", "c"])],
  ["pair", new Set(["a", "b"])],
  ["twin", new Set(["d"])],
  ["twin too", new Set(["d"])],
]);

test("a state with nothing of its own is named with the state that is most like it", () => {
  expect(withNothingOwn(shown)).toEqual([
    { name: "pair", nearest: "all", missing: 0 },
    { name: "twin", nearest: "twin too", missing: 0 },
    { name: "twin too", nearest: "twin", missing: 0 },
  ]);
});

test("states dropped together lose what only they showed, and a state that is not there is refused", () => {
  expect(lostWith(shown, ["twin"])).toEqual([]);
  expect(lostWith(shown, ["twin", "twin too"])).toEqual(["d"]);
  expect(() => lostWith(shown, ["gone"])).toThrow("gone");
});
