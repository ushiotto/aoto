import { expect, test } from "vitest";
import { placement, rolledSong, uncoveredIn } from "../test/songRoll";
import type { PlacementSummary } from "../types";
import { drawingOf, drawsAlike, NAMED, NARROW, pathOf } from "./songBlocks";

const SOUND: PlacementSummary = {
  ...placement(3, 16, 20),
  clip: { id: 3, changed_at: 1, name: "Loop", length_beats: 4, audio: { asset: 1, region: { start: 0, end: 9 } } },
};

test("wide placements are blocks with a name; notes and sounds are told apart", () => {
  const song = [placement(1, 0, 4), placement(2, 4, 8), SOUND];
  expect(drawingOf(song, { start: 0, end: 32 }, 320)).toEqual({
    blocks: [
      { x: 0, width: 40 },
      { x: 40, width: 40 },
      { x: 160, width: 40 },
    ],
    bands: [],
    named: [
      { own: song[0], x: 0, width: 40, clip: 1, name: "C1", kind: "notes", opens: true, closes: true },
      { own: song[1], x: 40, width: 40, clip: 2, name: "C2", kind: "notes", opens: true, closes: true },
      { own: SOUND, x: 160, width: 40, clip: 3, name: "Loop", kind: "audio", opens: true, closes: true },
    ],
  });
});

test("only an edge that is in sight can be taken", () => {
  const { named } = drawingOf([placement(1, 0, 12), placement(2, 12, 40)], { start: 8, end: 16 }, 320);
  expect(named.map(({ opens, closes }) => [opens, closes])).toEqual([
    [false, true],
    [true, false],
  ]);
});

test("one long placement is a block; many narrow neighbours of the same extent are a band", () => {
  const many = Array.from({ length: 64 }, (_, at) => placement(at, at * 4, at * 4 + 4));
  const seen = { start: 0, end: 1024 };
  expect(drawingOf([placement(1, 0, 256)], seen, 400)).toMatchObject({ blocks: [{ x: 0, width: 100 }], bands: [] });
  expect(drawingOf(many, seen, 400)).toEqual({ blocks: [], bands: [{ x: 0, width: 100 }], named: [] });
});

test("blocks are cut at the edges, and what is outside is not drawn", () => {
  const song = [placement(1, 0, 4), placement(2, 4, 12), placement(3, 12, 16), placement(4, 16, 20)];
  expect(drawingOf(song, { start: 8, end: 16 }, 80).blocks).toEqual([
    { x: 0, width: 40 },
    { x: 40, width: 40 },
  ]);
  expect(drawingOf(song, { start: 8, end: 16 }, 0).blocks).toEqual([]);
  // 端で触れているだけの配置は、見えていない。
  expect(drawingOf(song, { start: 4, end: 12 }, 80).blocks).toEqual([{ x: 0, width: 80 }]);
});

test("neighbours keep a gap in the path", () => {
  const { blocks } = drawingOf([placement(1, 0, 4), placement(2, 4, 8)], { start: 0, end: 8 }, 80);
  expect(pathOf(blocks, 20)).toBe("M0.0 0h39.0v20h-39.0zM40.0 0h39.0v20h-39.0z");
});

test("every placement in sight is covered, nothing outside is, and names are bounded by the width", () => {
  for (let seed = 1; seed <= 300; seed += 1) {
    const { song, seen, width, middles } = rolledSong(seed);
    const { blocks, bands, named } = drawingOf(song, seen, width);
    const drawn = [...blocks, ...bands];
    expect(uncoveredIn(middles, drawn), `seed ${seed}`).toEqual([]);
    expect(drawn.length).toBeLessThanOrEqual(middles.length);
    for (const one of drawn) {
      expect(one.x).toBeGreaterThanOrEqual(0);
      // 1 px に足りない帯も、1 px は描く。
      expect(one.x + one.width).toBeLessThanOrEqual(width + 1);
    }
    expect(named.length).toBeLessThanOrEqual(width / NAMED);
    expect(bands.length).toBeLessThanOrEqual(width / NARROW + 1);
  }
});

test("songs are compared by value, and a missing one is not an empty one", () => {
  const song = [placement(1, 0, 4), placement(2, 4, 8)];
  expect(drawsAlike(song, structuredClone(song))).toBe(true);
  expect(drawsAlike(song, [placement(1, 0, 4), placement(2, 4, 9)])).toBe(false);
  expect(drawsAlike([SOUND], [{ ...SOUND, fade_in: 1 }])).toBe(false);
  expect(drawsAlike([SOUND], [{ ...SOUND, fade_out: 1 }])).toBe(false);
  expect(drawsAlike(song, song.slice(1))).toBe(false);
  const renamed = [placement(1, 0, 4), placement(2, 4, 8, 2)];
  expect(drawsAlike(song, renamed)).toBe(false);
  expect([drawsAlike(null, []), drawsAlike(undefined, []), drawsAlike(null, null)]).toEqual([false, false, true]);
});
