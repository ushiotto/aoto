import { expect, test } from "vitest";
import { changedIn, heldLines, longer, sliced } from "../test/sliceLinesFixture";
import {
  cutBy,
  isCurrent,
  lineRoom,
  linesOf,
  liveLines,
  sliceAt,
  withLine,
  withMoved,
  withoutLine,
} from "./sliceLines";

const HELD = heldLines([0, 6000, 30_000]);
const frames = (held = HELD) => held.lines.map(({ frame }) => frame);

test("an answer becomes the lines of the clip it was given for", () => {
  expect(HELD).toMatchObject({ clip: 51, room: { start: 0, end: 48_000 }, by: { type: "hits" } });
  expect(HELD.lines[0]).toEqual({ frame: 0, fixed: true });
  expect(linesOf(sliced([0]), changedIn({}), 99, { type: "hits" }), "ほかのクリップ").toBeNull();
  expect(linesOf(sliced([0]), changedIn({}), 51, { type: "at", frames: [0] })?.by).toBeNull();
});

test.each([
  ["the region", { region: { start: 0, end: 40_000 } }, false],
  ["the start", { start: 100 }, false],
  ["the loop turned on", { looping: true }, false],
  ["a loop that is off", { loop_span: { start: 0, end: 100 } }, true],
  ["the sound", { asset: 71 }, false],
  ["the volume", { gain_db: -3 }, true],
  ["the pitch", { transpose: 12 }, true],
])("after a change of %s the lines are current or not", (_, change, isKept) => {
  expect(isCurrent(HELD, changedIn(change))).toBe(isKept);
});

test("a clip that got longer or shorter has other lines", () => {
  expect([isCurrent(HELD, longer(0)), isCurrent(HELD, longer(4))]).toEqual([true, false]);
});

test("the lines of a clip that is not open stay, and those of a clip or a document that is gone do not", () => {
  const held = new Map([[51, HELD]]);
  const closed = changedIn({}, null);
  expect(liveLines(held, closed)).toBe(held);
  expect(liveLines(held, changedIn({}))).toBe(held);
  expect(liveLines(held, { ...closed, document: "another" })).toBeNull();
  expect(liveLines(held, null)).toBeNull();
  const other = { ...HELD, clip: 99 };
  expect(liveLines(new Map([...held, [99, other]]), closed)).toEqual(held);
});

test("lines are added, moved and removed in order, and the fixed ones stay", () => {
  expect(frames(withLine(HELD, 12_000))).toEqual([0, 6000, 12_000, 30_000]);
  expect(withLine(HELD, 6000)).toBe(HELD);
  expect(frames(withMoved(HELD, 6000, 7000))).toEqual([0, 7000, 30_000]);
  expect(withMoved(HELD, 6000, 6000)).toBe(HELD);
  expect(frames(withMoved(HELD, 0, 10))).toEqual([0, 6000, 30_000]);
  expect(frames(withoutLine(HELD, 6000))).toEqual([0, 30_000]);
  expect([withoutLine(HELD, 0), withoutLine(HELD, 5)]).toEqual([HELD, HELD]);
});

test("a line moves between its neighbours, and the last one up to the end", () => {
  expect([0, 1, 2, 3].map((index) => lineRoom(HELD, index))).toEqual([null, [1, 29_999], [6001, 47_999], null]);
  expect([1, 2, 3].map((index) => sliceAt(HELD, index))).toEqual([
    { start: 6000, end: 30_000 },
    { start: 30_000, end: 48_000 },
    null,
  ]);
});

test("untouched lines are cut as they were asked for, but not after the tempo changed", () => {
  const { project } = changedIn({});
  const grid = heldLines([0, 24_000], { type: "grid", beats: 1 });
  expect([cutBy(HELD, project), cutBy(grid, project)]).toEqual([{ type: "hits" }, { type: "grid", beats: 1 }]);
  const faster = { ...project, tempo: 140 };
  expect([cutBy(HELD, faster), cutBy(grid, faster)]).toEqual([
    { type: "at", frames: [6000, 30_000] },
    { type: "at", frames: [24_000] },
  ]);
  expect(cutBy(withLine(HELD, 9), project)).toEqual({ type: "at", frames: [9, 6000, 30_000] });
  expect(cutBy(withoutLine(heldLines([0, 9]), 9), project), "鳴り始めだけ").toEqual({ type: "at", frames: [0] });
});
