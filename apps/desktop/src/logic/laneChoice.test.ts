import { expect, test } from "vitest";
import { at, CUTOFF, laneFor } from "../test/laneFixtures";
import { present } from "../test/present";
import { view } from "../test/fixtures";
import type { Points } from "./lanePoints";
import { adding, choose, everything, liveChoice, neighbour, pickedBy, type Choice } from "./laneChoice";

const here = laneFor(CUTOFF, [at(0, 100), at(1, 200), at(2, 300), at(5, 400)]);
const on = (points: Points) => ({ ...here, points });
const start = (head: number, anchor = head) => choose(here, head, { anchor, from: null });
const spanOf = (choice: Choice | null, lane = here) => {
  const picked = pickedBy(choice, lane);
  return picked && [picked.first, picked.last];
};

test("a choice ends when its number could mean another point, however many there are", () => {
  const choice = start(1);
  expect(liveChoice(choice, here)).toBe(choice);
  expect(liveChoice(choice, on(here.points.map((point) => ({ ...point }))))).toBe(choice);
  expect(liveChoice(choice, on(here.points.with(1, at(1.5, 700))))).toBeNull();
  expect(liveChoice(choice, on(here.points.toSpliced(1, 1)))).toBeNull();
  expect(liveChoice(choice, { ...here, key: "other" })).toBeNull();
  expect(liveChoice(choice, { ...here, at: { track: 10, clip: 51 } })).toBeNull();
  expect(liveChoice(choice, { ...here, length: 0.5 })).toBeNull();
});

test("a choice goes on through moves of its own, also into the next choice", () => {
  const choice = start(1);
  const moved = here.points.with(1, at(1.5, 200));
  pickedBy(choice, here)?.becomes(moved);
  expect(liveChoice(choice, on(moved))).toBe(choice);
  // 答えが届く前に選び直しても、送ったものは自分のもの。
  const wider = neighbour(choice, here, 1, true);
  expect(spanOf(wider, on(moved))).toEqual([1, 2]);
  expect(spanOf(everything(choice, here), on(moved))).toEqual([0, 2]);
  expect(spanOf(start(1), on(moved))).toBeNull();
});

test("an added point is chosen as soon as it is let go, and not at all when it was refused", () => {
  const next = { points: here.points.toSpliced(1, 0, at(0.5, 900)), index: 1 };
  const add = present(adding(here, next));
  expect(add.line).toBe(next.points);
  expect(spanOf(add.choice, on(next.points))).toEqual([1, 1]);
  // 足す前の並びでは、同じ番号は、別の点。
  expect(spanOf(add.choice)).toBeNull();
  expect(liveChoice(add.choice, here)).toBeNull();
  add.action.passed?.(view());
  expect(liveChoice(add.choice, on(next.points))).toBe(add.choice);
  expect(liveChoice(add.choice, on(next.points.with(1, at(0.75, 900))))).toBeNull();
  const refused = present(adding(here, next));
  refused.action.refused?.(true);
  expect(liveChoice(refused.choice, on(next.points))).toBeNull();
  expect(adding(here, null)).toBeNull();
});

test("keys go from point to point, extend from the first one, and stay off the hidden ones", () => {
  expect(neighbour(null, here, 1, false)).toMatchObject({ head: 0 });
  expect(neighbour(null, here, -1, false)).toMatchObject({ head: 2 });
  expect(neighbour(start(2), here, 1, false)).toMatchObject({ head: 2, anchor: 2 });
  const wide = neighbour(start(1), here, 1, true);
  expect(spanOf(wide)).toEqual([1, 2]);
  expect(spanOf(neighbour(wide, here, -1, true))).toEqual([1, 1]);
  expect(spanOf(neighbour(wide, here, -1, false))).toEqual([1, 1]);
  expect(spanOf(neighbour(start(1), here, -1, true))).toEqual([0, 1]);
  expect(spanOf(everything(null, here))).toEqual([0, 2]);
  expect(neighbour(null, on([]), 1, false)).toBeNull();
  expect(everything(null, on([]))).toBeNull();
});
