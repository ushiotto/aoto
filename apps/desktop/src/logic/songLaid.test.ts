import { expect, test } from "vitest";
import { SONG_CUTS } from "../test/songCuts";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { PlacementSummary, Track } from "../types";
import { MOVED } from "./songLaid";

type Row = (typeof SONG_CUTS)[number];
const songOf = (track: Track | undefined): readonly PlacementSummary[] => track?.song?.placements ?? [];
const byStart = (a: readonly number[], b: readonly number[]) => (a[0] ?? 0) - (b[0] ?? 0);

/** 表の 1 行を動かして (縮めて・延ばして)、描くもの。別のトラックから来るものは、2 本めにある。 */
function drawn({ song, held, to: [start, end] }: Row): Track[] {
  const all = song.map(([from, until], at) => placement(at + 1, from, until));
  const { tracks } = songProject(all, held === null ? [placement(900, start, end)] : []);
  return MOVED.put(tracks, [{ track: 10, clip: held === null ? 900 : held + 1, start, end }]);
}

test("what is drawn until the answer comes is what the app will answer, in every case of its table", () => {
  for (const row of SONG_CUTS) {
    const [first, second] = drawn(row);
    const spans = songOf(first).map(({ start, end }) => [start, end]);
    const rests = row.left.map(([, from, until]) => [from, until]);
    expect(spans, JSON.stringify(row)).toEqual([...rests, [...row.to]].toSorted(byStart));
    expect(songOf(second)).toEqual([]);
    // 番号は、重ならない。
    expect(new Set(songOf(first).map(({ clip }) => clip.id)).size).toBe(spans.length);
  }
});

test("a placement is found wherever it is, and one that is gone changes nothing", () => {
  const { tracks } = songProject([placement(1, 0, 4)], [placement(2, 8, 12)]);
  expect(MOVED.own(tracks, [{ track: 10, clip: 2, start: 0, end: 4 }])).toEqual([
    { track: 11, clip: 2, start: 8, end: 12 },
  ]);
  expect(MOVED.own(tracks, [{ track: 10, clip: 3, start: 0, end: 4 }])).toBeUndefined();
  expect(MOVED.put(tracks, [{ track: 10, clip: 3, start: 0, end: 4 }])).toBe(tracks);
});

test("the answer is there only when the end is, too", () => {
  const spot = { track: 10, clip: 1, start: 0, end: 4 };
  expect([
    MOVED.same([spot], [{ ...spot }]),
    MOVED.same([spot], [{ ...spot, end: 8 }]),
    MOVED.same([spot], []),
  ]).toEqual([true, false, false]);
});

test("several are drawn at once: they do not cut each other, and what is under any of them is cut", () => {
  const { tracks } = songProject([placement(1, 0, 4), placement(2, 4, 8), placement(3, 8, 24)], [placement(4, 0, 4)]);
  const spots = [
    { track: 10, clip: 1, start: 4, end: 8 },
    { track: 10, clip: 2, start: 8, end: 12 },
    { track: 10, clip: 4, start: 16, end: 20 },
  ];
  const [first, second] = MOVED.put(tracks, spots);
  expect(songOf(first).map(({ clip, start, end }) => [Math.max(0, clip.id), start, end])).toEqual([
    [1, 4, 8],
    [2, 8, 12],
    [3, 12, 16],
    [4, 16, 20],
    [0, 20, 24],
  ]);
  expect(songOf(second)).toEqual([]);
  expect(MOVED.isSeen?.(spots, [spots.slice(0, 2)])).toBe(false);
  expect(MOVED.isSeen?.(spots, [spots.slice(0, 2), spots.slice(2)])).toBe(true);
});
