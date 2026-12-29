import { expect, test } from "vitest";
import { project } from "../test/fixtures";
import type { Mapping } from "../types";
import { invertRange, rangeOf, typedRange } from "./mappingRange";

const CUTOFF: Mapping = {
  id: 90,
  source: { input: "101", channel: 1, control: { cc: 74 } },
  target: { type: "device_param", track: 10, device: 1004, param: "cutoff_hz" },
  range: { from: 100, to: 8000 },
};
const PAD: Mapping = {
  id: 92,
  source: { input: "-7", channel: 10, control: { note: 74 } },
  target: { type: "clip_launch", track: 10, scene: 2 },
  range: null,
};
const SONG = project({ mappings: [CUTOFF, PAD] });

test("a typed range is sent only when it is a number and something changed", () => {
  const row = { id: 90, range: { from: 100, to: 8000, unit: "Hz", percent: false, hint: "" } };
  const at = { type: "mapping_set_range", mapping: { id: 90 } };
  expect(typedRange(row, { from: "8000", to: " 100 " })?.(SONG)).toEqual({ ...at, from: 8000, to: 100 });
  for (const texts of [{ from: "100" }, { from: "" }, { to: "high" }, { from: "100", to: "Infinity" }])
    expect(typedRange(row, texts), JSON.stringify(texts)).toBeNull();
  // 打っていない側は、送る直前の値。
  const now = { ...SONG, mappings: [{ ...CUTOFF, range: { from: 100, to: 500 } }] };
  expect(typedRange(row, { from: "0" })?.(now)).toEqual({ ...at, from: 0, to: 500 });
  expect(typedRange(row, { from: "0" })?.(project())).toBeNull();
});

test("inverting swaps the range of the moment, and does nothing to an operation", () => {
  const range = { from: 8000, to: 100 };
  expect(invertRange(90)(SONG)).toEqual({ type: "mapping_set_range", mapping: { id: 90 }, ...range });
  expect(invertRange(92)(SONG)).toBeNull();
  expect(invertRange(1)(project())).toBeNull();
});

test("the range of a macro is read and typed in percent", () => {
  const target = { type: "macro", track: 10, macro: 90 } as const;
  const mapping = { ...CUTOFF, id: 93, target, range: { from: 1, to: 0.1 + 0.2 } };
  const song = project({ mappings: [mapping] });
  const range = rangeOf(mapping);
  expect(range).toMatchObject({ from: 100, to: 30, unit: "%" });
  const typed = typedRange({ id: 93, range }, { from: "12.5" });
  expect(typed?.(song)).toEqual({ type: "mapping_set_range", mapping: { id: 93 }, from: 0.125, to: 0.1 + 0.2 });
  // 範囲の外も、直さずに送る (アプリが理由を言って断る)。
  const outside = typedRange({ id: 93, range }, { to: "150" });
  expect(outside?.(song)).toMatchObject({ from: 1, to: 1.5 });
});
