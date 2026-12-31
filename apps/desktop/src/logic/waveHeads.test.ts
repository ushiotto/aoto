import { expect, test } from "vitest";
import type { SampleOutline } from "../types";
import { headsOf } from "./waveHeads";

const outline = (start: number, end: number, onsets: number[], left = 0): SampleOutline => ({
  asset: 1,
  content: { bytes: 1, sha256: "x" },
  span: { start, end },
  points: [],
  onsets,
  onsets_left_out: left,
  hit_before: null,
  last_hit: null,
});
const WHOLE = outline(0, 1000, [100, 200, 300]);
const CUT = outline(0, 1000, [100, 200, 300], 5);

test("the picture of the whole is enough when nothing was left out of it", () => {
  expect(headsOf(null, null)).toEqual({ hits: [], known: { start: 0, end: 0 } });
  expect(headsOf(WHOLE, null)).toEqual({ hits: WHOLE.onsets, known: { start: 0, end: 1000 } });
  expect(headsOf(WHOLE, outline(150, 350, [200, 300]))).toEqual(headsOf(WHOLE, null));
});

test("a list that was cut is known up to its last hit", () => {
  expect(headsOf(CUT, null)).toEqual({ hits: [100, 200, 300], known: { start: 0, end: 301 } });
});

test("a closer picture carries the list on when they touch, and stands alone when hits may be missing between", () => {
  expect(headsOf(CUT, outline(250, 600, [300, 400, 500]))).toEqual({
    hits: [100, 200, 300, 400, 500],
    known: { start: 0, end: 600 },
  });
  expect(headsOf(CUT, outline(400, 600, [400, 500]))).toEqual({ hits: [400, 500], known: { start: 400, end: 600 } });
  expect(headsOf(CUT, outline(400, 900, [400, 500], 2)).known).toEqual({ start: 400, end: 501 });
  expect(headsOf(null, outline(400, 600, [400])).hits).toEqual([400]);
});
