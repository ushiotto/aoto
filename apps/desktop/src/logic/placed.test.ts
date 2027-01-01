import { expect, test } from "vitest";
import { CUTOFF, PAN } from "../test/laneFixtures";
import { placement, rolledSong } from "../test/songRoll";
import { placedLines, placementAt } from "./placed";

test("a placement sounds from its start up to its end, and nothing sounds in a gap", () => {
  const song = [placement(1, 4, 8), placement(2, 8, 10), placement(3, 12, 16)];
  const [first, second, third] = song;
  const heard = [0, 3.99, 4, 7.99, 8, 10, 12, 16].map((beat) => placementAt(song, beat));
  expect(heard).toEqual([null, null, first, first, second, null, third, null]);
  expect(placementAt([], 0)).toBeNull();
});

test("in a long song, every placement is found from its first beat to its last, and no other", () => {
  const { song } = rolledSong(7);
  expect(song.length).toBeGreaterThan(100);
  for (const own of song)
    for (const beat of [own.start, (own.start + own.end) / 2, own.end - 1e-6])
      expect(placementAt(song, beat)).toBe(own);
  expect(song.map(({ end }) => placementAt(song, end)).filter((own) => own !== null).length).toBeGreaterThan(20);
});

test("a line with no point where the clip sounds moves nothing", () => {
  const { clip } = placement(1, 0, 4);
  expect(placedLines(clip)).toEqual([]);
  expect(placedLines({ ...clip, lines: [PAN, CUTOFF], silent: [CUTOFF] })).toEqual([
    { target: PAN, sounds: true },
    { target: CUTOFF, sounds: false },
  ]);
});
