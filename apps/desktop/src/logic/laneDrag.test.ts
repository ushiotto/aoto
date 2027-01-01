import { expect, test } from "vitest";
import { at, CUTOFF, drawn, laneFor } from "../test/laneFixtures";
import { commandsOf, type Action } from "./action";
import type { Lane } from "./lane";
import { adding, choose } from "./laneChoice";
import { PLOT, yOf } from "./laneDrawing";
import { addedBy, dragLane, dropLane, liveLaneDrag, pressLane, type LaneDrag } from "./laneDrag";
import { under } from "./laneBox";

const BOX = { x: 100, y: 50, width: 400, height: PLOT.height };
const POINTS = [at(0, 200), at(1, 800), at(2, 400, "hold")];
const lane = laneFor(CUTOFF, POINTS);
const empty = laneFor(CUTOFF);
/** 拍 `beat`、値 `value` の、画面での位置 (1 拍 = 100 px)。 */
const place = (beat: number, value: number) => ({
  x: BOX.x + beat * 100,
  y: BOX.y + yOf(lane.scale.heightOf(value)),
});
const madeOn = ({ points, target }: Lane, action: Action | null | undefined) =>
  (action && commandsOf(action, drawn(points.length === 0 ? [] : [{ target, points: [...points] }]))[0]) ?? null;
/** 足す点を離したときの Command。 */
const put = (drag: LaneDrag, on = lane) => madeOn(on, adding(on, addedBy(drag))?.action);
/** 離したときに動かす Command。 */
const drop = (drag: LaneDrag) => madeOn(lane, dropLane(drag));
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
  expect(drag).toMatchObject({ grip: 1, first: 1, last: 1 });
  expect(drop(drag)).toBeNull();
  // 少し震えても、値は変わらない。
  const { x, y } = place(1.03, 800);
  expect(dragLane(drag, { x: x + 1, y: y + 1 }, BOX, false)).toBe(drag);
});

test("a point can only be taken near it, up and down as well", () => {
  expect(press(1.06, 800)).toMatchObject({ grip: 1 });
  expect(press(1.25, 800)).toMatchObject({ picked: null });
  // 同じ拍の、離れた高さ: 上に重ねずに、その点を掴む。値は、まだ動かない。
  const far = press(1, 8000);
  expect(far).toMatchObject({ grip: 1 });
  expect(drop(far)).toBeNull();
});

test("in a lower lane the line is as easy to meet: the reach is in pixels of the screen", () => {
  const low = { ...BOX, height: PLOT.height / 2 };
  const line = low.y + yOf(lane.scale.heightOf(1000)) / 2;
  const met = (away: number) => under(empty, { x: BOX.x + 100, y: line + away }, low, false).value === 1000;
  expect([-8, -6, 6, 8].map((away) => met(away))).toEqual([false, true, true, false]);
});

test("a press beside the points adds one, at the height of the pointer", () => {
  const drag = press(3.05, 3000);
  expect(drag).toMatchObject({ picked: null, first: 3, last: 3 });
  expect(put(drag)).toMatchObject({
    type: "envelope_set_point",
    point: { beat: 3, shape: "hold", value: lane.scale.valueAt(lane.scale.heightOf(3000), false) },
  });
});

test("a press on the line adds a point that changes nothing one can hear", () => {
  const drag = press(2.5, 405);
  expect(put(drag)).toMatchObject({ point: { beat: 2.5, value: 400, shape: "hold" } });
  expect(under(empty, place(1, 1020), BOX, false)).toEqual({ beat: 1, value: 1000 });
});

test("the first drag draws the first point, wherever it ends", () => {
  const drag = press(1, 300, false, null, empty);
  const end = place(2, 3000);
  const command = put(dragLane(drag, end, BOX, false), empty);
  expect(command).toMatchObject({ type: "envelope_set_point", point: { beat: 2, shape: "linear" } });
});

test("a drag moves on the grid, or finely, and one way leaves the other alone", () => {
  const drag = press(1, 800);
  const { x, y } = place(1, 800);
  const right = dragLane(drag, { x: x + 40, y: y + 2 }, BOX, false);
  expect(drop(right)).toMatchObject({ type: "envelope_move_point", point: 2, beat: 1.5, value: 800 });
  const fine = dragLane(drag, { x: x + 41, y }, BOX, true);
  expect(drop(fine)).toMatchObject({ beat: 1.41 });
  const up = dragLane(drag, { x: x + 2, y: y - 10 }, BOX, false);
  expect(up.to[1]?.beat).toBe(1);
  expect(Number(up.to[1]?.value)).toBeGreaterThan(800);
  // 戻せば、何も送らない。
  expect(drop(dragLane(right, { x, y }, BOX, false))).toBeNull();
});

test("a chosen group moves by any of its points; ⇧ reaches further", () => {
  const both = choose(lane, 1, { anchor: 0, from: null });
  expect(press(1, 800, false, both)).toMatchObject({ first: 0, last: 1, grip: 1 });
  expect(press(2, 400, false, both)).toMatchObject({ first: 2, last: 2 });
  expect(press(2, 400, true, both)).toMatchObject({ first: 0, last: 2, grip: 2 });
  expect(press(2, 400, true)).toMatchObject({ first: 2, last: 2 });
  const all = press(2, 400, true, both);
  const { x, y } = place(2, 400);
  expect(drop(dragLane(all, { x: x + 100, y }, BOX, false))).toMatchObject({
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

test("with ⇧ a point is added where the reading says, and off the grid", () => {
  const drag = press(3.31, 3000, true);
  expect(put(drag)).toMatchObject({ point: { beat: under(lane, place(3.31, 3000), BOX, true).beat } });
  expect(put(drag)).toMatchObject({ point: { beat: 3.31 } });
  expect(drop(drag)).toBeNull();
  expect(addedBy(press(1, 800))).toBeNull();
});

test("a lane that is not laid out yet does not divide by nothing", () => {
  const nowhere = { x: 0, y: 0, width: 0, height: 0 };
  expect(pressLane(empty, null, { x: 5, y: 5 }, nowhere, false)?.to[0]?.beat).toBe(0);
});

/** 100 拍から 200 拍が見えている、曲の時間の線。格子は 4 拍。 */
const SONG: Lane = {
  ...lane,
  at: { track: 10, clip: "song" },
  points: [at(0, 200), at(120, 800), at(160, 400)],
  length: 1_000_000,
  sight: { start: 100, end: 200 },
  step: 4,
};
/** 曲の拍 `beat` の、画面での位置。 */
const seenAt = (beat: number, value: number, { start, end } = SONG.sight) => ({
  x: BOX.x + ((beat - start) / (end - start)) * BOX.width,
  y: place(0, value).y,
});
function pressSong(beat: number, value: number): LaneDrag {
  const drag = pressLane(SONG, null, seenAt(beat, value), BOX, false);
  if (drag === null) throw new Error("a press takes something");
  return drag;
}

test("in the song, a press is at the beat that is seen there, on the grid of the zoom", () => {
  expect(under(SONG, seenAt(133, 8000), BOX, false).beat).toBe(132);
  expect(under(SONG, seenAt(133, 8000), BOX, true).beat).toBe(133);
  expect(pressSong(121, 800)).toMatchObject({ grip: 1 });
  // 見えていない点は、端を押しても掴まない。
  expect(pressSong(101, 200)).toMatchObject({ picked: null });
  const moved = dragLane(pressSong(120, 800), seenAt(131, 800), BOX, false);
  expect(moved.to.map(({ beat }) => beat)).toEqual([0, 132, 160]);
});

test("a drag outlives a zoom and a scroll: the point stays under the pointer", () => {
  const drag = pressSong(120, 800);
  const near = { ...SONG, sight: { start: 120, end: 140 }, step: 1 };
  expect(liveLaneDrag(drag, near)).toBe(drag);
  const moved = dragLane(drag, seenAt(135, 800, near.sight), BOX, false, near);
  expect(moved.to.map(({ beat }) => beat)).toEqual([0, 135, 160]);
  expect(liveLaneDrag(drag, { ...SONG, at: { track: 11, clip: "song" } })).toBeNull();
});
