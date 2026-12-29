import { expect, test } from "vitest";
import { SONG_CUTS } from "../test/songCuts";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { PlacementSummary, Track } from "../types";
import { MOVED } from "./songLaid";

type Row = (typeof SONG_CUTS)[number];
const songOf = (track: Track | undefined): readonly PlacementSummary[] => track?.song?.placements ?? [];
const widthOf = ([start, end]: readonly [number, number]) => end - start;
const byStart = (a: readonly number[], b: readonly number[]) => (a[0] ?? 0) - (b[0] ?? 0);

/** 表のうち、長さの変わらないもの (動かした。縮めた・延ばしたのではない)。 */
const MOVES = SONG_CUTS.filter(({ song, held, to }) => {
  const own = held === null ? to : song[held];
  return own !== undefined && widthOf(own) === widthOf(to);
});

/** 表の 1 行を動かして、描くもの。別のトラックから来るものは、2 本めにある。 */
function drawn({ song, held, to: [start, end] }: Row): Track[] {
  const all = song.map(([from, until], at) => placement(at + 1, from, until));
  const { tracks } = songProject(all, held === null ? [placement(900, start, end)] : []);
  return MOVED.put(tracks, { track: 10, clip: held === null ? 900 : held + 1, start });
}

test("what is drawn until the answer comes is what the app will answer, in every move of its table", () => {
  expect(MOVES.length).toBeGreaterThan(50);
  for (const row of MOVES) {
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
  expect(MOVED.own(tracks, { track: 10, clip: 2, start: 0 })).toEqual({ track: 11, clip: 2, start: 8 });
  expect(MOVED.own(tracks, { track: 10, clip: 3, start: 0 })).toBeUndefined();
  expect(MOVED.put(tracks, { track: 10, clip: 3, start: 0 })).toBe(tracks);
});
