// エンベロープの依頼が当てにすること: 点を番号で指すものは、並びが見ていたまま。足す点は、その拍が見ていたまま。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { at, CUTOFF, drawn, laneFor } from "../test/laneFixtures";
import type { EnvelopePoint, Project } from "../types";
import type { SentCommand } from "./action";
import { clearLane, movePoints, putPoint, removePoints } from "./laneCommands";
import { checkedRequest } from "./premise";

const POINTS = [at(0, 200), at(1, 800)];
const song = (points: EnvelopePoint[]) => drawn(points.length === 0 ? [] : [{ target: CUTOFF, points }]);
const lane = laneFor(CUTOFF, POINTS);
const one = { first: 1, last: 1 };
const to = POINTS.with(1, at(2, 800));
const goes = (command: SentCommand | null, now: Project) =>
  command !== null &&
  checkedRequest([command], view({ project: song(POINTS) }), view({ project: now, revision: 7 })) !== null;

test("moving, removing and clearing need the points that were seen", () => {
  const commands = [
    movePoints(lane, one, to),
    movePoints(lane, { first: 0, last: 1 }, to),
    removePoints(lane, one),
    clearLane(lane),
  ];
  expect(commands).not.toContain(null);
  for (const command of commands) {
    expect(goes(command, song(POINTS))).toBe(true);
    expect(goes(command, song([at(0, 200), at(0.5, 1), at(1, 800)]))).toBe(false);
    expect(goes(command, song(POINTS.with(1, at(1, 900))))).toBe(false);
    expect(goes(command, song([]))).toBe(false);
    expect(goes(command, drawn([], { clips: [null, null] }))).toBe(false);
  }
});

test("a point is put only on a beat that is as it was seen, whatever the others do", () => {
  const add = putPoint(lane, [...POINTS, at(3, 400)], 2);
  expect(goes(add, song([]))).toBe(true);
  expect(goes(add, song([at(0, 300)]))).toBe(true);
  expect(goes(add, song([at(3, 500)]))).toBe(false);
  const reshape = putPoint(lane, POINTS.with(1, at(1, 800, "hold")), 1);
  expect(goes(reshape, song(POINTS))).toBe(true);
  expect(goes(reshape, song([at(0, 200)]))).toBe(false);
  expect(goes(add, drawn([], { clips: [null, null] }))).toBe(false);
});
