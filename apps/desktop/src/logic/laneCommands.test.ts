import { expect, test } from "vitest";
import { at, CUTOFF, CUTOFF_KEY, drawn, FILTER, laneFor, RATE } from "../test/laneFixtures";
import {
  addPoint,
  clearLane,
  deletePoints,
  liveTyping,
  movePoints,
  putPoint,
  raisePoints,
  removePoints,
  shapePoints,
  stepPoints,
  typeValue,
  typingAt,
} from "./laneCommands";

const REFS = {
  track: { id: 10 },
  scene: { clip: 50 },
  target: { type: "device_param", device: { id: 1004 }, param: "cutoff_hz" },
};
const POINTS = [at(0, 200), at(1, 800), at(2, 400, "hold")];
const lane = laneFor(CUTOFF, POINTS);
const one = (index: number) => ({ first: index, last: index });
const spot = (first: number, last = first, count = 3) => ({ at: lane.at, key: CUTOFF_KEY, first, last, count });
const now = drawn([{ target: CUTOFF, points: POINTS }]);

test("one point moves by its number, several by writing the envelope once", () => {
  expect(movePoints(lane, one(1), POINTS.with(1, at(1.5, 900)))).toEqual({
    type: "envelope_move_point",
    ...REFS,
    point: 2,
    beat: 1.5,
    value: 900,
  });
  const to = [at(0, 200), at(1.25, 800), at(2.25, 400, "hold")];
  expect(movePoints(lane, { first: 1, last: 2 }, to)).toEqual({ type: "envelope_set", ...REFS, points: to });
  expect(movePoints(lane, one(1), POINTS)).toBeNull();
});

test("the last points go with the envelope, and a line to off is mended in the same step", () => {
  expect(removePoints(lane, one(1))).toEqual({ type: "envelope_remove_point", ...REFS, point: 2 });
  expect(removePoints(lane, { first: 0, last: 1 })).toEqual({ type: "envelope_set", ...REFS, points: POINTS.slice(2) });
  expect(removePoints(lane, { first: 0, last: 2 })).toEqual({ type: "envelope_clear", ...REFS });
  expect(clearLane(lane)).toEqual({ type: "envelope_clear", ...REFS });
  expect(removePoints(lane, one(7))).toBeNull();
  const off = laneFor(RATE, [at(0, 900), at(1, 500, "hold"), at(2, 0, "hold")]);
  expect(removePoints(off, one(1))).toMatchObject({ type: "envelope_set", points: [{ shape: "hold" }, {}] });
});

test("a shape is one step, for one point or several", () => {
  expect(shapePoints(lane, one(0), "hold")).toEqual({
    type: "envelope_set_point",
    ...REFS,
    point: at(0, 200, "hold"),
  });
  expect(shapePoints(lane, { first: 0, last: 1 }, "hold")).toMatchObject({ type: "envelope_set" });
  expect(shapePoints(lane, one(2), "hold")).toBeNull();
  expect(shapePoints(laneFor(FILTER, [at(0, "off", "hold")]), one(0), "linear")).toBeNull();
});

test("a typed value moves the point where it stands", () => {
  expect(typeValue(lane, 1, "1200")).toMatchObject({ point: 2, beat: 1, value: 1200 });
  expect(typeValue(lane, 1, "800")).toBeNull();
  expect(typeValue(lane, 1, "loud")).toBeNull();
  expect(typeValue(lane, 9, "100")).toBeNull();
});

test("typing belongs to the point it began on", () => {
  const typing = { key: lane.key, index: 1, count: 3, point: at(1, 800) };
  expect(typingAt(lane, one(1))).toEqual(typing);
  expect(liveTyping(typing, lane)).toBe(typing);
  expect(liveTyping(typing, { ...lane, key: "other" })).toBeNull();
  expect(liveTyping(typing, { ...lane, points: POINTS.with(1, at(1, 801)) })).toBeNull();
  expect(liveTyping(typing, { ...lane, points: POINTS.with(0, at(0, 300)) })).toBe(typing);
  expect(liveTyping(typing, { ...lane, points: [...POINTS, at(3, 1000)] })).toBeNull();
  expect(liveTyping(typing, { ...lane, points: [] })).toBeNull();
  expect(typingAt(lane, null)).toBeNull();
  expect(typingAt(lane, { first: 0, last: 1 })).toBeNull();
  expect(typingAt(laneFor(FILTER, [at(0, "off", "hold")]), one(0))).toBeNull();
});

test("the button adds on the line, or at the value of the knob when there is none", () => {
  expect(addPoint(laneFor(CUTOFF), null)).toEqual({
    beat: 0,
    index: 0,
    command: { type: "envelope_set_point", ...REFS, point: at(0, 1000) },
  });
  expect(addPoint(lane, one(1))).toMatchObject({ beat: 1.5, index: 2 });
  expect(addPoint(lane, null)).toMatchObject({ beat: 3, index: 3, command: { point: { value: 400, shape: "hold" } } });
  expect(putPoint(lane, POINTS, 9)).toBeNull();
});

test("keys work from the points as they are when the request goes", () => {
  expect(stepPoints(spot(1), 1, false)(now)).toMatchObject({ point: 2, beat: 1.25, value: 800 });
  expect(raisePoints(spot(1), 1, false)(now)).toMatchObject({
    point: 2,
    beat: 1,
    value: lane.scale.nudged(800, 1, false),
  });
  expect(deletePoints(spot(1))(now)).toMatchObject({ type: "envelope_remove_point", point: 2 });
  // 点の数が違えば、番号は別の点を指す。
  for (const intent of [stepPoints(spot(1, 1, 4), 1, false), raisePoints(spot(1, 1, 4), 1, false)])
    expect(intent(now)).toBeNull();
  expect(deletePoints(spot(1, 1, 4))(now)).toBeNull();
  expect(stepPoints(spot(0), -1, false)(now)).toBeNull();
});
