import { expect, test } from "vitest";
import { present } from "../test/present";
import { at, CUTOFF, drawn, FILTER, laneFor, PAN, RATE } from "../test/laneFixtures";
import type { Project } from "../types";
import { commandsOf, type Action } from "./action";
import { adding, choose, pickedBy } from "./laneChoice";
import type { Lane } from "./lane";
import {
  addPoint,
  clearDrawn,
  deletePoints,
  liveTyping,
  movePoints,
  putPoint,
  raisePoints,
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
function pick(first: number, last = first, on: Lane = lane) {
  const picked = pickedBy(choose(on, last, { anchor: first, from: null }), on);
  if (picked === null) throw new Error("the points must be there");
  return picked;
}
function beginning(picked: ReturnType<typeof pick>) {
  const typing = typingAt(picked);
  if (typing === null) throw new Error("a single number can be typed");
  return typing;
}
/** `project` に送る Command。無ければ null。 */
const made = (action: Action | null | undefined, project: Project) =>
  (action && commandsOf(action, project)[0]) ?? null;
/** ボタンで足したときの Command。 */
const adds = (on: Lane) => made(adding(on, addPoint(on, null))?.action, holding(on));
const holding = (on: Lane) => drawn(on.points.length === 0 ? [] : [{ target: on.target, points: [...on.points] }]);
const now = holding(lane);

test("one point moves by its number, several by writing the envelope once", () => {
  expect(made(movePoints(pick(1), POINTS.with(1, at(1.5, 900))), now)).toEqual({
    type: "envelope_move_point",
    ...REFS,
    point: 2,
    beat: 1.5,
    value: 900,
  });
  const to = [at(0, 200), at(1.25, 800), at(2.25, 400, "hold")];
  expect(made(movePoints(pick(1, 2), to), now)).toEqual({ type: "envelope_set", ...REFS, points: to });
  expect(movePoints(pick(1), POINTS)).toBeNull();
});

test("the last points go with the envelope, and a line to off is mended in the same step", () => {
  expect(made(deletePoints(pick(1)), now)).toEqual({ type: "envelope_remove_point", ...REFS, point: 2 });
  expect(made(deletePoints(pick(0, 1)), now)).toEqual({ type: "envelope_set", ...REFS, points: POINTS.slice(2) });
  expect(made(deletePoints(pick(0, 2)), now)).toEqual({ type: "envelope_clear", ...REFS });
  expect(made(clearDrawn(lane), now)).toEqual({ type: "envelope_clear", ...REFS });
  const off = laneFor(RATE, [at(0, 900), at(1, 500, "hold"), at(2, 0, "hold")]);
  expect(made(deletePoints(pick(1, 1, off)), holding(off))).toMatchObject({
    type: "envelope_set",
    points: [{ shape: "hold" }, {}],
  });
});

test("a shape is one step, for one point or several", () => {
  expect(made(shapePoints(pick(0), "hold"), now)).toEqual({
    type: "envelope_set_point",
    ...REFS,
    point: at(0, 200, "hold"),
  });
  expect(made(shapePoints(pick(0, 1), "hold"), now)).toMatchObject({ type: "envelope_set" });
  expect(made(shapePoints(pick(2), "hold"), now)).toBeNull();
  const filter = laneFor(FILTER, [at(0, "off", "hold")]);
  expect(made(shapePoints(pick(0, 0, filter), "linear"), holding(filter))).toBeNull();
});

test("a typed value moves the point where it stands, and one left as it was opened does nothing", () => {
  expect(made(typeValue(pick(1), "1200"), now)).toMatchObject({ point: 2, beat: 1, value: 1200 });
  expect(made(typeValue(pick(1), "800 Hz"), now)).toBeNull();
  expect(made(typeValue(pick(1), "loud"), now)).toBeNull();
  expect(made(typeValue(pick(0, 1), "1200"), now)).toBeNull();
  const pan = laneFor(PAN, [at(0, 0.123)]);
  expect(made(typeValue(pick(0, 0, pan), pan.scale.edit(0.123)), holding(pan))).toBeNull();
  expect(made(typeValue(pick(0, 0, pan), "R12"), holding(pan))).toMatchObject({ value: 0.12 });
});

test("typing belongs to the point it began on", () => {
  const typing = beginning(pick(1));
  expect(typing.point).toEqual(at(1, 800));
  expect(liveTyping(typing, lane)).toBe(typing);
  expect(liveTyping(typing, { ...lane, key: "other" })).toBeNull();
  expect(liveTyping(typing, { ...lane, points: POINTS.with(1, at(1, 801)) })).toBeNull();
  expect(liveTyping(typing, { ...lane, points: POINTS.with(0, at(0, 300)) })).toBeNull();
  expect(liveTyping(typing, { ...lane, points: [...POINTS, at(3, 1000)] })).toBeNull();
  // 自分で動かした点でも、開いた欄の値は、もう古い。
  const moved = POINTS.with(1, at(1, 900));
  typing.picked.becomes(moved);
  expect(liveTyping(typing, { ...lane, points: moved })).toBeNull();
  expect(typingAt(null)).toBeNull();
  expect(typingAt(pick(0, 1))).toBeNull();
  expect(typingAt(pick(0, 0, laneFor(FILTER, [at(0, "off", "hold")])))).toBeNull();
});

test("the button adds on the line, or at the value of the knob when nothing is driven", () => {
  const empty = laneFor(CUTOFF);
  expect(addPoint(empty, null)).toEqual({ index: 0, points: [at(0, 1000)] });
  expect(adds(empty)).toEqual({ type: "envelope_set_point", ...REFS, point: at(0, 1000) });
  expect(addPoint(lane, pick(1))).toMatchObject({ index: 2, points: [{}, {}, { beat: 1.5 }, {}] });
  expect(addPoint(lane, null)).toMatchObject({ index: 3, points: [{}, {}, {}, at(3, 400, "hold")] });
  const silent = laneFor(PAN, [at(4, 1)]);
  expect(addPoint(silent, null)).toMatchObject({ index: 0, points: [{ value: 0 }, {}] });
  expect(putPoint(lane, { points: POINTS, index: 9 })(now)).toBeNull();
});

test("a point added after off makes the one before it hold, in the same step", () => {
  const off = laneFor(RATE, [at(0, 0)]);
  expect(adds(off)).toMatchObject({
    type: "envelope_set",
    points: [at(0, 0, "hold"), at(1, 0, "hold")],
  });
});

test("keys work from the points as they are when the request goes, if one's own moves made them", () => {
  const picked = pick(1);
  expect(made(stepPoints(picked, 1, false), now)).toMatchObject({ point: 2, beat: 1.25, value: 800 });
  const next = POINTS.with(1, at(1.25, 800));
  const moved = drawn([{ target: CUTOFF, points: next }]);
  expect(made(stepPoints(picked, 1, false), moved)).toBeNull();
  picked.becomes(next).passed();
  expect(made(stepPoints(picked, 1, false), moved)).toMatchObject({ point: 2, beat: 1.5 });
  expect(made(raisePoints(picked, 1, false), now)).toMatchObject({
    point: 2,
    beat: 1,
    value: lane.scale.nudged(800, 1, false),
  });
  const other = drawn([{ target: CUTOFF, points: [at(0, 200), at(2, 400), at(3, 900)] }]);
  for (const intent of [stepPoints(picked, 1, false), raisePoints(picked, 1, false), deletePoints(picked)])
    expect(made(intent, other)).toBeNull();
  expect(made(stepPoints(pick(0), -1, false), now)).toBeNull();
});

test("a drag is sent only to the points it was drawn from, and its place is known from the release until it is refused", () => {
  const picked = pick(1);
  const to = POINTS.with(1, at(1.5, 800));
  const move = present(movePoints(picked, to));
  expect(made(move, now)).toMatchObject({ type: "envelope_move_point", point: 2, beat: 1.5 });
  expect(picked.now({ ...lane, points: to })).not.toBeNull();
  // 前の矢印が通って、点はもう別のところ: 絵で見ていた並びではない。
  const stepped = POINTS.with(1, at(1.25, 800));
  picked.becomes(stepped).passed();
  expect(made(move, drawn([{ target: CUTOFF, points: stepped }]))).toBeNull();
  move.refused?.(true);
  expect(picked.now({ ...lane, points: to })).toBeNull();
});

test("a step is known from when it is sent, and forgotten when it is refused", () => {
  const picked = pick(1);
  const step = stepPoints(picked, 1, false);
  const next = { ...lane, points: POINTS.with(1, at(1.25, 800)) };
  const command = present(made(step, now));
  expect(picked.now(next)).toBeNull();
  step.sent?.(now, command);
  expect(picked.now(next)).not.toBeNull();
  step.refused?.(true);
  expect(picked.now(next)).toBeNull();
});
