// 選んだマーカーがどれか: 確か・待っている・失った。取り違えないことは、src/test/lineWalk.test.tsx が、でたらめに混ぜて確かめる。
import { expect, test } from "vitest";
import { MARKERS as M } from "../test/warpFixtures";
import { createTrail, sameMarkers } from "./markerTrail";

const NEXT = { frame: 24_480, beat: 1 };
const STEPPED = [M[0], NEXT, M[2]];
/** 選んだマーカーを `NEXT` へ動かしたのと同じ姿のものが、ほかの並びの中にある。 */
const ELSEWHERE = [NEXT, { frame: 48_000, beat: 3 }];

test("two rows are the same only marker by marker", () => {
  expect(sameMarkers(M, [...M])).toBe(true);
  expect(sameMarkers(M, M.slice(0, 2))).toBe(false);
  expect(sameMarkers(M, STEPPED)).toBe(false);
});

test("a marker is found by how it was last seen, and not at all once it was lost", () => {
  const trail = createTrail();
  expect(trail.locate([M[1], M[2]], M[1])).toBe(0);
  expect(trail.locate(STEPPED, M[1])).toBeNull();
  expect(trail.locate(M, null)).toBeNull();
});

test("where a move was sent to counts only for the next request, until it is known to have passed", () => {
  const trail = createTrail();
  const attempt = trail.send(M, STEPPED, 1);
  expect([trail.isWaiting(), trail.locate(STEPPED, M[1]), trail.locateSending(STEPPED, M[1])]).toEqual([true, null, 1]);
  attempt.passed(STEPPED);
  expect([trail.isWaiting(), trail.locate(STEPPED, null)]).toEqual([false, 1]);
  // Undo で戻った並びも、知っている。
  expect(trail.locate([...M], null)).toBe(1);
  expect(trail.locate(ELSEWHERE, M[1])).toBeNull();
});

test("a refused place is forgotten, and so is one the answer does not show", () => {
  const trail = createTrail();
  trail.send(M, STEPPED, 1).refused();
  expect([trail.isWaiting(), trail.locateSending(STEPPED, M[1])]).toEqual([false, null]);
  trail.send(M, STEPPED, 1).passed(ELSEWHERE);
  expect(trail.locate(ELSEWHERE, M[1])).toBeNull();
});

const at = (step: number) => ({ frame: 24_000 + step, beat: 1 });
const row = (step: number) => [M[0], at(step), M[2]];

test("only the last 128 rows are remembered", () => {
  const trail = createTrail();
  for (let step = 0; step < 130; step += 1) trail.send(row(step), row(step + 1), 1).passed(row(step + 1));
  expect([trail.locate(row(2), null), trail.locate(row(3), null), trail.locate(row(130), null)]).toEqual([null, 1, 1]);
});
