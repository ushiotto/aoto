// 掴んでいる・待っている「音の中の場所」は、音が替わったらやめる (src/logic/hand.ts)。
import { expect, test } from "vitest";
import { at, passed, stage } from "../test/handStage";
import { asset, samplerDevice } from "../test/samplerFixture";

/** サンプラーの音 `sample` を鳴らす、revision `at` の表示。 */
const sampling = (revision: number, sample: number, sha = "a", start = 0) => {
  const shown = at(revision, [samplerDevice(sample, { smp_start: start })]);
  return { ...shown, project: { ...shown.project, assets: [asset(40, "a.wav", sha), asset(41, "b.wav", "z")] } };
};
const START = { owner: 1001, params: ["smp_start"] } as const;

test.each([
  ["another sound", sampling(3, 41)],
  ["new content under the same file", sampling(3, 40, "b")],
])("a place in the sound is let go when the track gets %s, even if no value moved", (_what, swapped) => {
  const { on, press, move, values, state } = stage();
  on({ kind: "foreign", view: sampling(2, 40) });
  press("a", START);
  on({ kind: "foreign", view: swapped });
  expect(state.hand.drag).toBeNull();
  move("a", 0.5);
  expect(values()).toEqual([]);
});

test("an own operation that changes the sound also drops the places still waiting", () => {
  const { on, press, move, shown, state } = stage();
  on({ kind: "foreign", view: sampling(2, 40) });
  press("a", START);
  move("a", 0.5);
  expect(shown(1001, "smp_start")).toBe(0.5);
  on({ kind: "delivered", edit: null, delivery: passed(sampling(3, 41)) });
  expect(state.hand.edits).toEqual([]);
  expect(state.hand.drag).toBeNull();
  expect(shown(1001, "smp_start")).toBe(0);
});

test("a value that is not a place in the sound stays held when the sound changes", () => {
  const { on, press, state } = stage();
  on({ kind: "foreign", view: sampling(2, 40) });
  press("a", { owner: 1001, params: ["smp_gain_db"] });
  on({ kind: "foreign", view: sampling(3, 41) });
  expect(state.hand.drag?.grip).toBe("a");
});
