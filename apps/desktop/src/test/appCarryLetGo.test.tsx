// クリップとデバイスを運んで離したあと: 答えが来るまで、行き先を見せておく。通らなかったら・行き先が替わったら、消える。
import { act } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, external } from "./appHarness";
import { CHAIN, down, hold, move, openChain, panel, up } from "./chainHarness";
import { clip, project, track } from "./fixtures";
import { carry, changed, commandsSent, marks, openSession, release, RIFF, slot, song } from "./moveHarness";

vi.mock(import("../api"));

/** いま見えている、元と行き先の印。 */
const shown = () => [marks("Bass シーン1"), marks("Drums シーン1")];
const HELD = [["lifted", "carrying"], ["landing"]];

test("a clip that was let go shows where it goes until the answer, and then is there", async () => {
  await openSession();
  const answer = hold();
  release(carry("Drums シーン1"));
  expect(shown()).toEqual(HELD);
  expect(slot("Drums シーン1").textContent).toContain("→ Riff");
  await answer();
  expect(await commandsSent()).toHaveLength(1);
  expect(shown()).toEqual([[], []]);
  expect(slot("Drums シーン1").textContent).toContain("Riff");
});

test("a copy leaves no mark behind when it has landed", async () => {
  await openSession();
  const answer = hold();
  release(carry("Drums シーン1", { altKey: true }), { altKey: true });
  expect(shown()).toEqual([["lifted", "copying"], ["landing"]]);
  await answer();
  expect(shown()).toEqual([[], []]);
});

test("a refused move takes the mark off, and the clip stays", async () => {
  await openSession();
  answering({ kind: "rejected", message: "no" });
  const refuse = hold();
  release(carry("Drums シーン1"));
  expect(shown()).toEqual(HELD);
  await refuse();
  expect(shown()).toEqual([[], []]);
  expect(slot("Bass シーン1").textContent).toContain("Riff");
});

test("a place that others fill meanwhile is no longer shown as the place to land, also when it is empty again", async () => {
  await openSession();
  hold();
  release(carry("Drums シーン1"));
  changed(1, { project: song([RIFF, null], [clip({ id: 99, name: "Other" }), null]) });
  expect(shown()).toEqual([[], []]);
  changed(2, { project: song() });
  expect(shown()).toEqual([[], []]);
});

/** 並べ替えのつまみ。行の高さ 20 px が並んでいることにする。 */
function gripOf(name: string) {
  for (const [at, item] of panel().getAllByRole("listitem").entries())
    vi.spyOn(item, "getBoundingClientRect").mockReturnValue(new DOMRect(0, at * 20, 300, 20));
  return panel().getByRole("button", { name: `${name} を並べ替える` });
}

/** 掴んだ印と、入る場所の印の付いている行。 */
const lines = (mark: string) =>
  panel()
    .getAllByRole("listitem")
    .flatMap((item, at) => (item.classList.contains(mark) ? [at] : []));

test("a device that was let go shows the place it goes to until the answer, and not after a change by others", async () => {
  await openChain();
  const letGo = () => {
    const grip = gripOf("Bass 6 EQ");
    down(grip, 0, 110);
    move(grip, 0, 25);
    const held = [lines("dragging"), lines("drop-before")];
    up(grip, 0, 25);
    return held;
  };
  const refuse = hold();
  answering({ kind: "rejected", message: "no" });
  const held = letGo();
  expect(held).toEqual([[5], [1]]);
  expect([lines("dragging"), lines("drop-before")]).toEqual(held);
  await refuse();
  expect([lines("dragging"), lines("drop-before")]).toEqual([[], []]);

  hold();
  expect(letGo()).toEqual(held);
  act(() => {
    external({ project: project({ tracks: [track({ devices: CHAIN.toReversed() })] }), revision: 5 }, { op: "show" });
  });
  expect(lines("dragging")).toEqual([]);
});
