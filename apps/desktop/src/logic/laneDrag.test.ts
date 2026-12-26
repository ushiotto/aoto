import { expect, test } from "vitest";
import { at, CUTOFF, laneFor } from "../test/laneFixtures";
import { choose } from "./laneChoice";
import { PLOT, yOf } from "./laneDrawing";
import { dragLane, dropLane, liveLaneDrag, pressLane, under, type LaneDrag } from "./laneDrag";

const BOX = { x: 100, y: 50, width: 400, height: PLOT.height };
const POINTS = [at(0, 200), at(1, 800), at(2, 400, "hold")];
const lane = laneFor(CUTOFF, POINTS);
const empty = laneFor(CUTOFF);
/** 拍 `beat`、値 `value` の、画面での位置 (1 拍 = 100 px)。 */
const place = (beat: number, value: number) => ({
  x: BOX.x + beat * 100,
  y: BOX.y + yOf(lane.scale.heightOf(value)),
});
function press(
  beat: number,
  value: number,
  extend = false,
  chosen: Parameters<typeof pressLane>[1] = null,
  on = lane,
): LaneDrag {
  const drag = pressLane(on, chosen, place(beat, value), BOX, extend);
  if (drag === null) throw new Error("a press takes something");
  return drag;
}

test("a press on a point takes it, and lets it go unchanged", () => {
  const drag = press(1.03, 800);
  expect(drag).toMatchObject({ adds: false, grip: 1, first: 1, last: 1 });
  expect(dropLane(drag, lane)).toBeNull();
  // 少し震えても、値は変わらない。
  const { x, y } = place(1.03, 800);
  expect(dragLane(drag, { x: x + 1, y: y + 1 }, BOX, false, lane)).toBe(drag);
});

test("a point can only be taken near it, up and down as well", () => {
  expect(press(1.06, 800)).toMatchObject({ adds: false, grip: 1 });
  expect(press(1.25, 800)).toMatchObject({ adds: true });
  // 同じ拍の、離れた高さ: 上に重ねずに、その点を掴む。値は、まだ動かない。
  const far = press(1, 8000);
  expect(far).toMatchObject({ adds: false, grip: 1 });
  expect(dropLane(far, lane)).toBeNull();
});

test("a press beside the points adds one, at the height of the pointer", () => {
  const drag = press(3.05, 3000);
  expect(drag).toMatchObject({ adds: true, first: 3, last: 3 });
  expect(dropLane(drag, lane)).toMatchObject({
    type: "envelope_set_point",
    point: { beat: 3, shape: "hold", value: lane.scale.valueAt(lane.scale.heightOf(3000), false) },
  });
});

test("a press on the line adds a point that changes nothing one can hear", () => {
  const drag = press(2.5, 405);
  expect(dropLane(drag, lane)).toMatchObject({ point: { beat: 2.5, value: 400, shape: "hold" } });
  expect(under(empty, place(1, 1020), BOX, false)).toEqual({ beat: 1, value: 1000 });
});

test("the first drag draws the first point, wherever it ends", () => {
  const drag = press(1, 300, false, null, empty);
  const end = place(2, 3000);
  const command = dropLane(dragLane(drag, end, BOX, false, empty), empty);
  expect(command).toMatchObject({ type: "envelope_set_point", point: { beat: 2, shape: "linear" } });
});

test("a drag moves on the grid, or finely, and one way leaves the other alone", () => {
  const drag = press(1, 800);
  const { x, y } = place(1, 800);
  const right = dragLane(drag, { x: x + 40, y: y + 2 }, BOX, false, lane);
  expect(dropLane(right, lane)).toMatchObject({ type: "envelope_move_point", point: 2, beat: 1.5, value: 800 });
  const fine = dragLane(drag, { x: x + 41, y }, BOX, true, lane);
  expect(dropLane(fine, lane)).toMatchObject({ beat: 1.41 });
  const up = dragLane(drag, { x: x + 2, y: y - 10 }, BOX, false, lane);
  expect(up.to[1]?.beat).toBe(1);
  expect(Number(up.to[1]?.value)).toBeGreaterThan(800);
  // 戻せば、何も送らない。
  expect(dropLane(dragLane(right, { x, y }, BOX, false, lane), lane)).toBeNull();
});

test("a chosen group moves by any of its points; ⇧ reaches further", () => {
  const both = choose(lane, 1, 0);
  expect(press(1, 800, false, both)).toMatchObject({ first: 0, last: 1, grip: 1 });
  expect(press(2, 400, false, both)).toMatchObject({ first: 2, last: 2 });
  expect(press(2, 400, true, both)).toMatchObject({ first: 0, last: 2, grip: 2 });
  expect(press(2, 400, true)).toMatchObject({ first: 2, last: 2 });
  const all = press(2, 400, true, both);
  const { x, y } = place(2, 400);
  expect(dropLane(dragLane(all, { x: x + 100, y }, BOX, false, lane), lane)).toMatchObject({
    type: "envelope_set",
    points: [{ beat: 1 }, { beat: 2 }, { beat: 3 }],
  });
});

test("a drag ends with its lane, the length of the clip, or its points", () => {
  const drag = press(1, 800);
  expect(liveLaneDrag(drag, { ...lane, points: POINTS.map((point) => ({ ...point })) })).toBe(drag);
  expect(liveLaneDrag(drag, { ...lane, points: POINTS.with(2, at(2, 401, "hold")) })).toBeNull();
  expect(liveLaneDrag(drag, { ...lane, key: "other" })).toBeNull();
  expect(liveLaneDrag(drag, { ...lane, length: 8 })).toBeNull();
});

test("a lane that is not laid out yet does not divide by nothing", () => {
  const nowhere = { x: 0, y: 0, width: 0, height: 0 };
  expect(pressLane(empty, null, { x: 5, y: 5 }, nowhere, false)?.to[0]?.beat).toBe(0);
});
