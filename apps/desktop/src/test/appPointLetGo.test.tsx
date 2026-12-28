// エンベロープの点のドラッグの、離したあと: 答えが来るまで、離したところに描き、描いたとおりに押せる。通らなかったら、もとの場所に戻る。
import { act, fireEvent } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { yOf } from "../logic/laneDrawing";
import { answering } from "./appHarness";
import { down, hold, move, settled, up } from "./chainHarness";
import { commandsSent } from "./clipHarness";
import { at, CUTOFF, drawn, laneFor } from "./laneFixtures";
import { changed, drag, lane, openLane, plot, POINTS, reading } from "./laneHarness";

vi.mock(import("../api"));

afterEach(() => {
  vi.useRealTimers();
});

const { scale } = laneFor(CUTOFF);
const y = (hz: number) => yOf(scale.heightOf(hz));
const dots = () => document.querySelector(".lane-dots")?.getAttribute("d");
const points = () => [dots(), reading(), lane().queryAllByRole("option", { selected: true }).length];
const pull = (from: number, x: number) => {
  down(plot(), from, y(800));
  move(plot(), x, y(800));
  up(plot(), x, y(800));
};

test.each([
  [
    "moved",
    () => {
      pull(100, 150);
    },
  ],
  [
    "added",
    () => {
      down(plot(), 300, y(2000));
      up(plot(), 300, y(2000));
    },
  ],
])("a point that was %s stays where it was let go, and chosen, until the answer", async (_, letGo) => {
  await openLane();
  const first = dots();
  const release = hold();
  letGo();
  const between = points();
  expect(between[0]).not.toBe(first);
  expect(between[2]).toBe(1);
  await release();
  expect(points()).toEqual(between);
});

test("two drags of a point at once are both sent, and a refused one takes the next with it", async () => {
  await openLane();
  const release = hold();
  pull(100, 150);
  pull(150, 175);
  await release();
  expect(commandsSent()).toMatchObject([{ beat: 1.5 }, { beat: 1.75 }]);
  const before = dots();
  answering({ kind: "rejected", message: "no" });
  const refuse = hold();
  pull(175, 125);
  pull(125, 150);
  await refuse();
  expect(commandsSent()).toHaveLength(3);
  expect(dots()).toBe(before);
});

test("a move whose answer never comes is not drawn for ever", async () => {
  await openLane();
  const before = dots();
  vi.mocked(api.execute).mockImplementationOnce(() => new Promise(() => {}));
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  pull(100, 150);
  await act(() => vi.advanceTimersByTimeAsync(5000));
  expect(dots()).not.toBe(before);
  await act(() => vi.advanceTimersByTimeAsync(60_000));
  expect(dots()).toBe(before);
});

test("a point drag ends when the lane is no longer as large as when the point was taken", async () => {
  await openLane();
  for (const box of [new DOMRect(0, 0, 200, 80), new DOMRect(0, 0, 400, 40), new DOMRect(10, 0, 400, 80)]) {
    down(plot(), 100, y(800));
    move(plot(), 150, y(800));
    const spy = vi.spyOn(plot(), "getBoundingClientRect");
    spy.mockReturnValue(box);
    up(plot(), 150, y(800));
    spy.mockReturnValue(new DOMRect(0, 0, 400, 80));
  }
  await settled();
  expect(commandsSent()).toEqual([]);
});

test("a point put by others where a move was refused is not the chosen one", async () => {
  await openLane();
  answering({ kind: "rejected", message: "no" });
  await drag([100, y(800)], [150, y(800)]);
  expect(lane().getAllByRole("option", { selected: true })).toHaveLength(1);
  changed(drawn([{ target: CUTOFF, points: POINTS.with(1, at(1.5, 800)) }]), 1);
  expect(lane().queryAllByRole("option", { selected: true })).toEqual([]);
});

test("the line cleared right after a drag is cleared, and is gone at once", async () => {
  await openLane();
  const release = hold();
  pull(100, 150);
  fireEvent.click(lane().getByRole("button", { name: "線を消す" }));
  expect(lane().queryAllByRole("option")).toEqual([]);
  await release();
  await settled();
  expect(commandsSent().map(({ type }) => type)).toEqual(["envelope_move_point", "envelope_clear"]);
});
