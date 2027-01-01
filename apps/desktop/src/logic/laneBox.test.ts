import { expect, test } from "vitest";
import { at, CUTOFF, laneFor } from "../test/laneFixtures";
import { beatAt, hit, inside, under } from "./laneBox";
import { PLOT, yOf } from "./laneDrawing";

const lane = laneFor(CUTOFF, [at(0, 200), at(1, 800, { curve: 1 }), at(2, 400)]);
/** 絵の半分の高さの欄。1 拍 = 100 px。 */
const BOX = { x: 100, y: 50, width: 400, height: PLOT.height / 2 };

test("a place on the screen is a beat and a height of the picture, however tall the lane is", () => {
  expect(inside({ x: 150, y: 50 + BOX.height }, BOX)).toEqual({ x: 50, y: PLOT.height });
  expect(beatAt(50, BOX, lane)).toBe(0.5);
  const y = yOf(lane.scale.heightOf(800));
  expect([hit(lane, { x: 103, y }, BOX), hit(lane, { x: 120, y }, BOX)]).toEqual([1, null]);
});

test("close above a curve, the value read is the curve's own", () => {
  // 上へいっぱいに曲がった、下がる線のまん中: まっすぐな線の値より、ずっと上。
  const top = yOf(lane.scale.heightOf(790)) / 2;
  const read = under(lane, { x: 250, y: 50 + top }, BOX, false);
  expect(read.beat).toBe(1.5);
  expect(read.value).toBeGreaterThan(770);
  expect(read.value).toBeLessThan(800);
});
