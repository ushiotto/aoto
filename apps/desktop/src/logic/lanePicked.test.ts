// 点は、見ていた並びと一緒にしか指せない。並びがほかのだれかに変えられたら、同じ番号でも、もう何も指さない。
import { slots } from "../test/summary";
import { expect, test } from "vitest";
import { at, CUTOFF, drawn, laneFor } from "../test/laneFixtures";
import { PickedPoints, trailFrom } from "./lanePicked";

const POINTS = [at(0, 200), at(1, 800), at(2, 400, "hold")];
const lane = laneFor(CUTOFF, POINTS);
const one = { first: 1, last: 1 };
const pick = (span = one) => PickedPoints.in(lane, span, trailFrom(POINTS), {});
const song = (points: typeof POINTS, length = 4) => drawn([{ target: CUTOFF, points }], { length });

test("only points that are there and seen can be pointed at", () => {
  expect(pick()).toMatchObject({ first: 1, last: 1 });
  for (const span of [
    { first: -1, last: 0 },
    { first: 2, last: 1 },
    { first: 2, last: 3 },
  ])
    expect(pick(span)).toBeNull();
  expect(PickedPoints.in(lane, one, trailFrom([at(0, 200), at(1, 801), at(2, 400, "hold")]), {})).toBeNull();
  expect(PickedPoints.in({ ...lane, length: 0.5 }, one, trailFrom(POINTS), {})).toBeNull();
});

test("the same number in another list, clip, target or length points at nothing", () => {
  const picked = pick();
  expect(picked?.of(song(POINTS))).toMatchObject({ first: 1, last: 1 });
  expect(picked?.of(song([at(0, 200), at(2, 400), at(3, 900)]))).toBeNull();
  expect(picked?.of(song(POINTS, 0.5))).toBeNull();
  expect(picked?.of(song(POINTS, 8))).toBeNull();
  expect(picked?.of(drawn([]))).toBeNull();
  expect(picked?.of(drawn([], { clips: slots([null, null]) }))).toBeNull();
  expect(picked?.now({ ...lane, key: "other" })).toBeNull();
  expect(picked?.now({ ...lane, at: { track: 10, clip: 51 } })).toBeNull();
  expect(picked?.now(null)).toBeNull();
});

test("a move of one's own is known from when it is sent, and forgotten when it did not pass", () => {
  const picked = pick();
  const next = POINTS.with(1, at(1.5, 800));
  const [first, second] = [picked?.becomes(next), picked?.becomes(next)];
  expect(picked?.of(song(next))).not.toBeNull();
  first?.refused();
  expect(picked?.of(song(next))).not.toBeNull();
  second?.refused();
  expect(picked?.of(song(next))).toBeNull();
  expect(picked?.of(song(POINTS))).not.toBeNull();
  picked?.becomes(next).passed();
  picked?.becomes(next).refused();
  expect(picked?.of(song(next))).not.toBeNull();
});

test("moves of one's own are followed, back and forth, but only so far back", () => {
  const picked = pick();
  const step = (index: number) => POINTS.with(1, at(1 + index / 1000, 800));
  picked?.becomes(step(1)).passed();
  expect(picked?.of(song(step(1)))?.lane.points[1]?.beat).toBe(1.001);
  expect(picked?.of(song(POINTS))).not.toBeNull();
  expect(picked?.of(song(step(2)))).toBeNull();
  for (let index = 2; index < 200; index += 1) picked?.becomes(step(index)).passed();
  expect(picked?.of(song(step(199)))).not.toBeNull();
  expect(picked?.of(song(step(3)))).toBeNull();
});
