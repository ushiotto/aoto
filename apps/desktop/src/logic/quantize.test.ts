import { expect, test } from "vitest";
import { note } from "../test/fixtures";
import type { QuantizeGrid } from "../types";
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

test("every grid has its lines: one step on is on the grid, half a step is not", () => {
  const steps: Readonly<Record<QuantizeGrid, number>> = {
    "1/1": 4,
    "1/2": 2,
    "1/4": 1,
    "1/8": 1 / 2,
    "1/16": 1 / 4,
    "1/32": 1 / 8,
    "1/2t": 4 / 3,
    "1/4t": 2 / 3,
    "1/8t": 1 / 3,
    "1/16t": 1 / 6,
    "1/32t": 1 / 12,
  };
  expect([...GRIDS].toSorted()).toEqual(Object.keys(steps).toSorted());
  expect(GRIDS.filter((grid) => sent({ grid }, { start: steps[grid] * 7 }) !== null)).toEqual([]);
  expect(GRIDS.filter((grid) => sent({ grid }, { start: steps[grid] * 7.5 }) === null)).toEqual([]);
});

test("the amount goes in tens and stops at 0 and 100", () => {
  expect(steppedPercent(QUANTIZING, 1).percent).toBe(100);
  expect(steppedPercent(QUANTIZING, -1)).toEqual({ ...QUANTIZING, percent: 90 });
  expect(steppedPercent({ ...QUANTIZING, percent: 0 }, -1).percent).toBe(0);
});
