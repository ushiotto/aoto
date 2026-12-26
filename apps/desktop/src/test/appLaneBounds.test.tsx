// エンベロープの欄の端: クリップの終わりより後ろの点、点の数の上限、何も動かさない線。
import { expect, test, vi } from "vitest";
import { move, settled } from "./chainHarness";
import { commandsSent as commands } from "./clipHarness";
import { at, CUTOFF, drawn, PAN } from "./laneFixtures";
import { lane, openLane, plot, POINTS, reading } from "./laneHarness";

vi.mock(import("../api"));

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
