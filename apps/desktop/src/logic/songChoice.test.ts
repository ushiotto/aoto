import { expect, test } from "vitest";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import {
  byTrack,
  chose,
  chosenNow,
  everyPlaced,
  framedIn,
  liveSeveral,
  namedAs,
  startingAt,
  toggled,
} from "./songChoice";

const SONG = songProject([placement(1, 0, 4), placement(2, 4, 8)], [placement(3, 2, 6)], null);
const [ONE, TWO, THREE] = [
  { track: 10, clip: 1 },
  { track: 10, clip: 2 },
  { track: 11, clip: 3 },
];
const several = (...clips: number[]) => ({ clips: new Set(clips) });

test("everything is chosen row by row, and what was open stays open", () => {
  expect(everyPlaced(SONG)).toEqual([ONE, TWO, THREE]);
  expect(chose(everyPlaced(SONG), TWO)).toEqual({ open: TWO, several: several(1, 2, 3) });
  expect(chose(everyPlaced(SONG), null).open).toEqual(ONE);
  expect(chose(everyPlaced(SONG), { track: 10, scene: 1 }).open).toEqual(ONE);
  expect(chose([], ONE)).toEqual({ open: null, several: null });
  expect(chose([TWO], ONE)).toEqual({ open: TWO, several: null });
});

test("one more is added and opened, and the same again is taken away", () => {
  expect(toggled([], ONE, null)).toEqual({ open: ONE, several: null });
  expect(toggled([ONE], THREE, ONE)).toEqual({ open: THREE, several: several(1, 3) });
  // 開いているものを外せば、残りのはじめのものが開く。開いていないものを外しても、開いているものはそのまま。
  expect(toggled([ONE, TWO, THREE], THREE, THREE)).toEqual({ open: ONE, several: several(1, 2) });
  expect(toggled([ONE, TWO, THREE], ONE, THREE)).toEqual({ open: THREE, several: several(2, 3) });
  expect(toggled([ONE, THREE], ONE, ONE)).toEqual({ open: THREE, several: null });
  expect(toggled([ONE], ONE, ONE)).toEqual({ open: null, several: null });
});

test("what is chosen now is the open one, or all of them", () => {
  expect(chosenNow(SONG, null, several(1, 2))).toEqual([]);
  expect(chosenNow(SONG, { track: 10, scene: 1 }, null)).toEqual([]);
  expect(chosenNow(SONG, TWO, null)).toEqual([TWO]);
  expect(chosenNow(SONG, TWO, several(3, 2))).toEqual([TWO, THREE]);
});

test("the choice lives as long as the open one is in it, and what is gone does not come back", () => {
  const held = several(1, 2, 3);
  expect(liveSeveral(held, SONG, ONE)).toBe(held);
  expect(liveSeveral(held, SONG, null)).toBeNull();
  expect(liveSeveral(several(1, 2), SONG, THREE)).toBeNull();
  const less = songProject([placement(1, 0, 4)], [placement(3, 2, 6)]);
  expect(liveSeveral(held, less, ONE)).toEqual(several(1, 3));
  expect(liveSeveral(held, less, TWO)).toBeNull();
  expect(liveSeveral(several(1, 2), less, ONE)).toBeNull();
});

test("the whole song is named in one word", () => {
  expect(namedAs(SONG, [ONE, TWO, THREE])).toBe("all");
  expect(namedAs(SONG, [ONE, THREE])).toEqual([{ clip: 1 }, { clip: 3 }]);
});

const rows = (from: number, to: number) => ({ from, to });

test("a frame takes what it touches, in its rows", () => {
  expect(framedIn(SONG, { rows: rows(0, 1), start: 3, end: 4 })).toEqual([ONE, THREE]);
  expect(framedIn(SONG, { rows: rows(0, 0), start: 3, end: 4.5 })).toEqual([ONE, TWO]);
  expect(framedIn(SONG, { rows: rows(1, 9), start: 6, end: 9 })).toEqual([]);
  expect(byTrack([ONE, THREE, TWO])).toEqual(
    new Map([
      [10, new Set([1, 2])],
      [11, new Set([3])],
    ]),
  );
});

const at = (track: number, start: number) => ({ track, start });

test("copies are found by where they start, on their own track", () => {
  expect(startingAt(SONG, [at(11, 2 + 1e-9), at(10, 4 - 1e-9)])).toEqual([THREE, TWO]);
  expect(startingAt(SONG, [at(11, 4), at(10, 3.9), at(99, 0)])).toEqual([]);
});
