// エンベロープの依頼が当てにすること: 点を番号で指すものは、並びが見ていたまま。足す点は、その拍が見ていたまま。
import { slots } from "../test/summary";
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { at, CUTOFF, drawn, laneFor } from "../test/laneFixtures";
import type { EnvelopePoint, Project } from "../types";
import { commandsOf, isFromNow, type Action } from "./action";
import { choose, pickedBy } from "./laneChoice";
import { clearDrawn, movePoints, putPoint } from "./laneCommands";
import { checkedRequest } from "./premise";

const POINTS = [at(0, 200), at(1, 800)];
const song = (points: EnvelopePoint[]) => drawn(points.length === 0 ? [] : [{ target: CUTOFF, points }]);
const lane = laneFor(CUTOFF, POINTS);
/** `first` から最後の点までを選んだもの。選び直すたびに、跡は新しい。 */
const move = (first: number) => {
  const picked = pickedBy(choose(lane, 1, { anchor: first, from: null }), lane);
  return picked && movePoints(picked, to);
};
const to = POINTS.with(1, at(2, 800));
const goes = (action: Action | null, now: Project) => {
  const base = view({ project: now, revision: 7 });
  const commands = action === null ? [] : commandsOf(action, now);
  const seen = action !== null && isFromNow(action) ? base : view({ project: song(POINTS) });
  return commands.length > 0 && checkedRequest(commands, seen, base) !== null;
};

test("moving, removing and clearing need the points that were seen", () => {
  const commands = [move(1), move(0), clearDrawn(lane)];
  expect(commands).not.toContain(null);
  for (const command of commands) {
    expect(goes(command, song(POINTS))).toBe(true);
    expect(goes(command, song([at(0, 200), at(0.5, 1), at(1, 800)]))).toBe(false);
    expect(goes(command, song(POINTS.with(1, at(1, 900))))).toBe(false);
    expect(goes(command, song([]))).toBe(false);
    expect(goes(command, drawn([], { clips: slots([null, null]) }))).toBe(false);
  }
});

test("a point is put only on a beat that is as it was seen, whatever the others do", () => {
  const add = putPoint(lane, { points: [...POINTS, at(3, 400)], index: 2 });
  expect(goes(add, song([]))).toBe(true);
  expect(goes(add, song([at(0, 300)]))).toBe(true);
  expect(goes(add, song([at(3, 500)]))).toBe(false);
  const reshape = putPoint(lane, { points: POINTS.with(1, at(1, 800, "hold")), index: 1 });
  expect(goes(reshape, song(POINTS))).toBe(true);
  expect(goes(reshape, song([at(0, 200)]))).toBe(false);
  expect(goes(add, drawn([], { clips: slots([null, null]) }))).toBe(false);
});

test("what points into a clip needs the length that was seen; clearing the line does not", () => {
  const shorter = drawn([{ target: CUTOFF, points: POINTS }], { length: 0.5 });
  const add = putPoint(lane, { points: [...POINTS, at(3, 400)], index: 2 });
  expect([move(1), add, clearDrawn(lane)].map((command) => goes(command, shorter))).toEqual([false, false, true]);
});
