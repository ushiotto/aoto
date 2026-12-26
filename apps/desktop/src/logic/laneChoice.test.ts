import { expect, test } from "vitest";
import { at } from "../test/laneFixtures";
import { awaiting, choose, everything, liveChoice, neighbour, spanOf } from "./laneChoice";

const here = { key: "k", length: 4, points: [at(0, 1), at(1, 2), at(2, 3), at(5, 4)] };
const after = { ...here, points: here.points.toSpliced(1, 0, at(0.5, 9)) };

test("a choice ends when its number could mean another point", () => {
  const choice = choose(here, 1);
  expect(liveChoice(choice, here)).toBe(choice);
  expect(liveChoice(choice, { ...here, points: here.points.with(1, at(1.5, 7)) })).toBe(choice);
  expect(liveChoice(choice, after)).toBeNull();
  expect(liveChoice(choice, { ...here, key: "other" })).toBeNull();
  expect(liveChoice(choice, { ...here, length: 0.5 })).toBeNull();
});

test("an added point is chosen when it arrives, and only that one", () => {
  const waiting = awaiting(here, 1, 0.5);
  expect(spanOf(waiting)).toBeNull();
  expect(liveChoice(waiting, here)).toBe(waiting);
  expect(spanOf(liveChoice(waiting, after))).toEqual({ first: 1, last: 1 });
  expect(liveChoice(waiting, { ...after, points: after.points.with(1, at(0.75, 9)) })).toBeNull();
  expect(liveChoice(waiting, { ...here, points: [] })).toBeNull();
});

test("keys go from point to point, extend from the first one, and stay off the hidden ones", () => {
  expect(neighbour(null, here, 1, false)).toMatchObject({ head: 0 });
  expect(neighbour(null, here, -1, false)).toMatchObject({ head: 2 });
  expect(neighbour(choose(here, 2), here, 1, false)).toMatchObject({ head: 2, anchor: 2 });
  const wide = neighbour(choose(here, 1), here, 1, true);
  expect(spanOf(wide)).toEqual({ first: 1, last: 2 });
  expect(spanOf(neighbour(wide, here, -1, true))).toEqual({ first: 1, last: 1 });
  expect(spanOf(neighbour(wide, here, -1, false))).toEqual({ first: 1, last: 1 });
  expect(spanOf(neighbour(choose(here, 1), here, -1, true))).toEqual({ first: 0, last: 1 });
  expect(spanOf(everything(here))).toEqual({ first: 0, last: 2 });
  expect(neighbour(null, { ...here, points: [] }, 1, false)).toBeNull();
  expect(everything({ ...here, points: [] })).toBeNull();
});
