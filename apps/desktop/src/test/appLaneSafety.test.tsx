// エンベロープの欄は、見ていた点だけを動かす・消す: 並びが画面の外で替わったら、同じ番号でも別の点には触らない。
import { fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { yOf } from "../logic/laneDrawing";
import { answering } from "./appHarness";
import { down, hold, move, settled, up } from "./chainHarness";
import { sentAll } from "./clipHarness";
import { at, CUTOFF, drawn, laneFor, PAN } from "./laneFixtures";
import { changed, drag, lane, openLane, plot, POINTS, reading, undoingTo } from "./laneHarness";

vi.mock(import("../api"));

const { scale } = laneFor(CUTOFF);
const y = (hz: number) => yOf(scale.heightOf(hz));
const commands = () => sentAll().map(({ command }) => command);
const types = () => commands().map(({ type }) => type);
const line = (...points: Parameters<typeof at>[]) => drawn([{ target: CUTOFF, points: points.map((p) => at(...p)) }]);
const chosen = () => lane().queryAllByRole("option", { selected: true });

/** 2 つめの点 (1 拍) を選んで、フォーカスを絵に置く。 */
async function pickSecond() {
  const user = await openLane();
  plot().focus();
  await user.keyboard("{Meta>}{ArrowRight}{ArrowRight}{/Meta}");
  expect(reading()).toMatch(/^点 2 \/ 3/u);
  return user;
}

test.each(["{Delete}", "{ArrowRight}", "{ArrowUp}"])(
  "%s after an undo that is still on its way touches no other point",
  async (key) => {
    const user = await pickSecond();
    undoingTo(line([0, 200], [2, 400], [3, 900]));
    const release = hold();
    await user.keyboard("{Meta>}z{/Meta}");
    await user.keyboard(key);
    await release();
    expect(types()).toEqual(["undo"]);
    expect(chosen()).toEqual([]);
  },
);

test("an undo that only shortens the clip saves the hidden point from delete", async () => {
  const user = await pickSecond();
  undoingTo(drawn([{ target: CUTOFF, points: POINTS }], { length: 0.5 }));
  const release = hold();
  await user.keyboard("{Meta>}z{/Meta}{Delete}");
  await release();
  expect(types()).toEqual(["undo"]);
});

test("another program that puts as many points in place takes the selection away", async () => {
  const user = await pickSecond();
  changed(line([0, 200], [2, 400], [3, 900]), 1);
  expect(chosen()).toEqual([]);
  await user.keyboard("{Delete}{ArrowRight}");
  await settled();
  expect(commands()).toEqual([]);
});

test("a selection goes on through its own moves, their undo, and a group", async () => {
  const user = await pickSecond();
  const release = hold();
  await user.keyboard("{ArrowRight}{ArrowRight}{Meta>}{Shift>}{ArrowRight}{/Shift}{/Meta}{ArrowRight}");
  await release();
  expect(commands()).toMatchObject([
    { type: "envelope_move_point", point: 2, beat: 1.25 },
    { type: "envelope_move_point", point: 2, beat: 1.5 },
    { type: "envelope_set", points: [{ beat: 0 }, { beat: 1.75 }, { beat: 2.25 }] },
  ]);
  expect(chosen()).toHaveLength(2);
  undoingTo(line([0, 200], [1.5, 800], [2, 400, "hold"]));
  await user.keyboard("{Meta>}z{/Meta}");
  await settled();
  expect(chosen()).toHaveLength(2);
});

test("while a new point is held, no key and no button reaches the points that are there", async () => {
  const user = await openLane();
  plot().focus();
  down(plot(), 50, y(2000));
  await user.keyboard("{Delete}{ArrowRight}{ArrowUp}{Enter}{Meta>}a{/Meta}");
  await settled();
  expect(commands()).toEqual([]);
  expect(lane().queryByRole("textbox")).toBeNull();
  fireEvent.click(lane().getByRole("button", { name: "× 点" }));
  await settled();
  expect(commands()).toEqual([]);
  up(plot(), 50, y(2000));
  await settled();
  expect(types()).toEqual(["envelope_set_point"]);
});

test("escape still ends a drag that adds", async () => {
  const user = await openLane();
  plot().focus();
  down(plot(), 50, y(2000));
  await user.keyboard("{Escape}");
  up(plot(), 50, y(2000));
  await settled();
  expect(commands()).toEqual([]);
});

test("a value that is only looked at stays as it is", async () => {
  const user = await openLane(drawn([{ target: PAN, points: [at(0, 0.123)] }]), PAN);
  plot().focus();
  await user.keyboard("{Meta>}{ArrowRight}{/Meta}{Enter}");
  expect(lane().getByRole("textbox")).toHaveProperty("value", "R12.3");
  await user.keyboard("{Enter}");
  await settled();
  expect(commands()).toEqual([]);
});

test("a point that was just added stays chosen for as many arrows as one likes", async () => {
  const user = await openLane();
  plot().focus();
  await drag([300, y(2000)], [300, y(2000)]);
  await user.keyboard("{ArrowRight}");
  await settled();
  await user.keyboard("{ArrowRight}");
  await settled();
  await user.keyboard("{ArrowRight}");
  await settled();
  expect(commands().slice(1)).toMatchObject([{ beat: 3.25 }, { beat: 3.5 }, { beat: 3.75 }]);
  expect(reading()).toMatch(/^点 4 \/ 4/u);
});

test("a point the app refused is not chosen when another program adds it later", async () => {
  await openLane();
  answering({ kind: "rejected", message: "no" });
  await drag([300, y(2000)], [300, y(2000)]);
  const added = commands()[0];
  expect(added).toMatchObject({ type: "envelope_set_point", point: { beat: 3 } });
  changed(line([0, 200], [1, 800], [2, 400, "hold"], [3, 2000]), 1);
  expect(chosen()).toEqual([]);
});

test("⇧ counts when the button goes down, on the way, and when it is let go", async () => {
  await openLane();
  await drag([31, y(2000)], [31, y(2000)], { shiftKey: true });
  expect(commands()[0]).toMatchObject({ point: { beat: 0.31 } });
});

test("⇧ held on the way moves finely, and let go it snaps again", async () => {
  await openLane();
  down(plot(), 100, y(800));
  move(plot(), 141, y(800), { shiftKey: true });
  expect(reading()).toMatch(/1\.41 拍目/u);
  move(plot(), 141, y(800));
  expect(reading()).toMatch(/1\.5 拍目/u);
  up(plot(), 142, y(800), { shiftKey: true });
  await settled();
  expect(commands()).toMatchObject([{ type: "envelope_move_point", beat: 1.42 }]);
});

test("a release counts even when no move came before it", async () => {
  await openLane();
  down(plot(), 100, y(800));
  up(plot(), 150, y(800));
  await settled();
  expect(commands()).toMatchObject([{ type: "envelope_move_point", point: 2, beat: 1.5 }]);
});

test("another selection moved at once is an undo step of its own", async () => {
  const user = await pickSecond();
  await user.keyboard("{Meta>}{Shift>}{ArrowLeft}{/Shift}{/Meta}{ArrowRight}{ArrowRight}");
  await user.keyboard("{Meta>}{ArrowRight}{/Meta}{Meta>}{Shift>}{ArrowRight}{/Shift}{/Meta}{ArrowRight}");
  await settled();
  const keys = sentAll().map(({ gesture }) => gesture);
  expect(sentAll().map(({ command }) => command.type)).toEqual(["envelope_set", "envelope_set", "envelope_set"]);
  expect(keys[0]).toBe(keys[1]);
  expect(keys[2]).not.toBe(keys[1]);
});

test("a group that moves carries the points beyond the end along untouched", async () => {
  const user = await openLane(drawn([{ target: CUTOFF, points: [...POINTS, at(5, 1000), at(6, 2000)] }]));
  plot().focus();
  await user.keyboard("{Meta>}a{/Meta}{ArrowRight}");
  await settled();
  expect(commands()).toMatchObject([
    {
      type: "envelope_set",
      points: [at(0.25, 200), at(1.25, 800), at(2.25, 400, "hold"), at(5, 1000), at(6, 2000)],
    },
  ]);
});

test("the last of 4096 points is reached, counted and pointed at, with 64 elements", async () => {
  const many = Array.from({ length: 4096 }, (_, index) => at(index / 1024, 200));
  const user = await openLane(drawn([{ target: CUTOFF, points: many }]));
  plot().focus();
  await user.keyboard("{Meta>}{ArrowLeft}{/Meta}");
  const options = lane().getAllByRole("option");
  expect(options).toHaveLength(64);
  const last = options.at(-1);
  expect([last?.getAttribute("aria-posinset"), last?.getAttribute("aria-setsize")]).toEqual(["4096", "4096"]);
  expect(plot().getAttribute("aria-activedescendant")).toBe(last?.id);
});

test("a line that drives nothing is not drawn as if it did", async () => {
  await openLane(drawn([{ target: PAN, points: [at(4, 1)] }]), PAN);
  expect(plot().querySelector(".lane-line")?.getAttribute("d")).toBe("");
  expect(plot().querySelector(".lane-rest")).not.toBeNull();
  move(plot(), 200, 40);
  expect(reading()).toBe("2 拍目 · C");
});
