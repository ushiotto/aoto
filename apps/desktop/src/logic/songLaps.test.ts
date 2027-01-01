import { expect, test } from "vitest";
import { songLaps } from "./songLaps";
import { songTempo } from "./songTempo";

test("only the first lap, the laps in which the tempo changes and the ones after them are told", () => {
  const song = songTempo(120, [
    { at: 9, bpm: 60 },
    { at: 13, bpm: 90 },
  ]);
  const placed = { start: 0, end: 32, offset: 0 };
  // 2 拍ずつの周: 8 と 12 の周の中で変わり、10 と 14 の周が、そのすぐ次。
  expect(songLaps(song, placed, 2)).toEqual([0, 8, 10, 12, 14]);
  expect(songLaps(songTempo(120), placed, 2)).toEqual([0]);
  // 周の頭で変わるなら、その周から違う。
  expect(songLaps(songTempo(120, [{ at: 4, bpm: 60 }]), placed, 2)).toEqual([0, 4, 6]);
});

test("the laps are counted from the head of the clip, and one that does not come back to it is left out", () => {
  const song = songTempo(120, [{ at: 9, bpm: 60 }]);
  // はじめの周は、置いたところより前に頭がある。
  expect(songLaps(song, { start: 5, end: 11, offset: 1 }, 3)).toEqual([4, 7]);
  expect(songLaps(song, { start: 0, end: 4, offset: 1.5 }, 2)).toEqual([-1.5]);
});
