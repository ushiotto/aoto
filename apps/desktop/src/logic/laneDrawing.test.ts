import { expect, test } from "vitest";
import { curve, drawn } from "../test/bends";
import { at, CUTOFF, FILTER, laneFor, PAN, RATE } from "../test/laneFixtures";
import {
  dotsPath,
  hoverText,
  laneEdges,
  laneNotes,
  lanePath,
  MARKS,
  marksOf,
  otherShape,
  PLOT,
  readingOf,
  restLine,
  shapeName,
  shapeText,
  yOf,
} from "./laneDrawing";

const POINTS = [at(1, 200), at(2, 800, "hold"), at(3, 400)];
const lane = laneFor(CUTOFF, POINTS);
const { scale } = lane;
const y = (hz: number) => Number(yOf(scale.heightOf(hz)).toFixed(2));
const many = Array.from({ length: 4096 }, (_, index) => at(index / 1024, index % 2 === 0 ? 100 : 10_000));

test("the line holds before the first point, steps after a hold, and runs to the end", () => {
  expect(lanePath(POINTS, 4, scale)).toBe(
    `M0 ${y(200)}L250 ${y(200)}L500 ${y(800)}L750 ${y(800)}L750 ${y(400)}L1000 ${y(400)}`,
  );
  expect(lanePath([], 4, scale)).toBe("");
});

test("a point beyond the end is not drawn, but the line on its way there is", () => {
  const path = lanePath([at(0, 200), at(8, 800)], 4, scale);
  expect(path.startsWith(`M0 ${y(200)}L0 ${y(200)}L1000 `)).toBe(true);
  expect(Number(path.split(" ").at(-1))).toBeCloseTo(y(400), 0);
  expect(dotsPath([at(0, 200), at(8, 800)], 4, scale).match(/M/gu)).toHaveLength(1);
  // 鳴る範囲に点がなければ、線もない。
  expect(lanePath([at(8, 800)], 4, scale)).toBe("");
});

test("4096 points make a bounded picture that keeps its highest and lowest", () => {
  const path = lanePath(many, 4, scale);
  expect(path.match(/[ML]/gu)?.length).toBeLessThanOrEqual(4 * (PLOT.width + 1));
  expect(path).toContain(` ${y(100)}L`);
  expect(path).toContain(` ${y(10_000)}L`);
  expect(
    dotsPath(many.concat(many.map((point) => ({ ...point, beat: point.beat / 4 }))), 4, scale).match(/M/gu)?.length,
  ).toBeLessThanOrEqual(4 * PLOT.width);
  expect(marksOf(many, { ...lane, points: many }, null, 2000)).toHaveLength(MARKS);
});

test("a peak in the middle of a column stays in the picture", () => {
  const peak = many.map(({ beat }) => at(beat, 300)).with(2, at(2 / 1024, 9000));
  expect(lanePath(peak, 4, scale)).toContain(` ${y(9000)}L`);
  expect(dotsPath(peak, 4, scale)).toContain(` ${y(9000)}h`);
});

test("the marks stand around the point in hand, with its number, place and value", () => {
  const all = marksOf(many, { ...lane, points: many }, { first: 4094, last: 4095 }, 4095);
  expect(all.at(-1)).toMatchObject({ number: 4096, chosen: true, active: true });
  expect(all.filter(({ chosen }) => chosen)).toHaveLength(2);
  expect(marksOf(POINTS, lane, null, null).map(({ number, left, label }) => [number, left, label])).toEqual([
    [1, "clamp(5px, 25%, calc(100% - 5px))", `1 拍目、${scale.show(200).full}、線`],
    [2, "clamp(5px, 50%, calc(100% - 5px))", `2 拍目、${scale.show(800).full}、段`],
    [3, "clamp(5px, 75%, calc(100% - 5px))", `3 拍目、${scale.show(400).full}、線`],
  ]);
  expect(marksOf(POINTS, { ...lane, length: 2 }, null, null)).toHaveLength(2);
});

test("points closer than a hundredth of a beat are read apart, and the usual ones stay short", () => {
  const labels = marksOf(many, { ...lane, points: many }, null, 2000).map(({ label }) => label.split("、")[0]);
  expect(new Set(labels).size).toBe(MARKS);
  expect(readingOf(lane, many, { first: 1, last: 1 })).toContain("0.001 拍目");
  const near = [at(1, 200), at(1.25, 200), at(1.251, 200), at(1.26, 200)];
  expect(marksOf(near, lane, null, null).map(({ label }) => label.split("、")[0])).toEqual([
    "1 拍目",
    "1.25 拍目",
    "1.251 拍目",
    "1.26 拍目",
  ]);
});

test("the reading names the chosen point, and the pointer the value in the unit of the knob", () => {
  expect(readingOf(laneFor(CUTOFF), [], null)).toBe("点なし (押すと足す)");
  expect(readingOf(lane, POINTS, null)).toBe("3 点");
  expect(readingOf(lane, POINTS, { first: 1, last: 1 })).toBe(`点 2 / 3 · 2 拍目 · ${scale.show(800).text}`);
  expect(readingOf(lane, POINTS, { first: 0, last: 1 })).toBe("点 1–2 / 3 · 1 拍目");
  expect(hoverText(laneFor(PAN), { beat: 0.25, value: -0.5 })).toBe("0.25 拍目 · L50");
});

test("hidden points and an envelope that moves nothing are said", () => {
  expect(laneNotes(lane)).toBeNull();
  expect(laneNotes(laneFor(CUTOFF))).toBeNull();
  expect(laneNotes({ ...lane, length: 2 })).toBe("1 点は、クリップの終わりより後ろ");
  expect(laneNotes({ ...lane, length: 1 })).toMatch(/^2 点は.*何も動かしません$/u);
  // 波形の上では、横が波形と違うことを、点がなくても言う。
  expect(laneNotes({ ...laneFor(CUTOFF), onWave: true })).toBe("横はクリップの拍 (下の波形とは別)");
  expect(laneNotes({ ...lane, length: 2, onWave: true })).toMatch(/^1 点は.*。横はクリップの拍/u);
});

test("the edges and the resting line come from the scale", () => {
  expect(laneEdges(laneFor(RATE)).top.text).toBe("off");
  expect(laneEdges(laneFor(FILTER)).top.full).toBe(laneFor(FILTER).scale.choices.at(-1));
  expect(restLine(lane)).toBe(`M0 ${y(1000)}H${PLOT.width}`);
});

test("a part of the song shows only its own points, and the line goes on to both edges", () => {
  const points = [at(0, 200), at(10, 800), at(30, 2000), at(50, 400, "hold"), at(70, 200)];
  const seen = { start: 20, end: 60 };
  const heights = [...lanePath(points, 1000, scale, seen).matchAll(/([\d.]+) ([\d.]+)/gu)].map((one) =>
    one.slice(1).map(Number),
  );
  // 20 拍と 60 拍は、点のあいだ: 線の上の値で始まり、段のまま終わる。
  expect(heights.map(([x]) => x)).toEqual([0, 250, 750, 1000]);
  expect(heights[1]?.[1]).toBeCloseTo(y(2000), 1);
  expect(heights[0]?.[1]).toBeCloseTo((y(800) + y(2000)) / 2, 0);
  expect(heights[3]?.[1]).toBeCloseTo(y(400), 1);
  expect(dotsPath(points, 1000, scale, seen).match(/M/gu)).toHaveLength(2);
  const marks = marksOf(points, { ...lane, points, length: 1000, sight: seen }, null, 4);
  expect(marks.map(({ number }) => number)).toEqual([3, 4]);
  expect(marks[0]?.left).toContain("25%");
  // 見えているところに点が無くても、線はある。段の途中なら、その高さ。
  expect(lanePath(points, 1000, scale, { start: 52, end: 60 })).toBe(`M0 ${y(400)}L1000 ${y(400)}`);
});

const bentLine = (bend: number) => [at(0, 200, curve(bend)), at(4, 8000)];
const WHOLE = { start: 0, end: 4 };
test("a curve is drawn along its line, bent up or down, and only where it is seen", () => {
  const straight = (y(200) + y(8000)) / 2;
  const middleOf = (bend: number) => drawn(bentLine(bend), scale, WHOLE).find(({ across }) => across === 500)?.down;
  // 小さい y が上。
  expect(middleOf(0.5)).toBeLessThan(straight - 5);
  expect(middleOf(-0.5)).toBeGreaterThan(straight + 5);
  for (const { down, heard } of drawn(bentLine(0.9), scale, WHOLE)) expect(Math.abs(down - heard)).toBeLessThan(0.1);
  // 1 拍目から 2 拍目だけを見る: 線は途中から始まり、途中で終わる。
  const part = drawn(bentLine(0.5), scale, { start: 1, end: 2 });
  expect(part.length).toBeGreaterThan(400);
  expect(part.filter(({ across }) => across > PLOT.width)).toEqual([]);
  for (const { down, heard } of part) expect(Math.abs(down - heard)).toBeLessThan(0.1);
  // まっすぐな線には、途中の角がない。
  expect(drawn(bentLine(0), scale, WHOLE).map(({ across }) => across)).toEqual([0, 0, 1000, 1000]);
});

test("the words say which way a line bends, and the button takes a curve to steps", () => {
  expect(["hold" as const, "linear" as const, { curve: 0.5 }, { curve: -0.25 }].map((own) => shapeText(own))).toEqual([
    "段",
    "線",
    "曲線 上へ 50 %",
    "曲線 下へ 25 %",
  ]);
  expect([shapeName({ curve: 0.5 }), otherShape({ curve: 0.5 }), otherShape("linear"), otherShape("hold")]).toEqual([
    "曲線",
    "hold",
    "hold",
    "linear",
  ]);
});
