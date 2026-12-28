import { expect, test } from "vitest";
import { note } from "../test/fixtures";
import { QUANTIZE_GRIDS } from "../parameters";
import { GRIDS, quantizeCommand, QUANTIZING, steppedPercent, type Quantizing } from "./quantize";

const TARGET = { track: 10, clip: 50 };
const sent = (values: Partial<Quantizing>, ...notes: { start: number; length?: number }[]) =>
  quantizeCommand(
    TARGET,
    notes.map((one, at) => note({ id: 100 + at, length: 0.25, ...one })),
    { ...QUANTIZING, ...values },
  );

test("the command names the notes, the grid, the amount from 0 to 1 and the ends", () => {
  expect(sent({ grid: "1/8t", percent: 60, ends: true }, { start: 0 }, { start: 0.1 })).toEqual({
    type: "notes_quantize",
    track: { id: 10 },
    scene: { clip: 50 },
    notes: [{ id: 100 }, { id: 101 }],
    grid: "1/8t",
    amount: 0.6,
    ends: true,
  });
});

test("nothing is sent when no note would move", () => {
  expect(sent({}, { start: 0.3 })).not.toBeNull();
  expect(sent({ percent: 0 }, { start: 0.3 })).toBeNull();
  expect(sent({}, { start: 0.25 }, { start: 3 })).toBeNull();
  expect(sent({}, { start: 0.25 }, { start: 3.01 })).not.toBeNull();
  // 終わりだけがずれている。
  expect(sent({}, { start: 0.25, length: 0.3 })).toBeNull();
  expect(sent({ ends: true }, { start: 0.25, length: 0.3 })).not.toBeNull();
  expect(sent({ ends: true }, { start: 0.25, length: 0.5 })).toBeNull();
});

test("every grid has its lines: a multiple of its step is on the grid, half a step further is not", () => {
  expect(GRIDS).toEqual(QUANTIZE_GRIDS.map(({ grid }) => grid));
  expect(QUANTIZE_GRIDS.filter(({ grid, beats }) => sent({ grid }, { start: beats * 7 }) !== null)).toEqual([]);
  expect(QUANTIZE_GRIDS.filter(({ grid, beats }) => sent({ grid }, { start: beats * 7.5 }) === null)).toEqual([]);
  // 3 連符は、1 拍に 3 つ。
  expect(sent({ grid: "1/8t" }, { start: 2 / 3 })).toBeNull();
  expect(sent({ grid: "1/8t" }, { start: 0.5 })).not.toBeNull();
});

test("the amount goes in tens and stops at 0 and 100", () => {
  expect(steppedPercent(QUANTIZING, 1).percent).toBe(100);
  expect(steppedPercent(QUANTIZING, -1)).toEqual({ ...QUANTIZING, percent: 90 });
  expect(steppedPercent({ ...QUANTIZING, percent: 0 }, -1).percent).toBe(0);
});
