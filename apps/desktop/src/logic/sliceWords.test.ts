import { expect, test } from "vitest";
import { BREAK, loops } from "../test/clipFixtures";
import { track } from "../test/fixtures";
import { changedIn, grabbed, heldLines, madeIn, sliced } from "../test/sliceLinesFixture";
import {
  countText,
  doubledBy,
  isThere,
  SLICE_BEATS,
  slicedIn,
  sliceNews,
  sliceReading,
  slotMade,
  whyNotCut,
} from "./sliceWords";

const HELD = heldLines([0, 6000, 30_000]);
const LOOPS = loops([null, null]);
const MADE = track({ id: 95, name: "Break slices" });
const after = (tracks = [LOOPS, MADE], change = {}) => {
  const seen = changedIn({});
  return { ...seen, sliced: sliced([0, 9], 95), project: { ...seen.project, tracks }, ...change };
};

test("the reading tells the chosen slice, or what the press and the drag do", () => {
  const read = (index: number | null) => sliceReading(HELD, index, null, BREAK.source);
  expect([read(null), read(0), read(1)]).toEqual([
    "帯を押すと、切れ目を足す",
    "1 枚め · 0 ms から、長さ 125 ms (動かせない)",
    "2 枚め · 125 ms から、長さ 500 ms",
  ]);
  const row = {
    held: HELD,
    source: BREAK.source,
    seen: { start: 0, end: 48_000, frames: 48_000 },
    hits: [],
    known: { start: 0, end: 0 },
  };
  expect(sliceReading(HELD, 1, grabbed(row, 1, 0), BREAK.source)).toBe("125 ms に · 離すと確定");
});

test("too many slices are counted against the pads", () => {
  const many = heldLines(Array.from({ length: 81 }, (_, line) => line * 100));
  expect([countText(many), whyNotCut(many)]).toEqual(["81 枚", "64 枚までなので、17 本消すか、拍を広く"]);
  expect([whyNotCut(HELD), whyNotCut(null)]).toEqual([null, "先に、打音か拍ごとで、切れ目を引く"]);
  expect(SLICE_BEATS.map(({ beats }) => beats)).toEqual([0.25, 0.5, 1, 2, 4]);
});

test("the news tell of a sound that doubles only while the original is heard, and of the Undo only at first", () => {
  const seen = after();
  const end = madeIn(seen, LOOPS);
  expect(slotMade(end)).toEqual({ track: 95, scene: 1 });
  expect(sliceNews(end, seen)).toEqual({
    text: "Break slices を作りました · 2 枚",
    notes: ["Undo 1 回で戻る"],
    warnings: ["シーンを鳴らすと、もとの Loops も一緒に鳴って、2 重に聞こえます"],
  });
  const muted = after([{ ...LOOPS, strip: { ...LOOPS.strip, muted: true } }, MADE], { revision: 7 });
  expect(sliceNews(end, muted)).toMatchObject({ notes: [], warnings: [] });
  expect([doubledBy(end, seen)?.id, doubledBy(end, after([MADE]))]).toEqual([90, null]);
  expect([isThere(end, seen), isThere(end, after([LOOPS])), isThere(end, after(undefined, { document: "b" }))]).toEqual(
    [true, false, false],
  );
});

test("an answer to a question made nothing", () => {
  expect(slicedIn({ ...after(), sliced: sliced([0]) }, LOOPS)).toBeNull();
  expect(slicedIn(changedIn({}), LOOPS)).toBeNull();
});
