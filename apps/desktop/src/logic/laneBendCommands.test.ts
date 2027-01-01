import { expect, test } from "vitest";
import { at, CUTOFF, drawn, laneFor } from "../test/laneFixtures";
import { commandsOf, type Action } from "./action";
import { bendPoints, bendTypingAt, typeBend } from "./laneBendCommands";
import { choose, pickedBy } from "./laneChoice";

const POINTS = [at(0, 200, { curve: 0.5 }), at(1, 800), at(2, 400, "hold"), at(3, 600)];
const lane = laneFor(CUTOFF, POINTS);
function pick(first: number, last = first) {
  const picked = pickedBy(choose(lane, last, { anchor: first, from: null }), lane);
  if (picked === null) throw new Error("the points must be there");
  return picked;
}
const made = (action: Action) => commandsOf(action, drawn([{ target: CUTOFF, points: POINTS }]))[0];

test("one line is written by its point, several by the whole envelope, and a hold by nothing", () => {
  expect(made(bendPoints(pick(0), 1, false))).toMatchObject({
    type: "envelope_set_point",
    point: { beat: 0, value: 200, shape: { curve: 0.55 } },
  });
  expect(made(bendPoints(pick(0, 3), -1, true))).toMatchObject({
    type: "envelope_set",
    points: [{ shape: { curve: 0.49 } }, { shape: { curve: -0.01 } }, { shape: "hold" }, { shape: "linear" }],
  });
  expect(made(bendPoints(pick(2), 1, false))).toBeUndefined();
});

test("a typed bend is in percent, kept as typed beyond the ends, and nothing if it is what was shown", () => {
  expect(made(typeBend(pick(0), "-25 %"))).toMatchObject({ point: { shape: { curve: -0.25 } } });
  expect(made(typeBend(pick(0), "0"))).toMatchObject({ point: { shape: "linear" } });
  expect(made(typeBend(pick(0), "-150"))).toMatchObject({ point: { shape: { curve: -1.5 } } });
  for (const same of ["50", "", "up"]) expect(made(typeBend(pick(0), same))).toBeUndefined();
});

test("only one line can be typed for", () => {
  expect(bendTypingAt(pick(1))).toMatchObject({ what: "bend", point: POINTS[1] });
  expect([bendTypingAt(null), bendTypingAt(pick(0, 1)), bendTypingAt(pick(2)), bendTypingAt(pick(3))]).toEqual([
    null,
    null,
    null,
    null,
  ]);
});
